use super::*;

pub(super) async fn list_interpreter_profiles(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListInterpreterProfilesQuery>,
) -> axum::response::Response {
    if auth.role != Role::CeoAssistant
        && let Err(resp) = auth.require_capability(Capability::InterpretersView)
    {
        return resp;
    }

    let status = match normalize_optional_query_enum(
        query.status,
        &[
            "active",
            "vacation",
            "sick",
            "training",
            "blocked",
            "terminated",
        ],
        "Invalid interpreter status",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let contract_type = match normalize_optional_query_enum(
        query.contract_type,
        &["employee", "freelancer", "hourly"],
        "Invalid contract type",
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let search_pattern = format!(
        "%{}%",
        normalize_optional_text(query.search).unwrap_or_default()
    );

    let user_rows = match sqlx::query(
        r#"SELECT u.id, u.name, u.email, u.role, u.is_active,
                  COALESCE(p.profile, '{}'::jsonb) AS raw_profile,
                  p.updated_at AS profile_updated_at,
                  d.gender, d.birth_date, d.citizenships, COALESCE(d.status, 'active') AS typed_status,
                  d.contract_type, d.contract_start_date, d.contract_end_date,
                  d.employment_kind, d.phone, d.email_secure, d.address, d.emergency_contact,
                  d.medical_knowledge, d.training_history, d.work_permit_valid_until AS detail_work_permit_valid_until,
                  d.internal_notes, d.retention_delete_at, d.erasure_request_status,
                  c.confidentiality_status, c.confidentiality_signed_at, c.confidentiality_document_url,
                  c.confidentiality_document_id, confidentiality_doc.original_filename AS confidentiality_document_name,
                  c.avv_status, c.avv_signed_at, c.avv_document_url, c.avv_document_id,
                  avv_doc.original_filename AS avv_document_name, c.gdpr_training_at,
                  c.work_permit_valid_until AS compliance_work_permit_valid_until,
                  f.hourly_rate, f.salary_class, f.bank_details, f.tax_number, f.ust_idnr, f.billing_status,
                  a.access_level, a.auto_block_policy,
                  COALESCE((
                    SELECT jsonb_agg(w.value ORDER BY w.sort_order, w.value)
                    FROM interpreter_work_zones w
                    WHERE w.interpreter_id = u.id AND w.zone_type = 'country'
                  ), '[]'::jsonb) AS work_countries,
                  COALESCE((
                    SELECT jsonb_agg(w.value ORDER BY w.sort_order, w.value)
                    FROM interpreter_work_zones w
                    WHERE w.interpreter_id = u.id AND w.zone_type = 'location'
                  ), '[]'::jsonb) AS work_locations,
                  COALESCE((
                    SELECT jsonb_agg(e.label ORDER BY e.sort_order, e.label)
                    FROM interpreter_equipment e
                    WHERE e.interpreter_id = u.id
                  ), '[]'::jsonb) AS equipment,
                  COALESCE((
                    SELECT jsonb_agg(jsonb_build_object(
                        'id', cr.id,
                        'credentialType', cr.credential_type,
                        'title', cr.title,
                        'issuer', cr.issuer,
                        'issuedAt', cr.issued_at,
                        'expiresAt', cr.expires_at,
                        'documentUrl', cr.document_url,
                        'documentId', cr.document_id,
                        'documentName', credential_doc.original_filename,
                        'documentMimeType', credential_doc.mime_type,
                        'notes', cr.notes
                    ) ORDER BY cr.credential_type, cr.expires_at NULLS LAST, cr.title)
                    FROM interpreter_credentials cr
                    LEFT JOIN documents credential_doc ON credential_doc.id = cr.document_id
                    WHERE cr.interpreter_id = u.id
                  ), '[]'::jsonb) AS credentials
           FROM users u
           LEFT JOIN interpreter_profiles p ON p.user_id = u.id
           LEFT JOIN interpreter_profile_details d ON d.user_id = u.id
           LEFT JOIN interpreter_compliance_profiles c ON c.user_id = u.id
           LEFT JOIN documents confidentiality_doc ON confidentiality_doc.id = c.confidentiality_document_id
           LEFT JOIN documents avv_doc ON avv_doc.id = c.avv_document_id
           LEFT JOIN interpreter_finance_profiles f ON f.user_id = u.id
           LEFT JOIN interpreter_access_profiles a ON a.user_id = u.id
           WHERE u.role IN ('interpreter', 'teamlead_interpreter')
             AND ($1::text IS NULL OR COALESCE(d.status, 'active') = $1)
             AND ($2::text IS NULL OR d.contract_type = $2)
             AND ($3::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       u.name, u.email, d.phone, f.tax_number, f.ust_idnr
                     )) LIKE de_normalize($3)
                  OR EXISTS (SELECT 1 FROM interpreter_languages il WHERE il.interpreter_id = u.id
                             AND de_normalize(concat_ws(' ', il.language_code, il.language_label)) LIKE de_normalize($3)))
           ORDER BY u.is_active DESC, u.name"#,
    )
    .bind(status.clone())
    .bind(contract_type.clone())
    .bind(search_pattern.clone())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "list interpreter profiles");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profiles",
            );
        }
    };

    let standalone_rows = match sqlx::query(
        r#"SELECT id, name, email, role, is_active,
                  COALESCE(profile, '{}'::jsonb) AS raw_profile,
                  updated_at AS profile_updated_at
           FROM interpreter_standalone_profiles
           WHERE ($1::text IS NULL OR COALESCE(profile->>'status', 'active') = $1)
             AND ($2::text IS NULL OR profile->>'contractType' = $2)
             AND ($3::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       name, email, profile->>'phone',
                       profile->'finance'->>'taxNumber',
                       profile->'finance'->>'ustIdnr'
                     )) LIKE de_normalize($3)
                  OR EXISTS (
                       SELECT 1
                       FROM interpreter_standalone_languages il
                       WHERE il.standalone_profile_id = interpreter_standalone_profiles.id
                         AND de_normalize(concat_ws(' ', il.language_code, il.language_label)) LIKE de_normalize($3)
                  ))
           ORDER BY is_active DESC, name"#,
    )
    .bind(status)
    .bind(contract_type)
    .bind(search_pattern)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "list standalone staff profiles");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profiles",
            );
        }
    };

    let mut payload = user_rows
        .into_iter()
        .map(interpreter_profile_row_json)
        .chain(
            standalone_rows
                .into_iter()
                .map(standalone_interpreter_profile_row_json),
        )
        .collect::<Vec<_>>();
    sort_interpreter_profile_payloads(&mut payload);
    Json(payload).into_response()
}

pub(super) async fn create_standalone_interpreter_profile<D: InterpretersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateStandaloneInterpreterProfile>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::InterpretersView) {
        return resp;
    }

    let name = body.name.trim().to_string();
    if name.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Name is required");
    }
    let email = normalize_optional_text(body.email);
    if email
        .as_deref()
        .is_some_and(|value| !email_address::is_valid_email(value))
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid email");
    }
    let profile = match body.profile {
        Some(value) => match normalize_profile_payload(&deps, value) {
            Ok(value) => normalize_standalone_profile_defaults(value),
            Err(resp) => return resp,
        },
        None => normalize_standalone_profile_defaults(json!({})),
    };
    let finance_fields = changed_finance_fields(&json!({}), &profile);
    if let Err(resp) = ensure_finance_change_allowed(&auth, None, &finance_fields) {
        return resp;
    }

    match sqlx::query(
        r#"INSERT INTO interpreter_standalone_profiles (name, email, profile, updated_by)
           VALUES ($1, $2, $3, $4)
           RETURNING id, name, email, role, is_active,
                     COALESCE(profile, '{}'::jsonb) AS raw_profile,
                     updated_at AS profile_updated_at"#,
    )
    .bind(name)
    .bind(email)
    .bind(&profile)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let payload = standalone_interpreter_profile_row_json(row);
            let profile_id = payload
                .get("id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok());
            state.audit_sender.try_send(audit::domain_event(
                "create_interpreter_profile",
                Some(auth.user_id),
                "interpreter",
                profile_id,
                json!({
                    "profile_kind": "external",
                    "finance_fields_changed": finance_fields,
                }),
            ));
            Json(payload).into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "create standalone staff profile");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create staff profile",
            )
        }
    }
}

pub(super) async fn get_interpreter_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = ensure_interpreter_profile_access(&state, &auth, interpreter_id, false).await
    {
        return resp;
    }

    match load_interpreter_profile_payload(&state, interpreter_id).await {
        Ok(Some(mut payload)) => {
            if auth.role == Role::Interpreter {
                redact_interpreter_self_profile(&mut payload);
            }
            Json(payload).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Interpreter not found"),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "get interpreter profile");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profile",
            )
        }
    }
}

pub(super) async fn update_interpreter_profile<D: InterpretersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
    Json(body): Json<Value>,
    deps: D,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, true).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let incoming_profile = match normalize_profile_payload(&deps, body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let changed_sections: Vec<String> = incoming_profile
        .as_object()
        .map(|sections| sections.keys().cloned().collect())
        .unwrap_or_default();
    let existing_profile = match load_interpreter_profile_payload(&state, interpreter_id).await {
        Ok(Some(payload)) => payload
            .get("profile")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
        Ok(None) => return err(StatusCode::NOT_FOUND, "Interpreter not found"),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "load interpreter profile before update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profile",
            );
        }
    };
    let mut profile = merge_profile_payload(existing_profile.clone(), incoming_profile);
    let finance_fields_changed = changed_finance_fields(&existing_profile, &profile);
    if let Err(resp) =
        ensure_finance_change_allowed(&auth, Some(interpreter_id), &finance_fields_changed)
    {
        return resp;
    }
    let audit_profile_update = |profile: &Value| {
        state.audit_sender.try_send(audit::domain_event(
            "update_interpreter_profile",
            Some(auth.user_id),
            "interpreter",
            Some(interpreter_id),
            json!({
                "changed_sections": changed_sections,
                "finance_fields_changed": finance_fields_changed,
                "status": profile.get("status").cloned(),
            }),
        ));
    };

    if profile_kind == InterpreterProfileKind::Standalone {
        profile = normalize_standalone_profile_defaults(profile);
        if let Err(error) = sqlx::query(
            r#"UPDATE interpreter_standalone_profiles
               SET profile = $2,
                   updated_by = $3,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(interpreter_id)
        .bind(&profile)
        .bind(auth.user_id)
        .execute(&state.db)
        .await
        {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "update standalone staff profile");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter profile",
            );
        }
        audit_profile_update(&profile);

        return match load_interpreter_profile_payload(&state, interpreter_id).await {
            Ok(Some(payload)) => Json(payload).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Interpreter not found"),
            Err(error) => {
                tracing::error!(error = %error, interpreter_id = %interpreter_id, "load saved standalone staff profile");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load interpreter profile",
                )
            }
        };
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin interpreter profile update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter profile",
            );
        }
    };

    if let Err(error) = sqlx::query(
        r#"INSERT INTO interpreter_profiles (user_id, profile, updated_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (user_id)
           DO UPDATE SET profile = EXCLUDED.profile,
                         updated_by = EXCLUDED.updated_by,
                         updated_at = now()"#,
    )
    .bind(interpreter_id)
    .bind(&profile)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "update raw interpreter profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter profile",
        );
    }

    if let Err(resp) =
        save_structured_interpreter_profile(&deps, &mut tx, interpreter_id, auth.user_id, &profile)
            .await
    {
        return resp;
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "commit interpreter profile");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter profile",
        );
    }
    audit_profile_update(&profile);

    match load_interpreter_profile_payload(&state, interpreter_id).await {
        Ok(Some(payload)) => Json(payload).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Interpreter not found"),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "load saved interpreter profile");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profile",
            )
        }
    }
}
