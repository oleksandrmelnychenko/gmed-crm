use super::*;

#[derive(Deserialize)]
pub(super) struct AssignRequest {
    pub(super) user_id: Uuid,
}

#[derive(Deserialize)]
pub(super) struct ListQuery {
    pub(super) search: Option<String>,
    pub(super) active_only: Option<bool>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) lifecycle: Option<String>,
    pub(super) birthday: Option<String>,
    pub(super) open_requests: Option<bool>,
}

pub(super) fn money_json(value: rust_decimal::Decimal) -> String {
    crate::money::money_string(value)
}

pub(super) fn apply_staff_balance_summary(map: &mut Map<String, Value>, summary: Value) {
    use rust_decimal::Decimal;
    let amount = |key: &str| {
        summary[key]
            .as_str()
            .and_then(|value| value.trim().parse::<Decimal>().ok())
    };
    let third_party_net = amount("third_party_net_balance").unwrap_or_else(|| {
        amount("third_party_open_due")
            .unwrap_or(Decimal::ZERO)
            .max(Decimal::ZERO)
    });
    let (balance, side) = if summary["balance_side"] == "reconciliation_required" {
        let own_provisional = amount("patient_own_provisional_balance").unwrap_or_else(|| {
            amount("provisional_balance").unwrap_or(Decimal::ZERO) - third_party_net
        });
        (own_provisional, "reconciliation_required")
    } else if let Some(own) = amount("patient_own_balance").or_else(|| {
        let third_party_open = amount("third_party_open_due")
            .unwrap_or(Decimal::ZERO)
            .max(Decimal::ZERO);
        amount("closing_balance").map(|closing| closing - third_party_open)
    }) {
        let side = if own > Decimal::ZERO {
            "debit"
        } else if own < Decimal::ZERO {
            "credit"
        } else {
            "settled"
        };
        (own, side)
    } else {
        let own_provisional = amount("patient_own_provisional_balance").unwrap_or_else(|| {
            amount("provisional_balance").unwrap_or(Decimal::ZERO) - third_party_net
        });
        (own_provisional, "reconciliation_required")
    };
    if let Some(currency) = summary["currency"].as_str() {
        map.insert("account_balance_currency".to_string(), json!(currency));
    }
    map.insert(
        "account_balance".to_string(),
        json!(crate::money::round_cents(balance).normalize().to_string()),
    );
    map.insert("account_balance_side".to_string(), json!(side));
    map.insert("account_balance_summary".to_string(), summary);
}

pub(super) async fn list_patients(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListQuery>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsView)?;

    let active_only = query.active_only.unwrap_or(true);
    let search = query.search.unwrap_or_default();
    let search_pattern = format!("%{search}%");
    let provider_id = query.provider_id;
    let doctor_id = query.doctor_id;
    let include_financial_balance = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    let lifecycle = query
        .lifecycle
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(value) = lifecycle {
        match value {
            "prospective" | "active" | "inactive" | "deleted" => {}
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid lifecycle filter",
                ));
            }
        }
        match auth.role {
            Role::PatientManager | Role::Ceo => {}
            _ => {
                return Err(err(
                    StatusCode::FORBIDDEN,
                    "Insufficient permissions for lifecycle filter",
                ));
            }
        }
    }
    let birthday_today_filter = match query.birthday.as_deref().map(str::trim) {
        None | Some("") => false,
        Some("today") => true,
        Some(_) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid birthday filter",
            ));
        }
    };

    let requires_patient_assignment = access::requires_patient_assignment(auth.role);
    let active_assignments_fut = async {
        if requires_patient_assignment {
            access::load_active_patient_assignment_set(&state.db, auth.user_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, user_id = %auth.user_id, "Failed to load patient access scope");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate patient access",
                    )
                })
        } else {
            Ok(HashSet::new())
        }
    };
    let concierge_assignments_fut = async {
        if requires_patient_assignment && auth.role == Role::Concierge {
            access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, user_id = %auth.user_id, "Failed to load Concierge task patient scope");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate patient access",
                    )
                })
        } else {
            Ok(HashSet::new())
        }
    };
    let (policies, view_rule_scope, mut baseline_patient_id_set, concierge_patient_ids) = tokio::try_join!(
        Box::pin(load_patient_field_policies(&state, &auth)),
        Box::pin(load_patient_view_rule_scope(&state, &auth)),
        Box::pin(active_assignments_fut),
        Box::pin(concierge_assignments_fut),
    )?;
    baseline_patient_id_set.extend(concierge_patient_ids);
    let (search_fields_sql, search_phone_allowed) =
        patient_list_search_fields_sql(&policies, auth.role.has_full_access());
    let baseline_patient_ids = baseline_patient_id_set.iter().copied().collect::<Vec<_>>();
    let allowed_record_ids = view_rule_scope.allowed_record_ids().collect::<Vec<_>>();
    let record_rule_ids = view_rule_scope.record_rule_ids().collect::<Vec<_>>();
    let all_view_decision = view_rule_scope.all_decision();

    let include_portal_access = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    let birthday_sql = if !birthday_today_filter {
        String::new()
    } else if matches!(
        field_access(&policies, "birth_date", auth.role.has_full_access()),
        Some(FieldAccess::Visible)
    ) {
        format!(
            "AND {}",
            crate::services::patient_birthdays::active_birthday_condition("CURRENT_DATE")
        )
    } else {
        "AND false".to_string()
    };
    let list_sql = format!(
        r#"WITH patient_currencies AS (
               SELECT invoice.patient_id, UPPER(TRIM(invoice.currency)) AS currency
               FROM invoices invoice
               WHERE $6::boolean = true
                 AND invoice.status <> 'cancelled'
                 AND TRIM(COALESCE(invoice.currency, '')) <> ''
               UNION
               SELECT external.patient_id, UPPER(TRIM(external.currency)) AS currency
               FROM external_invoices external
               WHERE $6::boolean = true
                 AND external.patient_id IS NOT NULL
                 AND external.status <> 'cancelled'
                 AND TRIM(COALESCE(external.currency, '')) <> ''
               UNION
               SELECT adjustment.patient_id, UPPER(TRIM(adjustment.currency)) AS currency
               FROM patient_balance_adjustments adjustment
               WHERE $6::boolean = true
                 AND TRIM(COALESCE(adjustment.currency, '')) <> ''
               UNION
               SELECT settlement.patient_id, UPPER(TRIM(settlement.currency)) AS currency
               FROM order_termination_settlements settlement
               WHERE $6::boolean = true
                 AND settlement.status = 'open'
                 AND TRIM(COALESCE(settlement.currency, '')) <> ''
           ), primary_currency AS (
               SELECT DISTINCT ON (patient_id)
                      patient_id,
                      currency
               FROM patient_currencies
               ORDER BY patient_id, (currency <> 'EUR'), currency
           ), source_allocations AS (
               SELECT allocation.advance_invoice_id,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated
               FROM invoice_prepayment_allocations allocation
               GROUP BY allocation.advance_invoice_id
           ), invoice_positions AS (
               SELECT invoice.patient_id,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type <> 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                                  THEN GREATEST(
                                      invoice.total_gross
                                          - invoice.credited_amount
                                          - invoice.paid_amount
                                          - invoice.prepayment_applied_amount,
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS invoice_due,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type = 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                                  THEN GREATEST(
                                      LEAST(
                                          invoice.paid_amount,
                                          GREATEST(invoice.total_gross - invoice.credited_amount, 0)
                                      ) - COALESCE(source.allocated, 0),
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS available_prepayment,
                      COUNT(*) FILTER (
                          WHERE invoice.invoice_type <> 'advance'
                            AND invoice.status NOT IN ('draft', 'cancelled')
                      )::bigint AS released_invoice_count
               FROM invoices invoice
               JOIN primary_currency pc
                 ON pc.patient_id = invoice.patient_id
                AND UPPER(TRIM(invoice.currency)) = pc.currency
               LEFT JOIN source_allocations source
                 ON source.advance_invoice_id = invoice.id
               WHERE $6::boolean = true
               GROUP BY invoice.patient_id
           ), external_allocations AS (
               SELECT allocation.external_invoice_id,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN invoices target ON target.id = allocation.patient_invoice_id
               WHERE allocation.reversed_at IS NULL
                 AND target.status NOT IN ('draft', 'cancelled')
               GROUP BY allocation.external_invoice_id
           ), external_positions AS (
               -- Patient receivable per the view: a supplier invoice that a
               -- billed order service covers is GMED's cost, not a claim.
               SELECT external.patient_id,
                      COALESCE(SUM(GREATEST(
                          receivable.patient_receivable_gross - COALESCE(allocation.allocated, 0),
                          0
                      )), 0) AS external_receivable
               FROM external_invoices external
               JOIN primary_currency pc
                 ON pc.patient_id = external.patient_id
                AND UPPER(TRIM(external.currency)) = pc.currency
               JOIN external_invoice_receivable_balances receivable
                 ON receivable.external_invoice_id = external.id
               LEFT JOIN external_allocations allocation
                 ON allocation.external_invoice_id = external.id
               WHERE $6::boolean = true
                 AND external.status <> 'cancelled'
                 AND receivable.patient_receivable_gross > 0
               GROUP BY external.patient_id
           ), manual_positions AS (
               SELECT adjustment.patient_id,
                      COALESCE(SUM(
                          CASE
                              WHEN adjustment.direction = 'debit' THEN adjustment.amount
                              ELSE -adjustment.amount
                          END
                      ), 0) AS manual_balance
               FROM patient_balance_adjustments adjustment
               JOIN primary_currency pc
                 ON pc.patient_id = adjustment.patient_id
                AND UPPER(TRIM(adjustment.currency)) = pc.currency
               WHERE $6::boolean = true
               GROUP BY adjustment.patient_id
           ), financial_positions AS (
               SELECT scoped.patient_id,
                      scoped.currency AS account_balance_currency,
                      COALESCE(invoice.invoice_due, 0)
                          + COALESCE(external.external_receivable, 0)
                          + COALESCE(manual.manual_balance, 0)
                          - COALESCE(invoice.available_prepayment, 0) AS account_balance,
                      COALESCE(external.external_receivable, 0) > 0
                          AND COALESCE(invoice.released_invoice_count, 0) > 0
                          AS reconciliation_required
               FROM primary_currency scoped
               LEFT JOIN invoice_positions invoice ON invoice.patient_id = scoped.patient_id
               LEFT JOIN external_positions external ON external.patient_id = scoped.patient_id
               LEFT JOIN manual_positions manual ON manual.patient_id = scoped.patient_id
           )
           SELECT p.id, p.patient_id, p.title, p.first_name, p.last_name,
                   p.birth_date, p.gender, p.nationality, p.residence_country,
                   p.languages, p.functional_labels, p.phone_primary, p.email,
                   p.insurance_provider, p.insurance_type,
                   p.is_active, p.lifecycle_status, p.created_at,
                   COALESCE(financial.account_balance, 0)::text AS account_balance,
                   COALESCE(financial.account_balance_currency, 'EUR') AS account_balance_currency,
                   CASE
                       WHEN COALESCE(financial.reconciliation_required, false)
                           THEN 'reconciliation_required'
                       WHEN COALESCE(financial.account_balance, 0) > 0 THEN 'debit'
                       WHEN COALESCE(financial.account_balance, 0) < 0 THEN 'credit'
                       ELSE 'settled'
                   END AS account_balance_side,
                   financial.patient_id IS NOT NULL AS has_financial_position,
                   portal.id AS portal_user_id,
                   portal.email AS portal_email,
                   portal.is_active AS portal_active,
                   portal.password_reset_required AS portal_password_change_pending,
                   portal.last_login_at AS portal_last_login_at,
                   portal.login_emailed_at AS portal_login_emailed_at,
                   portal.access_requested_at AS portal_access_requested_at,
                   portal.login_email_delivery AS portal_login_email_delivery,
                   subscription.package_key AS subscription_package_key,
                   subscription.name AS subscription_name,
                   subscription.status AS subscription_status,
                   subscription.starts_on AS subscription_starts_on,
                   subscription.ends_on AS subscription_ends_on
           FROM patients p
           LEFT JOIN financial_positions financial ON financial.patient_id = p.id
           LEFT JOIN LATERAL ({login_sql}) portal ON true
           LEFT JOIN LATERAL (
               SELECT sp.package_key, sp.name, psp.status, psp.starts_on, psp.ends_on
               FROM patient_service_packages psp
               JOIN service_packages sp ON sp.id = psp.package_id
               WHERE psp.patient_id = p.id AND psp.status IN ('active', 'paused', 'draft')
               ORDER BY (psp.status = 'active') DESC, psp.assigned_at DESC
               LIMIT 1
           ) subscription ON true
           WHERE (
                ($5::text IS NOT NULL AND p.lifecycle_status = $5)
                OR (
                    $5::text IS NULL
                    AND p.lifecycle_status NOT IN ('prospective', 'deleted')
                    AND ($1::bool = false OR p.is_active = true)
                )
             )
             {birthday_sql}
             AND ($2::text = '%%'
                  -- Every word of the query, in any order ("Anna Muster",
                  -- "Muster Anna"; QA 2026-10-12, A2-05). Only columns
                  -- visible under `field_access_policies` are searched so
                  -- hidden/masked fields cannot be probed as an oracle.
                  OR search_tokens_match(concat_ws(' ', {search_fields_sql}), $12)
                  OR ($17::bool
                      AND length(regexp_replace($2, '\D', '', 'g')) >= 3
                      -- A phone-like query only (QA 2026-11-12, B S3-6).
                      AND $2 !~ '[[:alpha:]]'
                      AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($2, '\D', '', 'g') || '%'))
             AND (
                $3::uuid IS NULL
                OR (
                    NOT $13::bool
                    AND EXISTS (
                        SELECT 1
                        FROM appointments a
                        WHERE a.patient_id = p.id
                          AND a.provider_id = $3
                          AND (NOT $14::bool OR a.appointment_type <> 'medical')
                          AND (NOT $15::bool OR a.interpreter_id = $16 OR a.owner_user_id = $16)
                    )
                )
                OR (
                    NOT $15::bool
                    AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE o.patient_id = p.id
                          AND ol.provider_id = $3
                          AND (
                              NOT $14::bool
                              OR EXISTS (
                                  SELECT 1
                                  FROM providers pr
                                  WHERE pr.id = ol.provider_id
                                    AND pr.provider_type = 'non_medical'
                              )
                          )
                    )
                )
             )
             AND (
                $4::uuid IS NULL
                OR (
                    NOT $13::bool
                    AND EXISTS (
                        SELECT 1
                        FROM appointments a
                        WHERE a.patient_id = p.id
                          AND a.doctor_id = $4
                          AND (NOT $14::bool OR a.appointment_type <> 'medical')
                          AND (NOT $15::bool OR a.interpreter_id = $16 OR a.owner_user_id = $16)
                    )
                )
                OR (
                    NOT $15::bool
                    AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE o.patient_id = p.id
                          AND ol.doctor_id = $4
                          AND (
                              NOT $14::bool
                              OR EXISTS (
                                  SELECT 1
                                  FROM providers pr
                                  WHERE pr.id = ol.provider_id
                                    AND pr.provider_type = 'non_medical'
                              )
                          )
                    )
                )
             )
             AND (
                p.id = ANY($9::uuid[])
                OR (
                    NOT (p.id = ANY($10::uuid[]))
                    AND (
                        $11::boolean = true
                        OR (
                            $11::boolean IS NULL
                            AND ($7::boolean = false OR p.id = ANY($8::uuid[]))
                        )
                    )
                )
             )
             -- «Запросы пациентов» in the header: only patients with an open
             -- portal request (owner 2026-12-10).
             AND (NOT $18::bool OR EXISTS (
                SELECT 1 FROM ({open_requests_sql}) open_request
                WHERE open_request.patient_id = p.id))
           ORDER BY p.created_at DESC
           LIMIT 100"#,
        open_requests_sql = crate::routes::portal_requests::OPEN_PATIENT_PORTAL_REQUESTS_SQL,
        login_sql = crate::routes::patient_portal_access::PATIENT_PORTAL_LOGIN_SQL,
        search_fields_sql = search_fields_sql,
        birthday_sql = birthday_sql,
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&list_sql))
        .bind(active_only)
        .bind(search_pattern)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(lifecycle)
        .bind(include_financial_balance)
        .bind(requires_patient_assignment)
        .bind(&baseline_patient_ids)
        .bind(&allowed_record_ids)
        .bind(&record_rule_ids)
        .bind(all_view_decision)
        .bind(search.trim())
        .bind(auth.role == Role::Billing)
        .bind(auth.role == Role::Concierge)
        .bind(auth.role == Role::Interpreter)
        .bind(auth.user_id)
        .bind(search_phone_allowed)
        .bind(query.open_requests.unwrap_or(false))
        .fetch_all(&state.db)
        .await;

    match rows {
        Ok(rows) => {
            let mut patients = Vec::with_capacity(rows.len());
            let mut patient_ids = Vec::with_capacity(rows.len());
            let mut with_ledger: Vec<(usize, Uuid, Option<String>)> = Vec::new();
            for r in rows {
                let patient_id: Uuid = r.try_get("id").map_err(|_| {
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to decode patient",
                    )
                })?;

                let baseline_allows =
                    !requires_patient_assignment || baseline_patient_id_set.contains(&patient_id);
                if !view_rule_scope
                    .decision(patient_id)
                    .unwrap_or(baseline_allows)
                {
                    continue;
                }

                let row_currency = r
                    .try_get::<Option<String>, _>("account_balance_currency")
                    .ok()
                    .flatten()
                    .filter(|value| !value.trim().is_empty());

                let mut summary = build_patient_summary_json(
                    &auth,
                    &policies,
                    PatientSummaryInput {
                        id: patient_id,
                        patient_id: r.try_get("patient_id").unwrap_or_default(),
                        title: r.try_get("title").unwrap_or_default(),
                        first_name: r.try_get("first_name").unwrap_or_default(),
                        last_name: r.try_get("last_name").unwrap_or_default(),
                        birth_date: r.try_get("birth_date").map_err(|_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        })?,
                        gender: r.try_get("gender").unwrap_or_default(),
                        nationality: r.try_get("nationality").unwrap_or_default(),
                        residence_country: r.try_get("residence_country").unwrap_or_default(),
                        languages: r.try_get("languages").unwrap_or_default(),
                        functional_labels: r.try_get("functional_labels").unwrap_or_default(),
                        phone_primary: r.try_get("phone_primary").unwrap_or_default(),
                        email: r.try_get("email").unwrap_or_default(),
                        insurance_provider: r.try_get("insurance_provider").unwrap_or_default(),
                        insurance_type: r.try_get("insurance_type").unwrap_or_default(),
                        is_active: r.try_get("is_active").unwrap_or(true),
                        lifecycle_status: r
                            .try_get("lifecycle_status")
                            .unwrap_or_else(|_| "active".to_string()),
                        account_balance: include_financial_balance.then(|| {
                            r.try_get("account_balance")
                                .unwrap_or_else(|_| "0".to_string())
                        }),
                        account_balance_currency: include_financial_balance
                            .then(|| row_currency.clone().unwrap_or_else(|| "EUR".to_string())),
                        account_balance_side: include_financial_balance.then(|| {
                            r.try_get("account_balance_side")
                                .unwrap_or_else(|_| "settled".to_string())
                        }),
                        created_at: r.try_get("created_at").map_err(|_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        })?,
                    },
                );
                if include_portal_access && let Value::Object(map) = &mut summary {
                    map.insert(
                        "portal_account".to_string(),
                        patient_portal_account_summary(&r),
                    );
                    map.insert("subscription".to_string(), patient_subscription_summary(&r));
                }
                if include_financial_balance
                    && r.try_get::<bool, _>("has_financial_position")
                        .unwrap_or(false)
                {
                    with_ledger.push((patients.len(), patient_id, row_currency));
                }
                patient_ids.push(patient_id);
                patients.push(summary);
            }

            const BALANCE_SUMMARY_CONCURRENCY: usize = 8;
            let balances_fut = async {
                let mut summaries = Vec::with_capacity(with_ledger.len());
                let mut pending = with_ledger.into_iter();
                let mut tasks = tokio::task::JoinSet::new();
                let spawn_next =
                    |tasks: &mut tokio::task::JoinSet<(usize, Result<Value, sqlx::Error>)>,
                     (index, patient_id, currency): (usize, Uuid, Option<String>),
                     state: AppState| {
                        tasks.spawn(async move {
                            (
                                index,
                                crate::routes::patient_financials::staff_balance_summary(
                                    &state, patient_id, currency,
                                )
                                .await,
                            )
                        });
                    };
                for _ in 0..BALANCE_SUMMARY_CONCURRENCY {
                    if let Some(item) = pending.next() {
                        spawn_next(&mut tasks, item, state.clone());
                    } else {
                        break;
                    }
                }
                while let Some(joined) = tasks.join_next().await {
                    match joined {
                        Ok((index, Ok(summary))) => {
                            summaries.push((index, summary));
                            if let Some(next_item) = pending.next() {
                                spawn_next(&mut tasks, next_item, state.clone());
                            }
                        }
                        Ok((_, Err(error))) => {
                            tasks.abort_all();
                            tracing::error!(%error, "load the patient balance for the list");
                            return Err(err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to list patients",
                            ));
                        }
                        Err(error) => {
                            tasks.abort_all();
                            tracing::error!(%error, "patient balance task");
                            return Err(err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to list patients",
                            ));
                        }
                    }
                }
                Ok(summaries)
            };

            let open_requests_fut = async {
                if include_portal_access {
                    crate::routes::portal_requests::load_open_patient_requests(
                        &state.db,
                        &patient_ids,
                    )
                    .await
                    .map_err(|error| {
                        tracing::error!(%error, "load open portal requests for the list");
                        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list patients")
                    })
                } else {
                    Ok(std::collections::HashMap::new())
                }
            };

            let (summaries, mut open_requests) =
                tokio::try_join!(Box::pin(balances_fut), Box::pin(open_requests_fut),)?;

            for (index, summary) in summaries {
                if let Some(Value::Object(map)) = patients.get_mut(index) {
                    apply_staff_balance_summary(map, summary);
                }
            }
            if include_portal_access {
                for (patient, id) in patients.iter_mut().zip(patient_ids) {
                    if let Value::Object(map) = patient {
                        map.insert(
                            "open_portal_requests".to_string(),
                            Value::Array(open_requests.remove(&id).unwrap_or_default()),
                        );
                    }
                }
            }
            Ok(Json(patients))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to list patients");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list patients",
            ))
        }
    }
}

pub(super) async fn get_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsView)?;

    match sqlx::query(
        r#"SELECT id, patient_id, title, first_name, last_name,
                  birth_date, gender, nationality, citizenships, residence_country,
                  languages, functional_labels, phone_primary, phone_secondary, email,
                  address_supplement, address_street, address_city, address_zip, address_country,
                  insurance_provider, insurance_number, insurance_type,
                  emergency_contact_name, emergency_contact_phone, emergency_contact_relation,
                  passport_number, passport_expiry,
                  id_document_type, id_issuing_authority, id_issuing_country, id_issued_on,
                  intake_profile, source_lead_id, lead_snapshot,
                  legal_status, clinical_warnings, notes, is_active, lifecycle_status,
                  created_at, updated_at
           FROM patients WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(r)) => {
            let patient_id = r.try_get::<Uuid, _>("id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode patient",
                )
            })?;
            if !has_patient_access(&state, &auth, patient_id).await? {
                return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
            }

            let (policies, contacts) = tokio::try_join!(
                Box::pin(load_patient_field_policies(&state, &auth)),
                Box::pin(load_patient_contacts(&state, patient_id)),
            )?;
            let stored_legal_status = r.try_get::<Value, _>("legal_status").unwrap_or(Value::Null);
            let mut patient_json = build_patient_detail_json(
                &auth,
                &policies,
                PatientDetailInput {
                    id: patient_id,
                    patient_id: r.try_get("patient_id").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    title: r.try_get("title").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    first_name: r.try_get("first_name").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    last_name: r.try_get("last_name").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    birth_date: r.try_get("birth_date").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    gender: r.try_get("gender").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    nationality: r.try_get("nationality").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    residence_country: r.try_get("residence_country").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    languages: r.try_get("languages").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    functional_labels: r.try_get("functional_labels").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    phone_primary: r.try_get("phone_primary").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    phone_secondary: r.try_get("phone_secondary").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    email: r.try_get("email").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    contacts,
                    address_supplement: r.try_get("address_supplement").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_street: r.try_get("address_street").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_city: r.try_get("address_city").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_zip: r.try_get("address_zip").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_country: r.try_get("address_country").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    insurance_provider: r.try_get("insurance_provider").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    insurance_number: r.try_get("insurance_number").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    insurance_type: r.try_get("insurance_type").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    emergency_contact_name: r.try_get("emergency_contact_name").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    emergency_contact_phone: r.try_get("emergency_contact_phone").map_err(
                        |_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        },
                    )?,
                    emergency_contact_relation: r.try_get("emergency_contact_relation").map_err(
                        |_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        },
                    )?,
                    passport_number: r.try_get("passport_number").unwrap_or_default(),
                    passport_expiry: r.try_get("passport_expiry").unwrap_or_default(),
                    id_document_type: r.try_get("id_document_type").unwrap_or_default(),
                    id_issuing_authority: r.try_get("id_issuing_authority").unwrap_or_default(),
                    id_issuing_country: r.try_get("id_issuing_country").unwrap_or_default(),
                    id_issued_on: r.try_get("id_issued_on").unwrap_or_default(),
                    intake_profile: r.try_get("intake_profile").unwrap_or_else(|_| json!({})),
                    source_lead_id: r.try_get("source_lead_id").unwrap_or_default(),
                    lead_snapshot: r.try_get("lead_snapshot").unwrap_or_else(|_| json!({})),
                    legal_status: r.try_get("legal_status").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    clinical_warnings: r.try_get("clinical_warnings").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    notes: r.try_get("notes").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    is_active: r.try_get("is_active").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    lifecycle_status: r
                        .try_get("lifecycle_status")
                        .unwrap_or_else(|_| "active".to_string()),
                    created_at: r.try_get("created_at").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    updated_at: r.try_get("updated_at").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                },
            );
            if matches!(
                field_access(&policies, "nationality", auth.role.has_full_access()),
                Some(FieldAccess::Visible | FieldAccess::Masked)
            ) && let Some(map) = patient_json.as_object_mut()
            {
                map.insert(
                    "citizenships".to_string(),
                    json!(
                        r.try_get::<Vec<String>, _>("citizenships")
                            .unwrap_or_default()
                    ),
                );
            }
            if patient_json.get("legal_status").is_some() {
                let derived_fut = Box::pin(async {
                    crate::routes::contracts::effective_patient_contract_status(
                        &state.db, patient_id,
                    )
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "Failed to load patient contract status");
                        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get patient")
                    })
                });
                let evidence_fut = Box::pin(load_legal_status_evidence(
                    &state,
                    patient_id,
                    &stored_legal_status,
                ));
                let (derived, evidence) = tokio::try_join!(derived_fut, evidence_fut)?;
                if let Some(status) = derived
                    && let Some(legal_status) = patient_json.get_mut("legal_status")
                {
                    if !legal_status.is_object() {
                        *legal_status = json!({});
                    }
                    if let Some(fields) = legal_status.as_object_mut() {
                        fields.insert("contract_status".to_string(), json!(status));
                        fields.insert("contract_status_from_contracts".to_string(), json!(true));
                    }
                }
                if let Some(map) = patient_json.as_object_mut() {
                    map.insert("legal_status_evidence".to_string(), evidence);
                }
            }
            state.audit_sender.try_send(audit::domain_event(
                "view_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_uuid),
                json!({
                    "role": auth.role,
                    "visible_fields": collect_visible_fields(&patient_json),
                }),
            ));

            Ok(Json(patient_json))
        }
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Patient not found")),
        Err(e) => {
            tracing::error!(error = %e, "Failed to get patient");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to get patient",
            ))
        }
    }
}
