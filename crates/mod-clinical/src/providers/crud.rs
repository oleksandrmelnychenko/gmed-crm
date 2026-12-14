use super::*;

#[derive(Deserialize)]
pub(super) struct UpsertProviderRequest {
    pub(super) name: String,
    pub(super) provider_type: String,
    pub(super) legal_name: Option<String>,
    pub(super) tax_id: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) address_street: Option<String>,
    pub(super) address_city: Option<String>,
    pub(super) address_zip: Option<String>,
    pub(super) address_country: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) email: Option<String>,
    pub(super) contacts: Option<Vec<UpsertProviderContactRequest>>,
    pub(super) website: Option<String>,
    pub(super) opening_hours: Option<String>,
    pub(super) fachbereich: Option<String>,
    pub(super) specializations: Option<Vec<String>>,
    pub(super) insurance_providers: Option<Vec<String>>,
    pub(super) parent_provider_id: Option<Uuid>,
    pub(super) organization_level: Option<String>,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) taxonomy_node_ids: Option<Vec<Uuid>>,
    pub(super) primary_taxonomy_node_id: Option<Uuid>,
    pub(super) taxonomy_attributes: Option<Value>,
    pub(super) internal_rating: Option<f64>,
    pub(super) internal_rating_note: Option<String>,
    pub(super) kooperationsvertrag: Option<Value>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
pub(super) struct UpsertProviderTemplateRequest {
    pub(super) label: String,
    pub(super) description: Option<String>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) art: Option<String>,
    pub(super) category: Option<String>,
    pub(super) default_auto_name: Option<String>,
    pub(super) default_status: Option<String>,
    pub(super) default_visibility: Option<String>,
    pub(super) is_medical: Option<bool>,
    pub(super) supported_languages: Option<Vec<String>>,
    pub(super) body_de: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) is_active: Option<bool>,
    pub(super) auto_send_on_confirmed_appointment: Option<bool>,
}

pub(super) async fn create_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<UpsertProviderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }

    let provider = match normalize_provider_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if auth.role == Role::Concierge && provider.provider_type != "non_medical" {
        return err(
            StatusCode::FORBIDDEN,
            "Concierge can only create non-medical providers",
        );
    }
    if let Some(parent_provider_id) = provider.parent_provider_id
        && let Err(resp) =
            ensure_cross_provider_use_access(&state, &auth, Uuid::nil(), parent_provider_id).await
    {
        return resp;
    }
    if let Err(resp) = validate_provider_parent(&state, None, provider.parent_provider_id).await {
        return resp;
    }
    let specializations = provider.specializations.clone();
    let insurance_providers = provider.insurance_providers.clone();
    let contacts = provider.contacts.clone();
    let taxonomy_node_ids = provider.taxonomy_node_ids.clone();
    let primary_taxonomy_node_id = provider.primary_taxonomy_node_id;
    let provider_type = provider.provider_type.clone();
    if let Some(ref values) = taxonomy_node_ids
        && let Err(resp) = validate_provider_taxonomy_nodes(&state, &provider_type, values).await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "Failed to start provider create transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create provider",
            );
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO providers (
                name, provider_type, legal_name, tax_id,
                address_supplement, address_street, address_city, address_zip, address_country,
                phone, email, website, fachbereich, parent_provider_id, organization_level,
                opening_hours, taxonomy_attributes, internal_rating, internal_rating_note,
                kooperationsvertrag, notes
           ) VALUES (
                $1, $2, $3, $4,
                $21, $5, $6, $7, $8,
                $9, $10, $11, $12, $13, $14,
                $15, $16, $17, $18,
                $19, $20
           )
           RETURNING id, created_at"#,
    )
    .bind(provider.name)
    .bind(provider.provider_type)
    .bind(provider.legal_name)
    .bind(provider.tax_id)
    .bind(provider.address_street)
    .bind(provider.address_city)
    .bind(provider.address_zip)
    .bind(provider.address_country)
    .bind(provider.phone)
    .bind(provider.email)
    .bind(provider.website)
    .bind(provider.fachbereich)
    .bind(provider.parent_provider_id)
    .bind(provider.organization_level)
    .bind(provider.opening_hours)
    .bind(provider.taxonomy_attributes.unwrap_or_else(|| json!({})))
    .bind(provider.internal_rating)
    .bind(provider.internal_rating_note)
    .bind(provider.kooperationsvertrag)
    .bind(provider.notes)
    .bind(provider.address_supplement)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "Failed to create provider");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create provider",
            );
        }
    };

    let provider_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode provider",
            );
        }
    };
    if let Some(values) = specializations
        && let Err(resp) =
            sync_provider_specializations_tx(&mut tx, provider_id, &provider_type, &values).await
    {
        return resp;
    }
    if let Some(values) = insurance_providers
        && let Err(resp) =
            sync_provider_insurances_tx(&mut tx, provider_id, &provider_type, &values).await
    {
        return resp;
    }
    if let Some(values) = taxonomy_node_ids {
        if let Err(resp) =
            sync_provider_taxonomy_tx(&mut tx, provider_id, &values, primary_taxonomy_node_id).await
        {
            return resp;
        }
    } else if let Err(resp) =
        ensure_provider_taxonomy_for_type_tx(&mut tx, provider_id, &provider_type).await
    {
        return resp;
    }
    if let Some(values) = contacts
        && let Err(resp) = replace_provider_contacts_tx(&mut tx, provider_id, &values).await
    {
        return resp;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to commit provider create transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create provider",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "create_provider",
        "provider",
        Some(provider_id),
        Some(json!({ "provider_id": provider_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.created",
        provider_id,
        json!({ "provider_id": provider_id }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": provider_id,
            "created_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|v| v.to_rfc3339())
                .unwrap_or_default(),
        })),
    )
        .into_response()
}

pub(super) async fn get_provider<D: ProvidersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }

    let provider = match sqlx::query(
        r#"SELECT id, name, provider_type, legal_name, tax_id,
                  address_supplement, address_street, address_city, address_zip,
                  address_country, phone, email, website, opening_hours, fachbereich, kooperationsvertrag, notes,
                  parent_provider_id,
                  (SELECT name FROM providers parent WHERE parent.id = providers.parent_provider_id) AS parent_provider_name,
                  (SELECT provider_type FROM providers parent WHERE parent.id = providers.parent_provider_id) AS parent_provider_type,
                  organization_level,
                  taxonomy_attributes, internal_rating, internal_rating_note,
                  is_active, created_at, updated_at
           FROM providers
           WHERE id = $1"#,
    )
    .bind(provider_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Provider not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to get provider");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get provider");
        }
    };
    let provider_type = provider
        .try_get::<String, _>("provider_type")
        .unwrap_or_default();
    match can_access_provider(
        &state,
        &auth,
        provider_id,
        &provider_type,
        AccessCapability::View,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return err(StatusCode::FORBIDDEN, "Provider is outside user scope");
        }
        Err(resp) => return resp,
    }

    let raw_parent_provider_id = provider
        .try_get::<Option<Uuid>, _>("parent_provider_id")
        .unwrap_or_default();
    let show_parent_provider = match (
        raw_parent_provider_id,
        provider
            .try_get::<Option<String>, _>("parent_provider_type")
            .unwrap_or_default(),
    ) {
        (Some(parent_provider_id), Some(parent_provider_type)) => {
            match can_access_provider(
                &state,
                &auth,
                parent_provider_id,
                &parent_provider_type,
                AccessCapability::View,
            )
            .await
            {
                Ok(allowed) => allowed,
                Err(resp) => return resp,
            }
        }
        _ => false,
    };
    let parent_provider_id = show_parent_provider
        .then_some(raw_parent_provider_id)
        .flatten();
    let parent_provider_name = if show_parent_provider {
        provider
            .try_get::<Option<String>, _>("parent_provider_name")
            .unwrap_or_default()
    } else {
        None
    };

    let linked_patient_scope = match load_linked_patient_scope_with_deps(&deps, &state, &auth).await
    {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (
        doctors,
        services,
        linked_patients,
        interactions,
        templates,
        specializations,
        insurance_providers,
        provider_contacts,
        staff,
        children,
        taxonomy,
    ) = tokio::join!(
        load_doctors_json(&deps, &state, &auth, &linked_patient_scope, provider_id),
        load_services_json(&state, provider_id),
        load_provider_patients_json(
            &deps,
            &state,
            &auth,
            &linked_patient_scope,
            provider_id,
            None,
        ),
        load_provider_interactions_json(
            &deps,
            &state,
            &auth,
            &linked_patient_scope,
            provider_id,
            None,
        ),
        load_provider_templates_json(&state, provider_id),
        load_provider_specializations_json(&state, provider_id),
        load_provider_insurances_json(&state, provider_id),
        load_provider_contacts_json(
            &state,
            provider_id,
            provider
                .try_get::<Option<String>, _>("phone")
                .unwrap_or_default(),
            provider
                .try_get::<Option<String>, _>("email")
                .unwrap_or_default(),
        ),
        load_provider_staff_json(&state, provider_id),
        load_provider_children_json(&state, &auth, provider_id),
        load_provider_taxonomy_json(&state, provider_id),
    );

    let mut doctors = match doctors {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    if let Err(resp) = filter_doctor_linked_patient_items(&state, &auth, &mut doctors).await {
        return resp;
    }
    let mut services = match services {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    if provider_prices_hidden(auth.role) {
        services.clear();
    }
    let linked_patients = match linked_patients {
        Ok(linked) => linked.items,
        Err(resp) => return resp,
    };
    let linked_patients =
        match filter_accessible_patient_items(&state, &auth, linked_patients, "id").await {
            Ok(items) => items,
            Err(resp) => return resp,
        };
    let interactions = match interactions {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let interactions = if provider_prices_hidden(auth.role) {
        Vec::new()
    } else {
        match filter_accessible_patient_items(&state, &auth, interactions, "patient_uuid").await {
            Ok(items) => items,
            Err(resp) => return resp,
        }
    };
    let templates = match templates {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let specializations = match specializations {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let insurance_providers = match insurance_providers {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let provider_contacts = match provider_contacts {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let staff = match staff {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let children = match children {
        Ok(items) => items,
        Err(resp) => return resp,
    };
    let taxonomy = match taxonomy {
        Ok(items) => items,
        Err(resp) => return resp,
    };

    Json(json!({
        "id": provider.try_get::<Uuid, _>("id").unwrap_or(provider_id),
        "name": provider.try_get::<String, _>("name").unwrap_or_default(),
        "provider_type": provider_type,
        "legal_name": provider.try_get::<Option<String>, _>("legal_name").unwrap_or_default(),
        "tax_id": provider.try_get::<Option<String>, _>("tax_id").unwrap_or_default(),
        "address_supplement": provider.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
        "address_street": provider.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
        "address_city": provider.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
        "address_zip": provider.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
        "address_country": provider.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
        "phone": provider.try_get::<Option<String>, _>("phone").unwrap_or_default(),
        "email": provider.try_get::<Option<String>, _>("email").unwrap_or_default(),
        "contacts": provider_contacts,
        "website": provider.try_get::<Option<String>, _>("website").unwrap_or_default(),
        "opening_hours": provider.try_get::<Option<String>, _>("opening_hours").unwrap_or_default(),
        "fachbereich": provider.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
        "specializations": specializations,
        "insurance_providers": insurance_providers,
        "parent_provider_id": parent_provider_id,
        "parent_provider_name": parent_provider_name,
        "organization_level": provider.try_get::<String, _>("organization_level").unwrap_or_else(|_| "organization".to_string()),
        "taxonomy_node_id": taxonomy.get("taxonomy_node_id").cloned().unwrap_or(Value::Null),
        "taxonomy_node": taxonomy.get("taxonomy_node").cloned().unwrap_or(Value::Null),
        "taxonomy_path": taxonomy.get("taxonomy_path").cloned().unwrap_or_else(|| json!([])),
        "taxonomy_node_ids": taxonomy.get("taxonomy_node_ids").cloned().unwrap_or_else(|| json!([])),
        "taxonomy_filter_ids": taxonomy.get("taxonomy_filter_ids").cloned().unwrap_or_else(|| json!([])),
        "taxonomy_attributes": provider.try_get::<Value, _>("taxonomy_attributes").unwrap_or_else(|_| json!({})),
        "kooperationsvertrag": provider.try_get::<Option<Value>, _>("kooperationsvertrag").unwrap_or_default(),
        "internal_rating": internal_rating_json(provider.try_get::<Option<f64>, _>("internal_rating").unwrap_or_default()),
        "internal_rating_note": provider.try_get::<Option<String>, _>("internal_rating_note").unwrap_or_default(),
        "notes": provider.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "is_active": provider.try_get::<bool, _>("is_active").unwrap_or(true),
        "created_at": provider.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": provider.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "doctors": doctors,
        "services": services,
        "staff": staff,
        "children": children,
        "linked_patients": linked_patients,
        "interactions": interactions,
        "templates": templates,
    }))
    .into_response()
}

pub(super) async fn update_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    Json(body): Json<UpsertProviderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }

    let provider = match normalize_provider_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let current_provider_type = match load_provider_type(&state, provider_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if auth.role == Role::Concierge && current_provider_type != provider.provider_type {
        return err(
            StatusCode::FORBIDDEN,
            "Concierge cannot change provider type",
        );
    }
    for capability in [AccessCapability::View, AccessCapability::Edit] {
        match can_access_provider(
            &state,
            &auth,
            provider_id,
            &current_provider_type,
            capability,
        )
        .await
        {
            Ok(true) => {}
            Ok(false) => {
                return err(StatusCode::FORBIDDEN, "Provider is outside user scope");
            }
            Err(resp) => return resp,
        }
    }
    if let Some(parent_provider_id) = provider.parent_provider_id
        && let Err(resp) =
            ensure_cross_provider_use_access(&state, &auth, provider_id, parent_provider_id).await
    {
        return resp;
    }
    if let Err(resp) =
        validate_provider_parent(&state, Some(provider_id), provider.parent_provider_id).await
    {
        return resp;
    }
    let specializations = provider.specializations.clone();
    let insurance_providers = provider.insurance_providers.clone();
    let contacts = provider.contacts.clone();
    let taxonomy_node_ids = provider.taxonomy_node_ids.clone();
    let primary_taxonomy_node_id = provider.primary_taxonomy_node_id;
    let provider_type = provider.provider_type.clone();
    if let Some(ref values) = taxonomy_node_ids
        && let Err(resp) = validate_provider_taxonomy_nodes(&state, &provider_type, values).await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to start provider update transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider",
            );
        }
    };

    if auth.role == Role::Concierge {
        let current_provider_type: Option<String> = match sqlx::query_scalar(
            "SELECT provider_type FROM providers WHERE id = $1 FOR UPDATE",
        )
        .bind(provider_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, provider_id = %provider_id, "Failed to authorize concierge provider update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update provider",
                );
            }
        };

        match current_provider_type {
            Some(current_provider_type) if current_provider_type == provider_type => {}
            Some(_) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "Concierge cannot change provider type",
                );
            }
            None => return err(StatusCode::NOT_FOUND, "Provider not found"),
        }
    }

    let row = match sqlx::query(
        r#"UPDATE providers
           SET name = $2,
               provider_type = $3,
               legal_name = $4,
               tax_id = $5,
               address_supplement = $22,
               address_street = $6,
               address_city = $7,
               address_zip = $8,
               address_country = $9,
               phone = $10,
               email = $11,
               website = $12,
               fachbereich = $13,
               parent_provider_id = $14,
               organization_level = $15,
               opening_hours = $16,
               kooperationsvertrag = $17,
               notes = $18,
               taxonomy_attributes = COALESCE($19, taxonomy_attributes),
               internal_rating = COALESCE($20, internal_rating),
               internal_rating_note = COALESCE($21, internal_rating_note),
               updated_at = now()
           WHERE id = $1
           RETURNING id"#,
    )
    .bind(provider_id)
    .bind(provider.name)
    .bind(&provider.provider_type)
    .bind(provider.legal_name)
    .bind(provider.tax_id)
    .bind(provider.address_street)
    .bind(provider.address_city)
    .bind(provider.address_zip)
    .bind(provider.address_country)
    .bind(provider.phone)
    .bind(provider.email)
    .bind(provider.website)
    .bind(provider.fachbereich)
    .bind(provider.parent_provider_id)
    .bind(provider.organization_level)
    .bind(provider.opening_hours)
    .bind(provider.kooperationsvertrag)
    .bind(provider.notes)
    .bind(provider.taxonomy_attributes)
    .bind(provider.internal_rating)
    .bind(provider.internal_rating_note)
    .bind(provider.address_supplement)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Provider not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to update provider");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider",
            );
        }
    };

    let updated_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode provider",
            );
        }
    };
    if provider_type == "non_medical" {
        if let Err(resp) =
            sync_provider_specializations_tx(&mut tx, updated_id, &provider_type, &[]).await
        {
            return resp;
        }
        if let Err(resp) =
            sync_provider_insurances_tx(&mut tx, updated_id, &provider_type, &[]).await
        {
            return resp;
        }
        if let Err(resp) = clear_provider_doctor_specializations_tx(&mut tx, updated_id).await {
            return resp;
        }
        if let Err(resp) = clear_provider_doctor_insurances_tx(&mut tx, updated_id).await {
            return resp;
        }
    } else if let Some(values) = specializations
        && let Err(resp) =
            sync_provider_specializations_tx(&mut tx, updated_id, &provider_type, &values).await
    {
        return resp;
    }
    if provider_type != "non_medical"
        && let Some(values) = insurance_providers
        && let Err(resp) =
            sync_provider_insurances_tx(&mut tx, updated_id, &provider_type, &values).await
    {
        return resp;
    }
    if let Some(values) = taxonomy_node_ids {
        if let Err(resp) =
            sync_provider_taxonomy_tx(&mut tx, updated_id, &values, primary_taxonomy_node_id).await
        {
            return resp;
        }
    } else if let Err(resp) =
        ensure_provider_taxonomy_for_type_tx(&mut tx, updated_id, &provider_type).await
    {
        return resp;
    }
    if let Some(values) = contacts
        && let Err(resp) = replace_provider_contacts_tx(&mut tx, updated_id, &values).await
    {
        return resp;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %updated_id, "Failed to commit provider update transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update provider",
        );
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider",
        "provider",
        Some(updated_id),
        Some(json!({ "provider_id": updated_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.updated",
        updated_id,
        json!({ "provider_id": updated_id }),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn activate_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
) -> axum::response::Response {
    toggle_provider_active(state, auth, provider_id, true).await
}

pub(super) async fn deactivate_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
) -> axum::response::Response {
    toggle_provider_active(state, auth, provider_id, false).await
}

pub(super) async fn delete_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE providers
           SET is_active = false,
               archived_at = COALESCE(archived_at, now()),
               archived_by = COALESCE(archived_by, $2),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(provider_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to archive provider");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to archive provider",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "archive_provider",
        "provider",
        Some(provider_id),
        Some(json!({ "provider_id": provider_id, "archived": true })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.deleted",
        provider_id,
        json!({ "provider_id": provider_id, "archived": true }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn list_provider_patients<D: ProvidersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersView) {
        return e;
    }
    if let Err(e) =
        auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::Billing, Role::Sales])
    {
        return e;
    }
    if let Err(e) = auth.require_capability(Capability::PatientsView) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }

    if let Err(resp) = ensure_provider_exists(&state, provider_id).await {
        return resp;
    }

    let scope = match load_linked_patient_scope_with_deps(&deps, &state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let items =
        match load_provider_patients_json(&deps, &state, &auth, &scope, provider_id, None).await {
            Ok(linked) => linked.items,
            Err(resp) => return resp,
        };
    match filter_accessible_patient_items(&state, &auth, items, "id").await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn list_provider_templates(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }

    if let Err(resp) = ensure_provider_exists(&state, provider_id).await {
        return resp;
    }

    match load_provider_templates_json(&state, provider_id).await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn create_provider_template(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    Json(body): Json<UpsertProviderTemplateRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    if let Err(resp) = ensure_provider_exists(&state, provider_id).await {
        return resp;
    }

    let payload = match normalize_provider_template_payload(body) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    if let Some(doctor_id) = payload.doctor_id
        && let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await
    {
        return resp;
    }

    let template_id = Uuid::new_v4();
    let row = match sqlx::query(
        r#"INSERT INTO provider_templates (
                id, provider_id, doctor_id, label, description, art, category,
                default_auto_name, default_status, default_visibility, is_medical,
                supported_languages, body_de, body_en, body_uk, body_ru,
                notes, is_active, auto_send_on_confirmed_appointment, created_by, updated_by
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11,
                $12, $13, $14, $15, $16,
                $17, $18, $19, $20, $21
           )
           RETURNING created_at"#,
    )
    .bind(template_id)
    .bind(provider_id)
    .bind(payload.doctor_id)
    .bind(&payload.label)
    .bind(&payload.description)
    .bind(&payload.art)
    .bind(&payload.category)
    .bind(&payload.default_auto_name)
    .bind(&payload.default_status)
    .bind(&payload.default_visibility)
    .bind(payload.is_medical)
    .bind(&payload.supported_languages)
    .bind(&payload.body_de)
    .bind(&payload.body_en)
    .bind(&payload.body_uk)
    .bind(&payload.body_ru)
    .bind(&payload.notes)
    .bind(payload.is_active)
    .bind(payload.auto_send_on_confirmed_appointment)
    .bind(auth.user_id)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to create provider template");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create provider template",
            );
        }
    };

    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_template",
        "provider_template",
        Some(template_id),
        Some(json!({ "provider_id": provider_id, "template_id": template_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.template_created",
        provider_id,
        json!({ "provider_id": provider_id, "template_id": template_id }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": template_id,
            "created_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|value| value.to_rfc3339())
                .unwrap_or_default(),
        })),
    )
        .into_response()
}

pub(super) async fn update_provider_template(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, template_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpsertProviderTemplateRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let payload = match normalize_provider_template_payload(body) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    if let Some(doctor_id) = payload.doctor_id
        && let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await
    {
        return resp;
    }

    match sqlx::query(
        r#"UPDATE provider_templates
           SET doctor_id = $3,
               label = $4,
               description = $5,
               art = $6,
               category = $7,
               default_auto_name = $8,
               default_status = $9,
               default_visibility = $10,
               is_medical = $11,
               supported_languages = $12,
               body_de = $13,
               body_en = $14,
               body_uk = $15,
               body_ru = $16,
               notes = $17,
               is_active = $18,
               auto_send_on_confirmed_appointment = $19,
               updated_by = $20,
               updated_at = now()
           WHERE provider_id = $1
             AND id = $2"#,
    )
    .bind(provider_id)
    .bind(template_id)
    .bind(payload.doctor_id)
    .bind(&payload.label)
    .bind(&payload.description)
    .bind(&payload.art)
    .bind(&payload.category)
    .bind(&payload.default_auto_name)
    .bind(&payload.default_status)
    .bind(&payload.default_visibility)
    .bind(payload.is_medical)
    .bind(&payload.supported_languages)
    .bind(&payload.body_de)
    .bind(&payload.body_en)
    .bind(&payload.body_uk)
    .bind(&payload.body_ru)
    .bind(&payload.notes)
    .bind(payload.is_active)
    .bind(payload.auto_send_on_confirmed_appointment)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider template not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, template_id = %template_id, "Failed to update provider template");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider template",
            );
        }
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_template",
        "provider_template",
        Some(template_id),
        Some(json!({ "provider_id": provider_id, "template_id": template_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.template_updated",
        provider_id,
        json!({ "provider_id": provider_id, "template_id": template_id }),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn toggle_provider_active(
    state: AppState,
    auth: AuthUser,
    provider_id: Uuid,
    is_active: bool,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersRegistry) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    match sqlx::query(
        "UPDATE providers
         SET is_active = $2,
             archived_at = CASE WHEN $2 THEN NULL ELSE archived_at END,
             archived_by = CASE WHEN $2 THEN NULL ELSE archived_by END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(provider_id)
    .bind(is_active)
    .execute(&state.db)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Provider not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to toggle provider");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider",
            );
        }
    }

    let action = if is_active {
        "activate_provider"
    } else {
        "deactivate_provider"
    };
    let _ = audit(
        &state,
        auth.user_id,
        action,
        "provider",
        Some(provider_id),
        Some(json!({ "provider_id": provider_id, "is_active": is_active })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        if is_active {
            "provider.activated"
        } else {
            "provider.deactivated"
        },
        provider_id,
        json!({ "provider_id": provider_id, "is_active": is_active }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn ensure_provider_exists(
    state: &AppState,
    provider_id: Uuid,
) -> Result<(), axum::response::Response> {
    match sqlx::query("SELECT id FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Provider not found")),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            ))
        }
    }
}

pub(super) async fn load_provider_type(
    state: &AppState,
    provider_id: Uuid,
) -> Result<String, axum::response::Response> {
    match sqlx::query("SELECT provider_type FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => Ok(row
            .try_get::<String, _>("provider_type")
            .unwrap_or_else(|_| "medical".to_string())),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Provider not found")),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider type");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            ))
        }
    }
}

pub(super) async fn validate_provider_parent(
    state: &AppState,
    provider_id: Option<Uuid>,
    parent_provider_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(parent_provider_id) = parent_provider_id else {
        return Ok(());
    };
    if provider_id == Some(parent_provider_id) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provider cannot be its own parent",
        ));
    }

    let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM providers WHERE id = $1)")
        .bind(parent_provider_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, parent_provider_id = %parent_provider_id, "Failed to validate parent provider");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate parent provider",
            )
        })?;
    if !exists {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Parent provider not found",
        ));
    }

    let Some(provider_id) = provider_id else {
        return Ok(());
    };
    let would_cycle = sqlx::query_scalar::<_, bool>(
        r#"WITH RECURSIVE parent_chain AS (
                SELECT id, parent_provider_id
                FROM providers
                WHERE id = $1
                UNION ALL
                SELECT p.id, p.parent_provider_id
                FROM providers p
                JOIN parent_chain c ON p.id = c.parent_provider_id
            )
            SELECT EXISTS(SELECT 1 FROM parent_chain WHERE id = $2)"#,
    )
    .bind(parent_provider_id)
    .bind(provider_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, parent_provider_id = %parent_provider_id, "Failed to validate provider hierarchy");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate provider hierarchy",
        )
    })?;
    if would_cycle {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provider hierarchy cannot contain a cycle",
        ));
    }

    Ok(())
}
