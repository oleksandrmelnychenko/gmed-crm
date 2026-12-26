use super::*;

/// Closes a receipt its author corrected; the lists leave it out.
const CORRECTED_REASON: &str = "Vom Einreicher korrigiert";

pub(super) async fn linked_expense_order_id(
    state: &AppState,
    service_id: Option<Uuid>,
    task_id: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<Uuid>>(
        r#"SELECT COALESCE(
                      service.order_id,
                      service_appointment.order_id,
                      task.order_id,
                      task_appointment.order_id
                  )
           FROM (SELECT $1::uuid AS service_id, $2::uuid AS task_id) requested
           LEFT JOIN tasks task
             ON task.id = requested.task_id AND task.deleted_at IS NULL
           LEFT JOIN concierge_services service
             ON service.id = COALESCE(requested.service_id, task.concierge_service_id)
           LEFT JOIN appointments service_appointment
             ON service_appointment.id = service.appointment_id
           LEFT JOIN appointments task_appointment
             ON task_appointment.id = task.appointment_id"#,
    )
    .bind(service_id)
    .bind(task_id)
    .fetch_one(&state.db)
    .await
}

pub(super) fn mapped_order_from(linked_order: Option<Uuid>, orders: &[Value]) -> Value {
    let Some(linked_order) = linked_order else {
        return Value::Null;
    };
    let linked_text = linked_order.to_string();
    orders
        .iter()
        .find(|order| order.get("id").and_then(Value::as_str) == Some(linked_text.as_str()))
        .cloned()
        .unwrap_or(Value::Null)
}

pub(super) async fn parse_expense_multipart(
    mut multipart: Multipart,
    max_file_size: usize,
) -> Result<ExpenseMultipart, Response> {
    let mut input = ExpenseMultipart::default();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(error = %error, "read concierge expense multipart field");
                return Err(err(error.status(), "Invalid multipart request"));
            }
        };
        let name = field.name().unwrap_or_default().to_string();
        if name == "file" {
            if input.file_data.is_some() {
                return Err(err(
                    StatusCode::BAD_REQUEST,
                    "Only one receipt file is allowed",
                ));
            }
            input.file_name = field.file_name().map(ToOwned::to_owned);
            input.declared_mime = field.content_type().map(ToOwned::to_owned);
            let bytes = field.bytes().await.map_err(|error| {
                tracing::warn!(error = %error, "read concierge receipt file");
                file_sniff::upload_read_failure(&error, max_file_size)
            })?;
            if bytes.len() > max_file_size {
                return Err(file_sniff::upload_too_large(max_file_size));
            }
            input.file_data = Some(bytes.to_vec());
            continue;
        }

        let value = field.text().await.map_err(|error| {
            err(
                error.status(),
                &format!("Failed to read multipart field {name}"),
            )
        })?;
        match name.as_str() {
            "request_id" => {
                input.request_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "request_id must be a UUID",
                    )
                })?)
            }
            "order_id" if !value.trim().is_empty() => {
                input.order_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(StatusCode::UNPROCESSABLE_ENTITY, "order_id must be a UUID")
                })?)
            }
            "order_leistung_id" if !value.trim().is_empty() => {
                input.order_leistung_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "order_leistung_id must be a UUID",
                    )
                })?)
            }
            "vendor" => input.vendor = clean_text(Some(value), 200),
            "expense_date" => {
                input.expense_date = Some(
                    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").map_err(|_| {
                        err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "expense_date must be YYYY-MM-DD",
                        )
                    })?,
                )
            }
            "amount_net" => input.amount_net = Some(parse_money(&value, "amount_net")?),
            "amount_vat" => input.amount_vat = Some(parse_money(&value, "amount_vat")?),
            "amount_gross" => input.amount_gross = Some(parse_money(&value, "amount_gross")?),
            "currency" => input.currency = Some(normalize_currency(&value)?),
            "paid_by" => input.paid_by = Some(value.trim().to_ascii_lowercase()),
            "paid_account_id" if !value.trim().is_empty() => {
                input.paid_account_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "paid_account_id must be a UUID",
                    )
                })?)
            }
            "billing_suggestion" if !value.trim().is_empty() => {
                input.billing_suggestion = Some(match value.trim() {
                    "patient" => "patient".to_string(),
                    "agency" => "agency".to_string(),
                    _ => {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "billing_suggestion must be patient or agency",
                        ));
                    }
                })
            }
            "service_delivered" => {
                input.service_delivered = Some(match value.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    _ => {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "service_delivered must be true or false",
                        ));
                    }
                })
            }
            "document_missing" => {
                input.document_missing = Some(match value.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    _ => {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "document_missing must be true or false",
                        ));
                    }
                })
            }
            "note" => input.note = clean_text(Some(value), 2000),
            _ => {}
        }
    }
    Ok(input)
}

pub(super) async fn submit_expense<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    multipart: Multipart,
    deps: D,
) -> Response {
    submit_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        None,
        multipart,
        deps,
    )
    .await
}

pub(super) async fn submit_task_expense<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    multipart: Multipart,
    deps: D,
) -> Response {
    submit_expense_for_scope(
        state,
        auth,
        ExpenseScope::Task(task_id),
        None,
        multipart,
        deps,
    )
    .await
}

/// The author corrects a receipt that still waits for the review. The record
/// itself is append-only: the correction is a receipt of its own that names
/// the one it replaces, and the replaced one is closed in the same step. Sent
/// without a file it keeps the file and the order of the replaced receipt.
pub(super) async fn correct_task_expense<D: ConciergeExpensesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    multipart: Multipart,
    deps: D,
) -> Response {
    submit_expense_for_scope(
        state,
        auth,
        ExpenseScope::Task(task_id),
        Some(expense_id),
        multipart,
        deps,
    )
    .await
}

struct ReplacedReceipt {
    concierge_service_id: Option<Uuid>,
    order_id: Option<Uuid>,
    order_leistung_id: Option<Uuid>,
    document_id: Option<Uuid>,
    sha256: Option<String>,
}

/// Locks the receipt to correct: the author's own one, not reviewed and not
/// corrected before.
async fn lock_replaced_receipt(
    transaction: &mut Transaction<'_, Postgres>,
    task_id: Uuid,
    expense_id: Uuid,
    author: Uuid,
) -> Result<ReplacedReceipt, Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, expense_id = %expense_id, "lock receipt to correct");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        )
    };
    let row = sqlx::query(
        r#"SELECT concierge_service_id, order_id, order_leistung_id,
                  receipt_document_id, receipt_sha256, submitted_by
           FROM concierge_expense_submissions
           WHERE id = $1 AND task_id = $2
           FOR UPDATE"#,
    )
    .bind(expense_id)
    .bind(task_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failed)?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Expense not found"))?;
    if row.try_get::<Uuid, _>("submitted_by").ok() != Some(author) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    if has_initial_review(transaction, expense_id).await? {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({
                "error": "concierge_expense_already_reviewed",
                "message": "Expense was already reviewed",
            })),
        )
            .into_response());
    }
    Ok(ReplacedReceipt {
        concierge_service_id: row.try_get("concierge_service_id").map_err(failed)?,
        order_id: row.try_get("order_id").map_err(failed)?,
        order_leistung_id: row.try_get("order_leistung_id").map_err(failed)?,
        document_id: row.try_get("receipt_document_id").map_err(failed)?,
        sha256: row.try_get("receipt_sha256").map_err(failed)?,
    })
}

/// With the new receipt counted, the concierge has not spent more of GMED's
/// money than he holds: the difference would be his own.
async fn ensure_advance_covers_receipts<D: ConciergeExpensesDeps>(
    transaction: &mut Transaction<'_, Postgres>,
    concierge: Uuid,
    currency: &str,
    deps: &D,
) -> Result<(), Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, concierge = %concierge, "check advance of a receipt");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        )
    };
    // The lock a handover, a return and another receipt take as well.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(concierge)
        .execute(&mut **transaction)
        .await
        .map_err(failed)?;
    let covered: Option<bool> = sqlx::query_scalar(
        r#"SELECT balance - pending >= 0 FROM concierge_advance_balances
           WHERE concierge_user_id = $1 AND currency = $2"#,
    )
    .bind(concierge)
    .bind(currency)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failed)?;
    if covered == Some(true) {
        return Ok(());
    }
    Err(deps.coded_err(
        StatusCode::CONFLICT,
        "advance_exceeded",
        "The receipt is higher than the GMED money in hand",
    ))
}

pub(super) async fn submit_expense_for_scope<D: ConciergeExpensesDeps>(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    replaces: Option<Uuid>,
    multipart: Multipart,
    deps: D,
) -> Response {
    let initial_context = match load_financial_context(&state, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_submit_scope(&auth, scope, &initial_context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let ExpenseScope::Service(service_id) = scope
        && let Err(response) = deps.ensure_task_for_service(&state, service_id).await
    {
        return response;
    }
    let mut input = match parse_expense_multipart(multipart, deps.max_file_size()).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let request_id = match input.request_id {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "request_id is required"),
    };
    if input.order_leistung_id.is_some() && input.order_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "order_leistung_id requires order_id",
        );
    }
    if let Some(order_id) = input.order_id {
        let linked_order = match linked_expense_order_id(
            &state,
            scope.service_id(),
            scope.task_id(),
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load linked order of a receipt");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        match can_name_order(&state, &auth, order_id, linked_order, &deps).await {
            Ok(true) => {}
            // Answered like a missing one.
            Ok(false) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(response) => return response,
        }
    }
    let vendor = match input.vendor.take() {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "vendor is required"),
    };
    let expense_date = match input.expense_date {
        Some(value) if value <= app_time::today() => value,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expense_date cannot be in the future",
            );
        }
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "expense_date is required"),
    };
    let amount_net = match input.amount_net {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "amount_net is required"),
    };
    let amount_vat = match input.amount_vat {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "amount_vat is required"),
    };
    let amount_gross = match input.amount_gross {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "amount_gross is required"),
    };
    if let Err(response) = validate_amounts(amount_net, amount_vat, amount_gross) {
        return response;
    }
    let currency = match input.currency.take() {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "currency is required"),
    };
    // Nobody pays for GMED with his own money (owner 2026-12-26): there is no
    // reimbursement. "advance" is GMED's money handed to the concierge.
    let (paid_by, paid_by_submitter, from_advance) = match input.paid_by.take() {
        Some(value) if value == "submitter" => {
            return deps.coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "own_money_not_accepted",
                "Expenses are paid with GMED money only",
            );
        }
        Some(value) if value == "advance" && auth.role == Role::Concierge => {
            ("agency".to_string(), true, true)
        }
        Some(value) if matches!(value.as_str(), "patient" | "agency" | "unpaid") => {
            (value, false, false)
        }
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "paid_by must be patient, agency, unpaid, or (for a concierge) advance",
            );
        }
    };
    let paid_account_id = input.paid_account_id;
    if let Some(account_id) = paid_account_id {
        let own_card = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(SELECT 1 FROM company_financial_accounts
                             WHERE id = $1 AND holder_user_id = $2 AND account_type = 'card'
                               AND is_active AND currency = $3)"#,
        )
        .bind(account_id)
        .bind(auth.user_id)
        .bind(&currency)
        .fetch_one(&state.db)
        .await;
        match own_card {
            Ok(true) if paid_by == "agency" && !from_advance => {}
            Ok(_) => {
                return deps.coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "company_card_not_yours",
                    "The receipt names a company card its author does not carry",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, account_id = %account_id, "check company card of a receipt");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        }
    }
    // The author's proposal for Billing; nothing is left to bill once the
    // patient paid himself.
    let billing_suggestion = input
        .billing_suggestion
        .take()
        .filter(|_| paid_by != "patient");
    let service_delivered = match input.service_delivered {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "service_delivered is required",
            );
        }
    };
    let document_missing = input.document_missing.unwrap_or(false);
    let receipt = match (document_missing, input.file_data.take()) {
        (true, Some(data)) if !data.is_empty() => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A receipt file cannot be supplied when document_missing is true",
            );
        }
        (true, _) => None,
        (false, Some(data)) if !data.is_empty() => {
            let file_name = input
                .file_name
                .take()
                .unwrap_or_else(|| "receipt".to_string());
            let declared_mime = input
                .declared_mime
                .take()
                .unwrap_or_else(|| "application/octet-stream".to_string());
            let mime_type = match validate_upload_magic_bytes(
                Some(file_name.as_str()),
                Some(declared_mime.as_str()),
                &data,
            ) {
                Ok(Some(value)) => value,
                Ok(None) => {
                    return deps.coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "receipt_file_type_not_allowed",
                        "Receipt must be a PDF, JPEG, PNG, or WEBP file",
                    );
                }
                Err(message) => return file_sniff::upload_refusal(message),
            };
            if !matches!(
                mime_type.as_str(),
                "application/pdf" | "image/jpeg" | "image/png" | "image/webp"
            ) {
                return deps.coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "receipt_file_type_not_allowed",
                    "Receipt must be a PDF, JPEG, PNG, or WEBP file",
                );
            }
            match scan_upload_bytes(
                Some(file_name.as_str()),
                &data,
                gmed_server_core::config::is_production_env_from_process(),
            )
            .await
            {
                Ok(FileScanOutcome::Clean) => {}
                Ok(FileScanOutcome::Skipped) => {
                    tracing::warn!(
                        size_bytes = data.len(),
                        "virus scanner unavailable; concierge receipt scan skipped"
                    );
                }
                Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
            }
            let sha256 = hash_bytes(&data);
            Some(PreparedReceipt {
                data,
                file_name,
                mime_type,
                sha256,
            })
        }
        (false, _) if replaces.is_some() => None,
        (false, _) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "receipt file is required unless document_missing is true",
            );
        }
    };
    let receipt_sha256 = receipt.as_ref().map(|value| value.sha256.as_str());
    let keeps_file = replaces.is_some() && !document_missing && receipt.is_none();
    let mut payload_value = json!({
        "concierge_service_id": scope.service_id(),
        "task_id": scope.task_id(),
        "order_id": input.order_id,
        "order_leistung_id": input.order_leistung_id,
        "vendor": vendor,
        "expense_date": expense_date,
        "amount_net": amount_net.to_string(),
        "amount_vat": amount_vat.to_string(),
        "amount_gross": amount_gross.to_string(),
        "currency": currency,
        "paid_by": paid_by,
        "paid_by_submitter": paid_by_submitter,
        "service_delivered": service_delivered,
        "note": input.note,
        "document_missing": document_missing,
        "receipt_sha256": receipt_sha256,
        "mime_type": receipt.as_ref().map(|value| value.mime_type.as_str()),
        "original_filename": receipt.as_ref().map(|value| value.file_name.as_str()),
    });
    if from_advance {
        payload_value["from_advance"] = json!(true);
    }
    if let Some(account_id) = paid_account_id {
        payload_value["paid_account_id"] = json!(account_id);
    }
    if let Some(suggestion) = billing_suggestion.as_deref() {
        payload_value["billing_suggestion"] = json!(suggestion);
    }
    if let Some(replaced_id) = replaces {
        payload_value["replaces"] = json!(replaced_id);
    }
    let payload_hash = hash_json(&payload_value);

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge expense submission");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to submit expense",
            );
        }
    };
    let context = match lock_financial_context(&mut transaction, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_submit_scope(&auth, scope, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match context.patient_id {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Task must have a patient before expenses can be submitted",
            );
        }
    };
    let task_id = match context.task_id {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Concierge service must be linked to a task before expenses can be submitted",
            );
        }
    };
    if context.currency != currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Expense currency must match the task or Concierge service",
        );
    }

    let existing_result = sqlx::query(
        r#"SELECT id, payload_hash
           FROM concierge_expense_submissions
           WHERE task_id = $1 AND request_id = $2
           FOR UPDATE"#,
    )
    .bind(task_id)
    .bind(request_id)
    .fetch_optional(&mut *transaction)
    .await;
    let existing = match existing_result {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "load expense submission replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to submit expense",
            );
        }
    };
    if let Some(row) = existing {
        let expense_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_payload =
            row.try_get::<String, _>("payload_hash").unwrap_or_default() == payload_hash;
        drop(transaction);
        if !same_payload {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        return expense_mutation_response_for_scope(
            &state,
            &auth,
            scope,
            expense_id,
            true,
            StatusCode::OK,
        )
        .await;
    }

    let replaced = match replaces {
        Some(replaced_id) => {
            match lock_replaced_receipt(&mut transaction, task_id, replaced_id, auth.user_id).await
            {
                Ok(value) => Some(value),
                Err(response) => return response,
            }
        }
        None => None,
    };
    if keeps_file
        && replaced
            .as_ref()
            .is_some_and(|value| value.document_id.is_none())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "receipt file is required unless document_missing is true",
        );
    }
    if let Some(replaced) = replaced.as_ref() {
        // The kept file is bound to this order.
        input.order_id = replaced.order_id;
        input.order_leistung_id = replaced.order_leistung_id;
    }

    if let Some(receipt_sha256) = receipt_sha256 {
        let duplicate_result = sqlx::query_scalar::<_, Uuid>(
            // A corrected receipt no longer holds its file.
            r#"SELECT id FROM concierge_expense_submissions submission
               WHERE task_id = $1 AND receipt_sha256 = $2
                 AND id IS DISTINCT FROM $3
                 AND NOT EXISTS (
                     SELECT 1 FROM concierge_expense_submissions correction
                     WHERE correction.replaces_submission_id = submission.id
                 )
               LIMIT 1
               FOR UPDATE"#,
        )
        .bind(task_id)
        .bind(receipt_sha256)
        .bind(replaces)
        .fetch_optional(&mut *transaction)
        .await;
        let duplicate_receipt = match duplicate_result {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "check duplicate expense receipt");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        if duplicate_receipt.is_some() {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "concierge_expense_duplicate_receipt",
                    "message": "This receipt was already submitted for this task or Concierge service",
                })),
            )
                .into_response();
        }
    }

    if input.order_id.is_none() && replaced.is_none() {
        input.order_id = match sqlx::query_scalar::<_, Uuid>(
            r#"SELECT linked_order.id
               FROM tasks task
               LEFT JOIN appointments appointment ON appointment.id = task.appointment_id
               LEFT JOIN concierge_services service ON service.id = task.concierge_service_id
               LEFT JOIN appointments service_appointment
                 ON service_appointment.id = service.appointment_id
               JOIN orders linked_order
                 ON linked_order.id = COALESCE(
                     task.order_id, appointment.order_id, service.order_id, service_appointment.order_id
                 )
               WHERE task.id = $1
                 AND linked_order.patient_id = $2
                 AND UPPER(linked_order.currency) = $3
                 AND linked_order.status <> 'cancelled'"#,
        )
        .bind(task_id)
        .bind(patient_id)
        .bind(&currency)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, "derive concierge expense order");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
    }
    if let Some(order_id) = input.order_id {
        let order = match sqlx::query(
            r#"SELECT patient_id, UPPER(currency) AS currency, status
               FROM orders WHERE id = $1 FOR UPDATE"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "validate concierge expense order");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        if order.try_get::<Uuid, _>("patient_id").ok() != Some(patient_id)
            || order.try_get::<String, _>("currency").unwrap_or_default() != currency
            || order.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be active, use the same patient, and match the currency",
            );
        }
    }
    if let Some(order_leistung_id) = input.order_leistung_id {
        let valid = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM order_leistungen
                   WHERE id = $1 AND order_id = $2 AND UPPER(currency) = $3
                     AND status <> 'cancelled'
               )"#,
        )
        .bind(order_leistung_id)
        .bind(input.order_id)
        .bind(&currency)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_leistung_id = %order_leistung_id, "validate concierge expense order service");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        if !valid {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order service must belong to the selected order and currency",
            );
        }
    }

    let expense_id = Uuid::new_v4();
    let mut stored_blob_key: Option<String> = None;
    let document_id = if let Some(receipt) = receipt.as_ref() {
        let (file_size, storage_key, original_filename) = match deps
            .store_document_blob(&receipt.data, receipt.file_name.as_str())
            .await
        {
            Ok(value) => value,
            Err(response) => return response,
        };
        stored_blob_key = Some(storage_key.clone());
        let document_id = Uuid::new_v4();
        let document_insert = sqlx::query(
            r#"INSERT INTO documents (
                   id, patient_id, order_id, auto_name, original_filename,
                   art, category, status, visibility, is_medical, mime_type, file_size,
                   storage_key, klinik, ursprung, notes,
                   document_direction, document_variant, access_category,
                   document_date, source_person, source_institution,
                   addressee_institution, financial_status,
                   version_root_document_id, version_number, uploaded_by
               ) VALUES (
                   $1, $2, $3, $4, $5,
                   'receipt', 'payment', 'active', 'internal', false, $6, $7,
                   $8, $9, 'concierge_expense_receipt', $10,
                   'incoming', 'original', 'financial',
                   $11, $12, $9,
                   'GMED', 'open',
                   $1, 1, $13
               )"#,
        )
        .bind(document_id)
        .bind(patient_id)
        .bind(input.order_id)
        .bind(format!("Beleg - {vendor}"))
        .bind(&original_filename)
        .bind(&receipt.mime_type)
        .bind(file_size)
        .bind(&storage_key)
        .bind(&vendor)
        .bind(input.note.as_deref())
        .bind(expense_date)
        .bind(match scope {
            ExpenseScope::Service(service_id) => format!("Concierge service {service_id}"),
            ExpenseScope::Task(task_id) => format!("Task {task_id}"),
        })
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await;
        if let Err(error) = document_insert {
            tracing::error!(error = %error, "insert expense receipt document");
            deps.remove_document_blob(&storage_key).await;
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to save receipt");
        }
        Some(document_id)
    } else if keeps_file {
        replaced.as_ref().and_then(|value| value.document_id)
    } else {
        None
    };
    let stored_sha256 = if keeps_file {
        replaced.as_ref().and_then(|value| value.sha256.clone())
    } else {
        receipt_sha256.map(ToOwned::to_owned)
    };

    let expense_insert = sqlx::query(
        r#"INSERT INTO concierge_expense_submissions (
               id, concierge_service_id, task_id, request_id, patient_id, order_id,
               order_leistung_id, receipt_document_id, vendor_name, expense_date,
               amount_net, amount_vat, amount_gross, currency, paid_by,
               service_delivered, note, payload_hash, receipt_sha256,
               submitted_by, paid_by_submitter, from_advance, replaces_submission_id,
               billing_suggestion, paid_account_id
           ) VALUES (
               $1, $2, $3, $4, $5, $6,
               $7, $8, $9, $10,
               $11, $12, $13, $14, $15,
               $16, $17, $18, $19,
               $20, $21, $22, $23, $24, $25
           )"#,
    )
    .bind(expense_id)
    .bind(
        replaced
            .as_ref()
            .map_or(scope.service_id(), |value| value.concierge_service_id),
    )
    .bind(task_id)
    .bind(request_id)
    .bind(patient_id)
    .bind(input.order_id)
    .bind(input.order_leistung_id)
    .bind(document_id)
    .bind(&vendor)
    .bind(expense_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(&paid_by)
    .bind(service_delivered)
    .bind(input.note.as_deref())
    .bind(&payload_hash)
    .bind(stored_sha256)
    .bind(auth.user_id)
    .bind(paid_by_submitter)
    .bind(from_advance)
    .bind(replaces)
    .bind(billing_suggestion.as_deref())
    .bind(paid_account_id)
    .execute(&mut *transaction)
    .await;
    if let Err(error) = expense_insert {
        tracing::warn!(error = %error, "insert expense submission rejected");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            deps.remove_document_blob(storage_key).await;
        }
        return err(StatusCode::CONFLICT, "Expense submission was rejected");
    }
    if let Some(replaced_id) = replaces
        && let Err(error) = sqlx::query(
            r#"INSERT INTO concierge_expense_review_events (
                   id, expense_id, request_id, action, reason, payload_hash, decided_by
               ) VALUES ($1, $2, $3, 'rejected', $4, $5, $6)"#,
        )
        .bind(Uuid::new_v4())
        .bind(replaced_id)
        .bind(request_id)
        .bind(CORRECTED_REASON)
        .bind(&payload_hash)
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await
    {
        tracing::error!(error = %error, expense_id = %replaced_id, "close corrected receipt");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            deps.remove_document_blob(storage_key).await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        );
    }
    if from_advance
        && let Err(response) =
            ensure_advance_covers_receipts(&mut transaction, auth.user_id, &currency, &deps).await
    {
        if let Some(storage_key) = stored_blob_key.as_deref() {
            deps.remove_document_blob(storage_key).await;
        }
        return response;
    }
    let notification_deliveries = match insert_finance_review_notifications(
        &mut transaction,
        expense_id,
        auth.user_id,
        &vendor,
        amount_gross,
        &currency,
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense review notifications");
            if let Some(storage_key) = stored_blob_key.as_deref() {
                deps.remove_document_blob(storage_key).await;
            }
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify financial review",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            if replaces.is_some() {
                "correct_concierge_expense_receipt"
            } else {
                "submit_concierge_expense_receipt"
            },
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": task_id,
                "patient_id": patient_id,
                "order_id": input.order_id,
                "receipt_document_id": document_id,
                "document_missing": document_missing,
                "amount_gross": amount_gross.to_string(),
                "currency": currency,
                "paid_by": paid_by,
                "from_advance": from_advance,
                "paid_account_id": paid_account_id,
                "replaces_expense_id": replaces,
                "billing_suggestion": billing_suggestion,
                "status": "pending_review",
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit concierge expense submission");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            deps.remove_document_blob(storage_key).await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, expense_id = %expense_id, "commit concierge expense submission");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            deps.remove_document_blob(storage_key).await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        );
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.submitted",
                service_id,
                json!({ "expense_id": expense_id, "status": "pending_review" }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_submitted",
                task_id,
                json!({ "expense_id": expense_id, "status": "pending_review" }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;

    expense_mutation_response_for_scope(
        &state,
        &auth,
        scope,
        expense_id,
        false,
        StatusCode::CREATED,
    )
    .await
}
