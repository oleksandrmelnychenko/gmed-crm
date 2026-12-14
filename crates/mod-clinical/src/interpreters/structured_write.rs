use super::*;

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
pub(super) async fn save_structured_interpreter_profile<D: InterpretersDeps>(
    deps: &D,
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
    let citizenships =
        profile_citizenships(deps, profile.get("citizenships").unwrap_or(&Value::Null))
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

pub(super) fn value_from_object<'a>(object: &'a Value, key: &str) -> Option<&'a Value> {
    object.as_object().and_then(|map| map.get(key))
}

pub(super) fn merge_profile_payload(existing: Value, incoming: Value) -> Value {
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

fn profile_citizenships<D: InterpretersDeps>(
    deps: &D,
    value: &Value,
) -> Result<Vec<String>, &'static str> {
    let invalid = deps.invalid_citizenship_message();
    let codes = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or(invalid)?,
        _ => return Err(invalid),
    };
    deps.normalize_citizenships(&codes)
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_profile_payload<D: InterpretersDeps>(
    deps: &D,
    body: Value,
) -> Result<Value, axum::response::Response> {
    let mut profile = body.get("profile").cloned().unwrap_or(body);
    if !profile.is_object() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Profile payload must be a JSON object",
        ));
    }
    if let Some(value) = profile.get("citizenships") {
        let codes = profile_citizenships(deps, value)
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
