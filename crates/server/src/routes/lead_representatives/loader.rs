use super::*;

pub(crate) async fn load(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Loaded>, sqlx::Error> {
    load_on(conn, lead_id, crate::app_time::today()).await
}

pub(crate) async fn load_on(
    conn: &mut PgConnection,
    lead_id: Uuid,
    on: NaiveDate,
) -> Result<Option<Loaded>, sqlx::Error> {
    let Some(lead) = sqlx::query(
        r#"SELECT l.date_of_birth, l.trusted_contacts, l.repeat_patient_id,
                  g.has_representative, g.under_guardianship, g.custody,
                  g.sole_custodian_contact_id,
                  COALESCE(g.custody_set_by_staff, false) AS custody_set_by_staff,
                  (l.converted_patient_id IS NOT NULL
                   OR EXISTS (SELECT 1 FROM lead_risk_assessments ra WHERE ra.lead_id=l.id AND 'G'=ANY(ra.requested_blocks))
                   OR EXISTS (SELECT 1 FROM framework_contracts fc WHERE fc.lead_id=l.id)
                   OR EXISTS (SELECT 1 FROM documents d WHERE (d.lead_id=l.id OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id=l.id))
                       AND d.status='active' AND d.file_deleted_at IS NULL
                       AND d.generated_template_id IN ('framework_contract','single_order'))
                  ) AS document_stage
           FROM leads l
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
           WHERE l.id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let mut rows: HashMap<Uuid, Extras> = sqlx::query(
        r#"SELECT r.*, u.name AS id_data_entered_by_name
               FROM lead_representatives r
               LEFT JOIN users u ON u.id = r.id_data_entered_by
               WHERE r.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .filter_map(|row| {
        Some((
            row.try_get::<Uuid, _>("contact_id").ok()?,
            Extras::from_row(row),
        ))
    })
    .collect();
    let contacts = lead
        .try_get::<Option<Value>, _>("trusted_contacts")
        .ok()
        .flatten()
        .and_then(|contacts| contacts.as_array().cloned())
        .unwrap_or_default();
    let logins: Vec<(Uuid, Uuid)> = if contacts.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            r#"SELECT trusted_contact_id, user_id
               FROM lead_portal_access
               WHERE lead_id = $1 AND kind = 'guardian' AND revoked_at IS NULL
                 AND trusted_contact_id IS NOT NULL
               ORDER BY created_at, id"#,
        )
        .bind(lead_id)
        .fetch_all(&mut *conn)
        .await?
    };
    let uploads = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.representative_id, u.created_at, u.reviewed_at,
                  u.uploaded_by, u.access_kind, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                  d.patient_id, d.signed_at,
                  COALESCE(u.kind = 'representative_identity' AND u.created_at <=
                    (SELECT r.id_data_entered_at FROM lead_representatives r
                     WHERE r.lead_id = u.lead_id AND r.contact_id = u.representative_id), false) AS identity_in_use,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1
             AND u.representative_id IS NOT NULL
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           ORDER BY u.created_at, u.document_id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .filter_map(|row| {
        let reviewed = intake::upload_taken_over(row);
        let moved = row
            .try_get::<Option<Uuid>, _>("patient_id")
            .ok()
            .flatten()
            .is_some();
        Some(Upload {
            document_id: row.try_get("document_id").ok()?,
            representative_id: row
                .try_get::<Option<Uuid>, _>("representative_id")
                .ok()
                .flatten()?,
            kind: row.try_get("kind").ok()?,
            file_name: intake::upload_file_name(row),
            size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
            mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
            uploaded_at: row.try_get::<DateTime<Utc>, _>("created_at").ok(),
            uploaded_by: row.try_get::<Uuid, _>("uploaded_by").ok(),
            by_staff: row
                .try_get::<String, _>("access_kind")
                .is_ok_and(|kind| kind == ACCESS_STAFF),
            reviewed,
            locked: reviewed
                || moved
                || row.try_get::<bool, _>("shared").unwrap_or(true)
                || row.try_get::<bool, _>("in_review").unwrap_or(true),
            from_patient_record: false,
            from_earlier_request: false,
            from_other_request: false,
        })
    })
    .collect();
    let mut uploads: Vec<Upload> = uploads;
    let stored_ids: Vec<Uuid> = rows.keys().copied().collect();
    let mut effective_contacts = contacts.clone();
    if !contacts.is_empty() {
        for identity in crate::services::lead_guardian_identity::load_on(conn, lead_id, on).await? {
            let Some(id) = identity.contact_id else {
                continue;
            };
            if let Some(contact) = effective_contacts
                .iter_mut()
                .find(|contact| entry_id(contact) == Some(id))
            {
                *contact = identity.contact;
            }
            if let Ok(mut effective) = serde_json::from_value::<Extras>(identity.extras) {
                if let Some(stored) = rows.get(&id) {
                    effective.contact_origin = stored.contact_origin.clone();
                    effective.country_questions = stored.country_questions.clone();
                    effective.id_data_entered_at = stored.id_data_entered_at;
                    effective.id_data_entered_by_name = stored.id_data_entered_by_name.clone();
                    effective.id_data_client_at = stored.id_data_client_at;
                    effective.cabinet_email = stored.cabinet_email.clone();
                } else {
                    effective.contact_origin = ORIGIN_STAFF.to_string();
                }
                rows.insert(id, effective);
            }
        }
    }
    let answers = Answers {
        has_representative: lead
            .try_get::<Option<bool>, _>("has_representative")
            .ok()
            .flatten(),
        under_guardianship: lead
            .try_get::<Option<bool>, _>("under_guardianship")
            .ok()
            .flatten(),
        custody: lead.try_get::<Option<String>, _>("custody").ok().flatten(),
        sole_custodian: lead
            .try_get::<Option<Uuid>, _>("sole_custodian_contact_id")
            .ok()
            .flatten(),
    };
    let minor = crate::routes::leads::is_minor_on(
        lead.try_get::<Option<NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten(),
        on,
    );
    let mut representatives = resolve(minor, &effective_contacts, &rows, &logins, &answers);
    for person in &mut representatives {
        person.has_data = stored_ids.contains(&person.id);
    }
    for person in &representatives {
        if uploads
            .iter()
            .any(|upload| upload.representative_id == person.id && upload.kind == UPLOAD_IDENTITY)
        {
            continue;
        }
        let Some(patient_id) = effective_contacts
            .iter()
            .find(|contact| entry_id(contact) == Some(person.id))
            .and_then(|contact| contact.get("related_patient_id"))
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id.trim()).ok())
        else {
            continue;
        };
        let documents = sqlx::query(
            r#"SELECT d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type, d.created_at
               FROM documents d
               WHERE d.patient_id = $1
                 AND (d.art = 'identity' OR d.compliance_kind = 'identity')
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
               ORDER BY d.created_at DESC, d.id
               LIMIT 1"#,
        )
        .bind(patient_id)
        .fetch_all(&mut *conn)
        .await?;
        for row in &documents {
            let Ok(document_id) = row.try_get::<Uuid, _>("id") else {
                continue;
            };
            uploads.push(Upload {
                document_id,
                representative_id: person.id,
                kind: UPLOAD_IDENTITY.to_string(),
                file_name: row
                    .try_get::<Option<String>, _>("original_filename")
                    .ok()
                    .flatten()
                    .or_else(|| row.try_get::<Option<String>, _>("auto_name").ok().flatten()),
                size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                uploaded_at: row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                uploaded_by: None,
                by_staff: true,
                reviewed: true,
                locked: true,
                from_patient_record: true,
                from_earlier_request: false,
                from_other_request: false,
            });
        }
    }
    let repeat_patient_id = lead
        .try_get::<Option<Uuid>, _>("repeat_patient_id")
        .ok()
        .flatten();
    if let Some(repeat_patient_id) = repeat_patient_id {
        for person in &representatives {
            if uploads.iter().any(|upload| {
                upload.representative_id == person.id && upload.kind == UPLOAD_IDENTITY
            }) {
                continue;
            }
            let Some(number) = person.extras.id_document_number.as_deref() else {
                continue;
            };
            if person.extras.id_valid_until.is_some_and(|date| date < on) {
                continue;
            }
            let earlier = sqlx::query(
                r#"SELECT d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                          u.created_at, u.access_kind
                   FROM patient_relations rel
                   JOIN leads e ON e.id <> $1
                        AND (e.converted_patient_id = $2 OR e.repeat_patient_id = $2)
                        AND e.qualification_status <> 'deleted'
                   JOIN lead_representatives er ON er.lead_id = e.id
                        AND er.contact_id IN (rel.id, rel.source_contact_id)
                   JOIN lead_portal_uploads u ON u.lead_id = e.id
                        AND u.representative_id = er.contact_id
                        AND u.kind = 'representative_identity'
                        AND u.withdrawn_at IS NULL
                   JOIN documents d ON d.id = u.document_id
                   WHERE rel.id = $3 AND rel.patient_id = $2
                     AND d.status = 'active' AND d.file_deleted_at IS NULL
                     AND NOT er.id_document_unreadable
                     -- Staff took the copy over on the earlier request, or
                     -- that request was converted with it: the conversion
                     -- needs the parents' copies, so a copy the parent
                     -- uploaded in the cabinet counts as checked then (QA
                     -- final-B F-B1 2026-11-13).
                     AND (u.reviewed_at IS NOT NULL OR d.signed_at IS NOT NULL
                          OR e.converted_patient_id IS NOT NULL
                          OR (er.id_data_entered_at IS NOT NULL
                              AND u.created_at <= er.id_data_entered_at))
                     -- The copy of the same document, still valid.
                     AND upper(regexp_replace(er.id_document_number, '\s', '', 'g'))
                         = upper(regexp_replace($4, '\s', '', 'g'))
                     AND (er.id_valid_until IS NULL OR er.id_valid_until >= $5)
                   ORDER BY u.created_at DESC, d.id
                   LIMIT 1"#,
            )
            .bind(lead_id)
            .bind(repeat_patient_id)
            .bind(person.id)
            .bind(number)
            .bind(on)
            .fetch_optional(&mut *conn)
            .await?;
            let Some(row) = earlier else {
                continue;
            };
            let Ok(document_id) = row.try_get::<Uuid, _>("id") else {
                continue;
            };
            uploads.push(Upload {
                document_id,
                representative_id: person.id,
                kind: UPLOAD_IDENTITY.to_string(),
                file_name: row
                    .try_get::<Option<String>, _>("original_filename")
                    .ok()
                    .flatten()
                    .or_else(|| row.try_get::<Option<String>, _>("auto_name").ok().flatten()),
                size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                uploaded_at: row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                uploaded_by: None,
                by_staff: row
                    .try_get::<String, _>("access_kind")
                    .is_ok_and(|kind| kind == ACCESS_STAFF),
                reviewed: true,
                locked: true,
                from_patient_record: false,
                from_earlier_request: true,
                from_other_request: false,
            });
        }
    }
    for person in &representatives {
        if person.login_user_ids.is_empty()
            || uploads.iter().any(|upload| {
                upload.representative_id == person.id && upload.kind == UPLOAD_IDENTITY
            })
        {
            continue;
        }
        let min_uploaded_at = min_reused_upload_time(
            person.extras.id_data_entered_at,
            person.extras.id_document_unreadable,
            person.extras.id_valid_until,
            on,
        );
        uploads.extend(
            load_identity_from_other_requests(
                conn,
                lead_id,
                person.id,
                &person.login_user_ids,
                on,
                min_uploaded_at,
            )
            .await?,
        );
    }
    Ok(Some(Loaded {
        document_stage: lead.try_get("document_stage").unwrap_or(false),
        custody_set_by_staff: answers.custody.is_some()
            && lead.try_get("custody_set_by_staff").unwrap_or(false),
        representation: Representation {
            minor,
            answers,
            representatives,
        },
        uploads,
        contacts,
        rows,
    }))
}

pub(crate) fn min_reused_upload_time(
    id_data_entered_at: Option<DateTime<Utc>>,
    unreadable: bool,
    valid_until: Option<NaiveDate>,
    on: NaiveDate,
) -> Option<DateTime<Utc>> {
    let entered_at = id_data_entered_at?;
    if unreadable || valid_until.is_some_and(|date| date < on) {
        Some(entered_at)
    } else {
        None
    }
}

pub(super) async fn load_identity_from_other_requests(
    conn: &mut PgConnection,
    lead_id: Uuid,
    representative_id: Uuid,
    login_user_ids: &[Uuid],
    on: NaiveDate,
    min_uploaded_at: Option<DateTime<Utc>>,
) -> Result<Vec<Upload>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT source.source_lead_id, source.source_rep_id, source.id,
                  source.original_filename, source.auto_name, source.file_size,
                  source.mime_type, source.uploaded_at, source.uploaded_by,
                  source.by_staff, source.reviewed
           FROM (
               SELECT other.id AS source_lead_id, NULL::uuid AS source_rep_id,
                      d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                      u.created_at AS uploaded_at, u.uploaded_by,
                      (u.access_kind = 'staff') AS by_staff,
                      (u.reviewed_at IS NOT NULL OR d.signed_at IS NOT NULL
                       OR (g.id_data_entered_at IS NOT NULL
                           AND u.created_at <= g.id_data_entered_at)) AS reviewed
               FROM leads other
               JOIN lead_portal_uploads u ON u.lead_id = other.id
                    AND u.kind = 'identity'
                    AND u.withdrawn_at IS NULL
               JOIN documents d ON d.id = u.document_id
               LEFT JOIN lead_gwg_declarations g ON g.lead_id = other.id
               WHERE other.id <> $1
                 AND other.portal_user_id = ANY($2)
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
                 AND NOT (other.date_of_birth IS NOT NULL
                          AND other.date_of_birth > ($3::date - INTERVAL '18 years'))
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
                 AND NOT (
                     g.id_data_entered_at IS NOT NULL
                     AND u.created_at <= g.id_data_entered_at
                     AND (u.reviewed_at IS NULL OR u.reviewed_at <= g.id_data_entered_at)
                     AND (COALESCE(g.id_document_unreadable, false)
                          OR (g.id_valid_until IS NOT NULL AND g.id_valid_until < $3))
                 )
                 AND NOT (
                     g.id_valid_until IS NOT NULL AND g.id_valid_until < $3
                     AND (g.id_data_entered_at IS NULL OR u.created_at <= g.id_data_entered_at)
                 )

               UNION ALL

               SELECT other.id AS source_lead_id, NULL::uuid AS source_rep_id,
                      d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                      d.created_at AS uploaded_at, NULL::uuid AS uploaded_by,
                      true AS by_staff,
                      (d.signed_at IS NOT NULL
                       OR (g.id_data_entered_at IS NOT NULL
                           AND d.created_at <= g.id_data_entered_at)) AS reviewed
               FROM leads other
               JOIN documents d ON d.lead_id = other.id
               LEFT JOIN lead_gwg_declarations g ON g.lead_id = other.id
               WHERE other.id <> $1
                 AND other.portal_user_id = ANY($2)
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
                 AND NOT (other.date_of_birth IS NOT NULL
                          AND other.date_of_birth > ($3::date - INTERVAL '18 years'))
                 AND (d.art = 'identity' OR d.compliance_kind = 'identity')
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
                 AND NOT EXISTS (SELECT 1 FROM lead_portal_uploads u WHERE u.document_id = d.id)
                 AND NOT COALESCE(g.id_document_unreadable, false)
                 AND (g.id_valid_until IS NULL OR g.id_valid_until >= $3)

               UNION ALL

               SELECT other.id AS source_lead_id, u.representative_id AS source_rep_id,
                      d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                      u.created_at AS uploaded_at, u.uploaded_by,
                      (u.access_kind = 'staff') AS by_staff,
                      (u.reviewed_at IS NOT NULL OR d.signed_at IS NOT NULL
                       OR (er.id_data_entered_at IS NOT NULL
                           AND u.created_at <= er.id_data_entered_at)) AS reviewed
               FROM lead_portal_access a
               JOIN leads other ON other.id = a.lead_id
               JOIN lead_portal_uploads u ON u.lead_id = a.lead_id
                    AND u.representative_id = a.trusted_contact_id
                    AND u.kind = 'representative_identity'
                    AND u.withdrawn_at IS NULL
               JOIN documents d ON d.id = u.document_id
               LEFT JOIN lead_representatives er
                    ON er.lead_id = u.lead_id AND er.contact_id = u.representative_id
               WHERE a.lead_id <> $1
                 AND a.user_id = ANY($2)
                 AND a.kind = 'guardian'
                 AND a.revoked_at IS NULL
                 AND a.trusted_contact_id IS NOT NULL
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
                 AND NOT (
                     er.id_data_entered_at IS NOT NULL
                     AND u.created_at <= er.id_data_entered_at
                     AND (u.reviewed_at IS NULL OR u.reviewed_at <= er.id_data_entered_at)
                     AND (COALESCE(er.id_document_unreadable, false)
                          OR (er.id_valid_until IS NOT NULL AND er.id_valid_until < $3))
                 )
                 AND NOT (
                     er.id_valid_until IS NOT NULL AND er.id_valid_until < $3
                     AND (er.id_data_entered_at IS NULL OR u.created_at <= er.id_data_entered_at)
                 )
           ) source
           WHERE ($4::timestamptz IS NULL OR source.uploaded_at > $4)
           ORDER BY source.reviewed DESC, source.uploaded_at DESC, source.id"#,
    )
    .bind(lead_id)
    .bind(login_user_ids)
    .bind(on)
    .bind(min_uploaded_at)
    .fetch_all(&mut *conn)
    .await?;
    let Some(first) = rows.first() else {
        return Ok(Vec::new());
    };
    let winning_source = (
        first.try_get::<Uuid, _>("source_lead_id")?,
        first.try_get::<Option<Uuid>, _>("source_rep_id")?,
    );
    let mut selected: Vec<Upload> = rows
        .iter()
        .filter(|row| {
            row.try_get::<Uuid, _>("source_lead_id").ok() == Some(winning_source.0)
                && row
                    .try_get::<Option<Uuid>, _>("source_rep_id")
                    .ok()
                    .flatten()
                    == winning_source.1
        })
        .filter_map(|row| {
            Some(Upload {
                document_id: row.try_get("id").ok()?,
                representative_id,
                kind: UPLOAD_IDENTITY.to_string(),
                file_name: row
                    .try_get::<Option<String>, _>("original_filename")
                    .ok()
                    .flatten()
                    .or_else(|| row.try_get::<Option<String>, _>("auto_name").ok().flatten()),
                size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                uploaded_at: row.try_get::<DateTime<Utc>, _>("uploaded_at").ok(),
                uploaded_by: row.try_get::<Option<Uuid>, _>("uploaded_by").ok().flatten(),
                by_staff: row.try_get::<bool, _>("by_staff").unwrap_or(false),
                reviewed: row.try_get::<bool, _>("reviewed").unwrap_or(false),
                locked: true,
                from_patient_record: false,
                from_earlier_request: false,
                from_other_request: true,
            })
        })
        .collect();
    selected.sort_by_key(|upload| (upload.uploaded_at, upload.document_id));
    Ok(selected)
}

pub(crate) fn payer_same_person(
    representation: &Representation,
    payer: Option<&lead_payer::Declaration>,
) -> Option<Uuid> {
    if !representation.minor {
        return None;
    }
    if let Some(declared) = payer.filter(|payer| payer.is_representative()) {
        return declared
            .payer_representative_id
            .and_then(|id| representation.find(id))
            .filter(|person| person.slot.is_some())
            .map(|person| person.id);
    }
    let payer = payer.filter(|payer| payer.is_third_party() && !payer.is_organisation())?;
    let address = |value: Option<&str>| {
        value
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
    };
    let payer_email = address(payer.email.as_deref());
    representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .find(
            |person| match (&payer_email, address(person.email.as_deref())) {
                (Some(payer_email), Some(email)) => *payer_email == email,
                _ => {
                    same_person_name(
                        payer.first_name.as_deref().unwrap_or_default(),
                        &person.first_name,
                    ) && same_person_name(
                        payer.last_name.as_deref().unwrap_or_default(),
                        &person.last_name,
                    ) && payer.date_of_birth.is_some()
                        && payer.date_of_birth == person.date_of_birth
                }
            },
        )
        .map(|person| person.id)
}

pub(crate) fn subject_of(representative_id: Uuid) -> String {
    format!("representative:{representative_id}")
}

pub(crate) fn subject_representative(subject: &str) -> Option<Uuid> {
    Uuid::parse_str(subject.trim().strip_prefix("representative:")?.trim()).ok()
}
