use super::*;

pub(super) async fn reports_workspace<D: StatsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ReportsWorkspaceQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ReportsView) {
        return resp;
    }

    let role = auth.role;
    let full_access = role.has_full_access();
    let include_clinics = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
        );
    let include_countries = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Sales
        );
    let include_service_types = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
        );
    let include_medical_providers = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
        );
    let include_provider_costs = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
        );
    let include_billing_kpis =
        full_access || matches!(role, Role::Ceo | Role::CeoAssistant | Role::Billing);
    let include_doctors = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
        );
    let include_non_medical_providers = full_access
        || matches!(
            role,
            Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing | Role::Sales
        );
    let include_sales_kpis =
        full_access || matches!(role, Role::Ceo | Role::CeoAssistant | Role::Sales);
    let can_see_financial = role.can_see_financial_data();
    let taxonomy_filter = ReportTaxonomyFilter::new(query.taxonomy_node_id, query.taxonomy_code);

    let (
        summary,
        clinics,
        countries,
        service_types,
        medical_providers,
        provider_costs,
        billing_kpis,
        doctors,
        non_medical_providers,
        sales_kpis,
    ) = match tokio::try_join!(
        async {
            load_reports_summary(&state, can_see_financial)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "load reports summary");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load reports workspace",
                    )
                })
        },
        async {
            if include_clinics {
                load_report_clinics(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report clinics");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_countries {
                load_report_countries(&state, can_see_financial)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report countries");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_service_types {
                load_report_service_types(&state, can_see_financial)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report service types");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_medical_providers {
                load_report_medical_providers(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report medical providers");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_provider_costs {
                load_report_provider_costs(&state, None, &taxonomy_filter)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report provider costs");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_billing_kpis {
                load_billing_kpis(&deps, &state)
                    .await
                    .map(Some)
                    .map_err(|e| {
                        tracing::error!(error = %e, "load billing kpis");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(None)
            }
        },
        async {
            if include_doctors {
                load_report_doctors(&state, can_see_financial, None, &taxonomy_filter)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report doctors");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_non_medical_providers {
                load_report_non_medical_providers(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "load report non medical providers");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to load reports workspace",
                        )
                    })
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if include_sales_kpis {
                load_sales_kpis(&deps, &state).await.map(Some).map_err(|e| {
                    tracing::error!(error = %e, "load sales kpis");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load reports workspace",
                    )
                })
            } else {
                Ok(None)
            }
        },
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };

    let mut allowed_sections = Vec::new();
    if include_clinics {
        allowed_sections.push("clinics");
    }
    if include_countries {
        allowed_sections.push("countries");
    }
    if include_service_types {
        allowed_sections.push("service_types");
    }
    if include_medical_providers {
        allowed_sections.push("medical_providers");
    }
    if include_provider_costs {
        allowed_sections.push("provider_costs");
    }
    if include_billing_kpis {
        allowed_sections.push("billing_kpis");
    }
    if include_doctors {
        allowed_sections.push("doctors");
    }
    if include_non_medical_providers {
        allowed_sections.push("non_medical_providers");
    }
    if include_sales_kpis {
        allowed_sections.push("sales_kpis");
    }

    Json(json!({
        "summary": summary,
        "allowed_sections": allowed_sections,
        "clinics": clinics,
        "countries": countries,
        "service_types": service_types,
        "medical_providers": medical_providers,
        "provider_costs": provider_costs,
        "billing_kpis": billing_kpis,
        "doctors": doctors,
        "non_medical_providers": non_medical_providers,
        "sales_kpis": sales_kpis,
        "financial_metrics_visible": can_see_financial,
    }))
    .into_response()
}

pub(super) async fn load_reports_summary(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Value, sqlx::Error> {
    let summary = sqlx::query(
        r#"SELECT
                (
                    SELECT COUNT(*)::bigint
                    FROM patients
                    WHERE is_active = true
                ) AS active_patients,
                (
                    SELECT COUNT(*)::bigint
                    FROM orders
                    WHERE status = 'active'
                      AND intake_state <> 'draft'
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM providers
                    WHERE is_active = true
                      AND provider_type = 'medical'
                ) AS active_clinics,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen
                    WHERE status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_service_items,
                (
                    SELECT COALESCE(
                        SUM(order_line_net(quantity, unit_price, discount_percent) * (1 + (
                            CASE WHEN is_cost_passthrough THEN 0 ELSE vat_rate END / 100
                        ))),
                        0
                    )
                    FROM order_leistungen
                    WHERE status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_service_volume"#,
    )
    .fetch_one(&state.db)
    .await?;

    let delivered_service_volume = if can_see_financial {
        Some(decimal_to_string(
            summary
                .try_get::<Decimal, _>("delivered_service_volume")
                .unwrap_or(Decimal::ZERO),
        ))
    } else {
        None
    };

    Ok(json!({
        "active_patients": summary.try_get::<i64, _>("active_patients").unwrap_or(0),
        "active_orders": summary.try_get::<i64, _>("active_orders").unwrap_or(0),
        "active_clinics": summary.try_get::<i64, _>("active_clinics").unwrap_or(0),
        "delivered_service_items": summary.try_get::<i64, _>("delivered_service_items").unwrap_or(0),
        "delivered_service_volume": delivered_service_volume,
    }))
}

pub(super) async fn load_report_clinics(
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
                p.provider_type,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                (
                    SELECT COUNT(DISTINCT a.patient_id)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(*)::bigint
                    FROM provider_doctor_links l
                    WHERE l.provider_id = p.id
                ) AS doctor_count,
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
                ) AS gross_service_volume,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS feedback_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_feedback_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_treatment_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.doctor_score, f.treatment_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_doctor_score,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS followup_orders_total,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    JOIN order_followup_flows off ON off.order_id = ol.order_id
                    WHERE ol.provider_id = p.id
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
                    WHERE ac.provider_id = p.id
                      AND ac.target_type = 'clinic'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS avg_response_hours,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.provider_id = p.id
                      AND ac.target_type = 'clinic'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('answered', 'closed')
                      AND COALESCE(ac.responded_at, ac.closed_at) IS NOT NULL
                ) AS response_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointment_communications ac
                    WHERE ac.provider_id = p.id
                      AND ac.target_type = 'clinic'
                      AND ac.direction = 'outbound'
                      AND ac.status IN ('planned', 'sent')
                ) AS open_communication_count,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.organization_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_organization_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.service_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_service_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.infrastructure_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_infrastructure_score,
                (
                    SELECT ROUND(
                        AVG(COALESCE(f.price_value_score, f.overall_score))::numeric,
                        2
                    )
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                ) AS avg_price_value_score,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.treatment_success = 'yes'
                ) AS treatment_success_yes_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.treatment_success = 'partial'
                ) AS treatment_success_partial_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
                      AND f.treatment_success IS NOT NULL
                ) AS treatment_success_sample_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM patient_feedback_forms f
                    WHERE f.provider_id = p.id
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
                        WHERE a.provider_id = p.id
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
                        WHERE a.provider_id = p.id
                          AND d.art = 'arztbrief'
                          AND d.status IN ('active', 'archived')
                          AND d.created_at >= (
                                (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin'
                          )
                        GROUP BY a.id
                    ) item
                ) AS findings_sample_count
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
                  AND n.provider_kind = p.provider_type
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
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
           ORDER BY appointments_90d DESC, active_patients_90d DESC, p.name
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
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "provider_type": row.try_get::<String, _>("provider_type").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or(0),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or(0),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or(0),
                "doctor_count": row.try_get::<i64, _>("doctor_count").unwrap_or(0),
                "feedback_count": feedback_count,
                "gross_service_volume": gross_service_volume,
                "avg_feedback_score": optional_decimal_to_f64(
                    row.try_get::<Option<Decimal>, _>("avg_feedback_score").unwrap_or_default()
                ),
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
            })
        })
        .collect())
}

pub(super) async fn load_report_countries(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"WITH patient_country AS (
                SELECT
                    id,
                    COALESCE(
                        NULLIF(TRIM(residence_country), ''),
                        NULLIF(TRIM(address_country), ''),
                        NULLIF(TRIM(nationality), ''),
                        'Unknown'
                    ) AS country
                FROM patients
                WHERE is_active = true
            )
            SELECT
                pc.country,
                COUNT(*)::bigint AS patient_count,
                (
                    SELECT COUNT(*)::bigint
                    FROM orders o
                    JOIN patient_country pc_inner ON pc_inner.id = o.patient_id
                    WHERE pc_inner.country = pc.country
                      AND o.status = 'active'
                      AND o.intake_state <> 'draft'
                ) AS active_orders,
                (
                    SELECT COALESCE(SUM(GREATEST(i.total_gross - i.credited_amount, 0)), 0)
                    FROM invoices i
                    JOIN patient_country pc_inner ON pc_inner.id = i.patient_id
                    WHERE pc_inner.country = pc.country
                      AND i.status NOT IN ('draft', 'cancelled')
                      AND i.invoice_type <> 'advance'
                      AND UPPER(i.currency) = 'EUR'
                ) AS gross_invoiced
            FROM patient_country pc
            GROUP BY pc.country
            ORDER BY patient_count DESC, pc.country
            LIMIT 20"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_invoiced = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_invoiced")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };

            json!({
                "country": row.try_get::<String, _>("country").unwrap_or_else(|_| "Unknown".to_string()),
                "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or(0),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or(0),
                "gross_invoiced": gross_invoiced,
            })
        })
        .collect())
}

pub(super) async fn load_report_service_types(
    state: &AppState,
    can_see_financial: bool,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                CASE
                    WHEN ol.is_cost_passthrough THEN 'cost_passthrough'
                    WHEN COALESCE(p.provider_type, 'medical') = 'non_medical' THEN 'non_medical'
                    ELSE 'medical'
                END AS service_type,
                COUNT(*)::bigint AS item_count,
                COUNT(DISTINCT o.patient_id)::bigint AS patient_count,
                COUNT(DISTINCT ol.order_id)::bigint AS order_count,
                COALESCE(
                    SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                        CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                    ))),
                    0
                ) AS gross_total
           FROM order_leistungen ol
           LEFT JOIN providers p ON p.id = ol.provider_id
           LEFT JOIN orders o ON o.id = ol.order_id
           WHERE ol.status IN ('delivered', 'approved', 'invoiced')
           GROUP BY 1
           ORDER BY item_count DESC, service_type"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let gross_total = if can_see_financial {
                Some(decimal_to_string(
                    row.try_get::<Decimal, _>("gross_total")
                        .unwrap_or(Decimal::ZERO),
                ))
            } else {
                None
            };

            json!({
                "service_type": row.try_get::<String, _>("service_type").unwrap_or_default(),
                "item_count": row.try_get::<i64, _>("item_count").unwrap_or(0),
                "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or(0),
                "order_count": row.try_get::<i64, _>("order_count").unwrap_or(0),
                "gross_total": gross_total,
            })
        })
        .collect())
}

pub(super) async fn load_report_medical_providers(
    state: &AppState,
    can_see_financial: bool,
    taxonomy_filter: &ReportTaxonomyFilter,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"WITH patient_country AS (
                SELECT
                    id,
                    COALESCE(
                        NULLIF(TRIM(residence_country), ''),
                        NULLIF(TRIM(address_country), ''),
                        NULLIF(TRIM(nationality), ''),
                        'Unknown'
                    ) AS country
                FROM patients
            )
            SELECT
                p.id,
                p.name,
                p.address_city,
                p.address_country,
                primary_taxonomy.id AS taxonomy_node_id,
                primary_taxonomy.code AS taxonomy_node_code,
                primary_taxonomy.name_de AS taxonomy_node_name_de,
                primary_taxonomy.name_ru AS taxonomy_node_name_ru,
                (
                    SELECT COUNT(DISTINCT a.patient_id)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS active_patients_90d,
                (
                    SELECT COUNT(*)::bigint
                    FROM appointments a
                    WHERE a.provider_id = p.id
                      AND a.status <> 'cancelled'
                      AND a.date >= CURRENT_DATE - 90
                ) AS appointments_90d,
                (
                    SELECT COUNT(DISTINCT ol.order_id)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS active_orders,
                (
                    SELECT COUNT(*)::bigint
                    FROM order_leistungen ol
                    WHERE ol.provider_id = p.id
                      AND ol.status IN ('delivered', 'approved', 'invoiced')
                ) AS delivered_items,
                (
                    SELECT COUNT(*)::bigint
                    FROM provider_doctor_links l
                    WHERE l.provider_id = p.id
                ) AS doctor_count,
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
                ) AS gross_service_volume,
                (
                    SELECT COALESCE(json_agg(item.label ORDER BY item.label), '[]'::json)
                    FROM (
                        SELECT
                            COALESCE(NULLIF(TRIM(pd.fachbereich), ''), 'provider_specialty.unknown') AS label,
                            COUNT(*) AS usage_count
                        FROM provider_doctor_links l
                        JOIN provider_doctors pd ON pd.id = l.doctor_id
                        WHERE l.provider_id = p.id
                        GROUP BY 1
                        ORDER BY usage_count DESC, label
                        LIMIT 5
                    ) item
                ) AS doctor_specialties,
                (
                    SELECT COALESCE(json_agg(item.label ORDER BY item.label), '[]'::json)
                    FROM (
                        SELECT
                            COALESCE(NULLIF(TRIM(ol.description), ''), 'order_service.unnamed') AS label,
                            COUNT(*) AS usage_count
                        FROM order_leistungen ol
                        WHERE ol.provider_id = p.id
                          AND ol.status IN ('delivered', 'approved', 'invoiced')
                        GROUP BY 1
                        ORDER BY usage_count DESC, label
                        LIMIT 5
                    ) item
                ) AS service_focus,
                (
                    SELECT COALESCE(json_agg(item.country ORDER BY item.country), '[]'::json)
                    FROM (
                        SELECT
                            pc.country,
                            COUNT(DISTINCT linked.patient_id) AS patient_count
                        FROM (
                            SELECT a.patient_id
                            FROM appointments a
                            WHERE a.provider_id = p.id
                              AND a.status <> 'cancelled'
                              AND a.date >= CURRENT_DATE - 365
                            UNION
                            SELECT o.patient_id
                            FROM order_leistungen ol
                            JOIN orders o ON o.id = ol.order_id
                            WHERE ol.provider_id = p.id
                              AND ol.status IN ('delivered', 'approved', 'invoiced')
                              AND COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) >=
                                  now() - INTERVAL '365 days'
                        ) linked
                        JOIN patient_country pc ON pc.id = linked.patient_id
                        GROUP BY pc.country
                        ORDER BY patient_count DESC, pc.country
                        LIMIT 5
                    ) item
                ) AS patient_country_mix,
                (
                    SELECT MAX(item.activity_at)
                    FROM (
                        SELECT
                            COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS activity_at
                        FROM order_leistungen ol
                        WHERE ol.provider_id = p.id
                          AND ol.status IN ('delivered', 'approved', 'invoiced')
                        UNION ALL
                        SELECT
                            (COALESCE(a.end_date, a.date)::timestamp + COALESCE(a.time_end, a.time_start, TIME '00:00'))
                                AT TIME ZONE 'Europe/Berlin' AS activity_at
                        FROM appointments a
                        WHERE a.provider_id = p.id
                          AND a.status <> 'cancelled'
                    ) item
                ) AS last_activity_at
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
                  AND n.provider_kind = p.provider_type
                  AND n.is_active = TRUE
                ORDER BY pta.is_primary DESC, n.sort_order, n.name_de
                LIMIT 1
           ) primary_taxonomy ON TRUE
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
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
           ORDER BY gross_service_volume DESC, appointments_90d DESC, p.name
           LIMIT 30"#,
    )
    .bind(taxonomy_filter.node_id)
    .bind(taxonomy_filter.code_param())
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "provider_id": row.try_get::<uuid::Uuid, _>("id").unwrap_or_else(|_| uuid::Uuid::nil()),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
                "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
                "taxonomy_node_id": row.try_get::<Option<uuid::Uuid>, _>("taxonomy_node_id").unwrap_or_default(),
                "taxonomy_node_code": row.try_get::<Option<String>, _>("taxonomy_node_code").unwrap_or_default(),
                "taxonomy_node_name_de": row.try_get::<Option<String>, _>("taxonomy_node_name_de").unwrap_or_default(),
                "taxonomy_node_name_ru": row.try_get::<Option<String>, _>("taxonomy_node_name_ru").unwrap_or_default(),
                "active_patients_90d": row.try_get::<i64, _>("active_patients_90d").unwrap_or_default(),
                "appointments_90d": row.try_get::<i64, _>("appointments_90d").unwrap_or_default(),
                "active_orders": row.try_get::<i64, _>("active_orders").unwrap_or_default(),
                "delivered_items": row.try_get::<i64, _>("delivered_items").unwrap_or_default(),
                "doctor_count": row.try_get::<i64, _>("doctor_count").unwrap_or_default(),
                "gross_service_volume": can_see_financial.then(|| decimal_to_string(
                    row.try_get::<Decimal, _>("gross_service_volume").unwrap_or(Decimal::ZERO)
                )),
                "doctor_specialties": row.try_get::<Value, _>("doctor_specialties").unwrap_or_else(|_| json!([])),
                "service_focus": row.try_get::<Value, _>("service_focus").unwrap_or_else(|_| json!([])),
                "patient_country_mix": row.try_get::<Value, _>("patient_country_mix").unwrap_or_else(|_| json!([])),
                "last_activity_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("last_activity_at").ok().map(|value| value.to_rfc3339()),
            })
        })
        .collect())
}
