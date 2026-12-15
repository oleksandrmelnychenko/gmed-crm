use super::*;

#[derive(Deserialize, Default)]
pub(crate) struct PatientExportQuery {
    pub(crate) format: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PatientExportFormat {
    Json,
    Zip,
}

#[allow(clippy::result_large_err)]
pub(crate) fn parse_patient_export_format(
    raw: Option<&str>,
) -> Result<PatientExportFormat, axum::response::Response> {
    match raw.unwrap_or("json").trim().to_ascii_lowercase().as_str() {
        "" | "json" => Ok(PatientExportFormat::Json),
        "zip" => Ok(PatientExportFormat::Zip),
        _ => Err(err(
            StatusCode::BAD_REQUEST,
            "Unsupported export format. Use json or zip",
        )),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn require_patient_export_section<T>(
    result: Result<T, sqlx::Error>,
    section: &'static str,
) -> Result<T, axum::response::Response> {
    result.map_err(|_| {
        tracing::error!(export_section = section, "patient export section failed");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build complete patient export",
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PatientExportAudience {
    StaffHandler,
    PatientPortal,
}

impl PatientExportAudience {
    pub(super) fn includes_internal_notes(self) -> bool {
        self == Self::StaffHandler
    }

    pub(super) fn portal_login(self, actor_id: Uuid) -> Option<Uuid> {
        (self == Self::PatientPortal).then_some(actor_id)
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::StaffHandler => "staff_handler",
            Self::PatientPortal => "patient_portal",
        }
    }
}

pub(crate) const PORTAL_EXPORT_CLOSED_TYPES: [&str; 12] = [
    "enhanced_due_diligence",
    "gwg_identification",
    "lead_self_disclosure",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
    "self_funds_proof",
    "relationship_proof",
    "representative_identity",
    "representative_authority",
    "payer_identity",
    "payer_funds_proof",
];

pub(crate) const OTHER_PERSON_EXPORT_TYPES: [&str; 7] = [
    "representative_identity",
    "representative_authority",
    "payer_identity",
    "payer_funds_proof",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
];

pub(super) fn other_person_document_sql() -> String {
    let types = OTHER_PERSON_EXPORT_TYPES
        .iter()
        .map(|kind| format!("'{kind}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"(EXISTS (
               SELECT 1 FROM documents tp
               WHERE tp.id IN (d.id,
                               COALESCE(d.version_root_document_id, d.id),
                               COALESCE(d.replaces_document_id, d.id))
                 AND (lower(COALESCE(tp.art, '')) IN ({types})
                      OR COALESCE(tp.generated_template_id, '') IN ({types})
                      OR COALESCE(tp.compliance_kind, '') IN ({types})
                      OR ((COALESCE(tp.generated_template_id, '') = 'gwg_identification'
                           OR lower(COALESCE(tp.art, '')) = 'gwg_identification')
                          AND (COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'subject', '') = 'payer'
                               OR COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'subject', '') LIKE 'representative%'
                               OR (COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'form', '') = 'legal_entity'
                                   AND COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'subject', '') <> 'contract_partner'))))
           )
           OR EXISTS (
               SELECT 1 FROM lead_portal_uploads tpu
               WHERE tpu.document_id = d.id
                 AND tpu.kind IN ({types})
           ))"#
    )
}

pub(super) fn export_documents_selection_sql() -> String {
    format!(
        "($2::uuid IS NULL OR (NOT {} AND ({})))",
        other_person_document_sql(),
        portal_export_documents_sql()
    )
}

pub(super) fn portal_export_documents_sql() -> String {
    format!(
        r#"NOT (COALESCE(d.category, '') = 'compliance_aml'
                OR lower(COALESCE(d.art, '')) = ANY($3::text[])
                OR COALESCE(d.generated_template_id, '') = ANY($3::text[])
                OR COALESCE(d.compliance_kind, '') = ANY($3::text[]))
           AND ((d.uploaded_by = $2 AND d.ursprung = 'patient_portal')
                OR (d.visibility = 'patient_visible'
                    AND {}
                    AND EXISTS (
                        SELECT 1 FROM document_shares ds
                        WHERE ds.document_id = d.id
                          AND ds.shared_with_user_id = $2
                          AND ds.revoked_at IS NULL
                    )))"#,
        crate::routes::me::PORTAL_CURRENT_DOCUMENT_SQL
    )
}

pub(super) const PORTAL_EXPORT_FIELDS: [(&str, &[&str]); 15] = [
    (
        "consent_choice_history",
        &[
            "id",
            "chosen_at",
            "source",
            "source_label",
            "access_kind",
            "chosen_by_name",
            "recorded_how",
            "recorded_how_label",
            "options",
            "channels",
            "trusted_persons",
            "changes",
            "signed",
        ],
    ),
    (
        "patient",
        &[
            "id",
            "patient_id",
            "first_name",
            "last_name",
            "birth_date",
            "gender",
            "email",
            "phone_primary",
            "phone_secondary",
            "nationality",
            "citizenships",
            "residence_country",
            "address_supplement",
            "address_street",
            "address_zip",
            "address_city",
            "address_country",
            "languages",
            "insurance_type",
            "insurance_provider",
            "insurance_number",
            "is_active",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "appointments",
        &[
            "id",
            "title",
            "date",
            "time_start",
            "time_end",
            "end_date",
            "type",
            "status",
            "location",
        ],
    ),
    (
        "cases",
        &["id", "case_id", "status", "hauptanfragegrund", "created_at"],
    ),
    (
        "orders",
        &["id", "order_number", "phase", "status", "created_at"],
    ),
    ("assignments", &["user_name", "role", "assigned_at"]),
    (
        "consents",
        &[
            "id",
            "consent_type",
            "granted",
            "granted_at",
            "expires_at",
            "revoked_at",
            "managed_by_name",
            "created_at",
        ],
    ),
    (
        "documents",
        &[
            "id",
            "order_id",
            "appointment_id",
            "auto_name",
            "original_filename",
            "art",
            "category",
            "status",
            "visibility",
            "is_medical",
            "mime_type",
            "file_size",
            "klinik",
            "ursprung",
            "version_number",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "invoices",
        &[
            "id",
            "quote_id",
            "order_id",
            "invoice_number",
            "invoice_type",
            "status",
            "issued_at",
            "due_date",
            "total_net",
            "total_vat",
            "total_gross",
            "paid_amount",
            "paid_at",
            "line_items",
            "notes",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "invoice_dunning_events",
        &[
            "id",
            "invoice_id",
            "level",
            "due_date_snapshot",
            "balance_due",
            "sent_at",
            "created_at",
        ],
    ),
    (
        "quotes",
        &[
            "id",
            "order_id",
            "quote_number",
            "status",
            "valid_until",
            "total_net",
            "total_vat",
            "total_gross",
            "paid_amount",
            "paid_at",
            "line_items",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "messages",
        &[
            "id",
            "from_user",
            "from_user_name",
            "from_user_role",
            "to_user",
            "to_user_name",
            "to_user_role",
            "message",
            "is_read",
            "read_at",
            "created_at",
            "attachment_filename",
            "attachment_mime",
            "attachment_size",
            "redacted_at",
            "redaction_reason",
        ],
    ),
    (
        "recommendations",
        &[
            "id",
            "title",
            "description",
            "recommendation_type",
            "due_at",
            "priority",
            "status",
            "recommended_on",
            "valid_from",
            "valid_to",
            "patient_decision",
            "decision_note",
            "decided_at",
            "created_at",
        ],
    ),
    (
        "feedback",
        &[
            "id",
            "appointment_id",
            "source",
            "status",
            "overall_score",
            "patient_manager_score",
            "interpreter_score",
            "concierge_score",
            "treatment_score",
            "doctor_score",
            "organization_score",
            "service_score",
            "infrastructure_score",
            "price_value_score",
            "treatment_success",
            "complication_reported",
            "nps_score",
            "comments",
            "improvement_notes",
            "submitted_at",
            "reviewed_at",
        ],
    ),
    (
        "video_calls",
        &[
            "created_at",
            "staff_joined_at",
            "ended_at",
            "end_reason",
            "participants",
            "recordings",
        ],
    ),
];

pub(super) fn narrow_export_for_patient(export: &Value) -> Value {
    let keep = |row: &Value, fields: &[&str]| -> Value {
        Value::Object(
            fields
                .iter()
                .filter_map(|field| Some(((*field).to_string(), row.get(*field)?.clone())))
                .collect(),
        )
    };
    let mut narrowed = serde_json::Map::new();
    for key in ["export_type", "exported_at", "exported_by"] {
        if let Some(value) = export.get(key) {
            narrowed.insert(key.to_string(), value.clone());
        }
    }
    for (section, fields) in PORTAL_EXPORT_FIELDS {
        let Some(value) = export.get(section) else {
            continue;
        };
        let value = match value.as_array() {
            Some(rows) => Value::Array(rows.iter().map(|row| keep(row, fields)).collect()),
            None => keep(value, fields),
        };
        narrowed.insert(section.to_string(), value);
    }
    Value::Object(narrowed)
}

pub(super) const OTHER_PERSON_DOCUMENT_NOTE: &str =
    "Dokument einer anderen Person – nicht enthalten / документ третьего лица — не включён";

pub(super) fn other_person_document_entry(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "art": row.try_get::<String, _>("art").unwrap_or_default(),
        "created_at": row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .map(|value| value.to_rfc3339())
            .unwrap_or_default(),
        "other_person": true,
        "not_included": OTHER_PERSON_DOCUMENT_NOTE,
    })
}

pub(super) fn with_internal_note(
    mut item: Value,
    row: &sqlx::postgres::PgRow,
    audience: PatientExportAudience,
) -> Value {
    if audience.includes_internal_notes() {
        if let Some(object) = item.as_object_mut() {
            object.insert(
                "internal_note".to_string(),
                json!(
                    row.try_get::<Option<String>, _>("internal_note")
                        .unwrap_or_default()
                ),
            );
        }
    } else {
        crate::routes::invoices::redact_row_for_patient_export(&mut item, row);
    }
    item
}
