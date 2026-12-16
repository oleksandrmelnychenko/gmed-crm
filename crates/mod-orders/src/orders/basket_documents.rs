use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::basket::{failed, require_basket_role, unprocessable, writable_order};
use super::{coded_err, err};
use gmed_domain::access::capabilities::Capability;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;

pub const BASKET_DOCUMENT_IN_USE: &str = "basket_document_in_use";
pub const BASKET_DOCUMENT_NOT_AN_INVOICE: &str = "basket_document_not_an_invoice";

const MAX_LISTED_DOCUMENTS: i64 = 500;

const IN_ORDER_CONTEXT_SQL: &str = r#"(doc.patient_id = $1
    AND doc.is_medical = false
    AND doc.file_deleted_at IS NULL
    AND doc.status <> 'archived'
    AND (doc.order_id = $2
         OR (doc.order_id IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM appointments visit
                 WHERE visit.id = doc.appointment_id
                   AND visit.order_id IS NOT NULL
                   AND visit.order_id <> $2
             ))))"#;

const USABLE_AS_INVOICE_SQL: &str = r#"(lower(COALESCE(doc.mime_type, '')) IN ('application/pdf', 'image/jpeg', 'image/png')
    AND COALESCE(doc.file_size, 0) <= 26214400
    AND doc.generated_template_id IS NULL
    AND doc.signed_at IS NULL
    AND doc.compliance_kind IS NULL
    AND COALESCE(doc.ursprung, '') NOT IN
        ('concierge_expense_receipt', 'electronic_signature', 'electronic_signature_package')
    AND lower(btrim(COALESCE(doc.category, ''))) NOT IN
        ('consent', 'compliance_aml', 'identity', 'personal', 'contract')
    AND lower(btrim(doc.art)) NOT LIKE 'gwg\_%'
    AND lower(btrim(doc.art)) NOT IN
        ('identity', 'personal', 'passport', 'passport_scan', 'personal_passport',
         'personal_residence_permit', 'personal_birth_certificate', 'residence_permit',
         'birth_certificate', 'id_card', 'identity_card', 'enhanced_due_diligence'))"#;

/// A document backs a supplier invoice only for a user who may view it.
pub(super) async fn ensure_document_visible(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    deps: &impl super::OrdersDeps,
) -> Result<(), axum::response::Response> {
    if deps
        .current_user_can_view_document(state, auth, document_id)
        .await?
    {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

/// The document must lie on this order, or on its patient without an order,
/// be visible to the caller, and not back another open supplier invoice.
pub(super) async fn check_document(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    patient_id: Uuid,
    order_id: Uuid,
    line_id: Option<Uuid>,
    deps: &impl super::OrdersDeps,
) -> Result<(), axum::response::Response> {
    let sql = format!(
        r#"SELECT {USABLE_AS_INVOICE_SQL} AS usable,
                  EXISTS (
                      SELECT 1 FROM external_invoices external
                      WHERE external.source_document_id = doc.id
                        AND external.status <> 'cancelled'
                        AND ($4::uuid IS NULL OR external.order_leistung_id IS DISTINCT FROM $4)
                  ) AS in_use
           FROM documents doc
           WHERE doc.id = $3 AND {IN_ORDER_CONTEXT_SQL}"#
    );
    let found = sqlx::query_as::<_, (bool, bool)>(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(patient_id)
        .bind(order_id)
        .bind(document_id)
        .bind(line_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| failed(error, "validate basket document"))?;
    let Some((usable, in_use)) = found else {
        return Err(unprocessable(
            "The invoice document must belong to the same patient and order",
        ));
    };
    ensure_document_visible(state, auth, document_id, deps).await?;
    if !usable {
        return Err(coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            BASKET_DOCUMENT_NOT_AN_INVOICE,
            "This document cannot be attached as a paid invoice",
        ));
    }
    if in_use {
        return Err(coded_err(
            StatusCode::CONFLICT,
            BASKET_DOCUMENT_IN_USE,
            "This document already belongs to another supplier invoice",
        ));
    }
    Ok(())
}

pub(super) async fn list_basket_documents<D: super::OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = require_basket_role(&auth) {
        return response;
    }
    if let Err(response) = auth.require_capability(Capability::DocumentsView) {
        return response;
    }
    let patient_id = match writable_order(&state, &auth, order_id, &deps).await {
        Ok((patient_id, _)) => patient_id,
        Err(response) => return response,
    };
    let visible = match deps
        .visible_patient_document_ids(&state, &auth, patient_id)
        .await
    {
        Ok(ids) => ids,
        Err(response) => return response,
    };
    let sql = format!(
        r#"SELECT doc.id, doc.auto_name, doc.original_filename, doc.mime_type, doc.document_date,
                  doc.created_at, doc.order_id IS NOT NULL AS on_order,
                  used.external_invoice_number, used.id IS NOT NULL AS in_use
           FROM documents doc
           LEFT JOIN LATERAL (
               SELECT external.id, external.external_invoice_number
               FROM external_invoices external
               WHERE external.source_document_id = doc.id AND external.status <> 'cancelled'
               LIMIT 1
           ) used ON true
           WHERE doc.id = ANY($3)
             AND {IN_ORDER_CONTEXT_SQL}
             AND {USABLE_AS_INVOICE_SQL}
           ORDER BY used.id IS NOT NULL,
                    (lower(btrim(COALESCE(doc.category, ''))) IN ('finance', 'invoice')
                     OR doc.art = 'invoice_document') DESC,
                    doc.created_at DESC, doc.id
           LIMIT $4"#
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(patient_id)
        .bind(order_id)
        .bind(visible)
        .bind(MAX_LISTED_DOCUMENTS)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(error) => return failed(error, "list documents for the basket"),
    };
    let items: Result<Vec<Value>, sqlx::Error> = rows
        .iter()
        .map(|row| {
            let file_name = row.try_get::<Option<String>, _>("original_filename")?;
            let name = row
                .try_get::<Option<String>, _>("auto_name")?
                .filter(|name| !name.trim().is_empty())
                .or_else(|| file_name.clone());
            Ok(json!({
                "id": row.try_get::<Uuid, _>("id")?,
                "name": name,
                "file_name": file_name,
                "mime_type": row.try_get::<Option<String>, _>("mime_type")?,
                "document_date": row.try_get::<Option<NaiveDate>, _>("document_date")?,
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at")?,
                "on_order": row.try_get::<bool, _>("on_order")?,
                "in_use": row.try_get::<bool, _>("in_use")?,
                "in_use_invoice_number": row.try_get::<Option<String>, _>("external_invoice_number")?,
            }))
        })
        .collect();
    match items {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(error) => failed(error, "decode documents for the basket"),
    }
}
