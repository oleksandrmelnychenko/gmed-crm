//! Work pipeline of an order: medical record → providers and doctors →
//! appointments → execution → closure. Every stage state is derived from
//! system facts (case, services, appointments, invoices), never typed in.

use crate::{auth::middleware::AuthUser, state::AppState};
use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/orders/{order_id}/pipeline", get(get_order_pipeline))
}

/// Clinical facts stay with the roles that may open the case itself.
fn can_view_order_medical(role: Role) -> bool {
    // The CEO Assistant reads everything, medical included (read-only).
    matches!(role, Role::Ceo | Role::CeoAssistant | Role::PatientManager)
}

/// Same title as the blocked slot of the appointment list
/// (`routes/appointments.rs`, `frontend/src/lib/blocked-appointment.ts`).
const BLOCKED_MEDICAL_SLOT_TITLE: &str = "Blocked medical slot";

/// A medical visit of the order is shown as a blocked slot to a role without
/// the clinical view (Billing): no title, place, doctor or interpreter.
fn appointment_is_blocked(medical_visible: bool, appointment_type: &str) -> bool {
    !medical_visible && appointment_type == "medical"
}

/// The care team names doctors, their titles and specialties: a role without
/// the clinical view sees only the non-medical providers of the order (the
/// concierge rule for providers, `routes/providers.rs`).
fn care_team_row_visible(medical_visible: bool, provider_type: &str) -> bool {
    medical_visible || provider_type == "non_medical"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum StageState {
    NotRequired,
    Pending,
    Active,
    Done,
}

#[derive(Debug, Default, Clone)]
struct PipelineFacts {
    medical_required: bool,
    case_linked: bool,
    anamnesis_recorded: bool,
    treatment_plan_finalized: bool,
    providers: i64,
    doctors: i64,
    appointments_open: i64,
    appointments_confirmed: i64,
    appointments_completed: i64,
    services_total: i64,
    services_planned: i64,
    /// Services without a delivery timestamp. Invoicing a service no longer
    /// implies it was delivered, so execution is judged on delivered_at.
    services_undelivered: i64,
    services_uninvoiced: i64,
    invoices_open: i64,
    order_completed: bool,
}

#[derive(Debug, Serialize)]
struct Stage {
    key: &'static str,
    state: StageState,
    /// Machine-readable reasons the stage is not done yet.
    missing: Vec<&'static str>,
}

fn stage(key: &'static str, started: bool, missing: Vec<&'static str>) -> Stage {
    let state = match (missing.is_empty(), started) {
        (true, _) => StageState::Done,
        (false, true) => StageState::Active,
        (false, false) => StageState::Pending,
    };
    Stage {
        key,
        state,
        missing,
    }
}

fn derive_stages(facts: &PipelineFacts) -> Vec<Stage> {
    let medical = if facts.medical_required {
        let mut missing = Vec::new();
        if !facts.case_linked {
            missing.push("case_not_linked");
        }
        if !facts.anamnesis_recorded {
            missing.push("anamnesis_missing");
        }
        if !facts.treatment_plan_finalized {
            missing.push("treatment_plan_not_finalized");
        }
        stage(
            "medical",
            facts.case_linked || facts.anamnesis_recorded,
            missing,
        )
    } else {
        Stage {
            key: "medical",
            state: StageState::NotRequired,
            missing: Vec::new(),
        }
    };

    let mut care_team_missing = Vec::new();
    if facts.providers == 0 {
        care_team_missing.push("provider_missing");
    }
    if facts.medical_required && facts.doctors == 0 {
        care_team_missing.push("doctor_missing");
    }
    let care_team = stage(
        "care_team",
        facts.providers > 0 || facts.doctors > 0,
        care_team_missing,
    );

    let appointments_total =
        facts.appointments_open + facts.appointments_confirmed + facts.appointments_completed;
    let mut appointment_missing = Vec::new();
    if appointments_total == 0 {
        appointment_missing.push("appointment_missing");
    } else if facts.appointments_open > 0 {
        appointment_missing.push("appointment_unconfirmed");
    }
    let appointments = stage("appointments", appointments_total > 0, appointment_missing);

    let mut execution_missing = Vec::new();
    if appointments_total == 0 && facts.services_total == 0 {
        execution_missing.push("nothing_to_execute");
    }
    if facts.appointments_open + facts.appointments_confirmed > 0 {
        execution_missing.push("appointment_not_completed");
    }
    if facts.services_undelivered > 0 {
        execution_missing.push("service_not_delivered");
    }
    let execution = stage(
        "execution",
        facts.appointments_completed > 0 || facts.services_total > facts.services_undelivered,
        execution_missing,
    );

    let mut closure_missing = Vec::new();
    // Operational closure is decoupled from patient billing (late outlays and
    // consolidated invoices may follow months after completion). Once the order
    // is operationally completed, the closure stage is done.
    if !facts.order_completed {
        if facts.services_uninvoiced > 0 {
            closure_missing.push("service_not_invoiced");
        }
        if facts.invoices_open > 0 {
            closure_missing.push("invoice_unpaid");
        }
        closure_missing.push("order_not_completed");
    }
    let closure = stage(
        "closure",
        facts.order_completed
            || (facts.services_total > 0 && facts.services_uninvoiced < facts.services_total),
        closure_missing,
    );

    vec![medical, care_team, appointments, execution, closure]
}

fn fail(error: sqlx::Error, order_id: Uuid, step: &'static str) -> axum::response::Response {
    tracing::error!(error = %error, order_id = %order_id, step, "load order pipeline");
    super::err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to load order pipeline",
    )
}

async fn get_order_pipeline(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    // The pipeline summarises the clinical and commercial state of the order:
    // it belongs to the full order view, not to the patient link alone.
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    if let Err(response) = super::require_full_order_read(&auth) {
        return response;
    }
    if let Err(response) =
        super::ensure_order_access(&state, &auth, order_id, "Order not found").await
    {
        return response;
    }

    let order = match sqlx::query(
        r#"SELECT o.phase, o.status, o.patient_id, o.case_id,
                  c.case_id AS case_code, c.status AS case_status,
                  (NULLIF(btrim(COALESCE(n.anamnese_aktuelle, '')), '') IS NOT NULL
                   OR NULLIF(btrim(COALESCE(c.hauptanfragegrund, '')), '') IS NOT NULL)
                      AS anamnesis_recorded,
                  COALESCE(p.medical_required, true) AS medical_required,
                  COALESCE(p.treatment_plan_status, 'draft') AS treatment_plan_status,
                  -- Clinical data lives on the patient since the case tables were retired.
                  (SELECT COUNT(*) FROM patient_diagnoses d WHERE d.patient_id = o.patient_id) AS conditions,
                  (SELECT COUNT(*) FROM patient_clinical_warnings w
                    WHERE w.patient_id = o.patient_id AND w.kind = 'allergie') AS allergies,
                  (SELECT COUNT(*) FROM patient_medications m WHERE m.patient_id = o.patient_id) AS medications,
                  (SELECT COUNT(*) FROM patient_procedures pr WHERE pr.patient_id = o.patient_id) AS operations
           FROM orders o
           LEFT JOIN cases c ON c.id = o.case_id
           LEFT JOIN patient_clinical_narrative n ON n.patient_id = o.patient_id
           LEFT JOIN order_planning_preparation p ON p.order_id = o.id
           WHERE o.id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return super::err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => return fail(e, order_id, "order"),
    };

    let medical_visible = can_view_order_medical(auth.role);

    let work_types = if medical_visible {
        match sqlx::query(
            r#"WITH requested_rows AS (
                   SELECT requested.id,
                          requested.work_type_id,
                          requested.status,
                          requested.requested_at AS sort_at,
                          0 AS ord
                   FROM patient_requested_work_types requested
                   WHERE requested.order_id = $1
               ),
               intake_rows AS (
                   SELECT parsed.wt_id AS id,
                          parsed.wt_id AS work_type_id,
                          'requested'::text AS status,
                          intake.updated_at AS sort_at,
                          elem.ord::int AS ord
                   FROM order_intakes intake
                   CROSS JOIN LATERAL jsonb_array_elements_text(
                       CASE WHEN jsonb_typeof(intake.data -> 'selected_work_type_ids') = 'array'
                            THEN intake.data -> 'selected_work_type_ids'
                            ELSE '[]'::jsonb END
                   ) WITH ORDINALITY AS elem(raw_id, ord)
                   CROSS JOIN LATERAL (
                       SELECT CASE
                           WHEN elem.raw_id ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                           THEN elem.raw_id::uuid
                           ELSE NULL
                       END AS wt_id
                   ) parsed
                   WHERE intake.order_id = $1
                     AND parsed.wt_id IS NOT NULL
                     AND NOT EXISTS (SELECT 1 FROM requested_rows)
               ),
               combined AS (
                   SELECT * FROM requested_rows
                   UNION ALL
                   SELECT * FROM intake_rows
               )
               SELECT combined.id,
                      combined.status,
                      work_type.name_de,
                      work_type.name_ru,
                      work_type.duration_hours::INT AS duration_hours,
                      specialization.code AS specialization_code,
                      COALESCE(specialization.name_de, specialization.name_en) AS specialization_de,
                      COALESCE(specialization.name_ru, specialization.name_en) AS specialization_ru
               FROM combined
               JOIN medical_specialization_work_types work_type ON work_type.id = combined.work_type_id
               JOIN medical_specializations specialization
                 ON specialization.id = work_type.specialization_id
               ORDER BY combined.sort_at, combined.ord, combined.id"#,
        )
        .bind(order_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(e) => return fail(e, order_id, "work types"),
        }
    } else {
        Vec::new()
    };

    let estimate_services = if medical_visible {
        match sqlx::query(
            r#"SELECT service.id,
                      service.description,
                      service.quantity::float8 AS quantity,
                      service.status,
                      service.provider_id,
                      provider.name AS provider_name,
                      service.doctor_id,
                      doctor.name AS doctor_name,
                      doctor.fachbereich AS doctor_specialty,
                      service.source_medical_appointment_id
               FROM order_leistungen service
               JOIN providers provider ON provider.id = service.provider_id
               LEFT JOIN provider_doctors doctor ON doctor.id = service.doctor_id
               WHERE service.order_id = $1
                 AND service.status <> 'cancelled'
                 AND service.source_interpreter_report_id IS NULL
                 AND provider.provider_type = 'medical'
               ORDER BY service.created_at, service.id"#,
        )
        .bind(order_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(e) => return fail(e, order_id, "estimate services"),
        }
    } else {
        Vec::new()
    };

    // A provider or doctor belongs to the order once a service line, a
    // service-group participant or an appointment names them.
    let care_team = match sqlx::query(
        r#"WITH links AS (
               SELECT service.provider_id, service.doctor_id, 1 AS services, 0 AS appointments
               FROM order_leistungen service
               WHERE service.order_id = $1 AND service.provider_id IS NOT NULL
                 AND service.status <> 'cancelled'
               UNION ALL
               SELECT participant.provider_id, participant.doctor_id, 0, 0
               FROM order_service_group_participants participant
               JOIN order_service_groups service_group
                 ON service_group.id = participant.service_group_id
               WHERE service_group.order_id = $1
                 AND participant.is_active
                 AND service_group.status <> 'cancelled'
               UNION ALL
               SELECT appointment.provider_id, appointment.doctor_id, 0, 1
               FROM appointments appointment
               WHERE appointment.order_id = $1
                 AND appointment.provider_id IS NOT NULL
                 AND appointment.status <> 'cancelled'
               UNION ALL
               SELECT participant.provider_id, participant.doctor_id, 0, 0
               FROM appointment_doctor_participants participant
               JOIN appointments appointment ON appointment.id = participant.appointment_id
               WHERE appointment.order_id = $1 AND appointment.status <> 'cancelled'
           )
           SELECT links.provider_id, provider.name AS provider_name, provider.provider_type,
                  links.doctor_id, doctor.name AS doctor_name, doctor.title AS doctor_title,
                  doctor.fachbereich AS doctor_specialty,
                  SUM(links.services)::BIGINT AS services,
                  SUM(links.appointments)::BIGINT AS appointments
           FROM links
           JOIN providers provider ON provider.id = links.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = links.doctor_id
           GROUP BY links.provider_id, provider.name, provider.provider_type,
                    links.doctor_id, doctor.name, doctor.title, doctor.fachbereich
           ORDER BY provider.name, doctor.name NULLS FIRST"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => return fail(e, order_id, "care team"),
    };

    let appointments = match sqlx::query(
        r#"SELECT appointment.id, appointment.title, appointment.appointment_type,
                  appointment.date, appointment.end_date, appointment.time_start, appointment.time_end,
                  appointment.status, appointment.location, appointment.interpreter_response,
                  appointment.interpreter_response_comment,
                  appointment.provider_id, appointment.doctor_id,
                  appointment.portal_released_at,
                  -- Owner decision 2026-11-02 (question 5): a doctor outside
                  -- the signed quote may be planned, with a warning. Once the
                  -- order has an accepted quote, a medical visit is outside it
                  -- when no quote line names its provider and its doctor (a
                  -- line without a doctor covers every doctor of the provider).
                  (appointment.appointment_type = 'medical'
                   AND appointment.provider_id IS NOT NULL
                   AND EXISTS (SELECT 1 FROM quotes signed
                               WHERE signed.order_id = appointment.order_id
                                 AND signed.status = 'accepted')
                   -- The visit has its order line already (added to the
                   -- estimate or billed on completion, QA3 C S2-4).
                   AND NOT EXISTS (
                       SELECT 1 FROM order_leistungen linked
                       WHERE linked.source_medical_appointment_id = appointment.id
                         AND linked.status <> 'cancelled'
                   )
                   AND NOT EXISTS (
                       SELECT 1
                       FROM quotes signed
                       CROSS JOIN LATERAL jsonb_array_elements(
                           CASE WHEN jsonb_typeof(signed.line_items) = 'array'
                                THEN signed.line_items ELSE '[]'::jsonb END
                       ) AS line(item)
                       WHERE signed.order_id = appointment.order_id
                         AND signed.status = 'accepted'
                         AND line.item ->> 'provider_id' = appointment.provider_id::text
                         AND (line.item ->> 'doctor_id' IS NULL
                              OR appointment.doctor_id IS NULL
                              OR line.item ->> 'doctor_id' = appointment.doctor_id::text)
                   )) AS outside_signed_quote,
                  appointment.interpreter_id, appointment.interpreter_needed,
                  provider.name AS provider_name,
                  doctor.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(doctor.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  interpreter.name AS interpreter_name,
                  report.hours::float8 AS report_hours, report.approval_status AS report_status
           FROM appointments appointment
           LEFT JOIN providers provider ON provider.id = appointment.provider_id
           LEFT JOIN provider_doctors doctor ON doctor.id = appointment.doctor_id
           LEFT JOIN LATERAL (
               SELECT jsonb_agg(
                          jsonb_build_object(
                              'provider_id', adp.provider_id,
                              'provider_name', adp_provider.name,
                              'doctor_id', adp.doctor_id,
                              'doctor_name', adp_doctor.name
                          )
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                      ) AS additional_doctors,
                      string_agg(
                          adp_doctor.name,
                          ', '
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                      ) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = appointment.id
                 AND adp.doctor_id IS DISTINCT FROM appointment.doctor_id
           ) extra_doctors ON TRUE
           LEFT JOIN users interpreter ON interpreter.id = appointment.interpreter_id
           -- The interpreter's hours for «После приёмов» (plan stage 7): the
           -- latest report, a rejected one only when nothing else is there.
           LEFT JOIN LATERAL (
               SELECT r.hours, r.approval_status
               FROM interpreter_reports r
               WHERE r.appointment_id = appointment.id
               ORDER BY (r.approval_status = 'rejected'), r.created_at DESC
               LIMIT 1
           ) report ON true
           WHERE appointment.order_id = $1
           ORDER BY appointment.date, appointment.time_start NULLS LAST, appointment.id"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => return fail(e, order_id, "appointments"),
    };

    // A cancelled service line is closed: it is neither delivered nor
    // invoiced, and it must not keep execution or closure open.
    let totals = match sqlx::query(
        r#"SELECT
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status <> 'cancelled') AS services_total,
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status = 'planned') AS services_planned,
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status <> 'cancelled'
                   AND delivered_at IS NULL) AS services_undelivered,
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status = 'delivered') AS services_delivered,
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status = 'approved') AS services_approved,
               -- A delivered service a released final billed at 0 on purpose
               -- (`billing_waived_at`) is settled like an invoiced one
               -- (verify2-A S3-10).
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1
                   AND (status = 'invoiced'
                        OR (status IN ('delivered', 'approved')
                            AND (billing_waived_at IS NOT NULL
                                 -- «Erfasst, nicht berechnen» (2026-12-01).
                                 OR NOT patient_billable)))) AS services_invoiced,
               (SELECT COUNT(*) FROM order_leistungen
                 WHERE order_id = $1 AND status = 'cancelled') AS services_cancelled,
               (SELECT COUNT(*) FROM invoices
                 WHERE order_id = $1 AND status <> 'cancelled') AS invoices_total,
               (SELECT COUNT(*) FROM invoices
                 WHERE order_id = $1
                   AND status IN ('draft', 'sent', 'partially_paid', 'overdue')) AS invoices_open"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => return fail(e, order_id, "totals"),
    };

    let count = |row: &sqlx::postgres::PgRow, column: &str| -> i64 {
        row.try_get::<i64, _>(column).unwrap_or(0)
    };
    let appointment_status = |row: &sqlx::postgres::PgRow| -> String {
        row.try_get::<String, _>("status").unwrap_or_default()
    };
    let case_id = order.try_get::<Option<Uuid>, _>("case_id").unwrap_or(None);
    let treatment_plan_status = order
        .try_get::<String, _>("treatment_plan_status")
        .unwrap_or_else(|_| "draft".to_string());
    let services_total = count(&totals, "services_total");
    let services_invoiced = count(&totals, "services_invoiced");
    let distinct = |column: &str| -> i64 {
        let mut ids: Vec<Uuid> = care_team
            .iter()
            .filter_map(|row| row.try_get::<Option<Uuid>, _>(column).unwrap_or(None))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len() as i64
    };
    let facts = PipelineFacts {
        medical_required: order.try_get("medical_required").unwrap_or(true),
        case_linked: case_id.is_some(),
        anamnesis_recorded: order
            .try_get::<Option<bool>, _>("anamnesis_recorded")
            .unwrap_or(None)
            .unwrap_or(false),
        treatment_plan_finalized: treatment_plan_status == "finalized",
        providers: distinct("provider_id"),
        doctors: distinct("doctor_id"),
        appointments_open: appointments
            .iter()
            .filter(|row| appointment_status(row) == "planned")
            .count() as i64,
        appointments_confirmed: appointments
            .iter()
            .filter(|row| {
                matches!(
                    appointment_status(row).as_str(),
                    "confirmed" | "in_progress"
                )
            })
            .count() as i64,
        appointments_completed: appointments
            .iter()
            .filter(|row| appointment_status(row) == "completed")
            .count() as i64,
        services_total,
        services_planned: count(&totals, "services_planned"),
        services_undelivered: count(&totals, "services_undelivered"),
        services_uninvoiced: services_total - services_invoiced,
        invoices_open: count(&totals, "invoices_open"),
        order_completed: order
            .try_get::<String, _>("status")
            .is_ok_and(|status| status == "completed"),
    };

    let medical = if medical_visible {
        json!({
            "visible": true,
            "required": facts.medical_required,
            "patient_id": order.try_get::<Option<Uuid>, _>("patient_id").unwrap_or(None),
            "case_id": case_id,
            "case_code": order.try_get::<Option<String>, _>("case_code").unwrap_or(None),
            "case_status": order.try_get::<Option<String>, _>("case_status").unwrap_or(None),
            "anamnesis_recorded": facts.anamnesis_recorded,
            "treatment_plan_status": treatment_plan_status,
            "conditions": count(&order, "conditions"),
            "allergies": count(&order, "allergies"),
            "medications": count(&order, "medications"),
            "operations": count(&order, "operations"),
            "work_types": work_types.iter().map(|row| json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "name_de": row.try_get::<String, _>("name_de").unwrap_or_default(),
                "name_ru": row.try_get::<String, _>("name_ru").unwrap_or_default(),
                "duration_hours": row.try_get::<Option<i32>, _>("duration_hours").unwrap_or(None),
                "specialization_code": row.try_get::<Option<String>, _>("specialization_code").unwrap_or(None),
                "specialization_de": row.try_get::<String, _>("specialization_de").unwrap_or_default(),
                "specialization_ru": row.try_get::<String, _>("specialization_ru").unwrap_or_default(),
            })).collect::<Vec<Value>>(),
            "estimate_services": estimate_services.iter().map(|row| json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "quantity": row.try_get::<Option<f64>, _>("quantity").unwrap_or(None).unwrap_or(1.0),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
                "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or(None),
                "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or(None),
                "doctor_specialty": row.try_get::<Option<String>, _>("doctor_specialty").unwrap_or(None),
                "source_medical_appointment_id": row.try_get::<Option<Uuid>, _>("source_medical_appointment_id").unwrap_or(None),
            })).collect::<Vec<Value>>(),
        })
    } else {
        json!({ "visible": false, "required": facts.medical_required })
    };

    Json(json!({
        "order_id": order_id,
        "phase": order.try_get::<String, _>("phase").unwrap_or_default(),
        "status": order.try_get::<String, _>("status").unwrap_or_default(),
        "stages": derive_stages(&facts),
        "medical": medical,
        "care_team": care_team.iter().filter(|row| {
            care_team_row_visible(
                medical_visible,
                &row.try_get::<String, _>("provider_type").unwrap_or_default(),
            )
        }).map(|row| json!({
            "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
            "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
            "provider_type": row.try_get::<String, _>("provider_type").unwrap_or_default(),
            "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or(None),
            "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or(None),
            "doctor_title": row.try_get::<Option<String>, _>("doctor_title").unwrap_or(None),
            "doctor_specialty": row.try_get::<Option<String>, _>("doctor_specialty").unwrap_or(None),
            "services": count(row, "services"),
            "appointments": count(row, "appointments"),
        })).collect::<Vec<Value>>(),
        "appointments": appointments.iter().map(|row| {
            let appointment_type = row.try_get::<String, _>("appointment_type").unwrap_or_default();
            if appointment_is_blocked(medical_visible, &appointment_type) {
                // A role without the clinical view (Billing) keeps the
                // scheduling facts it bills by — date, time, status and the
                // quote warning — but not what the visit is, where, or with
                // whom (QA final-C S1-C2 2026-11-13; `/appointments` and
                // `/patients/{id}/appointments` refuse Billing outright).
                return json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "title": BLOCKED_MEDICAL_SLOT_TITLE,
                    "appointment_type": appointment_type,
                    "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
                    "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or(None).map(|value| value.format("%H:%M").to_string()),
                    "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or(None).map(|value| value.format("%H:%M").to_string()),
                    "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or(None).map(|value| value.to_string()),
                    "status": appointment_status(row),
                    "location": None::<String>,
                    "provider_name": None::<String>,
                    "primary_doctor_name": None::<String>,
                    "doctor_name": None::<String>,
                    "additional_doctors": json!([]),
                    "provider_id": None::<Uuid>,
                    "doctor_id": None::<Uuid>,
                    "interpreter_id": None::<Uuid>,
                    "interpreter_name": None::<String>,
                    "interpreter_response": None::<String>,
                    "portal_released_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_released_at").unwrap_or(None).map(|value| value.to_rfc3339()),
                    "outside_signed_quote": row.try_get::<Option<bool>, _>("outside_signed_quote").unwrap_or(None).unwrap_or(false),
                    "is_blocked": true,
                });
            }
            json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "appointment_type": row.try_get::<String, _>("appointment_type").unwrap_or_default(),
            "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
            "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or(None).map(|value| value.format("%H:%M").to_string()),
            "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or(None).map(|value| value.format("%H:%M").to_string()),
            "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or(None).map(|value| value.to_string()),
            "status": appointment_status(row),
            "location": row.try_get::<Option<String>, _>("location").unwrap_or(None),
            "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or(None),
            "primary_doctor_name": row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or(None),
            "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or(None),
            "additional_doctors": row
                .try_get::<Value, _>("additional_doctors")
                .unwrap_or_else(|_| json!([])),
            // The planning section adds the next visit under the same doctor.
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or(None),
            "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or(None),
            "interpreter_id": row.try_get::<Option<Uuid>, _>("interpreter_id").unwrap_or(None),
            "interpreter_name": row.try_get::<Option<String>, _>("interpreter_name").unwrap_or(None),
            "interpreter_response": row.try_get::<Option<String>, _>("interpreter_response").unwrap_or(None),
            // What the interpreter asked or why they declined: «Переводчики
            // по дням» shows it beside the answer (owner 2026-11-28).
            "interpreter_response_comment": row.try_get::<Option<String>, _>("interpreter_response_comment").unwrap_or(None),
            // The visit's own mark; null leaves it to the order's planning.
            "interpreter_needed": row.try_get::<Option<bool>, _>("interpreter_needed").unwrap_or(None),
            "report_hours": row.try_get::<Option<f64>, _>("report_hours").unwrap_or(None),
            "report_status": row.try_get::<Option<String>, _>("report_status").unwrap_or(None),
            // Null while the plan is not yet shown to the patient (owner decision 2026-11-02).
            "portal_released_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_released_at").unwrap_or(None).map(|value| value.to_rfc3339()),
            // Completing it adds a new invoice line (owner decision 2026-11-02).
            "outside_signed_quote": row.try_get::<Option<bool>, _>("outside_signed_quote").unwrap_or(None).unwrap_or(false),
            "is_blocked": false,
            })
        }).collect::<Vec<Value>>(),
        "services": {
            "total": services_total,
            "planned": facts.services_planned,
            "delivered": count(&totals, "services_delivered"),
            "approved": count(&totals, "services_approved"),
            "invoiced": services_invoiced,
            "cancelled": count(&totals, "services_cancelled"),
        },
        "invoices": {
            "total": count(&totals, "invoices_total"),
            "open": facts.invoices_open,
        },
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(facts: &PipelineFacts) -> Vec<StageState> {
        derive_stages(facts)
            .into_iter()
            .map(|stage| stage.state)
            .collect()
    }

    #[test]
    fn billing_sees_medical_visits_as_blocked_slots_and_no_medical_care_team() {
        assert!(!can_view_order_medical(Role::Billing));
        assert!(appointment_is_blocked(false, "medical"));
        assert!(!appointment_is_blocked(false, "non_medical"));
        assert!(!appointment_is_blocked(true, "medical"));
        assert!(!care_team_row_visible(false, "medical"));
        assert!(care_team_row_visible(false, "non_medical"));
        assert!(care_team_row_visible(true, "medical"));
    }

    #[test]
    fn empty_medical_order_waits_on_every_stage() {
        let facts = PipelineFacts {
            medical_required: true,
            ..PipelineFacts::default()
        };
        assert_eq!(states(&facts), vec![StageState::Pending; 5]);
    }

    #[test]
    fn non_medical_order_skips_the_medical_stage_and_needs_no_doctor() {
        let facts = PipelineFacts {
            providers: 1,
            ..PipelineFacts::default()
        };
        let stages = derive_stages(&facts);
        assert_eq!(stages[0].state, StageState::NotRequired);
        assert_eq!(stages[1].state, StageState::Done);
    }

    #[test]
    fn stages_follow_system_facts() {
        let facts = PipelineFacts {
            medical_required: true,
            case_linked: true,
            anamnesis_recorded: true,
            treatment_plan_finalized: false,
            providers: 1,
            doctors: 1,
            appointments_confirmed: 1,
            appointments_completed: 1,
            services_total: 2,
            services_planned: 1,
            services_undelivered: 1,
            services_uninvoiced: 2,
            ..PipelineFacts::default()
        };
        let stages = derive_stages(&facts);
        assert_eq!(stages[0].state, StageState::Active);
        assert_eq!(stages[0].missing, vec!["treatment_plan_not_finalized"]);
        assert_eq!(stages[1].state, StageState::Done);
        assert_eq!(stages[2].state, StageState::Done);
        assert_eq!(stages[3].state, StageState::Active);
        assert_eq!(
            stages[3].missing,
            vec!["appointment_not_completed", "service_not_delivered"]
        );
        assert_eq!(stages[4].state, StageState::Pending);
    }

    #[test]
    fn invoiced_but_undelivered_services_keep_execution_open() {
        let facts = PipelineFacts {
            services_total: 1,
            services_planned: 0,
            services_undelivered: 1,
            ..PipelineFacts::default()
        };
        let stages = derive_stages(&facts);
        assert_eq!(stages[3].state, StageState::Pending);
        assert_eq!(stages[3].missing, vec!["service_not_delivered"]);
    }

    #[test]
    fn completed_and_settled_order_is_done_end_to_end() {
        let facts = PipelineFacts {
            medical_required: true,
            case_linked: true,
            anamnesis_recorded: true,
            treatment_plan_finalized: true,
            providers: 1,
            doctors: 1,
            appointments_completed: 2,
            services_total: 2,
            order_completed: true,
            ..PipelineFacts::default()
        };
        assert_eq!(states(&facts), vec![StageState::Done; 5]);
    }

    #[test]
    fn completed_order_with_open_billing_is_done_on_closure() {
        let facts = PipelineFacts {
            medical_required: true,
            case_linked: true,
            anamnesis_recorded: true,
            treatment_plan_finalized: true,
            providers: 1,
            doctors: 1,
            appointments_completed: 1,
            services_total: 2,
            services_uninvoiced: 2,
            invoices_open: 1,
            order_completed: true,
            ..PipelineFacts::default()
        };
        let stages = derive_stages(&facts);
        assert_eq!(stages[4].key, "closure");
        assert_eq!(stages[4].state, StageState::Done);
        assert!(stages[4].missing.is_empty());
    }
}
