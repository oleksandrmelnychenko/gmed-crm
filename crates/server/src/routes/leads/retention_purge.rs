use super::*;

pub const ANONYMIZED_FIRST_NAME: &str = "Deleted";

pub const ANONYMIZED_LAST_NAME: &str = "Lead";

pub const DEFAULT_ARCHIVED_LEAD_RETENTION_DAYS: i64 = 180;

#[derive(Debug, Default, Clone, Copy)]
pub struct LeadPurgeReport {
    pub retention_days: i64,
    pub scanned: u64,
    pub anonymized: u64,
    pub errors: u64,
}

pub(crate) async fn anonymize_lead_pii(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    failed_from_status: Option<String>,
    reason: &str,
    system_note: Option<&'static str>,
    processed_by: Option<Uuid>,
) -> Result<(sqlx::postgres::PgQueryResult, LeadFreeTextScrub), sqlx::Error> {
    let reason = anonymised_failure_reason(reason);
    crate::routes::lead_portal_plan_requests::erase_for_lead_in_tx(conn, lead_id).await?;
    let result = sqlx::query(
        r#"WITH removed_payer AS (
               DELETE FROM lead_payer_declarations
               WHERE lead_id = $1 AND patient_id IS NULL
           ), removed_payer_statement AS (
               DELETE FROM lead_payer_statements payer_statement
               USING leads lead
               WHERE payer_statement.lead_id = $1
                 AND lead.id = payer_statement.lead_id
                 AND lead.converted_patient_id IS NULL
           ), removed_payer_links AS (
               DELETE FROM lead_payer_links payer_link
               USING leads lead
               WHERE payer_link.lead_id = $1
                 AND lead.id = payer_link.lead_id
                 AND lead.converted_patient_id IS NULL
           ), removed_representatives AS (
               DELETE FROM lead_representatives representatives
               USING leads lead
               WHERE representatives.lead_id = $1
                 AND lead.id = representatives.lead_id
                 AND lead.converted_patient_id IS NULL
           ), removed_statements AS (
               DELETE FROM lead_gwg_declarations statements
               USING leads lead
               WHERE statements.lead_id = $1
                 AND lead.id = statements.lead_id
                 AND lead.converted_patient_id IS NULL
           ), removed_identification_payments AS (
               DELETE FROM lead_identification_payments payments
               USING leads lead
               WHERE payments.lead_id = $1
                 AND lead.id = payments.lead_id
                 AND lead.converted_patient_id IS NULL
           ), removed_invoice_recipient AS (
               DELETE FROM lead_invoice_recipients recipient
               USING leads lead
               WHERE recipient.lead_id = $1
                 AND lead.id = recipient.lead_id
                 AND lead.converted_patient_id IS NULL
           )
           UPDATE leads
           SET first_name = 'Deleted',
               middle_name = NULL,
               citizenships = '{}'::text[],
               last_name = 'Lead',
               suffix = NULL,
               date_of_birth = NULL,
               legal_sex = NULL,
               email = NULL,
               email_consent = NULL,
               phone = NULL,
               primary_phone_type = NULL,
               phones = '[]'::jsonb,
               whatsapp_consent = NULL,
               whatsapp_number = NULL,
               source = 'Deleted',
               country = NULL,
               address_supplement = NULL,
               street_address = NULL,
               city = NULL,
               state = NULL,
               zip_code = NULL,
               primary_language = NULL,
               needs_interpreter = NULL,
               location = NULL,
               location_detailed = NULL,
               wants_membership = NULL,
               selected_program = NULL,
               can_travel = NULL,
               has_medical_records = NULL,
               records_in_accepted_language = NULL,
               has_travel_documents = NULL,
               currently_in_treatment = NULL,
               has_health_risk_for_travel = NULL,
               primary_concern_text = NULL,
               additional_concerns = NULL,
               services = '{}'::text[],
               has_insurance = NULL,
               insurance_covers_germany = NULL,
               insurance_provider = NULL,
               insurance_number = NULL,
               insurance_type = NULL,
               trusted_contact_name = NULL,
               trusted_contact_phone = NULL,
               trusted_contact_email = NULL,
               trusted_contact_relation = NULL,
               trusted_contact_birth_date = NULL,
               trusted_contact_address = NULL,
               trusted_contacts = '[]'::jsonb,
               portal_trusted_persons = '[]'::jsonb,
               referrer_patient_id = NULL,
               preferred_location = NULL,
               visit_timing = NULL,
               message = NULL,
               consent_automated_contact = false,
               consent_healthcare = false,
               consent_opt_out = false,
               consent_privacy_practices = false,
               raw_payload = NULL,
               remote_ip = NULL,
               user_agent = NULL,
               notes = NULL,
               services_internal_note = NULL,
               -- The wizard draft repeats what the columns above held (referrer,
               -- passport expiry, AML answers, the commercial draft): none of it
               -- is needed on a deleted lead.
               wizard_state = '{}'::jsonb,
               requested_specialties = '[]'::jsonb,
               qualification_status = 'deleted',
               status_changed_at = now(),
               failed_outcome_status = 'delete_anonymized',
               failed_from_status = $2,
               failed_reason = $3,
               failed_note = $4,
               failed_processed_at = now(),
               failed_processed_by = $5
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(failed_from_status)
    .bind(reason)
    .bind(system_note)
    .bind(processed_by)
    .execute(&mut *conn)
    .await?;
    let scrubbed = if result.rows_affected() > 0 {
        scrub_lead_free_text_in_tx(conn, lead_id).await?
    } else {
        LeadFreeTextScrub::default()
    };
    Ok((result, scrubbed))
}

pub(super) const LEAD_FAILURE_REASON_CODES: [&str; 7] = [
    "not_our_lead",
    "no_response",
    "patient_declined",
    "other_provider",
    "costs",
    "duplicate",
    "other",
];

pub(crate) fn anonymised_failure_reason(reason: &str) -> &str {
    let reason = reason.trim();
    let system_code = reason.contains('_')
        && reason.len() <= 64
        && reason
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_');
    if LEAD_FAILURE_REASON_CODES.contains(&reason) || system_code {
        reason
    } else {
        "other"
    }
}

pub(crate) fn failure_reason_is_free_text(reason: &str) -> bool {
    let reason = reason.trim();
    !reason.is_empty() && anonymised_failure_reason(reason) != reason
}

pub(crate) const ERASED_AUDIT_TEXT: &str = "[erased]";

pub(super) const REASON_TRANSITIONS: [&str; 3] = ["status_change", "archived", "deleted"];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub(crate) struct LeadFreeTextScrub {
    pub lifecycle_events: u64,
    pub audit_rows: u64,
    pub realtime_events: u64,
}

pub(super) fn scrubbed_lifecycle_event(
    transition_kind: &str,
    note: Option<&str>,
    metadata: &Value,
) -> Option<(Option<String>, Value)> {
    let next_note = match note {
        Some(note) if REASON_TRANSITIONS.contains(&transition_kind) => {
            Some(anonymised_failure_reason(note).to_string())
        }
        other => other.map(str::to_string),
    };
    let mut next_metadata = metadata.clone();
    if let Some(object) = next_metadata.as_object_mut()
        && object.get("note").is_some_and(|note| !note.is_null())
    {
        object.remove("note");
    }
    (next_note.as_deref() != note || &next_metadata != metadata)
        .then_some((next_note, next_metadata))
}

pub(super) fn scrubbed_audit_context(context: &Value) -> Option<Value> {
    let mut next = context.clone();
    let object = next.as_object_mut()?;
    for key in ["reason", "lead_reason"] {
        if let Some(Value::String(text)) = object.get_mut(key)
            && failure_reason_is_free_text(text.as_str())
            && text.as_str() != ERASED_AUDIT_TEXT
        {
            *text = ERASED_AUDIT_TEXT.to_string();
        }
    }
    if let Some(Value::String(text)) = object.get_mut("note")
        && text.as_str() != ERASED_AUDIT_TEXT
    {
        *text = ERASED_AUDIT_TEXT.to_string();
    }
    (next != *context).then_some(next)
}

pub(crate) async fn scrub_lead_free_text_in_tx(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<LeadFreeTextScrub, sqlx::Error> {
    let mut scrubbed = LeadFreeTextScrub::default();
    let events: Vec<(Uuid, String, Option<String>, Value)> = sqlx::query_as(
        r#"SELECT id, transition_kind, note, metadata
           FROM workflow_lifecycle_events
           WHERE entity_type = 'lead' AND entity_id = $1
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    for (id, transition_kind, note, metadata) in events {
        if let Some((note, metadata)) =
            scrubbed_lifecycle_event(&transition_kind, note.as_deref(), &metadata)
        {
            sqlx::query(
                "UPDATE workflow_lifecycle_events SET note = $2, metadata = $3 WHERE id = $1",
            )
            .bind(id)
            .bind(note)
            .bind(metadata)
            .execute(&mut *conn)
            .await?;
            scrubbed.lifecycle_events += 1;
        }
    }
    scrubbed.realtime_events =
        sqlx::query("DELETE FROM realtime_events WHERE entity_type = 'lead' AND entity_id = $1")
            .bind(lead_id)
            .execute(&mut *conn)
            .await?
            .rows_affected();
    let rows: Vec<(i64, Value)> = sqlx::query_as(
        r#"SELECT id, context
           FROM audit_log
           WHERE context IS NOT NULL
             AND ((entity_type = 'lead' AND entity_id = $1
                   AND action IN ('qualify_lead', 'resolve_failed_lead'))
                  OR (entity_type = 'order' AND action = 'cancel_order'
                      AND context ->> 'source_lead_id' = $1::text))"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    let changes: Vec<(i64, Value)> = rows
        .iter()
        .filter_map(|(id, context)| scrubbed_audit_context(context).map(|next| (*id, next)))
        .collect();
    if !changes.is_empty() {
        sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
            .execute(&mut *conn)
            .await?;
        for (id, context) in &changes {
            sqlx::query("UPDATE audit_log SET context = $2 WHERE id = $1")
                .bind(id)
                .bind(context)
                .execute(&mut *conn)
                .await?;
        }
        sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
            .execute(&mut *conn)
            .await?;
        scrubbed.audit_rows = changes.len() as u64;
    }
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
        .execute(&mut *conn)
        .await?;
    let payer_rows = sqlx::query(
        r#"UPDATE audit_log a
           SET old_value = gmed_scrub_jsonb_text(a.old_value, '(?s)^.+$', '[erased]'),
               new_value = gmed_scrub_jsonb_text(a.new_value, '(?s)^.+$', '[erased]')
           WHERE ((a.entity_type = 'lead' AND a.entity_id = $1
                   AND a.action IN ('update_lead_payer_declaration', 'lead_portal_update_payer_declaration',
                                    'payer_link_adopt_payer_declaration'))
                  OR (a.entity_type = 'order' AND a.action = 'set_order_payer'
                      AND EXISTS (SELECT 1 FROM orders o WHERE o.id = a.entity_id
                          AND o.source_lead_id = $1)))
             AND (a.old_value IS DISTINCT FROM gmed_scrub_jsonb_text(a.old_value, '(?s)^.+$', '[erased]')
                  OR a.new_value IS DISTINCT FROM gmed_scrub_jsonb_text(a.new_value, '(?s)^.+$', '[erased]'))"#,
    ).bind(lead_id).execute(&mut *conn).await?.rows_affected();
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
        .execute(&mut *conn)
        .await?;
    scrubbed.audit_rows += payer_rows;
    Ok(scrubbed)
}

pub(super) struct LeadPurge<'a> {
    pub(super) lead_id: Uuid,
    pub(super) failed_from_status: Option<String>,
    pub(super) reason: &'a str,
    pub(super) system_note: Option<&'static str>,
    pub(super) processed_by: Option<Uuid>,
    pub(super) lead_audit: audit::AuditEvent,
    pub(super) lifecycle: crate::routes::workflow_lifecycle::RecordEvent<'a>,
}

pub(super) struct LeadPurgeOutcome {
    pub(super) result: sqlx::postgres::PgQueryResult,
    pub(super) purged_prospect: Option<Uuid>,
    pub(super) removed_blobs: Vec<String>,
    pub open_video_rooms: Vec<String>,
    pub removed_video_recordings: Vec<String>,
    pub removed_imaging_files: Vec<String>,
}

pub(super) async fn cleanup_purged_lead_video_artifacts(
    state: &crate::state::AppState,
    outcome: &LeadPurgeOutcome,
) {
    for storage_key in &outcome.removed_video_recordings {
        crate::video::privacy::remove_recording_blob(storage_key).await;
    }
    crate::routes::imaging::remove_imaging_blobs(&outcome.removed_imaging_files).await;
    if !outcome.open_video_rooms.is_empty()
        && let Some(video) = state.video.as_ref()
    {
        for room in &outcome.open_video_rooms {
            if let Err(error) = video.delete_room(room).await {
                tracing::warn!(%error, "delete LiveKit room after lead purge");
            }
        }
    }
}

pub(super) async fn purge_lead_and_prospect(
    state: &crate::state::AppState,
    purge: LeadPurge<'_>,
) -> Result<(sqlx::postgres::PgQueryResult, Option<Uuid>), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let purged = purge_lead_and_prospect_in_tx(&mut tx, purge).await?;
    tx.commit().await?;
    for storage_key in &purged.removed_blobs {
        crate::routes::documents::remove_document_blob(storage_key).await;
    }
    cleanup_purged_lead_video_artifacts(state, &purged).await;
    Ok((purged.result, purged.purged_prospect))
}

pub(super) async fn purge_lead_and_prospect_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    purge: LeadPurge<'_>,
) -> Result<LeadPurgeOutcome, sqlx::Error> {
    let LeadPurge {
        lead_id,
        failed_from_status,
        reason,
        system_note,
        processed_by,
        lead_audit,
        lifecycle,
    } = purge;
    let purge_candidate: Option<Uuid> = sqlx::query_scalar(
        r#"SELECT p.id
           FROM leads l
           JOIN patients p ON p.id = l.prospect_patient_id
           WHERE l.id = $1
             AND p.lifecycle_status = 'prospective'
             AND l.converted_patient_id IS NULL
           FOR UPDATE OF l, p"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await?;
    let purge_candidate = match purge_candidate {
        Some(patient_id) if prospect_has_accounting_records(tx, patient_id).await? => None,
        other => other,
    };

    let removed_blobs = purge_lead_documents_in_tx(tx, lead_id, purge_candidate).await?;
    purge_lead_side_records_in_tx(tx, lead_id).await?;
    let mut erased_video_calls =
        crate::video::privacy::delete_lead_calls_detailed_in_tx(tx, lead_id).await?;
    if let Some(prospect_id) = purge_candidate {
        let prospect_calls =
            crate::video::privacy::delete_patient_calls_detailed_in_tx(tx, prospect_id).await?;
        erased_video_calls.deleted_calls += prospect_calls.deleted_calls;
        erased_video_calls
            .open_rooms
            .extend(prospect_calls.open_rooms);
        erased_video_calls
            .recording_storage_keys
            .extend(prospect_calls.recording_storage_keys);
    }
    let removed_imaging_files = match purge_candidate {
        Some(patient_id) => {
            crate::routes::imaging::delete_patient_imaging_in_tx(tx, patient_id).await?
        }
        None => Vec::new(),
    };
    let prospect = match purge_candidate {
        Some(patient_id) => Some(purge_prospect_patient_in_tx(tx, lead_id, patient_id).await?),
        None => None,
    };
    crate::routes::lead_portal_account::disable_for_lead_in_tx(tx, lead_id, processed_by).await?;

    let (result, scrubbed) = anonymize_lead_pii(
        tx,
        lead_id,
        failed_from_status,
        reason,
        system_note,
        processed_by,
    )
    .await?;
    if result.rows_affected() > 0 {
        let mut lead_audit = lead_audit;
        if let Some(context) = lead_audit.context.as_object_mut() {
            context.insert("scrubbed_free_text".to_string(), json!(scrubbed));
        }
        audit::write_in_transaction(tx, &lead_audit).await?;
        if let Some(prospect) = prospect {
            let (action, prospect_id) = match prospect {
                ProspectPurge::Deleted(id) => ("purge_prospect_patient", id),
                ProspectPurge::Anonymized(id) => ("anonymize_prospect_patient", id),
            };
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    action,
                    processed_by,
                    "patient",
                    Some(prospect_id),
                    json!({
                        "reason": "storage_limitation_retention",
                        "source_lead_id": lead_id,
                        "gdpr_article": "5(1)(e)",
                    }),
                ),
            )
            .await?;
        }
        crate::routes::workflow_lifecycle::insert_event(tx, lifecycle).await?;
    }
    Ok(LeadPurgeOutcome {
        result,
        purged_prospect: match prospect {
            Some(ProspectPurge::Deleted(id)) => Some(id),
            _ => None,
        },
        removed_blobs,
        open_video_rooms: erased_video_calls.open_rooms,
        removed_video_recordings: erased_video_calls.recording_storage_keys,
        removed_imaging_files,
    })
}

#[derive(Clone, Copy)]
pub(super) enum ProspectPurge {
    Deleted(Uuid),
    Anonymized(Uuid),
}

pub(super) async fn prospect_has_accounting_records(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM invoices WHERE patient_id = $1)
               OR EXISTS (SELECT 1 FROM external_invoices WHERE patient_id = $1)
               OR EXISTS (
                   SELECT 1 FROM framework_contracts
                   WHERE patient_id = $1 AND status = 'signed'
               )"#,
    )
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
}

pub(super) const LEAD_DOCUMENT_RETAINED_SQL: &str = r#"(
    lower(concat_ws(' ', category, art, generated_template_id)) ~ '(invoice|rechnung)'
    OR (
        signed_at IS NOT NULL
        AND lower(concat_ws(' ', category, art, generated_template_id, compliance_kind))
            ~ '(contract|vertrag|order|auftrag)'
    )
    -- A live electronic signature result (signed PDF or bundle) is the legal
    -- original of what was signed and is immutable (Art. 17 Abs. 3 lit. b, e
    -- DSGVO); test (DEMO) evidence has no legal value and goes with the lead.
    OR (
        COALESCE(ursprung, '') IN ('electronic_signature', 'electronic_signature_package')
        AND NOT EXISTS (
            SELECT 1 FROM document_signature_requests signature_request
            WHERE signature_request.result_document_id = documents.id
              AND signature_request.test_mode
        )
        AND NOT EXISTS (
            SELECT 1 FROM document_signature_members signature_member
            JOIN document_signature_requests signature_request
              ON signature_request.id = signature_member.request_id
            WHERE signature_member.result_document_id = documents.id
              AND signature_request.test_mode
        )
    )
)"#;

pub(super) async fn purge_lead_documents_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    prospect_patient_id: Option<Uuid>,
) -> Result<Vec<String>, sqlx::Error> {
    let owned: Vec<(Uuid, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT id, storage_key
           FROM documents
           WHERE (lead_id = $1 OR ($2::uuid IS NOT NULL AND patient_id = $2))
             AND NOT {LEAD_DOCUMENT_RETAINED_SQL}
           ORDER BY version_number DESC, created_at DESC
           FOR UPDATE"#
    )))
    .bind(lead_id)
    .bind(prospect_patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let owned_ids: Vec<Uuid> = owned.iter().map(|(id, _)| *id).collect();
    let translated =
        crate::routes::documents::translated_documents_of_in_tx(tx, &owned_ids).await?;
    let mut documents: Vec<(Uuid, Option<String>)> = if translated.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            r#"SELECT id, storage_key
               FROM documents
               WHERE id = ANY($1)
                 AND NOT {LEAD_DOCUMENT_RETAINED_SQL}
               ORDER BY version_number DESC, created_at DESC
               FOR UPDATE"#
        )))
        .bind(&translated)
        .fetch_all(&mut **tx)
        .await?
    };
    documents.extend(owned);

    let mut removed_blobs = Vec::new();
    for (document_id, storage_key) in documents {
        if let Some(storage_key) = storage_key.filter(|key| !key.trim().is_empty()) {
            removed_blobs.push(storage_key);
        }
        let mut savepoint = sqlx::Connection::begin(&mut **tx).await?;
        let deleted = async {
            sqlx::query("DELETE FROM clinical_document_imports WHERE document_id = $1")
                .bind(document_id)
                .execute(&mut *savepoint)
                .await?;
            sqlx::query("DELETE FROM documents WHERE id = $1")
                .bind(document_id)
                .execute(&mut *savepoint)
                .await
        }
        .await;
        match deleted {
            Ok(_) => savepoint.commit().await?,
            Err(sqlx::Error::Database(_)) => {
                savepoint.rollback().await?;
                sqlx::query(
                    r#"UPDATE documents
                       SET status = 'archived',
                           visibility = 'internal',
                           storage_key = NULL,
                           auto_name = 'Deleted document',
                           original_filename = NULL,
                           notes = NULL,
                           extracted_text = NULL,
                           source_person = NULL,
                           source_institution = NULL,
                           addressee_person = NULL,
                           addressee_institution = NULL,
                           generated_bindings = NULL,
                           generated_manual_text = NULL,
                           file_deleted_at = COALESCE(file_deleted_at, now()),
                           file_delete_reason = COALESCE(file_delete_reason, 'lead_purge')
                       WHERE id = $1"#,
                )
                .bind(document_id)
                .execute(&mut **tx)
                .await?;
                let derived = crate::routes::documents::purge_document_derived_content_in_tx(
                    tx,
                    &[document_id],
                    None,
                )
                .await?;
                removed_blobs.extend(derived.translated_document_files);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(removed_blobs)
}

pub(super) async fn purge_lead_side_records_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM lead_attachments WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    crate::sanctions::screening::purge_for_lead_in_tx(tx, lead_id).await?;
    sqlx::query("DELETE FROM user_notifications WHERE entity_type = 'lead' AND entity_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        r#"DELETE FROM custom_field_values
           WHERE entity_id = $1
             AND field_id IN (SELECT id FROM custom_fields WHERE entity_type = 'lead')"#,
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE lead_risk_decisions SET reason = $2 WHERE lead_id = $1 AND reason <> $2")
        .bind(lead_id)
        .bind("Aus Datenschutzgründen entfernt.")
        .execute(&mut **tx)
        .await?;
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        r#"UPDATE orders o
           SET payer_contact_name = NULL, payer_contact_email = NULL,
               payer_contact_phone = NULL, payer_contact_relationship = NULL,
               payer_notes = NULL, payer_address_supplement = NULL, payer_address_street = NULL, payer_address_zip = NULL,
               payer_address_city = NULL, payer_address_country = NULL,
               payer_role = NULL, payer_contact_is_organisation = NULL
           WHERE o.source_lead_id = $1
             AND NOT EXISTS (SELECT 1 FROM invoices i WHERE i.order_id = o.id)
             AND NOT EXISTS (SELECT 1 FROM external_invoices e WHERE e.order_id = o.id)"#,
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        r#"DELETE FROM framework_contracts fc
           WHERE fc.lead_id = $1
             AND fc.status <> 'signed'
             AND NOT EXISTS (SELECT 1 FROM orders o WHERE o.contract_id = fc.id)"#,
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn purge_prospect_patient_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
) -> Result<ProspectPurge, sqlx::Error> {
    let mut savepoint = sqlx::Connection::begin(&mut **tx).await?;
    let deleted = async {
        sqlx::query(
            r#"UPDATE order_leistungen SET patient_id = NULL
               WHERE patient_id = $1
                 AND order_id IN (SELECT id FROM orders WHERE source_lead_id = $2)"#,
        )
        .bind(patient_id)
        .bind(lead_id)
        .execute(&mut *savepoint)
        .await?;
        sqlx::query(
            "UPDATE orders SET patient_id = NULL WHERE patient_id = $1 AND source_lead_id = $2",
        )
        .bind(patient_id)
        .bind(lead_id)
        .execute(&mut *savepoint)
        .await?;
        sqlx::query("DELETE FROM patient_clinical_versions WHERE patient_id = $1")
            .bind(patient_id)
            .execute(&mut *savepoint)
            .await?;
        sqlx::query_scalar::<_, Uuid>(
            "DELETE FROM patients WHERE id = $1 AND lifecycle_status = 'prospective' RETURNING id",
        )
        .bind(patient_id)
        .fetch_optional(&mut *savepoint)
        .await
    }
    .await;
    match deleted {
        Ok(Some(id)) => {
            savepoint.commit().await?;
            return Ok(ProspectPurge::Deleted(id));
        }
        Ok(None) | Err(sqlx::Error::Database(_)) => savepoint.rollback().await?,
        Err(error) => return Err(error),
    }
    let mut savepoint = sqlx::Connection::begin(&mut **tx).await?;
    match sqlx::query("DELETE FROM clinical_document_imports WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut *savepoint)
        .await
    {
        Ok(_) => savepoint.commit().await?,
        Err(sqlx::Error::Database(_)) => savepoint.rollback().await?,
        Err(error) => return Err(error),
    }
    let anon = format!("ANON-{}", &patient_id.to_string()[..8]);
    crate::routes::admin_compliance::anonymize_patient_identity(
        &mut **tx,
        patient_id,
        &anon,
        json!({
            "anonymized_at": chrono::Utc::now().to_rfc3339(),
            "anonymized_reason": "lead_purge",
            "source_lead_id": lead_id.to_string(),
        }),
    )
    .await?;
    Ok(ProspectPurge::Anonymized(patient_id))
}

pub(super) async fn load_archived_lead_retention_days(pool: &gmed_db::DbPool) -> i64 {
    let raw: Option<String> = sqlx::query_scalar(
        r#"SELECT value::TEXT FROM system_settings
           WHERE key = 'cleanup_archived_leads_days'"#,
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    raw.and_then(|v| v.trim_matches('"').parse::<i64>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(DEFAULT_ARCHIVED_LEAD_RETENTION_DAYS)
}

#[cfg(test)]
pub(crate) fn should_auto_purge(
    qualification_status: &str,
    failed_outcome_status: Option<&str>,
    first_name: &str,
    reference_at: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
    retention_days: i64,
) -> bool {
    let is_archivable = matches!(qualification_status, "archived" | "not_qualified");
    let already_anonymized =
        failed_outcome_status == Some("delete_anonymized") || first_name == ANONYMIZED_FIRST_NAME;
    let age_days = (now - reference_at).num_days();
    let stale = age_days >= retention_days;
    is_archivable && !already_anonymized && stale
}

#[cfg(test)]
pub(crate) fn should_purge_prospect(lifecycle_status: &str, lead_converted: bool) -> bool {
    lifecycle_status == "prospective" && !lead_converted
}

pub(super) const ARCHIVED_LEAD_AGE_SQL: &str =
    "GREATEST(COALESCE(l.failed_processed_at, l.updated_at), l.status_changed_at)";

pub(super) const ARCHIVED_LEAD_SUBJECT_SQL: &str = r#"l.qualification_status IN ('archived', 'not_qualified')
    AND COALESCE(l.failed_outcome_status, 'none') != 'delete_anonymized'
    AND l.first_name != $2"#;

pub(super) async fn warn_about_stale_archived_leads(
    state: &crate::state::AppState,
    retention_days: i64,
) -> Result<(), sqlx::Error> {
    let due: Vec<(Uuid, Option<Uuid>, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            r#"SELECT l.id, l.created_by,
                      GREATEST({ARCHIVED_LEAD_AGE_SQL} + make_interval(days => $1::int),
                               now() + make_interval(days => $3::int))
               FROM leads l
               WHERE {ARCHIVED_LEAD_SUBJECT_SQL}
                 AND {ARCHIVED_LEAD_AGE_SQL}
                     < now() - make_interval(days => $1::int - $3::int)
                 AND NOT {UNQUALIFIED_LEAD_INVOICED_SQL}
                 AND NOT EXISTS (
                     SELECT 1 FROM lead_archived_retention_warnings w
                     WHERE w.lead_id = l.id AND w.warned_at >= {ARCHIVED_LEAD_AGE_SQL}
                 )
               ORDER BY l.id"#
        )))
        .bind(retention_days as i32)
        .bind(ANONYMIZED_FIRST_NAME)
        .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
        .fetch_all(&state.db)
        .await?;
    for (lead_id, created_by, delete_at) in due {
        let warned = async {
            let mut tx = state.db.begin().await?;
            sqlx::query(
                r#"INSERT INTO lead_archived_retention_warnings (lead_id, warned_at)
                   VALUES ($1, now())
                   ON CONFLICT (lead_id) DO UPDATE SET warned_at = EXCLUDED.warned_at"#,
            )
            .bind(lead_id)
            .execute(&mut *tx)
            .await?;
            let recipients = unqualified_lead_recipients(&mut tx, created_by).await?;
            let stored = store_lead_retention_notices(
                &mut tx,
                &recipients,
                "lead_retention_archived_warning",
                "Archived lead will be deleted automatically",
                &format!(
                    "Kept past the retention period; deletion on {}.",
                    crate::app_time::date_of(delete_at).format("%Y-%m-%d")
                ),
                lead_id,
            )
            .await?;
            tx.commit().await?;
            Ok::<_, sqlx::Error>(stored)
        }
        .await;
        match warned {
            Ok(stored) => publish_lead_retention_notices(state, lead_id, &stored).await,
            Err(error) => {
                tracing::error!(lead_id = %lead_id, %error, "Archived lead warning failed");
            }
        }
    }
    Ok(())
}

pub async fn auto_purge_stale_archived(
    state: &crate::state::AppState,
) -> Result<LeadPurgeReport, sqlx::Error> {
    let retention_days = load_archived_lead_retention_days(&state.db).await;
    if let Err(error) = warn_about_stale_archived_leads(state, retention_days).await {
        tracing::error!(%error, "Archived lead warnings failed");
    }
    let kept_sql = format!(
        r#"SELECT l.id FROM leads l
           WHERE {ARCHIVED_LEAD_SUBJECT_SQL}
             AND {ARCHIVED_LEAD_AGE_SQL} < now() - make_interval(days => $1::int)
             AND {UNQUALIFIED_LEAD_INVOICED_SQL}"#
    );
    let candidates_sql = format!(
        r#"SELECT l.id, l.qualification_status FROM leads l
           WHERE {ARCHIVED_LEAD_SUBJECT_SQL}
             AND {ARCHIVED_LEAD_AGE_SQL} < now() - make_interval(days => $1::int)
             AND NOT {UNQUALIFIED_LEAD_INVOICED_SQL}
             AND NOT {LEAD_SIGNATURE_OPEN_SQL}
             AND EXISTS (
                 SELECT 1 FROM lead_archived_retention_warnings w
                 WHERE w.lead_id = l.id
                   AND w.warned_at >= {ARCHIVED_LEAD_AGE_SQL}
                   AND w.warned_at <= now() - make_interval(days => $3::int)
             )"#
    );
    let (kept, candidates) = tokio::try_join!(
        sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe::<&str>(&kept_sql))
            .bind(retention_days as i32)
            .bind(ANONYMIZED_FIRST_NAME)
            .fetch_all(&state.db),
        sqlx::query_as::<_, (Uuid, String)>(sqlx::AssertSqlSafe::<&str>(&candidates_sql))
            .bind(retention_days as i32)
            .bind(ANONYMIZED_FIRST_NAME)
            .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
            .fetch_all(&state.db),
    )?;
    for lead_id in kept {
        if let Err(error) = notify_unqualified_lead_purge_blocked(state, lead_id).await {
            tracing::warn!(lead_id = %lead_id, error = %error, "notify blocked lead purge");
        }
    }

    let mut portal_users_by_lead: std::collections::HashMap<Uuid, Vec<Uuid>> =
        std::collections::HashMap::new();
    if !candidates.is_empty() {
        let candidate_ids: Vec<Uuid> = candidates.iter().map(|(id, _)| *id).collect();
        let portal_rows = sqlx::query_as::<_, (Uuid, Uuid)>(
            r#"SELECT id AS lead_id, portal_user_id AS user_id
               FROM leads
               WHERE id = ANY($1::uuid[]) AND portal_user_id IS NOT NULL
               UNION
               SELECT lead_id, user_id
               FROM lead_portal_access
               WHERE lead_id = ANY($1::uuid[]) AND revoked_at IS NULL"#,
        )
        .bind(&candidate_ids)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        for (lead_id, user_id) in portal_rows {
            portal_users_by_lead
                .entry(lead_id)
                .or_default()
                .push(user_id);
        }
    }

    let mut report = LeadPurgeReport {
        retention_days,
        scanned: candidates.len() as u64,
        anonymized: 0,
        errors: 0,
    };

    for (lead_id, from_status) in candidates {
        let portal_users = portal_users_by_lead.remove(&lead_id).unwrap_or_default();
        match purge_lead_and_prospect(
            state,
            LeadPurge {
                lead_id,
                failed_from_status: Some(from_status.clone()),
                reason: "auto_purge_storage_limitation",
                system_note: Some("Auto-purged per cleanup_archived_leads_days retention"),
                processed_by: None,
                lead_audit: audit::domain_event(
                    "auto_purge_lead",
                    None,
                    "lead",
                    Some(lead_id),
                    json!({
                        "reason": "storage_limitation_retention",
                        "retention_days": retention_days,
                        "gdpr_article": "5(1)(e)",
                        "failed_from_status": from_status.clone(),
                    }),
                ),
                lifecycle: crate::routes::workflow_lifecycle::RecordEvent {
                    entity_type: "lead",
                    entity_id: lead_id,
                    from_stage: Some(from_status.as_str()),
                    to_stage: "deleted",
                    transition_kind: "deleted",
                    changed_by: None,
                    note: Some("auto_purge_storage_limitation"),
                    metadata: json!({
                        "resolution": "delete_anonymized",
                        "trigger": "retention_sweeper",
                        "retention_days": retention_days,
                    }),
                },
            },
        )
        .await
        {
            Ok((result, _)) if result.rows_affected() > 0 => {
                report.anonymized += 1;
                let _ = sqlx::query("DELETE FROM lead_attachments WHERE lead_id = $1")
                    .bind(lead_id)
                    .execute(&state.db)
                    .await;
                crate::realtime::publish_lead_event(
                    state,
                    None,
                    LEAD_PURGED_EVENT,
                    lead_id,
                    json!({ "reason": "archived_lead_retention" }),
                )
                .await;
                crate::realtime::publish_lead_portal_access_ended(
                    state,
                    lead_id,
                    portal_users,
                    "lead_purged",
                )
                .await;
            }
            Ok(_) => {}
            Err(e) => {
                tracing::error!(
                    lead_id = %lead_id,
                    error = %e,
                    "Auto-purge anonymisation failed"
                );
                report.errors += 1;
            }
        }
    }

    Ok(report)
}
