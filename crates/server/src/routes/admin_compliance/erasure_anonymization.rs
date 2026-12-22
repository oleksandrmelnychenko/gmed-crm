use super::*;

pub(crate) async fn anonymize_patient_identity(
    executor: impl sqlx::PgExecutor<'_>,
    patient_id: Uuid,
    anon: &str,
    legal_status_patch: Value,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        r#"WITH removed_login_emails AS (
               DELETE FROM portal_login_emails WHERE patient_id = $1
           ), removed_custom_values AS (
               DELETE FROM custom_field_values WHERE entity_id = $1
                  AND field_id IN (SELECT id FROM custom_fields WHERE entity_type = 'patient')
           ), removed_consent_choices AS (
               -- The patient's own consent changes name trusted persons.
               DELETE FROM consent_form_choices WHERE patient_id = $1
                  AND source IN ('patient_staff', 'patient_portal')
           )
           UPDATE patients
           SET patient_id = $2,
               title = NULL,
               first_name = $2,
               last_name = $2,
               birth_date = DATE '1900-01-01',
               gender = 'diverse',
               nationality = NULL,
               residence_country = NULL,
               languages = '{}',
               functional_labels = '{}',
               phone_primary = NULL,
               phone_secondary = NULL,
               email = NULL,
               address_supplement = NULL,
               address_street = NULL,
               address_city = NULL,
               address_zip = NULL,
               address_country = NULL,
               insurance_provider = NULL,
               insurance_number = NULL,
               insurance_type = NULL,
               emergency_contact_name = NULL,
               emergency_contact_phone = NULL,
               emergency_contact_relation = NULL,
               notes = NULL,
               passport_number = NULL,
               passport_expiry = NULL,
               clinical_warnings = NULL,
               intake_profile = '{}'::jsonb,
               lead_snapshot = '{}'::jsonb,
               is_active = false,
               -- is_active is dual-written with the lifecycle: an erased
               -- file is no longer an active one.
               lifecycle_status = CASE WHEN lifecycle_status = 'active' THEN 'inactive'
                                       ELSE lifecycle_status END,
               inactive_since = CASE WHEN lifecycle_status IN ('active', 'inactive')
                                     THEN COALESCE(inactive_since, now())
                                     ELSE inactive_since END,
               legal_status = COALESCE(legal_status, '{}'::jsonb) || $3,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(anon)
    .bind(legal_status_patch)
    .execute(executor)
    .await
}

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub(super) struct ErasedRelations {
    pub(super) removed: u64,
    pub(super) kept_for_business_records: u64,
    pub(super) linked_removed: u64,
    pub(super) linked_kept: u64,
}

pub(super) const RELATION_NAMED_BY_BUSINESS_RECORD_SQL: &str = r#"(
    EXISTS (SELECT 1 FROM invoices invoice
            WHERE invoice.payer_patient_relation_id = relation.id)
    OR EXISTS (SELECT 1 FROM orders o
               WHERE o.payer_patient_relation_id = relation.id
                  OR relation.id = ANY(o.contracting_relation_ids))
    OR EXISTS (SELECT 1 FROM framework_contracts contract
               WHERE relation.id = ANY(contract.contracting_relation_ids))
)"#;

pub(super) async fn erase_patient_relations_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<ErasedRelations, sqlx::Error> {
    let kept: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT relation.id
           FROM patient_relations relation
           WHERE relation.patient_id = $1
             AND {RELATION_NAMED_BY_BUSINESS_RECORD_SQL}
           FOR UPDATE OF relation"#
    )))
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let linked_kept: Vec<(Uuid, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT relation.id,
                  EXISTS (SELECT 1 FROM invoices invoice
                          WHERE invoice.payer_patient_relation_id = relation.id
                            AND invoice.released_at IS NOT NULL) AS frozen
           FROM patient_relations relation
           WHERE relation.related_patient_id = $1
             AND relation.patient_id <> $1
             AND {RELATION_NAMED_BY_BUSINESS_RECORD_SQL}
           FOR UPDATE OF relation"#
    )))
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let linked_kept_ids: Vec<Uuid> = linked_kept.iter().map(|(id, _)| *id).collect();
    let linked_frozen_ids: Vec<Uuid> = linked_kept
        .iter()
        .filter(|(_, frozen)| *frozen)
        .map(|(id, _)| *id)
        .collect();
    let linked_removed_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"DELETE FROM patient_relations
           WHERE related_patient_id = $1
             AND patient_id <> $1
             AND NOT (id = ANY($2))
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(&linked_kept_ids)
    .fetch_all(&mut **tx)
    .await?;
    let linked_kept_count = sqlx::query(
        r#"UPDATE patient_relations
           SET phone = NULL,
               notes = NULL,
               is_emergency_contact = false,
               is_default_payer = false,
               related_patient_id = CASE WHEN id = ANY($2) THEN related_patient_id END
           WHERE id = ANY($1)"#,
    )
    .bind(&linked_kept_ids)
    .bind(&linked_frozen_ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    crate::sanctions::screening::purge_for_relations_in_tx(tx, &linked_removed_ids).await?;
    let removed =
        sqlx::query("DELETE FROM patient_relations WHERE patient_id = $1 AND NOT (id = ANY($2))")
            .bind(patient_id)
            .bind(&kept)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    let kept_for_business_records = sqlx::query(
        r#"UPDATE patient_relations
           SET phone = NULL,
               notes = NULL,
               is_emergency_contact = false,
               is_default_payer = false
           WHERE id = ANY($1)"#,
    )
    .bind(&kept)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(ErasedRelations {
        removed,
        kept_for_business_records,
        linked_removed: linked_removed_ids.len() as u64,
        linked_kept: linked_kept_count,
    })
}

pub(super) async fn erase_patient_task_attachments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    actor_id: Uuid,
) -> Result<(u64, Vec<String>), sqlx::Error> {
    const NEUTRAL_NAME: &str =
        r#"'erased-file' || COALESCE(substring(file_name from '\.[A-Za-z0-9]{1,8}$'), '')"#;
    let task_filter = r#"task_id IN (
               SELECT id FROM tasks
               WHERE patient_id = $1
                  OR appointment_id IN (SELECT id FROM appointments WHERE patient_id = $1)
                  OR order_id IN (SELECT id FROM orders WHERE patient_id = $1))"#;
    let storage_keys: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"UPDATE concierge_operational_task_attachments
           SET deleted_at = now(), deleted_by = $2, file_name = {NEUTRAL_NAME}
           WHERE {task_filter} AND deleted_at IS NULL
           RETURNING storage_key"#
    )))
    .bind(patient_id)
    .bind(actor_id)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE concierge_operational_task_attachments
           SET file_name = {NEUTRAL_NAME}
           WHERE {task_filter} AND deleted_at IS NOT NULL
             AND file_name <> {NEUTRAL_NAME}"#
    )))
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    let deleted = storage_keys.len() as u64;
    Ok((
        deleted,
        storage_keys
            .into_iter()
            .filter(|key| !key.trim().is_empty())
            .collect(),
    ))
}

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub(super) struct ErasedOrderIntakeFacts {
    pub(super) order_intakes: u64,
    pub(super) fact_reviews: u64,
    pub(super) document_contexts: u64,
}

pub(super) async fn erase_order_intake_facts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<ErasedOrderIntakeFacts, sqlx::Error> {
    use crate::routes::order_intakes::{erase_personal_data, erase_personal_facts};

    #[derive(sqlx::FromRow)]
    struct StoredIntake {
        order_id: Uuid,
        data: Value,
        prepared_data: Option<Value>,
        baseline_facts: Value,
        confirmed_facts: Option<Value>,
        confirmation_snapshot: Option<Value>,
    }

    let mut erased = ErasedOrderIntakeFacts::default();
    let intakes: Vec<StoredIntake> = sqlx::query_as(
        r#"SELECT intake.order_id, intake.data, intake.prepared_data, intake.baseline_facts,
                  intake.confirmed_facts, intake.confirmation_snapshot
           FROM order_intakes intake
           JOIN orders o ON o.id = intake.order_id
           WHERE o.patient_id = $1
           FOR UPDATE OF intake"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    for intake in intakes {
        let StoredIntake {
            order_id,
            mut data,
            prepared_data: mut prepared,
            baseline_facts: mut baseline,
            confirmed_facts: mut confirmed,
            confirmation_snapshot: mut snapshot,
        } = intake;
        let mut changed = erase_personal_data(&mut data);
        changed |= prepared.as_mut().is_some_and(erase_personal_data);
        changed |= erase_personal_facts(&mut baseline);
        changed |= confirmed.as_mut().is_some_and(erase_personal_facts);
        changed |= snapshot.as_mut().is_some_and(erase_personal_data);
        if !changed {
            continue;
        }
        sqlx::query(
            r#"UPDATE order_intakes
               SET data = $2, prepared_data = $3, baseline_facts = $4,
                   confirmed_facts = $5, confirmation_snapshot = $6
               WHERE order_id = $1"#,
        )
        .bind(order_id)
        .bind(&data)
        .bind(&prepared)
        .bind(&baseline)
        .bind(&confirmed)
        .bind(&snapshot)
        .execute(&mut **tx)
        .await?;
        erased.order_intakes += 1;
    }

    let reviews: Vec<(Uuid, Value, Value)> = sqlx::query_as(
        r#"SELECT review.id, review.before_facts, review.after_facts
           FROM order_intake_fact_reviews review
           JOIN orders o ON o.id = review.order_id
           WHERE o.patient_id = $1
           FOR UPDATE OF review"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    for (review_id, mut before, mut after) in reviews {
        let changed = erase_personal_facts(&mut before) | erase_personal_facts(&mut after);
        if !changed {
            continue;
        }
        sqlx::query(
            "UPDATE order_intake_fact_reviews SET before_facts = $2, after_facts = $3 WHERE id = $1",
        )
        .bind(review_id)
        .bind(&before)
        .bind(&after)
        .execute(&mut **tx)
        .await?;
        erased.fact_reviews += 1;
    }

    let contexts: Vec<(Uuid, Value)> = sqlx::query_as(
        r#"SELECT d.id, d.order_intake_context
           FROM documents d
           WHERE d.order_intake_context IS NOT NULL
             AND (d.patient_id = $1
                  OR d.order_id IN (SELECT o.id FROM orders o WHERE o.patient_id = $1))
           FOR UPDATE OF d"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    for (document_id, mut context) in contexts {
        if !erase_personal_data(&mut context) {
            continue;
        }
        sqlx::query("UPDATE documents SET order_intake_context = $2 WHERE id = $1")
            .bind(document_id)
            .bind(&context)
            .execute(&mut **tx)
            .await?;
        erased.document_contexts += 1;
    }
    Ok(erased)
}

pub(super) async fn anonymize_patient_record_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    message_keys: &crate::crypto::KeyRegistry,
    patient_id: Uuid,
    request_id: Uuid,
    actor_id: Uuid,
) -> Result<PrivacyExecutionOutcome, axum::response::Response> {
    let anon = format!("ANON-{}", &patient_id.to_string()[..8]);
    let anonymized_at = Utc::now();
    let failed = |e: sqlx::Error, step: &'static str| {
        tracing::error!(error = %e, patient_id = %patient_id, step, "patient erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    };

    let running_retention = sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        r#"SELECT CASE WHEN clinical_retention_until > now()
                       THEN clinical_retention_until END
           FROM patients
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| failed(e, "lock patient"))?
    .flatten();
    if let Some(retention_until) = running_retention {
        return Err(erasure_blocked_by_retention(retention_until));
    }
    let open_business = load_open_business_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "check open orders and invoices"))?;
    if !open_business.is_empty() {
        return Err(erasure_blocked_by_open_business(&open_business));
    }
    let notified_name = sqlx::query_scalar::<_, String>(
        "SELECT LOWER(BTRIM(concat_ws(' ', first_name, last_name))) FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| failed(e, "load patient name"))?;
    let mut scrubbed_free_text = scrub_patient_free_text_in_tx(tx, message_keys, patient_id, &anon)
        .await
        .map_err(|e| failed(e, "scrub tasks and appointments"))?;
    let (task_attachments_deleted, task_attachment_files) =
        erase_patient_task_attachments_in_tx(tx, patient_id, actor_id)
            .await
            .map_err(|e| failed(e, "erase task attachments"))?;
    scrubbed_free_text.task_attachments_deleted = task_attachments_deleted;

    let update = anonymize_patient_identity(
        &mut **tx,
        patient_id,
        &anon,
        json!({
            "processing_restricted": false,
            "anonymized_at": anonymized_at.to_rfc3339(),
            "anonymized_request_id": request_id.to_string(),
            "anonymized_by": actor_id.to_string(),
            "privacy_request_status": "completed",
        }),
    )
    .await;

    if let Err(e) = update {
        tracing::error!(error = %e, patient_id = %patient_id, "anonymize patient");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        ));
    }

    let erased_relations = erase_patient_relations_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "erase patient relations"))?;
    let erased_order_intakes = erase_order_intake_facts_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "erase order preparation facts"))?;

    if let Err(e) = crate::sanctions::screening::purge_for_patient_in_tx(tx, patient_id).await {
        tracing::error!(error = %e, patient_id = %patient_id, "remove sanctions hits during patient erasure");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        ));
    }

    let assignments_revoked = sqlx::query(
        "UPDATE patient_assignments SET revoked_at = now() WHERE patient_id = $1 AND revoked_at IS NULL",
    )
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke assignments during patient erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?
    .rows_affected();

    let consents_revoked = sqlx::query(
        "UPDATE consent_records SET revoked_at = $2 WHERE patient_id = $1 AND granted = true AND revoked_at IS NULL",
    )
    .bind(patient_id)
    .bind(anonymized_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke consents during patient erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?
    .rows_affected();

    let source_lead_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT l.id
           FROM leads l
           WHERE l.converted_patient_id = $1
              OR l.prospect_patient_id = $1
              OR l.repeat_patient_id = $1
              OR l.id = (SELECT source_lead_id FROM patients WHERE id = $1)"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load source leads for erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?;
    for lead_id in &source_lead_ids {
        let open_repeat_request: bool = sqlx::query_scalar(
            r#"SELECT EXISTS(
                   SELECT 1 FROM leads
                   WHERE id = $1
                     AND repeat_patient_id IS NOT NULL
                     AND failed_outcome_status = 'none')"#,
        )
        .bind(*lead_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| failed(e, "check open repeat request"))?;
        if open_repeat_request {
            crate::routes::orders::withdraw_lead_orders_in_tx(
                tx,
                *lead_id,
                actor_id,
                crate::routes::orders::LEAD_DELETED_CANCELLATION_REASON,
                "dsgvo_erasure",
            )
            .await?;
        }
        crate::routes::lead_portal_account::disable_for_lead_in_tx(tx, *lead_id, Some(actor_id))
            .await
            .map_err(|e| {
                tracing::error!(error = %e, lead_id = %lead_id, "purge source lead portal for erasure");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to anonymize patient")
            })?;
        crate::routes::leads::anonymize_lead_pii(
            tx,
            *lead_id,
            None,
            "dsgvo_erasure",
            None,
            Some(actor_id),
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, lead_id = %lead_id, "anonymize source lead for erasure");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to anonymize patient",
            )
        })?;
    }

    let erased_documents: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        r#"SELECT id, storage_key
           FROM documents
           WHERE patient_id = $1
             AND lower(concat_ws(' ', category, art)) !~
                 '(invoice|rechnung|kosten|payment|financ|contract|vertrag|order|auftrag)'
             -- Signed PDFs and signature evidence are the legal originals of
             -- contracts and consents; they follow the retention of the
             -- underlying contract (Art. 17 Abs. 3 lit. b, e DSGVO).
             AND NOT (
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
           FOR UPDATE"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| failed(e, "load patient documents"))?;
    let erased_document_ids: Vec<Uuid> = erased_documents.iter().map(|(id, _)| *id).collect();
    let mut erased_file_keys: Vec<String> = erased_documents
        .into_iter()
        .filter_map(|(_, key)| key.filter(|key| !key.trim().is_empty()))
        .collect();
    sqlx::query(
        r#"UPDATE documents
           SET status = 'archived',
               visibility = 'internal',
               storage_key = NULL,
               auto_name = COALESCE(NULLIF(btrim(art), ''), 'document'),
               original_filename = NULL,
               notes = NULL,
               source_person = NULL,
               addressee_person = NULL,
               order_intake_context = NULL,
               file_deleted_at = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                      THEN now() ELSE file_deleted_at END,
               file_deleted_by = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                      THEN $2 ELSE file_deleted_by END,
               file_delete_reason = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                         THEN 'dsgvo_erasure' ELSE file_delete_reason END
           WHERE id = ANY($1)"#,
    )
    .bind(&erased_document_ids)
    .bind(actor_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| failed(e, "erase patient documents"))?;
    let derived_content = crate::routes::documents::purge_document_derived_content_in_tx(
        tx,
        &erased_document_ids,
        Some(actor_id),
    )
    .await
    .map_err(|e| failed(e, "erase derived document content"))?;
    erased_file_keys.extend(derived_content.translated_document_files.iter().cloned());

    let removed_contacts = sqlx::query("DELETE FROM patient_contacts WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| failed(e, "remove patient contacts"))?
        .rows_affected();
    let removed_medication_plan_imports =
        sqlx::query("DELETE FROM patient_bmp_imports WHERE patient_id = $1")
            .bind(patient_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| failed(e, "remove medication plan imports"))?
            .rows_affected();
    let removed_notifications = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE (entity_type = 'patient' AND entity_id = $1)
              OR (entity_type = 'document' AND entity_id = ANY($2))
              OR (entity_type = 'lead' AND entity_id = ANY($3))
              OR (entity_type = 'recommendation' AND entity_id IN (
                      SELECT id FROM patient_recommendations WHERE patient_id = $1))
              OR (entity_type = 'order' AND entity_id IN (
                      SELECT id FROM orders WHERE patient_id = $1))
              OR (entity_type = 'case' AND entity_id IN (
                      SELECT id FROM cases WHERE patient_id = $1))
              OR (entity_type = 'invoice' AND entity_id IN (
                      SELECT id FROM invoices WHERE patient_id = $1))
              OR ($4 <> '' AND (
                      strpos(LOWER(title), $4) > 0
                      OR strpos(LOWER(COALESCE(body, '')), $4) > 0
                      OR strpos(LOWER(COALESCE(params::text, '')), $4) > 0))"#,
    )
    .bind(patient_id)
    .bind(&erased_document_ids)
    .bind(&source_lead_ids)
    .bind(&notified_name)
    .execute(&mut **tx)
    .await
    .map_err(|e| failed(e, "remove patient notifications"))?
    .rows_affected();
    let erased_imaging_files = crate::routes::imaging::delete_patient_imaging_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "remove medical images"))?;
    crate::routes::me_measurements::delete_self_measurements_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "remove own measurements"))?;
    let mut erased_video_calls =
        crate::video::privacy::delete_patient_calls_detailed_in_tx(tx, patient_id)
            .await
            .map_err(|e| failed(e, "remove video calls"))?;
    for lead_id in &source_lead_ids {
        let erased_lead_calls =
            crate::video::privacy::delete_lead_calls_detailed_in_tx(tx, *lead_id)
                .await
                .map_err(|e| failed(e, "remove source lead video calls"))?;
        erased_video_calls.deleted_calls += erased_lead_calls.deleted_calls;
        erased_video_calls
            .open_rooms
            .extend(erased_lead_calls.open_rooms);
        erased_video_calls
            .recording_storage_keys
            .extend(erased_lead_calls.recording_storage_keys);
    }
    let removed_video_calls = erased_video_calls.deleted_calls;

    let disabled_portal_accounts =
        disable_patient_portal_accounts_in_tx(tx, patient_id, &source_lead_ids)
            .await
            .map_err(|e| failed(e, "disable patient portal accounts"))?;
    let (redacted_messages, attachment_keys) =
        redact_patient_direct_messages(tx, patient_id, &disabled_portal_accounts).await?;

    let removed_attachments_count = attachment_keys.len() as u64;
    let erased_file_count = erased_file_keys.len();
    let mut cleanup_files = erased_file_keys;
    cleanup_files.extend(task_attachment_files);

    let audit_event = audit::domain_event(
        "dsgvo_anonymize",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "article": "Art. 17",
            "anonymized_to": anon,
            "request_id": request_id,
            "assignments_revoked": assignments_revoked,
            "consents_revoked": consents_revoked,
            "redacted_messages": redacted_messages,
            "removed_message_attachments": removed_attachments_count,
            "erased_document_files": erased_file_count,
            "erased_documents": erased_document_ids.len(),
            "erased_document_content": derived_content,
            "erased_relations": erased_relations,
            "erased_order_intake_facts": erased_order_intakes,
            "scrubbed_free_text": scrubbed_free_text,
            "removed_contacts": removed_contacts,
            "removed_medication_plan_imports": removed_medication_plan_imports,
            "removed_notifications": removed_notifications,
            "removed_video_calls": removed_video_calls,
            "removed_imaging_files": erased_imaging_files.len(),
            "disabled_portal_accounts": disabled_portal_accounts.len(),
            "anonymized_source_leads": source_lead_ids.len(),
        }),
    );

    tracing::warn!(admin = %actor_id, patient = %patient_id, "Patient anonymized (DSGVO Art. 17)");

    Ok(PrivacyExecutionOutcome {
        execution: json!({
            "mode": "erasure",
            "anonymized_name": anon,
            "anonymized_at": anonymized_at.to_rfc3339(),
            "assignments_revoked": assignments_revoked,
            "consents_revoked": consents_revoked,
            "redacted_messages": redacted_messages,
            "removed_message_attachments": removed_attachments_count,
            "erased_document_files": erased_file_count,
            "erased_documents": erased_document_ids.len(),
            "erased_document_content": derived_content,
            "erased_relations": erased_relations,
            "erased_order_intake_facts": erased_order_intakes,
            "scrubbed_free_text": scrubbed_free_text,
            "removed_contacts": removed_contacts,
            "removed_medication_plan_imports": removed_medication_plan_imports,
            "removed_notifications": removed_notifications,
            "removed_video_calls": removed_video_calls,
            "removed_imaging_files": erased_imaging_files.len(),
            "disabled_portal_accounts": disabled_portal_accounts.len(),
            "anonymized_source_leads": source_lead_ids.len(),
        }),
        post_commit_cleanup_files: cleanup_files,
        post_commit_chat_attachments: attachment_keys,
        post_commit_video_rooms: erased_video_calls.open_rooms,
        post_commit_video_recordings: erased_video_calls.recording_storage_keys,
        post_commit_imaging_files: erased_imaging_files,
        post_commit_audit_events: vec![audit_event],
        post_commit_patient_events: Vec::new(),
    })
}

pub(super) async fn disable_patient_portal_accounts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    source_lead_ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let accounts: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT u.id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND u.role = 'patient'
             AND NOT EXISTS (
                 SELECT 1 FROM patient_assignments other
                 WHERE other.user_id = u.id
                   AND other.patient_id <> $1
                   AND other.revoked_at IS NULL
             )
             AND NOT EXISTS (
                 SELECT 1 FROM leads l
                 WHERE l.portal_user_id = u.id
                   AND NOT (l.id = ANY($2))
                   AND l.qualification_status <> 'deleted'
             )
             AND NOT EXISTS (
                 SELECT 1 FROM lead_portal_access access
                 WHERE access.user_id = u.id
                   AND NOT (access.lead_id = ANY($2))
                   AND access.revoked_at IS NULL
             )"#,
    )
    .bind(patient_id)
    .bind(source_lead_ids)
    .fetch_all(&mut **tx)
    .await?;
    if accounts.is_empty() {
        return Ok(accounts);
    }
    let unusable_hash = crate::auth::password::hash_password_async(
        crate::auth::password_policy::generate_one_time_password(),
    )
    .await
    .map_err(|error| sqlx::Error::Protocol(format!("hash portal password: {error}")))?;
    sqlx::query(
        r#"UPDATE users
           SET email = 'deleted-patient-' || id::text || '@invalid',
               name = 'Deleted patient',
               phone = NULL,
               password_hash = $2,
               password_history = '[]'::jsonb,
               mfa_backup_codes = NULL,
               is_active = false,
               updated_at = now()
           WHERE id = ANY($1)"#,
    )
    .bind(&accounts)
    .bind(&unusable_hash)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE token_families SET is_revoked = true, revoked_reason = 'patient_erased'
         WHERE user_id = ANY($1) AND NOT is_revoked",
    )
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = ANY($1) AND status IN ('pending', 'approved')",
    )
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE lead_portal_access SET revoked_at = now(), revoked_reason = 'patient_erased'
         WHERE user_id = ANY($1) AND revoked_at IS NULL",
    )
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    Ok(accounts)
}

pub(super) async fn redact_patient_direct_messages(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    patient_user_ids: &[Uuid],
) -> Result<(u64, Vec<String>), axum::response::Response> {
    let attachment_rows = sqlx::query(
        r#"SELECT attachment_key
           FROM direct_messages
           WHERE (patient_id = $2
                  OR (patient_id IS NULL
                      AND (from_user = ANY($1) OR to_user = ANY($1))))
             AND attachment_key IS NOT NULL"#,
    )
    .bind(patient_user_ids)
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load patient message attachments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?;

    let redacted_messages = sqlx::query(
        r#"UPDATE direct_messages
           SET message = '[redacted due to DSGVO erasure]',
               message_ciphertext = NULL,
               message_nonce = NULL,
               encryption_key_id = NULL,
               e2e_algorithm = NULL,
               e2e_ciphertext = NULL,
               e2e_nonce = NULL,
               e2e_salt = NULL,
               sender_key_fingerprint = NULL,
               recipient_key_fingerprint = NULL,
               attachment_filename = NULL,
               attachment_mime = NULL,
               attachment_size = NULL,
               attachment_key = NULL,
               attachment_nonce = NULL,
               attachment_e2e_algorithm = NULL,
               attachment_e2e_nonce = NULL,
               attachment_e2e_salt = NULL,
               is_read = true,
               read_at = COALESCE(read_at, now()),
               redacted_at = now(),
               redaction_reason = 'dsgvo_erasure'
           WHERE (patient_id = $2
                  OR (patient_id IS NULL
                      AND (from_user = ANY($1) OR to_user = ANY($1))))
             AND redacted_at IS NULL"#,
    )
    .bind(patient_user_ids)
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "redact patient direct messages");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?
    .rows_affected();

    if let Err(e) = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'message_peer'
             AND kind IN ('direct_message', 'direct_message_attachment')
             AND (user_id = ANY($1) OR entity_id = ANY($1))"#,
    )
    .bind(patient_user_ids)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_id, "delete patient chat notifications during erasure");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        ));
    }

    let attachment_keys = attachment_rows
        .into_iter()
        .filter_map(|row| {
            row.try_get::<Option<String>, _>("attachment_key")
                .unwrap_or_default()
        })
        .collect();

    Ok((redacted_messages, attachment_keys))
}

pub(super) async fn remove_redacted_chat_attachments(
    patient_id: Uuid,
    attachment_keys: Vec<String>,
) -> u64 {
    let mut removed_attachments = 0_u64;
    for attachment_key in attachment_keys {
        let file_name_matches = std::path::Path::new(&attachment_key)
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value == attachment_key);
        if !file_name_matches {
            tracing::warn!(
                patient_id = %patient_id,
                attachment_key = %attachment_key,
                "refused unsafe redacted chat attachment path"
            );
            continue;
        }

        let path = std::path::Path::new(CHAT_UPLOAD_DIR).join(&attachment_key);
        match tokio::fs::remove_file(&path).await {
            Ok(_) => removed_attachments += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    patient_id = %patient_id,
                    attachment_key = %attachment_key,
                    "failed to remove redacted chat attachment"
                );
            }
        }
    }
    removed_attachments
}

pub(super) async fn revoke_third_party_consents_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    request_id: Uuid,
    actor_id: Uuid,
) -> Result<PrivacyExecutionOutcome, axum::response::Response> {
    let revoked_at = Utc::now();
    let revoked_rows = sqlx::query(
        r#"UPDATE consent_records
           SET revoked_at = $2
           WHERE patient_id = $1
             AND granted = true
             AND revoked_at IS NULL
             AND (expires_at IS NULL OR expires_at > now())
             AND consent_type IN (
                 'dsgvo_data_transfer',
                 'third_party_sharing',
                 'schweigepflicht_release'
             )
           RETURNING consent_type"#,
    )
    .bind(patient_id)
    .bind(revoked_at)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke third-party consents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke third-party consents",
        )
    })?;

    let mut revoked_types = Vec::new();
    for row in &revoked_rows {
        let consent_type = row.try_get::<String, _>("consent_type").unwrap_or_default();
        if !consent_type.is_empty() && !revoked_types.contains(&consent_type) {
            revoked_types.push(consent_type);
        }
    }

    let revoked_count = revoked_rows.len() as u64;
    let revoked_document_share_rows = sqlx::query(
        r#"UPDATE document_shares ds
           SET revoked_at = $2
           FROM documents d
           WHERE ds.document_id = d.id
             AND d.patient_id = $1
             AND ds.revoked_at IS NULL
             AND ds.shared_with_provider_id IS NOT NULL
           RETURNING ds.id, ds.document_id, ds.shared_with_provider_id"#,
    )
    .bind(patient_id)
    .bind(revoked_at)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke third-party document shares");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke third-party document shares",
        )
    })?;

    let revoked_document_share_count = revoked_document_share_rows.len() as u64;
    let mut revoked_document_ids = Vec::new();
    let mut revoked_provider_ids = Vec::new();
    let mut revoked_share_ids = Vec::new();
    for row in &revoked_document_share_rows {
        let share_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if share_id != Uuid::nil() && !revoked_share_ids.contains(&share_id) {
            revoked_share_ids.push(share_id);
        }

        let document_id = row
            .try_get::<Uuid, _>("document_id")
            .unwrap_or_else(|_| Uuid::nil());
        if document_id != Uuid::nil() && !revoked_document_ids.contains(&document_id) {
            revoked_document_ids.push(document_id);
        }

        let provider_id = row
            .try_get::<Option<Uuid>, _>("shared_with_provider_id")
            .unwrap_or_default()
            .unwrap_or_else(Uuid::nil);
        if provider_id != Uuid::nil() && !revoked_provider_ids.contains(&provider_id) {
            revoked_provider_ids.push(provider_id);
        }
    }

    let legal_status_payload = json!({
        "third_party_sharing_revoked_at": revoked_at.to_rfc3339(),
        "third_party_sharing_request_id": request_id.to_string(),
        "third_party_sharing_revoked_by": actor_id.to_string(),
        "third_party_document_shares_revoked_count": revoked_document_share_count,
    });

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(legal_status_payload)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "persist third-party revoke legal status");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist third-party revoke status",
        )
    })?;
    let legal_status_items_withdrawn = crate::routes::patients::withdraw_document_bound_items(
        &mut **tx,
        patient_id,
        &["dsgvo_data_transfer", "schweigepflicht_release"],
        revoked_at,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "untick the legal status after a third-party revoke");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist third-party revoke status",
        )
    })?;

    let mut post_commit_audit_events = vec![audit::domain_event(
        "consent_revoked",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "mode": "third_party_revoke",
            "consent_type": "third_party_sharing_bundle",
            "revoked_types": revoked_types,
            "revoked_count": revoked_count,
            "revoked_at": revoked_at.to_rfc3339(),
            "legal_status_items_withdrawn": legal_status_items_withdrawn,
        }),
    )];

    if revoked_document_share_count > 0 {
        post_commit_audit_events.push(audit::domain_event(
            "revoke_document_share_bundle",
            Some(actor_id),
            "patient",
            Some(patient_id),
            json!({
                "request_id": request_id,
                "mode": "third_party_revoke",
                "revoked_share_count": revoked_document_share_count,
                "revoked_share_ids": revoked_share_ids,
                "revoked_document_ids": revoked_document_ids,
                "revoked_provider_ids": revoked_provider_ids,
                "revoked_at": revoked_at.to_rfc3339(),
            }),
        ));
    }

    let post_commit_patient_events = vec![(
        "consent.revoked".to_string(),
        json!({
            "request_id": request_id,
            "mode": "third_party_revoke",
            "consent_type": "third_party_sharing_bundle",
            "revoked_types": revoked_types,
            "revoked_count": revoked_count,
            "revoked_at": revoked_at.to_rfc3339(),
        }),
    )];

    Ok(PrivacyExecutionOutcome {
        execution: json!({
            "mode": "third_party_revoke",
            "revoked_count": revoked_count,
            "revoked_types": revoked_types,
            "revoked_document_share_count": revoked_document_share_count,
            "revoked_document_ids": revoked_document_ids,
            "revoked_provider_ids": revoked_provider_ids,
            "revoked_at": revoked_at.to_rfc3339(),
        }),
        post_commit_cleanup_files: Vec::new(),
        post_commit_chat_attachments: Vec::new(),
        post_commit_video_rooms: Vec::new(),
        post_commit_video_recordings: Vec::new(),
        post_commit_imaging_files: Vec::new(),
        post_commit_audit_events,
        post_commit_patient_events,
    })
}
