use super::*;

#[derive(Deserialize)]
pub(super) struct CreatePatientCardEntryRequest {
    pub(super) entry_date: String,
    pub(super) category: String,
    pub(super) source: Option<String>,
    pub(super) content: String,
}

#[derive(Deserialize)]
pub(super) struct CreatePatientMedicalOrderRequest {
    pub(super) order_date: String,
    pub(super) order_type: String,
    pub(super) title: String,
    pub(super) instructions: String,
    pub(super) due_date: Option<String>,
    pub(super) source: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdatePatientMedicalOrderRequest {
    pub(super) order_date: Option<String>,
    pub(super) order_type: Option<String>,
    pub(super) title: Option<String>,
    pub(super) instructions: Option<String>,
    pub(super) status: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) source: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreatePatientRiskScoreRequest {
    pub(super) computed_at: String,
    pub(super) score_type: String,
    pub(super) score_value: f64,
    pub(super) scale_max: Option<f64>,
    pub(super) interpretation: Option<String>,
    pub(super) source: Option<String>,
    pub(super) inputs: Option<Value>,
}

pub(super) const PATIENT_CARD_ENTRY_CATEGORIES: &[&str] = &[
    "medical_update",
    "patient_report",
    "provider_report",
    "treatment_note",
    "followup_note",
    "warning",
    "other",
];

pub(super) const PATIENT_MEDICAL_ORDER_TYPES: &[&str] = &[
    "physiotherapy",
    "diet",
    "lab_recheck",
    "imaging",
    "medication_followup",
    "procedure",
    "other",
];

pub(super) const PATIENT_MEDICAL_ORDER_STATUSES: &[&str] = &["active", "completed", "cancelled"];

pub(super) const PATIENT_RISK_SCORE_TYPES: &[&str] = &[
    "cha2ds2_vasc",
    "has_bled",
    "framingham",
    "fall_risk",
    "frailty",
    "nutrition_risk",
    "other",
];

pub(super) async fn list_patient_card_entries(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(CLINICAL_SECTION_READ_ROLES)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT e.id,
                  e.entry_date,
                  e.category,
                  e.source,
                  e.content,
                  e.author_id,
                  e.created_at,
                  e.updated_at,
                  u.name AS author_name
           FROM patient_card_entries e
           LEFT JOIN users u ON u.id = e.author_id
           WHERE e.patient_id = $1
           ORDER BY e.entry_date DESC, e.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient card entries");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient card entries",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "entry_date": row.get::<chrono::DateTime<chrono::Utc>, _>("entry_date").to_rfc3339(),
                "category": row.get::<String, _>("category"),
                "source": row.get::<Option<String>, _>("source"),
                "content": row.get::<String, _>("content"),
                "author_id": row.get::<Uuid, _>("author_id"),
                "author_name": row.get::<Option<String>, _>("author_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
                "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();

    let count = items.len();

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

pub(super) async fn create_patient_card_entry(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<CreatePatientCardEntryRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let entry_date = match parse_vital_measurement_timestamp(&body.entry_date) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let category = body.category.trim().to_lowercase();
    if !PATIENT_CARD_ENTRY_CATEGORIES.contains(&category.as_str()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient card entry category",
        );
    }
    let source = match normalize_optional_text(body.source, "source", 120) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let content = body.content.trim();
    if content.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "content required");
    }
    if content.len() > 4000 {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "content too long");
    }

    let row = match sqlx::query(
        r#"INSERT INTO patient_card_entries (
                patient_id, entry_date, category, source, content, author_id
           ) VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(entry_date)
    .bind(category.as_str())
    .bind(source.clone())
    .bind(content)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to create patient card entry");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient card entry",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "create_patient_card_entry",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "entry_id": row.get::<Uuid, _>("id"),
            "entry_date": entry_date.to_rfc3339(),
            "category": category,
            "source": source,
        }),
    ));

    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

pub(super) async fn list_patient_medical_orders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(CLINICAL_SECTION_READ_ROLES)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT mo.id,
                  mo.order_date,
                  mo.order_type,
                  mo.title,
                  mo.instructions,
                  mo.status,
                  mo.due_date,
                  mo.source,
                  mo.ordered_by,
                  mo.created_at,
                  mo.updated_at,
                  u.name AS ordered_by_name
           FROM patient_medical_orders mo
           LEFT JOIN users u ON u.id = mo.ordered_by
           WHERE mo.patient_id = $1
           ORDER BY mo.order_date DESC, mo.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient medical orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient medical orders",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "order_date": row.get::<chrono::DateTime<chrono::Utc>, _>("order_date").to_rfc3339(),
                "order_type": row.get::<String, _>("order_type"),
                "title": row.get::<String, _>("title"),
                "instructions": row.get::<String, _>("instructions"),
                "status": row.get::<String, _>("status"),
                "due_date": row.get::<Option<chrono::NaiveDate>, _>("due_date").map(|value| value.to_string()),
                "source": row.get::<Option<String>, _>("source"),
                "ordered_by": row.get::<Uuid, _>("ordered_by"),
                "ordered_by_name": row.get::<Option<String>, _>("ordered_by_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
                "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();

    let count = items.len();

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

pub(super) async fn create_patient_medical_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<CreatePatientMedicalOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let order_date = match parse_vital_measurement_timestamp(&body.order_date) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let order_type = match validate_patient_medical_order_type(&body.order_type) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let title = match normalize_required_text(&body.title, "title", 160) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let instructions = match normalize_required_text(&body.instructions, "instructions", 4000) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let due_date = match parse_optional_naive_date(body.due_date, "due_date") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let source = match normalize_optional_text(body.source, "source", 120) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_medical_orders (
                patient_id, order_date, order_type, title, instructions,
                status, due_date, source, ordered_by
           ) VALUES ($1, $2, $3, $4, $5, 'active', $6, $7, $8)
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(order_date)
    .bind(order_type.as_str())
    .bind(title.as_str())
    .bind(instructions.as_str())
    .bind(due_date)
    .bind(source.clone())
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to create patient medical order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient medical order",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "create_patient_medical_order",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "order_id": row.get::<Uuid, _>("id"),
            "order_date": order_date.to_rfc3339(),
            "order_type": order_type,
            "status": "active",
            "due_date": due_date.map(|value| value.to_string()),
            "source": source,
        }),
    ));

    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

pub(super) async fn update_patient_medical_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, medical_order_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdatePatientMedicalOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let current = match sqlx::query(
        r#"SELECT order_date, order_type, title, instructions, status, due_date, source
           FROM patient_medical_orders
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(medical_order_id)
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Medical order not found"),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, order_id = %medical_order_id, "Failed to load patient medical order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient medical order",
            );
        }
    };

    let order_date = match body.order_date {
        Some(value) => match parse_vital_measurement_timestamp(&value) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<chrono::DateTime<chrono::Utc>, _>("order_date"),
    };

    let order_type = match body.order_type {
        Some(value) => match validate_patient_medical_order_type(&value) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("order_type"),
    };

    let title = match body.title {
        Some(value) => match normalize_required_text(&value, "title", 160) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("title"),
    };

    let instructions = match body.instructions {
        Some(value) => match normalize_required_text(&value, "instructions", 4000) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("instructions"),
    };

    let status = match body.status {
        Some(value) => match validate_patient_medical_order_status(&value) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("status"),
    };

    let due_date = match parse_optional_patch_naive_date(body.due_date, "due_date") {
        Ok(Some(value)) => value,
        Ok(None) => current.get::<Option<chrono::NaiveDate>, _>("due_date"),
        Err(response) => return response,
    };

    let source = if body.source.is_some() {
        match normalize_optional_text(body.source, "source", 120) {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        current.get::<Option<String>, _>("source")
    };

    match sqlx::query(
        r#"UPDATE patient_medical_orders
           SET order_date = $3,
               order_type = $4,
               title = $5,
               instructions = $6,
               status = $7,
               due_date = $8,
               source = $9
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(medical_order_id)
    .bind(patient_uuid)
    .bind(order_date)
    .bind(order_type.as_str())
    .bind(title.as_str())
    .bind(instructions.as_str())
    .bind(status.as_str())
    .bind(due_date)
    .bind(source.clone())
    .execute(&state.db)
    .await
    {
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, order_id = %medical_order_id, "Failed to update patient medical order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient medical order",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "update_patient_medical_order",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "order_id": medical_order_id,
            "order_date": order_date.to_rfc3339(),
            "order_type": order_type,
            "status": status,
            "due_date": due_date.map(|value| value.to_string()),
            "source": source,
        }),
    ));

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn list_patient_risk_scores(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(CLINICAL_SECTION_READ_ROLES)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT rs.id,
                  rs.computed_at,
                  rs.score_type,
                  rs.score_value,
                  rs.scale_max,
                  rs.interpretation,
                  rs.source,
                  rs.inputs,
                  rs.recorded_by,
                  rs.created_at,
                  u.name AS recorded_by_name
           FROM patient_risk_scores rs
           LEFT JOIN users u ON u.id = rs.recorded_by
           WHERE rs.patient_id = $1
           ORDER BY rs.computed_at DESC, rs.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient risk scores");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient risk scores",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "computed_at": row.get::<chrono::DateTime<chrono::Utc>, _>("computed_at").to_rfc3339(),
                "score_type": row.get::<String, _>("score_type"),
                "score_value": row.get::<f64, _>("score_value"),
                "scale_max": row.get::<Option<f64>, _>("scale_max"),
                "interpretation": row.get::<Option<String>, _>("interpretation"),
                "source": row.get::<Option<String>, _>("source"),
                "inputs": row.get::<Option<SqlxJson<Value>>, _>("inputs").map(|value| value.0),
                "recorded_by": row.get::<Uuid, _>("recorded_by"),
                "recorded_by_name": row.get::<Option<String>, _>("recorded_by_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();

    let count = items.len();

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

pub(super) struct ValidatedPatientRiskScore {
    pub(super) computed_at: chrono::DateTime<chrono::Utc>,
    pub(super) score_type: String,
    pub(super) score_value: f64,
    pub(super) scale_max: Option<f64>,
    pub(super) interpretation: Option<String>,
    pub(super) source: Option<String>,
    pub(super) inputs: Option<Value>,
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_patient_risk_score_request(
    body: CreatePatientRiskScoreRequest,
) -> Result<ValidatedPatientRiskScore, axum::response::Response> {
    let computed_at = parse_vital_measurement_timestamp(&body.computed_at)?;
    let score_type = validate_patient_risk_score_type(&body.score_type)?;
    let score_value = validate_nonnegative_float("score_value", body.score_value)?;
    let scale_max = validate_optional_positive_float("scale_max", body.scale_max)?;
    if let Some(max) = scale_max
        && score_value > max
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "score_value cannot exceed scale_max",
        ));
    }

    Ok(ValidatedPatientRiskScore {
        computed_at,
        score_type,
        score_value,
        scale_max,
        interpretation: normalize_optional_text(body.interpretation, "interpretation", 500)?,
        source: normalize_optional_text(body.source, "source", 120)?,
        inputs: normalize_optional_json_object(body.inputs, "inputs")?,
    })
}

pub(super) async fn create_patient_risk_score(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<CreatePatientRiskScoreRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let ValidatedPatientRiskScore {
        computed_at,
        score_type,
        score_value,
        scale_max,
        interpretation,
        source,
        inputs,
    } = match validate_patient_risk_score_request(body) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_risk_scores (
                patient_id, computed_at, score_type, score_value, scale_max,
                interpretation, source, inputs, recorded_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(computed_at)
    .bind(score_type.as_str())
    .bind(score_value)
    .bind(scale_max)
    .bind(interpretation.clone())
    .bind(source.clone())
    .bind(inputs.as_ref().map(|value| SqlxJson(value.clone())))
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to create patient risk score");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient risk score",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "record_patient_risk_score",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "risk_score_id": row.get::<Uuid, _>("id"),
            "computed_at": computed_at.to_rfc3339(),
            "score_type": score_type,
            "score_value": score_value,
            "scale_max": scale_max,
            "source": source,
            "has_inputs": inputs.is_some(),
        }),
    ));

    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

pub(super) async fn update_patient_risk_score(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, risk_score_uuid)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreatePatientRiskScoreRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let ValidatedPatientRiskScore {
        computed_at,
        score_type,
        score_value,
        scale_max,
        interpretation,
        source,
        inputs,
    } = match validate_patient_risk_score_request(body) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let updated = match sqlx::query(
        r#"UPDATE patient_risk_scores
           SET computed_at = $1,
               score_type = $2,
               score_value = $3,
               scale_max = $4,
               interpretation = $5,
               source = $6,
               inputs = $7
           WHERE id = $8 AND patient_id = $9"#,
    )
    .bind(computed_at)
    .bind(score_type.as_str())
    .bind(score_value)
    .bind(scale_max)
    .bind(interpretation.clone())
    .bind(source.clone())
    .bind(inputs.as_ref().map(|value| SqlxJson(value.clone())))
    .bind(risk_score_uuid)
    .bind(patient_uuid)
    .execute(&state.db)
    .await
    {
        Ok(result) => result,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, risk_score_id = %risk_score_uuid, "Failed to update patient risk score");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient risk score",
            );
        }
    };

    if updated.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Risk score not found");
    }

    state.audit_sender.try_send(audit::domain_event(
        "update_patient_risk_score",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "risk_score_id": risk_score_uuid,
            "computed_at": computed_at.to_rfc3339(),
            "score_type": score_type,
            "score_value": score_value,
            "scale_max": scale_max,
            "source": source,
            "has_inputs": inputs.is_some(),
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({
            "section": "risk_scores",
            "action": "update",
            "risk_score_id": risk_score_uuid,
        }),
    )
    .await;

    Json(json!({
        "id": risk_score_uuid,
        "ok": true,
    }))
    .into_response()
}

pub(super) async fn delete_patient_risk_score(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, risk_score_uuid)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let deleted = match sqlx::query(
        r#"DELETE FROM patient_risk_scores
           WHERE id = $1 AND patient_id = $2
           RETURNING computed_at, score_type, score_value"#,
    )
    .bind(risk_score_uuid)
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, risk_score_id = %risk_score_uuid, "Failed to delete patient risk score");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete patient risk score",
            );
        }
    };

    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Risk score not found");
    };

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_risk_score",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "risk_score_id": risk_score_uuid,
            "computed_at": deleted
                .get::<chrono::DateTime<chrono::Utc>, _>("computed_at")
                .to_rfc3339(),
            "score_type": deleted.get::<String, _>("score_type"),
            "score_value": deleted.get::<f64, _>("score_value"),
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({
            "section": "risk_scores",
            "action": "delete",
            "risk_score_id": risk_score_uuid,
        }),
    )
    .await;

    Json(json!({
        "id": risk_score_uuid,
        "ok": true,
    }))
    .into_response()
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_patient_medical_order_type(
    value: &str,
) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();
    if !PATIENT_MEDICAL_ORDER_TYPES.contains(&normalized.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient medical order type",
        ));
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_patient_medical_order_status(
    value: &str,
) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();
    if !PATIENT_MEDICAL_ORDER_STATUSES.contains(&normalized.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient medical order status",
        ));
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_patient_risk_score_type(
    value: &str,
) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();
    if !PATIENT_RISK_SCORE_TYPES.contains(&normalized.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient risk score type",
        ));
    }
    Ok(normalized)
}
