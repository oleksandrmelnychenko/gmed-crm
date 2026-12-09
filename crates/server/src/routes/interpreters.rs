use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Multipart, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::{collections::HashSet, str::FromStr};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::file_scan::{FileScanOutcome, scan_upload_bytes};
use crate::file_sniff::validate_upload_magic_bytes;
use crate::routes::documents::{
    MAX_FILE_SIZE, NewStoredDocument, persist_document_file, read_document_storage_bytes,
};
use crate::services::interpreter_suggestions::load_appointment_interpreter_suggestions_for_actor;
use crate::state::AppState;
use crate::{access, audit};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/interpreters",
            get(list_interpreter_profiles).post(create_standalone_interpreter_profile),
        )
        .route(
            "/interpreters/{interpreter_id}/profile",
            get(get_interpreter_profile).put(update_interpreter_profile),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/operations",
            get(get_interpreter_profile_operations),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/documents",
            post(upload_interpreter_profile_document),
        )
        .route(
            "/interpreters/{interpreter_id}/profile/documents/{document_id}/download",
            get(download_interpreter_profile_document),
        )
        .route(
            "/appointments/{appointment_id}/interpreter-suggestions",
            get(get_interpreter_suggestions),
        )
        .route(
            "/interpreters/{interpreter_id}/languages",
            get(list_interpreter_languages).post(replace_interpreter_languages),
        )
}

#[derive(Deserialize)]
struct ListInterpreterProfilesQuery {
    status: Option<String>,
    contract_type: Option<String>,
    search: Option<String>,
}

#[derive(Deserialize)]
struct CreateStandaloneInterpreterProfile {
    name: String,
    email: Option<String>,
    profile: Option<Value>,
}

#[derive(Deserialize)]
struct ReplaceInterpreterLanguages {
    languages: Vec<InterpreterLanguageInput>,
}

#[derive(Deserialize)]
struct InterpreterLanguageInput {
    #[serde(alias = "languageCode")]
    language_code: String,
    #[serde(alias = "languageLabel")]
    language_label: Option<String>,
    proficiency: Option<String>,
    #[serde(alias = "cefrLevel", alias = "level")]
    cefr_level: Option<String>,
    specialization: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InterpreterProfileKind {
    User,
    Standalone,
}

async fn list_interpreter_profiles(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListInterpreterProfilesQuery>,
) -> axum::response::Response {
    // The CEO Assistant reads the list too, read-only (owner decision
    // 2026-10-11, QA final-C S3-C5). It gets no `interpreters.view`: that
    // capability also opens the profile create below.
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

async fn create_standalone_interpreter_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateStandaloneInterpreterProfile>,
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
        .is_some_and(|value| !crate::email_address::is_valid_email(value))
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid email");
    }
    let profile = match body.profile {
        Some(value) => match normalize_profile_payload(value) {
            Ok(value) => normalize_standalone_profile_defaults(value),
            Err(resp) => return resp,
        },
        None => normalize_standalone_profile_defaults(json!({})),
    };
    // Pay data in a new profile is a finance write like any other.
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
            // Field names only; the values of pay data never reach the audit.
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

async fn get_interpreter_profile(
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

async fn update_interpreter_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, true).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let incoming_profile = match normalize_profile_payload(body) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    // Status, contract and compliance (AVV, confidentiality, work permit,
    // credentials) live in this profile; every change is audited.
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
    // The form always sends the finance block: an unchanged one is ignored, a
    // changed one needs `interpreters.manage` and is never the caller's own.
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
                // Field names only; the values of pay data never reach the audit.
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
        save_structured_interpreter_profile(&mut tx, interpreter_id, auth.user_id, &profile).await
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

async fn get_interpreter_profile_operations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = ensure_interpreter_profile_access(&state, &auth, interpreter_id, false).await
    {
        return resp;
    }

    // A patient manager reads the visits, reports and tasks of its own
    // patients only; a role without the finance right gets no prices
    // (QA final-C sibling audit 2026-11-13).
    let viewer = OperationsViewer {
        assigned_to: (auth.role == Role::PatientManager).then_some(auth.user_id),
        show_money: auth.role.can_see_financial_data(),
    };
    match load_interpreter_operations_payload(&state, interpreter_id, viewer).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "load interpreter operations profile");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter operations",
            )
        }
    }
}

async fn upload_interpreter_profile_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(interpreter_id): Path<Uuid>,
    mut multipart: Multipart,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, true).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let mut file_data: Option<Vec<u8>> = None;
    let mut file_name: Option<String> = None;
    let mut mime_type = String::from("application/octet-stream");
    let mut document_kind = String::from("other");
    let mut auto_name: Option<String> = None;
    let mut notes: Option<String> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                if let Some(content_type) = field.content_type() {
                    mime_type = content_type.to_string();
                }
                match field.bytes().await {
                    Ok(bytes) => {
                        if bytes.len() > MAX_FILE_SIZE {
                            return crate::file_sniff::upload_too_large(MAX_FILE_SIZE);
                        }
                        file_data = Some(bytes.to_vec());
                    }
                    Err(error) => {
                        tracing::error!(error = %error, interpreter_id = %interpreter_id, "read interpreter profile document upload");
                        return crate::file_sniff::upload_read_failure(&error, MAX_FILE_SIZE);
                    }
                }
            }
            "document_kind" | "documentKind" => {
                document_kind = parse_multipart_text(field).await.unwrap_or_default();
            }
            "auto_name" | "autoName" => {
                auto_name = parse_multipart_optional_text(field).await;
            }
            "notes" => {
                notes = parse_multipart_optional_text(field).await;
            }
            _ => {}
        }
    }

    let Some(document_kind) = normalize_interpreter_profile_document_kind(&document_kind) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid document kind");
    };
    // The contract / AVV is filed by the roles that manage interpreters
    // (`interpreters.manage`) and the CEO; other kinds stay as before.
    if document_kind == "avv" && !can_manage_interpreter_pay_data(&auth) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the interpreter team lead or the CEO can upload a contract or AVV",
        );
    }
    let data = match file_data {
        Some(data) if !data.is_empty() => data,
        _ => return err(StatusCode::BAD_REQUEST, "No file uploaded"),
    };
    match validate_upload_magic_bytes(file_name.as_deref(), Some(mime_type.as_str()), &data) {
        Ok(Some(validated_mime)) => mime_type = validated_mime,
        Ok(None) => {}
        Err(message) => return crate::file_sniff::upload_refusal(message),
    }
    match scan_upload_bytes(file_name.as_deref(), &data).await {
        Ok(FileScanOutcome::Clean) => {}
        Ok(FileScanOutcome::Skipped) => {
            tracing::warn!(
                size_bytes = data.len(),
                "virus scanner unavailable; interpreter profile document scan skipped"
            );
        }
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    }

    let original_filename = file_name.unwrap_or_else(|| "interpreter-profile-document".to_string());
    let resolved_auto_name = auto_name.unwrap_or_else(|| {
        format!(
            "{} - {}",
            interpreter_profile_document_kind_label(document_kind),
            original_filename
        )
    });
    let persist_input = NewStoredDocument {
        document_id: None,
        document_number: None,
        patient_id: None,
        lead_id: None,
        order_id: None,
        appointment_id: None,
        auto_name: resolved_auto_name.as_str(),
        original_filename: original_filename.as_str(),
        art: "interpreter_profile_document",
        category: Some(document_kind),
        status: "active",
        visibility: "internal",
        is_medical: false,
        mime_type: mime_type.as_str(),
        klinik: None,
        ursprung: Some("interpreter_profile"),
        notes: notes.as_deref(),
        document_direction: Some("incoming"),
        document_variant: Some("original"),
        document_language: None,
        access_category: Some("internal"),
        document_date: Some(crate::app_time::today()),
        source_person: Some("interpreter_profile"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: Some("GMED"),
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id: None,
        replaces_document_id: None,
        version_number: 1,
        uploaded_by: auth.user_id,
    };
    let (document_id, file_size, original_filename, _storage_key) =
        match persist_document_file(&state, &data, &persist_input).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let link_result = match profile_kind {
        InterpreterProfileKind::User => {
            sqlx::query(
                r#"INSERT INTO interpreter_profile_documents (
                        document_id, interpreter_id, document_kind, uploaded_by
                   ) VALUES ($1, $2, $3, $4)
                   ON CONFLICT (document_id)
                   DO UPDATE SET interpreter_id = EXCLUDED.interpreter_id,
                                 document_kind = EXCLUDED.document_kind,
                                 uploaded_by = EXCLUDED.uploaded_by"#,
            )
            .bind(document_id)
            .bind(interpreter_id)
            .bind(document_kind)
            .bind(auth.user_id)
            .execute(&state.db)
            .await
        }
        InterpreterProfileKind::Standalone => {
            sqlx::query(
                r#"INSERT INTO interpreter_standalone_profile_documents (
                        document_id, standalone_profile_id, document_kind, uploaded_by
                   ) VALUES ($1, $2, $3, $4)
                   ON CONFLICT (document_id)
                   DO UPDATE SET standalone_profile_id = EXCLUDED.standalone_profile_id,
                                 document_kind = EXCLUDED.document_kind,
                                 uploaded_by = EXCLUDED.uploaded_by"#,
            )
            .bind(document_id)
            .bind(interpreter_id)
            .bind(document_kind)
            .bind(auth.user_id)
            .execute(&state.db)
            .await
        }
    };

    if let Err(error) = link_result {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "link interpreter profile document");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to link interpreter profile document",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "upload_interpreter_profile_document",
        Some(auth.user_id),
        "document",
        Some(document_id),
        json!({
            "interpreter_id": interpreter_id,
            "profile_kind": match profile_kind {
                InterpreterProfileKind::User => "user",
                InterpreterProfileKind::Standalone => "external",
            },
            "document_kind": document_kind,
            "mime_type": mime_type.as_str(),
            "file_size": file_size,
        }),
    ));

    Json(json!({
        "ok": true,
        "id": document_id,
        "document_id": document_id,
        "documentKind": document_kind,
        "original_filename": original_filename,
        "mime_type": mime_type,
        "file_size": file_size,
        "download_url": format!("/interpreters/{interpreter_id}/profile/documents/{document_id}/download"),
    }))
    .into_response()
}

async fn download_interpreter_profile_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((interpreter_id, document_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    let profile_kind =
        match ensure_interpreter_profile_access(&state, &auth, interpreter_id, false).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let document_result = match profile_kind {
        InterpreterProfileKind::User => {
            sqlx::query(
                r#"SELECT d.auto_name, d.original_filename, d.mime_type, d.storage_key,
                          d.file_deleted_at, ipd.document_kind
                   FROM interpreter_profile_documents ipd
                   JOIN documents d ON d.id = ipd.document_id
                   WHERE ipd.interpreter_id = $1
                     AND ipd.document_id = $2"#,
            )
            .bind(interpreter_id)
            .bind(document_id)
            .fetch_optional(&state.db)
            .await
        }
        InterpreterProfileKind::Standalone => {
            sqlx::query(
                r#"SELECT d.auto_name, d.original_filename, d.mime_type, d.storage_key,
                          d.file_deleted_at, ipd.document_kind
                   FROM interpreter_standalone_profile_documents ipd
                   JOIN documents d ON d.id = ipd.document_id
                   WHERE ipd.standalone_profile_id = $1
                     AND ipd.document_id = $2"#,
            )
            .bind(interpreter_id)
            .bind(document_id)
            .fetch_optional(&state.db)
            .await
        }
    };

    let row = match document_result {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "load interpreter profile document");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreter profile document",
            );
        }
    };

    let Some(storage_key) = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default()
    else {
        if row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at")
            .unwrap_or_default()
            .is_some()
        {
            return err(StatusCode::GONE, "Document file was deleted");
        }
        return err(StatusCode::NOT_FOUND, "Document file is not stored");
    };
    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "document".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());
    let data = match read_document_storage_bytes(
        document_id,
        storage_key.as_str(),
        Some(mime_type.as_str()),
        Some(filename.as_str()),
        Some(auto_name.as_str()),
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return super::contracts::coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Document file not found on disk",
            );
        }
    };

    let safe_mime_type = sanitize_download_header_value(&mime_type, "application/octet-stream");
    let disposition = crate::content_disposition::attachment(&filename);
    match axum::response::Response::builder()
        .header("content-type", safe_mime_type)
        .header("content-disposition", disposition)
        .body(Body::from(data))
    {
        Ok(response) => response.into_response(),
        Err(error) => {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "build interpreter profile document download response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build document download",
            )
        }
    }
}

async fn get_interpreter_suggestions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(appointment_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) =
        auth.require_any_role(&[Role::PatientManager, Role::TeamleadInterpreter, Role::Ceo])
    {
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

async fn list_interpreter_languages(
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

async fn replace_interpreter_languages(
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

/// Who reads an interpreter's operations profile.
#[derive(Debug, Clone, Copy)]
struct OperationsViewer {
    /// `Some(user)`: only patients with an active assignment of that user
    /// (patient manager). `None`: every patient of the interpreter.
    assigned_to: Option<Uuid>,
    /// Prices and billing totals only for roles with the finance right.
    show_money: bool,
}

async fn load_interpreter_operations_payload(
    state: &AppState,
    interpreter_id: Uuid,
    viewer: OperationsViewer,
) -> Result<Value, sqlx::Error> {
    let summary_row = sqlx::query(
        r#"SELECT
                (SELECT COUNT(DISTINCT a.patient_id)
                   FROM appointments a
                  WHERE a.interpreter_id = $1
                    AND a.interpreter_response IS DISTINCT FROM 'declined') AS assigned_patients,
                (SELECT COUNT(DISTINCT a.patient_id)
                   FROM appointments a
                   JOIN patients p ON p.id = a.patient_id
                  WHERE a.interpreter_id = $1
                    AND a.interpreter_response IS DISTINCT FROM 'declined'
                    AND p.is_active = true
                    AND a.status <> 'cancelled') AS active_patients,
                (SELECT COUNT(*)
                   FROM appointments a
                  WHERE a.interpreter_id = $1
                    AND a.interpreter_response IS DISTINCT FROM 'declined'
                    AND a.date >= date_trunc('month', CURRENT_DATE)::date
                    AND a.date < (date_trunc('month', CURRENT_DATE) + interval '1 month')::date
                    AND a.status <> 'cancelled') AS appointments_this_month,
                (SELECT COUNT(*)
                   FROM appointments a
                  WHERE a.interpreter_id = $1
                    AND a.interpreter_response IS DISTINCT FROM 'declined'
                    AND a.date >= CURRENT_DATE
                    AND a.date < CURRENT_DATE + interval '30 days'
                    AND a.status <> 'cancelled') AS appointments_next_30_days,
                (SELECT COUNT(*)
                   FROM appointments a
                  WHERE a.interpreter_id = $1
                    AND a.interpreter_response IS DISTINCT FROM 'declined'
                    AND a.status = 'completed') AS completed_appointments,
                (SELECT ROUND(COALESCE(SUM(
                    CASE
                        WHEN a.time_start IS NOT NULL
                         AND a.time_end IS NOT NULL
                        THEN EXTRACT(EPOCH FROM (
                            (COALESCE(a.end_date, a.date)::timestamp + a.time_end)
                            - (a.date::timestamp + a.time_start)
                        )) / 3600.0
                        ELSE 0
                    END
                ), 0)::numeric, 2)
                   FROM appointments a
                  WHERE a.interpreter_id = $1
                    AND a.interpreter_response IS DISTINCT FROM 'declined'
                    AND a.date >= date_trunc('week', CURRENT_DATE)::date
                    AND a.date < (date_trunc('week', CURRENT_DATE) + interval '7 days')::date
                    AND a.status <> 'cancelled') AS booked_hours_week,
                (SELECT ROUND(AVG(f.interpreter_score)::numeric, 2)
                   FROM patient_feedback_forms f
                  WHERE f.interpreter_id = $1
                    AND f.interpreter_score IS NOT NULL) AS average_feedback_score,
                (SELECT COUNT(*)
                   FROM patient_feedback_forms f
                  WHERE f.interpreter_id = $1
                    AND f.interpreter_score IS NOT NULL) AS feedback_count,
                (SELECT COUNT(*)
                   FROM interpreter_reports ir
                  WHERE ir.interpreter_id = $1
                    AND ir.approval_status = 'approved'
                    AND ir.billing_reversed_at IS NULL) AS approved_reports,
                (SELECT COUNT(*)
                   FROM interpreter_reports ir
                  WHERE ir.interpreter_id = $1
                    AND ir.approval_status = 'pending') AS pending_reports,
                (SELECT ROUND(COALESCE(SUM(ir.hours), 0)::numeric, 2)
                   FROM interpreter_reports ir
                  WHERE ir.interpreter_id = $1
                    AND ir.approval_status = 'approved'
                    AND ir.billing_reversed_at IS NULL) AS approved_report_hours,
                (SELECT COUNT(*)
                   FROM tasks t
                  WHERE t.assigned_to = $1
                    AND t.deleted_at IS NULL
                    AND t.status NOT IN ('completed', 'cancelled')) AS active_tasks,
                (SELECT COUNT(*)
                   FROM tasks t
                  WHERE t.assigned_to = $1
                    AND t.deleted_at IS NULL
                    AND t.status NOT IN ('completed', 'cancelled')
                    AND t.due_date IS NOT NULL
                    AND t.due_date < now()) AS overdue_tasks,
                (SELECT COUNT(*)
                   FROM order_leistungen ol
                   JOIN interpreter_reports ir ON ir.id = ol.source_interpreter_report_id
                  WHERE ir.interpreter_id = $1
                    AND ir.billing_reversed_at IS NULL
                    AND ol.status <> 'cancelled') AS synced_billing_lines,
                (SELECT COALESCE(SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent)), 0)
                   FROM order_leistungen ol
                   JOIN interpreter_reports ir ON ir.id = ol.source_interpreter_report_id
                  WHERE ir.interpreter_id = $1
                    AND ir.billing_reversed_at IS NULL
                    AND ol.status <> 'cancelled') AS synced_billing_net,
                (SELECT p.profile
                   FROM interpreter_profiles p
                  WHERE p.user_id = $1) AS raw_profile"#,
    )
    .bind(interpreter_id)
    .fetch_one(&state.db)
    .await?;

    let raw_profile = summary_row
        .try_get::<Option<Value>, _>("raw_profile")
        .unwrap_or_default();
    let capacity_hours_week = raw_profile
        .as_ref()
        .and_then(|profile| f64_from_profile_number(profile, "weeklyCapacityHours"));
    let booked_hours_week = summary_row
        .try_get::<Option<Decimal>, _>("booked_hours_week")
        .unwrap_or_default()
        .and_then(decimal_to_f64)
        .unwrap_or(0.0);
    let utilization_percent = capacity_hours_week
        .filter(|capacity| *capacity > 0.0)
        .map(|capacity| ((booked_hours_week / capacity) * 100.0).round());

    let patient_rows = sqlx::query(
        r#"SELECT p.id AS patient_id, p.patient_id AS patient_code,
                  p.first_name, p.last_name,
                  COUNT(a.id) AS appointment_count,
                  MAX(a.date) FILTER (WHERE a.date <= CURRENT_DATE) AS last_appointment_date,
                  -- A visit already completed today is not the next one (QA T2-29).
                  MIN(a.date) FILTER (
                    WHERE a.date >= CURRENT_DATE
                      AND a.status IN ('planned', 'confirmed', 'in_progress')
                  ) AS next_appointment_date,
                  COALESCE(BOOL_OR(
                    a.date >= CURRENT_DATE AND a.status IN ('planned', 'confirmed', 'in_progress')
                  ), false) AS active_relation,
                  pref.preference
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN interpreter_patient_preferences pref
                  ON pref.patient_id = p.id
                 AND pref.interpreter_id = $1
           WHERE a.interpreter_id = $1
             -- A declined booking is not the interpreter's visit: the lists
             -- follow the same rule as the summary counts above (QA D-17).
             AND a.interpreter_response IS DISTINCT FROM 'declined'
             AND ($2::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments scoped_assignment
                 WHERE scoped_assignment.patient_id = a.patient_id
                   AND scoped_assignment.user_id = $2
                   AND scoped_assignment.revoked_at IS NULL
             ))
           GROUP BY p.id, pref.preference
           ORDER BY active_relation DESC,
                    next_appointment_date ASC NULLS LAST,
                    last_appointment_date DESC NULLS LAST,
                    p.last_name, p.first_name
           LIMIT 12"#,
    )
    .bind(interpreter_id)
    .bind(viewer.assigned_to)
    .fetch_all(&state.db)
    .await?;

    let upcoming_rows = sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end,
                  a.status, a.interpreter_response, a.location,
                  p.id AS patient_id, p.patient_id AS patient_code,
                  p.first_name, p.last_name,
                  o.id AS order_id, o.order_number
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN orders o ON o.id = a.order_id
           WHERE a.interpreter_id = $1
             -- A visit over several days is ahead until its last day; a
             -- completed one is not ahead any more (QA T2-29).
             AND COALESCE(a.end_date, a.date) >= CURRENT_DATE
             AND a.status IN ('planned', 'confirmed', 'in_progress')
             AND a.interpreter_response IS DISTINCT FROM 'declined'
             AND ($2::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments scoped_assignment
                 WHERE scoped_assignment.patient_id = a.patient_id
                   AND scoped_assignment.user_id = $2
                   AND scoped_assignment.revoked_at IS NULL
             ))
           ORDER BY a.date ASC, a.time_start ASC NULLS LAST
           LIMIT 8"#,
    )
    .bind(interpreter_id)
    .bind(viewer.assigned_to)
    .fetch_all(&state.db)
    .await?;

    let task_rows = sqlx::query(
        r#"SELECT t.id, t.title, t.status, t.priority, t.due_date,
                  p.id AS patient_id, p.patient_id AS patient_code,
                  p.first_name, p.last_name,
                  o.id AS order_id, o.order_number,
                  t.appointment_id
           FROM tasks t
           LEFT JOIN patients p ON p.id = t.patient_id
           LEFT JOIN orders o ON o.id = t.order_id
           WHERE t.assigned_to = $1
             AND t.deleted_at IS NULL
             AND t.status NOT IN ('completed', 'cancelled')
             AND ($2::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments scoped_assignment
                 WHERE scoped_assignment.patient_id = t.patient_id
                   AND scoped_assignment.user_id = $2
                   AND scoped_assignment.revoked_at IS NULL
             ))
           ORDER BY CASE t.priority
                        WHEN 'urgent' THEN 0
                        WHEN 'high' THEN 1
                        WHEN 'normal' THEN 2
                        ELSE 3
                    END,
                    t.due_date ASC NULLS LAST,
                    t.created_at DESC
           LIMIT 8"#,
    )
    .bind(interpreter_id)
    .bind(viewer.assigned_to)
    .fetch_all(&state.db)
    .await?;

    let report_rows = sqlx::query(
        r#"SELECT ir.id, ir.appointment_id, ir.hours, ir.approval_status,
                  ir.created_at, a.title AS appointment_title, a.date,
                  p.id AS patient_id, p.patient_id AS patient_code,
                  p.first_name, p.last_name,
                  ol.id AS billing_line_id, ol.status AS billing_status
           FROM interpreter_reports ir
           JOIN appointments a ON a.id = ir.appointment_id
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN order_leistungen ol
             ON ol.source_interpreter_report_id = ir.id
            AND ol.status <> 'cancelled'
           WHERE ir.interpreter_id = $1
             AND ($2::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments scoped_assignment
                 WHERE scoped_assignment.patient_id = a.patient_id
                   AND scoped_assignment.user_id = $2
                   AND scoped_assignment.revoked_at IS NULL
             ))
           ORDER BY ir.created_at DESC
           LIMIT 8"#,
    )
    .bind(interpreter_id)
    .bind(viewer.assigned_to)
    .fetch_all(&state.db)
    .await?;

    let billing_rows = sqlx::query(
        r#"SELECT ol.id, ol.order_id, o.order_number, ol.description,
                  ol.quantity, ol.unit_price, ol.currency, ol.status,
                  ir.id AS report_id, ir.hours
           FROM order_leistungen ol
           JOIN interpreter_reports ir ON ir.id = ol.source_interpreter_report_id
           JOIN orders o ON o.id = ol.order_id
           WHERE ir.interpreter_id = $1
             AND ir.billing_reversed_at IS NULL
             AND ol.status <> 'cancelled'
             AND ($2::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments scoped_assignment
                 WHERE scoped_assignment.patient_id = o.patient_id
                   AND scoped_assignment.user_id = $2
                   AND scoped_assignment.revoked_at IS NULL
             ))
           ORDER BY ol.created_at DESC
           LIMIT 8"#,
    )
    .bind(interpreter_id)
    .bind(viewer.assigned_to)
    .fetch_all(&state.db)
    .await?;

    Ok(serde_json::json!({
        "summary": {
            "assigned_patients": row_i64(&summary_row, "assigned_patients"),
            "active_patients": row_i64(&summary_row, "active_patients"),
            "appointments_this_month": row_i64(&summary_row, "appointments_this_month"),
            "appointments_next_30_days": row_i64(&summary_row, "appointments_next_30_days"),
            "completed_appointments": row_i64(&summary_row, "completed_appointments"),
            "booked_hours_week": booked_hours_week,
            "capacity_hours_week": capacity_hours_week,
            "utilization_percent": utilization_percent,
            "average_feedback_score": optional_decimal_json(&summary_row, "average_feedback_score"),
            "feedback_count": row_i64(&summary_row, "feedback_count"),
            "approved_reports": row_i64(&summary_row, "approved_reports"),
            "pending_reports": row_i64(&summary_row, "pending_reports"),
            "approved_report_hours": decimal_json_or_zero(&summary_row, "approved_report_hours"),
            "active_tasks": row_i64(&summary_row, "active_tasks"),
            "overdue_tasks": row_i64(&summary_row, "overdue_tasks"),
            "synced_billing_lines": row_i64(&summary_row, "synced_billing_lines"),
            "synced_billing_net": if viewer.show_money { decimal_json_or_zero(&summary_row, "synced_billing_net") } else { Value::Null },
        },
        "patients": patient_rows.into_iter().map(|row| serde_json::json!({
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            "patient_code": row.try_get::<String, _>("patient_code").unwrap_or_default(),
            "patient_name": person_name_from_row(&row),
            "appointment_count": row_i64(&row, "appointment_count"),
            "last_appointment_date": row_date_string(&row, "last_appointment_date"),
            "next_appointment_date": row_date_string(&row, "next_appointment_date"),
            "active_relation": row.try_get::<bool, _>("active_relation").unwrap_or(false),
            "preference": row.try_get::<Option<String>, _>("preference").unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "upcoming_appointments": upcoming_rows.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "date": row_date_string(&row, "date"),
            "time_start": row_time_string(&row, "time_start"),
            "time_end": row_time_string(&row, "time_end"),
            "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "interpreter_response": row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default(),
            "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            "patient_code": row.try_get::<String, _>("patient_code").unwrap_or_default(),
            "patient_name": person_name_from_row(&row),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "active_tasks": task_rows.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "priority": row.try_get::<String, _>("priority").unwrap_or_default(),
            "due_date": row_datetime_string(&row, "due_date"),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "patient_code": row.try_get::<Option<String>, _>("patient_code").unwrap_or_default(),
            "patient_name": optional_person_name_from_row(&row),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "recent_reports": report_rows.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "appointment_id": row.try_get::<Uuid, _>("appointment_id").unwrap_or_default(),
            "appointment_title": row.try_get::<String, _>("appointment_title").unwrap_or_default(),
            "appointment_date": row_date_string(&row, "date"),
            "hours": optional_decimal_json(&row, "hours"),
            "approval_status": row.try_get::<String, _>("approval_status").unwrap_or_default(),
            "created_at": row_datetime_string(&row, "created_at"),
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            "patient_code": row.try_get::<String, _>("patient_code").unwrap_or_default(),
            "patient_name": person_name_from_row(&row),
            "billing_line_id": row.try_get::<Option<Uuid>, _>("billing_line_id").unwrap_or_default(),
            "billing_status": row.try_get::<Option<String>, _>("billing_status").unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "billing_lines": billing_rows.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
            "description": row.try_get::<String, _>("description").unwrap_or_default(),
            "quantity": optional_decimal_json(&row, "quantity"),
            "unit_price": if viewer.show_money { optional_decimal_json(&row, "unit_price") } else { Value::Null },
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "report_id": row.try_get::<Uuid, _>("report_id").unwrap_or_default(),
            "hours": optional_decimal_json(&row, "hours"),
        })).collect::<Vec<_>>(),
    }))
}

fn interpreter_profile_role_allowed(
    role: Role,
    actor_id: Uuid,
    interpreter_id: Uuid,
    write: bool,
) -> bool {
    if write {
        matches!(
            role,
            Role::Ceo | Role::PatientManager | Role::TeamleadInterpreter
        )
    } else {
        // The CEO Assistant reads interpreter profiles too, read-only (owner
        // decision 2026-10-11, QA final-C S3-C5), matching `list_interpreter_profiles`.
        matches!(
            role,
            Role::Ceo
                | Role::CeoAssistant
                | Role::PatientManager
                | Role::TeamleadInterpreter
                | Role::Interpreter
        ) && (role != Role::Interpreter || actor_id == interpreter_id)
    }
}

async fn ensure_interpreter_profile_access(
    state: &AppState,
    auth: &AuthUser,
    interpreter_id: Uuid,
    write: bool,
) -> Result<InterpreterProfileKind, axum::response::Response> {
    if !interpreter_profile_role_allowed(auth.role, auth.user_id, interpreter_id, write) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let user_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
                SELECT 1
                FROM users
                WHERE id = $1
                  AND role IN ('interpreter', 'teamlead_interpreter')
           )"#,
    )
    .bind(interpreter_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "validate interpreter profile access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate interpreter",
        )
    })?;

    if user_exists {
        return Ok(InterpreterProfileKind::User);
    }

    let standalone_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
                SELECT 1
                FROM interpreter_standalone_profiles
                WHERE id = $1
           )"#,
    )
    .bind(interpreter_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "validate standalone staff profile access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate interpreter",
        )
    })?;

    if standalone_exists {
        if auth.role == Role::Interpreter {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
        return Ok(InterpreterProfileKind::Standalone);
    }

    Err(err(StatusCode::NOT_FOUND, "Interpreter not found"))
}

/// The finance section of an interpreter profile (pay data). Each field is
/// read from the top level of the profile or from its nested `finance` block.
const FINANCE_PROFILE_FIELDS: [&str; 6] = [
    "hourlyRate",
    "salaryClass",
    "bankDetails",
    "taxNumber",
    "ustIdnr",
    "billingStatus",
];

/// Contract and pay data of interpreters belong to the roles holding
/// `interpreters.manage` (interpreter team lead) and the CEO.
fn can_manage_interpreter_pay_data(auth: &AuthUser) -> bool {
    auth.role == Role::Ceo || auth.can(Capability::InterpretersManage)
}

fn normalized_finance_value(value: Option<&Value>, field: &str) -> Option<String> {
    let text = match value? {
        Value::Null => return None,
        Value::String(raw) => raw.trim().to_string(),
        other => other.to_string(),
    };
    if text.is_empty() {
        return None;
    }
    // 45, 45.0 and "45.00" are the same rate.
    if field == "hourlyRate"
        && let Ok(amount) = Decimal::from_str(&text)
    {
        return Some(amount.normalize().to_string());
    }
    Some(text)
}

/// Names of the finance fields that differ between two profiles (top-level
/// key or nested `finance` key; an unknown key inside `finance` counts too).
/// Empty and missing values are the same, so a form that sends the block back
/// untouched changes nothing.
fn changed_finance_fields(before: &Value, after: &Value) -> Vec<String> {
    let mut fields: Vec<String> = FINANCE_PROFILE_FIELDS
        .iter()
        .map(|field| (*field).to_string())
        .collect();
    for profile in [before, after] {
        if let Some(finance) = profile.get("finance").and_then(Value::as_object) {
            for key in finance.keys() {
                if !fields.contains(key) {
                    fields.push(key.clone());
                }
            }
        }
    }
    let nested = |profile: &Value, field: &str| {
        normalized_finance_value(
            profile
                .get("finance")
                .and_then(|finance| finance.get(field)),
            field,
        )
    };
    fields
        .into_iter()
        .filter(|field| {
            let field = field.as_str();
            let top_level_changed = FINANCE_PROFILE_FIELDS.contains(&field)
                && normalized_finance_value(before.get(field), field)
                    != normalized_finance_value(after.get(field), field);
            top_level_changed || nested(before, field) != nested(after, field)
        })
        .collect()
}

/// Pay data (rate, salary class, bank details, tax numbers, billing status)
/// is written only with `interpreters.manage` or by the CEO, and nobody
/// changes the pay data of their own profile. `interpreter_id` is `None` for
/// a new profile without a user account.
#[allow(clippy::result_large_err)]
fn ensure_finance_change_allowed(
    auth: &AuthUser,
    interpreter_id: Option<Uuid>,
    changed_fields: &[String],
) -> Result<(), axum::response::Response> {
    if changed_fields.is_empty() {
        return Ok(());
    }
    if !can_manage_interpreter_pay_data(auth) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Only the interpreter team lead or the CEO can change pay data",
        ));
    }
    if interpreter_id == Some(auth.user_id) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Pay data of your own profile is changed by another manager",
        ));
    }
    Ok(())
}

fn interpreter_profile_row_json(row: sqlx::postgres::PgRow) -> Value {
    let profile = build_structured_profile(&row);

    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "name": row.try_get::<String, _>("name").unwrap_or_default(),
        "email": row.try_get::<String, _>("email").unwrap_or_default(),
        "role": row.try_get::<String, _>("role").unwrap_or_default(),
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
        "profile_source": "user",
        "profile": profile,
        "profile_updated_at": row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("profile_updated_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
    })
}

fn standalone_interpreter_profile_row_json(row: sqlx::postgres::PgRow) -> Value {
    let raw_profile = row
        .try_get::<Value, _>("raw_profile")
        .unwrap_or_else(|_| json!({}));
    let profile = normalize_standalone_profile_defaults(raw_profile);

    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "name": row.try_get::<String, _>("name").unwrap_or_default(),
        "email": row.try_get::<Option<String>, _>("email").unwrap_or_default().unwrap_or_default(),
        "role": row.try_get::<String, _>("role").unwrap_or_else(|_| "standalone_staff".to_string()),
        "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
        "profile_source": "standalone",
        "profile": profile,
        "profile_updated_at": row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("profile_updated_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
    })
}

fn sort_interpreter_profile_payloads(items: &mut [Value]) {
    items.sort_by(|left, right| {
        let left_active = left
            .get("is_active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let right_active = right
            .get("is_active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        right_active.cmp(&left_active).then_with(|| {
            let left_name = left
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_lowercase();
            let right_name = right
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_lowercase();
            left_name.cmp(&right_name)
        })
    });
}

fn normalize_standalone_profile_defaults(profile: Value) -> Value {
    let mut profile = value_object(profile);
    profile
        .entry("status".to_string())
        .or_insert_with(|| Value::String("active".to_string()));
    let employment_kind = profile
        .get("employmentKind")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "internal" | "external"))
        .unwrap_or("external")
        .to_string();
    profile.insert("employmentKind".to_string(), Value::String(employment_kind));
    Value::Object(profile)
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

fn redact_interpreter_self_profile(payload: &mut Value) {
    let Some(profile) = payload.get_mut("profile").and_then(Value::as_object_mut) else {
        return;
    };

    profile.remove("finance");
    profile.remove("internalNotes");
    profile.remove("retentionDeleteAt");
    profile.remove("erasureRequestStatus");
}

async fn load_interpreter_profile_payload(
    state: &AppState,
    interpreter_id: Uuid,
) -> Result<Option<Value>, sqlx::Error> {
    if let Some(row) = sqlx::query(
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
           WHERE u.id = $1
             AND u.role IN ('interpreter', 'teamlead_interpreter')"#,
    )
    .bind(interpreter_id)
    .fetch_optional(&state.db)
    .await?
    {
        return Ok(Some(interpreter_profile_row_json(row)));
    }

    sqlx::query(
        r#"SELECT id, name, email, role, is_active,
                  COALESCE(profile, '{}'::jsonb) AS raw_profile,
                  updated_at AS profile_updated_at
           FROM interpreter_standalone_profiles
           WHERE id = $1"#,
    )
    .bind(interpreter_id)
    .fetch_optional(&state.db)
    .await
    .map(|row| row.map(standalone_interpreter_profile_row_json))
}

fn build_structured_profile(row: &sqlx::postgres::PgRow) -> Value {
    let raw_profile = row
        .try_get::<Value, _>("raw_profile")
        .unwrap_or_else(|_| serde_json::json!({}));
    let mut profile = value_object(raw_profile);

    insert_row_string(&mut profile, "gender", row, "gender");
    insert_row_date(&mut profile, "birthDate", row, "birth_date");
    // The typed column wins over the raw profile (client decision 2026-11-02:
    // several citizenships); a row without details keeps the raw list.
    if let Ok(Some(codes)) = row.try_get::<Option<Vec<String>>, _>("citizenships") {
        profile.insert("citizenships".to_string(), json!(codes));
    }
    insert_row_string(&mut profile, "status", row, "typed_status");
    insert_row_string(&mut profile, "contractType", row, "contract_type");
    insert_row_date(
        &mut profile,
        "contractStartDate",
        row,
        "contract_start_date",
    );
    insert_row_date(&mut profile, "contractEndDate", row, "contract_end_date");
    insert_row_string(&mut profile, "employmentKind", row, "employment_kind");
    insert_row_string(&mut profile, "phone", row, "phone");
    insert_row_bool(&mut profile, "emailSecure", row, "email_secure");
    insert_row_string(&mut profile, "address", row, "address");
    insert_row_string(&mut profile, "emergencyContact", row, "emergency_contact");
    insert_row_string(&mut profile, "medicalKnowledge", row, "medical_knowledge");
    insert_row_string(&mut profile, "trainingHistory", row, "training_history");
    insert_row_date(
        &mut profile,
        "workPermitValidUntil",
        row,
        "detail_work_permit_valid_until",
    );
    insert_row_string(&mut profile, "internalNotes", row, "internal_notes");
    insert_row_date(
        &mut profile,
        "retentionDeleteAt",
        row,
        "retention_delete_at",
    );
    insert_row_string(
        &mut profile,
        "erasureRequestStatus",
        row,
        "erasure_request_status",
    );
    insert_row_array(&mut profile, "workCountries", row, "work_countries");
    insert_row_array(&mut profile, "workLocations", row, "work_locations");
    insert_row_array(&mut profile, "equipment", row, "equipment");
    insert_row_array(&mut profile, "credentials", row, "credentials");

    let mut compliance = nested_value_object(profile.remove("compliance"));
    insert_row_string(
        &mut compliance,
        "confidentialityStatus",
        row,
        "confidentiality_status",
    );
    insert_row_date(
        &mut compliance,
        "confidentialitySignedAt",
        row,
        "confidentiality_signed_at",
    );
    insert_row_string(
        &mut compliance,
        "confidentialityDocumentUrl",
        row,
        "confidentiality_document_url",
    );
    insert_row_uuid_string(
        &mut compliance,
        "confidentialityDocumentId",
        row,
        "confidentiality_document_id",
    );
    insert_row_string(
        &mut compliance,
        "confidentialityDocumentName",
        row,
        "confidentiality_document_name",
    );
    insert_row_string(&mut compliance, "avvStatus", row, "avv_status");
    insert_row_date(&mut compliance, "avvSignedAt", row, "avv_signed_at");
    insert_row_string(&mut compliance, "avvDocumentUrl", row, "avv_document_url");
    insert_row_uuid_string(&mut compliance, "avvDocumentId", row, "avv_document_id");
    insert_row_string(&mut compliance, "avvDocumentName", row, "avv_document_name");
    insert_row_date(&mut compliance, "gdprTrainingAt", row, "gdpr_training_at");
    if !compliance.is_empty() {
        profile.insert("compliance".to_string(), Value::Object(compliance));
    }

    if let Some(value) = row
        .try_get::<Option<NaiveDate>, _>("compliance_work_permit_valid_until")
        .unwrap_or_default()
    {
        profile.insert(
            "workPermitValidUntil".to_string(),
            Value::String(value.to_string()),
        );
    }

    let mut finance = nested_value_object(profile.remove("finance"));
    insert_row_decimal(&mut finance, "hourlyRate", row, "hourly_rate");
    insert_row_string(&mut finance, "salaryClass", row, "salary_class");
    insert_row_string(&mut finance, "bankDetails", row, "bank_details");
    insert_row_string(&mut finance, "taxNumber", row, "tax_number");
    insert_row_string(&mut finance, "ustIdnr", row, "ust_idnr");
    insert_row_string(&mut finance, "billingStatus", row, "billing_status");
    if !finance.is_empty() {
        profile.insert("finance".to_string(), Value::Object(finance));
    }

    let mut access = nested_value_object(profile.remove("access"));
    insert_row_string(&mut access, "level", row, "access_level");
    insert_row_string(&mut access, "autoBlockPolicy", row, "auto_block_policy");
    if !access.is_empty() {
        profile.insert("access".to_string(), Value::Object(access));
    }

    Value::Object(profile)
}

fn value_object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn nested_value_object(value: Option<Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn insert_row_string(
    target: &mut Map<String, Value>,
    key: &str,
    row: &sqlx::postgres::PgRow,
    column: &str,
) {
    if let Some(value) = row
        .try_get::<Option<String>, _>(column)
        .unwrap_or_default()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        target.insert(key.to_string(), Value::String(value));
    }
}

fn insert_row_bool(
    target: &mut Map<String, Value>,
    key: &str,
    row: &sqlx::postgres::PgRow,
    column: &str,
) {
    if let Some(value) = row.try_get::<Option<bool>, _>(column).unwrap_or_default() {
        target.insert(key.to_string(), Value::Bool(value));
    }
}

fn insert_row_date(
    target: &mut Map<String, Value>,
    key: &str,
    row: &sqlx::postgres::PgRow,
    column: &str,
) {
    if let Some(value) = row
        .try_get::<Option<NaiveDate>, _>(column)
        .unwrap_or_default()
    {
        target.insert(key.to_string(), Value::String(value.to_string()));
    }
}

fn insert_row_uuid_string(
    target: &mut Map<String, Value>,
    key: &str,
    row: &sqlx::postgres::PgRow,
    column: &str,
) {
    if let Some(value) = row.try_get::<Option<Uuid>, _>(column).unwrap_or_default() {
        target.insert(key.to_string(), Value::String(value.to_string()));
    }
}

fn insert_row_decimal(
    target: &mut Map<String, Value>,
    key: &str,
    row: &sqlx::postgres::PgRow,
    column: &str,
) {
    let Some(value) = row
        .try_get::<Option<Decimal>, _>(column)
        .unwrap_or_default()
    else {
        return;
    };
    let number = value
        .to_string()
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64);
    if let Some(number) = number {
        target.insert(key.to_string(), Value::Number(number));
    }
}

fn insert_row_array(
    target: &mut Map<String, Value>,
    key: &str,
    row: &sqlx::postgres::PgRow,
    column: &str,
) {
    let value = row
        .try_get::<Value, _>(column)
        .unwrap_or_else(|_| serde_json::json!([]));
    if matches!(&value, Value::Array(items) if !items.is_empty()) {
        target.insert(key.to_string(), value);
    }
}

fn row_i64(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    row.try_get::<i64, _>(column).unwrap_or_default()
}

fn row_date_string(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<NaiveDate>, _>(column)
        .unwrap_or_default()
        .map(|value| value.to_string())
}

fn row_time_string(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<chrono::NaiveTime>, _>(column)
        .unwrap_or_default()
        .map(|value| value.format("%H:%M").to_string())
}

fn row_datetime_string(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(column)
        .unwrap_or_default()
        .map(|value| value.to_rfc3339())
}

fn person_name_from_row(row: &sqlx::postgres::PgRow) -> String {
    let first_name = row.try_get::<String, _>("first_name").unwrap_or_default();
    let last_name = row.try_get::<String, _>("last_name").unwrap_or_default();
    format!("{first_name} {last_name}").trim().to_string()
}

fn optional_person_name_from_row(row: &sqlx::postgres::PgRow) -> Option<String> {
    let first_name = row.try_get::<Option<String>, _>("first_name").ok()??;
    let last_name = row.try_get::<Option<String>, _>("last_name").ok()??;
    let name = format!("{first_name} {last_name}").trim().to_string();
    (!name.is_empty()).then_some(name)
}

fn optional_decimal_json(row: &sqlx::postgres::PgRow, column: &str) -> Value {
    row.try_get::<Option<Decimal>, _>(column)
        .unwrap_or_default()
        .map(decimal_to_json)
        .unwrap_or(Value::Null)
}

fn decimal_json_or_zero(row: &sqlx::postgres::PgRow, column: &str) -> Value {
    row.try_get::<Option<Decimal>, _>(column)
        .unwrap_or_default()
        .map(decimal_to_json)
        .unwrap_or_else(|| decimal_to_json(Decimal::ZERO))
}

fn decimal_to_json(value: Decimal) -> Value {
    decimal_to_f64(value)
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
        .unwrap_or_else(|| Value::String(value.to_string()))
}

fn decimal_to_f64(value: Decimal) -> Option<f64> {
    value.to_string().parse::<f64>().ok()
}

fn f64_from_profile_number(profile: &Value, key: &str) -> Option<f64> {
    match value_from_object(profile, key) {
        Some(Value::Number(value)) => value.as_f64(),
        Some(Value::String(value)) => value.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|value| value.is_finite() && *value >= 0.0)
}

struct CredentialRecord {
    credential_type: String,
    title: String,
    issuer: Option<String>,
    issued_at: Option<NaiveDate>,
    expires_at: Option<NaiveDate>,
    document_url: Option<String>,
    document_id: Option<Uuid>,
    notes: Option<String>,
}

#[allow(clippy::result_large_err)]
async fn save_structured_interpreter_profile(
    tx: &mut Transaction<'_, Postgres>,
    interpreter_id: Uuid,
    updated_by: Uuid,
    profile: &Value,
) -> Result<(), axum::response::Response> {
    let status = enum_from_profile(
        profile,
        "status",
        &[
            "active",
            "vacation",
            "sick",
            "training",
            "blocked",
            "terminated",
        ],
        "Invalid interpreter status",
    )?
    .unwrap_or_else(|| "active".to_string());
    let contract_type = enum_from_profile(
        profile,
        "contractType",
        &["employee", "freelancer", "hourly"],
        "Invalid contract type",
    )?;
    let employment_kind = enum_from_profile(
        profile,
        "employmentKind",
        &["internal", "external"],
        "Invalid employment kind",
    )?;
    let email_secure =
        bool_from_profile_or_nested(profile, "emailSecure", "contact", "emailSecure")
            .unwrap_or(false);
    let birth_date = date_from_profile(profile, "birthDate")?;
    let citizenships = profile_citizenships(profile.get("citizenships").unwrap_or(&Value::Null))
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
    let contract_start_date = date_from_profile(profile, "contractStartDate")?;
    let contract_end_date = date_from_profile(profile, "contractEndDate")?;
    let work_permit_valid_until = date_from_profile(profile, "workPermitValidUntil")?;
    let retention_delete_at = date_from_profile(profile, "retentionDeleteAt")?;

    sqlx::query(
        r#"INSERT INTO interpreter_profile_details (
                user_id, gender, birth_date, status, contract_type,
                contract_start_date, contract_end_date, employment_kind,
                phone, email_secure, address, emergency_contact,
                medical_knowledge, training_history, work_permit_valid_until,
                internal_notes, retention_delete_at, erasure_request_status,
                updated_by, citizenships
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8,
                $9, $10, $11, $12,
                $13, $14, $15,
                $16, $17, $18,
                $19, $20
           )
           ON CONFLICT (user_id)
           DO UPDATE SET gender = EXCLUDED.gender,
                         birth_date = EXCLUDED.birth_date,
                         citizenships = EXCLUDED.citizenships,
                         status = EXCLUDED.status,
                         contract_type = EXCLUDED.contract_type,
                         contract_start_date = EXCLUDED.contract_start_date,
                         contract_end_date = EXCLUDED.contract_end_date,
                         employment_kind = EXCLUDED.employment_kind,
                         phone = EXCLUDED.phone,
                         email_secure = EXCLUDED.email_secure,
                         address = EXCLUDED.address,
                         emergency_contact = EXCLUDED.emergency_contact,
                         medical_knowledge = EXCLUDED.medical_knowledge,
                         training_history = EXCLUDED.training_history,
                         work_permit_valid_until = EXCLUDED.work_permit_valid_until,
                         internal_notes = EXCLUDED.internal_notes,
                         retention_delete_at = EXCLUDED.retention_delete_at,
                         erasure_request_status = EXCLUDED.erasure_request_status,
                         updated_by = EXCLUDED.updated_by,
                         updated_at = now()"#,
    )
    .bind(interpreter_id)
    .bind(string_from_profile(profile, "gender"))
    .bind(birth_date)
    .bind(status)
    .bind(contract_type)
    .bind(contract_start_date)
    .bind(contract_end_date)
    .bind(employment_kind)
    .bind(string_from_profile_or_nested(profile, "phone", "contact", "phone"))
    .bind(email_secure)
    .bind(string_from_profile_or_nested(
        profile,
        "address",
        "contact",
        "address",
    ))
    .bind(string_from_profile_or_nested(
        profile,
        "emergencyContact",
        "contact",
        "emergencyContact",
    ))
    .bind(string_from_profile(profile, "medicalKnowledge"))
    .bind(string_from_profile(profile, "trainingHistory"))
    .bind(work_permit_valid_until)
    .bind(string_from_profile(profile, "internalNotes"))
    .bind(retention_delete_at)
    .bind(string_from_profile(profile, "erasureRequestStatus"))
    .bind(updated_by)
    .bind(&citizenships)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "save interpreter profile details");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter profile",
        )
    })?;

    save_structured_compliance(tx, interpreter_id, updated_by, profile).await?;
    save_structured_finance(tx, interpreter_id, updated_by, profile).await?;
    save_structured_access(tx, interpreter_id, updated_by, profile).await?;
    replace_string_values(
        tx,
        "DELETE FROM interpreter_work_zones WHERE interpreter_id = $1",
        "INSERT INTO interpreter_work_zones (interpreter_id, zone_type, value, sort_order) VALUES ($1, $2, $3, $4)",
        interpreter_id,
        Some("country"),
        &string_list_from_profile(profile, "workCountries"),
    )
    .await?;
    replace_string_values(
        tx,
        "DELETE FROM interpreter_work_zones WHERE interpreter_id = $1 AND zone_type = 'location'",
        "INSERT INTO interpreter_work_zones (interpreter_id, zone_type, value, sort_order) VALUES ($1, $2, $3, $4)",
        interpreter_id,
        Some("location"),
        &string_list_from_profile(profile, "workLocations"),
    )
    .await?;
    replace_string_values(
        tx,
        "DELETE FROM interpreter_equipment WHERE interpreter_id = $1",
        "INSERT INTO interpreter_equipment (interpreter_id, label, sort_order) VALUES ($1, $2, $3)",
        interpreter_id,
        None,
        &string_list_from_profile(profile, "equipment"),
    )
    .await?;

    if let Some(credentials) = credentials_from_profile(profile)? {
        replace_credentials(tx, interpreter_id, &credentials).await?;
    }

    Ok(())
}

#[allow(clippy::result_large_err)]
fn credentials_from_profile(
    profile: &Value,
) -> Result<Option<Vec<CredentialRecord>>, axum::response::Response> {
    let Some(value) = value_from_object(profile, "credentials") else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Credentials must be an array",
        ));
    };
    if items.len() > 50 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many interpreter credentials",
        ));
    }

    let mut credentials = Vec::new();
    for item in items {
        let Some(object) = item.as_object() else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid interpreter credential",
            ));
        };
        let credential_type = string_from_value(
            object
                .get("credentialType")
                .or_else(|| object.get("credential_type")),
        )
        .unwrap_or_else(|| "certificate".to_string());
        if !matches!(
            credential_type.as_str(),
            "sworn_interpreter" | "medical_translation" | "certificate" | "training"
        ) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid interpreter credential type",
            ));
        }
        let Some(title) = string_from_value(object.get("title")) else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Interpreter credential title is required",
            ));
        };

        credentials.push(CredentialRecord {
            credential_type,
            title,
            issuer: string_from_value(object.get("issuer")),
            issued_at: date_from_value(object.get("issuedAt"), "issuedAt")?,
            expires_at: date_from_value(object.get("expiresAt"), "expiresAt")?,
            document_url: string_from_value(
                object
                    .get("documentUrl")
                    .or_else(|| object.get("document_url")),
            ),
            document_id: uuid_from_value(
                object
                    .get("documentId")
                    .or_else(|| object.get("document_id")),
                "credential documentId",
            )?,
            notes: string_from_value(object.get("notes")),
        });
    }

    Ok(Some(credentials))
}

#[allow(clippy::result_large_err)]
async fn save_structured_compliance(
    tx: &mut Transaction<'_, Postgres>,
    interpreter_id: Uuid,
    updated_by: Uuid,
    profile: &Value,
) -> Result<(), axum::response::Response> {
    let confidentiality_status = enum_from_value(
        value_from_profile_or_nested(
            profile,
            "confidentialityStatus",
            "compliance",
            "confidentialityStatus",
        ),
        &["signed", "missing"],
        "Invalid confidentiality status",
    )?;
    let avv_status = enum_from_value(
        value_from_profile_or_nested(profile, "avvStatus", "compliance", "avvStatus"),
        &["signed", "pending"],
        "Invalid AVV status",
    )?;
    let confidentiality_document_id = uuid_from_value(
        value_from_profile_or_nested(
            profile,
            "confidentialityDocumentId",
            "compliance",
            "confidentialityDocumentId",
        ),
        "confidentialityDocumentId",
    )?;
    validate_interpreter_profile_document_id(tx, interpreter_id, confidentiality_document_id)
        .await?;
    let avv_document_id = uuid_from_value(
        value_from_profile_or_nested(profile, "avvDocumentId", "compliance", "avvDocumentId"),
        "avvDocumentId",
    )?;
    validate_interpreter_profile_document_id(tx, interpreter_id, avv_document_id).await?;

    sqlx::query(
        r#"INSERT INTO interpreter_compliance_profiles (
                user_id, confidentiality_status, confidentiality_signed_at,
                confidentiality_document_url, confidentiality_document_id,
                avv_status, avv_signed_at, avv_document_url, avv_document_id,
                gdpr_training_at, work_permit_valid_until, updated_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
           ON CONFLICT (user_id)
           DO UPDATE SET confidentiality_status = EXCLUDED.confidentiality_status,
                         confidentiality_signed_at = EXCLUDED.confidentiality_signed_at,
                         confidentiality_document_url = EXCLUDED.confidentiality_document_url,
                         confidentiality_document_id = EXCLUDED.confidentiality_document_id,
                         avv_status = EXCLUDED.avv_status,
                         avv_signed_at = EXCLUDED.avv_signed_at,
                         avv_document_url = EXCLUDED.avv_document_url,
                         avv_document_id = EXCLUDED.avv_document_id,
                         gdpr_training_at = EXCLUDED.gdpr_training_at,
                         work_permit_valid_until = EXCLUDED.work_permit_valid_until,
                         updated_by = EXCLUDED.updated_by,
                         updated_at = now()"#,
    )
    .bind(interpreter_id)
    .bind(confidentiality_status)
    .bind(date_from_value(
        value_from_profile_or_nested(
            profile,
            "confidentialitySignedAt",
            "compliance",
            "confidentialitySignedAt",
        ),
        "confidentialitySignedAt",
    )?)
    .bind(string_from_profile_or_nested(
        profile,
        "confidentialityDocumentUrl",
        "compliance",
        "confidentialityDocumentUrl",
    ))
    .bind(confidentiality_document_id)
    .bind(avv_status)
    .bind(date_from_value(
        value_from_profile_or_nested(profile, "avvSignedAt", "compliance", "avvSignedAt"),
        "avvSignedAt",
    )?)
    .bind(string_from_profile_or_nested(
        profile,
        "avvDocumentUrl",
        "compliance",
        "avvDocumentUrl",
    ))
    .bind(avv_document_id)
    .bind(date_from_value(
        value_from_profile_or_nested(profile, "gdprTrainingAt", "compliance", "gdprTrainingAt"),
        "gdprTrainingAt",
    )?)
    .bind(date_from_profile(profile, "workPermitValidUntil")?)
    .bind(updated_by)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "save interpreter compliance");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter profile",
        )
    })?;

    Ok(())
}

#[allow(clippy::result_large_err)]
async fn save_structured_finance(
    tx: &mut Transaction<'_, Postgres>,
    interpreter_id: Uuid,
    updated_by: Uuid,
    profile: &Value,
) -> Result<(), axum::response::Response> {
    let billing_status = enum_from_value(
        value_from_profile_or_nested(profile, "billingStatus", "finance", "billingStatus"),
        &["unpaid", "paid", "overdue"],
        "Invalid billing status",
    )?;

    sqlx::query(
        r#"INSERT INTO interpreter_finance_profiles (
                user_id, hourly_rate, salary_class, bank_details,
                tax_number, ust_idnr, billing_status, updated_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
           ON CONFLICT (user_id)
           DO UPDATE SET hourly_rate = EXCLUDED.hourly_rate,
                         salary_class = EXCLUDED.salary_class,
                         bank_details = EXCLUDED.bank_details,
                         tax_number = EXCLUDED.tax_number,
                         ust_idnr = EXCLUDED.ust_idnr,
                         billing_status = EXCLUDED.billing_status,
                         updated_by = EXCLUDED.updated_by,
                         updated_at = now()"#,
    )
    .bind(interpreter_id)
    .bind(decimal_from_value(
        value_from_profile_or_nested(profile, "hourlyRate", "finance", "hourlyRate"),
        "hourlyRate",
    )?)
    .bind(string_from_profile_or_nested(
        profile,
        "salaryClass",
        "finance",
        "salaryClass",
    ))
    .bind(string_from_profile_or_nested(
        profile,
        "bankDetails",
        "finance",
        "bankDetails",
    ))
    .bind(string_from_profile_or_nested(
        profile,
        "taxNumber",
        "finance",
        "taxNumber",
    ))
    .bind(string_from_profile_or_nested(
        profile,
        "ustIdnr",
        "finance",
        "ustIdnr",
    ))
    .bind(billing_status)
    .bind(updated_by)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "save interpreter finance");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter profile",
        )
    })?;

    Ok(())
}

#[allow(clippy::result_large_err)]
async fn save_structured_access(
    tx: &mut Transaction<'_, Postgres>,
    interpreter_id: Uuid,
    updated_by: Uuid,
    profile: &Value,
) -> Result<(), axum::response::Response> {
    let access_level = enum_from_value(
        value_from_profile_or_nested(profile, "accessLevel", "access", "level"),
        &["appointment_only", "medical_shared", "full"],
        "Invalid access level",
    )?;
    let auto_block_policy = enum_from_value(
        value_from_profile_or_nested(profile, "autoBlockPolicy", "access", "autoBlockPolicy"),
        &["immediate", "after_one_hour"],
        "Invalid auto-block policy",
    )?;

    sqlx::query(
        r#"INSERT INTO interpreter_access_profiles (
                user_id, access_level, auto_block_policy, updated_by
           ) VALUES ($1, $2, $3, $4)
           ON CONFLICT (user_id)
           DO UPDATE SET access_level = EXCLUDED.access_level,
                         auto_block_policy = EXCLUDED.auto_block_policy,
                         updated_by = EXCLUDED.updated_by,
                         updated_at = now()"#,
    )
    .bind(interpreter_id)
    .bind(access_level)
    .bind(auto_block_policy)
    .bind(updated_by)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "save interpreter access profile");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save interpreter profile",
        )
    })?;

    Ok(())
}

#[allow(clippy::result_large_err)]
async fn replace_string_values(
    tx: &mut Transaction<'_, Postgres>,
    delete_sql: &'static str,
    insert_sql: &'static str,
    interpreter_id: Uuid,
    discriminator: Option<&str>,
    values: &[String],
) -> Result<(), axum::response::Response> {
    sqlx::query(delete_sql)
        .bind(interpreter_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "clear interpreter structured list");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter profile",
            )
        })?;

    for (index, value) in values.iter().enumerate() {
        let mut query = sqlx::query(insert_sql).bind(interpreter_id);
        if let Some(discriminator) = discriminator {
            query = query.bind(discriminator).bind(value);
        } else {
            query = query.bind(value);
        }
        query
            .bind(index as i32)
            .execute(&mut **tx)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, interpreter_id = %interpreter_id, "insert interpreter structured list item");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save interpreter profile",
                )
            })?;
    }

    Ok(())
}

#[allow(clippy::result_large_err)]
async fn validate_interpreter_profile_document_id(
    tx: &mut Transaction<'_, Postgres>,
    interpreter_id: Uuid,
    document_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(document_id) = document_id else {
        return Ok(());
    };

    let belongs_to_profile = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
                SELECT 1
                FROM interpreter_profile_documents
                WHERE interpreter_id = $1
                  AND document_id = $2
           )"#,
    )
    .bind(interpreter_id)
    .bind(document_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, document_id = %document_id, "validate interpreter profile document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate interpreter profile document",
        )
    })?;

    if belongs_to_profile {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document is not linked to interpreter profile",
        ))
    }
}

#[allow(clippy::result_large_err)]
async fn replace_credentials(
    tx: &mut Transaction<'_, Postgres>,
    interpreter_id: Uuid,
    credentials: &[CredentialRecord],
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM interpreter_credentials WHERE interpreter_id = $1")
        .bind(interpreter_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "clear interpreter credentials");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter profile",
            )
        })?;

    for credential in credentials {
        validate_interpreter_profile_document_id(tx, interpreter_id, credential.document_id)
            .await?;
        sqlx::query(
            r#"INSERT INTO interpreter_credentials (
                    interpreter_id, credential_type, title, issuer,
                    issued_at, expires_at, document_url, document_id, notes
               ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
        )
        .bind(interpreter_id)
        .bind(&credential.credential_type)
        .bind(&credential.title)
        .bind(&credential.issuer)
        .bind(credential.issued_at)
        .bind(credential.expires_at)
        .bind(&credential.document_url)
        .bind(credential.document_id)
        .bind(&credential.notes)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, interpreter_id = %interpreter_id, "insert interpreter credential");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save interpreter profile",
            )
        })?;
    }

    Ok(())
}

fn value_from_object<'a>(object: &'a Value, key: &str) -> Option<&'a Value> {
    object.as_object().and_then(|map| map.get(key))
}

fn merge_profile_payload(existing: Value, incoming: Value) -> Value {
    match (existing, incoming) {
        (Value::Object(mut existing), Value::Object(incoming)) => {
            for (key, next_value) in incoming {
                let value = if let Some(current_value) = existing.remove(&key) {
                    merge_profile_payload(current_value, next_value)
                } else {
                    next_value
                };
                existing.insert(key, value);
            }
            Value::Object(existing)
        }
        (_, incoming) => incoming,
    }
}

fn value_from_profile_or_nested<'a>(
    profile: &'a Value,
    top_key: &str,
    nested_key: &str,
    nested_field: &str,
) -> Option<&'a Value> {
    profile
        .as_object()
        .and_then(|map| map.get(top_key))
        .or_else(|| {
            profile
                .as_object()
                .and_then(|map| map.get(nested_key))
                .and_then(|value| value.as_object())
                .and_then(|map| map.get(nested_field))
        })
}

fn string_from_value(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(raw)) => Some(raw.trim().to_string()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
    .filter(|value| !value.is_empty())
}

fn string_from_profile(profile: &Value, key: &str) -> Option<String> {
    string_from_value(value_from_object(profile, key))
}

fn string_from_profile_or_nested(
    profile: &Value,
    top_key: &str,
    nested_key: &str,
    nested_field: &str,
) -> Option<String> {
    string_from_value(value_from_profile_or_nested(
        profile,
        top_key,
        nested_key,
        nested_field,
    ))
}

#[allow(clippy::result_large_err)]
fn uuid_from_value(
    value: Option<&Value>,
    field_name: &str,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some(value) = string_from_value(value) else {
        return Ok(None);
    };
    Uuid::parse_str(&value).map(Some).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Invalid {field_name}"),
        )
    })
}

fn bool_from_profile_or_nested(
    profile: &Value,
    top_key: &str,
    nested_key: &str,
    nested_field: &str,
) -> Option<bool> {
    match value_from_profile_or_nested(profile, top_key, nested_key, nested_field) {
        Some(Value::Bool(value)) => Some(*value),
        Some(Value::String(value)) if value.eq_ignore_ascii_case("true") => Some(true),
        Some(Value::String(value)) if value.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

#[allow(clippy::result_large_err)]
fn enum_from_profile(
    profile: &Value,
    key: &str,
    allowed: &[&str],
    error_message: &str,
) -> Result<Option<String>, axum::response::Response> {
    enum_from_value(value_from_object(profile, key), allowed, error_message)
}

#[allow(clippy::result_large_err)]
fn enum_from_value(
    value: Option<&Value>,
    allowed: &[&str],
    error_message: &str,
) -> Result<Option<String>, axum::response::Response> {
    let Some(value) = string_from_value(value) else {
        return Ok(None);
    };
    if allowed.contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, error_message))
    }
}

#[allow(clippy::result_large_err)]
fn date_from_profile(
    profile: &Value,
    key: &str,
) -> Result<Option<NaiveDate>, axum::response::Response> {
    date_from_value(value_from_object(profile, key), key)
}

#[allow(clippy::result_large_err)]
fn date_from_value(
    value: Option<&Value>,
    field_name: &str,
) -> Result<Option<NaiveDate>, axum::response::Response> {
    let Some(value) = string_from_value(value) else {
        return Ok(None);
    };
    NaiveDate::parse_from_str(&value, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("Invalid {field_name} (YYYY-MM-DD)"),
            )
        })
}

#[allow(clippy::result_large_err)]
fn decimal_from_value(
    value: Option<&Value>,
    field_name: &str,
) -> Result<Option<Decimal>, axum::response::Response> {
    let Some(value) = string_from_value(value) else {
        return Ok(None);
    };
    Decimal::from_str(&value).map(Some).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("Invalid {field_name}"),
        )
    })
}

fn string_list_from_profile(profile: &Value, key: &str) -> Vec<String> {
    match value_from_object(profile, key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| string_from_value(Some(item)))
            .collect(),
        Some(Value::String(raw)) => raw
            .split(',')
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// The profile's `citizenships`: a list of ISO 3166-1 alpha-2 codes (or
/// `null` for none), normalised to unique upper-case codes.
fn profile_citizenships(value: &Value) -> Result<Vec<String>, &'static str> {
    let codes = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or(crate::services::citizenships::INVALID_CITIZENSHIP)?,
        _ => return Err(crate::services::citizenships::INVALID_CITIZENSHIP),
    };
    crate::services::citizenships::normalize_citizenships(&codes)
}

#[allow(clippy::result_large_err)]
fn normalize_profile_payload(body: Value) -> Result<Value, axum::response::Response> {
    let mut profile = body.get("profile").cloned().unwrap_or(body);
    if !profile.is_object() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Profile payload must be a JSON object",
        ));
    }
    // Several citizenships as ISO 3166-1 alpha-2 codes (client decision
    // 2026-11-02); `null` clears the list.
    if let Some(value) = profile.get("citizenships") {
        let codes = profile_citizenships(value)
            .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
        profile["citizenships"] = json!(codes);
    }

    if serde_json::to_vec(&profile)
        .map(|bytes| bytes.len() > 65_536)
        .unwrap_or(true)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Profile payload is too large",
        ));
    }

    Ok(profile)
}

async fn ensure_patient_scope(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(());
    }

    // The team lead plans the team without a patient assignment.
    if auth.role != Role::TeamleadInterpreter {
        let assigned = access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_id, "validate patient scope");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate access",
                )
            })?;
        if !assigned {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    // An explicit per-user deny on the patient closes this path as well (the
    // rule `patients::has_patient_access` honours); it never opens it.
    if super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, false).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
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

fn normalize_interpreter_profile_document_kind(value: &str) -> Option<&'static str> {
    match value.trim() {
        "credential" => Some("credential"),
        "confidentiality" => Some("confidentiality"),
        "avv" => Some("avv"),
        "gdpr_training" | "gdprTraining" => Some("gdpr_training"),
        "work_permit" | "workPermit" => Some("work_permit"),
        "" | "other" => Some("other"),
        _ => None,
    }
}

fn interpreter_profile_document_kind_label(kind: &str) -> &'static str {
    match kind {
        "credential" => "Credential",
        "confidentiality" => "Confidentiality",
        "avv" => "AVV",
        "gdpr_training" => "GDPR training",
        "work_permit" => "Work permit",
        _ => "Interpreter profile document",
    }
}

fn sanitize_download_header_value(value: &str, fallback: &str) -> String {
    let sanitized = value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if sanitized.is_empty() {
        fallback.to_string()
    } else {
        sanitized
    }
}

async fn parse_multipart_text(field: axum::extract::multipart::Field<'_>) -> Option<String> {
    field
        .text()
        .await
        .ok()
        .map(|value| value.trim().to_string())
}

async fn parse_multipart_optional_text(
    field: axum::extract::multipart::Field<'_>,
) -> Option<String> {
    parse_multipart_text(field)
        .await
        .filter(|value| !value.is_empty())
}

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value
        .map(|raw| raw.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[allow(clippy::result_large_err)]
fn normalize_optional_query_enum(
    value: Option<String>,
    allowed: &[&str],
    error_message: &str,
) -> Result<Option<String>, axum::response::Response> {
    let Some(value) = normalize_optional_text(value) else {
        return Ok(None);
    };
    if allowed.contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, error_message))
    }
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpreter_profile_role_access_allows_ceo_assistant_read_only() {
        let actor_id = Uuid::new_v4();
        let other_id = Uuid::new_v4();

        // Read-only for CEO Assistant.
        assert!(interpreter_profile_role_allowed(
            Role::CeoAssistant,
            actor_id,
            other_id,
            false
        ));
        assert!(!interpreter_profile_role_allowed(
            Role::CeoAssistant,
            actor_id,
            other_id,
            true
        ));

        // Managers and CEO can read and write.
        for role in [Role::Ceo, Role::PatientManager, Role::TeamleadInterpreter] {
            assert!(interpreter_profile_role_allowed(
                role, actor_id, other_id, false
            ));
            assert!(interpreter_profile_role_allowed(
                role, actor_id, other_id, true
            ));
        }

        // Interpreters can only read their own profile and never write.
        assert!(interpreter_profile_role_allowed(
            Role::Interpreter,
            actor_id,
            actor_id,
            false
        ));
        assert!(!interpreter_profile_role_allowed(
            Role::Interpreter,
            actor_id,
            other_id,
            false
        ));
        assert!(!interpreter_profile_role_allowed(
            Role::Interpreter,
            actor_id,
            actor_id,
            true
        ));

        // Other roles have neither read nor write access.
        for role in [
            Role::Concierge,
            Role::Billing,
            Role::Sales,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(!interpreter_profile_role_allowed(
                role, actor_id, other_id, false
            ));
            assert!(!interpreter_profile_role_allowed(
                role, actor_id, other_id, true
            ));
        }
    }
}
