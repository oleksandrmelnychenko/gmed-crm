//! One file per message, with an optional caption. The UI drains its queue
//! sequentially so a retry never has to resend a successful attachment.
use super::*;
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart},
};
use gmed_mod_platform::messages::{CHAT_ATTACHMENT_MAX_BYTES, scan_chat_attachment};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/video-calls/{call_id}/chat/attachments", post(upload))
        .route(
            "/video-calls/{call_id}/chat/attachments/{seq}",
            get(download).delete(remove),
        )
        .layer(DefaultBodyLimit::max(CHAT_ATTACHMENT_MAX_BYTES + 64 * 1024))
}

#[derive(Serialize, Deserialize)]
pub(super) struct Caption {
    pub text: String,
    pub filename: String,
    pub mime: String,
}

pub(super) struct Encrypted {
    pub caption: Caption,
    pub size: i64,
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub key: String,
}

fn invalid() -> Response {
    coded(
        StatusCode::BAD_REQUEST,
        "invalid_attachment",
        "Expected a file and message metadata",
    )
}

async fn upload(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    mut form: Multipart,
) -> Result<Json<Value>, Response> {
    thread(&state, &auth, id).await?;
    let mut input = None;
    let mut file = None;
    while let Some(field) = form.next_field().await.map_err(|_| invalid())? {
        match field.name() {
            Some("message") if input.is_none() => {
                let bytes = field.bytes().await.map_err(|_| invalid())?;
                if bytes.len() > 32 * 1024 {
                    return Err(invalid());
                }
                input = Some(serde_json::from_slice::<Send>(&bytes).map_err(|_| invalid())?);
            }
            Some("file") if file.is_none() => {
                let name = field.file_name().ok_or_else(invalid)?.to_owned();
                let mime = field
                    .content_type()
                    .unwrap_or("application/octet-stream")
                    .to_owned();
                let bytes = field.bytes().await.map_err(|e| {
                    coded(
                        e.status(),
                        "attachment_upload_failed",
                        "Failed to read file",
                    )
                })?;
                file = Some((name, mime, bytes));
            }
            _ => return Err(invalid()),
        }
    }
    let input = input.ok_or_else(invalid)?;
    let (filename, declared, bytes) = file.ok_or_else(invalid)?;
    let mime = scan_chat_attachment(auth.user_id, &filename, &declared, &bytes).await?;
    let (ciphertext, nonce, key) = state
        .message_keys
        .encrypt_aad(
            Domain::ChatAttachments,
            aad(id, auth.user_id, input.client_id).as_bytes(),
            &bytes,
        )
        .map_err(failed)?;
    let attachment = Encrypted {
        caption: Caption {
            text: input.text.trim().to_owned(),
            filename,
            mime,
        },
        size: bytes.len() as i64,
        ciphertext,
        nonce,
        key,
    };
    drop(bytes);
    // Check membership again after the upload and scan.
    save(&state, &auth, id, input, Some(attachment)).await
}

fn decrypt_caption(
    state: &AppState,
    row: &sqlx::postgres::PgRow,
    binding: &str,
) -> Result<Caption, Response> {
    let metadata = state
        .message_keys
        .decrypt_to_string_aad(
            row.get("key_id"),
            Domain::DirectMessages,
            binding.as_bytes(),
            row.get("ciphertext"),
            row.get("nonce"),
        )
        .map_err(failed)?;
    serde_json::from_str(&metadata).map_err(failed)
}

async fn download(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(ctx): Extension<AuditContext>,
    Path((id, seq)): Path<(Uuid, i64)>,
) -> Result<Response, Response> {
    let group = thread(&state, &auth, id).await?;
    let row = sqlx::query(
        "SELECT sender_id,client_id,ciphertext,nonce,key_id,attachment_ciphertext,attachment_key_id,attachment_nonce
         FROM video_call_chat_messages WHERE call_id=$1 AND seq=$2 AND created_at >= $3 AND attachment_size IS NOT NULL")
        .bind(id).bind(seq).bind(group.joined).fetch_optional(&state.db).await.map_err(failed)?.ok_or_else(missing)?;
    let binding = aad(id, row.get("sender_id"), row.get("client_id"));
    let caption = decrypt_caption(&state, &row, &binding)?;
    let data = state
        .message_keys
        .decrypt_aad(
            row.get("attachment_key_id"),
            Domain::ChatAttachments,
            binding.as_bytes(),
            row.get("attachment_ciphertext"),
            row.get("attachment_nonce"),
        )
        .map_err(failed)?;
    ctx.set_action("video_call_chat_attachment_downloaded");
    ctx.set_entity("video_call", id);
    Response::builder()
        .header("content-type", caption.mime)
        .header(
            "content-disposition",
            gmed_doc_engine::content_disposition::attachment(&caption.filename),
        )
        .header("cache-control", "private, no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(data))
        .map_err(failed)
}

/// Preserve the message and client_id so a delayed retry cannot restore the file.
/// The call lock orders removal revisions, sends and changes of patient scope.
async fn remove(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, seq)): Path<(Uuid, i64)>,
) -> Result<Json<Value>, Response> {
    let group = thread(&state, &auth, id).await?;
    let sender = auth.user_id;
    let mut tx = state.db.begin().await.map_err(failed)?;
    lock_thread(&mut tx, &group).await?;
    let row = sqlx::query(
        "SELECT client_id, ciphertext, nonce, key_id, attachment_deleted_rev
         FROM video_call_chat_messages
         WHERE call_id=$1 AND seq=$2 AND sender_id=$3 AND created_at >= $4
           AND (attachment_size IS NOT NULL OR attachment_deleted_rev IS NOT NULL)
         FOR UPDATE",
    )
    .bind(id)
    .bind(seq)
    .bind(sender)
    .bind(group.joined)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    .ok_or_else(missing)?;
    if row
        .get::<Option<i64>, _>("attachment_deleted_rev")
        .is_some()
    {
        tx.commit().await.map_err(failed)?;
        return Ok(Json(json!({"ok":true})));
    }

    // Filename and MIME type are inside the encrypted metadata. Keep only the
    // caption, encrypted in the same format as an ordinary text message.
    let binding = aad(id, sender, row.get("client_id"));
    let caption = decrypt_caption(&state, &row, &binding)?;
    let (ct, nonce, key) = state
        .message_keys
        .encrypt_str_aad(Domain::DirectMessages, binding.as_bytes(), &caption.text)
        .map_err(failed)?;
    sqlx::query(
        "UPDATE video_call_chat_messages SET ciphertext=$4, nonce=$5, key_id=$6,
            attachment_size=NULL, attachment_ciphertext=NULL, attachment_nonce=NULL, attachment_key_id=NULL,
            attachment_deleted_rev=(SELECT COALESCE(MAX(attachment_deleted_rev),0)+1
                FROM video_call_chat_messages WHERE call_id=$1)
         WHERE call_id=$1 AND seq=$2 AND sender_id=$3",
    )
    .bind(id).bind(seq).bind(sender).bind(ct).bind(nonce).bind(key)
    .execute(&mut *tx).await.map_err(failed)?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "video_call_chat_attachment_deleted",
            Some(sender),
            "video_call",
            Some(id),
            json!({"seq":seq}),
        ),
    )
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;
    Ok(Json(json!({"ok":true})))
}
