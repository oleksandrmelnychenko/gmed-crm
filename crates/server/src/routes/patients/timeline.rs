use super::*;

#[derive(Deserialize)]
pub(super) struct PatientTimelineQuery {
    pub(super) entity_type: Option<String>,
    pub(super) category: Option<String>,
    pub(super) source: Option<String>,
    pub(super) search: Option<String>,
    pub(super) range: Option<String>,
    pub(super) limit: Option<i64>,
    pub(super) offset: Option<i64>,
}

pub(super) async fn get_patient_timeline(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientTimelineQuery>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Concierge,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let can_view_appointments = auth.can(Capability::AppointmentsView);
    let can_view_medical = can_read_clinical_record(&auth);
    let reads_every_patient_document = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    let can_view_compliance = reads_every_patient_document;
    // The concierge reads the narrow timeline of the interpreter team (no
    // tasks, relations, checklists or order text), with his own service lines
    // instead of the interpreter ones and with the logistics of a medical
    // visit (owner decision 2026-12-20).
    let concierge_scope = auth.role == Role::Concierge;
    let interpreter_team_scope = auth.role == Role::TeamleadInterpreter || concierge_scope;
    let linked_patient_requires_assignment = access::requires_patient_assignment(auth.role);
    let visible_docs_fut =
        load_staff_visible_patient_document_ids(&state, &auth, patient_uuid, true);
    let linked_patient_baseline_fut = async {
        if linked_patient_requires_assignment {
            access::load_active_patient_assignment_set(&state.db, auth.user_id)
                .await
                .map(|ids| ids.into_iter().collect::<Vec<_>>())
                .map_err(|error| {
                    tracing::error!(error = %error, user_id = %auth.user_id, "Failed to load timeline linked patient scope");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate patient access",
                    )
                })
        } else {
            Ok(Vec::new())
        }
    };
    let (visible_doc_set, linked_patient_view_rules, linked_patient_baseline_ids) = tokio::try_join!(
        Box::pin(visible_docs_fut),
        Box::pin(load_patient_view_rule_scope(&state, &auth)),
        Box::pin(linked_patient_baseline_fut),
    )?;
    let visible_document_ids: Option<Vec<Uuid>> = Some(visible_doc_set.into_iter().collect());
    let linked_allowed_record_ids = linked_patient_view_rules
        .allowed_record_ids()
        .collect::<Vec<_>>();
    let linked_record_rule_ids = linked_patient_view_rules
        .record_rule_ids()
        .collect::<Vec<_>>();
    let linked_all_view_decision = linked_patient_view_rules.all_decision();

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);
    let entity_type = query
        .entity_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let source = query
        .source
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let search_pattern = format!("%{}%", query.search.as_deref().unwrap_or("").trim());
    let range_cutoff = match query.range.as_deref().unwrap_or("all") {
        "all" => None,
        "30d" => Some(chrono::Utc::now() - chrono::Duration::days(30)),
        "90d" => Some(chrono::Utc::now() - chrono::Duration::days(90)),
        "180d" => Some(chrono::Utc::now() - chrono::Duration::days(180)),
        "365d" => Some(chrono::Utc::now() - chrono::Duration::days(365)),
        _ => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid timeline range filter",
            ));
        }
    };

    let events_cte_base = r#"WITH events AS (
            SELECT 'patient'::text AS entity_type,
                   p.id AS entity_id,
                   concat_ws(' ', p.patient_id, p.first_name, p.last_name) AS title,
                   'intake'::text AS category,
                   CASE WHEN p.is_active THEN 'active' ELSE 'inactive' END AS status,
                   p.created_at AS happened_at,
                   creator.name AS source_label
            FROM patients p
            LEFT JOIN users creator ON creator.id = p.created_by
            WHERE p.id = $1

            UNION ALL

            SELECT 'appointment'::text AS entity_type,
                   a.id AS entity_id,
                   CASE
                       WHEN NOT $11::boolean AND NOT $22::boolean
                            AND COALESCE(a.appointment_type, 'medical') = 'medical'
                       THEN 'Blocked medical slot'
                       ELSE a.title
                   END AS title,
                   COALESCE(a.appointment_type, 'medical') AS category,
                   a.status AS status,
                   ((a.date::timestamp + COALESCE(a.time_start, time '00:00')) AT TIME ZONE 'Europe/Berlin') AS happened_at,
                   CASE
                       WHEN NOT $11::boolean AND NOT $22::boolean
                            AND COALESCE(a.appointment_type, 'medical') = 'medical'
                       THEN NULL::text
                       ELSE concat_ws(' · ', p.name, d.name)
                   END AS source_label
            FROM appointments a
            LEFT JOIN providers p ON p.id = a.provider_id
            LEFT JOIN provider_doctors d ON d.id = a.doctor_id
            WHERE a.patient_id = $1
              AND $10::boolean

            UNION ALL

            SELECT 'case'::text AS entity_type,
                   c.id AS entity_id,
                   COALESCE(c.hauptanfragegrund, c.case_id) AS title,
                   'anamnesis'::text AS category,
                   c.status AS status,
                   c.created_at AS happened_at,
                   c.case_id AS source_label
            FROM cases c
            LEFT JOIN leads source_lead
                   ON source_lead.id = COALESCE(c.source_lead_id, c.lead_id)
            WHERE COALESCE(c.patient_id, source_lead.converted_patient_id) = $1
              AND $11::boolean

            UNION ALL

            SELECT 'task'::text AS entity_type,
                   t.id AS entity_id,
                   t.title AS title,
                   'workflow'::text AS category,
                   t.status AS status,
                   COALESCE(t.completed_at, t.due_date, t.created_at) AS happened_at,
                   assignee.name AS source_label
            FROM tasks t
            LEFT JOIN users assignee ON assignee.id = t.assigned_to
            LEFT JOIN orders task_order ON task_order.id = t.order_id
            LEFT JOIN leads task_lead ON task_lead.id = task_order.source_lead_id
            LEFT JOIN appointments task_appointment ON task_appointment.id = t.appointment_id
            WHERE COALESCE(
                      t.patient_id,
                      task_order.patient_id,
                      task_lead.converted_patient_id,
                      task_appointment.patient_id
                  ) = $1
              AND t.deleted_at IS NULL
              AND (t.source_recommendation_id IS NULL OR $11::boolean)
              AND (
                    $11::boolean
                    OR COALESCE(task_appointment.appointment_type, 'non_medical') <> 'medical'
              )
              AND (
                    NOT $16::boolean
                    OR t.assigned_to = $15::uuid
                    OR t.assigned_by = $15::uuid
              )
              AND NOT $12::boolean
              AND NOT EXISTS (
                  SELECT 1
                  FROM workflow_checklist_items checklist
                  WHERE checklist.linked_task_id = t.id
              )
              AND NOT (
                  t.status = 'cancelled'
                  AND t.order_id IS NULL
                  AND t.appointment_id IS NULL
                  AND t.title LIKE 'Patient checklist:%'
              )

            UNION ALL

            SELECT 'workflow_task'::text AS entity_type,
                   checklist.id AS entity_id,
                   checklist.item_text AS title,
                   checklist.checklist_key AS category,
                   CASE WHEN checklist.is_completed THEN 'completed' ELSE 'open' END AS status,
                   COALESCE(checklist.completed_at, checklist.due_date, checklist.created_at) AS happened_at,
                   concat_ws(' · ', owner.name, checklist.owner_role) AS source_label
            FROM workflow_checklist_items checklist
            LEFT JOIN users owner ON owner.id = checklist.owner_user_id
            WHERE checklist.patient_id = $1
              AND NOT $12::boolean

            UNION ALL

            SELECT 'communication'::text AS entity_type,
                   communication.id AS entity_id,
                   COALESCE(
                       NULLIF(communication.subject, ''),
                       NULLIF(left(communication.message, 120), ''),
                       'Communication'
                   ) AS title,
                   'communication'::text AS category,
                   communication.status AS status,
                   COALESCE(
                       communication.closed_at,
                       communication.responded_at,
                       communication.due_at,
                       communication.created_at
                   ) AS happened_at,
                   concat_ws(' · ', communication.contact_name, provider.name, doctor.name) AS source_label
            FROM appointment_communications communication
            LEFT JOIN appointments communication_appointment
                   ON communication_appointment.id = communication.appointment_id
            LEFT JOIN providers provider ON provider.id = communication.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = communication.doctor_id
            WHERE COALESCE(communication.patient_id, communication_appointment.patient_id) = $1
              AND $10::boolean
              AND (
                    $11::boolean
                    OR COALESCE(communication_appointment.appointment_type, 'medical') <> 'medical'
              )

            UNION ALL

            SELECT 'reminder'::text AS entity_type,
                   reminder.id AS entity_id,
                   reminder.title AS title,
                   'scheduling'::text AS category,
                   CASE WHEN reminder.closed_reason IS NOT NULL THEN 'closed'
                        WHEN reminder.is_completed THEN 'completed' ELSE 'open' END AS status,
                   COALESCE(reminder.completed_at, reminder.remind_at, reminder.created_at) AS happened_at,
                   reminder_user.name AS source_label
            FROM reminders reminder
            JOIN appointments reminder_appointment ON reminder_appointment.id = reminder.appointment_id
            LEFT JOIN users reminder_user ON reminder_user.id = reminder.user_id
            WHERE reminder_appointment.patient_id = $1
              AND $10::boolean
              AND (
                    $11::boolean
                    OR COALESCE(reminder_appointment.appointment_type, 'medical') <> 'medical'
              )

            UNION ALL

            SELECT 'relation'::text AS entity_type,
                   relation.id AS entity_id,
                   COALESCE(
                       CASE
                           WHEN relation.related_patient_id IS NOT NULL
                            AND (
                                relation.related_patient_id = ANY($19::uuid[])
                                OR (
                                    NOT (relation.related_patient_id = ANY($20::uuid[]))
                                    AND (
                                        $21::boolean = true
                                        OR (
                                            $21::boolean IS NULL
                                            AND ($17::boolean = false OR relation.related_patient_id = ANY($18::uuid[]))
                                        )
                                    )
                                )
                            )
                           THEN NULLIF(concat_ws(' ', related_patient.first_name, related_patient.last_name), '')
                           ELSE NULL
                       END,
                       relation.related_name,
                       'Related person'
                   ) AS title,
                   -- A relation (relative, payer, organisation) is not care
                   -- (QA 2026-10-12 B-26b).
                   'relation'::text AS category,
                   'active'::text AS status,
                   relation.created_at AS happened_at,
                   relation.relation_type AS source_label
            FROM patient_relations relation
            LEFT JOIN patients related_patient ON related_patient.id = relation.related_patient_id
            WHERE relation.patient_id = $1
              AND NOT $12::boolean

            UNION ALL

            SELECT 'order'::text AS entity_type,
                   o.id AS entity_id,
                   o.order_number AS title,
                   o.phase AS category,
                   o.status AS status,
                   o.created_at AS happened_at,
                   CASE
                       WHEN $12::boolean THEN o.order_number
                       ELSE COALESCE(o.needs_description, o.order_number)
                   END AS source_label
            FROM orders o
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND NOT ($22::boolean AND o.intake_state = 'draft')

            UNION ALL

            SELECT 'service'::text AS entity_type,
                   ol.id AS entity_id,
                   ol.description AS title,
                   'leistung'::text AS category,
                   ol.status AS status,
                   __SERVICE_RENDERED_AT__ AS happened_at,
                   CASE
                       WHEN $12::boolean THEN o.order_number
                       ELSE concat_ws(' · ', o.order_number, p.name, d.name)
                   END AS source_label
            FROM order_leistungen ol
            JOIN orders o ON o.id = ol.order_id
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            LEFT JOIN providers p ON p.id = ol.provider_id
            LEFT JOIN providers pr ON pr.id = ol.provider_id
            LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
            LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND NOT ($22::boolean AND o.intake_state = 'draft')
              AND (
                    NOT $12::boolean
                    OR ($22::boolean AND __CONCIERGE_SERVICE_LINE__)
                    OR (
                        NOT $22::boolean
                        AND (
                            ol.source_interpreter_report_id IS NOT NULL
                            OR COALESCE(ol.agency_service_key_snapshot, catalog.service_key)
                               = 'interpreter_hours'
                            OR catalog.service_key = 'interpreter_hours'
                        )
                    )
              )

            UNION ALL

            SELECT 'document'::text AS entity_type,
                   d.id AS entity_id,
                   COALESCE(d.auto_name, d.original_filename, 'Document') AS title,
                   COALESCE(d.category, d.art, 'document') AS category,
                   d.status AS status,
                   d.created_at AS happened_at,
                   d.visibility AS source_label
            FROM documents d
            LEFT JOIN leads source_lead ON source_lead.id = d.lead_id
            WHERE COALESCE(d.patient_id, source_lead.converted_patient_id) = $1
              AND ($14::uuid[] IS NULL OR d.id = ANY($14))
              AND (
                    $11::boolean
                    OR NOT (
                        COALESCE(d.is_medical, false)
                        OR d.access_category IS NOT DISTINCT FROM 'medical'
                        OR EXISTS (
                            SELECT 1
                            FROM ref_document_categories medical_category
                            WHERE medical_category.is_medical
                              AND lower(medical_category.id) IN (lower(d.category), lower(d.art))
                        )
                    )
              )

            UNION ALL

            SELECT 'contract'::text AS entity_type,
                   fc.id AS entity_id,
                   fc.contract_number AS title,
                   'framework_contract'::text AS category,
                   fc.status AS status,
                   COALESCE(fc.signed_at, fc.created_at) AS happened_at,
                   NULL::text AS source_label
            FROM framework_contracts fc
            LEFT JOIN leads source_lead ON source_lead.id = fc.lead_id
            WHERE COALESCE(fc.patient_id, source_lead.converted_patient_id) = $1
              AND $7::boolean

            UNION ALL

            SELECT 'quote'::text AS entity_type,
                   q.id AS entity_id,
                   q.quote_number AS title,
                   'financial'::text AS category,
                   q.status AS status,
                   COALESCE(q.paid_at, q.created_at) AS happened_at,
                   o.order_number AS source_label
            FROM quotes q
            JOIN orders o ON o.id = q.order_id
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND $7::boolean

            UNION ALL

            SELECT 'invoice'::text AS entity_type,
                   i.id AS entity_id,
                   i.invoice_number AS title,
                   i.invoice_type AS category,
                   i.status AS status,
                   i.issued_at AS happened_at,
                   NULL::text AS source_label
            FROM invoices i
            WHERE i.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'dunning'::text AS entity_type,
                   dunning.id AS entity_id,
                   concat('Dunning ', dunning.level, ': ', invoice.invoice_number) AS title,
                   'billing'::text AS category,
                   'sent'::text AS status,
                   COALESCE(dunning.sent_at, dunning.created_at) AS happened_at,
                   dunning_user.name AS source_label
            FROM invoice_dunning_events dunning
            JOIN invoices invoice ON invoice.id = dunning.invoice_id
            LEFT JOIN users dunning_user ON dunning_user.id = dunning.created_by
            WHERE invoice.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'invoice_visibility'::text AS entity_type,
                   i.id AS entity_id,
                   concat('Invoice visibility: ', i.invoice_number) AS title,
                   'invoice_visibility'::text AS category,
                   CASE
                       WHEN COALESCE((al.context->>'portal_visible')::boolean, i.portal_visible) = false THEN 'hidden'
                       WHEN COALESCE((al.context->>'hide_amounts_from_patient')::boolean, i.hide_amounts_from_patient) = true THEN 'amounts_hidden'
                       ELSE 'visible'
                   END AS status,
                   al.created_at AS happened_at,
                   concat_ws(' · ', u.name, al.context->>'visibility_note') AS source_label
            FROM audit_log al
            JOIN invoices i ON i.id = al.entity_id
            LEFT JOIN users u ON u.id = al.user_id
            WHERE al.entity_type = 'invoice'
              AND al.action = 'invoice_visibility_changed'
              AND i.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'recommendation'::text AS entity_type,
                   pr.id AS entity_id,
                   pr.title AS title,
                   pr.recommendation_type AS category,
                   pr.status AS status,
                   COALESCE(pr.due_at, pr.created_at) AS happened_at,
                   concat_ws(' / ', doctor.name, pr.priority) AS source_label
            FROM patient_recommendations pr
            LEFT JOIN provider_doctors doctor ON doctor.id = pr.source_doctor_id
            WHERE pr.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'translation_request'::text AS entity_type,
                   dtr.id AS entity_id,
                   concat('Translation request: ', dtr.requested_language, ' - ', COALESCE(d.auto_name, d.original_filename, 'Document')) AS title,
                   dtr.request_source AS category,
                   dtr.status AS status,
                   COALESCE(dtr.completed_at, dtr.requested_at) AS happened_at,
                   concat_ws(' / ', dtr.requested_language, u.name) AS source_label
            FROM document_translation_requests dtr
            LEFT JOIN documents d ON d.id = dtr.document_id
            LEFT JOIN users u ON u.id = dtr.requested_by
            WHERE dtr.patient_id = $1
              AND ($14::uuid[] IS NULL OR d.id = ANY($14))
              AND (
                    $11::boolean
                    OR NOT (
                        COALESCE(d.is_medical, false)
                        OR d.access_category IS NOT DISTINCT FROM 'medical'
                        OR EXISTS (
                            SELECT 1
                            FROM ref_document_categories medical_category
                            WHERE medical_category.is_medical
                              AND lower(medical_category.id) IN (lower(d.category), lower(d.art))
                        )
                    )
              )

            UNION ALL

            SELECT 'service_package'::text AS entity_type,
                   psp.id AS entity_id,
                   sp.name AS title,
                   'service_package'::text AS category,
                   psp.status AS status,
                   psp.assigned_at AS happened_at,
                   concat_ws(' / ', o.order_number, psp.payer_contact_relationship) AS source_label
            FROM patient_service_packages psp
            JOIN service_packages sp ON sp.id = psp.package_id
            LEFT JOIN orders o ON o.id = psp.order_id
            WHERE psp.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'service_package_consumption'::text AS entity_type,
                   spc.id AS entity_id,
                   COALESCE(spi.description, sp.name, 'Package consumption') AS title,
                   'package_consumption'::text AS category,
                   spc.approval_status AS status,
                   spc.consumed_at AS happened_at,
                   concat_ws(' / ', sp.name, o.order_number) AS source_label
            FROM service_package_consumptions spc
            JOIN patient_service_packages psp ON psp.id = spc.patient_service_package_id
            JOIN service_packages sp ON sp.id = psp.package_id
            LEFT JOIN service_package_items spi ON spi.id = spc.package_item_id
            LEFT JOIN orders o ON o.id = spc.order_id
            WHERE psp.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'service_package_change'::text AS entity_type,
                   COALESCE(psp.id, $1) AS entity_id,
                   concat('Package change: ', COALESCE(sp.name, al.action)) AS title,
                   'service_package'::text AS category,
                   COALESCE(psp.status, al.context->>'status', 'changed') AS status,
                   al.created_at AS happened_at,
                   u.name AS source_label
            FROM audit_log al
            LEFT JOIN patient_service_packages psp ON psp.id = al.entity_id
            LEFT JOIN service_packages sp ON sp.id = psp.package_id
            LEFT JOIN users u ON u.id = al.user_id
            WHERE $7::boolean
              AND (
                    (
                        al.entity_type = 'patient_service_package'
                        AND psp.patient_id = $1
                    )
                    OR (
                        al.entity_type = 'patient'
                        AND al.entity_id = $1
                        AND al.action LIKE 'patient_service_package_%'
                    )
                    OR (
                        al.context->>'patient_id' = $1::text
                        AND al.action LIKE 'patient_service_package_%'
                    )
              )

            UNION ALL

            SELECT 'service_group'::text AS entity_type,
                   osg.id AS entity_id,
                   osg.group_title AS title,
                   'service_group'::text AS category,
                   osg.status AS status,
                   COALESCE((osg.service_date::timestamp AT TIME ZONE 'Europe/Berlin'), osg.created_at) AS happened_at,
                   o.order_number AS source_label
            FROM order_service_groups osg
            JOIN orders o ON o.id = osg.order_id
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND NOT $12::boolean

            UNION ALL

            SELECT 'interpreter_preference'::text AS entity_type,
                   COALESCE(interpreter.id, al.entity_id) AS entity_id,
                   concat(
                       'Interpreter preference: ',
                       COALESCE(interpreter.name, 'Interpreter'),
                       ' -> ',
                       COALESCE(al.context->>'preference', 'neutral')
                   ) AS title,
                   'interpreter_preference'::text AS category,
                   COALESCE(al.context->>'preference', 'changed') AS status,
                   al.created_at AS happened_at,
                   actor.name AS source_label
            FROM audit_log al
            LEFT JOIN users actor ON actor.id = al.user_id
            LEFT JOIN users interpreter
                   ON interpreter.id = CASE
                       WHEN COALESCE(al.context->>'interpreter_id', '') ~* '^[0-9a-f-]{36}$'
                       THEN (al.context->>'interpreter_id')::uuid
                       ELSE NULL::uuid
                   END
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND al.action = 'interpreter_preference_changed'

            UNION ALL

            SELECT 'drug_verification'::text AS entity_type,
                   COALESCE(
                       CASE
                           WHEN COALESCE(al.context->>'match_id', '') ~* '^[0-9a-f-]{36}$'
                           THEN (al.context->>'match_id')::uuid
                           ELSE NULL::uuid
                       END,
                       al.entity_id
                   ) AS entity_id,
                   concat(
                       'Drug match ',
                       COALESCE(al.context->>'verification_status', 'verified'),
                       ': ',
                       COALESCE(m.handelsname, 'medication')
                   ) AS title,
                   'drug_verification'::text AS category,
                   COALESCE(al.context->>'verification_status', 'verified') AS status,
                   al.created_at AS happened_at,
                   concat_ws(' · ', actor.name, dp.brand_name) AS source_label
            FROM audit_log al
            JOIN cases c ON c.id = al.entity_id
            LEFT JOIN users actor ON actor.id = al.user_id
            LEFT JOIN medication_drug_matches mdm
                   ON mdm.id = CASE
                       WHEN COALESCE(al.context->>'match_id', '') ~* '^[0-9a-f-]{36}$'
                       THEN (al.context->>'match_id')::uuid
                       ELSE NULL::uuid
                   END
            LEFT JOIN patient_medications m ON m.id = mdm.patient_medication_id
            LEFT JOIN drug_products dp ON dp.id = mdm.drug_product_id
            WHERE al.entity_type = 'case'
              AND al.action = 'drug_match_verified'
              AND c.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'card_entry'::text AS entity_type,
                   e.id AS entity_id,
                   CASE
                       WHEN length(e.content) > 120 THEN left(e.content, 117) || '...'
                       ELSE e.content
                   END AS title,
                   e.category AS category,
                   'logged'::text AS status,
                   e.entry_date AS happened_at,
                   concat_ws(' · ', e.source, u.name) AS source_label
            FROM patient_card_entries e
            LEFT JOIN users u ON u.id = e.author_id
            WHERE e.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'assignment'::text AS entity_type,
                   assignment.user_id AS entity_id,
                   assigned_user.name AS title,
                   'care'::text AS category,
                   CASE WHEN assignment.revoked_at IS NULL THEN 'active' ELSE 'revoked' END AS status,
                   COALESCE(assignment.revoked_at, assignment.assigned_at) AS happened_at,
                   concat_ws(' · ', assigned_by_user.name, assigned_user.role) AS source_label
            FROM patient_assignments assignment
            JOIN users assigned_user ON assigned_user.id = assignment.user_id
            LEFT JOIN users assigned_by_user ON assigned_by_user.id = assignment.assigned_by
            WHERE assignment.patient_id = $1

            UNION ALL

            SELECT 'medical_order'::text AS entity_type,
                   mo.id AS entity_id,
                   mo.title AS title,
                   mo.order_type AS category,
                   mo.status AS status,
                   mo.order_date AS happened_at,
                   concat_ws(' · ', mo.source, u.name) AS source_label
            FROM patient_medical_orders mo
            LEFT JOIN users u ON u.id = mo.ordered_by
            WHERE mo.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'risk_score'::text AS entity_type,
                   rs.id AS entity_id,
                   CASE
                       WHEN rs.scale_max IS NULL THEN concat(rs.score_type, ' ', trim(to_char(rs.score_value, 'FM999999990.##')))
                       ELSE concat(rs.score_type, ' ', trim(to_char(rs.score_value, 'FM999999990.##')), '/', trim(to_char(rs.scale_max, 'FM999999990.##')))
                   END AS title,
                   rs.score_type AS category,
                   'recorded'::text AS status,
                   rs.computed_at AS happened_at,
                   concat_ws(' · ', rs.source, u.name) AS source_label
            FROM patient_risk_scores rs
            LEFT JOIN users u ON u.id = rs.recorded_by
            WHERE rs.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'compliance'::text AS entity_type,
                   consent.id AS entity_id,
                   concat('Consent: ', consent.consent_type) AS title,
                   'consent'::text AS category,
                   -- A grant and a revoke are separate rows; a renewed grant
                   -- also closes the previous grant, so revoked_at on a grant
                   -- row does not mean it was withdrawn.
                   CASE WHEN consent.granted THEN 'granted' ELSE 'revoked' END AS status,
                   CASE
                       WHEN consent.granted THEN COALESCE(consent.granted_at, consent.created_at)
                       ELSE COALESCE(consent.revoked_at, consent.created_at)
                   END AS happened_at,
                   consent_user.name AS source_label
            FROM consent_records consent
            LEFT JOIN users consent_user ON consent_user.id = consent.user_id
            WHERE consent.patient_id = $1
              AND $13::boolean

            UNION ALL

            SELECT CASE WHEN legacy_update.profile_only THEN 'patient' ELSE 'compliance' END::text AS entity_type,
                   COALESCE(al.entity_id, $1) AS entity_id,
                   CASE
                       WHEN legacy_update.profile_only THEN 'Profile updated:'
                       WHEN al.action = 'dsgvo_data_export' THEN 'DSGVO data export'
                       WHEN al.action = 'dsgvo_anonymize' THEN 'Patient anonymized'
                       WHEN al.action = 'privacy_request_created' AND COALESCE(al.context->>'request_type', 'erasure') = 'restriction' THEN 'Processing restriction requested'
                       WHEN al.action = 'privacy_request_created' AND COALESCE(al.context->>'request_type', 'erasure') = 'third_party_revoke' THEN 'Third-party sharing revocation requested'
                       WHEN al.action = 'privacy_request_created' AND COALESCE(al.context->>'request_type', 'erasure') = 'erasure' THEN 'Privacy erasure requested'
                       WHEN al.action = 'privacy_request_created' THEN 'Privacy request created'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'reject' THEN 'Privacy request rejected'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'hold' AND al.context->>'hold_reason' = 'open_business' THEN 'Privacy request held until open business is closed'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'hold' THEN 'Privacy request put on retention hold'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'approve' THEN 'Privacy request approved'
                       WHEN al.action = 'privacy_request_reviewed' THEN 'Privacy request reviewed'
                       WHEN al.action = 'processing_restriction_lifted' THEN 'Processing restriction lifted'
                       WHEN al.action = 'activate_patient' THEN 'Patient file activated'
                       WHEN al.action = 'deactivate_patient' THEN 'Patient file deactivated'
                       WHEN al.action = 'privacy_request_executed' AND COALESCE(al.context->>'request_type', 'erasure') = 'restriction' THEN 'Processing restriction applied'
                       WHEN al.action = 'privacy_request_executed' AND COALESCE(al.context->>'request_type', 'erasure') = 'third_party_revoke' THEN 'Third-party sharing revoked'
                       WHEN al.action = 'privacy_request_executed' THEN 'Privacy request executed'
                       WHEN al.action = 'consent_granted' THEN 'Consent granted'
                       WHEN al.action = 'consent_revoked' THEN 'Consent revoked'
                       WHEN al.action = 'feedback_submitted' THEN 'Patient feedback submitted'
                       WHEN al.action = 'feedback_reviewed' THEN 'Patient feedback reviewed'
                       WHEN al.action = 'workflow_checklist_item_created' THEN 'Workflow checklist item created'
                       WHEN al.action = 'workflow_checklist_item_completed' THEN 'Workflow checklist item completed'
                       WHEN al.action = 'workflow_checklist_item_not_required' THEN 'Workflow checklist item marked not required'
                       WHEN al.action = 'workflow_checklist_item_reopened' THEN 'Workflow checklist item reopened'
                       ELSE 'Legal/compliance status updated'
                   END AS title,
                   CASE
                       WHEN legacy_update.profile_only THEN 'profile'
                       WHEN al.action = 'dsgvo_data_export' THEN 'dsgvo_export'
                       WHEN al.action = 'dsgvo_anonymize' THEN 'dsgvo_anonymize'
                       WHEN al.action LIKE 'privacy_request_%' THEN 'privacy_request'
                       WHEN al.action = 'processing_restriction_lifted' THEN 'privacy_request'
                       WHEN al.action IN ('activate_patient', 'deactivate_patient') THEN 'lifecycle'
                       WHEN al.action IN ('consent_granted', 'consent_revoked') THEN 'consent'
                       WHEN al.action LIKE 'feedback_%' THEN 'feedback'
                       WHEN al.action LIKE 'workflow_checklist_item_%' THEN 'workflow'
                       ELSE 'legal_status'
                   END AS category,
                   CASE
                       WHEN al.action IN (
                           'privacy_request_created',
                           'feedback_submitted',
                           'workflow_checklist_item_created',
                           'workflow_checklist_item_reopened'
                       ) THEN 'open'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'reject' THEN 'rejected'
                       WHEN al.action IN ('privacy_request_reviewed') THEN 'in_progress'
                       ELSE 'completed'
                   END AS status,
                   al.created_at AS happened_at,
                   concat_ws(' · ', u.name, COALESCE(al.context->>'consent_type', al.context->>'request_type', al.context->>'review_action', al.context->>'article')) AS source_label
            FROM audit_log al
            LEFT JOIN users u ON u.id = al.user_id
            -- A profile save audited before the timeline named the changed
            -- fields (no `changed_fields` in its context) set
            -- `legal_status_updated` whenever the editor re-sent the legal
            -- status. Such a row reads as a plain profile edit unless its
            -- contract status or compliance flag differs from the save before
            -- it (QA B-26 follow-up, 2026-10-12). The append-only rows stay
            -- as they are; only their timeline label changes.
            LEFT JOIN LATERAL (
                SELECT previous.context
                FROM audit_log previous
                WHERE al.action = 'update_patient'
                  AND NOT (COALESCE(al.context, '{}'::jsonb) ? 'changed_fields')
                  AND previous.entity_type = 'patient'
                  AND previous.entity_id = al.entity_id
                  AND previous.action = 'update_patient'
                  AND previous.created_at < al.created_at
                  -- The save before that carried a legal status.
                  AND jsonb_typeof(previous.context->'contract_status') = 'string'
                ORDER BY previous.created_at DESC
                LIMIT 1
            ) previous_update ON true
            CROSS JOIN LATERAL (
                SELECT COALESCE(
                    al.action = 'update_patient'
                    AND NOT (COALESCE(al.context, '{}'::jsonb) ? 'changed_fields')
                    AND NULLIF(NULLIF(al.context->>'contract_status', ''), 'not_started')
                        IS NOT DISTINCT FROM
                        NULLIF(NULLIF(previous_update.context->>'contract_status', ''), 'not_started')
                    AND COALESCE((al.context->>'compliance_completed')::boolean, false)
                        = COALESCE((previous_update.context->>'compliance_completed')::boolean, false),
                    false
                ) AS profile_only
            ) legacy_update
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND $13::boolean
              AND (
                    al.action IN (
                        'dsgvo_data_export',
                        'dsgvo_anonymize',
                        'consent_granted',
                        'consent_revoked',
                        'feedback_submitted',
                        'feedback_reviewed',
                        'workflow_checklist_item_created',
                        'workflow_checklist_item_completed',
                        'workflow_checklist_item_not_required',
                        'workflow_checklist_item_reopened',
                        'privacy_request_created',
                        'privacy_request_reviewed',
                        'privacy_request_executed',
                        'processing_restriction_lifted',
                        'activate_patient',
                        'deactivate_patient'
                    )
                    OR (
                        al.action = 'update_patient'
                        AND COALESCE((al.context->>'legal_status_updated')::boolean, false)
                    )
              )

            UNION ALL

            -- A profile save names the fields it changed (`changed_fields`,
            -- names only, never values). The allergies field is medical and
            -- left out for roles without medical access.
            SELECT 'patient'::text AS entity_type,
                   COALESCE(al.entity_id, $1) AS entity_id,
                   'Profile updated: ' || profile_change.fields AS title,
                   'profile'::text AS category,
                   'completed'::text AS status,
                   al.created_at AS happened_at,
                   u.name AS source_label
            FROM audit_log al
            LEFT JOIN users u ON u.id = al.user_id
            CROSS JOIN LATERAL (
                SELECT string_agg(changed.field, ', ' ORDER BY changed.field) AS fields
                FROM jsonb_array_elements_text(
                         CASE WHEN jsonb_typeof(al.context->'changed_fields') = 'array'
                              THEN al.context->'changed_fields'
                              ELSE '[]'::jsonb END
                     ) AS changed(field)
                WHERE $11::boolean OR changed.field <> 'clinical_warnings'
            ) profile_change
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND al.action = 'update_patient'
              AND profile_change.fields IS NOT NULL
        )"#
    .replace(
        "__SERVICE_RENDERED_AT__",
        &gmed_ops_core::service_day::rendered_at_sql("ol"),
    )
    .replace(
        "__CONCIERGE_SERVICE_LINE__",
        crate::routes::orders::CONCIERGE_SERVICE_LINE_SQL,
    );

    let filter_clause = r#"
        WHERE ($2::text IS NULL OR entity_type = $2)
          AND ($3::text IS NULL OR category = $3)
          AND ($4::text IS NULL OR LOWER(COALESCE(source_label, '')) = LOWER($4))
          AND ($5::text = '%%'
                OR title ILIKE $5
                OR category ILIKE $5
                OR status ILIKE $5
                OR entity_type ILIKE $5
                OR COALESCE(source_label, '') ILIKE $5)
          AND ($6::timestamptz IS NULL OR happened_at >= $6)
    "#;

    let can_view_clinical = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    let can_view_financial = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    const CLINICAL_TIMELINE_BRANCH: &str = r#"
            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   al.entity_id AS entity_id,
                   CASE al.action
                       WHEN 'save_patient_diagnoses' THEN 'Diagnosen aktualisiert'
                       WHEN 'save_patient_medications' THEN 'Medikation aktualisiert'
                       WHEN 'save_patient_examinations' THEN 'Befunde aktualisiert'
                       WHEN 'save_patient_procedures' THEN 'Therapie aktualisiert'
                       WHEN 'save_patient_clinical_warnings' THEN 'Allergien/CAVE aktualisiert'
                       WHEN 'save_patient_narrative' THEN 'Anamnese aktualisiert'
                       WHEN 'delete_patient_narrative' THEN 'Anamnese gelöscht'
                       WHEN 'save_patient_verlauf' THEN 'Verlauf aktualisiert'
                       ELSE 'Klinisches Profil aktualisiert'
                   END AS title,
                   'clinical'::text AS category,
                   'recorded'::text AS status,
                   al.created_at AS happened_at,
                   u.name AS source_label
            FROM audit_log al
            LEFT JOIN users u ON u.id = al.user_id
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND al.action IN (
                  'save_patient_diagnoses', 'save_patient_medications',
                  'save_patient_examinations', 'save_patient_procedures',
                  'save_patient_clinical_warnings', 'save_patient_narrative',
                  'delete_patient_narrative', 'save_patient_verlauf'
              )

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   diagnosis.id AS entity_id,
                   concat_ws(' · ', diagnosis.label, diagnosis.icd_code) AS title,
                   'diagnosis'::text AS category,
                   COALESCE(NULLIF(diagnosis.status, ''), 'recorded') AS status,
                   diagnosis.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_diagnoses diagnosis
            LEFT JOIN providers provider ON provider.id = diagnosis.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = diagnosis.doctor_id
            WHERE diagnosis.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   medication.id AS entity_id,
                   concat_ws(
                       ' · ',
                       COALESCE(medication.handelsname, medication.wirkstoff, 'Medication'),
                       medication.staerke,
                       medication.form
                   ) AS title,
                   'medication'::text AS category,
                   CASE
                       WHEN medication.superseded_at IS NOT NULL THEN 'superseded'
                       WHEN medication.on_hold THEN 'on_hold'
                       WHEN LOWER(COALESCE(medication.status, '')) IN ('aktiv', 'active') THEN 'active'
                       WHEN LOWER(COALESCE(medication.status, '')) IN ('abgesetzt', 'discontinued', 'stopped') THEN 'discontinued'
                       ELSE COALESCE(NULLIF(medication.status, ''), 'recorded')
                   END AS status,
                   medication.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_medications medication
            LEFT JOIN providers provider ON provider.id = medication.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = medication.doctor_id
            WHERE medication.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   examination.id AS entity_id,
                   examination.title AS title,
                   'examination'::text AS category,
                   COALESCE(NULLIF(examination.status, ''), 'recorded') AS status,
                   examination.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_examinations examination
            LEFT JOIN providers provider ON provider.id = examination.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = examination.doctor_id
            WHERE examination.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   procedure.id AS entity_id,
                   concat_ws(' · ', procedure.label, procedure.ops_code) AS title,
                   'procedure'::text AS category,
                   'recorded'::text AS status,
                   procedure.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_procedures procedure
            LEFT JOIN providers provider ON provider.id = procedure.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = procedure.doctor_id
            WHERE procedure.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   warning.id AS entity_id,
                   concat_ws(' · ', warning.label, warning.reaction) AS title,
                   'allergy'::text AS category,
                   COALESCE(NULLIF(warning.severity, ''), 'active') AS status,
                   warning.created_at AS happened_at,
                   warning.kind AS source_label
            FROM patient_clinical_warnings warning
            WHERE warning.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   narrative.id AS entity_id,
                   CASE
                       WHEN NULLIF(
                           COALESCE(
                               narrative.anamnese_aktuelle,
                               narrative.anamnese_vorgeschichte,
                               narrative.anamnese_vegetative,
                               narrative.anamnese_sozial,
                               narrative.anamnese_familie
                           ),
                           ''
                       ) IS NULL THEN 'Anamnese'
                       ELSE concat(
                           'Anamnese: ',
                           left(
                               COALESCE(
                                   narrative.anamnese_aktuelle,
                                   narrative.anamnese_vorgeschichte,
                                   narrative.anamnese_vegetative,
                                   narrative.anamnese_sozial,
                                   narrative.anamnese_familie
                               ),
                               120
                           )
                       )
                   END AS title,
                   'anamnesis'::text AS category,
                   CASE WHEN narrative.is_active THEN 'active' ELSE 'inactive' END AS status,
                   COALESCE(narrative.anamnese_at, narrative.updated_at, narrative.created_at) AS happened_at,
                   NULL::text AS source_label
            FROM patient_clinical_narrative narrative
            WHERE narrative.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   course.id AS entity_id,
                   CASE
                       WHEN length(course.note) > 120 THEN left(course.note, 117) || '...'
                       ELSE course.note
                   END AS title,
                   'course'::text AS category,
                   'recorded'::text AS status,
                   COALESCE(
                       course.occurred_on::timestamp AT TIME ZONE 'Europe/Berlin',
                       course.created_at
                   ) AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_clinical_verlauf course
            LEFT JOIN providers provider ON provider.id = course.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = course.doctor_id
            WHERE course.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   symptom.id AS entity_id,
                   symptom.beschreibung AS title,
                   'symptom'::text AS category,
                   'recorded'::text AS status,
                   symptom.created_at AS happened_at,
                   concat_ws(' · ', legacy_case.case_id, symptom.fachrichtung) AS source_label
            FROM symptome symptom
            JOIN cases legacy_case ON legacy_case.id = symptom.case_id
            LEFT JOIN leads legacy_lead
                   ON legacy_lead.id = COALESCE(legacy_case.source_lead_id, legacy_case.lead_id)
            WHERE COALESCE(legacy_case.patient_id, legacy_lead.converted_patient_id) = $1

            UNION ALL

            SELECT 'vital'::text AS entity_type,
                   vital.id AS entity_id,
                   concat_ws(
                       ' · ',
                       CASE
                           WHEN vital.bp_systolic IS NOT NULL OR vital.bp_diastolic IS NOT NULL
                           THEN concat(
                               'BP ',
                               COALESCE(trim(to_char(vital.bp_systolic, 'FM999990.##')), '—'),
                               '/',
                               COALESCE(trim(to_char(vital.bp_diastolic, 'FM999990.##')), '—')
                           )
                       END,
                       CASE WHEN vital.heart_rate IS NOT NULL THEN concat('HR ', vital.heart_rate) END,
                       CASE WHEN vital.temperature_c IS NOT NULL THEN concat('Temp ', trim(to_char(vital.temperature_c, 'FM999990.##')), ' C') END,
                       CASE WHEN vital.oxygen_saturation IS NOT NULL THEN concat('SpO2 ', trim(to_char(vital.oxygen_saturation, 'FM999990.##')), '%') END,
                       CASE WHEN vital.respiratory_rate IS NOT NULL THEN concat('RR ', vital.respiratory_rate, '/min') END,
                       CASE WHEN vital.weight_kg IS NOT NULL THEN concat(trim(to_char(vital.weight_kg, 'FM999990.##')), ' kg') END,
                       CASE WHEN vital.height_cm IS NOT NULL THEN concat(trim(to_char(vital.height_cm, 'FM999990.##')), ' cm') END,
                       CASE WHEN vital.bmi IS NOT NULL THEN concat('BMI ', trim(to_char(vital.bmi, 'FM999990.##'))) END,
                       CASE WHEN vital.glucose_mmol IS NOT NULL THEN concat('Glucose ', trim(to_char(vital.glucose_mmol, 'FM999990.0')), ' mmol/l') END,
                       CASE WHEN vital.steps IS NOT NULL THEN concat('Steps ', vital.steps) END,
                       CASE WHEN vital.sleep_hours IS NOT NULL THEN concat('Sleep ', trim(to_char(vital.sleep_hours, 'FM999990.##')), ' h') END,
                       CASE WHEN vital.waist_cm IS NOT NULL THEN concat('Waist ', trim(to_char(vital.waist_cm, 'FM999990.##')), ' cm') END
                   ) AS title,
                   'clinical'::text AS category,
                   'recorded'::text AS status,
                   vital.measured_at AS happened_at,
                   recorder.name AS source_label
            FROM patient_vital_measurements vital
            LEFT JOIN users recorder ON recorder.id = vital.recorded_by
            WHERE vital.patient_id = $1
        "#;
    let events_cte = if can_view_clinical {
        let mut cte = events_cte_base;
        if let Some(pos) = cte.rfind(')') {
            cte.insert_str(pos, CLINICAL_TIMELINE_BRANCH);
        }
        cte
    } else {
        events_cte_base
    };

    let payload_sql = format!(
        r#"{events_cte},
        filtered_events AS (
            SELECT entity_type, entity_id, title, category, status, happened_at, source_label
            FROM events
            {filter_clause}
        ),
        paged_events AS (
            SELECT entity_type, entity_id, title, category, status, happened_at, source_label
            FROM filtered_events
            ORDER BY happened_at DESC, entity_type, entity_id
            LIMIT $8 OFFSET $9
        ),
        entity_facets AS (
            SELECT entity_type AS value, COUNT(*) AS count
            FROM events
            WHERE ($3::text IS NULL OR category = $3)
              AND ($4::text IS NULL OR LOWER(COALESCE(source_label, '')) = LOWER($4))
              AND ($5::text = '%%'
                    OR title ILIKE $5
                    OR category ILIKE $5
                    OR status ILIKE $5
                    OR entity_type ILIKE $5
                    OR COALESCE(source_label, '') ILIKE $5)
              AND ($6::timestamptz IS NULL OR happened_at >= $6)
            GROUP BY entity_type
        ),
        category_facets AS (
            SELECT category AS value, COUNT(*) AS count
            FROM events
            WHERE ($2::text IS NULL OR entity_type = $2)
              AND ($4::text IS NULL OR LOWER(COALESCE(source_label, '')) = LOWER($4))
              AND ($5::text = '%%'
                    OR title ILIKE $5
                    OR category ILIKE $5
                    OR status ILIKE $5
                    OR entity_type ILIKE $5
                    OR COALESCE(source_label, '') ILIKE $5)
              AND ($6::timestamptz IS NULL OR happened_at >= $6)
            GROUP BY category
        ),
        source_facets AS (
            SELECT source_label AS value, COUNT(*) AS count
            FROM events
            WHERE source_label IS NOT NULL
              AND BTRIM(source_label) <> ''
              AND ($2::text IS NULL OR entity_type = $2)
              AND ($3::text IS NULL OR category = $3)
              AND ($5::text = '%%'
                    OR title ILIKE $5
                    OR category ILIKE $5
                    OR status ILIKE $5
                    OR entity_type ILIKE $5
                    OR COALESCE(source_label, '') ILIKE $5)
              AND ($6::timestamptz IS NULL OR happened_at >= $6)
            GROUP BY source_label
        )
        SELECT
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object(
                            'entity_type', entity_type,
                            'entity_id', entity_id,
                            'title', title,
                            'category', category,
                            'status', status,
                            'happened_at', happened_at,
                            'source_label', source_label
                        )
                        ORDER BY happened_at DESC, entity_type, entity_id
                    )
                    FROM paged_events
                ),
                '[]'::jsonb
            ) AS items,
            (SELECT COUNT(*) FROM filtered_events) AS total,
            (
                SELECT COUNT(*)
                FROM filtered_events
                WHERE CASE
                    WHEN entity_type IN (
                        'appointment', 'case', 'order', 'service', 'service_group',
                        'task', 'workflow_task', 'communication', 'reminder',
                        'recommendation', 'translation_request', 'medical_order'
                    ) THEN LOWER(COALESCE(status, '')) NOT IN (
                        'archived', 'cancelled', 'closed', 'completed', 'expired',
                        'invoiced', 'paid', 'rejected', 'revoked', 'signed', 'terminated'
                    )
                    WHEN entity_type = 'document' THEN LOWER(COALESCE(status, '')) = 'draft'
                    WHEN entity_type = 'contract' THEN LOWER(COALESCE(status, '')) IN ('draft', 'sent', 'pending')
                    WHEN entity_type = 'invoice' THEN LOWER(COALESCE(status, '')) IN ('draft', 'sent', 'overdue', 'partially_paid')
                    WHEN entity_type = 'quote' THEN LOWER(COALESCE(status, '')) IN ('draft', 'sent')
                    WHEN entity_type = 'service_package_consumption' THEN LOWER(COALESCE(status, '')) = 'pending'
                    WHEN entity_type = 'compliance' THEN LOWER(COALESCE(status, '')) IN ('open', 'in_progress')
                    ELSE false
                END
            ) AS open,
            (
                SELECT COUNT(*)
                FROM filtered_events
                WHERE happened_at >= now() - interval '30 days'
                  AND happened_at <= now()
            ) AS recent,
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object('entity_type', value, 'count', count)
                        ORDER BY count DESC, value
                    )
                    FROM entity_facets
                ),
                '[]'::jsonb
            ) AS entity_counts,
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object('value', value, 'count', count)
                        ORDER BY value
                    )
                    FROM category_facets
                ),
                '[]'::jsonb
            ) AS category_facets,
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object('value', value, 'count', count)
                        ORDER BY value
                    )
                    FROM source_facets
                ),
                '[]'::jsonb
            ) AS source_facets"#
    );
    let payload = sqlx::query(sqlx::AssertSqlSafe::<&str>(&payload_sql))
        .bind(patient_uuid)
        .bind(entity_type)
        .bind(category)
        .bind(source)
        .bind(&search_pattern)
        .bind(range_cutoff)
        .bind(can_view_financial)
        .bind(limit)
        .bind(offset)
        .bind(can_view_appointments)
        .bind(can_view_medical)
        .bind(interpreter_team_scope)
        .bind(can_view_compliance)
        .bind(visible_document_ids.as_deref())
        .bind(auth.user_id)
        .bind(auth.role == Role::Billing)
        .bind(linked_patient_requires_assignment)
        .bind(&linked_patient_baseline_ids)
        .bind(&linked_allowed_record_ids)
        .bind(&linked_record_rule_ids)
        .bind(linked_all_view_decision)
        .bind(concierge_scope)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient timeline");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient timeline",
            )
        })?;

    let items = payload
        .try_get::<Value, _>("items")
        .unwrap_or_else(|_| serde_json::json!([]));
    let total = payload.try_get::<i64, _>("total").unwrap_or(0);
    let open = payload.try_get::<i64, _>("open").unwrap_or(0);
    let recent = payload.try_get::<i64, _>("recent").unwrap_or(0);
    let entity_counts = payload
        .try_get::<Value, _>("entity_counts")
        .unwrap_or_else(|_| serde_json::json!([]));
    let category_facets = payload
        .try_get::<Value, _>("category_facets")
        .unwrap_or_else(|_| serde_json::json!([]));
    let source_facets = payload
        .try_get::<Value, _>("source_facets")
        .unwrap_or_else(|_| serde_json::json!([]));
    let item_count = items.as_array().map_or(0, Vec::len) as i64;

    Ok(Json(serde_json::json!({
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
        "has_more": offset + item_count < total,
        "summary": {
            "total": total,
            "open": open,
            "recent": recent,
            "entity_counts": entity_counts,
        },
        "facets": {
            "categories": category_facets,
            "sources": source_facets,
        },
    })))
}
