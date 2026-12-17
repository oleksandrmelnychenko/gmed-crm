//! Who paid the incoming invoice a document is the original of.

use super::*;

fn invoice_payer(
    status: &str,
    paid_by: &str,
    company_paid: Decimal,
    remaining: Decimal,
) -> &'static str {
    match (status, paid_by) {
        ("cancelled", _) => "cancelled",
        (_, "patient") => "patient",
        _ if company_paid <= Decimal::ZERO => "unpaid",
        _ if remaining > Decimal::ZERO => "gmed_partial",
        _ => "gmed",
    }
}

fn chain_root(item: &Value) -> Option<Uuid> {
    ["version_root_document_id", "id"]
        .iter()
        .filter_map(|key| item.get(key)?.as_str())
        .filter_map(|value| Uuid::parse_str(value).ok())
        .find(|id| !id.is_nil())
}

/// Adds `invoice_paid_by` to documents that are the original of an incoming
/// invoice, every version of the file included. The manual financial status on
/// the document does not say who paid; the invoice does. Only staff who may
/// open the incoming invoices get it, under the same limits as that list.
pub(crate) async fn attach_invoice_payer(
    state: &AppState,
    auth: &AuthUser,
    items: &mut [Value],
) -> Result<(), axum::response::Response> {
    if !auth.can(Capability::InvoicesView) {
        return Ok(());
    }
    let roots: Vec<Uuid> = items
        .iter()
        .filter_map(chain_root)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if roots.is_empty() {
        return Ok(());
    }
    let manager_id = (auth.role == Role::PatientManager).then_some(auth.user_id);
    let not_denied =
        crate::routes::patients::patient_not_denied_sql(state, auth, "external.patient_id").await?;
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, "load invoice payers of documents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load documents",
        )
    };
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT DISTINCT ON (source.version_root_document_id)
                  source.version_root_document_id AS root_id,
                  external.status, external.paid_by,
                  settlement.company_paid_gross,
                  settlement.remaining_provider_liability_gross
           FROM external_invoices external
           JOIN documents source ON source.id = external.source_document_id
           JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           WHERE source.version_root_document_id = ANY($1)
             AND ($2::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM patient_assignments assignment
                  WHERE assignment.patient_id = external.patient_id
                    AND assignment.user_id = $2 AND assignment.revoked_at IS NULL
             ) OR (external.invoice_scope = 'company' AND external.created_by = $2))
             AND {not_denied}
           ORDER BY source.version_root_document_id,
                    (external.status = 'cancelled'), external.created_at DESC, external.id"#
    )))
    .bind(&roots)
    .bind(manager_id)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;

    let mut payers = HashMap::new();
    for row in rows {
        payers.insert(
            row.try_get::<Uuid, _>("root_id").map_err(failed)?,
            invoice_payer(
                &row.try_get::<String, _>("status").map_err(failed)?,
                &row.try_get::<String, _>("paid_by").map_err(failed)?,
                row.try_get("company_paid_gross").map_err(failed)?,
                row.try_get("remaining_provider_liability_gross")
                    .map_err(failed)?,
            ),
        );
    }
    for item in items {
        let Some(payer) = chain_root(item).and_then(|root| payers.get(&root)) else {
            continue;
        };
        item["invoice_paid_by"] = json!(payer);
        if let Some(versions) = item
            .get_mut("previous_versions")
            .and_then(Value::as_array_mut)
        {
            for version in versions {
                version["invoice_paid_by"] = json!(payer);
            }
        }
    }
    Ok(())
}
