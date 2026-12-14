use super::*;

#[derive(Deserialize)]
pub(super) struct MessageKeyQuery {
    pub(super) fingerprint: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpsertMessageKeyRequest {
    #[allow(dead_code)]
    pub(super) algorithm: String,
    #[allow(dead_code)]
    pub(super) public_key: String,
}

#[allow(clippy::result_large_err)]
pub(super) fn decode_base64_message_field(
    value: &str,
    field: &str,
) -> Result<Vec<u8>, axum::response::Response> {
    BASE64
        .decode(value.trim())
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, field))
}

#[allow(clippy::result_large_err)]
pub(super) fn decode_fixed_base64_message_field(
    value: &str,
    field: &str,
    expected_size: usize,
) -> Result<Vec<u8>, axum::response::Response> {
    let value = value.trim();
    let max_encoded_size = expected_size.div_ceil(3) * 4;
    if value.len() > max_encoded_size {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, field));
    }
    let bytes = decode_base64_message_field(value, field)?;
    if bytes.len() != expected_size {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, field));
    }
    Ok(bytes)
}

#[cfg(test)]
pub(super) fn is_valid_message_key_fingerprint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

pub(super) async fn load_message_key_row(
    state: &AppState,
    user_id: Uuid,
    fingerprint: Option<&str>,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    let row =
        if let Some(fingerprint) = fingerprint.map(str::trim).filter(|value| !value.is_empty()) {
            sqlx::query(
                r#"SELECT id, user_id, fingerprint, algorithm, public_key, is_active, created_at
               FROM user_message_keys
               WHERE user_id = $1
                 AND fingerprint = $2
                 AND revoked_at IS NULL
               LIMIT 1"#,
            )
            .bind(user_id)
            .bind(fingerprint)
            .fetch_optional(&state.db)
            .await
        } else {
            sqlx::query(
                r#"SELECT id, user_id, fingerprint, algorithm, public_key, is_active, created_at
               FROM user_message_keys
               WHERE user_id = $1
                 AND is_active = true
                 AND revoked_at IS NULL
               ORDER BY created_at DESC
               LIMIT 1"#,
            )
            .bind(user_id)
            .fetch_optional(&state.db)
            .await
        };

    row.map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, fingerprint = ?fingerprint, "load message key");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load message key",
        )
    })
}

pub(super) fn build_message_key_json(row: &sqlx::postgres::PgRow) -> Value {
    let public_key = row.try_get::<Vec<u8>, _>("public_key").unwrap_or_default();
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "user_id": row.try_get::<Uuid, _>("user_id").unwrap_or_else(|_| Uuid::nil()),
        "fingerprint": row.try_get::<String, _>("fingerprint").unwrap_or_default(),
        "algorithm": row.try_get::<String, _>("algorithm").unwrap_or_default(),
        "public_key": BASE64.encode(public_key),
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

pub(super) async fn get_my_e2e_key(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    match load_message_key_row(&state, auth.user_id, None).await {
        Ok(Some(row)) => Json(build_message_key_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Message key not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn get_peer_e2e_key<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    Query(query): Query<MessageKeyQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    if user_id != auth.user_id
        && let Err(resp) = ensure_message_peer_access(&deps, &state, &auth, user_id).await
    {
        return resp;
    }

    match load_message_key_row(&state, user_id, query.fingerprint.as_deref()).await {
        Ok(Some(row)) => Json(build_message_key_json(&row)).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Message key not found"),
        Err(resp) => resp,
    }
}

pub(super) const E2E_MESSAGE_KEY_SIZE: usize = 32;

pub(super) async fn write_new_private_chat_file(
    path: &std::path::Path,
    bytes: &[u8],
) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600);
    }
    let mut file = opts.open(path).await?;
    file.write_all(bytes).await?;
    file.sync_all().await?;
    Ok(())
}

pub(super) fn is_safe_chat_file_key(file_key: &str) -> bool {
    if file_key.is_empty() || file_key.contains('\0') {
        return false;
    }
    let path = std::path::Path::new(file_key);
    let mut comps = path.components();
    matches!(comps.next(), Some(std::path::Component::Normal(_))) && comps.next().is_none()
}

pub(super) fn verify_e2e_decryption_proof<D: MessagesDeps>(
    deps: &D,
    e2e_key_b64: Option<&str>,
    stored_ciphertext: &[u8],
    stored_nonce: &[u8],
    expected_plaintext: &[u8],
) -> Result<(), axum::response::Response> {
    let Some(encoded_key) = e2e_key_b64.map(str::trim).filter(|v| !v.is_empty()) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A valid e2e_key proof is required to convert end-to-end messages",
        ));
    };
    let key_bytes =
        decode_fixed_base64_message_field(encoded_key, "Invalid e2e_key", E2E_MESSAGE_KEY_SIZE)?;
    if stored_nonce.len() != E2E_NONCE_SIZE {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Stored end-to-end nonce is invalid",
        ));
    }
    let decrypted = deps
        .decrypt_aes256_gcm(&key_bytes, stored_nonce, stored_ciphertext)
        .map_err(|error| match error {
            E2eAesDecryptError::InvalidKey => {
                err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid e2e_key")
            }
            E2eAesDecryptError::InvalidNonce => err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Stored end-to-end nonce is invalid",
            ),
            E2eAesDecryptError::DecryptFailed => err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Decryption proof does not match stored ciphertext",
            ),
        })?;
    if !bool::from(decrypted.as_slice().ct_eq(expected_plaintext)) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Decryption proof does not match submitted plaintext",
        ));
    }
    Ok(())
}

pub(super) async fn upsert_my_e2e_key(
    Extension(auth): Extension<AuthUser>,
    Json(_body): Json<UpsertMessageKeyRequest>,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    err(
        StatusCode::GONE,
        "End-to-end chat encryption has been retired",
    )
}
