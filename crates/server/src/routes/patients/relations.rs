use super::*;

#[derive(Deserialize)]
pub(super) struct UpsertRelationRequest {
    pub(super) related_patient_id: Option<Uuid>,
    pub(super) related_name: String,
    pub(super) relation_type: String,
    pub(super) is_emergency_contact: Option<bool>,
    pub(super) phone: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) email: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) address_street: Option<String>,
    pub(super) address_zip: Option<String>,
    pub(super) address_city: Option<String>,
    pub(super) address_country: Option<String>,
    pub(super) is_default_payer: Option<bool>,
    pub(super) is_organisation: Option<bool>,
    pub(super) birth_date: Option<String>,
    pub(super) citizenships: Option<Vec<String>>,
}

pub(super) struct RelationIdentityFields {
    pub(super) birth_date: Option<Option<chrono::NaiveDate>>,
    pub(super) citizenships: Option<Vec<String>>,
}

impl RelationIdentityFields {
    pub(super) fn from_request(body: &UpsertRelationRequest) -> Result<Self, &'static str> {
        let birth_date = match body.birth_date.as_deref().map(str::trim) {
            None => None,
            Some("") => Some(None),
            Some(value) => {
                let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .map_err(|_| "Invalid relation birth_date format (YYYY-MM-DD)")?;
                if date > crate::app_time::today() {
                    return Err("Relation birth date lies in the future");
                }
                Some(Some(date))
            }
        };
        let citizenships = body
            .citizenships
            .as_deref()
            .map(crate::services::citizenships::normalize_citizenships)
            .transpose()?;
        Ok(Self {
            birth_date,
            citizenships,
        })
    }
}

pub(super) fn validate_relation_payload_fields(
    body: &UpsertRelationRequest,
) -> Result<(), &'static str> {
    if body.related_name.trim().is_empty() || body.related_name.trim().len() > 200 {
        return Err("Related name required (max 200)");
    }

    match body.relation_type.trim() {
        "spouse" | "wife" | "husband" | "parent" | "mother" | "father" | "child" | "sibling"
        | "relative" | "guardian" | "ward" | "caregiver" | "friend" | "other" => {}
        _ => return Err("Invalid relation type"),
    }

    if body
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some_and(|email| !crate::routes::invoices::payer::is_plausible_email(email))
    {
        return Err("Invalid relation e-mail address");
    }
    if [
        &body.address_supplement,
        &body.address_street,
        &body.address_zip,
        &body.address_city,
        &body.address_country,
    ]
    .into_iter()
    .flatten()
    .any(|value| value.trim().chars().count() > 200)
    {
        return Err("Relation address field is too long (max 200)");
    }
    RelationIdentityFields::from_request(body)?;

    Ok(())
}

pub(super) async fn list_relations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::PatientsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let linked_patient_view_rules = load_patient_view_rule_scope(&state, &auth).await?;
    let linked_patient_requires_assignment = access::requires_patient_assignment(auth.role);
    let linked_patient_baseline_ids = if linked_patient_requires_assignment {
        let mut patient_ids =
            access::load_active_patient_assignment_set(&state.db, auth.user_id)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, user_id = %auth.user_id, "Failed to load linked patient access scope");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate patient access",
                    )
                })?;
        if auth.role == Role::Concierge {
            patient_ids.extend(
                access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                    .await
                    .map_err(|error| {
                        tracing::error!(error = %error, user_id = %auth.user_id, "Failed to load linked Concierge patient scope");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to validate patient access",
                        )
                    })?,
            );
        }
        patient_ids
    } else {
        HashSet::new()
    };

    let rows = sqlx::query(
        r#"SELECT pr.id, pr.patient_id, pr.related_patient_id, pr.related_name, pr.relation_type,
                  pr.is_emergency_contact, pr.phone, pr.notes, pr.created_at,
                  pr.email, pr.address_supplement, pr.address_street, pr.address_zip, pr.address_city,
                  pr.address_country, pr.is_default_payer, pr.is_organisation,
                  pr.birth_date, pr.citizenships,
                  rp.patient_id AS related_patient_pid,
                  rp.first_name AS related_first_name,
                  rp.last_name AS related_last_name
           FROM patient_relations pr
           LEFT JOIN patients rp ON rp.id = pr.related_patient_id
           WHERE pr.patient_id = $1
           ORDER BY pr.is_emergency_contact DESC, pr.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient relations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient relations",
        )
    })?;

    let candidates = relation_link_candidates(&state.db, patient_uuid)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to find relation link candidates");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list patient relations",
            )
        })?;
    let patient_visible = |patient_id: Uuid| {
        let baseline_allows = !linked_patient_requires_assignment
            || linked_patient_baseline_ids.contains(&patient_id);
        linked_patient_view_rules
            .decision(patient_id)
            .unwrap_or(baseline_allows)
    };

    let contact_only = relation_reader_gets_contact_only(auth.role);
    let items = rows
        .into_iter()
        .map(|row| {
            let relation_id = row.try_get::<Uuid, _>("id").ok();
            let linked_patient_visible = row
                .try_get::<Option<Uuid>, _>("related_patient_id")
                .unwrap_or_default()
                .map(patient_visible)
                .unwrap_or(true);
            let mut item = build_relation_json(row, linked_patient_visible);
            if contact_only {
                return relation_contact_only_json(&item);
            }
            if let Some(candidate) = relation_id
                .and_then(|id| candidates.get(&id))
                .filter(|candidate| patient_visible(candidate.patient_id))
            {
                item["link_suggestion"] = json!({
                    "patient_id": candidate.patient_id,
                    "patient_pid": candidate.pid,
                    "name": candidate.name,
                });
            }
            item
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

pub(super) fn relation_reader_gets_contact_only(role: Role) -> bool {
    matches!(
        role,
        Role::Interpreter | Role::TeamleadInterpreter | Role::Concierge
    )
}

pub(super) const RELATION_CONTACT_ONLY_FIELDS: [&str; 8] = [
    "id",
    "patient_id",
    "related_name",
    "related_display_name",
    "relation_type",
    "is_emergency_contact",
    "phone",
    "created_at",
];

pub(super) fn relation_contact_only_json(item: &Value) -> Value {
    Value::Object(
        RELATION_CONTACT_ONLY_FIELDS
            .iter()
            .filter_map(|field| Some(((*field).to_string(), item.get(*field)?.clone())))
            .collect(),
    )
}

pub(super) fn relation_opt_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

pub(super) struct RelationBillingFields {
    pub(super) email: (bool, Option<String>),
    pub(super) address_supplement: (bool, Option<String>),
    pub(super) street: (bool, Option<String>),
    pub(super) zip: (bool, Option<String>),
    pub(super) city: (bool, Option<String>),
    pub(super) country: (bool, Option<String>),
}

impl RelationBillingFields {
    pub(super) fn from_request(body: &UpsertRelationRequest) -> Self {
        let field = |value: &Option<String>| (value.is_some(), relation_opt_text(value.as_deref()));
        Self {
            email: (
                body.email.is_some(),
                relation_opt_text(body.email.as_deref()).map(|email| email.to_lowercase()),
            ),
            address_supplement: field(&body.address_supplement),
            street: field(&body.address_street),
            zip: field(&body.address_zip),
            city: field(&body.address_city),
            country: field(&body.address_country),
        }
    }
}

pub(super) const RELATION_RETURNING: &str = r#"id, patient_id, related_patient_id, related_name, relation_type,
                          is_emergency_contact, phone, notes, created_at, email,
                          address_supplement, address_street, address_zip, address_city,
                          address_country, is_default_payer, is_organisation, birth_date, citizenships"#;

pub(super) const RELATION_SELECT_FROM_UPSERTED: &str = r#"SELECT u.id, u.patient_id, u.related_patient_id, u.related_name, u.relation_type,
                  u.is_emergency_contact, u.phone, u.notes, u.created_at,
                  u.email, u.address_supplement, u.address_street, u.address_zip, u.address_city,
                  u.address_country, u.is_default_payer, u.is_organisation,
                  u.birth_date, u.citizenships,
                  rp.patient_id AS related_patient_pid,
                  rp.first_name AS related_first_name,
                  rp.last_name AS related_last_name
           FROM upserted u
           LEFT JOIN patients rp ON rp.id = u.related_patient_id"#;

pub(super) fn relation_write_failed(error: sqlx::Error, context: &str) -> axum::response::Response {
    tracing::error!(%error, "{context}");
    err(StatusCode::INTERNAL_SERVER_ERROR, context)
}

pub(super) async fn clear_other_default_payers(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    keep_relation_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE patient_relations SET is_default_payer = false
           WHERE patient_id = $1 AND is_default_payer
             AND ($2::uuid IS NULL OR id <> $2)"#,
    )
    .bind(patient_id)
    .bind(keep_relation_id)
    .execute(conn)
    .await
    .map(|_| ())
}

pub(super) async fn relation_released_invoice_count(
    conn: &mut sqlx::PgConnection,
    relation_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(
        r#"SELECT COUNT(*) FROM invoices
           WHERE payer_patient_relation_id = $1 AND released_at IS NOT NULL"#,
    )
    .bind(relation_id)
    .fetch_one(conn)
    .await
}

pub(super) fn relation_in_use_response(count: i64) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "relation_used_by_released_invoice",
            "message": "Released invoices are addressed to this relative; it cannot be deleted or linked to another person",
            "released_invoice_count": count,
        })),
    )
        .into_response()
}

pub(super) fn reverse_relation_type(forward: &str, gender: Option<&str>) -> Option<&'static str> {
    match forward {
        "parent" | "mother" | "father" => Some("child"),
        "child" => Some("parent"),
        "guardian" => Some("ward"),
        "ward" => Some("guardian"),
        "spouse" => Some("spouse"),
        "wife" | "husband" => Some(match gender {
            Some("male") => "husband",
            Some("female") => "wife",
            _ => "spouse",
        }),
        "sibling" => Some("sibling"),
        "relative" => Some("relative"),
        "friend" => Some("friend"),
        _ => None,
    }
}

pub(super) fn reverse_relation_family(forward: &str) -> &'static [&'static str] {
    match forward {
        "parent" | "mother" | "father" => &["child"],
        "child" => &["parent", "mother", "father"],
        "guardian" => &["ward"],
        "ward" => &["guardian"],
        "spouse" | "wife" | "husband" => &["spouse", "wife", "husband"],
        "sibling" => &["sibling"],
        "relative" => &["relative"],
        "friend" => &["friend"],
        _ => &[],
    }
}

pub(super) const PROTECTED_REVERSE_RELATION_TYPES: [&str; 4] =
    ["parent", "mother", "father", "guardian"];

#[allow(clippy::too_many_arguments)]
pub(super) async fn sync_reverse_relation_in_tx(
    state: &AppState,
    auth: &AuthUser,
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    patient_id: Uuid,
    relation_id: Uuid,
    before: Option<(Uuid, &str)>,
    after: Option<(Uuid, &str)>,
    failed: &'static str,
) -> Result<(), axum::response::Response> {
    let failure = |error: sqlx::Error| relation_write_failed(error, failed);
    let same_record = matches!((before, after), (Some((b0, _)), Some((b1, _))) if b0 == b1);
    if same_record && before.map(|(_, t)| t) == after.map(|(_, t)| t) {
        return Ok(());
    }
    let new_type_has_reverse = after.is_some_and(|(_, t)| reverse_relation_type(t, None).is_some());
    let protected: Vec<String> = PROTECTED_REVERSE_RELATION_TYPES
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    if let Some((old_related, old_type)) = before
        && (!same_record || !new_type_has_reverse)
        && old_related != patient_id
        && has_patient_use_access(state, auth, old_related).await?
    {
        let family: Vec<String> = reverse_relation_family(old_type)
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            r#"SELECT id, relation_type FROM patient_relations
               WHERE patient_id = $1 AND related_patient_id = $2 AND relation_type = ANY($3)
                 AND relation_type <> ALL($4)
                 AND NULLIF(btrim(COALESCE(phone, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(email, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(notes, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_street, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_supplement, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_zip, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_city, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_country, '')), '') IS NULL
                 AND NOT is_emergency_contact
                 AND NOT is_default_payer
                 AND birth_date IS NULL
                 AND COALESCE(cardinality(citizenships), 0) = 0
               FOR UPDATE"#,
        )
        .bind(old_related)
        .bind(patient_id)
        .bind(&family)
        .bind(&protected)
        .fetch_all(&mut **tx)
        .await
        .map_err(failure)?;
        for (reverse_id, reverse_type) in rows {
            let count = relation_released_invoice_count(tx, reverse_id)
                .await
                .map_err(failure)?;
            if count > 0 {
                return Err(relation_in_use_response(count));
            }
            sqlx::query("DELETE FROM patient_relations WHERE id = $1")
                .bind(reverse_id)
                .execute(&mut **tx)
                .await
                .map_err(failure)?;
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "delete_reverse_patient_relation",
                    Some(actor),
                    "patient",
                    Some(old_related),
                    json!({
                        "relation_id": reverse_id,
                        "reverse_of_relation_id": relation_id,
                        "related_patient_id": patient_id,
                        "relation_type": reverse_type,
                    }),
                ),
            )
            .await
            .map_err(failure)?;
        }
    }
    let Some((related, new_type)) = after else {
        return Ok(());
    };
    if related == patient_id || !has_patient_use_access(state, auth, related).await? {
        return Ok(());
    }
    let own: Option<(Option<String>, String)> = sqlx::query_as(
        r#"SELECT gender,
                  COALESCE(NULLIF(btrim(concat_ws(' ', NULLIF(btrim(first_name), ''),
                                                  NULLIF(btrim(last_name), ''))), ''),
                           patient_id, '')
           FROM patients WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failure)?;
    let Some((gender, own_name)) = own else {
        return Ok(());
    };
    let Some(reverse_type) = reverse_relation_type(new_type, gender.as_deref()) else {
        return Ok(());
    };
    let family_of = if same_record {
        before.map(|(_, t)| t).unwrap_or(new_type)
    } else {
        new_type
    };
    let family: Vec<String> = reverse_relation_family(family_of)
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    let updated: Vec<(Uuid, String)> = sqlx::query_as(
        r#"WITH target AS (
               SELECT id, relation_type FROM patient_relations
               WHERE patient_id = $1 AND related_patient_id = $2
                 AND relation_type = ANY($3) AND relation_type <> $4
                 AND relation_type <> ALL($5)
               FOR UPDATE
           )
           UPDATE patient_relations pr SET relation_type = $4
           FROM target
           WHERE pr.id = target.id
           RETURNING pr.id, target.relation_type"#,
    )
    .bind(related)
    .bind(patient_id)
    .bind(&family)
    .bind(reverse_type)
    .bind(&protected)
    .fetch_all(&mut **tx)
    .await
    .map_err(failure)?;
    for (reverse_id, previous_type) in &updated {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "update_reverse_patient_relation",
                Some(actor),
                "patient",
                Some(related),
                json!({
                    "relation_id": reverse_id,
                    "reverse_of_relation_id": relation_id,
                    "related_patient_id": patient_id,
                    "previous_relation_type": previous_type,
                    "relation_type": reverse_type,
                }),
            ),
        )
        .await
        .map_err(failure)?;
    }
    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_patient_id, related_name, relation_type)
           SELECT $1, $2, $3, $4
           WHERE NOT EXISTS (
               SELECT 1 FROM patient_relations existing
               WHERE existing.patient_id = $1 AND existing.related_patient_id = $2
           )
           RETURNING id"#,
    )
    .bind(related)
    .bind(patient_id)
    .bind(&own_name)
    .bind(reverse_type)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failure)?;
    if let Some(reverse_id) = inserted {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "add_reverse_patient_relation",
                Some(actor),
                "patient",
                Some(related),
                json!({
                    "relation_id": reverse_id,
                    "reverse_of_relation_id": relation_id,
                    "related_patient_id": patient_id,
                    "relation_type": reverse_type,
                }),
            ),
        )
        .await
        .map_err(failure)?;
    }
    Ok(())
}

pub(super) async fn create_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<UpsertRelationRequest>,
) -> Result<(StatusCode, Json<Value>), axum::response::Response> {
    const FAILED: &str = "Failed to create patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;
    validate_relation_request(&body, patient_uuid)?;

    if let Some(related_patient_id) = body.related_patient_id {
        ensure_related_patient_usable(&state, &auth, related_patient_id).await?;
    }

    let phone = relation_opt_text(body.phone.as_deref());
    let notes = relation_opt_text(body.notes.as_deref());
    let billing = RelationBillingFields::from_request(&body);
    let is_default_payer = body.is_default_payer.unwrap_or(false);
    let is_organisation = body
        .is_organisation
        .filter(|_| body.related_patient_id.is_none());
    let identity = RelationIdentityFields::from_request(&body)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
    let birth_date = identity.birth_date.flatten();
    let citizenships = identity.citizenships.unwrap_or_default();

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if is_default_payer {
        clear_other_default_payers(&mut transaction, patient_uuid, None)
            .await
            .map_err(|error| relation_write_failed(error, FAILED))?;
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH upserted AS (
                INSERT INTO patient_relations (
                    patient_id, related_patient_id, related_name, relation_type,
                    is_emergency_contact, phone, notes, email, address_supplement,
                    address_street, address_zip, address_city, address_country, is_default_payer,
                    is_organisation, birth_date, citizenships
                ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
                RETURNING {RELATION_RETURNING}
           )
           {RELATION_SELECT_FROM_UPSERTED}"#
    )))
    .bind(patient_uuid)
    .bind(body.related_patient_id)
    .bind(body.related_name.trim())
    .bind(body.relation_type.trim())
    .bind(body.is_emergency_contact.unwrap_or(false))
    .bind(phone)
    .bind(notes)
    .bind(billing.email.1)
    .bind(billing.address_supplement.1)
    .bind(billing.street.1)
    .bind(billing.zip.1)
    .bind(billing.city.1)
    .bind(billing.country.1)
    .bind(is_default_payer)
    .bind(is_organisation)
    .bind(birth_date)
    .bind(&citizenships)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    let created_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        created_id,
        None,
        body.related_patient_id
            .map(|related| (related, body.relation_type.trim())),
        FAILED,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;

    state.audit_sender.try_send(audit::domain_event(
        "create_patient_relation",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({
            "relation_id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "relation_type": body.relation_type,
            "related_patient_id": body.related_patient_id,
            "is_default_payer": is_default_payer,
            "is_organisation": is_organisation,
            "birth_date_set": birth_date.is_some(),
            "citizenships_count": citizenships.len(),
        }),
    ));

    Ok((StatusCode::CREATED, Json(build_relation_json(row, true))))
}

pub(super) async fn update_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, relation_id)): Path<(Uuid, Uuid)>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, axum::response::Response> {
    const FAILED: &str = "Failed to update patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;
    let link_was_supplied = payload.get("related_patient_id").is_some();
    let mut body: UpsertRelationRequest = serde_json::from_value(payload)
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid patient relation"))?;
    validate_relation_request(&body, patient_uuid)?;

    if let Some(related_patient_id) = body.related_patient_id {
        ensure_related_patient_usable(&state, &auth, related_patient_id).await?;
    }

    let phone = relation_opt_text(body.phone.as_deref());
    let notes = relation_opt_text(body.notes.as_deref());
    let billing = RelationBillingFields::from_request(&body);
    let identity = RelationIdentityFields::from_request(&body)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    let current = sqlx::query(
        r#"SELECT related_patient_id, relation_type, email, address_supplement, address_street,
                  address_zip, address_city, address_country, is_default_payer, is_organisation,
                  birth_date, citizenships
           FROM patient_relations WHERE patient_id = $1 AND id = $2 FOR UPDATE"#,
    )
    .bind(patient_uuid)
    .bind(relation_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient relation not found"))?;
    let current_related = current
        .try_get::<Option<Uuid>, _>("related_patient_id")
        .unwrap_or_default();
    let current_type = current
        .try_get::<String, _>("relation_type")
        .unwrap_or_default();
    if !link_was_supplied {
        body.related_patient_id = current_related;
    }
    let linked_patient_visible = match body.related_patient_id {
        Some(id) if !link_was_supplied => has_patient_use_access(&state, &auth, id).await?,
        _ => true,
    };
    if current_related != body.related_patient_id {
        let count = relation_released_invoice_count(&mut transaction, relation_id)
            .await
            .map_err(|error| relation_write_failed(error, FAILED))?;
        if count > 0 {
            return Err(relation_in_use_response(count));
        }
    }
    let is_default_payer = body.is_default_payer.unwrap_or_else(|| {
        current
            .try_get::<bool, _>("is_default_payer")
            .unwrap_or(false)
    });
    if is_default_payer {
        clear_other_default_payers(&mut transaction, patient_uuid, Some(relation_id))
            .await
            .map_err(|error| relation_write_failed(error, FAILED))?;
    }
    let keep = |(given, value): (bool, Option<String>), column: &str| {
        if given {
            value
        } else {
            current
                .try_get::<Option<String>, _>(column)
                .unwrap_or_default()
        }
    };
    let email = keep(billing.email, "email");
    let address_supplement = keep(billing.address_supplement, "address_supplement");
    let street = keep(billing.street, "address_street");
    let zip = keep(billing.zip, "address_zip");
    let city = keep(billing.city, "address_city");
    let country = keep(billing.country, "address_country");
    let is_organisation = if body.related_patient_id.is_some() {
        None
    } else {
        body.is_organisation.or_else(|| {
            current
                .try_get::<Option<bool>, _>("is_organisation")
                .unwrap_or_default()
        })
    };
    let birth_before = current
        .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
        .unwrap_or_default();
    let citizenships_before = current
        .try_get::<Vec<String>, _>("citizenships")
        .unwrap_or_default();
    let birth_date = identity.birth_date.unwrap_or(birth_before);
    let citizenships = identity
        .citizenships
        .unwrap_or_else(|| citizenships_before.clone());
    let mut identity_changed = Vec::new();
    if birth_date != birth_before {
        identity_changed.push("birth_date");
    }
    let named_logins = logins_named_by_relation_in_tx(&mut transaction, patient_uuid, relation_id)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if citizenships != citizenships_before {
        identity_changed.push("citizenships");
    }

    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH upserted AS (
                UPDATE patient_relations
                SET related_patient_id = $3,
                    related_name = $4,
                    relation_type = $5,
                    is_emergency_contact = $6,
                    phone = $7,
                    notes = $8,
                    email = $9,
                    address_supplement = $18,
                    address_street = $10,
                    address_zip = $11,
                    address_city = $12,
                    address_country = $13,
                    is_default_payer = $14,
                    is_organisation = $15,
                    birth_date = $16,
                    citizenships = $17
                WHERE patient_id = $1
                  AND id = $2
                RETURNING {RELATION_RETURNING}
           )
           {RELATION_SELECT_FROM_UPSERTED}"#
    )))
    .bind(patient_uuid)
    .bind(relation_id)
    .bind(body.related_patient_id)
    .bind(body.related_name.trim())
    .bind(body.relation_type.trim())
    .bind(body.is_emergency_contact.unwrap_or(false))
    .bind(phone)
    .bind(notes)
    .bind(email)
    .bind(street)
    .bind(zip)
    .bind(city)
    .bind(country)
    .bind(is_default_payer)
    .bind(is_organisation)
    .bind(birth_date)
    .bind(&citizenships)
    .bind(address_supplement)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        relation_id,
        current_related.map(|related| (related, current_type.as_str())),
        body.related_patient_id
            .map(|related| (related, body.relation_type.trim())),
        FAILED,
    )
    .await?;
    let access_ended = end_access_of_former_representatives_in_tx(
        &mut transaction,
        patient_uuid,
        &named_logins,
        auth.user_id,
        json!({ "relation_id": relation_id, "change": "relation_updated" }),
    )
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    publish_guardian_access_ended(&state, auth.user_id, patient_uuid, &access_ended).await;

    state.audit_sender.try_send(audit::domain_event(
        "update_patient_relation",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({
            "relation_id": relation_id,
            "relation_type": body.relation_type,
            "related_patient_id": body.related_patient_id,
            "is_default_payer": is_default_payer,
            "is_organisation": is_organisation,
            "identity_changed_fields": identity_changed,
        }),
    ));

    Ok(Json(build_relation_json(row, linked_patient_visible)))
}

pub(super) struct RelationLinkCandidate {
    pub(super) patient_id: Uuid,
    pub(super) pid: Option<String>,
    pub(super) name: String,
}

pub(super) async fn relation_link_candidates(
    db: &sqlx::PgPool,
    patient_id: Uuid,
) -> Result<HashMap<Uuid, RelationLinkCandidate>, sqlx::Error> {
    let rows: Vec<(Uuid, Uuid, Option<String>, String)> = sqlx::query_as(
        r#"SELECT pr.id, p.id, p.patient_id, btrim(concat_ws(' ', p.first_name, p.last_name))
           FROM patient_relations pr
           JOIN patients p
             ON p.birth_date = pr.birth_date
            AND p.id <> pr.patient_id
            AND p.lifecycle_status NOT IN ('deleted', 'prospective')
            AND lower(regexp_replace(btrim(concat_ws(' ', p.first_name, p.last_name)), '\s+', ' ', 'g'))
              = lower(regexp_replace(btrim(pr.related_name), '\s+', ' ', 'g'))
           WHERE pr.patient_id = $1
             AND pr.related_patient_id IS NULL
             AND pr.birth_date IS NOT NULL
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations other
                 WHERE other.patient_id = pr.patient_id AND other.related_patient_id = p.id
             )"#,
    )
    .bind(patient_id)
    .fetch_all(db)
    .await?;
    let mut found: HashMap<Uuid, Vec<RelationLinkCandidate>> = HashMap::new();
    for (relation_id, patient_id, pid, name) in rows {
        found
            .entry(relation_id)
            .or_default()
            .push(RelationLinkCandidate {
                patient_id,
                pid,
                name,
            });
    }
    Ok(found
        .into_iter()
        .filter_map(|(relation_id, mut candidates)| {
            (candidates.len() == 1).then(|| (relation_id, candidates.remove(0)))
        })
        .collect())
}

#[derive(Deserialize)]
pub(super) struct LinkRelationRequest {
    pub(super) related_patient_id: Uuid,
}

pub(super) async fn link_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, relation_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<LinkRelationRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    const FAILED: &str = "Failed to link patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;
    ensure_related_patient_usable(&state, &auth, body.related_patient_id).await?;
    let candidates = relation_link_candidates(&state.db, patient_uuid)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if candidates
        .get(&relation_id)
        .map(|candidate| candidate.patient_id)
        != Some(body.related_patient_id)
    {
        return Err(err(
            StatusCode::CONFLICT,
            "This relation does not name that patient (full name and date of birth)",
        ));
    }

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH upserted AS (
                UPDATE patient_relations
                SET related_patient_id = $3, is_organisation = NULL
                WHERE patient_id = $1 AND id = $2 AND related_patient_id IS NULL
                RETURNING {RELATION_RETURNING}
           )
           {RELATION_SELECT_FROM_UPSERTED}"#
    )))
    .bind(patient_uuid)
    .bind(relation_id)
    .bind(body.related_patient_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?
    .ok_or_else(|| err(StatusCode::CONFLICT, "The relation is linked already"))?;
    audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "link_patient_relation",
            Some(auth.user_id),
            "patient",
            Some(patient_uuid),
            json!({
                "relation_id": relation_id,
                "related_patient_id": body.related_patient_id,
            }),
        ),
    )
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    let linked_type = row
        .try_get::<String, _>("relation_type")
        .unwrap_or_default();
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        relation_id,
        None,
        Some((body.related_patient_id, linked_type.as_str())),
        FAILED,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    Ok(Json(build_relation_json(row, true)))
}

pub(super) async fn delete_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, relation_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, axum::response::Response> {
    const FAILED: &str = "Failed to delete patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    let existing: Option<(Option<Uuid>, String)> = sqlx::query_as(
        "SELECT related_patient_id, relation_type FROM patient_relations
         WHERE patient_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(patient_uuid)
    .bind(relation_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    let Some((deleted_related, deleted_type)) = existing else {
        return Err(err(StatusCode::NOT_FOUND, "Patient relation not found"));
    };
    let count = relation_released_invoice_count(&mut transaction, relation_id)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if count > 0 {
        return Err(relation_in_use_response(count));
    }
    let named_logins = logins_named_by_relation_in_tx(&mut transaction, patient_uuid, relation_id)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    sqlx::query("DELETE FROM patient_relations WHERE patient_id = $1 AND id = $2")
        .bind(patient_uuid)
        .bind(relation_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        relation_id,
        deleted_related.map(|related| (related, deleted_type.as_str())),
        None,
        FAILED,
    )
    .await?;
    let access_ended = end_access_of_former_representatives_in_tx(
        &mut transaction,
        patient_uuid,
        &named_logins,
        auth.user_id,
        json!({ "relation_id": relation_id, "change": "relation_deleted" }),
    )
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    publish_guardian_access_ended(&state, auth.user_id, patient_uuid, &access_ended).await;

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_relation",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({ "relation_id": relation_id }),
    ));

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_relation_request(
    body: &UpsertRelationRequest,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if let Err(message) = validate_relation_payload_fields(body) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }

    if let Some(related_patient_id) = body.related_patient_id
        && related_patient_id == patient_id
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient relation cannot point to the same patient",
        ));
    }

    Ok(())
}

pub(super) async fn ensure_related_patient_usable(
    state: &AppState,
    auth: &AuthUser,
    related_patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
    .bind(related_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, related_patient_id = %related_patient_id, "Failed to validate related patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate related patient",
        )
    })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Related patient not found"));
    }

    if has_patient_use_access(state, auth, related_patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) fn build_relation_json(
    row: sqlx::postgres::PgRow,
    linked_patient_visible: bool,
) -> Value {
    let related_first = linked_patient_visible
        .then(|| {
            row.try_get::<Option<String>, _>("related_first_name")
                .unwrap_or_default()
        })
        .flatten();
    let related_last = linked_patient_visible
        .then(|| {
            row.try_get::<Option<String>, _>("related_last_name")
                .unwrap_or_default()
        })
        .flatten();
    let related_name = row.try_get::<String, _>("related_name").unwrap_or_default();
    let related_display_name = match (related_first, related_last) {
        (Some(first), Some(last)) if !first.is_empty() || !last.is_empty() => {
            format!("{first} {last}").trim().to_string()
        }
        (Some(first), None) if !first.is_empty() => first,
        (None, Some(last)) if !last.is_empty() => last,
        _ => related_name.clone(),
    };
    let linked = row
        .try_get::<Option<Uuid>, _>("related_patient_id")
        .unwrap_or_default()
        .is_some();
    let is_organisation = !linked
        && row
            .try_get::<Option<bool>, _>("is_organisation")
            .unwrap_or_default()
            .unwrap_or_else(|| {
                crate::sanctions::screening::contact_name_is_organisation(&related_name)
            });

    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "related_patient_id": linked_patient_visible.then(|| row.try_get::<Option<Uuid>, _>("related_patient_id").unwrap_or_default()).flatten(),
        "related_patient_pid": linked_patient_visible.then(|| row.try_get::<Option<String>, _>("related_patient_pid").unwrap_or_default()).flatten(),
        "related_name": related_name,
        "related_display_name": related_display_name,
        "relation_type": row.try_get::<String, _>("relation_type").unwrap_or_default(),
        "is_emergency_contact": row.try_get::<bool, _>("is_emergency_contact").unwrap_or(false),
        "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
        "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
        "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
        "address_zip": row.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
        "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
        "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
        "is_default_payer": row.try_get::<bool, _>("is_default_payer").unwrap_or(false),
        "is_organisation": is_organisation,
        "birth_date": row.try_get::<Option<chrono::NaiveDate>, _>("birth_date").unwrap_or_default().map(|date| date.format("%Y-%m-%d").to_string()),
        "citizenships": row.try_get::<Vec<String>, _>("citizenships").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

pub(crate) const GUARDIAN_ACCESS_REVOKED_BY_STAFF: &str = "revoked_by_staff";

pub(crate) async fn end_guardian_child_access_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    user_id: Uuid,
    actor: Uuid,
    reason: &str,
    cause: Value,
) -> Result<Option<Vec<Uuid>>, sqlx::Error> {
    let revoked = sqlx::query(
        r#"UPDATE patient_assignments
           SET revoked_at = now(), manually_revoked_at = now(), revoked_by = $3,
               revoked_reason = $4
           WHERE patient_id = $1 AND user_id = $2 AND source = 'lead_guardian'
             AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(actor)
    .bind(reason)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if revoked == 0 {
        return Ok(None);
    }
    let accesses: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE lead_portal_access a
           SET revoked_at = now(), revoked_by = $3, revoked_reason = $4
           FROM leads l
           WHERE l.id = a.lead_id
             AND (l.converted_patient_id = $1 OR l.repeat_patient_id = $1)
             AND a.user_id = $2 AND a.kind = 'guardian' AND a.revoked_at IS NULL
           RETURNING a.id"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(actor)
    .bind(reason)
    .fetch_all(&mut **tx)
    .await?;
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "revoke_guardian_child_access",
            Some(actor),
            "patient",
            Some(patient_id),
            json!({
                "revoked_user_id": user_id,
                "source": "lead_guardian",
                "reason": reason,
                "cause": cause,
                "lead_portal_access_ids": accesses,
            }),
        ),
    )
    .await?;
    Ok(Some(accesses))
}

pub(crate) async fn end_access_of_former_representatives_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    candidates: &[Uuid],
    actor: Uuid,
    cause: Value,
) -> Result<Vec<Uuid>, sqlx::Error> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let unrepresented: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT DISTINCT pa.user_id
           FROM patient_assignments pa
           WHERE pa.patient_id = $1 AND pa.user_id = ANY($2)
             AND pa.source = 'lead_guardian' AND pa.revoked_at IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations pr
                 WHERE pr.patient_id = $1
                   AND pr.relation_type IN ('parent', 'mother', 'father', 'guardian')
                   AND {RELATION_NAMES_LOGIN_SQL}
             )"#
    )))
    .bind(patient_id)
    .bind(candidates)
    .fetch_all(&mut **tx)
    .await?;
    let mut ended = Vec::new();
    for user_id in unrepresented {
        if end_guardian_child_access_in_tx(
            tx,
            patient_id,
            user_id,
            actor,
            crate::routes::lead_representatives::ACCESS_REVOKED_CUSTODY_CHANGED,
            cause.clone(),
        )
        .await?
        .is_some()
        {
            ended.push(user_id);
        }
    }
    Ok(ended)
}

pub(super) const RELATION_NAMES_LOGIN_SQL: &str = r#"(
    (pr.source_contact_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM lead_portal_access named
        JOIN leads named_lead ON named_lead.id = named.lead_id
        WHERE named.user_id = pa.user_id AND named.kind = 'guardian'
          AND named.trusted_contact_id = pr.source_contact_id
          AND (named_lead.converted_patient_id = pr.patient_id
               OR named_lead.repeat_patient_id = pr.patient_id)
    ))
    OR (pr.related_patient_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM patient_assignments own
        WHERE own.user_id = pa.user_id AND own.patient_id = pr.related_patient_id
          AND own.source <> 'lead_guardian' AND own.revoked_at IS NULL
    ))
)"#;

pub(crate) async fn logins_named_by_relation_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    relation_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT DISTINCT pa.user_id
           FROM patient_assignments pa
           JOIN patient_relations pr ON pr.patient_id = pa.patient_id AND pr.id = $2
           WHERE pa.patient_id = $1 AND pa.source = 'lead_guardian' AND pa.revoked_at IS NULL
             AND pr.relation_type IN ('parent', 'mother', 'father', 'guardian')
             AND {RELATION_NAMES_LOGIN_SQL}"#
    )))
    .bind(patient_id)
    .bind(relation_id)
    .fetch_all(&mut **tx)
    .await
}

pub(super) async fn revoke_guardian_child_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    user_id: Uuid,
) -> axum::response::Response {
    if !crate::routes::lead_portal_account::may_issue_portal_password(auth.role) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can manage portal access",
        );
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %patient_id, %user_id, "revoke a guardian's access to one child");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke assignment",
        )
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        let ended = end_guardian_child_access_in_tx(
            &mut tx,
            patient_id,
            user_id,
            auth.user_id,
            GUARDIAN_ACCESS_REVOKED_BY_STAFF,
            Value::Null,
        )
        .await?;
        if ended.is_none() {
            return Ok::<_, sqlx::Error>(false);
        }
        tx.commit().await?;
        Ok(true)
    }
    .await;
    match result {
        Ok(true) => {
            publish_guardian_access_ended(state, auth.user_id, patient_id, &[user_id]).await;
            Json(json!({"ok": true})).into_response()
        }
        Ok(false) => err(
            StatusCode::NOT_FOUND,
            "Assignment not found or already revoked",
        ),
        Err(error) => failed(error),
    }
}

pub(crate) async fn publish_guardian_access_ended(
    state: &AppState,
    actor: Uuid,
    patient_id: Uuid,
    user_ids: &[Uuid],
) {
    for user_id in user_ids {
        crate::realtime::publish_patient_event_with_targets(
            state,
            Some(actor),
            "patient.assignment_revoked",
            patient_id,
            vec![*user_id],
            json!({ "revoked_user_id": user_id }),
        )
        .await;
    }
}
