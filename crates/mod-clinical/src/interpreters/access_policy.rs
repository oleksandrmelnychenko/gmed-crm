use super::*;

pub(super) fn interpreter_profile_role_allowed(
    role: Role,
    actor_id: Uuid,
    interpreter_id: Uuid,
    write: bool,
) -> bool {
    if write {
        matches!(
            role,
            Role::Ceo | Role::PatientManager | Role::TeamleadInterpreter
        )
    } else {
        matches!(
            role,
            Role::Ceo
                | Role::CeoAssistant
                | Role::PatientManager
                | Role::TeamleadInterpreter
                | Role::Interpreter
        ) && (role != Role::Interpreter || actor_id == interpreter_id)
    }
}

pub(super) async fn ensure_interpreter_profile_access(
    state: &AppState,
    auth: &AuthUser,
    interpreter_id: Uuid,
    write: bool,
) -> Result<InterpreterProfileKind, axum::response::Response> {
    if !interpreter_profile_role_allowed(auth.role, auth.user_id, interpreter_id, write) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let user_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
                SELECT 1
                FROM users
                WHERE id = $1
                  AND role IN ('interpreter', 'teamlead_interpreter')
           )"#,
    )
    .bind(interpreter_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "validate interpreter profile access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate interpreter",
        )
    })?;

    if user_exists {
        return Ok(InterpreterProfileKind::User);
    }

    let standalone_exists = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
                SELECT 1
                FROM interpreter_standalone_profiles
                WHERE id = $1
           )"#,
    )
    .bind(interpreter_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, interpreter_id = %interpreter_id, "validate standalone staff profile access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate interpreter",
        )
    })?;

    if standalone_exists {
        if auth.role == Role::Interpreter {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
        return Ok(InterpreterProfileKind::Standalone);
    }

    Err(err(StatusCode::NOT_FOUND, "Interpreter not found"))
}

const FINANCE_PROFILE_FIELDS: [&str; 6] = [
    "hourlyRate",
    "salaryClass",
    "bankDetails",
    "taxNumber",
    "ustIdnr",
    "billingStatus",
];

pub(super) fn can_manage_interpreter_pay_data(auth: &AuthUser) -> bool {
    auth.role == Role::Ceo || auth.can(Capability::InterpretersManage)
}

fn normalized_finance_value(value: Option<&Value>, field: &str) -> Option<String> {
    let text = match value? {
        Value::Null => return None,
        Value::String(raw) => raw.trim().to_string(),
        other => other.to_string(),
    };
    if text.is_empty() {
        return None;
    }
    if field == "hourlyRate"
        && let Ok(amount) = Decimal::from_str(&text)
    {
        return Some(amount.normalize().to_string());
    }
    Some(text)
}

pub(super) fn changed_finance_fields(before: &Value, after: &Value) -> Vec<String> {
    let mut fields: Vec<String> = FINANCE_PROFILE_FIELDS
        .iter()
        .map(|field| (*field).to_string())
        .collect();
    for profile in [before, after] {
        if let Some(finance) = profile.get("finance").and_then(Value::as_object) {
            for key in finance.keys() {
                if !fields.contains(key) {
                    fields.push(key.clone());
                }
            }
        }
    }
    let nested = |profile: &Value, field: &str| {
        normalized_finance_value(
            profile
                .get("finance")
                .and_then(|finance| finance.get(field)),
            field,
        )
    };
    fields
        .into_iter()
        .filter(|field| {
            let field = field.as_str();
            let top_level_changed = FINANCE_PROFILE_FIELDS.contains(&field)
                && normalized_finance_value(before.get(field), field)
                    != normalized_finance_value(after.get(field), field);
            top_level_changed || nested(before, field) != nested(after, field)
        })
        .collect()
}

#[allow(clippy::result_large_err)]
pub(super) fn ensure_finance_change_allowed(
    auth: &AuthUser,
    interpreter_id: Option<Uuid>,
    changed_fields: &[String],
) -> Result<(), axum::response::Response> {
    if changed_fields.is_empty() {
        return Ok(());
    }
    if !can_manage_interpreter_pay_data(auth) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Only the interpreter team lead or the CEO can change pay data",
        ));
    }
    if interpreter_id == Some(auth.user_id) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Pay data of your own profile is changed by another manager",
        ));
    }
    Ok(())
}

pub(super) async fn ensure_patient_scope<D: InterpretersDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(());
    }

    if auth.role != Role::TeamleadInterpreter {
        let assigned = access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_id, "validate patient scope");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate access",
                )
            })?;
        if !assigned {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    if deps
        .patient_denied_by_explicit_rule(state, auth, patient_id, false)
        .await?
    {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}
