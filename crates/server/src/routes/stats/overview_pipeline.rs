use super::*;

pub(super) async fn overview(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ReportsView) {
        return e;
    }

    let (patients, leads, orders, appointments, cases, users) = tokio::join!(
        async {
            sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM patients WHERE is_active = true"#)
                .fetch_one(&state.db)
                .await
                .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status NOT IN ('archived', 'converted')"#)
                .fetch_one(&state.db)
                .await
                .unwrap_or(0)
        },
        async {
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM orders WHERE status = 'active' AND intake_state <> 'draft'",
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "c!" FROM appointments WHERE status IN ('planned', 'confirmed')"#
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM cases WHERE status != 'closed'"#)
                .fetch_one(&state.db)
                .await
                .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(r#"SELECT COUNT(*) AS "c!" FROM users WHERE is_active = true"#)
                .fetch_one(&state.db)
                .await
                .unwrap_or(0)
        },
    );

    Json(serde_json::json!({
        "patients": patients,
        "leads": leads,
        "orders": orders,
        "appointments": appointments,
        "cases": cases,
        "users": users,
    }))
    .into_response()
}

pub(super) async fn leads_stats(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(q): Query<PeriodQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Sales,
    ]) {
        return e;
    }

    let period = q.period.as_deref().unwrap_or("this_month");

    let (total_this, total_last, qualified_this, converted_this, total_all) = tokio::join!(
        async {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "c!" FROM leads WHERE created_at >= date_trunc('month', now())"#
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "c!" FROM leads WHERE created_at >= date_trunc('month', now()) - interval '1 month' AND created_at < date_trunc('month', now())"#
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status = 'qualified' AND updated_at >= date_trunc('month', now())"#
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status = 'converted' AND updated_at >= date_trunc('month', now())"#
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
        async {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "c!" FROM leads WHERE qualification_status NOT IN ('archived')"#
            )
            .fetch_one(&state.db)
            .await
            .unwrap_or(0)
        },
    );

    let growth_pct = if total_last > 0 {
        ((total_this - total_last) as f64 / total_last as f64 * 100.0).round() as i64
    } else {
        0
    };

    Json(serde_json::json!({
        "period": period,
        "total_this_month": total_this,
        "total_last_month": total_last,
        "growth_pct": growth_pct,
        "growth_abs": total_this - total_last,
        "qualified_this_month": qualified_this,
        "converted_this_month": converted_this,
        "total_all": total_all,
    }))
    .into_response()
}

pub(super) async fn leads_monthly(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Sales,
    ]) {
        return e;
    }

    match sqlx::query!(
        r#"SELECT
            to_char(date_trunc('month', created_at), 'YYYY-MM') AS "month!",
            COUNT(*)::int AS "count!: i32"
         FROM leads
         WHERE created_at >= now() - interval '12 months'
         GROUP BY 1
         ORDER BY 1"#
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                data.push(serde_json::json!({"month": r.month, "count": r.count}));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "leads monthly");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn leads_by_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsView) {
        return e;
    }

    match sqlx::query!(
        r#"SELECT qualification_status AS "status!", COUNT(*)::int AS "count!: i32"
         FROM leads
         GROUP BY qualification_status
         ORDER BY 2 DESC"#
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                data.push(serde_json::json!({"status": r.status, "count": r.count}));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "leads by status");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn orders_by_phase(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
    ]) {
        return e;
    }

    match sqlx::query_as::<_, (String, i64)>(
        "SELECT phase, COUNT(*)
         FROM orders WHERE status = 'active' AND intake_state <> 'draft'
         GROUP BY phase ORDER BY 2 DESC",
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                data.push(serde_json::json!({"phase": r.0, "count": r.1}));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "orders by phase");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn upcoming_appointments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::TeamleadInterpreter,
    ]) {
        return e;
    }

    let scope = crate::access::AppointmentScope::for_role(auth.role);
    let not_denied = match crate::routes::patients::patient_not_denied_sql(
        &state,
        &auth,
        "a.patient_id",
    )
    .await
    {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    let sql = format!(
        r#"SELECT a.id, a.title, a.date, a.time_start, a.appointment_type,
                  a.status, a.location,
                  p.first_name, p.last_name
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           WHERE a.date >= CURRENT_DATE AND a.status IN ('planned', 'confirmed')
             AND (
                $1::boolean
                OR ($2::boolean AND a.interpreter_id = $5)
                OR ($3::boolean AND a.owner_user_id = $5)
                OR ($4::boolean AND EXISTS (
                    SELECT 1
                    FROM patient_assignments scoped_assignment
                    WHERE scoped_assignment.patient_id = a.patient_id
                      AND scoped_assignment.user_id = $5
                      AND scoped_assignment.revoked_at IS NULL
                ))
                OR ($6::boolean AND (
                    a.interpreter_id IS NOT NULL
                    OR EXISTS (
                        SELECT 1 FROM interpreter_reports team_report
                        WHERE team_report.appointment_id = a.id
                    )
                    OR {awaits_first_interpreter}
                ))
             )
             AND {not_denied}
           ORDER BY a.date, a.time_start LIMIT 10"#,
        awaits_first_interpreter = crate::access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL,
    );

    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(scope.all)
        .bind(scope.as_interpreter)
        .bind(scope.as_owner)
        .bind(scope.via_patient_assignment)
        .bind(auth.user_id)
        .bind(scope.interpreter_team)
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let mut data: Vec<serde_json::Value> = Vec::with_capacity(rows.len());
            for r in rows {
                let appointment_type: String = r.try_get("appointment_type").unwrap_or_default();
                let blocked =
                    crate::routes::appointments::is_blocked_slot(&auth, &appointment_type);
                let first_name: String = r.try_get("first_name").unwrap_or_default();
                let last_name: String = r.try_get("last_name").unwrap_or_default();
                data.push(serde_json::json!({
                    "id": r.try_get::<uuid::Uuid, _>("id").ok(),
                    "title": if blocked {
                        "Blocked medical slot".to_string()
                    } else {
                        r.try_get::<String, _>("title").unwrap_or_default()
                    },
                    "date": r.try_get::<chrono::NaiveDate, _>("date").ok(),
                    "time_start": r
                        .try_get::<Option<chrono::NaiveTime>, _>("time_start")
                        .unwrap_or_default(),
                    "type": appointment_type,
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "location": if blocked {
                        None
                    } else {
                        r.try_get::<Option<String>, _>("location").unwrap_or_default()
                    },
                    "patient_name": format!("{} {}", first_name, last_name),
                }));
            }
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "upcoming appointments");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}
