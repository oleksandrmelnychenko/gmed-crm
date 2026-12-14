use super::*;

pub(super) async fn ceo_dashboard<D: StatsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Ceo, Role::CeoAssistant]) {
        return resp;
    }

    let (
        summary,
        countries,
        service_mix,
        patient_manager_kpis,
        interpreter_kpis,
        concierge_kpis,
        provider_kpis,
    ) = match tokio::try_join!(
        async {
            load_ceo_summary(&deps, &state).await.map_err(|e| {
                tracing::error!(error = %e, "load ceo dashboard summary");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load CEO dashboard summary",
                )
            })
        },
        async {
            load_ceo_countries(&state).await.map_err(|e| {
                tracing::error!(error = %e, "load ceo dashboard countries");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load CEO dashboard countries",
                )
            })
        },
        async {
            load_ceo_service_mix(&state).await.map_err(|e| {
                tracing::error!(error = %e, "load ceo dashboard service mix");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load CEO dashboard service mix",
                )
            })
        },
        async {
            load_patient_manager_kpis(&state).await.map_err(|e| {
                tracing::error!(error = %e, "load patient manager kpis");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load patient manager KPIs",
                )
            })
        },
        async {
            load_interpreter_kpis(&state).await.map_err(|e| {
                tracing::error!(error = %e, "load interpreter kpis");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load interpreter KPIs",
                )
            })
        },
        async {
            load_concierge_kpis(&state).await.map_err(|e| {
                tracing::error!(error = %e, "load concierge kpis");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load concierge KPIs",
                )
            })
        },
        async {
            load_provider_kpis(&state).await.map_err(|e| {
                tracing::error!(error = %e, "load provider kpis");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load clinic KPIs",
                )
            })
        },
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };

    Json(json!({
        "summary": summary,
        "countries": countries,
        "service_mix": service_mix,
        "patient_manager_kpis": patient_manager_kpis,
        "interpreter_kpis": interpreter_kpis,
        "concierge_kpis": concierge_kpis,
        "provider_kpis": provider_kpis,
    }))
    .into_response()
}

pub(super) async fn load_ceo_summary<D: StatsDeps>(
    deps: &D,
    state: &AppState,
) -> Result<Value, sqlx::Error> {
    let (
        finance,
        outstanding_receivables,
        average_revenue_row,
        on_time_row,
        patients,
        retention,
    ) = tokio::try_join!(
        sqlx::query(
            r#"SELECT
                COALESCE(SUM(CASE
                    WHEN status NOT IN ('draft', 'cancelled')
                     AND invoice_type <> 'advance'
                     AND UPPER(currency) = 'EUR'
                     AND issued_at >= date_trunc('month', now())
                    THEN GREATEST(total_gross - credited_amount, 0) ELSE 0 END), 0) AS invoiced_this_month,
                (
                    COALESCE((
                        SELECT SUM(CASE
                            WHEN ipt.transaction_type = 'payment' THEN ipt.amount_gross
                            ELSE -ipt.amount_gross
                        END)
                        FROM invoice_payment_transactions ipt
                        JOIN invoices inv ON inv.id = ipt.invoice_id
                        WHERE UPPER(inv.currency) = 'EUR'
                          AND ipt.payment_method <> 'credit_transfer'
                          AND ipt.received_on >= date_trunc('month', now())::date
                    ), 0)
                    - COALESCE((
                        SELECT SUM(CASE
                            WHEN irt.transaction_type = 'refund' THEN irt.amount_gross
                            ELSE -irt.amount_gross
                        END)
                        FROM invoice_refund_transactions irt
                        JOIN invoices inv ON inv.id = irt.invoice_id
                        WHERE UPPER(inv.currency) = 'EUR'
                          AND irt.payment_method <> 'credit_transfer'
                          AND irt.refunded_on >= date_trunc('month', now())::date
                    ), 0)
                    + COALESCE(SUM(CASE
                        WHEN status <> 'cancelled'
                         AND UPPER(currency) = 'EUR'
                         AND paid_at IS NOT NULL
                         AND paid_at >= date_trunc('month', now())
                         AND NOT EXISTS (
                             SELECT 1 FROM invoice_payment_transactions ipt
                             WHERE ipt.invoice_id = invoices.id
                         )
                        THEN paid_amount ELSE 0 END), 0)
                ) AS collected_this_month,
                COALESCE(SUM(CASE
                    WHEN status NOT IN ('draft', 'cancelled')
                     AND invoice_type <> 'advance'
                     AND UPPER(currency) = 'EUR'
                     AND issued_at >= date_trunc('quarter', now())
                    THEN GREATEST(total_gross - credited_amount, 0) ELSE 0 END), 0) AS invoiced_this_quarter
           FROM invoices"#,
        )
        .fetch_one(&state.db),
        deps.open_patient_receivables(&state.db, "EUR"),
        sqlx::query(
            r#"SELECT COALESCE(
                SUM(GREATEST(total_gross - credited_amount, 0)) / NULLIF(COUNT(DISTINCT patient_id), 0),
                0
            ) AS average_revenue_per_patient
           FROM invoices
           WHERE status NOT IN ('draft', 'cancelled')
             AND invoice_type <> 'advance'
             AND UPPER(currency) = 'EUR'"#,
        )
        .fetch_one(&state.db),
        sqlx::query(
            r#"SELECT COALESCE(
                ROUND((
                    100.0
                    * COUNT(*) FILTER (
                        WHERE status = 'paid'
                          AND due_date IS NOT NULL
                          AND total_gross - credited_amount > 0
                          AND paid_at::date <= due_date
                    )
                    / NULLIF(COUNT(*) FILTER (
                        WHERE status = 'paid'
                          AND due_date IS NOT NULL
                          AND total_gross - credited_amount > 0
                    ), 0)
                )::numeric, 1),
                0
            ) AS on_time_payment_rate_pct
           FROM invoices"#,
        )
        .fetch_one(&state.db),
        sqlx::query(
            r#"SELECT
                COUNT(*) FILTER (
                    WHERE created_at >= date_trunc('month', now())
                )::bigint AS new_patients_this_month,
                COUNT(*) FILTER (WHERE is_active = true)::bigint AS active_patients_total,
                (
                    SELECT COUNT(DISTINCT patient_id)::bigint
                    FROM orders
                    WHERE status = 'active' AND intake_state <> 'draft'
                ) AS active_patients_under_care
           FROM patients"#,
        )
        .fetch_one(&state.db),
        sqlx::query(
            r#"WITH per_patient AS (
                SELECT patient_id, COUNT(*)::bigint AS order_count
                FROM orders
                WHERE intake_state <> 'draft'
                  AND status <> 'cancelled'
                GROUP BY patient_id
            )
            SELECT
                COUNT(*) FILTER (WHERE order_count >= 2)::bigint AS returning_patients,
                COUNT(*)::bigint AS patients_with_orders,
                COALESCE(
                    ROUND((
                        100.0 * COUNT(*) FILTER (WHERE order_count >= 2)
                        / NULLIF(COUNT(*), 0)
                    )::numeric, 1),
                    0
                ) AS retention_rate_pct
            FROM per_patient"#,
        )
        .fetch_one(&state.db),
    )?;

    Ok(json!({
        "invoiced_this_month": decimal_to_string(
            finance
                .try_get::<Decimal, _>("invoiced_this_month")
                .unwrap_or(Decimal::ZERO)
        ),
        "collected_this_month": decimal_to_string(
            finance
                .try_get::<Decimal, _>("collected_this_month")
                .unwrap_or(Decimal::ZERO)
        ),
        "invoiced_this_quarter": decimal_to_string(
            finance
                .try_get::<Decimal, _>("invoiced_this_quarter")
                .unwrap_or(Decimal::ZERO)
        ),
        "outstanding_receivables": decimal_to_string(outstanding_receivables),
        "average_revenue_per_patient": decimal_to_string(
            average_revenue_row
                .try_get::<Decimal, _>("average_revenue_per_patient")
                .unwrap_or(Decimal::ZERO)
        ),
        "on_time_payment_rate_pct": optional_decimal_to_f64(
            on_time_row
                .try_get::<Option<Decimal>, _>("on_time_payment_rate_pct")
                .unwrap_or_default()
        ).unwrap_or(0.0),
        "new_patients_this_month": patients
            .try_get::<i64, _>("new_patients_this_month")
            .unwrap_or(0),
        "active_patients_total": patients
            .try_get::<i64, _>("active_patients_total")
            .unwrap_or(0),
        "active_patients_under_care": patients
            .try_get::<i64, _>("active_patients_under_care")
            .unwrap_or(0),
        "returning_patients": retention
            .try_get::<i64, _>("returning_patients")
            .unwrap_or(0),
        "patients_with_orders": retention
            .try_get::<i64, _>("patients_with_orders")
            .unwrap_or(0),
        "retention_rate_pct": optional_decimal_to_f64(
            retention
                .try_get::<Option<Decimal>, _>("retention_rate_pct")
                .unwrap_or_default()
        ).unwrap_or(0.0),
        "retention_definition": "patients with two or more orders divided by patients with at least one order",
    }))
}

pub(super) async fn load_ceo_countries(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                COALESCE(
                    NULLIF(TRIM(residence_country), ''),
                    NULLIF(TRIM(address_country), ''),
                    NULLIF(TRIM(nationality), ''),
                    'Unknown'
                ) AS country,
                COUNT(*)::bigint AS patient_count
           FROM patients
           WHERE is_active = true
           GROUP BY 1
           ORDER BY 2 DESC, 1
           LIMIT 10"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "country": row.try_get::<String, _>("country").unwrap_or_else(|_| "Unknown".to_string()),
                "patient_count": row.try_get::<i64, _>("patient_count").unwrap_or(0),
            })
        })
        .collect())
}

pub(super) async fn load_ceo_service_mix(state: &AppState) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT
                CASE
                    WHEN ol.is_cost_passthrough THEN 'cost_passthrough'
                    WHEN COALESCE(p.provider_type, 'medical') = 'non_medical' THEN 'non_medical'
                    ELSE 'medical'
                END AS service_type,
                COUNT(*)::bigint AS item_count,
                -- Pass-through lines are re-billed at 0 %.
                COALESCE(
                    SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                        CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                    ))),
                    0
                ) AS gross_total
           FROM order_leistungen ol
           JOIN orders o ON o.id = ol.order_id
           LEFT JOIN providers p ON p.id = ol.provider_id
           WHERE ol.status IN ('delivered', 'approved', 'invoiced')
             AND o.status <> 'cancelled'
             AND o.intake_state <> 'draft'
             AND UPPER(COALESCE(o.currency, 'EUR')) = 'EUR'
           GROUP BY 1
           ORDER BY 2 DESC, 1"#,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "service_type": row.try_get::<String, _>("service_type").unwrap_or_default(),
                "item_count": row.try_get::<i64, _>("item_count").unwrap_or(0),
                "gross_total": decimal_to_string(
                    row.try_get::<Decimal, _>("gross_total").unwrap_or(Decimal::ZERO)
                ),
            })
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum LeadCountryKey {
    Code(String),
    Text(String),
    Unspecified,
}

pub(super) fn lead_country_name_code(name: &str) -> Option<&'static str> {
    Some(match name {
        "france" | "frankreich" | "франция" => "FR",
        "italy" | "italien" | "italia" | "италия" => "IT",
        "spain" | "spanien" | "españa" | "espana" | "испания" => "ES",
        "portugal" | "португалия" => "PT",
        "netherlands"
        | "the netherlands"
        | "niederlande"
        | "holland"
        | "нидерланды"
        | "голландия" => "NL",
        "belgium" | "belgien" | "бельгия" => "BE",
        "luxembourg" | "luxemburg" | "люксембург" => "LU",
        "ireland" | "irland" | "ирландия" => "IE",
        "greece" | "griechenland" | "греция" => "GR",
        "cyprus" | "zypern" | "кипр" => "CY",
        "malta" | "мальта" => "MT",
        "denmark" | "dänemark" | "дания" => "DK",
        "sweden" | "schweden" | "швеция" => "SE",
        "norway" | "norwegen" | "норвегия" => "NO",
        "finland" | "finnland" | "финляндия" => "FI",
        "iceland" | "island" | "исландия" => "IS",
        "hungary" | "ungarn" | "венгрия" => "HU",
        "romania" | "rumänien" | "румыния" => "RO",
        "bulgaria" | "bulgarien" | "болгария" => "BG",
        "slovakia" | "slowakei" | "словакия" => "SK",
        "slovenia" | "slowenien" | "словения" => "SI",
        "croatia" | "kroatien" | "хорватия" => "HR",
        "serbia" | "serbien" | "сербия" => "RS",
        "montenegro" | "черногория" => "ME",
        "bosnia and herzegovina" | "bosnien und herzegowina" | "босния и герцеговина" => {
            "BA"
        }
        "albania" | "albanien" | "албания" => "AL",
        "north macedonia" | "nordmazedonien" | "северная македония" => "MK",
        "kosovo" | "косово" => "XK",
        "liechtenstein" | "лихтенштейн" => "LI",
        "monaco" | "монако" => "MC",
        "saudi arabia" | "saudi-arabien" | "саудовская аравия" => "SA",
        "qatar" | "katar" | "катар" => "QA",
        "kuwait" | "кувейт" => "KW",
        "bahrain" | "бахрейн" => "BH",
        "oman" | "оман" => "OM",
        "iraq" | "irak" | "ирак" => "IQ",
        "jordan" | "jordanien" | "иордания" => "JO",
        "lebanon" | "libanon" | "ливан" => "LB",
        "egypt" | "ägypten" | "египет" => "EG",
        "libya" | "libyen" | "ливия" => "LY",
        "morocco" | "marokko" | "марокко" => "MA",
        "tunisia" | "tunesien" | "тунис" => "TN",
        "algeria" | "algerien" | "алжир" => "DZ",
        "nigeria" | "нигерия" => "NG",
        "india" | "indien" | "индия" => "IN",
        "pakistan" | "пакистан" => "PK",
        "japan" | "япония" => "JP",
        "south korea" | "südkorea" | "южная корея" => "KR",
        "mongolia" | "mongolei" | "монголия" => "MN",
        "canada" | "kanada" | "канада" => "CA",
        "mexico" | "mexiko" | "мексика" => "MX",
        "brazil" | "brasilien" | "бразилия" => "BR",
        "argentina" | "argentinien" | "аргентина" => "AR",
        "australia" | "australien" | "австралия" => "AU",
        "великобритания" | "англия" | "england" => "GB",
        "германия" | "фрг" => "DE",
        "австрия" | "österreich" => "AT",
        "украина" | "україна" => "UA",
        "чехия" | "czech republic" => "CZ",
        _ => return None,
    })
}

impl LeadCountryKey {
    pub(super) fn of<D: StatsDeps>(deps: &D, raw: Option<&str>) -> Self {
        let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Unspecified;
        };
        let known = |code: &str| deps.is_country_code(code) || code == "XK";
        if value.chars().count() == 2 && known(value) {
            return Self::Code(value.to_ascii_uppercase());
        }
        if let Some(code) = deps.sanctions_country_code(value)
            && known(&code)
        {
            return Self::Code(code);
        }
        let lower = value.to_lowercase();
        if let Some(code) = lead_country_name_code(&lower) {
            return Self::Code(code.to_string());
        }
        Self::Text(lower)
    }
}

pub(super) struct LeadCountryTally {
    pub(super) groups: Vec<(LeadCountryKey, i64, String)>,
}

impl LeadCountryTally {
    pub(super) fn from_rows<D: StatsDeps>(
        deps: &D,
        rows: impl IntoIterator<Item = (Option<String>, i64)>,
    ) -> Self {
        let mut groups: Vec<(LeadCountryKey, i64, String)> = Vec::new();
        for (raw, count) in rows {
            let key = LeadCountryKey::of(deps, raw.as_deref());
            match groups.iter_mut().find(|(existing, _, _)| *existing == key) {
                Some((_, total, _)) => *total += count,
                None => groups.push((key, count, raw.unwrap_or_default().trim().to_string())),
            }
        }
        groups.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| {
                let rank = |key: &LeadCountryKey| match key {
                    LeadCountryKey::Code(code) => (0, code.clone()),
                    LeadCountryKey::Text(text) => (1, text.clone()),
                    LeadCountryKey::Unspecified => (2, String::new()),
                };
                rank(&a.0).cmp(&rank(&b.0))
            })
        });
        Self { groups }
    }

    pub(super) fn known_country_count(&self) -> i64 {
        self.groups
            .iter()
            .filter(|(key, _, _)| *key != LeadCountryKey::Unspecified)
            .count() as i64
    }

    pub(super) fn top(&self, limit: usize) -> Vec<Value> {
        self.groups
            .iter()
            .take(limit)
            .map(|(key, count, spelling)| match key {
                LeadCountryKey::Code(code) => {
                    json!({ "country": code, "label": Value::Null, "lead_count": count })
                }
                LeadCountryKey::Text(_) => {
                    json!({ "country": Value::Null, "label": spelling, "lead_count": count })
                }
                LeadCountryKey::Unspecified => {
                    json!({ "country": Value::Null, "label": Value::Null, "lead_count": count })
                }
            })
            .collect()
    }
}
