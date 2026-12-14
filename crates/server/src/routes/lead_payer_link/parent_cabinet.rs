use super::*;

pub(super) fn parent_context(context: LeadContext, user_id: Uuid) -> Option<LeadContext> {
    let route_by = intake::payment_route_by(
        context.declaration.as_ref(),
        &context.loaded.representation,
        Some(user_id),
    );
    (context.open && route_by == PaymentRouteBy::Guardian).then_some(context)
}

pub(super) async fn cabinet_get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    match intake::my_lead_access(&state, lead_id, auth.user_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "resolve request"),
    }
    let found = async {
        let mut conn = state.db.acquire().await?;
        Ok::<_, sqlx::Error>(
            load_context(&mut conn, lead_id)
                .await?
                .and_then(|context| parent_context(context, auth.user_id))
                .is_some(),
        )
    }
    .await;
    match found {
        Ok(true) => {
            questionnaire_response(
                &state,
                lead_id,
                Viewer::Parent(auth.user_id),
                StatusCode::OK,
            )
            .await
        }
        Ok(false) => intake::not_found(),
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

pub(super) async fn lock_parent(
    tx: &mut Transaction<'static, Postgres>,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<LeadContext, Response> {
    match intake::lock_my_lead(tx, lead_id, user_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return Err(intake::not_found()),
        Err(error) => return Err(intake::internal(error, "lock request")),
    }
    let context = load_context(tx, lead_id)
        .await
        .map_err(|error| intake::internal(error, "load payer questionnaire"))?
        .ok_or_else(intake::not_found)?;
    parent_context(context, user_id).ok_or_else(intake::not_found)
}

pub(super) async fn cabinet_patch(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_parent(&mut tx, lead_id, auth.user_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let writer = Writer::Parent {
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
        publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    }
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::OK,
    )
    .await
}

pub(super) async fn cabinet_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(response) = intake::require_patient(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_parent(&mut tx, lead_id, auth.user_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let declaration = context.declaration.clone().unwrap_or_default();
    let login_email: Option<String> =
        match sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(auth.user_id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(email) => email,
            Err(error) => return intake::internal(error, "load login e-mail"),
        };
    let confirmed_email = declaration
        .email
        .clone()
        .filter(|email| is_plausible_email(email))
        .or(login_email);
    if let Err(error) = sqlx::query(
        r#"INSERT INTO lead_payer_statements
               (lead_id, source, payer_key, confirmed_email, email_confirmed_at, answered_by_user)
           VALUES ($1, 'cabinet', $2, $3, now(), $4)
           ON CONFLICT (lead_id) DO UPDATE SET
               source = 'cabinet',
               payer_key = EXCLUDED.payer_key,
               confirmed_email = COALESCE(lead_payer_statements.confirmed_email,
                                          EXCLUDED.confirmed_email),
               email_confirmed_at = COALESCE(lead_payer_statements.email_confirmed_at,
                                             EXCLUDED.email_confirmed_at)"#,
    )
    .bind(lead_id)
    .bind(declaration.payer_key())
    .bind(confirmed_email)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        return intake::internal(error, "create payer statement");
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
    let writer = Writer::Parent {
        user_id: auth.user_id,
    };
    let ip = client_ip(&headers);
    if let Err(response) = record_consent(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        ip.as_deref(),
        None,
        Some(informed),
    )
    .await
    {
        return response;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer consent");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::OK,
    )
    .await
}

pub(super) async fn cabinet_funds_proof(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    mut multipart: Multipart,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let checked = async {
        let mut conn = state.db.acquire().await.map_err(database)?;
        let context = load_context(&mut conn, lead_id)
            .await
            .map_err(database)?
            .and_then(|context| parent_context(context, auth.user_id))
            .ok_or_else(intake::not_found)?;
        if let Some(response) = upload_refusal(&context) {
            return Err(response);
        }
        Ok(context)
    }
    .await;
    let context = match checked {
        Ok(context) => context,
        Err(response) => return response,
    };
    let built = questionnaire(
        &context,
        Viewer::Parent(auth.user_id),
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let payer_name = built
        .answers
        .display_name(false)
        .unwrap_or_else(|| "payer".to_string());
    let kind = UploadKind::PayerFundsProof;
    let file = match store_payer_file(
        &state,
        lead_id,
        kind,
        &payer_name,
        auth.user_id,
        "lead_portal",
        false,
        &mut multipart,
    )
    .await
    {
        Ok(file) => file,
        Err(response) => return response,
    };
    let registered = async {
        let mut tx = state.db.begin().await.map_err(database)?;
        let context = lock_parent(&mut tx, lead_id, auth.user_id).await?;
        if let Some(response) = upload_refusal(&context) {
            return Err(response);
        }
        let writer = Writer::Parent {
            user_id: auth.user_id,
        };
        register_payer_file(&mut tx, lead_id, kind, &writer, &file).await?;
        tx.commit().await.map_err(database)
    }
    .await;
    if let Err(response) = registered {
        intake::discard_stored_document(&state, file.document_id, &file.storage_key).await;
        return response;
    }
    publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::CREATED,
    )
    .await
}

pub(super) async fn cabinet_submit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = intake::require_patient(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_parent(&mut tx, lead_id, auth.user_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let writer = Writer::Parent {
        user_id: auth.user_id,
    };
    let level = match submit_in_tx(
        &mut tx,
        &context,
        &writer,
        Viewer::Parent(auth.user_id),
        lead_id,
        declared_correct(&body),
    )
    .await
    {
        Ok(level) => level,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer submit");
    }
    notify_submitted(&state, lead_id, level).await;
    publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::OK,
    )
    .await
}
