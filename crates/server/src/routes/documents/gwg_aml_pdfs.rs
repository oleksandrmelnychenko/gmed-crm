use super::*;

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::gwg_aml_pdfs::{
    AML_AUTOMATIC_BLACKLIST_REASON, AML_KEEP_TOGETHER_MAX_LINES,
    GWG_STAFF_ENHANCED_DUE_DILIGENCE_CASES, aml_affected_country_text,
    aml_asset_origin_evidence_line, aml_binding_value, aml_checkbox_line, aml_keep_lines_together,
    aml_labeled_value, aml_required_fields_missing, aml_risk_finding_boxes,
    build_enhanced_due_diligence_pdf, build_gwg_identification_pdf, build_gwg_staff_training_pdf,
    generated_order_reference, gwg_answer_line, gwg_staff_checkbox, gwg_staff_heading,
    gwg_staff_lead_in, gwg_staff_listed_name, gwg_staff_other_text, gwg_staff_signature_block,
    gwg_yes_no_line,
};
#[allow(unused_imports)]
pub(crate) use gmed_doc_pdfs::documents::gwg_aml_pdfs::{
    GWG_STAFF_INSTRUCTIONS, GWG_STAFF_TRAINING_LABEL, GWG_STAFF_TRAINING_TEMPLATE_ID,
};
#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::types::{
    AmlAssetOriginEvidence, AmlEnhancedDueDiligenceBindings, ClinicInput, ServiceLineInput,
};
#[allow(unused_imports)]
pub(crate) use gmed_doc_pdfs::documents::types::{GwgStaffReliability, GwgStaffTrainingSheet};

pub(super) fn aml_country_ticks_of_uncounted_parents(
    aml: &AmlEnhancedDueDiligenceBindings,
    uncounted_parent_countries: &[String],
) -> bool {
    if uncounted_parent_countries.is_empty() || !aml.triggered_countries.is_empty() {
        return false;
    }
    let named: Vec<String> = aml
        .affected_third_country
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .filter_map(crate::risk::country_value_code)
        .collect();
    !named.is_empty()
        && named
            .iter()
            .all(|code| uncounted_parent_countries.contains(code))
}

pub(super) const AML_ASSET_ORIGIN_EVIDENCE_ART: &str = "aml_asset_origin_evidence";
pub(super) const AML_ASSET_ORIGIN_EVIDENCE_ARTS: [&str; 3] = [
    AML_ASSET_ORIGIN_EVIDENCE_ART,
    crate::routes::lead_portal_intake::SELF_FUNDS_PROOF_KIND,
    crate::routes::lead_portal_intake::PAYER_UPLOAD_KINDS[1],
];
pub(super) const MAX_AML_ASSET_ORIGIN_EVIDENCE: usize = 20;

pub(super) async fn resolve_aml_asset_origin_evidence(
    state: &AppState,
    evidence: &mut Vec<AmlAssetOriginEvidence>,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    if evidence.is_empty() {
        return Ok(());
    }
    let mut ids: Vec<Uuid> = Vec::with_capacity(evidence.len());
    for item in evidence.iter() {
        if !ids.contains(&item.document_id) {
            ids.push(item.document_id);
        }
    }
    if ids.len() > MAX_AML_ASSET_ORIGIN_EVIDENCE {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many asset origin evidence documents",
        ));
    }
    let rows = sqlx::query(
        r#"SELECT id,
                  COALESCE(NULLIF(BTRIM(original_filename), ''), auto_name) AS filename,
                  created_at
           FROM documents
           WHERE id = ANY($1)
             AND art = ANY($4)
             AND file_deleted_at IS NULL
             AND (($2::uuid IS NOT NULL AND patient_id = $2)
               OR ($3::uuid IS NOT NULL AND lead_id = $3))"#,
    )
    .bind(&ids)
    .bind(patient_id)
    .bind(lead_id)
    .bind(&AML_ASSET_ORIGIN_EVIDENCE_ARTS[..])
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, ?patient_id, ?lead_id, "load asset origin evidence");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load asset origin evidence",
        )
    })?;
    let mut resolved = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(row) = rows
            .iter()
            .find(|row| row.try_get::<Uuid, _>("id").ok() == Some(id))
        else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Asset origin evidence document not found",
            ));
        };
        resolved.push(AmlAssetOriginEvidence {
            document_id: id,
            filename: row
                .try_get::<Option<String>, _>("filename")
                .ok()
                .flatten()
                .unwrap_or_default(),
            uploaded_on: row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .ok()
                .map(|created_at| crate::app_time::local(created_at).date_naive()),
        });
    }
    *evidence = resolved;
    Ok(())
}

pub(super) async fn gwg_sheet_signature_details(
    state: &AppState,
    document_id: Uuid,
    lead_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let row = sqlx::query(
        "SELECT generated_template_id, art, generated_bindings FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_one(&mut *conn)
    .await?;
    let template = row.try_get::<Option<String>, _>("generated_template_id")?;
    let art = row.try_get::<String, _>("art").unwrap_or_default();
    let bindings = row.try_get::<Option<Value>, _>("generated_bindings")?;
    let details = crate::routes::lead_representatives::SignatureDetails::of_document(
        template.as_deref(),
        &art,
        bindings.as_ref(),
    );
    let missing = crate::routes::lead_representatives::signature_details_missing(
        &mut conn,
        details,
        bindings.as_ref(),
        lead_id,
        patient_id,
        order_id,
    )
    .await?;
    let scope = match details {
        crate::routes::lead_representatives::SignatureDetails::PayerOrganisation => "payer",
        crate::routes::lead_representatives::SignatureDetails::PayerPerson => "payer_person",
        crate::routes::lead_representatives::SignatureDetails::Representative(_)
        | crate::routes::lead_representatives::SignatureDetails::Patient => "person",
        crate::routes::lead_representatives::SignatureDetails::Contract
        | crate::routes::lead_representatives::SignatureDetails::FormParent
        | crate::routes::lead_representatives::SignatureDetails::ConsentBothParents
        | crate::routes::lead_representatives::SignatureDetails::Nobody => "contract",
    };
    Ok(if missing.is_empty() {
        json!({ "missing": [] })
    } else {
        json!({ "missing": missing, "scope": scope })
    })
}

pub(super) async fn lead_enhanced_check_required(
    state: &AppState,
    lead_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %lead_id, "load enhanced check for the EDD sheet");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the enhanced check",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id)
        .await
        .map(|check| check.required)
        .map_err(failed)
}

pub(crate) async fn render_gwg_staff_training_pdf(
    state: &AppState,
    sheet: &GwgStaffTrainingSheet,
    record_id: Uuid,
    generated_at: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<u8>, axum::response::Response> {
    let agency = load_agency_contract_settings(state).await?;
    let reference = generated_document_number_for_template(
        GWG_STAFF_TRAINING_TEMPLATE_ID,
        record_id,
        generated_at,
    );
    let sheet_owned = sheet.clone();
    spawn_pdf_build("gwg_staff_training", move || {
        build_gwg_staff_training_pdf(&sheet_owned, &agency, &reference)
            .map(|generated| generated.bytes)
    })
    .await
    .map_err(|error| {
        tracing::error!(error, "build GwG instruction sheet");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to generate the GwG instruction sheet",
        )
    })
}
