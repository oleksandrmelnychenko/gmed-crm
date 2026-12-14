use axum::{
    Json, Router,
    extract::{Extension, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashMap;
use uuid::Uuid;

use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::AccessCapability;
use gmed_domain::role::Role;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;

pub struct LinkedPatientScopeData {
    pub none: bool,
    pub finance_only: bool,
    pub requires_assignment: bool,
    pub baseline_patient_ids: Vec<Uuid>,
    pub allowed_record_ids: Vec<Uuid>,
    pub record_rule_ids: Vec<Uuid>,
    pub all_decision: Option<bool>,
}

pub trait ProviderPeopleAccess: Clone + Send + Sync + 'static {
    type ProviderScope: Send + Sync;

    fn can_access_linked_patient(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn load_provider_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        capability: AccessCapability,
    ) -> impl std::future::Future<Output = Result<Self::ProviderScope, axum::response::Response>> + Send;

    fn can_access_provider_with_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
        provider_id: Uuid,
        provider_type: &str,
        capability: AccessCapability,
        scope: &Self::ProviderScope,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn load_linked_patient_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<LinkedPatientScopeData, axum::response::Response>> + Send;
}

pub fn router_with_access<A: ProviderPeopleAccess>(access: A) -> Router<AppState> {
    Router::new().route(
        "/provider-people",
        get(move |state, auth, query| list_provider_people(state, auth, query, access.clone())),
    )
}

#[derive(Deserialize)]
struct ProviderPeopleQuery {
    person_type: Option<String>,
    search: Option<String>,
    provider_id: Option<Uuid>,
    provider_type: Option<String>,
    provider_taxonomy_node_id: Option<Uuid>,
    taxonomy_node_id: Option<Uuid>,
    fachbereich: Option<String>,
    specialization: Option<String>,
    specializations: Option<String>,
    role: Option<String>,
    gender: Option<String>,
    patient_id: Option<Uuid>,
    active_only: Option<bool>,
    insurance_provider: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PersonTypeFilter {
    Doctor,
    Staff,
    All,
}

async fn list_provider_people<A: ProviderPeopleAccess>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ProviderPeopleQuery>,
    access: A,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Concierge,
        Role::Billing,
        Role::Sales,
    ]) {
        return e;
    }

    let person_type = match parse_person_type(query.person_type) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let requested_provider_type = normalize_optional(query.provider_type);
    if let Some(ref provider_type) = requested_provider_type
        && !matches!(provider_type.as_str(), "medical" | "non_medical")
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid provider type");
    }
    let provider_type = if auth.role == Role::Concierge {
        Some("non_medical".to_string())
    } else if requested_provider_type.is_none() && person_type == PersonTypeFilter::Doctor {
        Some("medical".to_string())
    } else {
        requested_provider_type
    };

    let gender = normalize_optional(query.gender).map(|value| value.to_lowercase());
    if let Some(ref gender) = gender
        && !matches!(gender.as_str(), "male" | "female" | "unknown")
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid gender");
    }

    let provider_id = query.provider_id;
    let provider_taxonomy_node_id = query.provider_taxonomy_node_id.or(query.taxonomy_node_id);
    let patient_id = query.patient_id;
    if let Some(pid) = patient_id {
        match access.can_access_linked_patient(&state, &auth, pid).await {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::FORBIDDEN,
                    "Patient-linked provider filtering requires patient access",
                );
            }
            Err(resp) => return resp,
        }
    }
    let provider_view_scope = match access
        .load_provider_rule_scope(&state, &auth, AccessCapability::View)
        .await
    {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let search_term = normalize_optional(query.search).unwrap_or_default();
    let fachbereich_terms = normalize_filter_terms([query.fachbereich]);
    let specialization_terms =
        normalize_filter_terms([query.specialization, query.specializations]);
    let role = normalize_optional(query.role).map(|value| value.to_lowercase());
    let role_pattern = role
        .as_ref()
        .map(|value| format!("%{value}%"))
        .unwrap_or_else(|| "%%".to_string());
    let active_only = query.active_only.unwrap_or(true);
    let insurance_provider_terms = normalize_filter_terms([query.insurance_provider]);
    let has_insurance_provider_filter = !insurance_provider_terms.is_empty();

    let mut items = Vec::new();
    if matches!(
        person_type,
        PersonTypeFilter::Doctor | PersonTypeFilter::All
    ) {
        match load_doctor_people(
            &access,
            &state,
            &auth,
            &provider_view_scope,
            active_only,
            provider_id,
            provider_taxonomy_node_id,
            patient_id,
            provider_type.as_deref(),
            &search_term,
            &fachbereich_terms,
            &specialization_terms,
            role.as_deref(),
            &role_pattern,
            gender.as_deref(),
            &insurance_provider_terms,
        )
        .await
        {
            Ok(mut doctors) => items.append(&mut doctors),
            Err(resp) => return resp,
        }
    }

    if matches!(person_type, PersonTypeFilter::Staff | PersonTypeFilter::All)
        && patient_id.is_none()
        && fachbereich_terms.is_empty()
        && specialization_terms.is_empty()
        && !has_insurance_provider_filter
    {
        match load_staff_people(
            &access,
            &state,
            &auth,
            &provider_view_scope,
            active_only,
            provider_id,
            provider_taxonomy_node_id,
            provider_type.as_deref(),
            &search_term,
            role.as_deref(),
            &role_pattern,
            gender.as_deref(),
        )
        .await
        {
            Ok(mut staff) => items.append(&mut staff),
            Err(resp) => return resp,
        }
    }

    items.sort_by(|left, right| {
        let left_key = sort_key(left);
        let right_key = sort_key(right);
        left_key.cmp(&right_key)
    });

    Json(items).into_response()
}

#[allow(clippy::too_many_arguments)]
async fn load_doctor_people<A: ProviderPeopleAccess>(
    access: &A,
    state: &AppState,
    auth: &AuthUser,
    provider_view_scope: &A::ProviderScope,
    active_only: bool,
    provider_id: Option<Uuid>,
    provider_taxonomy_node_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    provider_type: Option<&str>,
    search_term: &str,
    fachbereich_terms: &[String],
    specialization_terms: &[String],
    role: Option<&str>,
    role_pattern: &str,
    gender: Option<&str>,
    insurance_provider_terms: &[String],
) -> Result<Vec<Value>, axum::response::Response> {
    let can_view_medical = auth.can(Capability::PatientsMedicalView);
    let is_billing = auth.role == Role::Billing;
    let is_concierge = auth.role == Role::Concierge;
    let rows = sqlx::query(
        r#"SELECT d.id, l.provider_id, d.shared_identity_id, d.name, d.first_name, d.last_name, d.display_name,
                  d.title, d.role_code, d.role_label, to_jsonb(d)->>'subrole' AS subrole,
                  to_jsonb(d)->>'website' AS website, to_jsonb(d)->>'schwerpunkt' AS schwerpunkt,
                  d.gender, d.opening_hours, d.fachbereich, d.languages, d.phone, d.email,
                  d.license_number, d.licensing_country, d.licensing_valid_until, d.address_supplement, d.notes,
                  d.created_at,
                  p.name AS provider_name,
                  p.provider_type AS provider_type,
                  jsonb_build_object(
                      'id', p.id,
                      'name', p.name,
                      'provider_type', p.provider_type,
                      'legal_name', p.legal_name,
                      'tax_id', p.tax_id,
                      'address_supplement', p.address_supplement,
                      'address_city', p.address_city,
                      'address_country', p.address_country,
                      'parent_provider_id', p.parent_provider_id,
                      'parent_provider_name', parent.name,
                      'organization_level', p.organization_level,
                      'is_active', p.is_active
                  ) AS provider,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'id', ms.id,
                              'code', ms.code,
                              'name_en', ms.name_en,
                              'name_de', ms.name_de,
                              'name_ru', ms.name_ru,
                              'is_active', ms.is_active,
                              'is_primary', ds.is_primary
                          )
                          ORDER BY ds.is_primary DESC, ms.sort_order, ms.name_en
                      )
                      FROM provider_doctor_specializations ds
                      JOIN medical_specializations ms ON ms.id = ds.specialization_id
                      WHERE ds.doctor_id = d.id
                  ), '[]'::jsonb) AS specializations,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'id', ip.id,
                              'name', ip.name,
                              'is_active', ip.is_active
                          )
                          ORDER BY ip.name
                      )
                      FROM provider_doctor_insurances di
                      JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
                      WHERE di.doctor_id = d.id
                  ), '[]'::jsonb) AS insurance_providers,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'id', pc.id,
                              'contact_kind', pc.contact_kind,
                              'contact_type', pc.contact_type,
                              'value', pc.value,
                              'is_primary', pc.is_primary,
                              'notes', pc.notes
                          )
                          ORDER BY pc.contact_kind, pc.is_primary DESC, pc.contact_type, pc.created_at
                      )
                      FROM provider_person_contacts pc
                      WHERE pc.doctor_id = d.id
                        AND pc.provider_id = p.id
                  ), '[]'::jsonb) AS contacts,
                  (
                      SELECT COUNT(DISTINCT a.patient_id)
                      FROM appointments a
                      WHERE a.doctor_id = d.id
                        AND a.provider_id = p.id
                  ) AS patient_count,
                  (
                      SELECT COUNT(*)
                      FROM appointments a
                      WHERE a.doctor_id = d.id
                        AND a.provider_id = p.id
                  ) AS appointment_count
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           JOIN providers p ON p.id = l.provider_id
           LEFT JOIN providers parent ON parent.id = p.parent_provider_id
           WHERE ($1::bool = false OR p.is_active = true)
             AND ($2::uuid IS NULL OR p.id = $2)
             AND ($3::text IS NULL OR p.provider_type = $3)
             AND (
                 $4::text = ''
                 OR POSITION(de_normalize($4) IN de_normalize(concat_ws(' ',
                      d.name, d.display_name, d.first_name, d.last_name,
                      d.title, d.role_code, d.role_label,
                      to_jsonb(d)->>'subrole', d.fachbereich,
                      d.license_number, d.licensing_country, d.phone, d.email,
                      p.name, p.legal_name, p.tax_id, p.address_city, p.address_country
                    ))) > 0
                 OR EXISTS (
                     SELECT 1
                     FROM provider_person_contacts pc
                     WHERE pc.doctor_id = d.id
                       AND pc.provider_id = p.id
                       AND POSITION(de_normalize($4) IN de_normalize(pc.value)) > 0
                 )
                 OR EXISTS (
                     SELECT 1
	                     FROM provider_doctor_specializations ds
	                     JOIN medical_specializations ms ON ms.id = ds.specialization_id
	                     WHERE ds.doctor_id = d.id
	                       AND POSITION(de_normalize($4) IN de_normalize(concat_ws(' ', ms.code, ms.name_en, ms.name_de, ms.name_ru))) > 0
	                 )
	                 OR EXISTS (
	                     SELECT 1
	                     FROM provider_doctor_insurances di
	                     JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
	                     WHERE di.doctor_id = d.id
	                       AND POSITION(de_normalize($4) IN de_normalize(ip.name)) > 0
	                 )
	             )
             AND (
                 cardinality($5::text[]) = 0
                 OR EXISTS (
                     SELECT 1
                     FROM unnest($5::text[]) AS wanted(value)
                     WHERE lower(COALESCE(d.fachbereich, '')) LIKE '%' || wanted.value || '%'
                 )
             )
             AND (
                 cardinality($6::text[]) = 0
                 OR EXISTS (
                     SELECT 1
                     FROM provider_doctor_specializations ds
                     JOIN medical_specializations ms ON ms.id = ds.specialization_id
                     WHERE ds.doctor_id = d.id
                       AND EXISTS (
                           SELECT 1
                           FROM unnest($6::text[]) AS wanted(value)
                           WHERE lower(ms.code) LIKE '%' || wanted.value || '%'
                              OR lower(ms.name_en) LIKE '%' || wanted.value || '%'
                              OR lower(COALESCE(ms.name_de, '')) LIKE '%' || wanted.value || '%'
                              OR lower(COALESCE(ms.name_ru, '')) LIKE '%' || wanted.value || '%'
                       )
                 )
             )
             AND (
                 $7::text IS NULL
                 OR lower(COALESCE(d.role_code, '')) = $7
                 OR lower(COALESCE(d.role_label, '')) = $7
                 OR lower(COALESCE(to_jsonb(d)->>'subrole', '')) = $7
                 OR COALESCE(d.role_label, '') ILIKE $8
                 OR COALESCE(to_jsonb(d)->>'subrole', '') ILIKE $8
             )
             AND ($9::text IS NULL OR d.gender = $9)
             AND (
                 $10::uuid IS NULL
                 OR (
                     NOT $14::bool
                     AND EXISTS (
                         SELECT 1
                         FROM appointments a
                         WHERE a.doctor_id = d.id
                           AND a.provider_id = p.id
                           AND a.patient_id = $10
                           AND (NOT $15::bool OR a.appointment_type <> 'medical')
                     )
                 )
                 OR EXISTS (
                     SELECT 1
                     FROM order_leistungen ol
                     JOIN orders o ON o.id = ol.order_id
                     WHERE ol.doctor_id = d.id
                       AND ol.provider_id = p.id
                       AND o.patient_id = $10
                 )
                 OR (
                     $13::bool
                     AND (
                         EXISTS (
                             SELECT 1
                             FROM patient_diagnoses pd
                             WHERE (pd.doctor_id = d.id OR pd.treating_doctor_id = d.id)
                               AND pd.patient_id = $10
                         )
                         OR EXISTS (
                             SELECT 1
                             FROM patient_medications pm
                             WHERE pm.doctor_id = d.id
                               AND pm.provider_id = p.id
                               AND pm.patient_id = $10
                         )
                         OR EXISTS (
                             SELECT 1
                             FROM patient_examinations pe
                             WHERE pe.doctor_id = d.id
                               AND pe.provider_id = p.id
                               AND pe.patient_id = $10
                         )
                         OR EXISTS (
                             SELECT 1
                             FROM patient_procedures pp
                             WHERE pp.doctor_id = d.id
                               AND pp.provider_id = p.id
                               AND pp.patient_id = $10
                         )
                         OR EXISTS (
                             SELECT 1
                             FROM patient_recommendations pr
                             WHERE pr.source_doctor_id = d.id
                               AND pr.patient_id = $10
                         )
                     )
                 )
             )
	             AND (
	                 $11::uuid IS NULL
                 OR EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE id = $11
	                 )
	             )
	             AND (
	                 cardinality($12::text[]) = 0
	                 OR EXISTS (
	                     SELECT 1
	                     FROM provider_doctor_insurances di
	                     JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
	                     WHERE di.doctor_id = d.id
	                       AND EXISTS (
	                           SELECT 1
	                           FROM unnest($12::text[]) AS wanted(value)
	                           WHERE de_normalize(ip.name) LIKE '%' || de_normalize(wanted.value) || '%'
	                       )
	                 )
	             )
	           ORDER BY p.name, d.name"#,
    )
    .bind(active_only)
    .bind(provider_id)
    .bind(provider_type)
    .bind(search_term)
    .bind(fachbereich_terms)
    .bind(specialization_terms)
    .bind(role)
    .bind(role_pattern)
    .bind(gender)
    .bind(patient_id)
    .bind(provider_taxonomy_node_id)
    .bind(insurance_provider_terms)
    .bind(can_view_medical)
    .bind(is_billing)
    .bind(is_concierge)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to list provider doctors read model");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list provider people",
        )
    })?;

    let rows = if auth.role != Role::Ceo {
        let mut visible = Vec::with_capacity(rows.len());
        let mut access_by_provider: HashMap<Uuid, bool> = HashMap::new();
        for row in rows {
            let row_provider_id = row.try_get::<Uuid, _>("provider_id").unwrap_or_default();
            let row_provider_type = row
                .try_get::<String, _>("provider_type")
                .unwrap_or_default();
            let allowed = if let Some(&cached) = access_by_provider.get(&row_provider_id) {
                cached
            } else {
                let decision = access
                    .can_access_provider_with_scope(
                        state,
                        auth,
                        row_provider_id,
                        &row_provider_type,
                        AccessCapability::View,
                        provider_view_scope,
                    )
                    .await?;
                access_by_provider.insert(row_provider_id, decision);
                decision
            };
            if allowed {
                visible.push(row);
            }
        }
        visible
    } else {
        rows
    };

    let doctor_keys: Vec<(Uuid, Uuid)> = rows
        .iter()
        .map(|row| {
            (
                row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
                row.try_get::<Uuid, _>("id").unwrap_or_default(),
            )
        })
        .collect();
    let linked_patient_scope = access.load_linked_patient_scope(state, auth).await?;
    let linked_patients_by_doctor =
        load_doctor_linked_patients_map(access, state, auth, &linked_patient_scope, &doctor_keys)
            .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let doctor_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let provider_id = row.try_get::<Uuid, _>("provider_id").unwrap_or_default();
            let linked = linked_patients_by_doctor.get(&(provider_id, doctor_id));
            let linked_patients = linked.map(|value| value.items.clone()).unwrap_or_default();
            let metrics_restricted = linked_patient_scope.none
                || linked_patient_scope.finance_only
                || linked.is_some_and(|value| value.restricted);
            let linked_patient_count = linked_patients.len() as i64;
            let phone = row
                .try_get::<Option<String>, _>("phone")
                .unwrap_or_default();
            let email = row
                .try_get::<Option<String>, _>("email")
                .unwrap_or_default();
            let contacts = contacts_with_legacy(
                row.try_get::<Value, _>("contacts")
                    .unwrap_or_else(|_| json!([])),
                phone.clone(),
                email.clone(),
            );
            let role_code = row
                .try_get::<Option<String>, _>("role_code")
                .unwrap_or_default();
            let role_label = row
                .try_get::<Option<String>, _>("role_label")
                .unwrap_or_default();

            json!({
                "id": doctor_id,
                "person_id": doctor_id,
                "person_type": "doctor",
                "doctor_id": doctor_id,
                "shared_identity_id": row.try_get::<Uuid, _>("shared_identity_id").unwrap_or(doctor_id),
                "staff_id": Value::Null,
                "provider_id": provider_id,
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "provider_type": row.try_get::<String, _>("provider_type").unwrap_or_default(),
                "provider": row.try_get::<Value, _>("provider").unwrap_or_else(|_| json!({})),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "first_name": row.try_get::<Option<String>, _>("first_name").unwrap_or_default(),
                "last_name": row.try_get::<Option<String>, _>("last_name").unwrap_or_default(),
                "display_name": row.try_get::<Option<String>, _>("display_name").unwrap_or_default(),
                "title": row.try_get::<Option<String>, _>("title").unwrap_or_default(),
                "role": role_code,
                "role_code": role_code,
                "role_label": role_label,
                "subrole": row.try_get::<Option<String>, _>("subrole").unwrap_or_default(),
                "website": row.try_get::<Option<String>, _>("website").unwrap_or_default(),
                "schwerpunkt": row.try_get::<Option<String>, _>("schwerpunkt").unwrap_or_default(),
                "gender": row.try_get::<String, _>("gender").unwrap_or_else(|_| "unknown".to_string()),
                "opening_hours": row.try_get::<Option<String>, _>("opening_hours").unwrap_or_default(),
                "fachbereich": row.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
                "specializations": row.try_get::<Value, _>("specializations").unwrap_or_else(|_| json!([])),
                "insurance_providers": row.try_get::<Value, _>("insurance_providers").unwrap_or_else(|_| json!([])),
                "languages": row.try_get::<Vec<String>, _>("languages").unwrap_or_default(),
                "phone": phone,
                "email": email,
                "contacts": contacts,
                "linked_patients": linked_patients,
                "department": Value::Null,
                "status": Value::Null,
                "is_active": true,
                "license_number": row.try_get::<Option<String>, _>("license_number").unwrap_or_default(),
                "licensing_country": row.try_get::<Option<String>, _>("licensing_country").unwrap_or_default(),
                "licensing_valid_until": row.try_get::<Option<chrono::NaiveDate>, _>("licensing_valid_until").unwrap_or_default().map(|value| value.to_string()),
                "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "patient_count": linked_patient_count,
                "appointment_count": if metrics_restricted {
                    0
                } else {
                    row.try_get::<i64, _>("appointment_count").unwrap_or_default()
                },
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect())
}

#[derive(Default)]
struct DoctorLinkedPatients {
    items: Vec<Value>,
    restricted: bool,
}

async fn load_doctor_linked_patients_map<A: ProviderPeopleAccess>(
    access: &A,
    state: &AppState,
    auth: &AuthUser,
    scope: &LinkedPatientScopeData,
    doctor_keys: &[(Uuid, Uuid)],
) -> Result<HashMap<(Uuid, Uuid), DoctorLinkedPatients>, axum::response::Response> {
    if doctor_keys.is_empty() || scope.none {
        return Ok(HashMap::new());
    }

    let provider_ids: Vec<Uuid> = doctor_keys
        .iter()
        .map(|(provider_id, _)| *provider_id)
        .collect();
    let doctor_ids: Vec<Uuid> = doctor_keys
        .iter()
        .map(|(_, doctor_id)| *doctor_id)
        .collect();
    let rows = sqlx::query(
        r#"WITH requested AS (
                SELECT DISTINCT provider_id, doctor_id
                FROM unnest($1::uuid[], $2::uuid[]) AS request(provider_id, doctor_id)
            ),
            links AS (
                SELECT r.provider_id,
                       r.doctor_id,
                       a.patient_id,
                       COUNT(*)::bigint AS appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX((a.date::timestamp + COALESCE(a.time_start, TIME '00:00')) AT TIME ZONE 'Europe/Berlin') AS last_interaction_at
                FROM requested r
                JOIN appointments a
                  ON a.provider_id = r.provider_id
                 AND a.doctor_id = r.doctor_id
                WHERE $8::boolean = false
                GROUP BY r.provider_id, r.doctor_id, a.patient_id

                UNION ALL

                SELECT r.provider_id,
                       r.doctor_id,
                       o.patient_id,
                       0::bigint AS appointment_count,
                       COUNT(*)::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS last_interaction_at
                FROM requested r
                JOIN order_leistungen ol
                  ON ol.provider_id = r.provider_id
                 AND ol.doctor_id = r.doctor_id
                JOIN orders o ON o.id = ol.order_id
                GROUP BY r.provider_id, r.doctor_id, o.patient_id

                UNION ALL

                SELECT r.provider_id,
                       r.doctor_id,
                       pd.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pd.created_at) AS last_interaction_at
                FROM requested r
                JOIN patient_diagnoses pd
                  ON pd.doctor_id = r.doctor_id
                  OR pd.treating_doctor_id = r.doctor_id
                WHERE $8::boolean = false
                  AND $9::boolean = true
                GROUP BY r.provider_id, r.doctor_id, pd.patient_id

                UNION ALL

                SELECT r.provider_id,
                       r.doctor_id,
                       pm.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pm.created_at) AS last_interaction_at
                FROM requested r
                JOIN patient_medications pm
                  ON pm.provider_id = r.provider_id
                 AND pm.doctor_id = r.doctor_id
                WHERE $8::boolean = false
                  AND $9::boolean = true
                GROUP BY r.provider_id, r.doctor_id, pm.patient_id

                UNION ALL

                SELECT r.provider_id,
                       r.doctor_id,
                       pe.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pe.created_at) AS last_interaction_at
                FROM requested r
                JOIN patient_examinations pe
                  ON pe.provider_id = r.provider_id
                 AND pe.doctor_id = r.doctor_id
                WHERE $8::boolean = false
                  AND $9::boolean = true
                GROUP BY r.provider_id, r.doctor_id, pe.patient_id

                UNION ALL

                SELECT r.provider_id,
                       r.doctor_id,
                       pp.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pp.created_at) AS last_interaction_at
                FROM requested r
                JOIN patient_procedures pp
                  ON pp.provider_id = r.provider_id
                 AND pp.doctor_id = r.doctor_id
                WHERE $8::boolean = false
                  AND $9::boolean = true
                GROUP BY r.provider_id, r.doctor_id, pp.patient_id

                UNION ALL

                SELECT r.provider_id,
                       r.doctor_id,
                       pr.patient_id,
                       0::bigint AS appointment_count,
                       0::bigint AS leistung_count,
                       0::bigint AS concierge_count,
                       MAX(pr.created_at) AS last_interaction_at
                FROM requested r
                JOIN patient_recommendations pr
                  ON pr.source_doctor_id = r.doctor_id
                JOIN provider_doctor_links pdl
                  ON pdl.provider_id = r.provider_id
                 AND pdl.doctor_id = pr.source_doctor_id
                WHERE $8::boolean = false
                  AND $9::boolean = true
                GROUP BY r.provider_id, r.doctor_id, pr.patient_id
            ),
            linked AS (
                SELECT provider_id,
                       doctor_id,
                       patient_id,
                       SUM(appointment_count)::bigint AS appointment_count,
                       SUM(leistung_count)::bigint AS leistung_count,
                       SUM(concierge_count)::bigint AS concierge_count,
                       MAX(last_interaction_at) AS last_interaction_at
                FROM links
                GROUP BY provider_id, doctor_id, patient_id
            ),
            scoped AS (
                SELECT l.provider_id,
                       l.doctor_id,
                       p.id,
                       p.patient_id,
                       p.first_name,
                       p.last_name,
                       p.address_supplement,
                       p.address_street,
                       p.address_city,
                       p.address_zip,
                       p.address_country,
                       l.appointment_count,
                       l.leistung_count,
                       l.concierge_count,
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
            ),
            ranked AS (
                SELECT s.*,
                       ROW_NUMBER() OVER (
                           PARTITION BY s.provider_id, s.doctor_id, s.visible
                           ORDER BY s.last_interaction_at DESC, s.last_name, s.first_name
                       ) AS rank
                FROM scoped s
            )
            -- Up to 200 visible patients per doctor, plus one marker row when
            -- some linked patients are hidden (its data is not sent).
            SELECT provider_id, doctor_id, id, patient_id, first_name, last_name,
                   address_supplement, address_street, address_city, address_zip, address_country,
                   appointment_count, leistung_count, concierge_count, last_interaction_at,
                   visible
            FROM ranked
            WHERE (visible AND rank <= 200) OR (visible IS NOT TRUE AND rank = 1)
            ORDER BY provider_id, doctor_id, visible DESC, rank"#,
    )
    .bind(provider_ids)
    .bind(doctor_ids)
    .bind(scope.requires_assignment)
    .bind(&scope.baseline_patient_ids)
    .bind(&scope.allowed_record_ids)
    .bind(&scope.record_rule_ids)
    .bind(scope.all_decision)
    .bind(scope.finance_only)
    .bind(auth.can(Capability::PatientsMedicalView))
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load provider people linked patients");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list provider people",
        )
    })?;

    let mut patients_by_doctor: HashMap<(Uuid, Uuid), DoctorLinkedPatients> = HashMap::new();
    let mut access_by_patient: HashMap<Uuid, bool> = HashMap::new();
    for row in rows {
        let provider_id = row.try_get::<Uuid, _>("provider_id").unwrap_or_default();
        let doctor_id = row.try_get::<Uuid, _>("doctor_id").unwrap_or_default();
        let entry = patients_by_doctor
            .entry((provider_id, doctor_id))
            .or_default();
        if scope.finance_only {
            entry.restricted = true;
        }
        let visible = row.try_get::<bool, _>("visible").unwrap_or(false);
        let Some(patient_uuid) = row.try_get::<Option<Uuid>, _>("id").ok().flatten() else {
            continue;
        };
        if !visible {
            entry.restricted = true;
            continue;
        }
        let allowed = match access_by_patient.get(&patient_uuid) {
            Some(allowed) => *allowed,
            None => {
                let allowed = access
                    .can_access_linked_patient(state, auth, patient_uuid)
                    .await?;
                access_by_patient.insert(patient_uuid, allowed);
                allowed
            }
        };
        if !allowed {
            entry.restricted = true;
            continue;
        }
        let address = |column: &str| -> Option<String> {
            if scope.finance_only {
                None
            } else {
                row.try_get::<Option<String>, _>(column).unwrap_or_default()
            }
        };
        entry.items.push(json!({
            "id": patient_uuid,
            "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            "first_name": row.try_get::<String, _>("first_name").unwrap_or_default(),
            "last_name": row.try_get::<String, _>("last_name").unwrap_or_default(),
            "address_supplement": address("address_supplement"),
            "address_street": address("address_street"),
            "address_city": address("address_city"),
            "address_zip": address("address_zip"),
            "address_country": address("address_country"),
            "appointment_count": row.try_get::<i64, _>("appointment_count").unwrap_or_default(),
            "leistung_count": row.try_get::<i64, _>("leistung_count").unwrap_or_default(),
            "concierge_count": row.try_get::<i64, _>("concierge_count").unwrap_or_default(),
            "last_interaction_at": row.try_get::<DateTime<Utc>, _>("last_interaction_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }));
    }

    Ok(patients_by_doctor)
}

#[allow(clippy::too_many_arguments)]
async fn load_staff_people<A: ProviderPeopleAccess>(
    access: &A,
    state: &AppState,
    auth: &AuthUser,
    provider_view_scope: &A::ProviderScope,
    active_only: bool,
    provider_id: Option<Uuid>,
    provider_taxonomy_node_id: Option<Uuid>,
    provider_type: Option<&str>,
    search_term: &str,
    role: Option<&str>,
    role_pattern: &str,
    gender: Option<&str>,
) -> Result<Vec<Value>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT s.id, s.provider_id, s.first_name, s.last_name, s.display_name,
                  s.role,
                  COALESCE(
                      NULLIF(TRIM(sr.name_de), ''),
                      NULLIF(TRIM(sr.name_ru), ''),
                      s.role
                  ) AS role_label,
                  sr.name_de AS role_name_de,
                  sr.name_ru AS role_name_ru,
                  s.department, s.gender, s.opening_hours, s.status, s.notes, s.is_active,
                  s.created_at, s.updated_at,
                  p.name AS provider_name,
                  p.provider_type AS provider_type,
                  jsonb_build_object(
                      'id', p.id,
                      'name', p.name,
                      'provider_type', p.provider_type,
                      'legal_name', p.legal_name,
                      'tax_id', p.tax_id,
                      'address_city', p.address_city,
                      'address_country', p.address_country,
                      'parent_provider_id', p.parent_provider_id,
                      'parent_provider_name', parent.name,
                      'organization_level', p.organization_level,
                      'is_active', p.is_active
                  ) AS provider,
                  COALESCE((
                      SELECT jsonb_agg(
                          jsonb_build_object(
                              'id', pc.id,
                              'contact_kind', pc.contact_kind,
                              'contact_type', pc.contact_type,
                              'value', pc.value,
                              'is_primary', pc.is_primary,
                              'notes', pc.notes
                          )
                          ORDER BY pc.contact_kind, pc.is_primary DESC, pc.contact_type, pc.created_at
                      )
                      FROM provider_person_contacts pc
                      WHERE pc.staff_id = s.id
                  ), '[]'::jsonb) AS contacts
           FROM provider_staff s
           JOIN providers p ON p.id = s.provider_id
           LEFT JOIN providers parent ON parent.id = p.parent_provider_id
           LEFT JOIN provider_staff_roles sr ON sr.code = s.role
           WHERE ($1::bool = false OR (p.is_active = true AND s.is_active = true))
             AND ($2::uuid IS NULL OR p.id = $2)
             AND ($3::text IS NULL OR p.provider_type = $3)
             AND (
                 $4::text = ''
                 OR POSITION(de_normalize($4) IN de_normalize(concat_ws(' ',
                      s.display_name, s.first_name, s.last_name, s.role,
                      sr.name_en, sr.name_de, sr.name_ru, s.department,
                      p.name, p.legal_name, p.tax_id, p.address_city, p.address_country
                    ))) > 0
                 OR EXISTS (
                     SELECT 1
                     FROM provider_person_contacts pc
                     WHERE pc.staff_id = s.id
                       AND POSITION(de_normalize($4) IN de_normalize(pc.value)) > 0
                 )
             )
             AND (
                 $5::text IS NULL
                 OR lower(s.role) = $5
                 OR lower(COALESCE(sr.name_en, '')) = $5
                 OR lower(COALESCE(sr.name_de, '')) = $5
                 OR lower(COALESCE(sr.name_ru, '')) = $5
                 OR COALESCE(sr.name_en, '') ILIKE $6
                 OR COALESCE(sr.name_de, '') ILIKE $6
                 OR COALESCE(sr.name_ru, '') ILIKE $6
             )
             AND ($7::text IS NULL OR s.gender = $7)
             AND (
                 $8::uuid IS NULL
                 OR EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE id = $8
                 )
             )
           ORDER BY p.name, s.is_active DESC, s.role, s.display_name"#,
    )
    .bind(active_only)
    .bind(provider_id)
    .bind(provider_type)
    .bind(search_term)
    .bind(role)
    .bind(role_pattern)
    .bind(gender)
    .bind(provider_taxonomy_node_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to list provider staff read model");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list provider people",
        )
    })?;

    let rows = if auth.role != Role::Ceo {
        let mut visible = Vec::with_capacity(rows.len());
        let mut access_by_provider: HashMap<Uuid, bool> = HashMap::new();
        for row in rows {
            let row_provider_id = row.try_get::<Uuid, _>("provider_id").unwrap_or_default();
            let row_provider_type = row
                .try_get::<String, _>("provider_type")
                .unwrap_or_default();
            let allowed = if let Some(&cached) = access_by_provider.get(&row_provider_id) {
                cached
            } else {
                let decision = access
                    .can_access_provider_with_scope(
                        state,
                        auth,
                        row_provider_id,
                        &row_provider_type,
                        AccessCapability::View,
                        provider_view_scope,
                    )
                    .await?;
                access_by_provider.insert(row_provider_id, decision);
                decision
            };
            if allowed {
                visible.push(row);
            }
        }
        visible
    } else {
        rows
    };

    Ok(rows
        .into_iter()
        .map(|row| {
            let staff_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            let provider_id = row.try_get::<Uuid, _>("provider_id").unwrap_or_default();
            let role = row.try_get::<String, _>("role").unwrap_or_default();

            json!({
                "id": staff_id,
                "person_id": staff_id,
                "person_type": "staff",
                "doctor_id": Value::Null,
                "staff_id": staff_id,
                "provider_id": provider_id,
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "provider_type": row.try_get::<String, _>("provider_type").unwrap_or_default(),
                "provider": row.try_get::<Value, _>("provider").unwrap_or_else(|_| json!({})),
                "name": row.try_get::<String, _>("display_name").unwrap_or_default(),
                "first_name": row.try_get::<Option<String>, _>("first_name").unwrap_or_default(),
                "last_name": row.try_get::<Option<String>, _>("last_name").unwrap_or_default(),
                "display_name": row.try_get::<String, _>("display_name").unwrap_or_default(),
                "title": Value::Null,
                "role": role,
                "role_code": role,
                "role_label": row.try_get::<String, _>("role_label").ok(),
                "role_label_key": format!("provider_staff_role.{role}"),
                "role_name_de": row.try_get::<Option<String>, _>("role_name_de").unwrap_or_default(),
                "role_name_ru": row.try_get::<Option<String>, _>("role_name_ru").unwrap_or_default(),
                "subrole": Value::Null,
                "website": Value::Null,
                "schwerpunkt": Value::Null,
                "gender": row.try_get::<String, _>("gender").unwrap_or_else(|_| "unknown".to_string()),
                "opening_hours": row.try_get::<Option<String>, _>("opening_hours").unwrap_or_default(),
                "fachbereich": Value::Null,
                "specializations": [],
                "languages": Vec::<String>::new(),
                "phone": Value::Null,
                "email": Value::Null,
                "contacts": row.try_get::<Value, _>("contacts").unwrap_or_else(|_| json!([])),
                "department": row.try_get::<Option<String>, _>("department").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_else(|_| "active".to_string()),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "license_number": Value::Null,
                "licensing_country": Value::Null,
                "licensing_valid_until": Value::Null,
                "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                "patient_count": 0,
                "appointment_count": 0,
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect())
}

fn parse_person_type(value: Option<String>) -> Result<PersonTypeFilter, &'static str> {
    match normalize_optional(value)
        .unwrap_or_else(|| "all".to_string())
        .to_lowercase()
        .as_str()
    {
        "doctor" => Ok(PersonTypeFilter::Doctor),
        "staff" => Ok(PersonTypeFilter::Staff),
        "all" => Ok(PersonTypeFilter::All),
        _ => Err("person_type must be doctor, staff or all"),
    }
}

fn normalize_optional(value: Option<String>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

fn normalize_filter_terms<const N: usize>(values: [Option<String>; N]) -> Vec<String> {
    let mut terms = Vec::new();
    for value in values.into_iter().flatten() {
        for item in value.split(',') {
            let normalized = item.trim().to_lowercase();
            if !normalized.is_empty() && !terms.iter().any(|existing| existing == &normalized) {
                terms.push(normalized);
            }
        }
    }
    terms
}

fn contacts_with_legacy(contacts: Value, phone: Option<String>, email: Option<String>) -> Value {
    if contacts.as_array().is_some_and(|items| !items.is_empty()) {
        return contacts;
    }

    let mut fallback = Vec::new();
    if let Some(phone) = normalize_optional(phone) {
        fallback.push(json!({
            "id": Value::Null,
            "contact_kind": "phone",
            "contact_type": "work",
            "value": phone,
            "is_primary": true,
            "notes": Value::Null,
        }));
    }
    if let Some(email) = normalize_optional(email) {
        fallback.push(json!({
            "id": Value::Null,
            "contact_kind": "email",
            "contact_type": "work",
            "value": email,
            "is_primary": true,
            "notes": Value::Null,
        }));
    }

    Value::Array(fallback)
}

fn sort_key(value: &Value) -> (String, String, String) {
    let provider = value
        .get("provider_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let person_type = value
        .get("person_type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    (provider, person_type, name)
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message })),
    )
        .into_response()
}
