use super::*;

pub(crate) async fn update_invoice_payer<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: super::super::JsonBody<PayerInput>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to update invoice payer";
    if !auth.can(Capability::InvoicesPayer) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let mut body = match super::super::read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if let Err(error) = body.resolve_patient_pid(&state.db).await {
        return payer_pid_error(error);
    }
    let invoice_ctx =
        match sqlx::query("SELECT patient_id, invoice_scope FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "load invoice payer context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        };
    let patient_id: Option<Uuid> = invoice_ctx.try_get("patient_id").unwrap_or_default();
    let invoice_scope: String = invoice_ctx
        .try_get("invoice_scope")
        .unwrap_or_else(|_| "patient".to_string());
    if let Err(response) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await
    {
        return response;
    }

    let payer_vat_id = normalize_optional(body.payer_vat_id.as_deref());
    let payer_tax_number = normalize_optional(body.payer_tax_number.as_deref());
    let payer_buyer_reference = normalize_optional(body.payer_buyer_reference.as_deref());

    if invoice_scope == "counterparty" {
        return update_counterparty_invoice_recipient(
            state,
            auth,
            invoice_id,
            body,
            payer_vat_id,
            payer_tax_number,
            payer_buyer_reference,
            deps,
        )
        .await;
    }

    let Some(patient_id) = patient_id else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    };
    let record = match payer_from_input(&body, Some(patient_id)) {
        Ok(record) => record,
        Err((code, message)) => {
            return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message, json!({}));
        }
    };
    if let Some(payer_patient_id) = record.payer_patient_id
        && let Err(response) = ensure_patient_access(&state, &auth, payer_patient_id, &deps).await
    {
        return response;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin invoice payer transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let sql = format!(
        "SELECT i.patient_id, i.released_at IS NOT NULL AS released, i.status::text AS status, {} FROM invoices i WHERE i.id = $1 FOR UPDATE",
        payer_columns("i", "")
    );
    let locked = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *transaction)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "lock invoice payer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if locked
        .try_get::<Option<Uuid>, _>("patient_id")
        .ok()
        .flatten()
        != Some(patient_id)
    {
        return err(
            StatusCode::CONFLICT,
            "Invoice changed; reload and try again",
        );
    }
    if locked.try_get::<bool, _>("released").unwrap_or(false)
        || locked.try_get::<String, _>("status").ok().as_deref() != Some("draft")
    {
        return err(
            StatusCode::CONFLICT,
            "The payer of a released invoice cannot change; cancel the invoice and issue a new one",
        );
    }
    match validate_payer_links(&mut transaction, &record, patient_id).await {
        Ok(None) => {}
        Ok(Some((code, message))) => {
            return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message, json!({}));
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "validate invoice payer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    let previous = PayerRecord::from_row(&locked, "");
    let mut record = record;
    record.keep_organisation_answer_of(&previous);
    if let Err(error) =
        store_invoice_payer(&mut transaction, invoice_id, &record, Some(auth.user_id)).await
    {
        tracing::error!(%error, %invoice_id, "update invoice payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE invoices
           SET payer_vat_id = $2,
               payer_tax_number = $3,
               payer_buyer_reference = $4
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(&payer_vat_id)
    .bind(&payer_tax_number)
    .bind(&payer_buyer_reference)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %invoice_id, "update invoice payer tax/buyer reference");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let mut event = audit::domain_diff_event(
        "payer_assigned",
        Some(auth.user_id),
        "invoice",
        Some(invoice_id),
        previous.to_audit_json(),
        record.to_audit_json(),
    );
    event.context = json!({ "patient_id": patient_id });
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %invoice_id, "audit invoice payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit invoice payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payer_changed",
        invoice_id,
        json!({
            "patient_id": patient_id,
            "payer_patient_relation_id": record.payer_patient_relation_id,
            "payer_patient_id": record.payer_patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}

#[allow(clippy::too_many_arguments)]
async fn update_counterparty_invoice_recipient<D: InvoicesDeps>(
    state: AppState,
    auth: AuthUser,
    invoice_id: Uuid,
    body: PayerInput,
    payer_vat_id: Option<String>,
    payer_tax_number: Option<String>,
    payer_buyer_reference: Option<String>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to update counterparty invoice recipient";
    if body.payer_patient_relation_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Counterparty invoices cannot reference a patient relation",
        );
    }
    let linked_count = usize::from(body.payer_patient_id.is_some())
        + usize::from(body.recipient_provider_id.is_some())
        + usize::from(body.recipient_provider_doctor_id.is_some());
    if linked_count > 1 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Specify at most one of provider, doctor, or patient",
        );
    }

    let contact_name = normalize_optional(body.payer_contact_name.as_deref());
    let contact_email = normalize_optional(body.payer_contact_email.as_deref());
    let contact_phone = normalize_optional(body.payer_contact_phone.as_deref());
    let notes = normalize_optional(body.payer_notes.as_deref());
    let address_supplement = normalize_optional(body.payer_address_supplement.as_deref());
    let address_street = normalize_optional(body.payer_address_street.as_deref());
    let address_zip = normalize_optional(body.payer_address_zip.as_deref());
    let address_city = normalize_optional(body.payer_address_city.as_deref());
    let address_country = normalize_optional(body.payer_address_country.as_deref());
    let mut entity_type = match super::super::counterparty::normalize_entity_type(
        body.recipient_entity_type.as_deref(),
    ) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut entity_id = body.recipient_entity_id;
    for patient_id in [
        body.payer_patient_id,
        entity_id.filter(|_| entity_type.as_deref() == Some("patient")),
    ]
    .into_iter()
    .flatten()
    {
        if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
            return response;
        }
    }

    if contact_email
        .as_deref()
        .is_some_and(|email| !is_plausible_email(email))
    {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payer_email_invalid",
            "Invalid recipient e-mail address",
            json!({}),
        );
    }

    if body.payer_patient_id.is_none()
        && body.recipient_provider_id.is_none()
        && body.recipient_provider_doctor_id.is_none()
        && contact_name.is_none()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A counterparty invoice requires a provider, doctor, patient, or contact name",
        );
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "begin counterparty recipient update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    let locked = match sqlx::query(
        r#"SELECT invoice_scope, released_at IS NOT NULL AS released, status::text AS status,
                  recipient_provider_id, recipient_provider_doctor_id, payer_patient_id,
                  recipient_entity_type, recipient_entity_id,
                  payer_contact_name, payer_contact_email, payer_address_street,
                  payer_address_zip, payer_address_city, payer_address_country,
                  payer_vat_id, payer_tax_number, payer_buyer_reference
           FROM invoices
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "lock counterparty invoice recipient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };

    if locked.try_get::<bool, _>("released").unwrap_or(false)
        || locked.try_get::<String, _>("status").ok().as_deref() != Some("draft")
    {
        return err(
            StatusCode::CONFLICT,
            "The recipient of a released invoice cannot change; cancel the invoice and issue a new one",
        );
    }

    if let Some(pid) = body.recipient_provider_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
            .bind(pid)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "provider".to_string());
                entity_id.get_or_insert(pid);
            }
            Ok(false) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"),
            Err(error) => {
                tracing::error!(%error, %pid, "validate recipient provider");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let Some(did) = body.recipient_provider_doctor_id {
        match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM provider_doctors WHERE id = $1)",
        )
        .bind(did)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "provider_doctor".to_string());
                entity_id.get_or_insert(did);
            }
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Provider doctor not found",
                );
            }
            Err(error) => {
                tracing::error!(%error, %did, "validate recipient provider doctor");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else if let Some(ppid) = body.payer_patient_id {
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(ppid)
            .fetch_one(&mut *transaction)
            .await
        {
            Ok(true) => {
                entity_type.get_or_insert_with(|| "patient".to_string());
                entity_id.get_or_insert(ppid);
            }
            Ok(false) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Patient not found"),
            Err(error) => {
                tracing::error!(%error, %ppid, "validate recipient patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    } else {
        entity_type.get_or_insert_with(|| "custom".to_string());
    }

    if let Err(error) = sqlx::query(
        r#"UPDATE invoices
           SET payer_patient_id = $2,
               recipient_provider_id = $3,
               recipient_provider_doctor_id = $4,
               recipient_entity_type = $5,
               recipient_entity_id = $6,
               payer_contact_name = $7,
               payer_contact_email = $8,
               payer_contact_phone = $9,
               payer_notes = $10,
               payer_address_supplement = $20,
               payer_address_street = $11,
               payer_address_zip = $12,
               payer_address_city = $13,
               payer_address_country = $14,
               payer_contact_is_organisation = $15,
               payer_vat_id = $16,
               payer_tax_number = $17,
               payer_buyer_reference = $18,
               payer_updated_by = $19,
               payer_updated_at = now(),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(body.payer_patient_id)
    .bind(body.recipient_provider_id)
    .bind(body.recipient_provider_doctor_id)
    .bind(&entity_type)
    .bind(entity_id)
    .bind(&contact_name)
    .bind(&contact_email)
    .bind(&contact_phone)
    .bind(&notes)
    .bind(&address_street)
    .bind(&address_zip)
    .bind(&address_city)
    .bind(&address_country)
    .bind(body.payer_contact_is_organisation)
    .bind(&payer_vat_id)
    .bind(&payer_tax_number)
    .bind(&payer_buyer_reference)
    .bind(auth.user_id)
    .bind(&address_supplement)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %invoice_id, "update counterparty invoice recipient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    let mut event = audit::domain_diff_event(
        "payer_assigned",
        Some(auth.user_id),
        "invoice",
        Some(invoice_id),
        json!({
            "recipient_provider_id": locked.try_get::<Option<Uuid>, _>("recipient_provider_id").unwrap_or_default(),
            "recipient_provider_doctor_id": locked.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id").unwrap_or_default(),
            "payer_patient_id": locked.try_get::<Option<Uuid>, _>("payer_patient_id").unwrap_or_default(),
            "payer_contact_name": locked.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
            "payer_vat_id": locked.try_get::<Option<String>, _>("payer_vat_id").unwrap_or_default(),
            "payer_tax_number": locked.try_get::<Option<String>, _>("payer_tax_number").unwrap_or_default(),
            "payer_buyer_reference": locked.try_get::<Option<String>, _>("payer_buyer_reference").unwrap_or_default(),
        }),
        json!({
            "recipient_provider_id": body.recipient_provider_id,
            "recipient_provider_doctor_id": body.recipient_provider_doctor_id,
            "payer_patient_id": body.payer_patient_id,
            "payer_contact_name": contact_name,
            "payer_vat_id": payer_vat_id,
            "payer_tax_number": payer_tax_number,
            "payer_buyer_reference": payer_buyer_reference,
        }),
    );
    event.context = json!({ "invoice_scope": "counterparty" });
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %invoice_id, "audit counterparty invoice recipient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %invoice_id, "commit counterparty invoice recipient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    gmed_server_core::realtime::publish_invoice_event(
        &state,
        Some(auth.user_id),
        "invoice.payer_changed",
        invoice_id,
        json!({
            "invoice_scope": "counterparty",
            "recipient_provider_id": body.recipient_provider_id,
            "recipient_provider_doctor_id": body.recipient_provider_doctor_id,
            "payer_patient_id": body.payer_patient_id,
        }),
    )
    .await;

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(response) => response,
    }
}
