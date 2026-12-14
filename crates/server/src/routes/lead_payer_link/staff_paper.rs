use super::*;

pub(super) async fn mail_available(state: &AppState) -> bool {
    current_mailer(state)
        .await
        .is_ok_and(|mailer| mailer.capability().available && mailer.console_url().is_some())
}

pub(super) async fn link_emails(
    conn: &mut PgConnection,
    link_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT DISTINCT ON (kind) kind, status, error_code, created_at,
                  delivery_status, delivery_updated_at
           FROM lead_payer_link_emails
           WHERE link_id = $1
           ORDER BY kind, created_at DESC"#,
    )
    .bind(link_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut emails: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "kind": row.try_get::<String, _>("kind").ok(),
                "status": row.try_get::<String, _>("status").ok(),
                "error_code": row.try_get::<Option<String>, _>("error_code").ok().flatten(),
                "sent_at": row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                "delivery_status": row.try_get::<Option<String>, _>("delivery_status").ok().flatten(),
                "delivery_updated_at": row
                    .try_get::<Option<DateTime<Utc>>, _>("delivery_updated_at")
                    .ok()
                    .flatten(),
            })
        })
        .collect();
    emails.sort_by_key(|email| email["kind"] != json!("invitation"));
    Ok(emails)
}

pub(super) async fn newest_link(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<(Link, Option<String>, Option<String>)>, sqlx::Error> {
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LINK_COLUMNS}, u.name AS sent_by_name,
                  (SELECT e.status FROM lead_payer_link_emails e
                   WHERE e.link_id = k.id AND e.kind = 'invitation'
                   ORDER BY e.created_at DESC LIMIT 1) AS last_email_status
           FROM lead_payer_links k
           LEFT JOIN users u ON u.id = k.sent_by
           WHERE k.lead_id = $1
           ORDER BY k.created_at DESC, k.id DESC
           LIMIT 1"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some((
        Link::from_row(&row)?,
        row.try_get::<Option<String>, _>("sent_by_name")
            .ok()
            .flatten(),
        row.try_get::<Option<String>, _>("last_email_status")
            .ok()
            .flatten(),
    )))
}

pub(super) async fn staff_payload(state: &AppState, auth: &AuthUser, lead_id: Uuid) -> Response {
    let loaded = async {
        let mut conn = state.db.acquire().await?;
        let Some(context) = load_context(&mut conn, lead_id).await? else {
            return Ok(None);
        };
        let link = newest_link(&mut conn, lead_id).await?;
        let emails = match &link {
            Some((link, _, _)) => link_emails(&mut conn, link.id).await?,
            None => Vec::new(),
        };
        let manual = match &link {
            Some((link, _, _)) => manual_codes(&mut conn, link.id).await?,
            None => Vec::new(),
        };
        let usable = match &link {
            Some((link, _, _)) if link.revoked_at.is_none() && !context.converted => {
                match check_usable(&mut conn, link, context.open).await {
                    Ok(()) => true,
                    Err(Refusal::Database(error)) => return Err(error),
                    Err(_) => false,
                }
            }
            _ => false,
        };
        let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
        let risk = crate::risk::store::load(&mut conn, lead_id).await?;
        let previous = previous_questionnaires(&mut conn, lead_id).await?;
        Ok::<_, sqlx::Error>(Some((
            context, link, emails, check, risk, previous, manual, usable,
        )))
    }
    .await;
    let (context, link, emails, check, risk, previous, manual, usable) = match loaded {
        Ok(Some(found)) => found,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load payer link"),
    };
    let mail_available = mail_available(state).await;
    let blocked_reason = context.blocked_reason();
    let risk_hold = risk
        .as_ref()
        .filter(|assessment| assessment.holds_payer_link())
        .map(|assessment| {
            if assessment.status == crate::risk::store::STATUS_REJECTED {
                "rejected"
            } else {
                "review"
            }
        });
    let now = Utc::now();
    let link_json = link.map(|(link, sent_by_name, last_email_status)| {
        let status = link.status(context.statement.as_ref(), now);
        let prepared = status == "sent" && last_email_status.as_deref() != Some("sent");
        let sent_at = emails
            .iter()
            .find(|email| email["kind"] == "invitation" && email["status"] == "sent")
            .and_then(|email| email.get("sent_at"))
            .cloned();
        json!({
            "id": link.id,
            "status": if prepared { "prepared" } else { status },
            "email": link.email,
            "language": link.language,
            "sent_at": sent_at,
            "created_at": link.created_at,
            "sent_by_name": sent_by_name,
            "expires_at": link.expires_at,
            "opened_at": link.opened_at,
            "verified_at": link.verified_at,
            "revoked_at": link.revoked_at,
            "revoked_reason": link.revoked_reason,
            "last_email_status": last_email_status,
            "emails": emails,
            "manual_codes": manual,
            "can_issue_manual_code": auth.role == Role::Ceo && usable && status != "submitted",
        })
    });
    let questionnaire_value = context.statement.as_ref().map(|_| {
        questionnaire(&context, Viewer::Staff, &check, crate::app_time::today()).to_staff_json()
    });
    Json(json!({
        "mode": context.mode().map(Mode::as_str),
        "can_send": blocked_reason.is_none() && mail_available && auth.can(Capability::LeadsEdit),
        "can_prepare": blocked_reason.is_none() && state.mail_config.console_url.is_some() && auth.can(Capability::LeadsEdit),
        "blocked_reason": blocked_reason,
        "risk_hold": risk_hold,
        "mail_available": mail_available,
        "link": link_json,
        "questionnaire": questionnaire_value,
        "previous_questionnaires": previous,
    }))
    .into_response()
}

pub(super) async fn staff_get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return intake::err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    staff_payload(&state, &auth, lead_id).await
}

pub(super) async fn lock_lead(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await?
            .is_some(),
    )
}

pub(super) fn paper_refusal(context: &LeadContext) -> Option<Response> {
    let conflict =
        |code: &str, message: &str| Some(coded(StatusCode::CONFLICT, code, message, json!({})));
    if context.converted {
        return conflict("lead_converted", "The lead is converted");
    }
    if !context.open {
        return conflict("lead_deleted", "The lead is deleted");
    }
    if context.mode() != Some(Mode::Link) || context.paying_parent().is_some() {
        return conflict("no_third_party", "No third party pays");
    }
    None
}

pub(super) async fn lock_paper_context(
    tx: &mut Transaction<'static, Postgres>,
    lead_id: Uuid,
) -> Result<LeadContext, Response> {
    match lock_lead(tx, lead_id).await {
        Ok(true) => {}
        Ok(false) => return Err(intake::err(StatusCode::NOT_FOUND, "Lead not found")),
        Err(error) => return Err(intake::internal(error, "lock lead")),
    }
    let context = load_context(tx, lead_id)
        .await
        .map_err(|error| intake::internal(error, "load payer questionnaire"))?
        .ok_or_else(|| intake::err(StatusCode::NOT_FOUND, "Lead not found"))?;
    match paper_refusal(&context) {
        Some(response) => Err(response),
        None => Ok(context),
    }
}

pub(super) async fn ensure_staff_statement(
    conn: &mut PgConnection,
    context: &LeadContext,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<(), Response> {
    if context.statement.is_some() {
        return Ok(());
    }
    let payer_key = context
        .declaration
        .as_ref()
        .map(Declaration::payer_key)
        .unwrap_or(Value::Null);
    sqlx::query(
        r#"INSERT INTO lead_payer_statements (lead_id, source, payer_key, answered_by_user)
           VALUES ($1, $2, $3, $4)
           ON CONFLICT (lead_id) DO NOTHING"#,
    )
    .bind(lead_id)
    .bind(SOURCE_STAFF)
    .bind(payer_key)
    .bind(user_id)
    .execute(&mut *conn)
    .await
    .map(|_| ())
    .map_err(database)
}

pub(super) async fn paper_get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return intake::err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let refusal = async {
        let mut conn = state.db.acquire().await?;
        Ok::<_, sqlx::Error>(
            load_context(&mut conn, lead_id)
                .await?
                .map(|context| paper_refusal(&context)),
        )
    }
    .await;
    match refusal {
        Ok(None) => intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Ok(Some(Some(response))) => response,
        Ok(Some(None)) => {
            questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
        }
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

pub(super) async fn paper_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    if let Err(response) = ensure_staff_statement(&mut tx, &context, lead_id, auth.user_id).await {
        return response;
    }
    let informed = match sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now(), payer_informed_by = $2, updated_at = now()
           WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
    )
    .bind(lead_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        Ok(done) => done.rows_affected() > 0,
        Err(error) => return intake::internal(error, "record payer informed"),
    };
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    if let Err(response) = record_consent(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        None,
        Some("de"),
        Some(informed),
    )
    .await
    {
        return response;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer consent");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

pub(super) async fn paper_patch(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let mut context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    if context.statement.is_none() {
        if let Err(response) =
            ensure_staff_statement(&mut tx, &context, lead_id, auth.user_id).await
        {
            return response;
        }
        context.statement = match load_statement(&mut tx, lead_id).await {
            Ok(statement) => statement,
            Err(error) => return database(error),
        };
    }
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    let changed = match save_patch(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        crate::app_time::today(),
    )
    .await
    {
        Ok(changed) => changed,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer answers");
    }
    if changed {
        publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    }
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

pub(super) async fn paper_identity_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut patch: Map<String, Value> = match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Object(map)) => map,
        _ => return invalid_field("body", "A JSON object is expected"),
    };
    patch.remove("id_document_unreadable");
    if let Some(key) = patch
        .keys()
        .find(|key| !crate::risk::cabinet::ID_DATA_KEYS.contains(&key.as_str()))
    {
        return invalid_field(key, "Only the identity document's data are accepted here");
    }
    let today = crate::app_time::today();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let Some(statement) = context.statement.as_ref() else {
        return coded(
            StatusCode::CONFLICT,
            "payer_statement_missing",
            "The payer has not answered yet",
            json!({}),
        );
    };
    let organisation = context
        .declaration
        .as_ref()
        .is_some_and(Declaration::is_organisation);
    let next = match apply_answers_patch_with(&statement.answers, &patch, organisation, today, true)
    {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    let changed: Vec<&'static str> = crate::risk::cabinet::ID_DATA_KEYS
        .iter()
        .copied()
        .filter(|key| statement.answers.value(key) != next.value(key))
        .collect();
    if !changed.is_empty() {
        let writer = Writer::Staff {
            user_id: auth.user_id,
        };
        let stored = async {
            sqlx::query(
                r#"UPDATE lead_payer_statements SET
                       id_document_type = $2, id_document_number = $3,
                       id_issuing_authority = $4, id_issuing_country = $5,
                       id_issued_on = $6, id_valid_until = $7, updated_at = now()
                   WHERE lead_id = $1"#,
            )
            .bind(lead_id)
            .bind(&next.id_document_type)
            .bind(&next.id_document_number)
            .bind(&next.id_issuing_authority)
            .bind(&next.id_issuing_country)
            .bind(next.id_issued_on)
            .bind(next.id_valid_until)
            .execute(&mut *tx)
            .await?;
            audit::write_in_transaction(
                &mut tx,
                &writer.event(
                    "payer_identity_document_data_updated",
                    "lead",
                    lead_id,
                    json!({ "fields": changed }),
                ),
            )
            .await?;
            crate::risk::store::reassess(
                &mut tx,
                lead_id,
                crate::risk::store::Cause::Staff,
                Some(auth.user_id),
            )
            .await
        }
        .await;
        if let Err(error) = stored {
            return database(error);
        }
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer identity data");
    }
    if !changed.is_empty() {
        publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    }
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

pub(super) async fn paper_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    paper_upload(state, auth, lead_id, multipart, UploadKind::PayerIdentity).await
}

pub(super) async fn paper_funds_proof(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    paper_upload(state, auth, lead_id, multipart, UploadKind::PayerFundsProof).await
}

pub(super) async fn paper_upload(
    state: AppState,
    auth: AuthUser,
    lead_id: Uuid,
    mut multipart: Multipart,
    kind: UploadKind,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let context = match async {
        let mut conn = state.db.acquire().await.map_err(database)?;
        let context = load_context(&mut conn, lead_id)
            .await
            .map_err(database)?
            .ok_or_else(|| intake::err(StatusCode::NOT_FOUND, "Lead not found"))?;
        if let Some(response) = paper_refusal(&context).or_else(|| staff_upload_refusal(&context)) {
            return Err(response);
        }
        Ok(context)
    }
    .await
    {
        Ok(context) => context,
        Err(response) => return response,
    };
    let built = questionnaire(
        &context,
        Viewer::Staff,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let payer_name = built
        .answers
        .display_name(built.organisation)
        .unwrap_or_else(|| "payer".to_string());
    let file = match store_payer_file(
        &state,
        lead_id,
        kind,
        &payer_name,
        auth.user_id,
        "staff_paper_path",
        false,
        &mut multipart,
    )
    .await
    {
        Ok(file) => file,
        Err(response) => return response,
    };
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    let registered = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| intake::internal(error, "begin payer upload"))?;
        let context = lock_paper_context(&mut tx, lead_id).await?;
        if let Some(response) = staff_upload_refusal(&context) {
            return Err(response);
        }
        ensure_staff_statement(&mut tx, &context, lead_id, auth.user_id).await?;
        register_payer_file(&mut tx, lead_id, kind, &writer, &file).await?;
        tx.commit().await.map_err(database)
    }
    .await;
    if let Err(response) = registered {
        intake::discard_stored_document(&state, file.document_id, &file.storage_key).await;
        return response;
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::CREATED).await
}

pub(super) async fn paper_submit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    if let Err(response) = submit_in_tx(
        &mut tx,
        &context,
        &writer,
        Viewer::Staff,
        lead_id,
        declared_correct(&body),
    )
    .await
    {
        return response;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer submit");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

pub(super) async fn paper_reopen(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    if context.submitted_at().is_none() {
        return questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await;
    }
    let result = async {
        sqlx::query(
            r#"UPDATE lead_payer_statements
               SET submitted_at = NULL, declared_correct_at = NULL
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "payer_questionnaire_reopened",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "access_kind": "staff" }),
            ),
        )
        .await?;
        crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = result {
        return intake::internal(error, "reopen payer statement");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

pub(super) async fn staff_send(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    match crate::sanctions::gate::evaluate(
        &state,
        crate::sanctions::gate::Scope::lead(lead_id),
        crate::sanctions::gate::GateAction::OrderContractWork,
    )
    .await
    {
        Ok(Some(block)) => return block.response(),
        Ok(None) => {}
        Err(error) => return intake::internal(error, "evaluate sanctions gate for payer link"),
    }
    let body: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(value) => value,
            Err(_) => return invalid_field("body", "A JSON object is expected"),
        }
    };
    let language = match body.get("language") {
        None | Some(Value::Null) => None,
        Some(Value::String(language)) if LANGUAGES.contains(&language.trim()) => {
            Some(language.trim().to_string())
        }
        Some(_) => return invalid_field("language", "Not one of the languages"),
    };
    let manual = match body.get("delivery").and_then(Value::as_str) {
        None | Some("email") => false,
        Some("manual") => true,
        Some(_) => return invalid_field("delivery", "Unknown delivery method"),
    };
    let existing_token = match body.get("token") {
        None | Some(Value::Null) => None,
        Some(Value::String(token)) if is_secret(token) && !manual => Some(token.clone()),
        Some(_) => return invalid_field("token", "Invalid prepared link"),
    };
    let reuse = existing_token.is_some();
    let reopen = body.get("reopen").and_then(Value::as_bool).unwrap_or(false);
    if reuse && reopen {
        return invalid_field("reopen", "Prepare a new link to reopen the questionnaire");
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer link"),
    };
    match lock_lead(&mut tx, lead_id).await {
        Ok(true) => {}
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "lock lead"),
    }
    let context = match load_context(&mut tx, lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load payer link"),
    };
    if let Some(reason) = context.blocked_reason() {
        return coded(
            StatusCode::CONFLICT,
            reason,
            "The payer link cannot be sent now",
            json!({}),
        );
    }
    let Some(declaration) = context.third_party().cloned() else {
        return coded(
            StatusCode::CONFLICT,
            "no_third_party",
            "No third party pays",
            json!({}),
        );
    };
    if context.submitted_at().is_some() && !reopen {
        return coded(
            StatusCode::CONFLICT,
            "payer_already_submitted",
            "The payer has sent the answers; reopen them to send the link again",
            json!({}),
        );
    }
    let mailer = if manual {
        None
    } else {
        match current_mailer(&state).await {
            Ok(mailer) => Some(mailer),
            Err(code) => return mail_unavailable(code),
        }
    };
    let Some(console_url) = state
        .mail_config
        .console_url
        .as_deref()
        .map(|url| url.trim_end_matches('/').to_string())
    else {
        return error_response(&MailError::NotConfigured);
    };
    if context.submitted_at().is_some() {
        if let Err(error) = sqlx::query(
            r#"UPDATE lead_payer_statements
               SET submitted_at = NULL, declared_correct_at = NULL
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .execute(&mut *tx)
        .await
        {
            return intake::internal(error, "reopen payer statement");
        }
        if let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "payer_questionnaire_reopened",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({}),
            ),
        )
        .await
        {
            return intake::internal(error, "audit payer statement reopen");
        }
        if let Err(error) = crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await
        {
            return intake::internal(error, "reassess risk after payer statement reopen");
        }
    }
    if !reuse
        && let Err(error) = revoke_active(&mut tx, lead_id, "resent", Some(auth.user_id)).await
    {
        return intake::internal(error, "revoke payer link");
    }
    let language = language
        .or_else(|| {
            context
                .statement
                .as_ref()
                .and_then(|statement| statement.answers.language.clone())
                .filter(|language| LANGUAGES.contains(&language.as_str()))
        })
        .unwrap_or_else(|| {
            MailLanguage::from_code(context.primary_language.as_deref())
                .code()
                .to_string()
        });
    let token = existing_token.unwrap_or_else(new_secret);
    let email = declaration
        .email
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    let link = if reuse {
        let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {LINK_COLUMNS} FROM lead_payer_links k WHERE k.lead_id = $1 AND k.token_hash = $2 FOR UPDATE"
        ))).bind(lead_id).bind(hash_token(&token)).fetch_optional(&mut *tx).await {
            Ok(row) => row,
            Err(error) => return intake::internal(error, "load prepared payer link"),
        };
        let mut link = match row.as_ref().map(Link::from_row).transpose() {
            Ok(Some(link))
                if link.revoked_at.is_none()
                    && link.locked_at.is_none()
                    && link.expires_at > Utc::now()
                    && lead_payer::same_payer_key(&link.payer_key, &declaration.payer_key())
                    && normalized_email(Some(&link.email)) == normalized_email(Some(&email)) =>
            {
                link
            }
            Ok(_) => {
                return coded(
                    StatusCode::CONFLICT,
                    "payer_link_stale",
                    "Prepare a new payer link",
                    json!({}),
                );
            }
            Err(error) => return intake::internal(error, "read prepared payer link"),
        };
        if let Err(error) = sqlx::query("UPDATE lead_payer_links SET language = $2 WHERE id = $1")
            .bind(link.id)
            .bind(&language)
            .execute(&mut *tx)
            .await
        {
            return intake::internal(error, "update payer invitation language");
        }
        link.language = language;
        link
    } else {
        let inserted = sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO lead_payer_links AS k
               (lead_id, token_hash, email, language, payer_key, sent_by, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(days => $7))
           RETURNING {LINK_COLUMNS}"#
        )))
        .bind(lead_id)
        .bind(hash_token(&token))
        .bind(email)
        .bind(language)
        .bind(declaration.payer_key())
        .bind(auth.user_id)
        .bind(LINK_VALID_DAYS as i32)
        .fetch_one(&mut *tx)
        .await
        .and_then(|row| Link::from_row(&row));
        let link = match inserted {
            Ok(link) => link,
            Err(error) => return intake::internal(error, "store payer link"),
        };
        if manual
            && let Err(error) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "payer_link_prepared",
                    Some(auth.user_id),
                    "lead",
                    Some(lead_id),
                    json!({ "link_id": link.id, "language": link.language, "delivery": "manual" }),
                ),
            )
            .await
        {
            return intake::internal(error, "audit prepared payer link");
        }
        link
    };
    let contact_name = if declaration.is_organisation() {
        match crate::risk::cabinet::payer_extras(&mut tx, lead_id).await {
            Ok((mask, _)) => mask["organisation_contact_name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string),
            Err(error) => return intake::internal(error, "load the organisation's contact"),
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer link");
    }

    let agency = crate::mail::agency_identity(&state.db).await;
    let logo_url = templates::logo_url(&console_url);
    let link_url = format!("{console_url}/payer#{token}");
    let privacy_url = format!("{console_url}/legal#privacy");
    if manual {
        let mut messages = Map::new();
        for language in LANGUAGES {
            let rendered = templates::payer_invitation(&PayerInvitationEmail {
                language: MailLanguage::from_code(Some(language)),
                payer_name: declaration.payer_name().as_deref().unwrap_or_default(),
                organisation: declaration.is_organisation(),
                contact_name: contact_name.as_deref(),
                patient_name: &context.patient_name,
                link_url: &link_url,
                expires_on: crate::app_time::date_of(link.expires_at),
                privacy_url: &privacy_url,
                agency: &agency,
                logo_url: Some(&logo_url),
            });
            messages.insert(language.to_string(), json!(rendered.text));
        }
        publish(&state, Some(auth.user_id), lead_id, None).await;
        return (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({
                "id": link.id, "token": token, "url": link_url, "email": link.email,
                "expires_at": link.expires_at, "messages": messages,
            })),
        )
            .into_response();
    }
    let mail_language = MailLanguage::from_code(Some(&link.language));
    let rendered = templates::payer_invitation(&PayerInvitationEmail {
        language: mail_language,
        payer_name: declaration.payer_name().as_deref().unwrap_or_default(),
        organisation: declaration.is_organisation(),
        contact_name: contact_name.as_deref(),
        patient_name: &context.patient_name,
        link_url: &link_url,
        expires_on: crate::app_time::date_of(link.expires_at),
        privacy_url: &privacy_url,
        agency: &agency,
        logo_url: Some(&logo_url),
    });
    let outgoing = OutgoingEmail {
        to: link.email.clone(),
        subject: rendered.subject,
        text: rendered.text,
        html: rendered.html,
        idempotency_key: format!("payer-link:{}:{}", link.id, mail_language.code()),
    };
    let Some(mailer) = mailer else {
        return error_response(&MailError::NotConfigured);
    };
    let result = mailer.send(&outgoing).await;
    let logged = async {
        let mut tx = state.db.begin().await?;
        log_email(&mut tx, &link, "invitation", &result, Some(auth.user_id)).await?;
        match &result {
            Ok(_) => {
                let informed = sqlx::query(
                    r#"UPDATE lead_payer_declarations
                       SET payer_informed_at = now(), payer_informed_by = $2, updated_at = now()
                       WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
                )
                .bind(lead_id)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                    > 0;
                audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        "payer_link_sent",
                        Some(auth.user_id),
                        "lead",
                        Some(lead_id),
                        json!({
                            "link_id": link.id,
                            "language": link.language,
                            "payer_informed_recorded": informed,
                            "reopened": reopen,
                        }),
                    ),
                )
                .await?;
            }
            Err(error) => {
                if !reuse {
                    sqlx::query(
                        r#"UPDATE lead_payer_links
                       SET revoked_at = now(), revoked_by = $2, revoked_reason = 'email_failed'
                       WHERE id = $1 AND revoked_at IS NULL"#,
                    )
                    .bind(link.id)
                    .bind(auth.user_id)
                    .execute(&mut *tx)
                    .await?;
                }
                audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        "payer_link_send_failed",
                        Some(auth.user_id),
                        "lead",
                        Some(lead_id),
                        json!({ "link_id": link.id, "error_code": error.code() }),
                    ),
                )
                .await?;
            }
        }
        tx.commit().await
    }
    .await;
    if let Err(error) = logged {
        tracing::error!(%error, %lead_id, "log payer link e-mail");
        if result.is_err() && !reuse {
            let _ = sqlx::query(
                r#"UPDATE lead_payer_links
                   SET revoked_at = now(), revoked_by = $2, revoked_reason = 'email_failed'
                   WHERE id = $1 AND revoked_at IS NULL"#,
            )
            .bind(link.id)
            .bind(auth.user_id)
            .execute(&state.db)
            .await;
        }
    }
    publish(&state, Some(auth.user_id), lead_id, None).await;
    match result {
        Ok(_) => staff_payload(&state, &auth, lead_id).await,
        Err(error) => error_response(&error),
    }
}

pub(super) async fn staff_revoke(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer link"),
    };
    let context = match lock_lead(&mut tx, lead_id).await {
        Ok(true) => match load_context(&mut tx, lead_id).await {
            Ok(Some(context)) => context,
            Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(error) => return intake::internal(error, "load payer link"),
        },
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "lock lead"),
    };
    if context.converted {
        return coded(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted",
            json!({}),
        );
    }
    let revoked = match revoke_active(&mut tx, lead_id, "staff_revoked", Some(auth.user_id)).await {
        Ok(revoked) => revoked,
        Err(error) => return intake::internal(error, "revoke payer link"),
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer link");
    }
    if !revoked.is_empty() {
        publish(&state, Some(auth.user_id), lead_id, None).await;
    }
    staff_payload(&state, &auth, lead_id).await
}

pub(super) fn payer_link_inactive(reason: &str) -> Response {
    coded(
        StatusCode::CONFLICT,
        "payer_link_inactive",
        "The payer link is not active",
        json!({ "reason": reason }),
    )
}

pub(super) async fn staff_manual_code(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = auth.require_exact_role(&[Role::Ceo]) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer manual code"),
    };
    let context = match lock_lead(&mut tx, lead_id).await {
        Ok(true) => match load_context(&mut tx, lead_id).await {
            Ok(Some(context)) => context,
            Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(error) => return intake::internal(error, "load payer link"),
        },
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "lock lead"),
    };
    if context.converted {
        return coded(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted",
            json!({}),
        );
    }
    let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LINK_COLUMNS}, ({PORTAL_LEAD_SQL}) AS lead_open
           FROM lead_payer_links k
           JOIN leads l ON l.id = k.lead_id
           WHERE k.lead_id = $1 AND k.revoked_at IS NULL
           ORDER BY k.created_at DESC, k.id DESC
           LIMIT 1
           FOR UPDATE OF k"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return payer_link_inactive("none"),
        Err(error) => return intake::internal(error, "load payer link"),
    };
    let link = match Link::from_row(&row) {
        Ok(link) => link,
        Err(error) => return intake::internal(error, "read payer link"),
    };
    let lead_open = row.try_get::<bool, _>("lead_open").unwrap_or(false);
    if let Err(refusal) = check_usable(&mut tx, &link, lead_open).await {
        return match refusal {
            Refusal::LinkExpired => payer_link_inactive("expired"),
            Refusal::LinkLocked => payer_link_inactive("locked"),
            Refusal::Database(error) => intake::internal(error, "check payer link"),
            _ => payer_link_inactive("revoked"),
        };
    }
    let now = Utc::now().trunc_subsecs(6);
    if link.status(context.statement.as_ref(), now) == "submitted" {
        return payer_link_inactive("submitted");
    }
    let recent: Vec<DateTime<Utc>> = match sqlx::query_scalar(
        r#"SELECT created_at FROM lead_payer_link_manual_codes
           WHERE link_id = $1 AND created_at > $2
           ORDER BY created_at"#,
    )
    .bind(link.id)
    .bind(now - Duration::hours(1))
    .fetch_all(&mut *tx)
    .await
    {
        Ok(recent) => recent,
        Err(error) => return intake::internal(error, "count manual payer codes"),
    };
    let rate_limited = |wait: i64| {
        coded(
            StatusCode::TOO_MANY_REQUESTS,
            "code_rate_limited",
            "Please wait before issuing another code",
            json!({ "retry_after_seconds": wait.max(1) }),
        )
    };
    if let Some(last) = recent.last() {
        let wait = CODE_RESEND_SECONDS - (now - *last).num_seconds();
        if wait > 0 {
            return rate_limited(wait);
        }
    }
    if recent.len() >= CODES_PER_HOUR {
        let oldest = recent.first().copied().unwrap_or(now);
        return rate_limited((oldest + Duration::hours(1) - now).num_seconds());
    }
    let code = new_code();
    let expires_at = now + Duration::minutes(CODE_VALID_MINUTES);
    let issued = async {
        sqlx::query(
            r#"UPDATE lead_payer_links
               SET code_hash = $2, code_sent_at = $3, code_expires_at = $4, code_attempts = 0,
                   code_delivery_channel = 'manual_phone'
               WHERE id = $1"#,
        )
        .bind(link.id)
        .bind(code_hash(link.id, &code))
        .bind(now)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            r#"INSERT INTO lead_payer_link_manual_codes
                   (lead_id, link_id, issued_by, created_at, expires_at)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(lead_id)
        .bind(link.id)
        .bind(auth.user_id)
        .bind(now)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "payer_link_manual_code_issued",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "link_id": link.id, "expires_at": expires_at }),
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = issued {
        return intake::internal(error, "issue manual payer code");
    }
    publish(&state, Some(auth.user_id), lead_id, None).await;
    let mut response = Json(json!({
        "code": code,
        "expires_at": expires_at,
        "link_id": link.id,
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) async fn manual_codes(
    conn: &mut PgConnection,
    link_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT m.created_at, m.expires_at, u.name AS issued_by_name
           FROM lead_payer_link_manual_codes m
           LEFT JOIN users u ON u.id = m.issued_by
           WHERE m.link_id = $1
           ORDER BY m.created_at DESC
           LIMIT 5"#,
    )
    .bind(link_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "issued_at": row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                "expires_at": row.try_get::<DateTime<Utc>, _>("expires_at").ok(),
                "issued_by_name": row.try_get::<Option<String>, _>("issued_by_name").ok().flatten(),
            })
        })
        .collect())
}
