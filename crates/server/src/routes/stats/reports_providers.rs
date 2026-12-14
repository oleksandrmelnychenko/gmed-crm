use super::*;

pub(super) async fn load_report_provider_costs(
    state: &AppState,
    provider_filter: Option<uuid::Uuid>,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"WITH scoped AS (
                SELECT
                    p.id AS provider_id,
                    p.name AS provider_name,
                    p.address_city,
                    p.address_country,
                    primary_taxonomy.id AS taxonomy_node_id,
                    primary_taxonomy.code AS taxonomy_node_code,
                    primary_taxonomy.name_de AS taxonomy_node_name_de,
                    primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                    COALESCE(NULLIF(TRIM(ol.description), ''), 'order_service.unnamed') AS service_label,
                    (order_line_net(1, ol.unit_price, ol.discount_percent) * (1 + (
                        CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                    )))::numeric AS unit_gross,
                    COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS effective_at
                FROM order_leistungen ol
                JOIN providers p ON p.id = ol.provider_id
                LEFT JOIN LATERAL (
                    SELECT
                        n.id,
                        n.code,
                        n.name_de,
                        n.name_ru
                    FROM provider_taxonomy_assignments pta
                    JOIN provider_taxonomy_nodes n
                      ON n.id = pta.taxonomy_node_id
                    WHERE pta.provider_id = p.id
                      AND n.provider_kind = p.provider_type
                      AND n.is_active = TRUE
                    ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                    LIMIT 1
                ) primary_taxonomy ON TRUE
                WHERE ol.status IN ('delivered', 'approved', 'invoiced')
                  AND p.provider_type = 'medical'
                  AND ($1::uuid IS NULL OR p.id = $1)
                  AND (
                    ($2::uuid IS NULL AND NULLIF(TRIM($3::text), '') IS NULL)
                    OR EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE ($2::uuid IS NOT NULL AND n.id = $2)
                               OR (
                                    NULLIF(TRIM($3::text), '') IS NOT NULL
                                    AND n.code = NULLIF(TRIM($3::text), '')
                               )
                            UNION ALL
                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM provider_taxonomy_assignments pta_filter
                        JOIN selected_taxonomy st
                          ON st.id = pta_filter.taxonomy_node_id
                        WHERE pta_filter.provider_id = p.id
                    )
                  )
            ),
            summary AS (
                SELECT
                    provider_id,
                    provider_name,
                    address_city,
                    address_country,
                    taxonomy_node_id,
                    taxonomy_node_code,
                    taxonomy_node_name_de,
                    taxonomy_node_name_ru,
                    service_label,
                    COUNT(*)::bigint AS sample_count,
                    MIN(effective_at) AS first_recorded_at,
                    MAX(effective_at) AS last_recorded_at,
                    ROUND(MIN(unit_gross)::numeric, 2) AS min_unit_gross,
                    ROUND(MAX(unit_gross)::numeric, 2) AS max_unit_gross,
                    ROUND(AVG(unit_gross)::numeric, 2) AS avg_unit_gross
                FROM scoped
                GROUP BY
                    provider_id,
                    provider_name,
                    address_city,
                    address_country,
                    taxonomy_node_id,
                    taxonomy_node_code,
                    taxonomy_node_name_de,
                    taxonomy_node_name_ru,
                    service_label
            ),
            latest AS (
                SELECT DISTINCT ON (provider_id, service_label)
                    provider_id,
                    service_label,
                    ROUND(unit_gross::numeric, 2) AS latest_unit_gross
                FROM scoped
                ORDER BY provider_id, service_label, effective_at DESC, unit_gross DESC
            ),
            earliest AS (
                SELECT DISTINCT ON (provider_id, service_label)
                    provider_id,
                    service_label,
                    ROUND(unit_gross::numeric, 2) AS earliest_unit_gross
                FROM scoped
                ORDER BY provider_id, service_label, effective_at ASC, unit_gross ASC
            ),
            monthly AS (
                SELECT
                    provider_id,
                    service_label,
                    date_trunc('month', effective_at) AS month_bucket,
                    ROUND(AVG(unit_gross)::numeric, 2) AS avg_unit_gross,
                    COUNT(*)::bigint AS sample_count
                FROM scoped
                GROUP BY provider_id, service_label, date_trunc('month', effective_at)
            ),
            monthly_ranked AS (
                SELECT
                    provider_id,
                    service_label,
                    month_bucket,
                    avg_unit_gross,
                    sample_count,
                    ROW_NUMBER() OVER (
                        PARTITION BY provider_id, service_label
                        ORDER BY month_bucket DESC
                    ) AS month_rank
                FROM monthly
            ),
            trends AS (
                SELECT
                    provider_id,
                    service_label,
                    COALESCE(
                        jsonb_agg(
                            jsonb_build_object(
                                'month',
                                to_char(month_bucket, 'YYYY-MM'),
                                'avg_unit_gross',
                                avg_unit_gross,
                                'sample_count',
                                sample_count
                            )
                            ORDER BY month_bucket DESC
                        ) FILTER (WHERE month_rank <= 6),
                        '[]'::jsonb
                    ) AS trend_points
                FROM monthly_ranked
                GROUP BY provider_id, service_label
            )
            SELECT
                s.provider_id,
                s.provider_name,
                s.address_city,
                s.address_country,
                s.taxonomy_node_id,
                s.taxonomy_node_code,
                s.taxonomy_node_name_de,
                s.taxonomy_node_name_ru,
                s.service_label,
                s.sample_count,
                s.first_recorded_at,
                s.last_recorded_at,
                s.min_unit_gross,
                s.max_unit_gross,
                s.avg_unit_gross,
                l.latest_unit_gross,
                e.earliest_unit_gross,
                COALESCE(t.trend_points, '[]'::jsonb) AS trend_points
            FROM summary s
            JOIN latest l
              ON l.provider_id = s.provider_id
             AND l.service_label = s.service_label
            JOIN earliest e
              ON e.provider_id = s.provider_id
             AND e.service_label = s.service_label
            LEFT JOIN trends t
              ON t.provider_id = s.provider_id
             AND t.service_label = s.service_label
            ORDER BY s.last_recorded_at DESC, s.provider_name, s.service_label
            LIMIT 60"#,
    )
    .bind(provider_filter)
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let earliest_unit_gross = row
                .try_get::<Decimal, _>("earliest_unit_gross")
                .unwrap_or(Decimal::ZERO);
            let latest_unit_gross = row
                .try_get::<Decimal, _>("latest_unit_gross")
                .unwrap_or(Decimal::ZERO);
            let change_pct = if earliest_unit_gross > Decimal::ZERO {
                ((latest_unit_gross - earliest_unit_gross) / earliest_unit_gross * Decimal::from(100))
                    .round_commercial(2)
                    .to_f64()
            } else {
                None
            };

            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("provider_id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "service_label": row.try_get::<String, _>("service_label").unwrap_or_default(),
                "sample_count": row.try_get::<i64, _>("sample_count").unwrap_or_default(),
                "first_recorded_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("first_recorded_at").ok().map(|value| value.to_rfc3339()),
                "last_recorded_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("last_recorded_at").ok().map(|value| value.to_rfc3339()),
                "earliest_unit_gross": decimal_to_string(earliest_unit_gross),
                "latest_unit_gross": decimal_to_string(latest_unit_gross),
                "avg_unit_gross": decimal_to_string(
                    row.try_get::<Decimal, _>("avg_unit_gross").unwrap_or(Decimal::ZERO)
                ),
                "min_unit_gross": decimal_to_string(
                    row.try_get::<Decimal, _>("min_unit_gross").unwrap_or(Decimal::ZERO)
                ),
                "max_unit_gross": decimal_to_string(
                    row.try_get::<Decimal, _>("max_unit_gross").unwrap_or(Decimal::ZERO)
                ),
                "change_pct": change_pct,
                "trend_points": row.try_get::<Value, _>("trend_points").unwrap_or_else(|_| json!([])),
            })
        })
        .collect())
}

pub(super) async fn load_report_doctors(
    state: &AppState,
    can_see_financial: bool,
    provider_filter: Option<uuid::Uuid>,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                pd.id,
                l.provider_id,
                pd.name,
                pd.title,
                pd.fachbereich,
                COALESCE((
                    SELECT jsonb_agg(
                        jsonb_build_object(
                            'id', ms.id,
                            'code', ms.code,
                            'name_en', ms.name_en,
                            'name_de', ms.name_de,
                            'name_ru', ms.name_ru,
                            'is_active', ms.is_active,
                            'sort_order', ms.sort_order,
                            'is_primary', ds.is_primary
                        )
                        ORDER BY ds.is_primary DESC, ms.sort_order, ms.name_de, ms.name_en
                    )
                    FROM provider_doctor_specializations ds
                    JOIN medical_specializations ms ON ms.id = ds.specialization_id
                    WHERE ds.doctor_id = pd.id
                      AND ms.deleted_at IS NULL
                ), '[]'::jsonb) AS specializations,
                p.name AS provider_name,
                p.address_city,
                p.address_country,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                (
                    SELECT COUNT(DISTINCT a.patient_id)::bigint
                    FROM appointments a
                    WHERE a.doctor_id = pd.id
                      AND a.provider_id = l.provider_id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.doctor_id = pd.id
                      AND a.provider_id = l.provider_id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS feedback_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_treatment_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.doctor_score, f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_doctor_score,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS followup_orders_total,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                      AND off.doctor_followup_status IN ('completed', 'not_required')
                      AND off.followup_1w_status IN ('completed', 'not_required')
                      AND off.followup_1m_status IN ('completed', 'not_required')
                      AND off.followup_6m_status IN ('completed', 'not_required')
                      AND off.package_end_status IN ('completed', 'not_required')
                      AND off.results_handoff_status = 'completed'
                ) AS followup_completed_orders,
                (
                    SELECT ROUND(
                        AVG(
                            EXTRACT(
                                EPOCH FROM (COALESCE(ac.responded_at, ac.closed_at) - ac.created_at)
                            ) / 3600.0
                        )::numeric,
                        2
                    )
                    FROM appointment_communications ac
                    WHERE ac.doctor_id = pd.id
                      AND COALESCE(ac.provider_id, pd.provider_id) = l.provider_id
                      AND ac.target_type = 'doctor'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS avg_response_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.doctor_id = pd.id
                      AND COALESCE(ac.provider_id, pd.provider_id) = l.provider_id
                      AND ac.target_type = 'doctor'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS response_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.doctor_id = pd.id
                      AND COALESCE(ac.provider_id, pd.provider_id) = l.provider_id
                      AND ac.target_type = 'doctor'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('planned', 'sent')
                ) AS open_communication_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.organization_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_organization_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.service_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_service_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.infrastructure_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_infrastructure_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.price_value_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                ) AS avg_price_value_score,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.treatment_success = 'yes'
                ) AS treatment_success_yes_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.treatment_success = 'partial'
                ) AS treatment_success_partial_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.treatment_success IS NOT NULL
                ) AS treatment_success_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.doctor_id = pd.id
                      AND COALESCE(f.provider_id, pd.provider_id) = l.provider_id
                      AND f.complication_reported = true
                ) AS complication_count,
                (
                    SELECT ROUND(AVG(item.turnaround_hours)::numeric, 2)
                    FROM (
                        SELECT EXTRACT(
                                   EPOCH FROM (
                                       MIN(d.created_at) - (
                                           (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                           AT TIME ZONE 'Europe/Berlin'
                                       )
                                   )
                               ) / 3600.0 AS turnaround_hours
                        FROM documents d
                        JOIN appointments a ON a.id = d.appointment_id
                        WHERE a.doctor_id = pd.id
                          AND a.provider_id = l.provider_id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id, a.date, a.end_date, a.time_start, a.time_end
                    ) item
                ) AS avg_findings_turnaround_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM (
                        SELECT a.id
                        FROM documents d
                        JOIN appointments a ON a.id = d.appointment_id
                        WHERE a.doctor_id = pd.id
                          AND a.provider_id = l.provider_id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id
                    ) item
                ) AS findings_sample_count,
                (
                    SELECT COALESCE(
                        SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                            CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                        ))),
                        0
                    )
                    FROM order_leistungen ol
                    WHERE ol.doctor_id = pd.id
                      AND ol.provider_id = l.provider_id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS gross_service_volume
           FROM provider_doctor_links l
           JOIN provider_doctors pd ON pd.id = l.doctor_id
           JOIN providers p ON p.id = l.provider_id
           LEFT JOIN LATERAL (
                SELECT
                    n.id,
                    n.code,
                    n.name_de,
                    n.name_ru
                FROM provider_taxonomy_assignments pta
                JOIN provider_taxonomy_nodes n
                  ON n.id = pta.taxonomy_node_id
                WHERE pta.provider_id = p.id
                  AND n.provider_kind = p.provider_type
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
             AND ($1::uuid IS NULL OR l.provider_id = $1)
             AND (
                ($2::uuid IS NULL AND NULLIF(TRIM($3::text), '') IS NULL)
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE ($2::uuid IS NOT NULL AND n.id = $2)
                           OR (
                                NULLIF(TRIM($3::text), '') IS NOT NULL
                                AND n.code = NULLIF(TRIM($3::text), '')
                           )
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM provider_taxonomy_assignments pta_filter
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE pta_filter.provider_id = p.id
                )
             )
           ORDER BY appointments_90d DESC, delivered_items DESC, pd.name
           LIMIT 50"#,
    )
    .bind(provider_filter)
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_service_volume = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };
            let followup_orders_total = row
                .try_get::<i64, _>("followup_orders_total")
                .unwrap_or_default();
            let followup_completed_orders = row
                .try_get::<i64, _>("followup_completed_orders")
                .unwrap_or_default();
            let treatment_success_yes_count = row
                .try_get::<i64, _>("treatment_success_yes_count")
                .unwrap_or_default();
            let treatment_success_partial_count = row
                .try_get::<i64, _>("treatment_success_partial_count")
                .unwrap_or_default();
            let treatment_success_sample_count = row
                .try_get::<i64, _>("treatment_success_sample_count")
                .unwrap_or_default();
            let complication_count = row
                .try_get::<i64, _>("complication_count")
                .unwrap_or_default();
            let feedback_count = row.try_get::<i64, _>("feedback_count").unwrap_or(0);

            json!({
                "doctor_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "provider_id": row.try_get::<uuid::Uuid, _>("provider_id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "title": row.try_get::<Option<String>, _>("title").unwrap_or_default(),
                "fachbereich": row.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
                "specializations": row.try_get::<Value, _>("specializations").unwrap_or_else(|_| json!([])),
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or(0),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
                "feedback_count": feedback_count,
                "avg_treatment_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_treatment_score").unwrap_or_default()
                ),
                "avg_doctor_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_doctor_score").unwrap_or_default()
                ),
                "avg_organization_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_organization_score").unwrap_or_default()
                ),
                "avg_service_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_service_score").unwrap_or_default()
                ),
                "avg_infrastructure_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_infrastructure_score").unwrap_or_default()
                ),
                "avg_price_value_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_price_value_score").unwrap_or_default()
                ),
                "avg_response_hours": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_response_hours").unwrap_or_default()
                ),
                "avg_findings_turnaround_hours": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_findings_turnaround_hours").unwrap_or_default()
                ),
                "response_sample_count": row.try_get::<i64, _>("response_sample_count").unwrap_or(0),
                "open_communication_count": row.try_get::<i64, _>("open_communication_count").unwrap_or(0),
                "findings_sample_count": row.try_get::<i64, _>("findings_sample_count").unwrap_or(0),
                "treatment_success_yes_rate": percentage(
                    treatment_success_yes_count,
                    treatment_success_sample_count,
                ),
                "treatment_success_partial_rate": percentage(
                    treatment_success_partial_count,
                    treatment_success_sample_count,
                ),
                "complication_rate": percentage(complication_count, feedback_count),
                "followup_orders_total": followup_orders_total,
                "followup_completed_orders": followup_completed_orders,
                "followup_completion_rate": percentage(
                    followup_completed_orders,
                    followup_orders_total,
                ),
                "gross_service_volume": gross_service_volume,
            })
        })
        .collect())
}

pub(super) async fn load_report_non_medical_providers(
    state: &AppState,
    can_see_financial: bool,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                p.id,
                p.name,
                p.address_city,
                p.address_country,
                p.internal_rating,
                p.internal_rating_note,
                COALESCE(p.taxonomy_attributes, '{}'::jsonb) AS taxonomy_attributes,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                COALESCE(taxonomy_path.path, '[]'::json) AS taxonomy_path,
                taxonomy_path.path_label AS taxonomy_path_label,
                (
                    SELECT COUNT(*)::bigint
                    FROM service_catalog s
                    WHERE s.provider_id = p.id
                ) AS service_count,
                (
                    SELECT COUNT(DISTINCT patient_id)::bigint
                    FROM (
                        SELECT a.patient_id
                        FROM appointments a
                        WHERE a.provider_id = p.id
                          AND a.status <> 'cancelled'
                          AND a.date >= CURRENT_DATE - 90
                        UNION
                        SELECT cs.patient_id
                        FROM concierge_services cs
                        WHERE cs.provider_id = p.id
                          AND cs.created_at >= now() - INTERVAL '90 days'
                        UNION
                        SELECT o.patient_id
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE ol.provider_id = p.id
                          AND ol.status IN ('delivered', 'approved', 'invoiced')
                          AND ol.created_at >= now() - INTERVAL '90 days'
                    ) linked_patients
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.appointment_type = 'non_medical'
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.created_at >= now() - INTERVAL '90 days'
                ) AS concierge_requests_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.status IN ('planned', 'booked', 'confirmed', 'in_service')
                ) AS open_concierge_requests,
                (
                    SELECT COUNT(*)::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                      AND cs.status = 'completed'
                      AND COALESCE(cs.completed_at, cs.updated_at, cs.created_at) >= now() - INTERVAL '90 days'
                ) AS completed_concierge_requests_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(DISTINCT COALESCE(NULLIF(TRIM(cs.vendor_name), ''), cs.title))::bigint
                    FROM concierge_services cs
                    WHERE cs.provider_id = p.id
                ) AS vendor_count,
                (
                    SELECT COALESCE(json_agg(item.label ORDER BY item.label), '[]'::json)
                    FROM (
                        SELECT DISTINCT label
                        FROM (
                            SELECT s.service_name AS label
                            FROM service_catalog s
                            WHERE s.provider_id = p.id
                            UNION
                            SELECT 'concierge_service_kind.' || cs.service_kind AS label
                            FROM concierge_services cs
                            WHERE cs.provider_id = p.id
                        ) labels
                        WHERE label IS NOT NULL AND TRIM(label) <> ''
                        ORDER BY label
                        LIMIT 5
                    ) item
                ) AS service_focus,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.concierge_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_concierge_score,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS feedback_count,
                (
                    SELECT COALESCE(
                        SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                            CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                        ))),
                        0
                    )
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS gross_service_volume
           FROM providers p
           LEFT JOIN LATERAL (
                SELECT
                    n.id,
                    n.code,
                    n.name_de,
                    n.name_ru
                FROM provider_taxonomy_assignments pta
                JOIN provider_taxonomy_nodes n
                  ON n.id = pta.taxonomy_node_id
                WHERE pta.provider_id = p.id
                  AND n.provider_kind = 'non_medical'
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           LEFT JOIN LATERAL (
                WITH RECURSIVE ancestors AS (
                    SELECT
                        n.id,
                        n.parent_id,
                        n.code,
                        n.name_de,
                        n.name_ru,
                        0 AS depth
                    FROM provider_taxonomy_nodes n
                    WHERE n.id = primary_taxonomy.id
                    UNION ALL
                    SELECT
                        parent.id,
                        parent.parent_id,
                        parent.code,
                        parent.name_de,
                        parent.name_ru,
                        child.depth + 1
                    FROM provider_taxonomy_nodes parent
                    JOIN ancestors child
                      ON child.parent_id = parent.id
                )
                SELECT
                    COALESCE(
                        json_agg(
                            json_build_object(
                                'id', id,
                                'code', code,
                                'name_de', name_de,
                                'name_ru', name_ru
                            )
                            ORDER BY depth DESC
                        ),
                        '[]'::json
                    ) AS path,
                    string_agg(name_de, ' / ' ORDER BY depth DESC) AS path_label
                FROM ancestors
           ) taxonomy_path ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'non_medical'
             AND (
                ($1::uuid IS NULL AND NULLIF(TRIM($2::text), '') IS NULL)
                OR EXISTS (
                    WITH RECURSIVE selected_taxonomy AS (
                        SELECT n.id
                        FROM provider_taxonomy_nodes n
                        WHERE ($1::uuid IS NOT NULL AND n.id = $1)
                           OR (
                                NULLIF(TRIM($2::text), '') IS NOT NULL
                                AND n.code = NULLIF(TRIM($2::text), '')
                           )
                        UNION ALL
                        SELECT child.id
                        FROM provider_taxonomy_nodes child
                        JOIN selected_taxonomy parent
                          ON child.parent_id = parent.id
                    )
                    SELECT 1
                    FROM provider_taxonomy_assignments pta_filter
                    JOIN selected_taxonomy st
                      ON st.id = pta_filter.taxonomy_node_id
                    WHERE pta_filter.provider_id = p.id
                )
             )
           ORDER BY concierge_requests_90d DESC, appointments_90d DESC, p.name
           LIMIT 25"#,
    )
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_service_volume = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };

            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "taxonomy_path": row.try_get::<Value, _>("taxonomy_path").unwrap_or_else(|_| json!([])),
                "taxonomy_path_label": row.try_get::<Option<String>, _>("taxonomy_path_label").unwrap_or_default(),
                "taxonomy_attributes": row.try_get::<Value, _>("taxonomy_attributes").unwrap_or_else(|_| json!({})),
                "internal_rating": row.try_get::<Option<f64>, _>("internal_rating").unwrap_or_default(),
                "internal_rating_note": row.try_get::<Option<String>, _>("internal_rating_note").unwrap_or_default(),
                "service_count": row.try_get::<i64, _>("service_count").unwrap_or(0),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "concierge_requests_90d": row.try_get::<i64, _>("concierge_requests_90d").unwrap_or(0),
                "open_concierge_requests": row.try_get::<i64, _>("open_concierge_requests").unwrap_or(0),
                "completed_concierge_requests_90d": row.try_get::<i64, _>("completed_concierge_requests_90d").unwrap_or(0),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or(0),
                "vendor_count": row.try_get::<i64, _>("vendor_count").unwrap_or(0),
                "service_focus": row.try_get::<Value, _>("service_focus").unwrap_or_else(|_| json!([])),
                "avg_concierge_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_concierge_score").unwrap_or_default()
                ),
                "feedback_count": row.try_get::<i64, _>("feedback_count").unwrap_or(0),
                "gross_service_volume": gross_service_volume,
            })
        })
        .collect())
}
