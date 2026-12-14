use super::*;

pub(super) async fn replace_provider_contacts_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
    contacts: &[ProviderContactPayload],
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM provider_contacts WHERE provider_id = $1")
        .bind(provider_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to clear provider contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider contacts",
            )
        })?;

    if !contacts.is_empty() {
        let mut labels: Vec<Option<String>> = Vec::with_capacity(contacts.len());
        let mut departments: Vec<Option<String>> = Vec::with_capacity(contacts.len());
        let mut contact_kinds: Vec<String> = Vec::with_capacity(contacts.len());
        let mut contact_types: Vec<String> = Vec::with_capacity(contacts.len());
        let mut values: Vec<String> = Vec::with_capacity(contacts.len());
        let mut is_primaries: Vec<bool> = Vec::with_capacity(contacts.len());
        let mut notes: Vec<Option<String>> = Vec::with_capacity(contacts.len());

        for contact in contacts {
            labels.push(contact.label.clone());
            departments.push(contact.department.clone());
            contact_kinds.push(contact.contact_kind.clone());
            contact_types.push(contact.contact_type.clone());
            values.push(contact.value.clone());
            is_primaries.push(contact.is_primary);
            notes.push(contact.notes.clone());
        }

        sqlx::query(
            r#"INSERT INTO provider_contacts (
                    provider_id, label, department, contact_kind, contact_type,
                    value, is_primary, notes
               )
               SELECT $1, u.label, u.department, u.contact_kind, u.contact_type,
                      u.value, u.is_primary, u.notes
               FROM UNNEST(
                   $2::text[], $3::text[], $4::text[], $5::text[],
                   $6::text[], $7::bool[], $8::text[]
               ) AS u(label, department, contact_kind, contact_type, value, is_primary, notes)"#,
        )
        .bind(provider_id)
        .bind(&labels)
        .bind(&departments)
        .bind(&contact_kinds)
        .bind(&contact_types)
        .bind(&values)
        .bind(&is_primaries)
        .bind(&notes)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to insert provider contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update provider contacts",
            )
        })?;
    }

    Ok(())
}

pub(super) async fn replace_person_contacts_tx(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
    staff_id: Option<Uuid>,
    contacts: &[PersonContactPayload],
) -> Result<(), axum::response::Response> {
    let delete_sql = if doctor_id.is_some() {
        "DELETE FROM provider_person_contacts WHERE provider_id = $1 AND doctor_id = $2"
    } else {
        "DELETE FROM provider_person_contacts WHERE provider_id = $1 AND staff_id = $2"
    };
    sqlx::query(delete_sql)
        .bind(provider_id)
        .bind(doctor_id.or(staff_id))
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to clear person contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update person contacts",
            )
        })?;

    if !contacts.is_empty() {
        let mut contact_kinds: Vec<String> = Vec::with_capacity(contacts.len());
        let mut contact_types: Vec<String> = Vec::with_capacity(contacts.len());
        let mut values: Vec<String> = Vec::with_capacity(contacts.len());
        let mut is_primaries: Vec<bool> = Vec::with_capacity(contacts.len());
        let mut notes: Vec<Option<String>> = Vec::with_capacity(contacts.len());

        for contact in contacts {
            contact_kinds.push(contact.contact_kind.clone());
            contact_types.push(contact.contact_type.clone());
            values.push(contact.value.clone());
            is_primaries.push(contact.is_primary);
            notes.push(contact.notes.clone());
        }

        sqlx::query(
            r#"INSERT INTO provider_person_contacts (
                    provider_id, doctor_id, staff_id, contact_kind, contact_type,
                    value, is_primary, notes
               )
               SELECT $1, $2, $3, u.contact_kind, u.contact_type,
                      u.value, u.is_primary, u.notes
               FROM UNNEST($4::text[], $5::text[], $6::text[], $7::bool[], $8::text[])
                    AS u(contact_kind, contact_type, value, is_primary, notes)"#,
        )
        .bind(provider_id)
        .bind(doctor_id)
        .bind(staff_id)
        .bind(&contact_kinds)
        .bind(&contact_types)
        .bind(&values)
        .bind(&is_primaries)
        .bind(&notes)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to insert person contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update person contacts",
            )
        })?;
    }

    Ok(())
}

pub(super) async fn load_provider_contacts_json(
    state: &AppState,
    provider_id: Uuid,
    fallback_phone: Option<String>,
    fallback_email: Option<String>,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, label, department, contact_kind, contact_type, value, is_primary, notes, created_at
           FROM provider_contacts
           WHERE provider_id = $1
           ORDER BY contact_kind, is_primary DESC, contact_type, department NULLS LAST, created_at"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider contacts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider contacts",
        )
    })?;

    if rows.is_empty() {
        let mut contacts = Vec::new();
        if let Some(value) = fallback_phone.filter(|value| !value.trim().is_empty()) {
            contacts.push(json!({
                "id": Value::Null,
                "label": Value::Null,
                "department": Value::Null,
                "contact_kind": "phone",
                "contact_type": "work",
                "value": value,
                "is_primary": true,
                "notes": Value::Null,
            }));
        }
        if let Some(value) = fallback_email.filter(|value| !value.trim().is_empty()) {
            contacts.push(json!({
                "id": Value::Null,
                "label": Value::Null,
                "department": Value::Null,
                "contact_kind": "email",
                "contact_type": "work",
                "value": value,
                "is_primary": true,
                "notes": Value::Null,
            }));
        }
        return Ok(contacts);
    }

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").ok(),
                "label": row.try_get::<Option<String>, _>("label").unwrap_or_default(),
                "department": row.try_get::<Option<String>, _>("department").unwrap_or_default(),
                "contact_kind": row.try_get::<String, _>("contact_kind").unwrap_or_default(),
                "contact_type": row.try_get::<String, _>("contact_type").unwrap_or_else(|_| "work".to_string()),
                "value": row.try_get::<String, _>("value").unwrap_or_default(),
                "is_primary": row.try_get::<bool, _>("is_primary").unwrap_or(false),
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn load_person_contacts_json(
    state: &AppState,
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
    staff_id: Option<Uuid>,
    fallback_phone: Option<String>,
    fallback_email: Option<String>,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, contact_kind, contact_type, value, is_primary, notes, created_at
           FROM provider_person_contacts
           WHERE provider_id = $1
             AND ($2::uuid IS NULL OR doctor_id = $2)
             AND ($3::uuid IS NULL OR staff_id = $3)
           ORDER BY contact_kind, is_primary DESC, contact_type, created_at"#,
    )
    .bind(provider_id)
    .bind(doctor_id)
    .bind(staff_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load person contacts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load person contacts",
        )
    })?;

    if rows.is_empty()
        && let Some(contacts) = legacy_contacts_from_fields(fallback_phone, fallback_email)
    {
        return Ok(contacts
            .into_iter()
            .map(|contact| {
                json!({
                    "id": Value::Null,
                    "contact_kind": contact.contact_kind,
                    "contact_type": contact.contact_type,
                    "value": contact.value,
                    "is_primary": contact.is_primary,
                    "notes": contact.notes,
                })
            })
            .collect());
    }

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").ok(),
                "contact_kind": row.try_get::<String, _>("contact_kind").unwrap_or_default(),
                "contact_type": row.try_get::<String, _>("contact_type").unwrap_or_else(|_| "work".to_string()),
                "value": row.try_get::<String, _>("value").unwrap_or_default(),
                "is_primary": row.try_get::<bool, _>("is_primary").unwrap_or(false),
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn load_doctor_relationships_json(
    state: &AppState,
    auth: &AuthUser,
    doctor_id: Uuid,
    view_scope: &ProviderRuleScope,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT r.id, r.source_doctor_id, r.target_doctor_id, r.relationship_type,
                  r.description, r.notes, r.is_active, r.created_at, r.updated_at,
                  target.name AS target_doctor_name,
                  target.title AS target_doctor_title,
                  target.provider_id AS target_provider_id,
                  provider.name AS target_provider_name,
                  provider.provider_type AS target_provider_type
           FROM provider_doctor_relationships r
           JOIN provider_doctors target ON target.id = r.target_doctor_id
           JOIN providers provider ON provider.id = target.provider_id
           WHERE r.source_doctor_id = $1
           ORDER BY r.is_active DESC, provider.name, target.name"#,
    )
    .bind(doctor_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, doctor_id = %doctor_id, "Failed to load doctor relationships");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load doctor relationships",
        )
    })?;

    let mut relationships = Vec::with_capacity(rows.len());
    for row in rows {
        let target_provider_id = row
            .try_get::<Uuid, _>("target_provider_id")
            .unwrap_or_default();
        let target_provider_type = row
            .try_get::<String, _>("target_provider_type")
            .unwrap_or_default();
        if !can_access_provider_with_scope(
            state,
            auth,
            target_provider_id,
            &target_provider_type,
            AccessCapability::View,
            view_scope,
        )
        .await?
        {
            continue;
        }
        relationships.push(json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "source_doctor_id": row.try_get::<Uuid, _>("source_doctor_id").unwrap_or(doctor_id),
                "target_doctor_id": row.try_get::<Uuid, _>("target_doctor_id").unwrap_or_default(),
                "target_doctor_name": row.try_get::<String, _>("target_doctor_name").unwrap_or_default(),
                "target_doctor_title": row.try_get::<Option<String>, _>("target_doctor_title").unwrap_or_default(),
                "target_provider_id": target_provider_id,
                "target_provider_name": row.try_get::<String, _>("target_provider_name").unwrap_or_default(),
                "relationship_type": row.try_get::<String, _>("relationship_type").unwrap_or_else(|_| "professional".to_string()),
                "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        }));
    }
    Ok(relationships)
}

pub(super) async fn load_provider_staff_json(
    state: &AppState,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, provider_id, first_name, last_name, display_name, role,
                  department, gender, opening_hours, status, notes, is_active, created_at, updated_at
           FROM provider_staff
           WHERE provider_id = $1
           ORDER BY is_active DESC, role, display_name"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider staff");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider staff",
        )
    })?;

    let mut staff = Vec::with_capacity(rows.len());
    for row in rows {
        let staff_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let contacts =
            match load_person_contacts_json(state, provider_id, None, Some(staff_id), None, None)
                .await
            {
                Ok(items) => items,
                Err(resp) => return Err(resp),
            };
        staff.push(json!({
            "id": staff_id,
            "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or(provider_id),
            "first_name": row.try_get::<Option<String>, _>("first_name").unwrap_or_default(),
            "last_name": row.try_get::<Option<String>, _>("last_name").unwrap_or_default(),
            "display_name": row.try_get::<String, _>("display_name").unwrap_or_default(),
            "role": row.try_get::<String, _>("role").unwrap_or_default(),
            "department": row.try_get::<Option<String>, _>("department").unwrap_or_default(),
            "gender": row.try_get::<String, _>("gender").unwrap_or_else(|_| "unknown".to_string()),
            "opening_hours": row.try_get::<Option<String>, _>("opening_hours").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_else(|_| "active".to_string()),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
            "contacts": contacts,
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        }));
    }
    Ok(staff)
}

pub(super) async fn load_provider_children_json(
    state: &AppState,
    auth: &AuthUser,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let view_scope = load_provider_rule_scope(state, auth, AccessCapability::View).await?;
    let rows = sqlx::query(
        r#"SELECT id, name, provider_type, organization_level, address_city, address_country, is_active
           FROM providers
           WHERE parent_provider_id = $1
           ORDER BY organization_level, name"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider children");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider children",
        )
    })?;

    let mut children = Vec::with_capacity(rows.len());
    for row in rows {
        let child_provider_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let child_provider_type = row
            .try_get::<String, _>("provider_type")
            .unwrap_or_default();
        if !can_access_provider_with_scope(
            state,
            auth,
            child_provider_id,
            &child_provider_type,
            AccessCapability::View,
            &view_scope,
        )
        .await?
        {
            continue;
        }
        children.push(json!({
                "id": child_provider_id,
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "provider_type": child_provider_type,
                "organization_level": row.try_get::<String, _>("organization_level").unwrap_or_else(|_| "clinic".to_string()),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
        }));
    }
    Ok(children)
}

pub(super) async fn load_doctors_json<D: ProvidersDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    linked_patient_scope: &LinkedPatientScope,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let relationship_view_scope =
        load_provider_rule_scope(state, auth, AccessCapability::View).await?;
    let rows = sqlx::query(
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
           WHERE l.provider_id = $1
           ORDER BY CASE d.role_code
                      WHEN 'clinical_director' THEN 1
                      WHEN 'chefarzt' THEN 2
                      WHEN 'oberarzt' THEN 3
                      WHEN 'facharzt' THEN 4
                      WHEN 'assistenzarzt' THEN 5
                      ELSE 6
                    END,
                    d.name"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider doctors");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider doctors",
        )
    })?;

    let mut doctors = Vec::with_capacity(rows.len());
    for row in rows {
        let doctor_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let (specializations, insurance_providers, linked_patients) = tokio::join!(
            load_doctor_specializations_json(state, doctor_id),
            load_doctor_insurances_json(state, doctor_id),
            load_provider_patients_json(
                deps,
                state,
                auth,
                linked_patient_scope,
                provider_id,
                Some(doctor_id)
            ),
        );
        let specializations = specializations?;
        let insurance_providers = insurance_providers?;
        let linked_patients = linked_patients?;
        let linked_patient_count = linked_patients.items.len() as i64;
        let phone = row
            .try_get::<Option<String>, _>("phone")
            .unwrap_or_default();
        let email = row
            .try_get::<Option<String>, _>("email")
            .unwrap_or_default();
        let contacts = load_person_contacts_json(
            state,
            provider_id,
            Some(doctor_id),
            None,
            phone.clone(),
            email.clone(),
        )
        .await?;
        let relationships =
            load_doctor_relationships_json(state, auth, doctor_id, &relationship_view_scope)
                .await?;
        doctors.push(json!({
            "id": doctor_id,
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
            "phone": phone,
            "email": email,
            "contacts": contacts,
            "linked_patients": linked_patients.items,
            "license_number": row.try_get::<Option<String>, _>("license_number").unwrap_or_default(),
            "licensing_country": row.try_get::<Option<String>, _>("licensing_country").unwrap_or_default(),
            "licensing_valid_until": row.try_get::<Option<chrono::NaiveDate>, _>("licensing_valid_until").unwrap_or_default().map(|v| v.to_string()),
            "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "patient_count": linked_patient_count,
            "appointment_count": if linked_patients.restricted {
                0
            } else {
                row.try_get::<i64, _>("appointment_count").unwrap_or_default()
            },
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "relationships": relationships,
        }));
    }

    Ok(doctors)
}

pub(super) async fn load_services_json(
    state: &AppState,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT s.id, s.provider_id, s.service_name, s.description, s.price, s.currency,
                  s.price_type, s.price_from, s.price_to, s.price_note,
                  s.valid_from, s.valid_to, s.created_at,
                  s.taxonomy_node_id, s.taxonomy_attributes,
                  ptn.code AS taxonomy_node_code,
                  ptn.name_de AS taxonomy_node_name_de,
                  ptn.name_ru AS taxonomy_node_name_ru
           FROM service_catalog s
           LEFT JOIN provider_taxonomy_nodes ptn ON ptn.id = s.taxonomy_node_id
           WHERE s.provider_id = $1
           ORDER BY s.service_name, s.valid_from DESC"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider services");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider services",
        )
    })?;

    let mut services = Vec::with_capacity(rows.len());
    for row in rows {
        services.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or(provider_id),
            "service_name": row.try_get::<String, _>("service_name").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "price": row.try_get::<rust_decimal::Decimal, _>("price").unwrap_or(rust_decimal::Decimal::ZERO),
            "price_type": row.try_get::<String, _>("price_type").unwrap_or_else(|_| "fixed".to_string()),
            "price_from": row.try_get::<Option<rust_decimal::Decimal>, _>("price_from").unwrap_or_default(),
            "price_to": row.try_get::<Option<rust_decimal::Decimal>, _>("price_to").unwrap_or_default(),
            "price_note": row.try_get::<Option<String>, _>("price_note").unwrap_or_default(),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "valid_from": row.try_get::<chrono::NaiveDate, _>("valid_from").map(|v| v.to_string()).unwrap_or_default(),
            "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|v| v.to_string()),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "taxonomy_node_id": row.try_get::<Option<Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
            "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
            "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
            "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
            "taxonomy_attributes": row.try_get::<Value, _>("taxonomy_attributes").unwrap_or_else(|_| json!({})),
        }));
    }

    Ok(services)
}

pub(super) async fn load_provider_templates_json(
    state: &AppState,
    provider_id: Uuid,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT pt.id, pt.provider_id, pt.doctor_id, pt.label, pt.description, pt.art,
                  pt.category, pt.default_auto_name, pt.default_status,
                  pt.default_visibility, pt.is_medical, pt.supported_languages,
                  pt.body_de, pt.body_en, pt.body_uk, pt.body_ru,
                  pt.notes, pt.is_active, pt.auto_send_on_confirmed_appointment,
                  pt.created_at, pt.updated_at,
                  doctor.name AS doctor_name
           FROM provider_templates pt
           LEFT JOIN provider_doctors doctor ON doctor.id = pt.doctor_id
           WHERE pt.provider_id = $1
           ORDER BY pt.is_active DESC, pt.label, pt.created_at DESC"#,
    )
    .bind(provider_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, "Failed to load provider templates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider templates",
        )
    })?;

    let mut templates = Vec::with_capacity(rows.len());
    for row in rows {
        templates.push(json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or(provider_id),
            "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
            "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
            "label": row.try_get::<String, _>("label").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "art": row.try_get::<String, _>("art").unwrap_or_default(),
            "category": row.try_get::<String, _>("category").unwrap_or_default(),
            "default_auto_name": row.try_get::<String, _>("default_auto_name").unwrap_or_default(),
            "default_status": row.try_get::<String, _>("default_status").unwrap_or_else(|_| "draft".to_string()),
            "default_visibility": row.try_get::<String, _>("default_visibility").unwrap_or_else(|_| "patient_visible".to_string()),
            "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(true),
            "supported_languages": row.try_get::<Vec<String>, _>("supported_languages").unwrap_or_default(),
            "body_de": row.try_get::<Option<String>, _>("body_de").unwrap_or_default(),
            "body_en": row.try_get::<Option<String>, _>("body_en").unwrap_or_default(),
            "body_uk": row.try_get::<Option<String>, _>("body_uk").unwrap_or_default(),
            "body_ru": row.try_get::<Option<String>, _>("body_ru").unwrap_or_default(),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
            "auto_send_on_confirmed_appointment": row.try_get::<bool, _>("auto_send_on_confirmed_appointment").unwrap_or(false),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }));
    }

    Ok(templates)
}

pub(super) async fn load_provider_patients_json<D: ProvidersDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    scope: &LinkedPatientScope,
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
) -> Result<ProviderLinkedPatients, axum::response::Response> {
    if scope.none {
        return Ok(ProviderLinkedPatients {
            items: Vec::new(),
            restricted: true,
        });
    }
    let appointment_scope = access::AppointmentScope::for_role(auth.role);
    let awaits_first_interpreter = access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH links AS (
                SELECT a.patient_id,
                       COUNT(*)::bigint AS appointment_count,
                       COUNT(*) FILTER (WHERE
                  NOT ($15::boolean AND a.appointment_type = 'medical')
                  AND (
                      $9::boolean
                      OR ($13::boolean AND a.interpreter_id = $10)
                      OR ($11::boolean AND a.owner_user_id = $10)
                      OR ($14::boolean AND (
                          a.interpreter_id IS NOT NULL
                          OR EXISTS (SELECT 1 FROM interpreter_reports report WHERE report.appointment_id = a.id)
                          OR {awaits_first_interpreter}
                      ))
                      OR ($12::boolean AND EXISTS (
                          SELECT 1 FROM patient_assignments assignment
                          WHERE assignment.patient_id = a.patient_id
                            AND assignment.user_id = $10
                            AND assignment.revoked_at IS NULL
                      ))
                  ))::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX((a.date::timestamp + COALESCE(a.time_start, TIME '00:00')) AT TIME ZONE 'Europe/Berlin') AS last_interaction_at
                FROM appointments a
                WHERE a.provider_id = $1
                  AND ($2::uuid IS NULL OR a.doctor_id = $2)
                  AND $8::boolean = false
                GROUP BY a.patient_id

                UNION ALL

                SELECT o.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       COUNT(*)::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS last_interaction_at
                FROM order_leistungen ol
                JOIN orders o ON o.id = ol.order_id
                WHERE ol.provider_id = $1
                  AND ($2::uuid IS NULL OR ol.doctor_id = $2)
                GROUP BY o.patient_id

                UNION ALL

                SELECT cs.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       COUNT(*)::bigint AS concierge_count,
                       MAX(COALESCE(cs.starts_at, cs.completed_at, cs.updated_at, cs.created_at)) AS last_interaction_at
                FROM concierge_services cs
                WHERE cs.provider_id = $1
                  AND $2::uuid IS NULL
                  AND $8::boolean = false
                GROUP BY cs.patient_id

                UNION ALL

                SELECT pd.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pd.created_at) AS last_interaction_at
                FROM patient_diagnoses pd
                WHERE (
                    ($2::uuid IS NULL AND pd.provider_id = $1)
                    OR ($2::uuid IS NOT NULL AND (pd.doctor_id = $2 OR pd.treating_doctor_id = $2))
                  )
                  AND $8::boolean = false
                GROUP BY pd.patient_id

                UNION ALL

                SELECT pm.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pm.created_at) AS last_interaction_at
                FROM patient_medications pm
                WHERE pm.provider_id = $1
                  AND ($2::uuid IS NULL OR pm.doctor_id = $2)
                  AND $8::boolean = false
                GROUP BY pm.patient_id

                UNION ALL

                SELECT pe.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pe.created_at) AS last_interaction_at
                FROM patient_examinations pe
                WHERE pe.provider_id = $1
                  AND ($2::uuid IS NULL OR pe.doctor_id = $2)
                  AND $8::boolean = false
                GROUP BY pe.patient_id

                UNION ALL

                SELECT pp.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pp.created_at) AS last_interaction_at
                FROM patient_procedures pp
                WHERE pp.provider_id = $1
                  AND ($2::uuid IS NULL OR pp.doctor_id = $2)
                  AND $8::boolean = false
                GROUP BY pp.patient_id

                UNION ALL

                SELECT pr.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS scoped_appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pr.created_at) AS last_interaction_at
                FROM patient_recommendations pr
                JOIN provider_doctor_links pdl
                  ON pdl.doctor_id = pr.source_doctor_id
                 AND pdl.provider_id = $1
                WHERE ($2::uuid IS NULL OR pr.source_doctor_id = $2)
                  AND $8::boolean = false
                GROUP BY pr.patient_id
            ),
            linked AS (
                SELECT patient_id,
                       SUM(appointment_count)::bigint AS appointment_count,
                       SUM(scoped_appointment_count)::bigint AS scoped_appointment_count,
                       SUM(leistung_count)::bigint AS leistung_count,
                       SUM(concierge_count)::bigint AS concierge_count,
                       MAX(last_interaction_at) AS last_interaction_at
                FROM links
                GROUP BY patient_id
            ),
            scoped AS (
                SELECT p.id, p.patient_id, p.first_name, p.last_name,
                       p.address_supplement, p.address_street, p.address_city, p.address_zip, p.address_country,
                       l.appointment_count, l.scoped_appointment_count, l.leistung_count, l.concierge_count,
                       l.last_interaction_at,
                       (
                           p.id = ANY($5::uuid[])
                           OR (
                               NOT (p.id = ANY($6::uuid[]))
                               AND CASE
                                   WHEN $7::boolean IS NOT NULL THEN $7::boolean
                                   ELSE $3::boolean = false OR p.id = ANY($4::uuid[])
                               END
                           )
                       ) AS visible
                FROM linked l
                JOIN patients p ON p.id = l.patient_id
            )
            -- The single summary row keeps the hidden count even when the
            -- caller sees none of the linked patients.
            SELECT visible_rows.*, summary.hidden_count
            FROM (
                SELECT COUNT(*) FILTER (WHERE visible IS NOT TRUE)::bigint AS hidden_count
                FROM scoped
            ) summary
            LEFT JOIN LATERAL (
                SELECT s.id, s.patient_id, s.first_name, s.last_name,
                       s.address_supplement, s.address_street, s.address_city, s.address_zip, s.address_country,
                       s.appointment_count, s.scoped_appointment_count, s.leistung_count, s.concierge_count,
                       s.last_interaction_at
                FROM scoped s
                WHERE s.visible
                ORDER BY s.last_interaction_at DESC, s.last_name, s.first_name
                LIMIT 200
            ) visible_rows ON true
            ORDER BY visible_rows.last_interaction_at DESC,
                     visible_rows.last_name,
                     visible_rows.first_name"#
    )))
    .bind(provider_id)
    .bind(doctor_id)
    .bind(scope.requires_assignment)
    .bind(&scope.baseline_patient_ids)
    .bind(&scope.allowed_record_ids)
    .bind(&scope.record_rule_ids)
    .bind(scope.all_decision)
    .bind(scope.finance_only)
    .bind(appointment_scope.all)
    .bind(auth.user_id)
    .bind(appointment_scope.as_owner)
    .bind(appointment_scope.via_patient_assignment)
    .bind(appointment_scope.as_interpreter)
    .bind(appointment_scope.interpreter_team)
    .bind(deps.is_blocked_slot(auth, "medical"))
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = ?doctor_id, "Failed to load provider patients");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider patients",
        )
    })?;

    let restricted = scope.finance_only
        || rows.first().is_some_and(|row| {
            row.try_get::<i64, _>("hidden_count")
                .is_ok_and(|hidden| hidden > 0)
        })
        || rows.iter().any(|row| {
            row.try_get::<Option<i64>, _>("appointment_count")
                .ok()
                .flatten()
                != row
                    .try_get::<Option<i64>, _>("scoped_appointment_count")
                    .ok()
                    .flatten()
        });
    let mut patients = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(id) = row.try_get::<Option<Uuid>, _>("id").ok().flatten() else {
            continue;
        };
        let address = |column: &str| -> Option<String> {
            if scope.finance_only {
                None
            } else {
                row.try_get::<Option<String>, _>(column).unwrap_or_default()
            }
        };
        patients.push(json!({
            "id": id,
            "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            "first_name": row.try_get::<String, _>("first_name").unwrap_or_default(),
            "last_name": row.try_get::<String, _>("last_name").unwrap_or_default(),
            "address_supplement": address("address_supplement"),
            "address_street": address("address_street"),
            "address_city": address("address_city"),
            "address_zip": address("address_zip"),
            "address_country": address("address_country"),
            "appointment_count": row.try_get::<i64, _>("scoped_appointment_count").unwrap_or_default(),
            "leistung_count": row.try_get::<i64, _>("leistung_count").unwrap_or_default(),
            "concierge_count": row.try_get::<i64, _>("concierge_count").unwrap_or_default(),
            "last_interaction_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("last_interaction_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        }));
    }

    Ok(ProviderLinkedPatients {
        items: patients,
        restricted,
    })
}

pub(super) async fn load_provider_interactions_json<D: ProvidersDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    scope: &LinkedPatientScope,
    provider_id: Uuid,
    doctor_id: Option<Uuid>,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    if scope.none || provider_prices_hidden(auth.role) {
        return Ok(Vec::new());
    }
    let appointment_scope = access::AppointmentScope::for_role(auth.role);
    let awaits_first_interpreter = access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT kind, interaction_id, patient_uuid, patient_id, patient_name, doctor_id, doctor_name,
                  order_id, order_number, status, title, appointment_type, location, notes,
                  occurred_at, quantity, unit_price, currency
           FROM (
                SELECT 'appointment'::text AS kind,
                       a.id AS interaction_id,
                       p.id AS patient_uuid,
                       p.patient_id AS patient_id,
                       CONCAT_WS(' ', p.first_name, p.last_name) AS patient_name,
                       a.doctor_id AS doctor_id,
                       d.name AS doctor_name,
                       a.order_id AS order_id,
                       o.order_number AS order_number,
                       a.status AS status,
                       a.title AS title,
                       a.appointment_type AS appointment_type,
                       a.location AS location,
                       a.notes AS notes,
                       (a.date::timestamp + COALESCE(a.time_start, TIME '00:00')) AT TIME ZONE 'Europe/Berlin' AS occurred_at,
                       NULL::numeric AS quantity,
                       NULL::numeric AS unit_price,
                       NULL::text AS currency
                FROM appointments a
                JOIN patients p ON p.id = a.patient_id
                LEFT JOIN provider_doctors d ON d.id = a.doctor_id
                LEFT JOIN orders o ON o.id = a.order_id
                WHERE a.provider_id = $1
                  AND ($2::uuid IS NULL OR a.doctor_id = $2)
                  AND NOT ($15::boolean AND a.appointment_type = 'medical')
                  AND (
                      $9::boolean
                      OR ($13::boolean AND a.interpreter_id = $10)
                      OR ($11::boolean AND a.owner_user_id = $10)
                      OR ($14::boolean AND (
                          a.interpreter_id IS NOT NULL
                          OR EXISTS (SELECT 1 FROM interpreter_reports report WHERE report.appointment_id = a.id)
                          OR {awaits_first_interpreter}
                      ))
                      OR ($12::boolean AND EXISTS (
                          SELECT 1 FROM patient_assignments assignment
                          WHERE assignment.patient_id = a.patient_id
                            AND assignment.user_id = $10
                            AND assignment.revoked_at IS NULL
                      ))
                  )

                UNION ALL

                SELECT 'leistung'::text AS kind,
                       ol.id AS interaction_id,
                       p.id AS patient_uuid,
                       p.patient_id AS patient_id,
                       CONCAT_WS(' ', p.first_name, p.last_name) AS patient_name,
                       ol.doctor_id AS doctor_id,
                       d.name AS doctor_name,
                       o.id AS order_id,
                       o.order_number AS order_number,
                       ol.status AS status,
                       ol.description AS title,
                       NULL::text AS appointment_type,
                       NULL::text AS location,
                       -- Lines billed from an interpreter report may carry the
                       -- report's free text; it stays with the appointment.
                       CASE WHEN ol.source_interpreter_report_id IS NULL
                            THEN ol.notes END AS notes,
                       COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS occurred_at,
                       ol.quantity AS quantity,
                       ol.unit_price AS unit_price,
                       ol.currency AS currency
                FROM order_leistungen ol
                JOIN orders o ON o.id = ol.order_id
                JOIN patients p ON p.id = o.patient_id
                LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
                WHERE ol.provider_id = $1
                  AND ($2::uuid IS NULL OR ol.doctor_id = $2)

                UNION ALL

                SELECT 'concierge_service'::text AS kind,
                       cs.id AS interaction_id,
                       p.id AS patient_uuid,
                       p.patient_id AS patient_id,
                       CONCAT_WS(' ', p.first_name, p.last_name) AS patient_name,
                       NULL::uuid AS doctor_id,
                       NULL::text AS doctor_name,
                       a.order_id AS order_id,
                       o.order_number AS order_number,
                       cs.status AS status,
                       cs.title AS title,
                       cs.service_kind AS appointment_type,
                       COALESCE(cs.vendor_name, cs.booking_reference) AS location,
                       COALESCE(cs.service_notes, cs.vendor_contact, cs.billing_notes) AS notes,
                       COALESCE(cs.starts_at, cs.completed_at, cs.updated_at, cs.created_at) AS occurred_at,
                       NULL::numeric AS quantity,
                       COALESCE(cs.actual_cost, cs.cost_estimate) AS unit_price,
                       cs.currency AS currency
                FROM concierge_services cs
                JOIN patients p ON p.id = cs.patient_id
                LEFT JOIN appointments a ON a.id = cs.appointment_id
                LEFT JOIN orders o ON o.id = a.order_id
                WHERE cs.provider_id = $1
                  AND $2::uuid IS NULL
            ) interactions
           WHERE ($8::boolean = false OR kind = 'leistung')
             AND (
               patient_uuid = ANY($5::uuid[])
               OR (
                  NOT (patient_uuid = ANY($6::uuid[]))
                  AND CASE
                      WHEN $7::boolean IS NOT NULL THEN $7::boolean
                      ELSE $3::boolean = false OR patient_uuid = ANY($4::uuid[])
                  END
               )
             )
           ORDER BY occurred_at DESC, patient_name, title
           LIMIT 200"#
    )))
    .bind(provider_id)
    .bind(doctor_id)
    .bind(scope.requires_assignment)
    .bind(&scope.baseline_patient_ids)
    .bind(&scope.allowed_record_ids)
    .bind(&scope.record_rule_ids)
    .bind(scope.all_decision)
    .bind(scope.finance_only)
    .bind(appointment_scope.all)
    .bind(auth.user_id)
    .bind(appointment_scope.as_owner)
    .bind(appointment_scope.via_patient_assignment)
    .bind(appointment_scope.as_interpreter)
    .bind(appointment_scope.interpreter_team)
    .bind(deps.is_blocked_slot(auth, "medical"))
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, provider_id = %provider_id, doctor_id = ?doctor_id, "Failed to load provider interactions");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load provider interactions",
        )
    })?;

    let mut interactions = Vec::with_capacity(rows.len());
    for row in rows {
        interactions.push(json!({
            "kind": row.try_get::<String, _>("kind").unwrap_or_default(),
            "id": row.try_get::<Uuid, _>("interaction_id").unwrap_or_default(),
            "patient_uuid": row.try_get::<Uuid, _>("patient_uuid").unwrap_or_default(),
            "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
            "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
            "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "appointment_type": row.try_get::<Option<String>, _>("appointment_type").unwrap_or_default(),
            "location": row.try_get::<Option<String>, _>("location").unwrap_or_default(),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "occurred_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("occurred_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "quantity": row.try_get::<Option<rust_decimal::Decimal>, _>("quantity").unwrap_or_default(),
            "unit_price": row.try_get::<Option<rust_decimal::Decimal>, _>("unit_price").unwrap_or_default(),
            "currency": row.try_get::<Option<String>, _>("currency").unwrap_or_default(),
        }));
    }

    Ok(interactions)
}
