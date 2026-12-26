use super::*;

pub(super) fn parse_bool_flag(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_patient_upload_preset(
    value: &str,
) -> Result<PatientUploadPreset, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "" | "general" => Ok(PatientUploadPreset {
            kind: "general",
            art: "patient_upload",
            category: "portal_upload",
            default_title: "Patient portal upload",
            is_medical: false,
        }),
        "medical_record" => Ok(PatientUploadPreset {
            kind: "medical_record",
            art: "patient_medical_upload",
            category: "medical",
            default_title: "Patient medical document",
            is_medical: true,
        }),
        "correspondence" | "clinic_correspondence" => Ok(PatientUploadPreset {
            kind: "correspondence",
            art: "patient_correspondence_upload",
            category: "clinic_correspondence",
            default_title: "Patient correspondence upload",
            is_medical: false,
        }),
        "analysis" | "analyses" | "lab_analysis" => Ok(PatientUploadPreset {
            kind: "analyses",
            art: "patient_analysis_upload",
            category: "lab_analysis",
            default_title: "Patient analysis upload",
            is_medical: true,
        }),
        "conclusion" | "conclusions" | "medical_report" => Ok(PatientUploadPreset {
            kind: "conclusions",
            art: "patient_conclusion_upload",
            category: "medical_report",
            default_title: "Patient conclusion upload",
            is_medical: true,
        }),
        "invoice" | "invoices" => Ok(PatientUploadPreset {
            kind: "invoices",
            art: "patient_invoice_upload",
            category: "invoice",
            default_title: "Patient invoice upload",
            is_medical: false,
        }),
        "translation" | "translations" => Ok(PatientUploadPreset {
            kind: "translations",
            art: "patient_translation_upload",
            category: "translation",
            default_title: "Patient translation upload",
            is_medical: false,
        }),
        "insurance_document" => Ok(PatientUploadPreset {
            kind: "insurance_document",
            art: "insurance_document",
            category: "administrative",
            default_title: "Insurance document",
            is_medical: false,
        }),
        "identity_document" | "identity" | "passport" => Ok(PatientUploadPreset {
            kind: "identity_document",
            art: "passport_scan",
            category: "identity",
            default_title: "Passport / ID card",
            is_medical: false,
        }),
        "payment_proof" => Ok(PatientUploadPreset {
            kind: "payment_proof",
            art: "payment_proof",
            category: "finance",
            default_title: "Payment proof",
            is_medical: false,
        }),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Upload kind must be general, correspondence, analyses, conclusions, invoices, translations, medical_record, insurance_document, identity_document or payment_proof",
        )),
    }
}

#[cfg(test)]
mod patient_upload_preset_tests {
    use super::*;

    #[test]
    fn a_portal_identity_upload_is_a_classified_passport_scan() {
        for kind in [
            "identity_document",
            "identity",
            "passport",
            " Identity_Document ",
        ] {
            let Ok(preset) = parse_patient_upload_preset(kind) else {
                panic!("{kind:?} is an upload kind");
            };
            assert_eq!(preset.kind, "identity_document", "{kind:?}");
            assert_eq!(preset.art, "passport_scan", "{kind:?}");
            assert_eq!(preset.category, "identity", "{kind:?}");
            assert!(!preset.is_medical, "{kind:?}");
            assert!(
                !document_needs_categorization(Some(preset.art), Some(preset.category)),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn an_unknown_upload_kind_is_refused() {
        assert!(parse_patient_upload_preset("visa").is_err());
    }

    #[test]
    fn the_stored_access_category_decides_the_data_class_where_the_type_words_do_not() {
        let infer = |art: &str, category: &str, access_category: Option<&str>| {
            infer_document_sensitivity(
                false,
                Some(art.to_string()),
                Some(category.to_string()),
                access_category,
                ShareStatus::InternalOnly,
            )
        };
        assert_eq!(
            infer("self_funds_proof", "finance", Some("financial")),
            DataSensitivity::Financial
        );
        assert_eq!(
            infer("payer_funds_proof", "finance", Some("financial")),
            DataSensitivity::Financial
        );
        assert_eq!(
            infer("some_scan", "other", Some("medical")),
            DataSensitivity::Medical
        );
        assert_eq!(
            infer("identity", "identity", Some("internal")),
            DataSensitivity::PatientIdentity
        );
        assert_eq!(
            infer(
                "representative_authority",
                "administrative",
                Some("internal")
            ),
            DataSensitivity::Internal
        );
        assert_eq!(
            infer("self_funds_proof", "finance", None),
            DataSensitivity::Internal
        );
        assert_eq!(
            infer("invoice_document", "finance", None),
            DataSensitivity::Financial
        );
        assert_eq!(
            infer("invoice_document", "finance", Some("medical")),
            DataSensitivity::Financial
        );
    }
}

pub(super) fn infer_document_sensitivity(
    is_medical: bool,
    art: Option<String>,
    category: Option<String>,
    access_category: Option<&str>,
    share_status: ShareStatus,
) -> DataSensitivity {
    if is_medical {
        return DataSensitivity::Medical;
    }

    let searchable = format!(
        "{} {}",
        art.unwrap_or_default().to_lowercase(),
        category.unwrap_or_default().to_lowercase()
    );

    if searchable.contains("invoice")
        || searchable.contains("payment")
        || searchable.contains("cost")
        || searchable.contains("kosten")
        || searchable.contains("billing")
        || searchable.contains("insurance")
        || searchable.contains("quote")
        || searchable.contains("contract")
        || searchable.contains("single_order")
    {
        return DataSensitivity::Financial;
    }

    if searchable.contains("appointment_confirmation")
        || searchable.contains("consent")
        || searchable.contains("data_release")
        || searchable.contains("identity")
        || searchable.contains("passport")
        || searchable.contains("sticker")
        || searchable.contains("visa")
    {
        return DataSensitivity::PatientIdentity;
    }

    if searchable.contains("concierge")
        || searchable.contains("vip")
        || searchable.contains("transfer")
        || searchable.contains("hotel")
        || searchable.contains("flight")
        || searchable.contains("service")
    {
        return DataSensitivity::Service;
    }

    match access_category.map(str::trim) {
        Some("medical") => return DataSensitivity::Medical,
        Some("financial") => return DataSensitivity::Financial,
        _ => {}
    }

    if share_status == ShareStatus::InternalOnly {
        DataSensitivity::Internal
    } else {
        DataSensitivity::General
    }
}

pub(super) async fn parse_uuid_field(
    field: axum::extract::multipart::Field<'_>,
) -> Result<Option<Uuid>, axum::response::Response> {
    match field.text().await {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Uuid::parse_str(trimmed)
                    .map(Some)
                    .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid UUID field"))
            }
        }
        Err(_) => Err(err(StatusCode::BAD_REQUEST, "Invalid multipart field")),
    }
}

pub(super) async fn parse_text_field(field: axum::extract::multipart::Field<'_>) -> Option<String> {
    field
        .text()
        .await
        .ok()
        .map(|value| value.trim().to_string())
}

pub(super) async fn parse_optional_text_field(
    field: axum::extract::multipart::Field<'_>,
) -> Option<String> {
    parse_text_field(field)
        .await
        .filter(|value| !value.is_empty())
}

pub(super) async fn parse_optional_date_field(
    field: axum::extract::multipart::Field<'_>,
) -> Result<Option<NaiveDate>, axum::response::Response> {
    let Some(value) = parse_optional_text_field(field).await else {
        return Ok(None);
    };
    NaiveDate::parse_from_str(value.as_str(), "%Y-%m-%d")
        .map(Some)
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid document date"))
}

pub(super) fn normalized_optional_owned(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(super) fn normalized_document_enum(
    value: Option<&str>,
    allowed: &[&str],
    message: &'static str,
) -> Result<Option<String>, axum::response::Response> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let normalized = value.to_lowercase().replace('-', "_");
    if allowed.contains(&normalized.as_str()) {
        Ok(Some(normalized))
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, message))
    }
}

pub(super) fn normalize_document_direction(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    normalized_document_enum(
        value,
        &["incoming", "outgoing"],
        "Invalid document direction",
    )
}

pub(super) fn normalize_document_variant(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    normalized_document_enum(
        value,
        &["original", "translation"],
        "Invalid document variant",
    )
}

pub(super) fn normalize_document_access_category(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    normalized_document_enum(
        value,
        &[
            "internal",
            "patient",
            "provider",
            "authority",
            "financial",
            "medical",
            "other",
        ],
        "Invalid document access category",
    )
}

pub(super) fn normalize_document_financial_status(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    normalized_document_enum(
        value,
        &[
            "open",
            "in_progress",
            "paid",
            "overdue",
            "billed_to_patient",
            "reimbursed",
        ],
        "Invalid document financial status",
    )
}

pub(super) fn normalize_document_payment_method(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    normalized_document_enum(
        value,
        &["cash", "bank_transfer", "card", "other"],
        "Invalid document payment method",
    )
}

pub(super) fn infer_document_access_category(
    category: Option<&str>,
    art: &str,
    is_medical: bool,
    visibility: &str,
) -> &'static str {
    if is_medical {
        return "medical";
    }
    let haystack = format!(
        "{} {}",
        category.unwrap_or_default().to_lowercase(),
        art.to_lowercase()
    );
    if [
        "finance",
        "financial",
        "invoice",
        "rechnung",
        "kosten",
        "payment",
    ]
    .iter()
    .any(|needle| haystack.contains(needle))
    {
        return "financial";
    }
    if ["official", "agency", "authority"]
        .iter()
        .any(|needle| haystack.contains(needle))
    {
        return "authority";
    }
    if visibility == "patient_visible" {
        return "patient";
    }
    "internal"
}

pub(super) fn infer_document_direction(
    generated_template_id: Option<&str>,
    ursprung: Option<&str>,
) -> &'static str {
    if generated_template_id.is_some()
        || ursprung
            .map(|value| value.starts_with("template:"))
            .unwrap_or(false)
    {
        "outgoing"
    } else {
        "incoming"
    }
}

#[derive(Default)]
pub(super) struct NormalizedDocumentRequestMetadata {
    pub(super) document_direction: Option<String>,
    pub(super) document_variant: Option<String>,
    pub(super) document_language: Option<String>,
    pub(super) access_category: Option<String>,
    pub(super) document_date: Option<NaiveDate>,
    pub(super) source_person: Option<String>,
    pub(super) source_institution: Option<String>,
    pub(super) addressee_person: Option<String>,
    pub(super) addressee_institution: Option<String>,
    pub(super) financial_status: Option<String>,
    pub(super) payment_due_date: Option<NaiveDate>,
    pub(super) payment_date: Option<NaiveDate>,
    pub(super) payment_method: Option<String>,
}

pub(super) fn normalize_generate_document_metadata(
    body: &GenerateDocumentRequest,
) -> Result<NormalizedDocumentRequestMetadata, axum::response::Response> {
    let document_language = match body
        .document_language
        .as_deref()
        .or(body.language.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match normalize_document_language(Some(value)) {
            Some(language) => Some(language.to_string()),
            None => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown document language",
                ));
            }
        },
        None => None,
    };

    Ok(NormalizedDocumentRequestMetadata {
        document_direction: normalize_document_direction(body.document_direction.as_deref())?,
        document_variant: normalize_document_variant(body.document_variant.as_deref())?,
        document_language,
        access_category: normalize_document_access_category(body.access_category.as_deref())?,
        document_date: body.document_date,
        source_person: normalized_optional_owned(body.source_person.clone()),
        source_institution: normalized_optional_owned(body.source_institution.clone()),
        addressee_person: normalized_optional_owned(body.addressee_person.clone()),
        addressee_institution: normalized_optional_owned(body.addressee_institution.clone()),
        financial_status: normalize_document_financial_status(body.financial_status.as_deref())?,
        payment_due_date: body.payment_due_date,
        payment_date: body.payment_date,
        payment_method: normalize_document_payment_method(body.payment_method.as_deref())?,
    })
}

pub(super) fn document_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let visibility = row
        .try_get::<String, _>("visibility")
        .unwrap_or_else(|_| "internal".to_string());
    let art = row.try_get::<Option<String>, _>("art").unwrap_or_default();
    let category = row
        .try_get::<Option<String>, _>("category")
        .unwrap_or_default();
    let ursprung = row
        .try_get::<Option<String>, _>("ursprung")
        .unwrap_or_default();
    let generated_template_id = row_generated_template_id(row);
    let share_status = parse_share_status(&visibility).unwrap_or(ShareStatus::InternalOnly);
    let sensitivity = infer_document_sensitivity(
        row.try_get::<bool, _>("is_medical").unwrap_or(false),
        art.clone(),
        category.clone(),
        row.try_get::<Option<String>, _>("access_category")
            .ok()
            .flatten()
            .as_deref(),
        share_status,
    );
    let classification_suggestion = if matches!(ursprung.as_deref(), Some("manual_intake")) {
        None
    } else {
        suggest_document_classification(
            row.try_get::<Option<String>, _>("original_filename")
                .unwrap_or_default()
                .as_deref(),
            row.try_get::<Option<String>, _>("auto_name")
                .unwrap_or_default()
                .as_deref(),
            row.try_get::<Option<String>, _>("mime_type")
                .unwrap_or_default()
                .as_deref(),
            ursprung.as_deref(),
            row.try_get::<Option<String>, _>("notes")
                .unwrap_or_default()
                .as_deref(),
        )
    };
    let needs_categorization = document_needs_categorization(art.as_deref(), category.as_deref());
    let valid_until = row
        .try_get::<Option<NaiveDate>, _>("valid_until")
        .unwrap_or_default();
    let (validity_status, validity_days_left) =
        crate::services::document_validity::validity_fields(valid_until);

    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "document_number": row.try_get::<String, _>("document_number").unwrap_or_default(),
        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "lead_id": row.try_get::<Option<Uuid>, _>("lead_id").unwrap_or_default(),
        "has_active_patient_portal_user": row.try_get::<bool, _>("has_active_patient_portal_user").unwrap_or(false),
        "has_active_portal_release": row.try_get::<bool, _>("has_active_portal_release").unwrap_or(false),
        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
        "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
        "provider_context_ids": row.try_get::<Vec<Uuid>, _>("provider_context_ids").unwrap_or_default(),
        "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
        "lead_name": row.try_get::<Option<String>, _>("lead_name").unwrap_or_default(),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
        "auto_name": row.try_get::<String, _>("auto_name").unwrap_or_default(),
        "original_filename": display_original_filename(
            row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
            &row.try_get::<String, _>("auto_name").unwrap_or_default(),
        ),
        "art": art,
        "category": category,
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "visibility": visibility,
        "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
        "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
        "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
        "has_stored_file": row
            .try_get::<Option<String>, _>("storage_key")
            .unwrap_or_default()
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false),
        "klinik": row.try_get::<Option<String>, _>("klinik").unwrap_or_default(),
        "ursprung": ursprung,
        "document_direction": row.try_get::<Option<String>, _>("document_direction").unwrap_or_default(),
        "document_variant": row.try_get::<Option<String>, _>("document_variant").unwrap_or_default(),
        "document_language": row.try_get::<Option<String>, _>("document_language").unwrap_or_default(),
        "translation_source_document_id": row.try_get::<Option<Uuid>, _>("translation_source_document_id").unwrap_or_default(),
        "access_category": row.try_get::<Option<String>, _>("access_category").unwrap_or_default(),
        "medical_specialty": row.try_get::<Option<String>, _>("medical_specialty").unwrap_or_default(),
        "document_date": row.try_get::<Option<NaiveDate>, _>("document_date").unwrap_or_default(),
        "source_person": row.try_get::<Option<String>, _>("source_person").unwrap_or_default(),
        "source_institution": row.try_get::<Option<String>, _>("source_institution").unwrap_or_default(),
        "source_provider_id": row.try_get::<Option<Uuid>, _>("source_provider_id").unwrap_or_default(),
        "source_provider_name": row.try_get::<Option<String>, _>("source_provider_name").unwrap_or_default(),
        "addressee_person": row.try_get::<Option<String>, _>("addressee_person").unwrap_or_default(),
        "addressee_institution": row.try_get::<Option<String>, _>("addressee_institution").unwrap_or_default(),
        "financial_status": row.try_get::<Option<String>, _>("financial_status").unwrap_or_default(),
        "payment_due_date": row.try_get::<Option<NaiveDate>, _>("payment_due_date").unwrap_or_default(),
        "payment_date": row.try_get::<Option<NaiveDate>, _>("payment_date").unwrap_or_default(),
        "payment_method": row.try_get::<Option<String>, _>("payment_method").unwrap_or_default(),
        "valid_until": valid_until,
        "validity_status": validity_status,
        "validity_days_left": validity_days_left,
        "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "signed_by": row.try_get::<Option<Uuid>, _>("signed_by").unwrap_or_default(),
        "signature_state": row.try_get::<Option<String>, _>("signature_state").unwrap_or_default(),
        "signature_sent_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signature_sent_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "compliance_kind": row.try_get::<Option<String>, _>("compliance_kind").unwrap_or_default(),
        "generated_template_id": generated_template_id,
        "generated_bindings": row.try_get::<Option<Value>, _>("generated_bindings").unwrap_or_default(),
        "generated_manual_text": row.try_get::<Option<String>, _>("generated_manual_text").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "uploaded_by": row.try_get::<Uuid, _>("uploaded_by").unwrap_or_else(|_| Uuid::nil()),
        "uploaded_by_name": row.try_get::<Option<String>, _>("uploaded_by_name").unwrap_or_default(),
        "version_root_document_id": row.try_get::<Uuid, _>("version_root_document_id").unwrap_or_else(|_| Uuid::nil()),
        "replaces_document_id": row.try_get::<Option<Uuid>, _>("replaces_document_id").unwrap_or_default(),
        "superseded_by_document_id": row.try_get::<Option<Uuid>, _>("superseded_by_document_id").unwrap_or_default(),
        "version_number": row.try_get::<i32, _>("version_number").unwrap_or(1),
        "version_count": row.try_get::<i64, _>("version_count").unwrap_or(1),
        "is_latest_version": row.try_get::<bool, _>("is_latest_version").unwrap_or(true),
        "terms_current": row.try_get::<Option<bool>, _>("terms_current").ok().flatten(),
        "manual_version_locked": row.try_get::<Option<bool>, _>("manual_version_locked").ok().flatten().unwrap_or(false),
        "file_deleted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("file_deleted_at").unwrap_or_default(),
        "file_deleted_by": row.try_get::<Option<Uuid>, _>("file_deleted_by").unwrap_or_default(),
        "file_deleted_by_name": row.try_get::<Option<String>, _>("file_deleted_by_name").unwrap_or_default(),
        "file_delete_reason": row.try_get::<Option<String>, _>("file_delete_reason").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").unwrap_or_else(|_| chrono::Utc::now()),
        "share_count": row.try_get::<i64, _>("share_count").unwrap_or(0),
        "clinical_import_applied": row.try_get::<bool, _>("clinical_import_applied").unwrap_or(false),
        "clinical_import_state": row.try_get::<Option<String>, _>("clinical_import_state").ok().flatten(),
        "shared_to_current": row.try_get::<bool, _>("shared_to_current").unwrap_or(false),
        "deletion_protected": row.try_get::<bool, _>("deletion_protected").unwrap_or(false)
            || row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().is_some(),
        "data_sensitivity": sensitivity.display_name(),
        "needs_categorization": needs_categorization,
        "classification_suggestion": classification_suggestion,
    })
}

pub(super) fn document_share_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "document_id": row.try_get::<Uuid, _>("document_id").unwrap_or_else(|_| Uuid::nil()),
        "shared_with_provider_id": row.try_get::<Option<Uuid>, _>("shared_with_provider_id").unwrap_or_default(),
        "shared_with_user_id": row.try_get::<Option<Uuid>, _>("shared_with_user_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        "target_user_name": row.try_get::<Option<String>, _>("target_user_name").unwrap_or_default(),
        "target_user_role": row.try_get::<Option<String>, _>("target_user_role").unwrap_or_default(),
        "shared_by_name": row.try_get::<Option<String>, _>("shared_by_name").unwrap_or_default(),
        "channel": row.try_get::<Option<String>, _>("channel").unwrap_or_default(),
        "message": row.try_get::<Option<String>, _>("message").unwrap_or_default(),
        "requires_confirmation": row.try_get::<bool, _>("requires_confirmation").unwrap_or(false),
        "confirmed": row.try_get::<bool, _>("confirmed").unwrap_or(false),
        "confirmed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("confirmed_at").unwrap_or_default(),
        "shared_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("shared_at").unwrap_or_else(|_| chrono::Utc::now()),
        "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default(),
    })
}

pub(super) fn normalize_translation_request_status(value: &str) -> Option<&'static str> {
    match value.trim().to_lowercase().as_str() {
        "pending" => Some("pending"),
        "in_progress" | "in-progress" => Some("in_progress"),
        "completed" => Some("completed"),
        "cancelled" | "canceled" => Some("cancelled"),
        _ => None,
    }
}

pub(super) fn parse_translation_queue_statuses(
    value: Option<&str>,
) -> Result<Vec<&'static str>, axum::response::Response> {
    let raw = value.unwrap_or("pending,in_progress");
    let mut statuses = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(status) = normalize_translation_request_status(trimmed) else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid translation request status",
            ));
        };
        if !statuses.contains(&status) {
            statuses.push(status);
        }
    }

    if statuses.is_empty() {
        statuses.push("pending");
        statuses.push("in_progress");
    }

    Ok(statuses)
}

pub(super) fn document_translation_request_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "document_id": row.try_get::<Uuid, _>("document_id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
        "requested_language": row.try_get::<String, _>("requested_language").unwrap_or_default(),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "source_language": row.try_get::<Option<String>, _>("source_language").unwrap_or_default(),
        "source_text": row.try_get::<Option<String>, _>("source_text").unwrap_or_default(),
        "translated_text": row.try_get::<Option<String>, _>("translated_text").unwrap_or_default(),
        "request_source": row.try_get::<String, _>("request_source").unwrap_or_else(|_| "staff".to_string()),
        "requested_by": row.try_get::<Uuid, _>("requested_by").unwrap_or_else(|_| Uuid::nil()),
        "requested_by_name": row.try_get::<Option<String>, _>("requested_by_name").unwrap_or_default(),
        "assigned_to": row.try_get::<Option<Uuid>, _>("assigned_to").unwrap_or_default(),
        "assigned_to_name": row.try_get::<Option<String>, _>("assigned_to_name").unwrap_or_default(),
        "assigned_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("assigned_at").unwrap_or_default(),
        "translated_by": row.try_get::<Option<Uuid>, _>("translated_by").unwrap_or_default(),
        "translated_by_name": row.try_get::<Option<String>, _>("translated_by_name").unwrap_or_default(),
        "translated_document_id": row.try_get::<Option<Uuid>, _>("translated_document_id").unwrap_or_default(),
        "translated_document_name": row.try_get::<Option<String>, _>("translated_document_name").unwrap_or_default(),
        "translated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("translated_at").unwrap_or_default(),
        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").unwrap_or_else(|_| chrono::Utc::now()),
        "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default(),
        "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").unwrap_or_else(|_| chrono::Utc::now()),
        "document_name": row.try_get::<Option<String>, _>("document_name").unwrap_or_default(),
        "document_art": row.try_get::<Option<String>, _>("document_art").unwrap_or_default(),
        "document_category": row.try_get::<Option<String>, _>("document_category").unwrap_or_default(),
        "patient_pid": row.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("patient_name").unwrap_or_default(),
        "document_is_medical": row.try_get::<Option<bool>, _>("is_medical").ok().flatten(),
    })
}

pub(super) fn document_text_extraction_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let status = row
        .try_get::<String, _>("text_extraction_status")
        .unwrap_or_else(|_| "not_started".to_string());
    let method = row
        .try_get::<Option<String>, _>("text_extraction_method")
        .unwrap_or_default();

    json!({
        "status": status,
        "method": method,
        "message_key": document_text_extraction_message_key(
            row.try_get::<String, _>("text_extraction_status")
                .unwrap_or_else(|_| "not_started".to_string())
                .as_str(),
            method.as_deref(),
        ),
        "message": document_text_extraction_message(
            row.try_get::<String, _>("text_extraction_status")
                .unwrap_or_else(|_| "not_started".to_string())
                .as_str(),
            method.as_deref(),
        ),
        "extracted_text": row.try_get::<Option<String>, _>("extracted_text").unwrap_or_default(),
        "has_text": row
            .try_get::<Option<String>, _>("extracted_text")
            .unwrap_or_default()
            .as_ref()
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false),
        "extracted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("text_extracted_at").unwrap_or_default(),
        "extracted_by": row.try_get::<Option<Uuid>, _>("text_extracted_by").unwrap_or_default(),
        "extracted_by_name": row.try_get::<Option<String>, _>("text_extracted_by_name").unwrap_or_default(),
    })
}

#[derive(Deserialize, Default)]
pub(super) struct DocumentTranslationQueueQuery {
    pub(super) status: Option<String>,
    pub(super) source: Option<String>,
    pub(super) patient_id: Option<Uuid>,
}

pub(super) async fn fetch_document_row(
    state: &AppState,
    document_id: Uuid,
    current_user_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, axum::response::Response> {
    sqlx::query(
        r#"SELECT d.id, d.document_number, d.patient_id, d.lead_id, d.order_id, d.appointment_id,
                  d.auto_name, d.original_filename, d.art, d.category, d.status, d.visibility,
                  d.is_medical, d.mime_type, d.file_size, d.storage_key, d.klinik, d.ursprung,
                  d.document_direction, d.document_variant, d.document_language, d.access_category,
                  (SELECT u.lead_id FROM lead_portal_uploads u WHERE u.document_id = d.id)
                      AS upload_lead_id,
                  (SELECT COALESCE(
                       (SELECT latest.id FROM documents latest
                         WHERE COALESCE(latest.version_root_document_id, latest.id)
                               = COALESCE(src.version_root_document_id, src.id)
                         ORDER BY latest.version_number DESC LIMIT 1),
                       dt.document_id)
                    FROM document_translations dt
                    JOIN documents src ON src.id = dt.document_id
                    WHERE dt.translated_document_id = d.id
                    ORDER BY dt.created_at DESC LIMIT 1) AS translation_source_document_id,
                  d.medical_specialty, d.document_date, d.source_person, d.source_institution, d.source_provider_id,
                  source_provider.name AS source_provider_name, d.addressee_person,
                  d.addressee_institution, d.financial_status, d.payment_due_date, d.payment_date,
                  d.payment_method, d.valid_until, d.generated_template_id, d.generated_bindings,
                  d.generated_manual_text,
                  d.signed_at, d.signed_by, d.compliance_kind,
                  d.notes, d.extracted_text, d.text_extraction_status, d.text_extraction_method,
                  d.text_extracted_at, d.text_extracted_by, d.version_root_document_id, d.replaces_document_id,
                  d.version_number, d.uploaded_by, d.created_at, d.updated_at,
                  d.file_deleted_at, d.file_deleted_by, d.file_delete_reason,
                  p.patient_id AS patient_pid,
                  trim(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  trim(concat_ws(' ', l.first_name, l.last_name)) AS lead_name,
                  o.order_number,
                  a.title AS appointment_title,
                  a.appointment_type AS linked_appointment_type,
                  a.interpreter_id AS appointment_interpreter_id,
                  a.owner_user_id AS appointment_owner_id,
                  u.name AS uploaded_by_name,
                  u.role AS uploaded_by_role,
                  extractor.name AS text_extracted_by_name,
                  deleter.name AS file_deleted_by_name,
                  COALESCE((SELECT count(*)::bigint FROM document_shares ds WHERE ds.document_id = d.id AND ds.revoked_at IS NULL), 0) AS share_count,
                  (d.signed_at IS NOT NULL
                   OR EXISTS(SELECT 1 FROM document_shares protected_share WHERE protected_share.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_review_events review_event WHERE review_event.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_requests signature_request
                             WHERE signature_request.source_document_id = d.id OR signature_request.result_document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_attachments signature_attachment
                             WHERE signature_attachment.document_id = d.id)
                   OR EXISTS(SELECT 1 FROM document_signature_members signature_member
                             WHERE signature_member.document_id = d.id
                                OR signature_member.result_document_id = d.id)) AS deletion_protected,
                  COALESCE((SELECT count(*)::bigint FROM documents dv WHERE dv.version_root_document_id = d.version_root_document_id), 1) AS version_count,
                  (SELECT dv.id FROM documents dv WHERE dv.replaces_document_id = d.id ORDER BY dv.created_at DESC LIMIT 1) AS superseded_by_document_id,
                  NOT EXISTS(
                    SELECT 1 FROM documents dv WHERE dv.replaces_document_id = d.id
                  ) AS is_latest_version,
                  document_terms_current(d.id) AS terms_current,
                  document_manual_version_locked(d.id) AS manual_version_locked,
                  EXISTS(
                    SELECT 1
                    FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $2
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $2
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $2
                      AND own_request.status IN ('pending', 'in_progress', 'completed')
                  ) AS own_translation_document,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests team_request
                    WHERE team_request.document_id = d.id
                       OR team_request.translated_document_id = d.id
                  ) AS translation_request_document,
                  EXISTS(
                    SELECT 1
                    FROM document_signature_members consent_member
                    JOIN documents member_document ON member_document.id = consent_member.document_id
                    WHERE consent_member.result_document_id = d.id
                      AND (member_document.category = 'consent'
                           OR member_document.art IN ('confidentiality_release', 'privacy_consents',
                               'privacy_information', 'consent_data_release', 'consent', 'consent_form',
                               'gdpr_consent', 'einverstaendniserklaerung')
                           OR member_document.generated_template_id IN ('confidentiality_release',
                               'privacy_consents', 'privacy_information', 'consent_data_release_child',
                               'consent_data_release_single')
                           OR member_document.compliance_kind IN ('dsgvo', 'confidentiality_release'))
                  ) AS bundles_consent_document,
                  document_translates_consent(d.id) AS translates_consent_document,
                  document_derives_from_medical_visit_paper(d.id) AS derives_from_medical_visit_paper,
                  document_translates_closed_paper(d.id) AS translates_closed_paper,
                  (d.patient_id IS NULL AND d.lead_id IS NULL AND d.order_id IS NULL
                   AND d.appointment_id IS NULL AND NOT d.is_medical AND d.art = 'provider_document'
                   AND EXISTS (SELECT 1 FROM provider_document_links link WHERE link.document_id = d.id))
                    AS general_provider_document,
                  EXISTS (
                    SELECT 1 FROM provider_document_links hotel_link
                    JOIN providers hotel_provider ON hotel_provider.id = hotel_link.provider_id
                    JOIN provider_taxonomy_assignments hotel_assignment ON hotel_assignment.provider_id = hotel_provider.id
                    JOIN provider_taxonomy_nodes hotel_taxonomy ON hotel_taxonomy.id = hotel_assignment.taxonomy_node_id
                    WHERE hotel_link.document_id = d.id AND hotel_provider.provider_type = 'non_medical'
                      AND hotel_taxonomy.code = 'nonmedical_hotels'
                  ) AS hotel_provider_link,
                  EXISTS(
                    SELECT 1
                    FROM patient_assignments pa
                    JOIN users portal_user ON portal_user.id = pa.user_id
                    WHERE pa.patient_id = d.patient_id
                      AND pa.revoked_at IS NULL
                      AND portal_user.is_active = true
                      AND portal_user.role = 'patient'
                  ) AS has_active_patient_portal_user,
                  EXISTS(
                    SELECT 1
                    FROM document_shares portal_release
                    WHERE portal_release.document_id = d.id
                      AND portal_release.channel = 'patient_portal'
                      AND portal_release.revoked_at IS NULL
                  ) AS has_active_portal_release,
                  provider_context.provider_context_ids
           FROM documents d
           LEFT JOIN patients p ON p.id = d.patient_id
           LEFT JOIN leads l ON l.id = d.lead_id
           LEFT JOIN orders o ON o.id = d.order_id
           LEFT JOIN appointments a ON a.id = d.appointment_id
           LEFT JOIN users u ON u.id = d.uploaded_by
           LEFT JOIN users extractor ON extractor.id = d.text_extracted_by
           LEFT JOIN users deleter ON deleter.id = d.file_deleted_by
           LEFT JOIN providers source_provider ON source_provider.id = d.source_provider_id
           LEFT JOIN LATERAL (
                SELECT COALESCE(
                    array_agg(DISTINCT provider_id) FILTER (WHERE provider_id IS NOT NULL),
                    ARRAY[]::uuid[]
                ) AS provider_context_ids
                FROM (
                    SELECT appointment.provider_id
                    FROM appointments appointment
                    WHERE d.appointment_id IS NOT NULL
                      AND appointment.id = d.appointment_id

                    UNION

                    SELECT leistung.provider_id
                    FROM order_leistungen leistung
                    WHERE d.order_id IS NOT NULL
                      AND leistung.order_id = d.order_id

                    UNION

                    SELECT order_appointment.provider_id
                    FROM appointments order_appointment
                    WHERE d.order_id IS NOT NULL
                      AND order_appointment.order_id = d.order_id
                ) provider_context_source
           ) provider_context ON TRUE
           WHERE d.id = $1"#,
    )
    .bind(document_id)
    .bind(current_user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, document_id = %document_id, "load document");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load document")
    })
}

pub(super) async fn load_replacement_document_version(
    state: &AppState,
    document_id: Uuid,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
    expected_template_id: &str,
    template_art: &str,
    template_category: &str,
    allow_legacy_generated_category: bool,
) -> Result<ReplacementDocumentVersion, axum::response::Response> {
    ensure_no_active_signature_request(state, document_id).await?;
    let row = match sqlx::query(
        r#"SELECT d.id, d.patient_id, d.lead_id, d.order_id, d.appointment_id, d.art, d.category,
                  d.ursprung, d.generated_template_id,
                  d.status, d.version_root_document_id, d.version_number,
                  EXISTS(
                    SELECT 1 FROM documents dv WHERE dv.replaces_document_id = d.id
                  ) AS already_replaced
           FROM documents d
           WHERE d.id = $1"#,
    )
    .bind(document_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Err(err(StatusCode::NOT_FOUND, "Replacement document not found")),
        Err(e) => {
            tracing::error!(error = %e, document_id = %document_id, "load replacement document");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load replacement document",
            ));
        }
    };

    if row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        != patient_id
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document must belong to the same patient",
        ));
    }
    if row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default()
        != lead_id
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document must belong to the same lead",
        ));
    }
    if row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
        != order_id
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document must keep the same order context",
        ));
    }
    if row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default()
        != appointment_id
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document must keep the same appointment context",
        ));
    }
    let generated_template_id = row_generated_template_id(&row);
    let art = row.try_get::<String, _>("art").unwrap_or_default();
    let category = row
        .try_get::<Option<String>, _>("category")
        .unwrap_or_default();
    let legacy_template_match = art == template_art
        && (category.as_deref() == Some(template_category)
            || (allow_legacy_generated_category && category.as_deref() == Some("generated")));
    let template_matches = generated_template_id
        .as_deref()
        .map(|value| {
            value == expected_template_id
                || (crate::consent_choices::needs_own_choice(Some(value))
                    && crate::consent_choices::needs_own_choice(Some(expected_template_id)))
        })
        .unwrap_or(legacy_template_match);

    if !template_matches {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document must be the same generated template type",
        ));
    }
    if row.try_get::<bool, _>("already_replaced").unwrap_or(false) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document already has a newer version",
        ));
    }
    if row.try_get::<String, _>("status").unwrap_or_default() == "archived" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Archived documents cannot be replaced again",
        ));
    }

    Ok(ReplacementDocumentVersion {
        document_id,
        version_root_document_id: row
            .try_get::<Uuid, _>("version_root_document_id")
            .unwrap_or(document_id),
        version_number: row.try_get::<i32, _>("version_number").unwrap_or(1),
    })
}

pub(super) struct UploadReplacement {
    pub(super) version: ReplacementDocumentVersion,
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) art: String,
    pub(super) category: Option<String>,
    pub(super) medical_specialty: Option<String>,
    pub(super) valid_until: Option<NaiveDate>,
}

pub(super) async fn load_upload_replacement(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
) -> Result<UploadReplacement, axum::response::Response> {
    require_existing_document_upload_access(state, auth, document_id).await?;
    ensure_no_active_signature_request(state, document_id).await?;
    let row = sqlx::query(
        r#"SELECT d.patient_id, d.lead_id, d.order_id, d.appointment_id, d.art, d.category,
                  d.medical_specialty,
                  d.status, d.generated_template_id, d.version_root_document_id,
                  d.version_number, d.valid_until,
                  EXISTS (SELECT 1 FROM documents dv WHERE dv.replaces_document_id = d.id)
                      AS already_replaced
           FROM documents d
           WHERE d.id = $1"#,
    )
    .bind(document_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %document_id, "load the document a new upload replaces");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load replacement document",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Replacement document not found"))?;
    if row_generated_template_id(&row).is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A document made from a template gets its new version from the template",
        ));
    }
    if row.try_get::<bool, _>("already_replaced").unwrap_or(false) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Replacement document already has a newer version",
        ));
    }
    if row.try_get::<String, _>("status").unwrap_or_default() == "archived" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Archived documents cannot be replaced again",
        ));
    }
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    if patient_id.is_none() && lead_id.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a patient's or lead's document gets a new version by upload",
        ));
    }
    Ok(UploadReplacement {
        version: ReplacementDocumentVersion {
            document_id,
            version_root_document_id: row
                .try_get::<Option<Uuid>, _>("version_root_document_id")
                .unwrap_or_default()
                .unwrap_or(document_id),
            version_number: row.try_get::<i32, _>("version_number").unwrap_or(1),
        },
        patient_id,
        lead_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        appointment_id: row
            .try_get::<Option<Uuid>, _>("appointment_id")
            .unwrap_or_default(),
        art: row.try_get::<String, _>("art").unwrap_or_default(),
        category: row
            .try_get::<Option<String>, _>("category")
            .unwrap_or_default(),
        medical_specialty: row
            .try_get::<Option<String>, _>("medical_specialty")
            .unwrap_or_default(),
        valid_until: row
            .try_get::<Option<NaiveDate>, _>("valid_until")
            .unwrap_or_default(),
    })
}

pub(super) async fn carry_record_rules_to_new_version(
    state: &AppState,
    replaced: Uuid,
    new_version: Uuid,
) -> Result<(), axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, replaced_document_id = %replaced, "carry document rules to the new version");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to carry document access rules",
        )
    };
    sqlx::query(
        r#"INSERT INTO staff_user_access_rules (
               user_id, granted_for_role, resource_type, scope_type, resource_id,
               capability, effect, reason, granted_by, valid_from, valid_until)
           SELECT user_id, granted_for_role, resource_type, scope_type, $2,
                  capability, effect, reason, granted_by, valid_from, valid_until
           FROM staff_user_access_rules
           WHERE resource_type = 'document' AND scope_type = 'record'
             AND resource_id = $1 AND revoked_at IS NULL
             AND (valid_until IS NULL OR valid_until > now())
           ON CONFLICT DO NOTHING"#,
    )
    .bind(replaced)
    .bind(new_version)
    .execute(&state.db)
    .await
    .map_err(failed)?;
    sqlx::query(
        r#"INSERT INTO staff_access_profile_rules (
               profile_id, resource_type, scope_type, resource_id, capability, effect, created_by)
           SELECT profile_id, resource_type, scope_type, $2, capability, effect, created_by
           FROM staff_access_profile_rules
           WHERE resource_type = 'document' AND scope_type = 'record' AND resource_id = $1
           ON CONFLICT DO NOTHING"#,
    )
    .bind(replaced)
    .bind(new_version)
    .execute(&state.db)
    .await
    .map_err(failed)?;
    Ok(())
}

pub(super) async fn supersede_replaced_document(
    state: &AppState,
    replaced: Uuid,
) -> Result<(), axum::response::Response> {
    let result = sqlx::query(
        r#"WITH archived AS (
               UPDATE documents SET status = 'archived' WHERE id = $1
           )
           UPDATE document_shares
           SET revoked_at = now()
           WHERE document_id = $1
             AND channel = 'patient_portal'
             AND revoked_at IS NULL"#,
    )
    .bind(replaced)
    .execute(&state.db)
    .await;
    result.map(|_| ()).map_err(|error| {
        tracing::error!(%error, replaced_document_id = %replaced, "archive the replaced document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to archive replaced document",
        )
    })
}

pub(super) async fn replacement_changes_nothing(
    state: &AppState,
    replaced: Uuid,
    body: &GenerateDocumentRequest,
    language: &str,
) -> Result<bool, sqlx::Error> {
    if !ONE_PER_ORDER_TEMPLATES.contains(&body.template_id.as_str()) {
        return Ok(false);
    }
    let has_text = |value: &Option<String>| value.as_deref().is_some_and(|v| !v.trim().is_empty());
    if has_text(&body.title_override)
        || has_text(&body.introduction)
        || has_text(&body.closing_note)
        || body
            .text_block_keys
            .as_ref()
            .is_some_and(|keys| !keys.is_empty())
    {
        return Ok(false);
    }
    let manual_text = body
        .manual_text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let requested_bindings = body.bindings.as_ref().and_then(generated_binding_snapshot);
    sqlx::query_scalar::<_, bool>(
        r#"SELECT d.patient_id IS NOT NULL
              AND d.lead_id IS NULL
              AND document_terms_current(d.id) IS TRUE
              AND COALESCE(d.document_language, '') = $2
              AND COALESCE(btrim(d.generated_manual_text), '') = COALESCE($3, '')
              AND COALESCE(d.generated_bindings, '{}'::jsonb) @> COALESCE($4, '{}'::jsonb)
              AND NOT EXISTS (SELECT 1 FROM patients p
                              WHERE p.id = d.patient_id AND p.updated_at > d.created_at)
              AND NOT EXISTS (SELECT 1 FROM orders o
                              WHERE o.id = d.order_id AND o.updated_at > d.created_at)
              AND CASE
                  WHEN d.generated_template_id = 'order_cost_estimate' THEN COALESCE(
                      (SELECT q.quote_number = d.generated_bindings->>'_quote_number'
                              AND q.updated_at <= d.created_at
                              AND q.valid_until IS NOT DISTINCT FROM d.valid_until
                       FROM quotes q
                       WHERE q.order_id = d.order_id AND q.status <> 'superseded'
                       ORDER BY q.created_at DESC, q.id DESC
                       LIMIT 1),
                      FALSE)
                  ELSE d.valid_until IS NULL
              END
           FROM documents d
           WHERE d.id = $1"#,
    )
    .bind(replaced)
    .bind(language)
    .bind(manual_text)
    .bind(requested_bindings)
    .fetch_optional(&state.db)
    .await
    .map(|value| value.unwrap_or(false))
}
