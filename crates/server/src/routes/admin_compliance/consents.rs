use super::*;

pub(super) async fn lift_processing_restriction(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<LiftProcessingRestrictionRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminCompliance) {
        return e;
    }
    if let Err(response) = ensure_patient_visible(&state, &auth, patient_id).await {
        return response;
    }

    let reason = body.reason.trim();
    if reason.len() < 10 || reason.len() > 2000 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reason must be between 10 and 2000 characters",
        );
    }

    let lifted_at = Utc::now();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin lift processing restriction tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to lift processing restriction",
            );
        }
    };
    let lifted = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE patients
           SET legal_status = legal_status || $2,
               updated_at = now()
           WHERE id = $1
             AND COALESCE((legal_status->>'processing_restricted')::boolean, false)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(json!({
        "processing_restricted": false,
        "processing_restriction_lifted_at": lifted_at.to_rfc3339(),
        "processing_restriction_lifted_by": auth.user_id.to_string(),
    }))
    .fetch_optional(&mut *tx)
    .await;

    match lifted {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::CONFLICT, "patient processing is not restricted"),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "lift processing restriction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to lift processing restriction",
            );
        }
    }

    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "processing_restriction_lifted",
            Some(auth.user_id),
            "patient",
            Some(patient_id),
            json!({
                "reason": reason,
                "lifted_at": lifted_at.to_rfc3339(),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_id, "audit lift processing restriction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to lift processing restriction",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit lift processing restriction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to lift processing restriction",
        );
    }

    Json(json!({
        "ok": true,
        "patient_id": patient_id,
        "restricted": false,
        "lifted_at": lifted_at.to_rfc3339(),
    }))
    .into_response()
}

pub(super) async fn list_patient_recipients(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_capability(PRIVACY_REGISTER_READERS) {
        return e;
    }
    if let Err(response) = ensure_patient_visible(&state, &auth, patient_id).await {
        return response;
    }

    let rows = sqlx::query(
        r#"SELECT 'provider' AS kind, p.name AS recipient, ds.channel AS detail,
                  d.auto_name AS subject, ds.shared_at AS since, ds.revoked_at AS until,
                  p.email AS contact
           FROM document_shares ds
           JOIN documents d ON d.id = ds.document_id
           JOIN providers p ON p.id = ds.shared_with_provider_id
           WHERE d.patient_id = $1
           UNION ALL
           SELECT 'staff', u.name, u.role, NULL, pa.assigned_at, pa.revoked_at, u.email
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1 AND u.role <> 'patient'
           UNION ALL
           SELECT 'signature_provider', 'Skribble (' || r.provider_account || ')', r.status,
                  d.auto_name, r.created_at, NULL,
                  (SELECT string_agg(s->>'email', ', ') FROM jsonb_array_elements(r.signers) s)
           FROM document_signature_requests r
           JOIN documents d ON d.id = r.source_document_id
           WHERE d.patient_id = $1
           UNION ALL
           -- Every further document of a package went to the provider too.
           SELECT 'signature_provider', 'Skribble (' || r.provider_account || ')', r.status,
                  d.auto_name, r.created_at, NULL,
                  (SELECT string_agg(s->>'email', ', ') FROM jsonb_array_elements(r.signers) s)
           FROM document_signature_members m
           JOIN document_signature_requests r ON r.id = m.request_id
           JOIN documents d ON d.id = m.document_id
           WHERE d.patient_id = $1
           UNION ALL
           -- Informational attachments are sent to the provider as well.
           SELECT 'signature_provider', 'Skribble (' || r.provider_account || ')', r.status,
                  d.auto_name, r.created_at, NULL,
                  (SELECT string_agg(s->>'email', ', ') FROM jsonb_array_elements(r.signers) s)
           FROM document_signature_attachments a
           JOIN document_signature_requests r ON r.id = a.request_id
           JOIN documents d ON d.id = a.document_id
           WHERE d.patient_id = $1
           ORDER BY since DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await;

    match rows {
        Ok(rows) => Json(
            rows.iter()
                .map(|row| {
                    json!({
                        "kind": row.try_get::<String, _>("kind").unwrap_or_default(),
                        "recipient": row.try_get::<String, _>("recipient").unwrap_or_default(),
                        "detail": row.try_get::<Option<String>, _>("detail").unwrap_or_default(),
                        "subject": row.try_get::<Option<String>, _>("subject").unwrap_or_default(),
                        "contact": row.try_get::<Option<String>, _>("contact").unwrap_or_default(),
                        "since": row.try_get::<Option<DateTime<Utc>>, _>("since").unwrap_or_default().map(|v| v.to_rfc3339()),
                        "until": row.try_get::<Option<DateTime<Utc>>, _>("until").unwrap_or_default().map(|v| v.to_rfc3339()),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recipients",
            )
        }
    }
}

pub(super) async fn list_patient_consents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = require_consent_reader(&auth) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    match sqlx::query(
        r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                  concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                  u.name AS managed_by_name,
                  cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at,
                  cr.context, cr.created_at
           FROM consent_records cr
           JOIN patients p ON p.id = cr.patient_id
           JOIN users u ON u.id = cr.user_id
           WHERE cr.patient_id = $1
           ORDER BY cr.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let data = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                        "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
                        "managed_by_name": row.try_get::<String, _>("managed_by_name").unwrap_or_default(),
                        "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
                        "granted": row.try_get::<bool, _>("granted").unwrap_or(false),
                        "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "note": row.try_get::<Option<serde_json::Value>, _>("context").unwrap_or_default().and_then(|value| value.get("note").cloned()),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient consents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient consents",
            )
        }
    }
}

pub(super) async fn upsert_patient_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<UpsertPatientConsentRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    let consent_type = match normalize_consent_type(&body.consent_type) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let action = body.action.trim().to_lowercase();
    if !matches!(action.as_str(), "grant" | "revoke") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid consent action");
    }
    let note = normalize_optional(body.note.as_deref());
    let happened_at = chrono::Utc::now();
    let expires_at = if action == "grant" {
        match resolve_consent_expires_at(body.expires_at.as_deref(), happened_at) {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin patient consent update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient consent state",
            );
        }
    };
    let closed_active_rows = sqlx::query(
        "UPDATE consent_records SET revoked_at = $3 WHERE patient_id = $1 AND consent_type = $2 AND granted = true AND revoked_at IS NULL",
    )
    .bind(patient_id)
    .bind(&consent_type)
    .bind(happened_at)
    .execute(&mut *tx)
    .await;

    let closed_active_rows = match closed_active_rows {
        Ok(result) => result.rows_affected(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "close active patient consents");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient consent state",
            );
        }
    };

    let created = sqlx::query(
        r#"INSERT INTO consent_records (
                patient_id, user_id, consent_type, granted, granted_at, expires_at, revoked_at, context
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8
           )
           RETURNING id, patient_id, consent_type, granted, granted_at, expires_at, revoked_at, context, created_at"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&consent_type)
    .bind(action == "grant")
    .bind(if action == "grant" {
        Some(happened_at)
    } else {
        None
    })
    .bind(expires_at)
    .bind(if action == "revoke" {
        Some(happened_at)
    } else {
        None
    })
    .bind(json!({
        "note": note.clone(),
        "action": action.clone(),
        "closed_active_rows": closed_active_rows,
    }))
    .fetch_one(&mut *tx)
    .await;

    let created = match created {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "insert patient consent");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save patient consent",
            );
        }
    };
    let revoked_shares = if action == "revoke" {
        match revoke_shares_covered_by_consent(
            &mut tx,
            patient_id,
            &consent_type,
            auth.user_id,
            happened_at,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_id, "revoke shares of a withdrawn consent");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save patient consent",
                );
            }
        }
    } else {
        RevokedConsentShares::default()
    };
    let legal_status_items_withdrawn = if action == "revoke" {
        match crate::routes::patients::withdraw_document_bound_items(
            &mut *tx,
            patient_id,
            &[consent_type.as_str()],
            happened_at,
        )
        .await
        {
            Ok(keys) => keys,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_id, "untick the legal status of a withdrawn consent");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save patient consent",
                );
            }
        }
    } else {
        Vec::new()
    };
    let audit_action = if action == "grant" {
        "consent_granted"
    } else {
        "consent_revoked"
    };
    let consent_audit_event = audit::domain_event(
        audit_action,
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "consent_type": consent_type,
            "note": note,
            "closed_active_rows": closed_active_rows,
            "expires_at": expires_at.as_ref().map(|value| value.to_rfc3339()),
            "revoked_share_count": revoked_shares.share_ids.len(),
            "third_party_sharing_revoked": revoked_shares.third_party_sharing_revoked,
            "legal_status_items_withdrawn": legal_status_items_withdrawn,
        }),
    );
    if let Err(e) = audit::write_in_transaction(&mut tx, &consent_audit_event).await {
        tracing::error!(error = %e, patient_id = %patient_id, "write patient consent audit");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save patient consent",
        );
    }
    if !revoked_shares.share_ids.is_empty() {
        let share_audit_event = audit::domain_event(
            "revoke_document_share_bundle",
            Some(auth.user_id),
            "patient",
            Some(patient_id),
            json!({
                "mode": "consent_revoked",
                "consent_type": consent_type,
                "revoked_share_count": revoked_shares.share_ids.len(),
                "revoked_share_ids": revoked_shares.share_ids,
                "revoked_document_ids": revoked_shares.document_ids,
                "revoked_at": happened_at.to_rfc3339(),
            }),
        );
        if let Err(e) = audit::write_in_transaction(&mut tx, &share_audit_event).await {
            tracing::error!(error = %e, patient_id = %patient_id, "write revoked share bundle audit");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save patient consent",
            );
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit patient consent");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save patient consent",
        );
    }

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        if action == "grant" {
            "consent.granted"
        } else {
            "consent.revoked"
        },
        patient_id,
        json!({
            "consent_type": consent_type,
            "action": action,
            "closed_active_rows": closed_active_rows,
            "expires_at": expires_at.as_ref().map(|value| value.to_rfc3339()),
        }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": created.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "patient_id": created.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
            "consent_type": created.try_get::<String, _>("consent_type").unwrap_or_default(),
            "granted": created.try_get::<bool, _>("granted").unwrap_or(false),
            "granted_at": created.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "expires_at": created.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "revoked_at": created.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "note": created.try_get::<Option<serde_json::Value>, _>("context").unwrap_or_default().and_then(|value| value.get("note").cloned()),
            "created_at": created.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "revoked_share_count": revoked_shares.share_ids.len(),
            "third_party_sharing_revoked": revoked_shares.third_party_sharing_revoked,
            "legal_status_items_withdrawn": legal_status_items_withdrawn,
        })),
    )
        .into_response()
}

#[derive(Default)]
pub(super) struct RevokedConsentShares {
    pub(super) share_ids: Vec<Uuid>,
    pub(super) document_ids: Vec<Uuid>,
    pub(super) third_party_sharing_revoked: bool,
}

pub(super) async fn revoke_shares_covered_by_consent(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    consent_type: &str,
    actor_id: Uuid,
    revoked_at: DateTime<Utc>,
) -> Result<RevokedConsentShares, sqlx::Error> {
    let mut revoked = RevokedConsentShares::default();
    let rows = if let Some(channel) = consent_type.strip_prefix("document_share_") {
        sqlx::query(
            r#"UPDATE document_shares ds
               SET revoked_at = $3
               FROM documents d, users recipient
               WHERE ds.document_id = d.id
                 AND d.patient_id = $1
                 AND ds.revoked_at IS NULL
                 AND ds.channel = $2
                 AND recipient.id = ds.shared_with_user_id
                 AND recipient.role = 'patient'
               RETURNING ds.id, ds.document_id"#,
        )
        .bind(patient_id)
        .bind(channel)
        .bind(revoked_at)
        .fetch_all(&mut **tx)
        .await?
    } else if crate::routes::documents::THIRD_PARTY_SHARING_CONSENTS.contains(&consent_type) {
        sqlx::query(
            r#"UPDATE patients
               SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(patient_id)
        .bind(json!({
            "third_party_sharing_revoked_at": revoked_at.to_rfc3339(),
            "third_party_sharing_revoked_by": actor_id.to_string(),
            "third_party_sharing_revoked_consent": consent_type,
        }))
        .execute(&mut **tx)
        .await?;
        revoked.third_party_sharing_revoked = true;
        sqlx::query(
            r#"UPDATE document_shares ds
               SET revoked_at = $2
               FROM documents d
               WHERE ds.document_id = d.id
                 AND d.patient_id = $1
                 AND ds.revoked_at IS NULL
                 AND ds.shared_with_provider_id IS NOT NULL
               RETURNING ds.id, ds.document_id"#,
        )
        .bind(patient_id)
        .bind(revoked_at)
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };
    for row in &rows {
        revoked.share_ids.push(row.try_get("id")?);
        let document_id: Uuid = row.try_get("document_id")?;
        if !revoked.document_ids.contains(&document_id) {
            revoked.document_ids.push(document_id);
        }
    }
    Ok(revoked)
}

pub(super) async fn patient_lookup(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<PatientLookupQuery>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::ComplianceView])
    {
        return e;
    }
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{}%", value.replace('%', "\\%").replace('_', "\\_")));
    let not_denied =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "p.id").await {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT p.id, p.patient_id, p.first_name, p.last_name
           FROM patients p
           WHERE ($1::text IS NULL
              OR p.patient_id ILIKE $1
              OR concat_ws(' ', p.first_name, p.last_name) ILIKE $1)
             AND {not_denied}
           ORDER BY p.patient_id
           LIMIT 500"#
    )))
    .bind(search)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
                        "first_name": row.try_get::<Option<String>, _>("first_name").unwrap_or_default(),
                        "last_name": row.try_get::<Option<String>, _>("last_name").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "compliance patient lookup");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load patients")
        }
    }
}

pub(super) async fn consent_dashboard(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = require_consent_reader(&auth) {
        return e;
    }

    let requires_assignment = access::requires_patient_assignment(auth.role);
    let not_denied =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "cr.patient_id").await
        {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let scope = format!(
        r#"cr.patient_id IS NOT NULL
                 AND (NOT $2::boolean OR EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
                 ))
                 AND {not_denied}"#
    );

    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        r#"SELECT count(*)
               FROM consent_records cr
               WHERE {scope}"#
    )))
    .bind(auth.user_id)
    .bind(requires_assignment)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let granted = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        r#"SELECT count(*)
               FROM consent_records cr
               WHERE {scope}
                 AND cr.granted = true
                 AND cr.revoked_at IS NULL
                 AND (cr.expires_at IS NULL OR cr.expires_at > now())"#
    )))
    .bind(auth.user_id)
    .bind(requires_assignment)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let revoked = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
        r#"SELECT count(*)
               FROM consent_records cr
               WHERE {scope}
                 AND cr.revoked_at IS NOT NULL"#
    )))
    .bind(auth.user_id)
    .bind(requires_assignment)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let by_type = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT cr.consent_type,
                      count(*) AS total_count,
                      count(*) FILTER (
                          WHERE cr.granted = true
                            AND cr.revoked_at IS NULL
                            AND (cr.expires_at IS NULL OR cr.expires_at > now())
                      ) AS active_count
               FROM consent_records cr
               WHERE {scope}
               GROUP BY cr.consent_type
               ORDER BY cr.consent_type"#
    )))
    .bind(auth.user_id)
    .bind(requires_assignment)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let recent_changes = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE {scope}
               ORDER BY cr.created_at DESC
               LIMIT 20"#
    )))
    .bind(auth.user_id)
    .bind(requires_assignment)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    Json(serde_json::json!({
        "total": total,
        "granted_active": granted,
        "revoked": revoked,
        "by_type": by_type.into_iter().map(|row| serde_json::json!({
            "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
            "total": row.try_get::<i64, _>("total_count").unwrap_or_default(),
            "active": row.try_get::<i64, _>("active_count").unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "recent_changes": recent_changes.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
            "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
            "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
            "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
            "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
            "granted": row.try_get::<bool, _>("granted").unwrap_or(false),
            "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

pub(super) async fn expired_consents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = require_consent_reader(&auth) {
        return e;
    }

    let requires_assignment = access::requires_patient_assignment(auth.role);
    let not_denied =
        match crate::routes::patients::patient_not_denied_sql(&state, &auth, "cr.patient_id").await
        {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let rows = if requires_assignment {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted_at, cr.expires_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE cr.patient_id IS NOT NULL
                 AND cr.granted = true
                 AND cr.revoked_at IS NULL
                 AND cr.expires_at IS NOT NULL
                 AND cr.expires_at < now()
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )
                 AND {not_denied}
               ORDER BY cr.expires_at ASC
               LIMIT 100"#
        )))
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted_at, cr.expires_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE cr.patient_id IS NOT NULL
                 AND cr.granted = true
                 AND cr.revoked_at IS NULL
                 AND cr.expires_at IS NOT NULL
                 AND cr.expires_at < now()
                 AND {not_denied}
               ORDER BY cr.expires_at ASC
               LIMIT 100"#
        )))
        .fetch_all(&state.db)
        .await
    };

    match rows {
        Ok(rows) => {
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                        "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
                        "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
                        "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
                        "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    })
                })
                .collect();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "expired consents");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn ensure_patient_visible(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "check patient existence");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient",
                )
            })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if auth.role == Role::Ceo {
        return Ok(());
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, patient_id = %patient_id, "check patient access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    };
    let visible = if access::requires_patient_assignment(auth.role) {
        access::staff_user_can_view_patient(&state.db, auth.user_id, auth.role, patient_id)
            .await
            .map_err(failed)?
    } else {
        !matches!(
            access::resolve_explicit_resource_access(
                &state.db,
                auth.user_id,
                auth.role,
                gmed_domain::access::resource_access::ResourceAccessRequest {
                    resource_type: gmed_domain::access::resource_access::ResourceType::Patient,
                    resource_id: patient_id,
                    capability: gmed_domain::access::resource_access::AccessCapability::View,
                    is_medical: false,
                },
            )
            .await
            .map_err(failed)?,
            gmed_domain::access::resource_access::ResourceAccessDecision::Deny(_)
        )
    };

    if visible {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}
