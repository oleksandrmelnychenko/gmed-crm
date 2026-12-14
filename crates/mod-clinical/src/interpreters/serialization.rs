use super::*;

pub(super) fn interpreter_profile_row_json(row: sqlx::postgres::PgRow) -> Value {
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

pub(super) fn standalone_interpreter_profile_row_json(row: sqlx::postgres::PgRow) -> Value {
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

pub(super) fn sort_interpreter_profile_payloads(items: &mut [Value]) {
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

pub(super) fn normalize_standalone_profile_defaults(profile: Value) -> Value {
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

pub(super) fn redact_interpreter_self_profile(payload: &mut Value) {
    let Some(profile) = payload.get_mut("profile").and_then(Value::as_object_mut) else {
        return;
    };

    profile.remove("finance");
    profile.remove("internalNotes");
    profile.remove("retentionDeleteAt");
    profile.remove("erasureRequestStatus");
}

pub(super) async fn load_interpreter_profile_payload(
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
