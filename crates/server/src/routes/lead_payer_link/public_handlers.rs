use super::*;

pub(super) async fn code_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer code status"),
    };
    let link = match resolve_link_with(&mut tx, &headers, false).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    if let Err(error) = tx.rollback().await {
        return intake::internal(error, "end payer code status");
    }
    let now = Utc::now();
    let code_pending =
        link.code_hash.is_some() && link.code_expires_at.is_some_and(|until| until > now);
    Json(json!({
        "code_pending": code_pending,
        "code_sent_at": link.code_sent_at,
    }))
    .into_response()
}

pub(super) async fn open_link(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer link"),
    };
    let link = match resolve_link(&mut tx, &headers).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    let now = Utc::now();
    let session_valid = check_session(&link, &headers, now).is_ok();
    if let Err(error) = sqlx::query(
        r#"UPDATE lead_payer_links
           SET opened_at = COALESCE(opened_at, $2), last_seen_at = $2,
               session_expires_at = CASE WHEN $3 THEN $4 ELSE session_expires_at END
           WHERE id = $1"#,
    )
    .bind(link.id)
    .bind(now)
    .bind(session_valid)
    .bind(now + Duration::minutes(SESSION_IDLE_MINUTES))
    .execute(&mut *tx)
    .await
    {
        return intake::internal(error, "open payer link");
    }
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    let signature_package = match crate::routes::lead_payer_package::payer_view(
        &mut tx,
        link.lead_id,
        context
            .statement
            .as_ref()
            .and_then(|statement| statement.confirmed_email.as_deref()),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "load payer signature package"),
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer link");
    }
    if link.opened_at.is_none() {
        publish(&state, None, link.lead_id, Some("payer")).await;
    }
    let state_name = if context.submitted_at().is_some() {
        "submitted"
    } else if session_valid {
        "active"
    } else {
        "code_required"
    };
    let payer_type = context
        .declaration
        .as_ref()
        .and_then(|declaration| declaration.payer_type.clone())
        .unwrap_or_else(|| lead_payer::PAYER_TYPE_PERSON.to_string());
    let code_pending =
        link.code_hash.is_some() && link.code_expires_at.is_some_and(|until| until > now);
    Json(json!({
        "state": state_name,
        "patient_name": context.patient_name,
        "payer_type": payer_type,
        "email_masked": mask_email(&link.email),
        "language": link.language,
        "expires_at": link.expires_at,
        "code_sent_at": link.code_sent_at,
        "code_pending": code_pending,
        "session_valid": session_valid,
        "signature_package": signature_package,
    }))
    .into_response()
}

pub(super) fn mail_unavailable(code: &str) -> Response {
    crate::mail::coded(
        StatusCode::SERVICE_UNAVAILABLE,
        code,
        "Mail connection unavailable",
    )
}

pub(super) fn page_language(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let language = value.get("language")?.as_str()?.trim();
    LANGUAGES.contains(&language).then(|| language.to_string())
}

pub(super) async fn send_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mailer = match current_mailer(&state).await {
        Ok(mailer) => mailer,
        Err(code) => return mail_unavailable(code),
    };
    let Some(console_url) = mailer.console_url().map(str::to_string) else {
        return error_response(&MailError::NotConfigured);
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer code"),
    };
    let link = match resolve_link(&mut tx, &headers).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    let already_submitted: bool = match sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM lead_payer_statements WHERE lead_id = $1 AND submitted_at IS NOT NULL)",
    )
    .bind(link.lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "check submitted payer statement"),
    };
    if already_submitted {
        return coded(
            StatusCode::CONFLICT,
            "statement_already_submitted",
            "The payer statement has already been submitted",
            json!({}),
        );
    }
    let now = Utc::now().trunc_subsecs(6);
    let rate_limited = |wait: i64| {
        coded(
            StatusCode::TOO_MANY_REQUESTS,
            "code_rate_limited",
            "Please wait before asking for another code",
            json!({ "retry_after_seconds": wait.max(1) }),
        )
    };
    if let Some(sent_at) = link.code_sent_at {
        let wait = CODE_RESEND_SECONDS - (now - sent_at).num_seconds();
        if wait > 0 {
            return rate_limited(wait);
        }
    }
    let recent: Vec<DateTime<Utc>> = match sqlx::query_scalar(
        r#"SELECT created_at FROM lead_payer_link_emails
           WHERE link_id = $1 AND kind = 'code' AND status = 'sent' AND created_at > $2
           ORDER BY created_at"#,
    )
    .bind(link.id)
    .bind(now - Duration::hours(1))
    .fetch_all(&mut *tx)
    .await
    {
        Ok(recent) => recent,
        Err(error) => return intake::internal(error, "count payer codes"),
    };
    if recent.len() >= CODES_PER_HOUR {
        let oldest = recent.first().copied().unwrap_or(now);
        return rate_limited((oldest + Duration::hours(1) - now).num_seconds());
    }
    let code = new_code();
    if let Err(error) = sqlx::query(
        r#"UPDATE lead_payer_links
           SET code_hash = $2, code_sent_at = $3, code_expires_at = $4, code_attempts = 0,
               code_delivery_channel = 'email'
           WHERE id = $1"#,
    )
    .bind(link.id)
    .bind(code_hash(link.id, &code))
    .bind(now)
    .bind(now + Duration::minutes(CODE_VALID_MINUTES))
    .execute(&mut *tx)
    .await
    {
        return intake::internal(error, "store payer code");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer code");
    }

    let agency = crate::mail::agency_identity(&state.db).await;
    let logo_url = templates::logo_url(&console_url);
    let language = MailLanguage::from_code(Some(
        page_language(&body)
            .as_deref()
            .unwrap_or(link.language.as_str()),
    ));
    let link = Link {
        language: language.code().to_string(),
        ..link
    };
    let rendered = templates::payer_code(&PayerCodeEmail {
        language,
        code: &code,
        agency: &agency,
        logo_url: Some(&logo_url),
    });
    let outgoing = OutgoingEmail {
        to: link.email.clone(),
        subject: rendered.subject,
        text: rendered.text,
        html: rendered.html,
        idempotency_key: format!(
            "payer-code:{}:{}",
            link.id,
            now.to_rfc3339_opts(SecondsFormat::Micros, true)
        ),
    };
    let result = mailer.send(&outgoing).await;
    let ip_hash = client_ip(&headers).and_then(|ip| state.audit_sender.hash_ip_from_str(&ip));
    let logged = async {
        let mut tx = state.db.begin().await?;
        log_email(&mut tx, &link, "code", &result, None).await?;
        if result.is_err() {
            sqlx::query(
                r#"UPDATE lead_payer_links
                   SET code_hash = NULL, code_sent_at = NULL, code_expires_at = NULL
                   WHERE id = $1 AND code_sent_at = $2"#,
            )
            .bind(link.id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        let writer = Writer::Link {
            link_id: link.id,
            ip_hash,
        };
        let context = match &result {
            Ok(_) => json!({}),
            Err(error) => json!({ "error_code": error.code() }),
        };
        audit::write_in_transaction(
            &mut tx,
            &writer.event(
                if result.is_ok() {
                    "payer_link_code_sent"
                } else {
                    "payer_link_code_failed"
                },
                "lead",
                link.lead_id,
                context,
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = logged {
        tracing::error!(%error, lead_id = %link.lead_id, "log payer code e-mail");
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    match result {
        Ok(_) => (
            StatusCode::ACCEPTED,
            Json(json!({ "sent_at": now, "resend_after_seconds": CODE_RESEND_SECONDS })),
        )
            .into_response(),
        Err(error) => error_response(&error),
    }
}

pub(super) async fn log_email(
    conn: &mut PgConnection,
    link: &Link,
    kind: &str,
    result: &Result<crate::mail::SentEmail, MailError>,
    sent_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let (status, message_id, error_code) = match result {
        Ok(sent) => ("sent", Some(sent.message_id.clone()), None),
        Err(error) => ("failed", None, Some(error.code())),
    };
    sqlx::query(
        r#"INSERT INTO lead_payer_link_emails
               (lead_id, link_id, kind, recipient, language, status, provider_message_id,
                error_code, sent_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
    )
    .bind(link.lead_id)
    .bind(link.id)
    .bind(kind)
    .bind(&link.email)
    .bind(&link.language)
    .bind(status)
    .bind(message_id)
    .bind(error_code)
    .bind(sent_by)
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

pub(super) fn code_expired(too_many_attempts: bool) -> Response {
    let (reason, message) = if too_many_attempts {
        (
            "too_many_attempts",
            "Too many wrong tries; please ask for a new code",
        )
    } else {
        ("expired", "Please ask for a new code")
    };
    coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "code_expired",
        message,
        json!({ "reason": reason }),
    )
}

pub(super) async fn verify_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let code = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("code")
                .and_then(Value::as_str)
                .map(|code| code.trim().to_string())
        })
        .filter(|code| !code.is_empty());
    let Some(code) = code else {
        return invalid_field("code", "The code is missing");
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer verify"),
    };
    let link = match resolve_link(&mut tx, &headers).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    let already_submitted: bool = match sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM lead_payer_statements WHERE lead_id = $1 AND submitted_at IS NOT NULL)",
    )
    .bind(link.lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "check submitted payer statement"),
    };
    if already_submitted {
        return coded(
            StatusCode::CONFLICT,
            "statement_already_submitted",
            "The payer statement has already been submitted",
            json!({}),
        );
    }
    let now = Utc::now();
    let Some(expected) = link
        .code_hash
        .as_deref()
        .filter(|_| link.code_expires_at.is_some_and(|until| until > now))
    else {
        let used_up = link.code_hash.is_none() && link.code_attempts >= CODE_ATTEMPTS;
        return code_expired(used_up);
    };
    let writer = Writer::Link {
        link_id: link.id,
        ip_hash: client_ip(&headers).and_then(|ip| state.audit_sender.hash_ip_from_str(&ip)),
    };
    let right = code.len() == 6
        && code.bytes().all(|byte| byte.is_ascii_digit())
        && same_hash(&code_hash(link.id, &code), expected);
    if !right {
        let attempts = link.code_attempts + 1;
        let failed = link.failed_attempts + 1;
        let lock = failed >= LOCK_AFTER_FAILED;
        let void = lock || attempts >= CODE_ATTEMPTS;
        let counted = async {
            sqlx::query(
                r#"UPDATE lead_payer_links
                   SET code_attempts = $2, failed_attempts = $3,
                       code_hash = CASE WHEN $4 THEN NULL ELSE code_hash END,
                       code_expires_at = CASE WHEN $4 THEN NULL ELSE code_expires_at END,
                       locked_at = CASE WHEN $5 THEN $6 ELSE locked_at END,
                       session_hash = CASE WHEN $5 THEN NULL ELSE session_hash END,
                       session_expires_at = CASE WHEN $5 THEN NULL ELSE session_expires_at END
                   WHERE id = $1"#,
            )
            .bind(link.id)
            .bind(attempts)
            .bind(failed)
            .bind(void)
            .bind(lock)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            if lock {
                audit::write_in_transaction(
                    &mut tx,
                    &writer.event(
                        "payer_link_locked",
                        "lead",
                        link.lead_id,
                        json!({ "failed_attempts": failed }),
                    ),
                )
                .await?;
            }
            tx.commit().await
        }
        .await;
        if let Err(error) = counted {
            return intake::internal(error, "count wrong payer code");
        }
        if lock {
            publish(&state, None, link.lead_id, Some("payer")).await;
            return Refusal::LinkLocked.into_response();
        }
        if void {
            return code_expired(true);
        }
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "code_invalid",
            "The code is not correct",
            json!({ "attempts_left": CODE_ATTEMPTS - attempts }),
        );
    }
    let session = new_secret();
    let session_expires_at = now + Duration::minutes(SESSION_IDLE_MINUTES);
    let verified = async {
        sqlx::query(
            r#"UPDATE lead_payer_links
               SET code_hash = NULL, code_expires_at = NULL, code_attempts = 0,
                   session_hash = $2, session_expires_at = $3,
                   verified_at = COALESCE(verified_at, $4), last_seen_at = $4
               WHERE id = $1"#,
        )
        .bind(link.id)
        .bind(hash_token(&session))
        .bind(session_expires_at)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let email_verified = link.code_delivery_channel == "email";
        let confirmed_email: Option<&str> = email_verified.then_some(link.email.as_str());
        let email_confirmed_at: Option<DateTime<Utc>> = email_verified.then_some(now);
        sqlx::query(
            r#"INSERT INTO lead_payer_statements
                   (lead_id, source, link_id, payer_key, confirmed_email, email_confirmed_at)
               VALUES ($1, 'link', $2, $3, $4, $5)
               ON CONFLICT (lead_id) DO UPDATE SET
                   source = 'link',
                   link_id = EXCLUDED.link_id,
                   payer_key = EXCLUDED.payer_key,
                   email_confirmed_at = CASE
                       WHEN EXCLUDED.confirmed_email IS NULL THEN lead_payer_statements.email_confirmed_at
                       WHEN lead_payer_statements.confirmed_email
                                IS DISTINCT FROM EXCLUDED.confirmed_email
                            OR lead_payer_statements.email_confirmed_at IS NULL
                           THEN EXCLUDED.email_confirmed_at
                       ELSE lead_payer_statements.email_confirmed_at
                   END,
                   confirmed_email = COALESCE(EXCLUDED.confirmed_email, lead_payer_statements.confirmed_email)"#,
        )
        .bind(link.lead_id)
        .bind(link.id)
        .bind(&link.payer_key)
        .bind(confirmed_email)
        .bind(email_confirmed_at)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &writer.event(
                "payer_link_verified",
                "lead",
                link.lead_id,
                json!({
                    "first": link.verified_at.is_none(),
                    "delivery_channel": link.code_delivery_channel,
                }),
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = verified {
        return intake::internal(error, "verify payer code");
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    match questionnaire_json(&state, link.lead_id, Viewer::Payer).await {
        Ok(questionnaire) => crate::routes::lead_portal_account::with_no_store(
            Json(json!({
                "session": session,
                "session_expires_at": session_expires_at,
                "questionnaire": questionnaire,
            }))
            .into_response(),
        ),
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

pub(super) async fn get_questionnaire(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let (tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    crate::routes::lead_portal_account::with_no_store(
        questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await,
    )
}

pub(super) fn link_writer(state: &AppState, link: &Link, headers: &HeaderMap) -> Writer {
    Writer::Link {
        link_id: link.id,
        ip_hash: client_ip(headers).and_then(|ip| state.audit_sender.hash_ip_from_str(&ip)),
    }
}

pub(super) async fn give_consent(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    if context.statement.is_none() {
        let email_verified = link.code_delivery_channel == "email";
        let confirmed_email: Option<&str> = email_verified.then_some(link.email.as_str());
        let email_confirmed_at: Option<DateTime<Utc>> = email_verified.then_some(Utc::now());
        if let Err(error) = sqlx::query(
            r#"INSERT INTO lead_payer_statements
                   (lead_id, source, link_id, payer_key, confirmed_email, email_confirmed_at)
               VALUES ($1, 'link', $2, $3, $4, $5)
               ON CONFLICT (lead_id) DO NOTHING"#,
        )
        .bind(link.lead_id)
        .bind(link.id)
        .bind(&link.payer_key)
        .bind(confirmed_email)
        .bind(email_confirmed_at)
        .execute(&mut *tx)
        .await
        {
            return intake::internal(error, "create payer statement");
        }
    }
    let writer = link_writer(&state, &link, &headers);
    let ip = client_ip(&headers);
    let mut savepoint = match sqlx::Connection::begin(&mut *tx).await {
        Ok(savepoint) => savepoint,
        Err(error) => return intake::internal(error, "begin payer consent"),
    };
    let informed = match record_informed_by_link(&mut savepoint, &context, &link).await {
        Ok(informed) => informed,
        Err(error) => return intake::internal(error, "record payer informed"),
    };
    if let Err(response) = record_consent(
        &mut savepoint,
        &context,
        &writer,
        link.lead_id,
        &body,
        ip.as_deref(),
        Some(&link.language),
        Some(informed),
    )
    .await
    {
        if let Err(error) = savepoint.rollback().await {
            return intake::internal(error, "roll back payer consent");
        }
        return refuse(tx, response).await;
    }
    if let Err(error) = savepoint.commit().await {
        return intake::internal(error, "release payer consent");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer consent");
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

pub(super) async fn record_informed_by_link(
    conn: &mut PgConnection,
    context: &LeadContext,
    link: &Link,
) -> Result<bool, sqlx::Error> {
    if context.submitted_at().is_some() {
        return Ok(false);
    }
    let names_link_payer = context.declaration.as_ref().is_some_and(|declaration| {
        declaration.is_third_party()
            && lead_payer::same_payer_key(&link.payer_key, &declaration.payer_key())
    });
    if !names_link_payer {
        return Ok(false);
    }
    let done = sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now(), payer_informed_by = NULL,
               payer_informed_via = $2, updated_at = now()
           WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
    )
    .bind(link.lead_id)
    .bind(lead_payer::INFORMED_VIA_LINK)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

pub(super) async fn patch_questionnaire(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    let writer = link_writer(&state, &link, &headers);
    let mut savepoint = match sqlx::Connection::begin(&mut *tx).await {
        Ok(savepoint) => savepoint,
        Err(error) => return intake::internal(error, "begin payer answers"),
    };
    let changed = match save_patch(
        &mut savepoint,
        &context,
        &writer,
        link.lead_id,
        &body,
        crate::app_time::today(),
    )
    .await
    {
        Ok(changed) => changed,
        Err(response) => {
            if let Err(error) = savepoint.rollback().await {
                return intake::internal(error, "roll back payer answers");
            }
            return refuse(tx, response).await;
        }
    };
    if let Err(error) = savepoint.commit().await {
        return intake::internal(error, "release payer answers");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer answers");
    }
    if changed {
        publish(&state, None, link.lead_id, Some("payer")).await;
    }
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

pub(super) async fn upload_identity_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    link_upload(state, headers, multipart, UploadKind::PayerIdentity, false).await
}

pub(super) async fn upload_register_extract(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    link_upload(state, headers, multipart, UploadKind::PayerIdentity, true).await
}

pub(super) async fn upload_funds_proof(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    link_upload(
        state,
        headers,
        multipart,
        UploadKind::PayerFundsProof,
        false,
    )
    .await
}

pub(super) async fn link_upload(
    state: AppState,
    headers: HeaderMap,
    mut multipart: Multipart,
    kind: UploadKind,
    register_extract: bool,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    if let Some(response) = upload_refusal(&context) {
        return refuse(tx, response).await;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    let built = questionnaire(
        &context,
        Viewer::Payer,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    if register_extract && !built.organisation {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "register_extract_organisation_only",
            "Only an organisation uploads a register extract",
            json!({}),
        );
    }
    let payer_name = built
        .answers
        .display_name(built.organisation)
        .unwrap_or_else(|| "payer".to_string());
    let file = match store_payer_file(
        &state,
        link.lead_id,
        kind,
        &payer_name,
        link.sent_by,
        "payer_link",
        register_extract,
        &mut multipart,
    )
    .await
    {
        Ok(file) => file,
        Err(response) => return response,
    };
    let registered = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| intake::internal(error, "begin payer upload"))?;
        let current = resolve_link(&mut tx, &headers)
            .await
            .map_err(Refusal::into_response)?;
        check_session(&current, &headers, Utc::now()).map_err(Refusal::into_response)?;
        let context = load_context(&mut tx, current.lead_id)
            .await
            .map_err(database)?
            .ok_or_else(|| Refusal::LinkRevoked.into_response())?;
        if let Some(response) = upload_refusal(&context) {
            return Err(response);
        }
        let writer = link_writer(&state, &current, &headers);
        register_payer_file(&mut tx, current.lead_id, kind, &writer, &file).await?;
        tx.commit().await.map_err(database)
    }
    .await;
    if let Err(response) = registered {
        intake::discard_stored_document(&state, file.document_id, &file.storage_key).await;
        return response;
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::CREATED).await
}

pub(super) async fn recognize_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(document_id): Path<Uuid>,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let submitted: bool = match sqlx::query_scalar(
        "SELECT submitted_at IS NOT NULL FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(link.lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(v)) => v,
        Ok(None) => false,
        Err(error) => return intake::internal(error, "check payer submission state"),
    };
    if submitted {
        return refuse(
            tx,
            coded(
                StatusCode::CONFLICT,
                "payer_submitted",
                "The questionnaire has already been submitted",
                json!({}),
            ),
        )
        .await;
    }
    const MAX_RECOGNITIONS_PER_LINK: i64 = 10;
    let recognition_count: i64 = match sqlx::query_scalar(
        r#"SELECT count(*) FROM audit_log
           WHERE action = 'identity_document_recognized'
             AND context->>'link_id' = $1"#,
    )
    .bind(link.id.to_string())
    .fetch_one(&mut *tx)
    .await
    {
        Ok(count) => count,
        Err(error) => return intake::internal(error, "count payer recognitions"),
    };
    if recognition_count >= MAX_RECOGNITIONS_PER_LINK {
        return refuse(
            tx,
            coded(
                StatusCode::TOO_MANY_REQUESTS,
                "recognition_rate_limited",
                "Recognition limit reached for this link; please enter the details manually",
                json!({}),
            ),
        )
        .await;
    }
    let upload = match sqlx::query(
        r#"SELECT d.storage_key, d.mime_type
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1
             AND u.lead_id = $2
             AND u.access_kind = 'payer'
             AND u.kind = 'payer_identity'
             AND COALESCE(d.notes, '') NOT LIKE 'Handelsregisterauszug%'
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL"#,
    )
    .bind(document_id)
    .bind(link.lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(found) => found,
        Err(error) => return intake::internal(error, "load payer upload"),
    };
    let writer = link_writer(&state, &link, &headers);
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    let storage_key = upload.as_ref().and_then(|row| {
        row.try_get::<Option<String>, _>("storage_key")
            .ok()
            .flatten()
    });
    let Some(storage_key) = storage_key else {
        return coded(
            StatusCode::NOT_FOUND,
            "not_found",
            "Document not found",
            json!({}),
        );
    };
    let mime_type = upload
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("mime_type").ok().flatten());
    let data = match crate::routes::documents::read_document_storage_bytes(
        document_id,
        &storage_key,
        mime_type.as_deref(),
        None,
        None,
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return coded(
                StatusCode::NOT_FOUND,
                "not_found",
                "Document not found",
                json!({}),
            );
        }
    };
    let found = match crate::services::identity_recognition::recognize(
        &data,
        crate::app_time::today(),
    )
    .await
    {
        Ok(found) => found,
        Err(reason) => {
            tracing::warn!(document_id = %document_id, ?reason, "payer identity recognition failed");
            return crate::routes::identity_recognition::recognition_error_response(reason);
        }
    };
    let event = writer.event(
        "identity_document_recognized",
        "document",
        document_id,
        json!({
            "lead_id": link.lead_id,
            "outcome": crate::routes::identity_recognition::recognition_status(found.as_ref()),
        }),
    );
    let recorded = async {
        let mut conn = state.db.acquire().await?;
        audit::write_in_transaction(&mut conn, &event).await
    }
    .await;
    if let Err(error) = recorded {
        return intake::internal(error, "record payer identity recognition");
    }
    (
        [
            (axum::http::header::CACHE_CONTROL, "private, no-store"),
            (axum::http::header::PRAGMA, "no-cache"),
            (axum::http::header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(crate::routes::identity_recognition::recognition_json(
            found.as_ref(),
        )),
    )
        .into_response()
}

pub(super) async fn withdraw_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(document_id): Path<Uuid>,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    match payer_submitted_at(&mut tx, link.lead_id).await {
        Ok(None) => {}
        Ok(Some(_)) => return refuse(tx, already_submitted()).await,
        Err(error) => return intake::internal(error, "load payer statement"),
    }
    let upload = match sqlx::query(
        r#"SELECT u.reviewed_at, u.kind, d.storage_key, d.patient_id, d.lead_id, d.signed_at,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1
             AND u.lead_id = $2
             AND u.access_kind = 'payer'
             AND u.kind IN ('payer_identity', 'payer_funds_proof')
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           FOR UPDATE OF u, d"#,
    )
    .bind(document_id)
    .bind(link.lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return refuse(
                tx,
                coded(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "Document not found",
                    json!({}),
                ),
            )
            .await;
        }
        Err(error) => return intake::internal(error, "lock payer upload"),
    };
    let in_use = intake::upload_taken_over(&upload)
        || upload
            .try_get::<Option<Uuid>, _>("patient_id")
            .ok()
            .flatten()
            .is_some()
        || upload.try_get::<Option<Uuid>, _>("lead_id").ok().flatten() != Some(link.lead_id)
        || upload.try_get::<bool, _>("shared").unwrap_or(true)
        || upload.try_get::<bool, _>("in_review").unwrap_or(true);
    if in_use {
        return refuse(
            tx,
            coded(
                StatusCode::CONFLICT,
                "upload_reviewed",
                "GMED has already taken over this document; ask GMED to remove it",
                json!({}),
            ),
        )
        .await;
    }
    let storage_key: Option<String> = upload.try_get("storage_key").ok().flatten();
    let kind: String = upload.try_get("kind").unwrap_or_default();
    let staged =
        match crate::routes::documents::stage_document_file_delete(storage_key.as_deref()).await {
            Ok(staged) => staged,
            Err(response) => return response,
        };
    let writer = link_writer(&state, &link, &headers);
    let result = async {
        sqlx::query(
            r#"UPDATE documents
               SET status = 'archived',
                   visibility = 'internal',
                   storage_key = NULL,
                   file_deleted_at = now(),
                   file_deleted_by = NULL,
                   file_delete_reason = 'Removed by the payer through the payer link before review'
               WHERE id = $1"#,
        )
        .bind(document_id)
        .execute(&mut *tx)
        .await?;
        let derived = crate::routes::documents::purge_document_derived_content_in_tx(
            &mut tx,
            &[document_id],
            None,
        )
        .await?;
        sqlx::query("UPDATE lead_portal_uploads SET withdrawn_at = now() WHERE document_id = $1")
            .bind(document_id)
            .execute(&mut *tx)
            .await?;
        audit::write_in_transaction(
            &mut tx,
            &writer.event(
                "payer_questionnaire_withdraw_upload",
                "document",
                document_id,
                json!({
                    "lead_id": link.lead_id,
                    "kind": kind,
                    "file_removed_from_disk": staged.is_some(),
                    "derived_content_removed": derived,
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(derived)
    }
    .await;
    let derived = match result {
        Ok(derived) => derived,
        Err(error) => {
            if let Some(staged) = staged.as_ref() {
                crate::routes::documents::rollback_staged_document_delete(staged).await;
            }
            return intake::internal(error, "withdraw payer upload");
        }
    };
    if let Some(staged) = staged.as_ref() {
        crate::routes::documents::finalize_staged_document_delete(staged).await;
    }
    for storage_key in &derived.translated_document_files {
        crate::routes::documents::remove_document_blob(storage_key).await;
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

pub(super) async fn submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    let writer = link_writer(&state, &link, &headers);
    let mut savepoint = match sqlx::Connection::begin(&mut *tx).await {
        Ok(savepoint) => savepoint,
        Err(error) => return intake::internal(error, "begin payer submit"),
    };
    let level = match submit_in_tx(
        &mut savepoint,
        &context,
        &writer,
        Viewer::Payer,
        link.lead_id,
        declared_correct(&body),
    )
    .await
    {
        Ok(level) => level,
        Err(response) => {
            if let Err(error) = savepoint.rollback().await {
                return intake::internal(error, "roll back payer submit");
            }
            return refuse(tx, response).await;
        }
    };
    if let Err(error) = savepoint.commit().await {
        return intake::internal(error, "release payer submit");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer submit");
    }
    notify_submitted(&state, link.lead_id, level).await;
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}
