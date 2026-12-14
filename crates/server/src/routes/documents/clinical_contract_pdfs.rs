use super::*;

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::clinical_contract_pdfs::*;

pub(super) async fn resolved_passport(
    state: &AppState,
    patient_id: Uuid,
    bindings: &DocumentBindingOverrides,
) -> Result<(Option<String>, Option<NaiveDate>), axum::response::Response> {
    let stored = sqlx::query_as::<_, (Option<String>, Option<NaiveDate>)>(
        "SELECT passport_number, passport_expiry FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %patient_id, "load patient passport");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the patient's passport",
        )
    })?
    .unwrap_or_default();
    let number = bindings
        .passport_number
        .clone()
        .filter(|value| !value.trim().is_empty());
    Ok((
        number.or(stored.0),
        bindings.passport_valid_until.or(stored.1),
    ))
}
