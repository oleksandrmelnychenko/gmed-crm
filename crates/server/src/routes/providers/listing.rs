use super::*;

#[derive(Deserialize)]
pub(super) struct ListProvidersQuery {
    pub(super) search: Option<String>,
    pub(super) provider_type: Option<String>,
    pub(super) active_only: Option<bool>,
    pub(super) is_active: Option<bool>,
    pub(super) city: Option<String>,
    pub(super) country: Option<String>,
    pub(super) fachbereich: Option<String>,
    pub(super) specializations: Option<String>,
    pub(super) doctor_name: Option<String>,
    pub(super) doctor_fachbereich: Option<String>,
    pub(super) service_name: Option<String>,
    pub(super) has_contract: Option<bool>,
    pub(super) rating_gte: Option<f64>,
    pub(super) taxonomy_node_id: Option<Uuid>,
    pub(super) taxonomy_code: Option<String>,
    pub(super) exclude_taxonomy_code: Option<String>,
    pub(super) taxonomy_attribute_key: Option<String>,
    pub(super) taxonomy_attribute_value: Option<String>,
    pub(super) internal_rating_gte: Option<f64>,
    pub(super) linked_patient_id: Option<Uuid>,
    pub(super) insurance_provider: Option<String>,
    pub(super) archived: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct ListProvidersBySpecializationsQuery {
    pub(super) specialization_ids: String,
    pub(super) exclude_taxonomy_code: Option<String>,
}

pub(super) async fn list_providers(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListProvidersQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersView) {
        return e;
    }

    let active_only = query.active_only.unwrap_or(true);
    let is_active_filter = query.is_active;
    let search_term = normalize_optional(query.search);
    let search_pattern = format!("%{}%", search_term.clone().unwrap_or_default());
    let requested_provider_type = normalize_optional(query.provider_type);
    let city_pattern = format!("%{}%", query.city.unwrap_or_default());
    let country_pattern = format!("%{}%", query.country.unwrap_or_default());
    let fachbereich_pattern = format!("%{}%", query.fachbereich.unwrap_or_default());
    let specialization_filters = normalize_csv_list(query.specializations);
    let doctor_name_pattern = format!("%{}%", query.doctor_name.unwrap_or_default());
    let doctor_fachbereich_pattern = format!("%{}%", query.doctor_fachbereich.unwrap_or_default());
    let service_name_pattern = format!("%{}%", query.service_name.unwrap_or_default());
    let has_contract = query.has_contract;
    let rating_gte = query.rating_gte;
    let taxonomy_node_id = query.taxonomy_node_id;
    let taxonomy_code = normalize_optional(query.taxonomy_code);
    let exclude_taxonomy_code = normalize_optional(query.exclude_taxonomy_code);
    let taxonomy_attribute_key = normalize_optional(query.taxonomy_attribute_key);
    let taxonomy_attribute_value = normalize_optional(query.taxonomy_attribute_value);
    let internal_rating_gte = query.internal_rating_gte;
    let linked_patient_id = query.linked_patient_id;
    let insurance_provider_filters = normalize_csv_list(query.insurance_provider);

    if let Some(patient_id) = linked_patient_id {
        match can_access_linked_patient(&state, &auth, patient_id).await {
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

    if let Some(ref provider_type) = requested_provider_type
        && !is_valid_provider_type(provider_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid provider type");
    }
    let provider_type = requested_provider_type;
    if internal_rating_gte.is_some_and(|value| !value.is_finite() || !(0.0..=5.0).contains(&value))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "internal_rating_gte must be between 0 and 5",
        );
    }
    if taxonomy_attribute_key
        .as_ref()
        .is_some_and(|value| value.len() > 120)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "taxonomy_attribute_key is too long",
        );
    }

    let provider_view_scope =
        match load_provider_rule_scope(&state, &auth, AccessCapability::View).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    let concierge_medical_provider_ids = provider_view_scope
        .record_allow_ids
        .iter()
        .copied()
        .collect::<Vec<_>>();
    let concierge_has_all_view_allow = provider_view_scope.has_all_allow;

    let rows = match sqlx::query(
        r#"SELECT p.id, p.name, p.provider_type, p.legal_name, p.tax_id,
                  p.address_supplement, p.address_street, p.address_city, p.address_country, p.fachbereich,
                  p.phone, p.email, p.opening_hours, p.is_active, p.created_at,
                  p.parent_provider_id, parent.name AS parent_provider_name,
                  parent.provider_type AS parent_provider_type,
                  p.organization_level,
                  p.internal_rating, p.internal_rating_note, p.taxonomy_attributes,
                  (p.kooperationsvertrag IS NOT NULL) AS has_contract,
                  (
                    SELECT COUNT(*)
                    FROM provider_doctor_links l
                    WHERE l.provider_id = p.id
                  ) AS doctor_count,
                  (
                    SELECT COUNT(*)
                    FROM provider_staff staff
                    WHERE staff.provider_id = p.id
                  ) AS staff_count,
                  (
                    SELECT COUNT(DISTINCT a.patient_id)
                    FROM appointments a
                    WHERE a.provider_id = p.id
                  ) AS patient_count,
                  (
                    SELECT COUNT(*)
                    FROM appointments a
                    WHERE a.provider_id = p.id
                  ) AS appointment_count,
                  (
                    SELECT COUNT(*)
                    FROM service_catalog s
                    WHERE s.provider_id = p.id
                  ) AS service_count,
                  (
                    SELECT COUNT(*)
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                  ) AS concierge_service_count,
                  (
                    SELECT COUNT(*)
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.status IN ('planned', 'booked', 'confirmed', 'in_service')
                   ) AS open_concierge_service_count,
                  (
                    SELECT COUNT(*)
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                  ) AS rating_count,
                  (
                    SELECT AVG(f.overall_score)::double precision
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                  ) AS avg_rating,
                  NULLIF(
                    GREATEST(
                        COALESCE((
                            SELECT MAX((a.date::timestamp + COALESCE(a.time_start, TIME '00:00')) AT TIME ZONE 'Europe/Berlin')
                            FROM appointments a
                            WHERE a.provider_id = p.id
                        ), to_timestamp(0)),
                        COALESCE((
                            SELECT MAX(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at))
                            FROM order_leistungen ol
                            WHERE ol.provider_id = p.id
                        ), to_timestamp(0)),
                        COALESCE((
                            SELECT MAX(COALESCE(cs.starts_at, cs.completed_at, cs.updated_at, cs.created_at))
                            FROM concierge_services cs
                            WHERE cs.provider_id = p.id
                        ), to_timestamp(0))
                    ),
                    to_timestamp(0)
                  ) AS last_interaction_at
           FROM providers p
           LEFT JOIN providers parent ON parent.id = p.parent_provider_id
           WHERE ($20::bool IS NULL OR p.is_active = $20)
             -- archived (deleted) providers only in the archive view or the
             -- explicit "inactive" filter, where they can be reactivated
             -- (owner decision 2026-09-28)
             AND (
                 ($25::bool AND p.archived_at IS NOT NULL)
                 OR (NOT $25::bool AND (p.archived_at IS NULL OR $20::bool IS NOT DISTINCT FROM false))
             )
             AND ($20::bool IS NOT NULL OR $1::bool = false OR p.is_active = true)
             AND ($2::text IS NULL OR p.provider_type = $2)
             AND (
                $22::bool = false
                OR p.provider_type = 'non_medical'
                OR $24::bool = true
                OR p.id = ANY($23::uuid[])
             )
             AND (
                $3::text = '%%'
                OR de_normalize(concat_ws(' ',
                     p.name, p.legal_name, p.tax_id,
                     p.address_supplement, p.address_city, p.address_street, p.address_zip, p.address_country,
                     p.fachbereich, p.phone, p.email, p.website,
                     p.opening_hours, p.notes, parent.name,
                     p.taxonomy_attributes::text
                   )) LIKE de_normalize($3)
                OR EXISTS (
                    SELECT 1
                    FROM jsonb_each_text(p.taxonomy_attributes) AS attr(key, value)
                    WHERE de_normalize(concat_ws(' ', attr.key, attr.value)) LIKE de_normalize($3)
                )
                OR EXISTS (
                    SELECT 1
                    FROM provider_contacts pc
                    WHERE pc.provider_id = p.id
                      AND de_normalize(concat_ws(' ',
                            pc.value, pc.label, pc.department, pc.contact_type, pc.notes
                          )) LIKE de_normalize($3)
                )
                OR EXISTS (
                    SELECT 1
                    FROM provider_specializations ps
                    JOIN medical_specializations ms ON ms.id = ps.specialization_id
                    WHERE ps.provider_id = p.id
                      AND de_normalize(concat_ws(' ', ms.name_en, ms.name_de, ms.name_ru, ms.code)) LIKE de_normalize($3)
                )
                OR EXISTS (
                    SELECT 1
                    FROM provider_insurances pi
                    JOIN insurance_providers ip ON ip.id = pi.insurance_provider_id
                    WHERE pi.provider_id = p.id
                      AND de_normalize(ip.name) LIKE de_normalize($3)
                )
                OR EXISTS (
                    SELECT 1
                    FROM provider_doctor_links l
                    JOIN provider_doctors d ON d.id = l.doctor_id
                    JOIN provider_doctor_insurances di ON di.doctor_id = d.id
                    JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
                    WHERE l.provider_id = p.id
                      AND de_normalize(ip.name) LIKE de_normalize($3)
                )
                OR EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id, ptn.code, ptn.name_de, ptn.name_ru
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id, parent.code, parent.name_de, parent.name_ru
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE de_normalize(concat_ws(' ', code, name_de, name_ru)) LIKE de_normalize($3)
                )
                 OR EXISTS (
                     SELECT 1
                     FROM provider_doctor_links l
                     JOIN provider_doctors d ON d.id = l.doctor_id
                     WHERE l.provider_id = p.id
                       AND de_normalize(concat_ws(' ',
                             d.name, d.display_name, d.first_name, d.last_name,
                             d.fachbereich, d.title, d.role_code, d.role_label, d.subrole,
                             d.schwerpunkt, d.license_number, d.licensing_country, d.phone, d.email, d.notes
                           )) LIKE de_normalize($3)
                 )
                 OR EXISTS (
                     SELECT 1
                     FROM provider_staff staff
                     WHERE staff.provider_id = p.id
                       AND de_normalize(concat_ws(' ',
                             staff.display_name, staff.first_name, staff.last_name,
                             staff.role, staff.department, staff.status, staff.notes
                           )) LIKE de_normalize($3)
                 )
                 OR EXISTS (
                     SELECT 1
                     FROM service_catalog s
                     LEFT JOIN provider_taxonomy_nodes stn ON stn.id = s.taxonomy_node_id
                     WHERE s.provider_id = p.id
                       AND (
                         de_normalize(concat_ws(' ',
                           s.service_name, s.description, s.price_note, s.currency,
                           s.taxonomy_attributes::text,
                           stn.code, stn.name_de, stn.name_ru
                         )) LIKE de_normalize($3)
                         OR EXISTS (
                             SELECT 1
                             FROM jsonb_each_text(s.taxonomy_attributes) AS attr(key, value)
                             WHERE de_normalize(concat_ws(' ', attr.key, attr.value)) LIKE de_normalize($3)
                         )
                       )
                 )
                 OR EXISTS (
                     SELECT 1
                     FROM concierge_services cs
                     WHERE cs.provider_id = p.id
                       AND de_normalize(concat_ws(' ',
                             cs.title, cs.service_kind, cs.vendor_name, cs.vendor_contact
                           )) LIKE de_normalize($3)
                 )
             )
             AND ($4::text = '%%' OR COALESCE(p.address_city, '') ILIKE $4)
             AND ($5::text = '%%' OR COALESCE(p.address_country, '') ILIKE $5)
             AND (
                $6::text = '%%'
                OR COALESCE(p.fachbereich, '') ILIKE $6
                OR EXISTS (
                    SELECT 1
                    FROM provider_specializations ps
                    JOIN medical_specializations ms ON ms.id = ps.specialization_id
                    WHERE ps.provider_id = p.id
                      AND (
                        ms.name_en ILIKE $6
                        OR COALESCE(ms.name_de, '') ILIKE $6
                        OR COALESCE(ms.name_ru, '') ILIKE $6
                        OR ms.code ILIKE $6
                      )
                )
             )
             AND (
                cardinality($12::text[]) = 0
                OR EXISTS (
                    SELECT 1
                    FROM unnest($12::text[]) AS specialization_filter(value)
                    WHERE COALESCE(p.fachbereich, '') ILIKE ('%' || specialization_filter.value || '%')
                       OR EXISTS (
                           SELECT 1
                           FROM provider_specializations ps
                           JOIN medical_specializations ms ON ms.id = ps.specialization_id
                           WHERE ps.provider_id = p.id
                             AND (
                               ms.code = specialization_filter.value
                               OR ms.name_en ILIKE ('%' || specialization_filter.value || '%')
                               OR COALESCE(ms.name_de, '') ILIKE ('%' || specialization_filter.value || '%')
                               OR COALESCE(ms.name_ru, '') ILIKE ('%' || specialization_filter.value || '%')
                             )
                       )
                )
             )
             AND (
                $7::text = '%%'
                OR EXISTS (
                    SELECT 1
                    FROM provider_doctor_links l
                    JOIN provider_doctors d ON d.id = l.doctor_id
                    WHERE l.provider_id = p.id
                      AND (
                        d.name ILIKE $7
                        OR COALESCE(d.display_name, '') ILIKE $7
                        OR COALESCE(d.first_name, '') ILIKE $7
                        OR COALESCE(d.last_name, '') ILIKE $7
                      )
                )
             )
             AND (
                $8::text = '%%'
                OR EXISTS (
                    SELECT 1
                    FROM provider_doctor_links l
                    JOIN provider_doctors d ON d.id = l.doctor_id
                    WHERE l.provider_id = p.id
                      AND (
                        COALESCE(d.fachbereich, '') ILIKE $8
                        OR EXISTS (
                            SELECT 1
                            FROM provider_doctor_specializations ds
                            JOIN medical_specializations ms ON ms.id = ds.specialization_id
                            WHERE ds.doctor_id = d.id
                              AND (
                                ms.name_en ILIKE $8
                                OR COALESCE(ms.name_de, '') ILIKE $8
                                OR COALESCE(ms.name_ru, '') ILIKE $8
                                OR ms.code ILIKE $8
                              )
                        )
                      )
                )
             )
             AND (
                $9::text = '%%'
                 OR EXISTS (
                     SELECT 1
                     FROM service_catalog s
                     WHERE s.provider_id = p.id
                       AND (
                         s.service_name ILIKE $9
                         OR COALESCE(s.description, '') ILIKE $9
                       )
                 )
                 OR EXISTS (
                     SELECT 1
                     FROM concierge_services cs
                     WHERE cs.provider_id = p.id
                       AND (
                         cs.title ILIKE $9
                         OR cs.service_kind ILIKE $9
                         OR COALESCE(cs.vendor_name, '') ILIKE $9
                       )
                 )
              )
              AND (
                 $10::bool IS NULL
                 OR ($10 = true AND p.kooperationsvertrag IS NOT NULL)
                 OR ($10 = false AND p.kooperationsvertrag IS NULL)
              )
              AND (
                 $11::double precision IS NULL
                 OR COALESCE((
                     SELECT AVG(f.overall_score)::double precision
                     FROM patient_feedback_forms f
                     WHERE f.provider_id = p.id
                 ), 0) >= $11
              )
              AND (
                 $13::uuid IS NULL
                 OR EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id, ptn.code
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id, parent.code
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE id = $13
                 )
              )
              AND (
                 $14::text IS NULL
                 OR EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id, ptn.code
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id, parent.code
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE code = $14
                 )
              )
              AND (
                 $29::text IS NULL
                 OR NOT EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id, ptn.code
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id, parent.code
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE code = $29
                 )
              )
              AND (
                 $15::double precision IS NULL
                 OR COALESCE(p.internal_rating, 0) >= $15
              )
              AND (
                 $16::text IS NULL
                 OR (
                    p.taxonomy_attributes ? $16
                    AND (
                        $17::text IS NULL
                        OR (
                            $16::text = 'cuisine'
                            AND EXISTS (
                                SELECT 1
                                FROM regexp_split_to_table(
                                    COALESCE(p.taxonomy_attributes ->> $16, ''),
                                    '[,./]+'
                                ) AS cuisine_part(value)
                                WHERE de_normalize(btrim(cuisine_part.value)) LIKE de_normalize('%' || $17 || '%')
                            )
                        )
                        OR (
                            $16::text <> 'cuisine'
                            AND COALESCE(p.taxonomy_attributes ->> $16, '') ILIKE ('%' || $17 || '%')
                        )
                    )
                 )
              )
	              AND (
	                 $18::uuid IS NULL
                 OR (
                    NOT $26::bool
                    AND EXISTS (
                        SELECT 1
                        FROM appointments a
                        WHERE a.provider_id = p.id
                          AND a.patient_id = $18
                          AND (NOT $22::bool OR (a.appointment_type <> 'medical' AND p.provider_type = 'non_medical'))
                          AND (NOT $27::bool OR a.interpreter_id = $28 OR a.owner_user_id = $28)
                    )
                 )
                 OR (
                    NOT $27::bool
                    AND (NOT $22::bool OR p.provider_type = 'non_medical')
                    AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE ol.provider_id = p.id
                          AND o.patient_id = $18
                    )
                 )
                 OR (
                    NOT $26::bool
                    AND NOT $27::bool
                    AND (NOT $22::bool OR p.provider_type = 'non_medical')
                    AND EXISTS (
                        SELECT 1
                        FROM concierge_services cs
                        WHERE cs.provider_id = p.id
                          AND cs.patient_id = $18
                    )
                 )
	              )
	              AND (
	                 cardinality($21::text[]) = 0
	                 OR EXISTS (
	                     SELECT 1
	                     FROM provider_insurances pi
	                     JOIN insurance_providers ip ON ip.id = pi.insurance_provider_id
	                     WHERE pi.provider_id = p.id
	                       AND EXISTS (
	                           SELECT 1
	                           FROM unnest($21::text[]) AS wanted(value)
	                           WHERE de_normalize(ip.name) LIKE '%' || de_normalize(wanted.value) || '%'
	                       )
	                 )
	                 OR EXISTS (
	                     SELECT 1
	                     FROM provider_doctor_links l
	                     JOIN provider_doctors d ON d.id = l.doctor_id
	                     JOIN provider_doctor_insurances di ON di.doctor_id = d.id
	                     JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
	                     WHERE l.provider_id = p.id
	                       AND EXISTS (
	                           SELECT 1
	                           FROM unnest($21::text[]) AS wanted(value)
	                           WHERE de_normalize(ip.name) LIKE '%' || de_normalize(wanted.value) || '%'
	                       )
	                 )
	              )
	            ORDER BY
              CASE
                WHEN $19::text IS NULL THEN 100
                WHEN lower(p.name) = lower($19) THEN 0
                WHEN lower(COALESCE(p.legal_name, '')) = lower($19) THEN 1
                WHEN EXISTS (
                    SELECT 1
                    FROM jsonb_each_text(p.taxonomy_attributes) AS attr(key, value)
                    WHERE lower(attr.value) = lower($19)
                       OR lower(attr.key) = lower($19)
                ) THEN 2
                WHEN EXISTS (
                    WITH RECURSIVE assigned_taxonomy AS (
                        SELECT ptn.id, ptn.parent_id, ptn.code, ptn.name_de, ptn.name_ru
                        FROM provider_taxonomy_assignments pta
                        JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                        WHERE pta.provider_id = p.id

                        UNION ALL

                        SELECT parent.id, parent.parent_id, parent.code, parent.name_de, parent.name_ru
                        FROM provider_taxonomy_nodes parent
                        JOIN assigned_taxonomy child ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM assigned_taxonomy
                    WHERE lower(code) = lower($19)
                       OR lower(COALESCE(name_de, '')) = lower($19)
                       OR lower(COALESCE(name_ru, '')) = lower($19)
                ) THEN 3
                WHEN EXISTS (
                    SELECT 1
                    FROM service_catalog s
                    LEFT JOIN provider_taxonomy_nodes stn ON stn.id = s.taxonomy_node_id
                    WHERE s.provider_id = p.id
                      AND (
                        lower(s.service_name) = lower($19)
                        OR lower(COALESCE(stn.code, '')) = lower($19)
                        OR lower(COALESCE(stn.name_de, '')) = lower($19)
                        OR lower(COALESCE(stn.name_ru, '')) = lower($19)
                        OR EXISTS (
                            SELECT 1
                            FROM jsonb_each_text(s.taxonomy_attributes) AS attr(key, value)
                            WHERE lower(attr.value) = lower($19)
                               OR lower(attr.key) = lower($19)
                        )
                      )
                ) THEN 4
                WHEN lower(p.name) LIKE lower($19 || '%')
                  OR lower(COALESCE(p.legal_name, '')) LIKE lower($19 || '%') THEN 5
                WHEN p.name ILIKE $3 THEN 6
                ELSE 20
              END,
              p.name
            LIMIT 1000"#,
    )
    .bind(active_only)
    .bind(provider_type)
    .bind(search_pattern)
    .bind(city_pattern)
    .bind(country_pattern)
    .bind(fachbereich_pattern)
    .bind(doctor_name_pattern)
    .bind(doctor_fachbereich_pattern)
    .bind(service_name_pattern)
    .bind(has_contract)
    .bind(rating_gte)
    .bind(specialization_filters)
    .bind(taxonomy_node_id)
    .bind(taxonomy_code)
    .bind(internal_rating_gte)
    .bind(taxonomy_attribute_key)
    .bind(taxonomy_attribute_value)
    .bind(linked_patient_id)
    .bind(search_term)
    .bind(is_active_filter)
    .bind(insurance_provider_filters)
    .bind(auth.role == Role::Concierge)
    .bind(&concierge_medical_provider_ids)
    .bind(concierge_has_all_view_allow)
    .bind(query.archived.unwrap_or(false))
    .bind(auth.role == Role::Billing)
    .bind(auth.role == Role::Interpreter)
    .bind(auth.user_id)
    .bind(exclude_taxonomy_code)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "Failed to list providers");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list providers",
            );
        }
    };

    let rows = if auth.role != Role::Ceo {
        let mut visible_rows = Vec::with_capacity(rows.len());
        for row in rows {
            let provider_id = match row.try_get::<Uuid, _>("id") {
                Ok(value) => value,
                Err(_) => {
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to decode provider",
                    );
                }
            };
            let provider_type = match row.try_get::<String, _>("provider_type") {
                Ok(value) => value,
                Err(_) => {
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to decode provider",
                    );
                }
            };
            let needs_explicit_resolution = (auth.role == Role::Concierge
                && provider_type == "medical")
                || provider_view_scope.has_all_rule
                || provider_view_scope.record_rule_ids.contains(&provider_id);
            if !needs_explicit_resolution {
                visible_rows.push(row);
                continue;
            }
            match resolve_provider_access(
                &state,
                &auth,
                provider_id,
                &provider_type,
                AccessCapability::View,
            )
            .await
            {
                Ok(true) => visible_rows.push(row),
                Ok(false) => {}
                Err(resp) => return resp,
            }
        }
        visible_rows
    } else {
        rows
    };

    let mut visible_parent_provider_ids = HashSet::new();
    let mut evaluated_parent_provider_ids = HashSet::new();
    for row in &rows {
        let (Some(parent_provider_id), Some(parent_provider_type)) = (
            row.try_get::<Option<Uuid>, _>("parent_provider_id")
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("parent_provider_type")
                .unwrap_or_default(),
        ) else {
            continue;
        };
        if !evaluated_parent_provider_ids.insert(parent_provider_id) {
            continue;
        }
        match can_access_provider_with_scope(
            &state,
            &auth,
            parent_provider_id,
            &parent_provider_type,
            AccessCapability::View,
            &provider_view_scope,
        )
        .await
        {
            Ok(true) => {
                visible_parent_provider_ids.insert(parent_provider_id);
            }
            Ok(false) => {}
            Err(resp) => return resp,
        }
    }

    let provider_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();
    let enrichment = match load_providers_enrichment(&state, &provider_ids).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut providers = Vec::with_capacity(rows.len());
    for row in rows {
        let show_parent = row
            .try_get::<Option<Uuid>, _>("parent_provider_id")
            .unwrap_or_default()
            .is_some_and(|parent_provider_id| {
                visible_parent_provider_ids.contains(&parent_provider_id)
            });
        match provider_row_json(row, &enrichment, show_parent) {
            Ok(mut value) => {
                if crate::access::requires_patient_assignment(auth.role)
                    || !can_see_linked_patients(auth.role)
                {
                    redact_provider_patient_metrics(&mut value);
                }
                providers.push(value);
            }
            Err(resp) => return resp,
        }
    }

    Json(providers).into_response()
}

#[derive(Default)]
pub(super) struct ProvidersEnrichment {
    pub(super) specializations: HashMap<Uuid, Vec<Value>>,
    pub(super) insurances: HashMap<Uuid, Vec<Value>>,
    pub(super) doctor_insurances: HashMap<Uuid, Vec<Value>>,
    pub(super) taxonomy: HashMap<Uuid, Value>,
}

pub(super) fn empty_taxonomy_json() -> Value {
    json!({
        "taxonomy_node_id": Value::Null,
        "taxonomy_node": Value::Null,
        "taxonomy_path": [],
        "taxonomy_node_ids": [],
        "taxonomy_filter_ids": [],
    })
}

pub(super) async fn load_providers_enrichment(
    state: &AppState,
    provider_ids: &[Uuid],
) -> Result<ProvidersEnrichment, axum::response::Response> {
    if provider_ids.is_empty() {
        return Ok(ProvidersEnrichment::default());
    }
    let load_err = |e: sqlx::Error, what: &'static str| {
        tracing::error!(error = %e, what, "Failed to load provider enrichment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list providers",
        )
    };

    let (spec_rows, insurance_rows, doctor_insurance_rows, assignment_rows, tree_rows) = tokio::join!(
        sqlx::query(
            r#"SELECT ps.provider_id, ms.id, ms.code, ms.name_en, ms.name_de, ms.name_ru,
                      ms.is_active, ms.sort_order, ps.is_primary
               FROM provider_specializations ps
               JOIN medical_specializations ms ON ms.id = ps.specialization_id
               WHERE ps.provider_id = ANY($1)
               ORDER BY ps.provider_id, ps.is_primary DESC, ms.sort_order,
                        COALESCE(ms.name_de, ms.name_en), ms.name_en"#,
        )
        .bind(provider_ids)
        .fetch_all(&state.db),
        sqlx::query(
            r#"SELECT pi.provider_id, ip.id, ip.name, ip.is_active
               FROM provider_insurances pi
               JOIN insurance_providers ip ON ip.id = pi.insurance_provider_id
               WHERE pi.provider_id = ANY($1)
               ORDER BY pi.provider_id, ip.name"#,
        )
        .bind(provider_ids)
        .fetch_all(&state.db),
        sqlx::query(
            r#"SELECT DISTINCT l.provider_id, ip.id, ip.name, ip.is_active
               FROM provider_doctor_links l
               JOIN provider_doctor_insurances di ON di.doctor_id = l.doctor_id
               JOIN insurance_providers ip ON ip.id = di.insurance_provider_id
               WHERE l.provider_id = ANY($1)
               ORDER BY l.provider_id, ip.name"#,
        )
        .bind(provider_ids)
        .fetch_all(&state.db),
        sqlx::query(
            r#"SELECT pta.provider_id, pta.taxonomy_node_id, pta.is_primary
               FROM provider_taxonomy_assignments pta
               JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
               WHERE pta.provider_id = ANY($1)
               ORDER BY pta.provider_id, pta.is_primary DESC, ptn.sort_order, ptn.name_de"#,
        )
        .bind(provider_ids)
        .fetch_all(&state.db),
        sqlx::query(
            r#"SELECT id, parent_id, code, level, provider_kind, name_de, name_ru, description,
                      filter_keys, is_active, sort_order, created_at, updated_at,
                      NOT EXISTS (
                        SELECT 1
                        FROM provider_taxonomy_nodes child
                        WHERE child.parent_id = provider_taxonomy_nodes.id
                          AND child.is_active = true
                      ) AS is_leaf
               FROM provider_taxonomy_nodes"#,
        )
        .fetch_all(&state.db),
    );
    let spec_rows = spec_rows.map_err(|e| load_err(e, "specializations"))?;
    let insurance_rows = insurance_rows.map_err(|e| load_err(e, "insurances"))?;
    let doctor_insurance_rows =
        doctor_insurance_rows.map_err(|e| load_err(e, "doctor insurances"))?;
    let assignment_rows = assignment_rows.map_err(|e| load_err(e, "taxonomy assignments"))?;
    let tree_rows = tree_rows.map_err(|e| load_err(e, "taxonomy tree"))?;

    let mut enrichment = ProvidersEnrichment::default();

    for row in &spec_rows {
        let Ok(provider_id) = row.try_get::<Uuid, _>("provider_id") else {
            continue;
        };
        enrichment
            .specializations
            .entry(provider_id)
            .or_default()
            .push(json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "code": row.try_get::<String, _>("code").unwrap_or_default(),
                "name_en": row.try_get::<String, _>("name_en").unwrap_or_default(),
                "name_de": row.try_get::<Option<String>, _>("name_de").unwrap_or_default(),
                "name_ru": row.try_get::<Option<String>, _>("name_ru").unwrap_or_default(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                "sort_order": row.try_get::<i32, _>("sort_order").unwrap_or_default(),
                "is_primary": row.try_get::<bool, _>("is_primary").unwrap_or(false),
            }));
    }

    let insurance_json = |row: &PgRow| {
        json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
        })
    };
    for row in &insurance_rows {
        let Ok(provider_id) = row.try_get::<Uuid, _>("provider_id") else {
            continue;
        };
        enrichment
            .insurances
            .entry(provider_id)
            .or_default()
            .push(insurance_json(row));
    }
    for row in &doctor_insurance_rows {
        let Ok(provider_id) = row.try_get::<Uuid, _>("provider_id") else {
            continue;
        };
        enrichment
            .doctor_insurances
            .entry(provider_id)
            .or_default()
            .push(insurance_json(row));
    }

    let mut node_json_by_id: HashMap<Uuid, Value> = HashMap::new();
    let mut parent_by_id: HashMap<Uuid, Option<Uuid>> = HashMap::new();
    for row in &tree_rows {
        let Ok(node_id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        node_json_by_id.insert(node_id, taxonomy_node_json(row, None));
        parent_by_id.insert(
            node_id,
            row.try_get::<Option<Uuid>, _>("parent_id")
                .unwrap_or_default(),
        );
    }
    let ancestor_chain = |start: Uuid| {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut cursor = Some(start);
        while let Some(node_id) = cursor {
            if !seen.insert(node_id) {
                break;
            }
            chain.push(node_id);
            cursor = parent_by_id.get(&node_id).copied().flatten();
        }
        chain
    };

    let mut assignments_by_provider: HashMap<Uuid, Vec<(Uuid, bool)>> = HashMap::new();
    for row in &assignment_rows {
        let (Ok(provider_id), Ok(node_id)) = (
            row.try_get::<Uuid, _>("provider_id"),
            row.try_get::<Uuid, _>("taxonomy_node_id"),
        ) else {
            continue;
        };
        assignments_by_provider
            .entry(provider_id)
            .or_default()
            .push((
                node_id,
                row.try_get::<bool, _>("is_primary").unwrap_or(false),
            ));
    }

    for (provider_id, assignments) in assignments_by_provider {
        let node_ids: Vec<Uuid> = assignments.iter().map(|(node_id, _)| *node_id).collect();
        let primary = assignments
            .iter()
            .find(|(_, is_primary)| *is_primary)
            .or_else(|| assignments.first());
        let primary_id = primary.map(|(node_id, _)| *node_id);
        let primary_node = primary.and_then(|(node_id, is_primary)| {
            let mut node = node_json_by_id.get(node_id)?.clone();
            if let Value::Object(map) = &mut node {
                map.insert("is_primary".to_string(), json!(*is_primary));
            }
            Some(node)
        });
        let taxonomy_path: Vec<Value> = primary_id
            .map(|start| {
                let mut chain = ancestor_chain(start);
                chain.reverse();
                chain
                    .into_iter()
                    .filter_map(|node_id| node_json_by_id.get(&node_id).cloned())
                    .collect()
            })
            .unwrap_or_default();
        let mut filter_ids: HashSet<Uuid> = HashSet::new();
        for node_id in &node_ids {
            filter_ids.extend(ancestor_chain(*node_id));
        }
        let filter_ids: Vec<Uuid> = filter_ids.into_iter().collect();

        enrichment.taxonomy.insert(
            provider_id,
            json!({
                "taxonomy_node_id": primary_id,
                "taxonomy_node": primary_node,
                "taxonomy_path": taxonomy_path,
                "taxonomy_node_ids": node_ids,
                "taxonomy_filter_ids": filter_ids,
            }),
        );
    }

    Ok(enrichment)
}

#[allow(clippy::result_large_err)]
pub(super) fn provider_row_json(
    row: PgRow,
    enrichment: &ProvidersEnrichment,
    show_parent: bool,
) -> Result<Value, axum::response::Response> {
    let decode_err = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to decode provider",
        )
    };
    let id: Uuid = row.try_get("id").map_err(|_| decode_err())?;
    let name: String = row.try_get("name").map_err(|_| decode_err())?;
    let provider_type: String = row.try_get("provider_type").map_err(|_| decode_err())?;
    let doctor_count: i64 = row.try_get("doctor_count").map_err(|_| decode_err())?;
    let staff_count: i64 = row.try_get("staff_count").map_err(|_| decode_err())?;
    let specializations = enrichment
        .specializations
        .get(&id)
        .cloned()
        .unwrap_or_default();
    let insurance_providers = enrichment.insurances.get(&id).cloned().unwrap_or_default();
    let doctor_insurance_providers = enrichment
        .doctor_insurances
        .get(&id)
        .cloned()
        .unwrap_or_default();
    let taxonomy = enrichment
        .taxonomy
        .get(&id)
        .cloned()
        .unwrap_or_else(empty_taxonomy_json);

    Ok(json!({
            "id": id,
            "name": name,
            "provider_type": provider_type,
            "legal_name": row.try_get::<Option<String>, _>("legal_name").unwrap_or_default(),
            "tax_id": row.try_get::<Option<String>, _>("tax_id").unwrap_or_default(),
            "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
            "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
            "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
            "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
            "fachbereich": row.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
            "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
            "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
            "opening_hours": row.try_get::<Option<String>, _>("opening_hours").unwrap_or_default(),
            "parent_provider_id": if show_parent {
                row.try_get::<Option<Uuid>, _>("parent_provider_id").unwrap_or_default()
            } else {
                None
            },
            "parent_provider_name": if show_parent {
                row.try_get::<Option<String>, _>("parent_provider_name").unwrap_or_default()
            } else {
                None
            },
            "organization_level": row.try_get::<String, _>("organization_level").unwrap_or_else(|_| "organization".to_string()),
            "taxonomy_node_id": taxonomy.get("taxonomy_node_id").cloned().unwrap_or(Value::Null),
            "taxonomy_node": taxonomy.get("taxonomy_node").cloned().unwrap_or(Value::Null),
            "taxonomy_path": taxonomy.get("taxonomy_path").cloned().unwrap_or_else(|| json!([])),
            "taxonomy_node_ids": taxonomy.get("taxonomy_node_ids").cloned().unwrap_or_else(|| json!([])),
            "taxonomy_filter_ids": taxonomy.get("taxonomy_filter_ids").cloned().unwrap_or_else(|| json!([])),
            "taxonomy_attributes": row.try_get::<Value, _>("taxonomy_attributes").unwrap_or_else(|_| json!({})),
            "specializations": specializations,
            "insurance_providers": insurance_providers,
            "doctor_insurance_providers": doctor_insurance_providers,
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
            "has_contract": row.try_get::<bool, _>("has_contract").unwrap_or(false),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "doctor_count": doctor_count,
            "staff_count": staff_count,
            "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or_default(),
            "appointment_count": row.try_get::<i64, _>("appointment_count").unwrap_or_default(),
            "service_count": row.try_get::<i64, _>("service_count").unwrap_or_default(),
            "concierge_service_count": row.try_get::<i64, _>("concierge_service_count").unwrap_or_default(),
            "open_concierge_service_count": row.try_get::<i64, _>("open_concierge_service_count").unwrap_or_default(),
            "rating_count": row.try_get::<i64, _>("rating_count").unwrap_or_default(),
            "avg_rating": row.try_get::<Option<f64>, _>("avg_rating").unwrap_or_default(),
            "internal_rating": internal_rating_json(row.try_get::<Option<f64>, _>("internal_rating").unwrap_or_default()),
            "internal_rating_note": row.try_get::<Option<String>, _>("internal_rating_note").unwrap_or_default(),
            "last_interaction_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_interaction_at").unwrap_or_default().map(|v| v.to_rfc3339()),
    }))
}

pub(super) async fn list_providers_by_specializations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListProvidersBySpecializationsQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ProvidersView) {
        return e;
    }

    let mut seen = HashSet::new();
    let specialization_ids = match query
        .specialization_ids
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(Uuid::parse_str)
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(ids) => ids
            .into_iter()
            .filter(|specialization_id| seen.insert(*specialization_id))
            .collect::<Vec<_>>(),
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid specialization IDs",
            );
        }
    };
    if specialization_ids.is_empty() {
        return Json(Vec::<Value>::new()).into_response();
    }
    if specialization_ids.len() > 100 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Too many specialization IDs",
        );
    }

    let provider_view_scope =
        match load_provider_rule_scope(&state, &auth, AccessCapability::View).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    let concierge_medical_provider_ids = provider_view_scope
        .record_allow_ids
        .iter()
        .copied()
        .collect::<Vec<_>>();
    let concierge_has_all_view_allow = provider_view_scope.has_all_allow;

    let rows = match sqlx::query(
        r#"SELECT
               p.id,
               p.name,
               p.provider_type,
               p.address_city,
               p.is_active,
               ARRAY_AGG(
                   DISTINCT ps.specialization_id
                   ORDER BY ps.specialization_id
               ) AS specialization_ids
           FROM providers p
           JOIN provider_specializations ps
             ON ps.provider_id = p.id
            AND ps.specialization_id = ANY($1)
           WHERE (
                   $2::bool = false
                   OR p.provider_type = 'non_medical'
                   OR $4::bool = true
                   OR p.id = ANY($3::uuid[])
                 )
             AND (
                   $5::text IS NULL
                   OR NOT EXISTS (
                       WITH RECURSIVE assigned_taxonomy AS (
                           SELECT ptn.id, ptn.parent_id, ptn.code
                           FROM provider_taxonomy_assignments pta
                           JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
                           WHERE pta.provider_id = p.id

                           UNION ALL

                           SELECT parent.id, parent.parent_id, parent.code
                           FROM provider_taxonomy_nodes parent
                           JOIN assigned_taxonomy child ON child.parent_id = parent.id
                       )
                       SELECT 1
                       FROM assigned_taxonomy
                       WHERE code = $5
                   )
                 )
           GROUP BY
               p.id,
               p.name,
               p.provider_type,
               p.address_city,
               p.is_active
           ORDER BY p.is_active DESC, p.name, p.id"#,
    )
    .bind(&specialization_ids)
    .bind(auth.role == Role::Concierge)
    .bind(&concierge_medical_provider_ids)
    .bind(concierge_has_all_view_allow)
    .bind(normalize_optional(query.exclude_taxonomy_code))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "Failed to load providers by specializations");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load providers by specializations",
            );
        }
    };

    let mut providers = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(provider_id) = row.try_get::<Uuid, _>("id").ok() else {
            continue;
        };
        let provider_type = row
            .try_get::<String, _>("provider_type")
            .unwrap_or_default();
        if auth.role != Role::Ceo {
            let needs_explicit_resolution = (auth.role == Role::Concierge
                && provider_type == "medical")
                || provider_view_scope.has_all_rule
                || provider_view_scope.record_rule_ids.contains(&provider_id);
            if !needs_explicit_resolution {
                providers.push(json!({
                    "id": provider_id,
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "provider_type": provider_type,
                    "address_city": row
                        .try_get::<Option<String>, _>("address_city")
                        .unwrap_or_default(),
                    "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
                    "specialization_ids": row
                        .try_get::<Vec<Uuid>, _>("specialization_ids")
                        .unwrap_or_default(),
                }));
                continue;
            }
            match resolve_provider_access(
                &state,
                &auth,
                provider_id,
                &provider_type,
                AccessCapability::View,
            )
            .await
            {
                Ok(true) => {}
                Ok(false) => continue,
                Err(resp) => return resp,
            }
        }
        providers.push(json!({
            "id": provider_id,
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "provider_type": provider_type,
            "address_city": row
                .try_get::<Option<String>, _>("address_city")
                .unwrap_or_default(),
            "is_active": row.try_get::<bool, _>("is_active").unwrap_or(true),
            "specialization_ids": row
                .try_get::<Vec<Uuid>, _>("specialization_ids")
                .unwrap_or_default(),
        }));
    }

    Json(providers).into_response()
}
