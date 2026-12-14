use super::*;

pub(super) async fn get_interpreter_suggestions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(appointment_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::InterpretersView) {
        return resp;
    }

    let row = match sqlx::query(
        "SELECT patient_id, interpreter_id, owner_user_id FROM appointments WHERE id = $1",
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %appointment_id, "load appointment for interpreter suggestions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load appointment",
            );
        }
    };

    let Some(row) = row else {
        return err(StatusCode::NOT_FOUND, "Appointment not found");
    };
    let patient_id = match row.try_get::<Uuid, _>("patient_id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode appointment",
            );
        }
    };
    let interpreter_id = row
        .try_get::<Option<Uuid>, _>("interpreter_id")
        .unwrap_or_default();
    let owner_user_id = row
        .try_get::<Option<Uuid>, _>("owner_user_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_patient_scope(&state, &auth, patient_id).await {
        return resp;
    }
    match crate::routes::appointments::patient_denied_by_explicit_rule(
        &state, &auth, patient_id, false,
    )
    .await
    {
        Ok(true) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Ok(false) => {}
        Err(resp) => return resp,
    }
    match crate::access::can_view_appointment_row(
        &state.db,
        crate::access::AppointmentRow {
            role: auth.role,
            user_id: auth.user_id,
            appointment_id,
            patient_id,
            interpreter_id,
            owner_user_id,
        },
        crate::access::AppointmentAccess::Read,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %appointment_id, "check appointment scope for interpreter suggestions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate appointment access",
            );
        }
    }

    let include_ceo_user_id = (auth.role == Role::Ceo).then_some(auth.user_id);
    match load_appointment_interpreter_suggestions_for_actor(
        &state.db,
        appointment_id,
        include_ceo_user_id,
    )
    .await
    {
        Ok(suggestions) => Json(suggestions).into_response(),
        Err(error) => {
            tracing::error!(error = %error, appointment_id = %appointment_id, "load interpreter suggestions");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter suggestions",
            )
        }
    }
}

pub(super) async fn list_interpreter_languages(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, false).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let result = match profile_kind {
        InterpreterProfileKind::User => {
            sqlx::query(
                r#"SELECT id, language_code, language_label, proficiency, cefr_level,
                          specialization, is_active
                   FROM interpreter_languages
                   WHERE interpreter_id = $1
                   ORDER BY is_active DESC, language_code"#,
            )
            .bind(interpreter_id)
            .fetch_all(&state.db)
            .await
        }
        InterpreterProfileKind::Standalone => {
            sqlx::query(
                r#"SELECT id, language_code, language_label, proficiency, cefr_level,
                          specialization, is_active
                   FROM interpreter_standalone_languages
                   WHERE standalone_profile_id = $1
                   ORDER BY is_active DESC, sort_order, language_code"#,
            )
            .bind(interpreter_id)
            .fetch_all(&state.db)
            .await
        }
    };

    match result {
        Ok(rows) => Json(
            rows.into_iter()
                .map(interpreter_language_row_json)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "list interpreter languages");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter languages",
            )
        }
    }
}

pub(super) async fn replace_interpreter_languages(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
    Json(body): Json<ReplaceInterpreterLanguages>,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, true).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    if body.languages.len() > 20 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many interpreter languages",
        );
    }

    let mut seen_language_codes = HashSet::new();
    let mut languages = Vec::with_capacity(body.languages.len());
    for input in body.languages {
        let Some(language_code) = normalize_language_code(&input.language_code) else {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid language code");
        };
        if !seen_language_codes.insert(language_code.clone()) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Duplicate language code");
        }
        let proficiency = input
            .proficiency
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("working");
        if !matches!(
            proficiency,
            "native" | "fluent" | "working" | "basic" | "unknown"
        ) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid proficiency");
        }
        let cefr_level = match normalize_optional_text(input.cefr_level) {
            Some(value) => {
                let normalized = value.to_uppercase();
                if !matches!(normalized.as_str(), "A1" | "A2" | "B1" | "B2" | "C1" | "C2") {
                    return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid CEFR level");
                }
                Some(normalized)
            }
            None => None,
        };

        languages.push((
            language_code,
            normalize_optional_text(input.language_label),
            proficiency.to_string(),
            cefr_level,
            normalize_optional_text(input.specialization),
        ));
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin interpreter language replace");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter languages",
            );
        }
    };

    let delete_result = match profile_kind {
        InterpreterProfileKind::User => {
            sqlx::query("DELETE FROM interpreter_languages WHERE interpreter_id = $1")
                .bind(interpreter_id)
                .execute(&mut *tx)
                .await
        }
        InterpreterProfileKind::Standalone => {
            sqlx::query(
                "DELETE FROM interpreter_standalone_languages WHERE standalone_profile_id = $1",
            )
            .bind(interpreter_id)
            .execute(&mut *tx)
            .await
        }
    };

    if let Err(error) = delete_result {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "clear interpreter languages");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter languages",
        );
    }

    for (sort_order, (language_code, language_label, proficiency, cefr_level, specialization)) in
        languages.into_iter().enumerate()
    {
        let insert_result = match profile_kind {
            InterpreterProfileKind::User => {
                sqlx::query(
                    r#"INSERT INTO interpreter_languages (
                            interpreter_id, language_code, language_label, proficiency,
                            cefr_level, specialization
                       ) VALUES ($1, $2, $3, $4, $5, $6)"#,
                )
                .bind(interpreter_id)
                .bind(language_code)
                .bind(language_label)
                .bind(proficiency)
                .bind(cefr_level)
                .bind(specialization)
                .execute(&mut *tx)
                .await
            }
            InterpreterProfileKind::Standalone => {
                sqlx::query(
                    r#"INSERT INTO interpreter_standalone_languages (
                            standalone_profile_id, language_code, language_label, proficiency,
                            cefr_level, specialization, sort_order
                       ) VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
                )
                .bind(interpreter_id)
                .bind(language_code)
                .bind(language_label)
                .bind(proficiency)
                .bind(cefr_level)
                .bind(specialization)
                .bind(sort_order as i32)
                .execute(&mut *tx)
                .await
            }
        };

        if let Err(error) = insert_result {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "insert interpreter language");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter languages",
            );
        }
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "commit interpreter languages");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter languages",
        );
    }

    Json(serde_json::json!({"ok": true})).into_response()
}

fn interpreter_language_row_json(row: sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "language_code": row.try_get::<String, _>("language_code").unwrap_or_default(),
        "language_label": row.try_get::<Option<String>, _>("language_label").unwrap_or_default(),
        "proficiency": row.try_get::<String, _>("proficiency").unwrap_or_else(|_| "working".to_string()),
        "cefr_level": row.try_get::<Option<String>, _>("cefr_level").unwrap_or_default(),
        "specialization": row.try_get::<Option<String>, _>("specialization").unwrap_or_default(),
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
    })
}

fn normalize_language_code(value: &str) -> Option<String> {
    let normalized = value.trim().to_lowercase();
    if normalized.is_empty()
        || normalized.len() > 16
        || !normalized
            .chars()
            .all(|ch| ch.is_ascii_alphabetic() || ch == '-' || ch == '_')
    {
        None
    } else {
        Some(normalized)
    }
}
