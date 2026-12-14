use super::*;

#[derive(Deserialize)]
pub(super) struct UpsertDoctorRelationshipRequest {
    pub(super) target_doctor_id: Uuid,
    pub(super) target_provider_id: Option<Uuid>,
    pub(super) relationship_type: Option<String>,
    pub(super) description: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) is_active: Option<bool>,
}

pub(super) async fn list_doctor_relationships(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }

    if let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await {
        return resp;
    }

    let view_scope = match load_provider_rule_scope(&state, &auth, AccessCapability::View).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    match load_doctor_relationships_json(&state, &auth, doctor_id, &view_scope).await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn create_doctor_relationship(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpsertDoctorRelationshipRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    if let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await {
        return resp;
    }
    let relationship = match normalize_doctor_relationship_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let target_provider_id = match ensure_doctor_relationship_target(
        &state,
        doctor_id,
        relationship.target_doctor_id,
        relationship.target_provider_id,
    )
    .await
    {
        Ok(target_provider_id) => target_provider_id,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        ensure_cross_provider_use_access(&state, &auth, provider_id, target_provider_id).await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to begin doctor relationship create");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create doctor relationship",
            );
        }
    };

    let relationship_id = match sync_doctor_relationship_row(&mut tx, doctor_id, &relationship)
        .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to create doctor relationship");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create doctor relationship",
            );
        }
    };
    let reciprocal = relationship.reciprocal(doctor_id);
    if let Err(e) =
        sync_doctor_relationship_row(&mut tx, relationship.target_doctor_id, &reciprocal).await
    {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, target_doctor_id = %relationship.target_doctor_id, "Failed to create reciprocal doctor relationship");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create doctor relationship",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to commit doctor relationship create");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create doctor relationship",
        );
    }

    let relationship_id = Some(relationship_id);
    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_doctor_relationship",
        "provider_doctor_relationship",
        relationship_id,
        Some(json!({
            "provider_id": provider_id,
            "doctor_id": doctor_id,
            "target_doctor_id": relationship.target_doctor_id
        })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.doctor_relationship_created",
        provider_id,
        json!({ "provider_id": provider_id, "doctor_id": doctor_id }),
    )
    .await;
    if target_provider_id != provider_id {
        crate::realtime::publish_provider_event(
            &state,
            Some(auth.user_id),
            "provider.doctor_relationship_created",
            target_provider_id,
            json!({ "provider_id": target_provider_id, "doctor_id": relationship.target_doctor_id }),
        )
        .await;
    }

    (StatusCode::CREATED, Json(json!({ "id": relationship_id }))).into_response()
}

pub(super) async fn update_doctor_relationship(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id, relationship_id)): Path<(Uuid, Uuid, Uuid)>,
    Json(body): Json<UpsertDoctorRelationshipRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    if let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await {
        return resp;
    }
    let relationship = match normalize_doctor_relationship_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let target_provider_id = match ensure_doctor_relationship_target(
        &state,
        doctor_id,
        relationship.target_doctor_id,
        relationship.target_provider_id,
    )
    .await
    {
        Ok(target_provider_id) => target_provider_id,
        Err(resp) => return resp,
    };
    if let Err(resp) =
        ensure_cross_provider_use_access(&state, &auth, provider_id, target_provider_id).await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to begin doctor relationship update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor relationship",
            );
        }
    };
    let previous = match sqlx::query(
        r#"SELECT target_doctor_id, relationship_type
           FROM provider_doctor_relationships
           WHERE source_doctor_id = $1 AND id = $2
           FOR UPDATE"#,
    )
    .bind(doctor_id)
    .bind(relationship_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Doctor relationship not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to load doctor relationship for update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor relationship",
            );
        }
    };
    let previous_target_doctor_id = previous
        .try_get::<Uuid, _>("target_doctor_id")
        .unwrap_or(relationship.target_doctor_id);
    let previous_relationship_type = previous
        .try_get::<String, _>("relationship_type")
        .unwrap_or_else(|_| relationship.relationship_type.clone());

    match sqlx::query(
        r#"UPDATE provider_doctor_relationships
           SET target_doctor_id = $3,
               relationship_type = $4,
               description = $5,
               notes = $6,
               is_active = $7,
               updated_at = now()
           WHERE source_doctor_id = $1 AND id = $2"#,
    )
    .bind(doctor_id)
    .bind(relationship_id)
    .bind(relationship.target_doctor_id)
    .bind(&relationship.relationship_type)
    .bind(&relationship.description)
    .bind(&relationship.notes)
    .bind(relationship.is_active)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Doctor relationship not found"),
        Err(e) if is_unique_violation(&e) => {
            return err(StatusCode::CONFLICT, "Doctor relationship already exists");
        }
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to update doctor relationship");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update doctor relationship",
            );
        }
    }
    if (previous_target_doctor_id != relationship.target_doctor_id
        || previous_relationship_type != relationship.relationship_type)
        && let Err(e) = sqlx::query(
            r#"DELETE FROM provider_doctor_relationships
               WHERE source_doctor_id = $1
                 AND target_doctor_id = $2
                 AND relationship_type = $3"#,
        )
        .bind(previous_target_doctor_id)
        .bind(doctor_id)
        .bind(previous_relationship_type)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to delete stale reciprocal doctor relationship");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update doctor relationship",
        );
    }
    let reciprocal = relationship.reciprocal(doctor_id);
    if let Err(e) =
        sync_doctor_relationship_row(&mut tx, relationship.target_doctor_id, &reciprocal).await
    {
        if is_unique_violation(&e) {
            return err(StatusCode::CONFLICT, "Doctor relationship already exists");
        }
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to update reciprocal doctor relationship");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update doctor relationship",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to commit doctor relationship update");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update doctor relationship",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_doctor_relationship",
        "provider_doctor_relationship",
        Some(relationship_id),
        Some(json!({ "provider_id": provider_id, "doctor_id": doctor_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.doctor_relationship_updated",
        provider_id,
        json!({ "provider_id": provider_id, "doctor_id": doctor_id }),
    )
    .await;
    if target_provider_id != provider_id {
        crate::realtime::publish_provider_event(
            &state,
            Some(auth.user_id),
            "provider.doctor_relationship_updated",
            target_provider_id,
            json!({ "provider_id": target_provider_id, "doctor_id": relationship.target_doctor_id }),
        )
        .await;
    }

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn delete_doctor_relationship(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id, relationship_id)): Path<(Uuid, Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    if let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to begin doctor relationship delete");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete doctor relationship",
            );
        }
    };
    let deleted = match sqlx::query(
        r#"DELETE FROM provider_doctor_relationships r
           USING provider_doctors target
           WHERE r.source_doctor_id = $1
             AND r.id = $2
             AND target.id = r.target_doctor_id
           RETURNING r.target_doctor_id, r.relationship_type, target.provider_id AS target_provider_id"#,
    )
    .bind(doctor_id)
    .bind(relationship_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Doctor relationship not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to delete doctor relationship");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete doctor relationship",
            );
        }
    };
    let target_doctor_id = deleted
        .try_get::<Uuid, _>("target_doctor_id")
        .unwrap_or_default();
    let target_provider_id = deleted
        .try_get::<Uuid, _>("target_provider_id")
        .unwrap_or(provider_id);
    let relationship_type = deleted
        .try_get::<String, _>("relationship_type")
        .unwrap_or_else(|_| "professional".to_string());
    if let Err(e) = sqlx::query(
        r#"DELETE FROM provider_doctor_relationships
           WHERE source_doctor_id = $1
             AND target_doctor_id = $2
             AND relationship_type = $3"#,
    )
    .bind(target_doctor_id)
    .bind(doctor_id)
    .bind(relationship_type)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to delete reciprocal doctor relationship");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete doctor relationship",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, relationship_id = %relationship_id, "Failed to commit doctor relationship delete");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete doctor relationship",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "delete_provider_doctor_relationship",
        "provider_doctor_relationship",
        Some(relationship_id),
        Some(json!({ "provider_id": provider_id, "doctor_id": doctor_id })),
    )
    .await;
    crate::realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.doctor_relationship_deleted",
        provider_id,
        json!({ "provider_id": provider_id, "doctor_id": doctor_id }),
    )
    .await;
    if target_provider_id != provider_id {
        crate::realtime::publish_provider_event(
            &state,
            Some(auth.user_id),
            "provider.doctor_relationship_deleted",
            target_provider_id,
            json!({ "provider_id": target_provider_id, "doctor_id": target_doctor_id }),
        )
        .await;
    }

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn ensure_doctor_relationship_target(
    state: &AppState,
    source_doctor_id: Uuid,
    target_doctor_id: Uuid,
    expected_target_provider_id: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    if source_doctor_id == target_doctor_id {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor relationship target must be another doctor",
        ));
    }
    match sqlx::query(
        r#"SELECT provider_scope.provider_id, p.is_active AS provider_is_active
           FROM provider_doctors d
           JOIN LATERAL (
               SELECT l.provider_id
               FROM provider_doctor_links l
               WHERE l.doctor_id = d.id
                 AND ($2::uuid IS NULL OR l.provider_id = $2)
               ORDER BY CASE WHEN l.provider_id = $2 THEN 0 ELSE 1 END, l.created_at
               LIMIT 1
           ) provider_scope ON TRUE
           JOIN providers p ON p.id = provider_scope.provider_id
           WHERE d.id = $1"#,
    )
    .bind(target_doctor_id)
    .bind(expected_target_provider_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => {
            let target_provider_id = row.try_get::<Uuid, _>("provider_id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate doctor relationship target",
                )
            })?;
            if expected_target_provider_id.is_some_and(|value| value != target_provider_id) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor relationship target does not belong to selected provider",
                ));
            }
            if !row.try_get::<bool, _>("provider_is_active").unwrap_or(true) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor relationship target provider is inactive",
                ));
            }
            Ok(target_provider_id)
        }
        Ok(None) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor relationship target not found",
        )),
        Err(e) => {
            tracing::error!(error = %e, target_doctor_id = %target_doctor_id, "Failed to validate doctor relationship target");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate doctor relationship target",
            ))
        }
    }
}
