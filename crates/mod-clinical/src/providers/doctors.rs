use super::*;

#[derive(Deserialize)]
pub(super) struct UpsertDoctorRequest {
    pub(super) name: Option<String>,
    pub(super) shared_identity_id: Option<Uuid>,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) display_name: Option<String>,
    pub(super) title: Option<String>,
    pub(super) role_code: Option<String>,
    pub(super) role_label: Option<String>,
    pub(super) subrole: Option<String>,
    pub(super) website: Option<String>,
    pub(super) schwerpunkt: Option<String>,
    pub(super) gender: Option<String>,
    pub(super) opening_hours: Option<String>,
    pub(super) fachbereich: Option<String>,
    pub(super) specializations: Option<Vec<String>>,
    pub(super) insurance_providers: Option<Vec<String>>,
    pub(super) languages: Option<Vec<String>>,
    pub(super) phone: Option<String>,
    pub(super) email: Option<String>,
    pub(super) contacts: Option<Vec<UpsertPersonContactRequest>>,
    pub(super) license_number: Option<String>,
    pub(super) licensing_country: Option<String>,
    pub(super) licensing_valid_until: Option<String>,
    pub(super) address_supplement: Option<String>,
    pub(super) notes: Option<String>,
}

pub(super) async fn list_doctor_patients<D: ProvidersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id)): Path<(Uuid, Uuid)>,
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

    if let Err(resp) = ensure_doctor_belongs_to_provider(&state, provider_id, doctor_id).await {
        return resp;
    }

    let scope = match load_linked_patient_scope_with_deps(&deps, &state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let items = match load_provider_patients_json(
        &deps,
        &state,
        &auth,
        &scope,
        provider_id,
        Some(doctor_id),
    )
    .await
    {
        Ok(linked) => linked.items,
        Err(resp) => return resp,
    };
    match filter_accessible_patient_items(&state, &auth, items, "id").await {
        Ok(items) => Json(items).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn list_doctors<D: ProvidersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    deps: D,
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

    let linked_patient_scope = match load_linked_patient_scope_with_deps(&deps, &state, &auth).await
    {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    match load_doctors_json(&deps, &state, &auth, &linked_patient_scope, provider_id).await {
        Ok(mut doctors) => {
            if let Err(resp) = filter_doctor_linked_patient_items(&state, &auth, &mut doctors).await
            {
                return resp;
            }
            Json(doctors).into_response()
        }
        Err(resp) => resp,
    }
}

pub(super) async fn get_doctor<D: ProvidersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id)): Path<(Uuid, Uuid)>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = require_provider_directory_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, false).await {
        return resp;
    }
    let relationship_view_scope =
        match load_provider_rule_scope(&state, &auth, AccessCapability::View).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };

    match sqlx::query(
        r#"SELECT d.id, l.provider_id, d.shared_identity_id, d.name, d.first_name, d.last_name, d.display_name,
                  d.title, d.role_code, d.role_label, d.subrole, d.website, d.schwerpunkt, d.gender, d.opening_hours,
                  d.fachbereich, d.languages,
                  d.phone, d.email, d.license_number, d.licensing_country,
                  d.licensing_valid_until, d.address_supplement, d.notes, d.created_at,
                  (
                    SELECT COUNT(DISTINCT a.patient_id)
                    FROM appointments a
                    WHERE a.doctor_id = d.id
                      AND a.provider_id = $1
                  ) AS patient_count,
                  (
                    SELECT COUNT(*)
                    FROM appointments a
                    WHERE a.doctor_id = d.id
                      AND a.provider_id = $1
                  ) AS appointment_count
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           WHERE l.provider_id = $1 AND d.id = $2"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => {
            let (specializations, insurance_providers) = tokio::join!(
                load_doctor_specializations_json(&state, doctor_id),
                load_doctor_insurances_json(&state, doctor_id),
            );
            let specializations = match specializations {
                Ok(items) => items,
                Err(resp) => return resp,
            };
            let insurance_providers = match insurance_providers {
                Ok(items) => items,
                Err(resp) => return resp,
            };
            let contacts = match load_person_contacts_json(
                &state,
                provider_id,
                Some(doctor_id),
                None,
                row.try_get::<Option<String>, _>("phone")
                    .unwrap_or_default(),
                row.try_get::<Option<String>, _>("email")
                    .unwrap_or_default(),
            )
            .await
            {
                Ok(items) => items,
                Err(resp) => return resp,
            };
            let linked_patient_scope =
                match load_linked_patient_scope_with_deps(&deps, &state, &auth).await {
                    Ok(scope) => scope,
                    Err(resp) => return resp,
                };
            let linked = match load_provider_patients_json(
                &deps,
                &state,
                &auth,
                &linked_patient_scope,
                provider_id,
                Some(doctor_id),
            )
            .await
            {
                Ok(linked) => linked,
                Err(resp) => return resp,
            };
            let original_patient_count = linked.items.len();
            let linked_patients = match filter_accessible_patient_items(
                &state,
                &auth,
                linked.items,
                "id",
            )
            .await
            {
                Ok(items) => items,
                Err(resp) => return resp,
            };
            let patient_metrics_restricted =
                linked.restricted || linked_patients.len() != original_patient_count;
            let interactions = match load_provider_interactions_json(
                &deps,
                &state,
                &auth,
                &linked_patient_scope,
                provider_id,
                Some(doctor_id),
            )
            .await
            {
                Ok(items) => items,
                Err(resp) => return resp,
            };
            let interactions = if provider_prices_hidden(auth.role) {
                Vec::new()
            } else {
                match filter_accessible_patient_items(&state, &auth, interactions, "patient_uuid")
                    .await
                {
                    Ok(items) => items,
                    Err(resp) => return resp,
                }
            };
            let relationships = match load_doctor_relationships_json(
                &state,
                &auth,
                doctor_id,
                &relationship_view_scope,
            )
            .await
            {
                Ok(items) => items,
                Err(resp) => return resp,
            };

            Json(json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or(doctor_id),
                "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or(provider_id),
                "shared_identity_id": row.try_get::<Uuid, _>("shared_identity_id").unwrap_or(doctor_id),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "first_name": row.try_get::<Option<String>, _>("first_name").unwrap_or_default(),
                "last_name": row.try_get::<Option<String>, _>("last_name").unwrap_or_default(),
                "display_name": row.try_get::<Option<String>, _>("display_name").unwrap_or_default(),
                "title": row.try_get::<Option<String>, _>("title").unwrap_or_default(),
                "role_code": row.try_get::<Option<String>, _>("role_code").unwrap_or_default(),
                "role_label": row.try_get::<Option<String>, _>("role_label").unwrap_or_default(),
                "subrole": row.try_get::<Option<String>, _>("subrole").unwrap_or_default(),
                "website": row.try_get::<Option<String>, _>("website").unwrap_or_default(),
                "schwerpunkt": row.try_get::<Option<String>, _>("schwerpunkt").unwrap_or_default(),
                "gender": row.try_get::<String, _>("gender").unwrap_or_else(|_| "unknown".to_string()),
                "opening_hours": row.try_get::<Option<String>, _>("opening_hours").unwrap_or_default(),
                "fachbereich": row.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
                "specializations": specializations,
                "insurance_providers": insurance_providers,
                "languages": row.try_get::<Vec<String>, _>("languages").unwrap_or_default(),
                "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
                "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
                "contacts": contacts,
                "license_number": row.try_get::<Option<String>, _>("license_number").unwrap_or_default(),
                "licensing_country": row.try_get::<Option<String>, _>("licensing_country").unwrap_or_default(),
                "licensing_valid_until": row.try_get::<Option<chrono::NaiveDate>, _>("licensing_valid_until").unwrap_or_default().map(|v| v.to_string()),
                "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "patient_count": linked_patients.len() as i64,
                "appointment_count": if patient_metrics_restricted {
                    0
                } else {
                    row.try_get::<i64, _>("appointment_count").unwrap_or_default()
                },
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                "relationships": relationships,
                "linked_patients": linked_patients,
                "interactions": interactions,
            }))
            .into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Doctor not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to get doctor");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get doctor")
        }
    }
}

pub(super) struct DoctorIdentityReference {
    pub(super) doctor_id: Uuid,
    pub(super) shared_identity_id: Uuid,
}

pub(super) async fn resolve_existing_doctor_reference(
    state: &AppState,
    auth: &AuthUser,
    target_provider_type: &str,
    requested_identity_id: Option<Uuid>,
) -> Result<Option<DoctorIdentityReference>, axum::response::Response> {
    let Some(requested_identity_id) = requested_identity_id else {
        return Ok(None);
    };

    let row = match sqlx::query(
        r#"SELECT id, shared_identity_id, provider_id
           FROM provider_doctors
           WHERE id = $1 OR shared_identity_id = $1
           ORDER BY CASE WHEN id = $1 THEN 0 ELSE 1 END, created_at, id
           LIMIT 1"#,
    )
    .bind(requested_identity_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Shared doctor identity not found",
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, shared_identity_id = %requested_identity_id, "Failed to resolve doctor shared identity");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve doctor shared identity",
            ));
        }
    };

    let doctor_id = row.try_get::<Uuid, _>("id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode doctor identity",
        )
    })?;
    let shared_identity_id = row.try_get::<Uuid, _>("shared_identity_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode doctor identity",
        )
    })?;
    let owner_provider_id = row.try_get::<Uuid, _>("provider_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode doctor identity",
        )
    })?;

    let existing_providers = sqlx::query(
        r#"SELECT DISTINCT p.id, p.provider_type
           FROM providers p
           WHERE p.id = $2
              OR EXISTS (
                  SELECT 1
                  FROM provider_doctor_links l
                  WHERE l.doctor_id = $1
                    AND l.provider_id = p.id
              )"#,
    )
    .bind(doctor_id)
    .bind(owner_provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to load existing doctor providers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to resolve doctor shared identity",
        )
    })?;

    if existing_providers.iter().any(|provider_row| {
        provider_row
            .try_get::<String, _>("provider_type")
            .ok()
            .as_deref()
            != Some(target_provider_type)
    }) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Cannot link a medical doctor to a non-medical provider or vice versa",
        ));
    }

    if auth.role != Role::Ceo {
        let mut can_view_any_source = false;
        for provider_row in &existing_providers {
            let Ok(source_provider_id) = provider_row.try_get::<Uuid, _>("id") else {
                continue;
            };
            if ensure_provider_access(state, auth, source_provider_id, false)
                .await
                .is_ok()
            {
                can_view_any_source = true;
                break;
            }
        }
        if !can_view_any_source {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Doctor belongs to a provider outside user scope",
            ));
        }
    }

    Ok(Some(DoctorIdentityReference {
        doctor_id,
        shared_identity_id,
    }))
}

pub(super) async fn ensure_doctor_not_linked_to_provider(
    state: &AppState,
    provider_id: Uuid,
    doctor_id: Uuid,
) -> Result<(), axum::response::Response> {
    match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT doctor_id
           FROM provider_doctor_links
           WHERE provider_id = $1 AND doctor_id = $2
           LIMIT 1"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(_)) => Err(err(
            StatusCode::CONFLICT,
            "Doctor is already linked to this provider",
        )),
        Ok(None) => Ok(()),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to validate doctor link");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate doctor link",
            ))
        }
    }
}

pub(super) async fn create_doctor(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<Uuid>,
    Json(body): Json<UpsertDoctorRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let provider_type = match load_provider_type(&state, provider_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let doctor = match normalize_doctor_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_new_doctor_title(doctor.title.as_deref()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let specializations = doctor.specializations.clone();
    let insurance_providers = doctor.insurance_providers.clone();
    let contacts = doctor.contacts.clone();
    if provider_type == "non_medical"
        && specializations
            .as_ref()
            .is_some_and(|values| !values.is_empty())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor specializations are only allowed for medical providers",
        );
    }
    if provider_type == "non_medical"
        && insurance_providers
            .as_ref()
            .is_some_and(|values| !values.is_empty())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor insurance providers are only allowed for medical providers",
        );
    }
    if let Some(existing) = match resolve_existing_doctor_reference(
        &state,
        &auth,
        &provider_type,
        doctor.shared_identity_id,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    } {
        if let Err(resp) =
            ensure_doctor_not_linked_to_provider(&state, provider_id, existing.doctor_id).await
        {
            return resp;
        }

        let row = match sqlx::query(
            r#"INSERT INTO provider_doctor_links (provider_id, doctor_id)
               VALUES ($1, $2)
               RETURNING created_at"#,
        )
        .bind(provider_id)
        .bind(existing.doctor_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(row) => row,
            Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
                return err(
                    StatusCode::CONFLICT,
                    "Doctor is already linked to this provider",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %existing.doctor_id, "Failed to link existing doctor");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to link doctor");
            }
        };

        let _ = audit(
            &state,
            auth.user_id,
            "link_provider_doctor",
            "provider_doctor",
            Some(existing.doctor_id),
            Some(json!({ "provider_id": provider_id, "doctor_id": existing.doctor_id })),
        )
        .await;
        realtime::publish_provider_event(
            &state,
            Some(auth.user_id),
            "provider.doctor_created",
            provider_id,
            json!({ "provider_id": provider_id, "doctor_id": existing.doctor_id }),
        )
        .await;

        return (
            StatusCode::CREATED,
            Json(json!({
                "id": existing.doctor_id,
                "shared_identity_id": existing.shared_identity_id,
                "created_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .map(|v| v.to_rfc3339())
                    .unwrap_or_default(),
            })),
        )
            .into_response();
    }

    let shared_identity_id = Uuid::new_v4();

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to start doctor create transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create doctor");
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO provider_doctors (
                provider_id, shared_identity_id, name, first_name, last_name, display_name,
                title, role_code, role_label, subrole, website, schwerpunkt, gender, opening_hours, fachbereich, languages,
                phone, email, license_number, licensing_country, licensing_valid_until, address_supplement, notes
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                $17, $18, $19, $20, $21, $23, $22
           )
           RETURNING id, created_at"#,
    )
    .bind(provider_id)
    .bind(shared_identity_id)
    .bind(doctor.name)
    .bind(doctor.first_name)
    .bind(doctor.last_name)
    .bind(doctor.display_name)
    .bind(doctor.title)
    .bind(doctor.role_code)
    .bind(doctor.role_label)
    .bind(doctor.subrole)
    .bind(doctor.website)
    .bind(doctor.schwerpunkt)
    .bind(doctor.gender)
    .bind(doctor.opening_hours)
    .bind(doctor.fachbereich)
    .bind(doctor.languages)
    .bind(doctor.phone)
    .bind(doctor.email)
    .bind(doctor.license_number)
    .bind(doctor.licensing_country)
    .bind(doctor.licensing_valid_until)
    .bind(doctor.notes)
    .bind(doctor.address_supplement)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23505") => {
            return err(
                StatusCode::CONFLICT,
                "Doctor is already linked to this provider",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to create doctor");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create doctor");
        }
    };

    let doctor_id: Uuid = match row.try_get("id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode doctor"),
    };
    if let Some(values) = specializations
        && let Err(resp) =
            sync_doctor_specializations_tx(&mut tx, doctor_id, &provider_type, &values).await
    {
        return resp;
    }
    if let Some(values) = insurance_providers
        && let Err(resp) =
            sync_doctor_insurances_tx(&mut tx, doctor_id, &provider_type, &values).await
    {
        return resp;
    }
    if let Some(values) = contacts
        && let Err(resp) =
            replace_person_contacts_tx(&mut tx, provider_id, Some(doctor_id), None, &values).await
    {
        return resp;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to commit doctor create transaction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create doctor");
    }

    let _ = audit(
        &state,
        auth.user_id,
        "create_provider_doctor",
        "provider_doctor",
        Some(doctor_id),
        Some(json!({ "provider_id": provider_id, "doctor_id": doctor_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.doctor_created",
        provider_id,
        json!({ "provider_id": provider_id, "doctor_id": doctor_id }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": doctor_id,
            "shared_identity_id": shared_identity_id,
            "created_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|v| v.to_rfc3339())
                .unwrap_or_default(),
        })),
    )
        .into_response()
}

pub(super) async fn update_doctor(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpsertDoctorRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let provider_type = match load_provider_type(&state, provider_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let doctor = match normalize_doctor_payload(body) {
        Ok(payload) => payload,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let current_title: Option<String> = match sqlx::query_scalar(
        r#"SELECT d.title
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           WHERE l.provider_id = $1 AND d.id = $2"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Doctor not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to load doctor title");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update doctor");
        }
    };
    if let Err(message) =
        validate_updated_doctor_title(doctor.title.as_deref(), current_title.as_deref())
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let specializations = doctor.specializations.clone();
    let insurance_providers = doctor.insurance_providers.clone();
    let contacts = doctor.contacts.clone();
    if provider_type == "non_medical"
        && specializations
            .as_ref()
            .is_some_and(|values| !values.is_empty())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor specializations are only allowed for medical providers",
        );
    }
    if provider_type == "non_medical"
        && insurance_providers
            .as_ref()
            .is_some_and(|values| !values.is_empty())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Doctor insurance providers are only allowed for medical providers",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to start doctor update transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update doctor");
        }
    };

    match sqlx::query(
        r#"UPDATE provider_doctors
           SET name = $3,
               first_name = $4,
               last_name = $5,
               display_name = $6,
               title = $7,
               role_code = $8,
               role_label = $9,
               subrole = $10,
               website = $11,
               schwerpunkt = $12,
               gender = $13,
               opening_hours = $14,
               fachbereich = $15,
               languages = $16,
               phone = $17,
               email = $18,
               license_number = $19,
               licensing_country = $20,
               licensing_valid_until = $21,
               address_supplement = $23,
               notes = $22
           WHERE id = $2
             AND EXISTS (
                 SELECT 1
                 FROM provider_doctor_links l
                 WHERE l.provider_id = $1
                   AND l.doctor_id = provider_doctors.id
             )"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .bind(doctor.name)
    .bind(doctor.first_name)
    .bind(doctor.last_name)
    .bind(doctor.display_name)
    .bind(doctor.title)
    .bind(doctor.role_code)
    .bind(doctor.role_label)
    .bind(doctor.subrole)
    .bind(doctor.website)
    .bind(doctor.schwerpunkt)
    .bind(doctor.gender)
    .bind(doctor.opening_hours)
    .bind(doctor.fachbereich)
    .bind(doctor.languages)
    .bind(doctor.phone)
    .bind(doctor.email)
    .bind(doctor.license_number)
    .bind(doctor.licensing_country)
    .bind(doctor.licensing_valid_until)
    .bind(doctor.notes)
    .bind(doctor.address_supplement)
    .execute(&mut *tx)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {}
        Ok(_) => return err(StatusCode::NOT_FOUND, "Doctor not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to update doctor");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update doctor");
        }
    }
    if provider_type != "non_medical" {
        if let Some(values) = specializations
            && let Err(resp) =
                sync_doctor_specializations_tx(&mut tx, doctor_id, &provider_type, &values).await
        {
            return resp;
        }
        if let Some(values) = insurance_providers
            && let Err(resp) =
                sync_doctor_insurances_tx(&mut tx, doctor_id, &provider_type, &values).await
        {
            return resp;
        }
    }
    if let Some(values) = contacts
        && let Err(resp) =
            replace_person_contacts_tx(&mut tx, provider_id, Some(doctor_id), None, &values).await
    {
        return resp;
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to commit doctor update transaction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update doctor");
    }

    let _ = audit(
        &state,
        auth.user_id,
        "update_provider_doctor",
        "provider_doctor",
        Some(doctor_id),
        Some(json!({ "provider_id": provider_id, "doctor_id": doctor_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.doctor_updated",
        provider_id,
        json!({ "provider_id": provider_id, "doctor_id": doctor_id }),
    )
    .await;

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn delete_doctor(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((provider_id, doctor_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersEdit) {
        return e;
    }
    if let Err(resp) = ensure_provider_access(&state, &auth, provider_id, true).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to start doctor delete transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
        }
    };

    let owner_provider_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT d.provider_id
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           WHERE l.provider_id = $1 AND l.doctor_id = $2
           FOR UPDATE OF d"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Doctor not found"),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to load doctor link");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
        }
    };

    let next_owner_provider_id = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT provider_id
           FROM provider_doctor_links
           WHERE doctor_id = $1 AND provider_id <> $2
           ORDER BY created_at, provider_id
           LIMIT 1"#,
    )
    .bind(doctor_id)
    .bind(provider_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to check remaining doctor links");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
        }
    };

    if next_owner_provider_id.is_none() {
        let has_references = match sqlx::query_scalar::<_, bool>(
            r#"SELECT
                   EXISTS(SELECT 1 FROM appointments WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM order_leistungen WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM order_service_group_participants WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM appointment_doctor_participants WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM order_visit_drafts WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM order_visit_draft_doctors WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_diagnoses WHERE doctor_id = $1 OR treating_doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_medications WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_examinations WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_procedures WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_clinical_verlauf WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_recommendations WHERE source_doctor_id = $1)
                OR EXISTS(SELECT 1 FROM patient_feedback_forms WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM cases WHERE zuweiser_doctor_id = $1)
                OR EXISTS(SELECT 1 FROM operationen WHERE doctor_id = $1)
                OR EXISTS(SELECT 1 FROM medikamente WHERE verordnender_arzt_id = $1)"#,
        )
        .bind(doctor_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to check doctor clinical/order references before delete");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
            }
        };
        if has_references {
            return err(
                StatusCode::CONFLICT,
                "Doctor is referenced by appointments, orders, or clinical records and cannot be deleted",
            );
        }
    }

    if let Err(e) =
        sqlx::query("DELETE FROM provider_doctor_links WHERE provider_id = $1 AND doctor_id = $2")
            .bind(provider_id)
            .bind(doctor_id)
            .execute(&mut *tx)
            .await
    {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to delete doctor link");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
    }
    if let Err(e) = sqlx::query(
        "DELETE FROM provider_person_contacts WHERE provider_id = $1 AND doctor_id = $2",
    )
    .bind(provider_id)
    .bind(doctor_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to delete provider doctor contacts");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
    }

    if let Some(new_owner_id) = next_owner_provider_id {
        if owner_provider_id == provider_id
            && let Err(e) =
                sqlx::query("UPDATE provider_doctors SET provider_id = $2 WHERE id = $1")
                    .bind(doctor_id)
                    .bind(new_owner_id)
                    .execute(&mut *tx)
                    .await
        {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to transfer doctor owner provider");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
        }
    } else if let Err(e) = sqlx::query("DELETE FROM provider_doctors WHERE id = $1")
        .bind(doctor_id)
        .execute(&mut *tx)
        .await
    {
        if let sqlx::Error::Database(db_err) = &e
            && db_err.code().as_deref() == Some("23503")
        {
            return err(
                StatusCode::CONFLICT,
                "Doctor is referenced by existing records and cannot be deleted",
            );
        }
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to delete provider doctor");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to commit doctor delete transaction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete doctor");
    }

    let _ = audit(
        &state,
        auth.user_id,
        "delete_provider_doctor",
        "provider_doctor",
        Some(doctor_id),
        Some(json!({ "provider_id": provider_id, "doctor_id": doctor_id })),
    )
    .await;
    realtime::publish_provider_event(
        &state,
        Some(auth.user_id),
        "provider.doctor_deleted",
        provider_id,
        json!({ "provider_id": provider_id, "doctor_id": doctor_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn ensure_doctor_belongs_to_provider(
    state: &AppState,
    provider_id: Uuid,
    doctor_id: Uuid,
) -> Result<(), axum::response::Response> {
    match sqlx::query(
        r#"SELECT doctor_id
           FROM provider_doctor_links
           WHERE provider_id = $1 AND doctor_id = $2"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Doctor not found")),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to validate provider doctor");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate doctor",
            ))
        }
    }
}
