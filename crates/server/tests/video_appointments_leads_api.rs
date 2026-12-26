//! PG16 integration tests for Video Calls Plan 3 (Online Appointments) and
//! Plan 4 (Lead Video Calls), covering `docs/superpowers/specs/2026-12-13-video-calls-design.md`.

use std::path::PathBuf;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use gmed_server::app_time;
use gmed_server::routes::leads::auto_purge_stale_archived;
use gmed_server::video::lifecycle;
use gmed_server::video::reconcile;

use crate::support;
use crate::video_calls_api::{
    PatientCase, VideoTest, audit_count, call_api, call_count, call_events, call_id_of,
    call_notices, end_state, events_of, join, participant_state, patient_case, room_name,
    seed_patient_assignment, seed_user, sign_in, token_claims, unique_tag, users, video_test,
    wait_for_events,
};

const TEST_SECRET: &str = "test-secret-at-least-32-characters-long!!";
const ONBOARDING_WORK_TYPE_ID: &str = "7a3c9e21-5b64-4f0d-9c2e-1d8b6a4f3e70";

async fn api_json(
    app: &Router,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, bearer)
        .header(header::CONTENT_TYPE, "application/json");
    let body = match body {
        Some(value) => Body::from(serde_json::to_vec(&value).unwrap()),
        None => Body::empty(),
    };
    let req = builder.body(body).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let payload = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, payload)
}

async fn colleague(test: &VideoTest, prefix: &str, role: &str) -> (Uuid, String) {
    let tag = unique_tag(prefix);
    let id = seed_user(&test.pool, &tag, role).await;
    let bearer = sign_in(&test.pool, id, role).await;
    (id, bearer)
}

struct BerlinSlot {
    date: String,
    end_date: Option<String>,
    time_start: String,
    time_end: String,
}

fn berlin_slot(start_offset_minutes: i64, end_offset_minutes: i64) -> BerlinSlot {
    let now = Utc::now();
    let start_local = app_time::local(now + Duration::minutes(start_offset_minutes)).naive_local();
    let end_local = app_time::local(now + Duration::minutes(end_offset_minutes)).naive_local();
    let end_date = (end_local.date() != start_local.date()).then(|| end_local.date().to_string());
    BerlinSlot {
        date: start_local.date().to_string(),
        end_date,
        time_start: start_local.time().format("%H:%M").to_string(),
        time_end: end_local.time().format("%H:%M").to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn create_appointment_via_api(
    app: &Router,
    bearer: &str,
    patient_id: Uuid,
    appointment_type: &str,
    slot: Option<&BerlinSlot>,
    all_day: bool,
    is_online: bool,
    owner_user_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
) -> (StatusCode, Value) {
    let mut payload = json!({
        "patient_id": patient_id,
        "appointment_type": appointment_type,
        "title": "Synthetic Online Consultation",
        "all_day": all_day,
        "is_online": is_online,
    });
    if appointment_type == "medical" {
        payload["skip_medical_provider_binding"] = json!(true);
    }
    if let Some(slot) = slot {
        payload["date"] = json!(slot.date);
        if let Some(end_date) = &slot.end_date {
            payload["end_date"] = json!(end_date);
        }
        payload["time_start"] = json!(slot.time_start);
        payload["time_end"] = json!(slot.time_end);
    } else {
        payload["date"] = json!(app_time::today().to_string());
    }
    if let Some(owner) = owner_user_id {
        payload["owner_user_id"] = json!(owner);
    }
    if let Some(interpreter) = interpreter_id {
        payload["interpreter_id"] = json!(interpreter);
    }
    api_json(app, "POST", "/api/v1/appointments", bearer, Some(payload)).await
}

fn uuid_of(body: &Value, field: &str) -> Uuid {
    Uuid::parse_str(
        body[field]
            .as_str()
            .unwrap_or_else(|| panic!("missing uuid field {field} in {body}")),
    )
    .unwrap()
}

fn synthetic_webm_bytes() -> Vec<u8> {
    let mut data = vec![0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01];
    data.extend_from_slice(b"gmed-synthetic-plan34-recording-payload-0123456789abcdef");
    data
}

async fn upload_consented_recording(
    test: &VideoTest,
    call_id: Uuid,
    staff_bearer: &str,
    portal_bearer: &str,
) -> (Uuid, String, PathBuf) {
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/request"),
        staff_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, ok_view) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/recording/consent"),
        portal_bearer,
        Some(json!({ "consent": "granted" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok_view}");
    assert_eq!(ok_view["recording"]["all_present_consented"], json!(true));

    let boundary = "----GmedPlan4RecBoundary123456";
    let webm = synthetic_webm_bytes();
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"duration_seconds\"\r\n\r\n15\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"call.webm\"\r\nContent-Type: video/webm\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&webm);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/video-calls/{call_id}/recordings"))
        .header(header::AUTHORIZATION, staff_bearer)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = test.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let created: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let rec_id = uuid_of(&created, "id");
    let storage_key: String =
        sqlx::query_scalar("SELECT storage_key FROM video_call_recordings WHERE id = $1")
            .bind(rec_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    let blob_path = PathBuf::from("uploads/video-recordings").join(&storage_key);
    assert!(blob_path.exists(), "encrypted blob must exist on disk");
    (rec_id, storage_key, blob_path)
}

async fn seed_adult_lead_with_login(
    test: &VideoTest,
    staff_bearer: &str,
    prefix: &str,
) -> (Uuid, Uuid, String) {
    let tag = unique_tag(prefix);
    let (status, created) = api_json(
        &test.app,
        "POST",
        "/api/v1/leads",
        staff_bearer,
        Some(json!({
            "first_name": "Adult",
            "last_name": format!("Lead {tag}"),
            "email": format!("{tag}@example.com"),
            "phone": "+4915111111111",
            "country": "DE",
            "date_of_birth": "1990-02-03"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let lead_id = uuid_of(&created, "id");
    let user_id = uuid_of(&created["portal_account"], "user_id");
    let user_bearer = sign_in(&test.pool, user_id, "patient").await;
    (lead_id, user_id, user_bearer)
}

async fn seed_complete_lead_onboarding_for_conversion(pool: &PgPool, lead_id: Uuid, pm_id: Uuid) {
    let tag = lead_id.simple().to_string();
    sqlx::query(
        r#"UPDATE leads
           SET intake_model = 'legacy',
               primary_language = 'de',
               legal_sex = 'female',
               street_address = 'Hauptstr. 1',
               city = 'Berlin',
               zip_code = '10115',
               primary_concern_text = 'Chronic knee pain',
               requested_specialties = '["orthopedics"]'::jsonb,
               compliance_status = 'signed',
               consent_healthcare = true,
               consent_privacy_practices = true,
               qualification_status = 'qualified',
               wizard_state = COALESCE(wizard_state, '{}'::jsonb)
                   || jsonb_build_object('selected_specialization_work_type_ids', jsonb_build_array($2::text))
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(ONBOARDING_WORK_TYPE_ID)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (lead_id, payer_kind, source_of_funds)
           VALUES ($1, 'self', 'employment')
           ON CONFLICT (lead_id) DO NOTHING"#,
    )
    .bind(lead_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO cases (
                case_id, lead_id, manager_id, status, hauptanfragegrund,
                zuweiser, intake_completed_at, intake_completed_by
           ) VALUES (
                $1, $2, $3, 'open', 'Chronic knee pain',
                'Self referral', now(), $3
           )"#,
    )
    .bind(format!("C-CONV-{tag}"))
    .bind(lead_id)
    .bind(pm_id)
    .execute(pool)
    .await
    .unwrap();

    for compliance_kind in ["identity", "dsgvo", "confidentiality_release"] {
        let document_id = Uuid::new_v4();
        sqlx::query(
            r#"INSERT INTO documents (
                    id, lead_id, auto_name, original_filename, art, category,
                    status, visibility, is_medical, mime_type, file_size,
                    version_root_document_id, version_number, uploaded_by,
                    signed_at, signed_by, compliance_kind
               ) VALUES (
                    $1, $2, $3, $4, $5, 'administrative',
                    'active', 'internal', false, 'application/pdf', 128,
                    $1, 1, $6, now(), $6, $5
               )"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(format!("{compliance_kind} {tag}"))
        .bind(format!("{compliance_kind}-{tag}.pdf"))
        .bind(compliance_kind)
        .bind(pm_id)
        .execute(pool)
        .await
        .unwrap();
    }
    let self_disclosure_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, lead_id, auto_name, original_filename, art, category,
                status, visibility, is_medical, mime_type, file_size,
                generated_template_id, version_root_document_id, version_number,
                uploaded_by, signed_at, signed_by
           ) VALUES (
                $1, $2, $3, $4, 'other', 'administrative',
                'active', 'internal', false, 'application/pdf', 128,
                'lead_self_disclosure', $1, 1, $5, now(), $5
           )"#,
    )
    .bind(self_disclosure_id)
    .bind(lead_id)
    .bind(format!("lead_self_disclosure {tag}"))
    .bind(format!("lead_self_disclosure-{tag}.pdf"))
    .bind(pm_id)
    .execute(pool)
    .await
    .unwrap();

    let contract_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO framework_contracts (
                lead_id, contract_number, signed_at, status, created_by, client_reference
           ) VALUES ($1, $2, now(), 'signed', $3, $4)
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(format!("FC-CONV-{tag}"))
    .bind(pm_id)
    .bind(format!("lead-onboarding:{lead_id}:framework"))
    .fetch_one(pool)
    .await
    .unwrap();

    let order_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO orders (
                order_number, contract_id, source_lead_id, needs_description,
                signed_patient, signed_agency, signed_patient_at, signed_agency_at,
                signed_at, prepayment_required, total_estimated, created_by
           ) VALUES (
                $1, $2, $3, 'Coordinate orthopedic treatment',
                true, true, now(), now(), now(), true, 119, $4
           ) RETURNING id"#,
    )
    .bind(format!("A-CONV-{tag}"))
    .bind(contract_id)
    .bind(lead_id)
    .bind(pm_id)
    .fetch_one(pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO order_leistungen (
                order_id, description, quantity, unit_price, vat_rate, client_reference
           ) VALUES ($1, 'Initial orthopedic coordination', 1, 100, 19, $2)"#,
    )
    .bind(order_id)
    .bind(format!("lead-onboarding:{lead_id}:service:1"))
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                status, paid_amount, paid_at, line_items, created_by
           ) VALUES (
                $1, $2, 100, 19, 119,
                'accepted', 119, now(),
                '[{"description":"Initial orthopedic coordination","quantity":1,"unit_price":100,"vat_rate":19}]'::jsonb,
                $3
           )"#,
    )
    .bind(order_id)
    .bind(format!("KV-CONV-{tag}"))
    .bind(pm_id)
    .execute(pool)
    .await
    .unwrap();

    for (template_id, category) in [
        ("framework_contract", "contract"),
        ("single_order", "administrative_single_order"),
        ("order_cost_estimate", "finance_order_cost_estimate"),
        ("cost_estimate", "finance_cost_estimate"),
    ] {
        let document_id = Uuid::new_v4();
        let generated_bindings = (template_id == "cost_estimate")
            .then(|| json!({ "_cost_estimate_work_type_ids": [ONBOARDING_WORK_TYPE_ID] }));
        sqlx::query(
            r#"INSERT INTO documents (
                    id, lead_id, order_id, auto_name, original_filename, art, category,
                    status, visibility, is_medical, mime_type, file_size,
                    generated_template_id, version_root_document_id, version_number, uploaded_by,
                    generated_bindings
               ) VALUES (
                    $1, $2, $3, $4, $5, $6, $7,
                    'active', 'patient_visible', false, 'application/pdf', 128,
                    $6, $1, 1, $8, $9
               )"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(order_id)
        .bind(format!("{template_id} {tag}"))
        .bind(format!("{template_id}-{tag}.pdf"))
        .bind(template_id)
        .bind(category)
        .bind(pm_id)
        .bind(generated_bindings)
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE documents SET order_intake_context = repeat_order_document_context(order_id) WHERE order_id = $1")
        .bind(order_id)
        .execute(pool)
        .await
        .unwrap();
}

// ===========================================================================
// Plan 3: Online Appointments
// ===========================================================================

#[tokio::test]
async fn online_appointment_validation_and_video_call_summary_enrichment() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "online-val").await;
    let slot = berlin_slot(0, 60);

    // 1. Timed medical and non_medical appointments allow is_online = true.
    let (status, med) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "medical",
        Some(&slot),
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{med}");
    let med_id = uuid_of(&med, "id");

    let later_slot = berlin_slot(180, 240);
    let (status, non_med) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "non_medical",
        Some(&later_slot),
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{non_med}");
    let non_med_id = uuid_of(&non_med, "id");

    // 2. Rejected 422 appointment_online_invalid for internal, all_day, and missing times.
    let (status, bad_internal) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "internal",
        Some(&berlin_slot(300, 360)),
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_internal}");
    assert_eq!(bad_internal["code"], "appointment_online_invalid");

    let (status, bad_all_day) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "medical",
        None,
        true,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_all_day}");
    assert_eq!(bad_all_day["code"], "appointment_online_invalid");

    let (status, bad_missing_times) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "non_medical",
        None,
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{bad_missing_times}"
    );
    assert_eq!(bad_missing_times["code"], "appointment_online_invalid");

    // 3. Open a call on med_id and verify is_online + video_call summary appear in
    // staff list, staff detail, and portal /me/appointments.
    let (status, opened) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{med_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{opened}");
    let call_id = call_id_of(&opened);

    let (status, detail) = api_json(
        &test.app,
        "GET",
        &format!("/api/v1/appointments/{med_id}"),
        &case.manager_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["is_online"], json!(true));
    assert_eq!(detail["video_call"]["id"], json!(call_id));
    assert_eq!(detail["video_call"]["state"], "ringing");

    let (status, list) = api_json(
        &test.app,
        "GET",
        &format!("/api/v1/appointments?patient_id={}", case.patient),
        &case.manager_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list.as_array().expect("appointments array");
    let med_item = items
        .iter()
        .find(|item| item["id"] == json!(med_id))
        .expect("med in list");
    assert_eq!(med_item["is_online"], json!(true));
    assert_eq!(med_item["video_call"]["id"], json!(call_id));
    let non_med_item = items
        .iter()
        .find(|item| item["id"] == json!(non_med_id))
        .expect("non_med in list");
    assert_eq!(non_med_item["is_online"], json!(true));
    assert!(non_med_item["video_call"].is_null());

    let (status, portal_list) = api_json(
        &test.app,
        "GET",
        "/api/v1/me/appointments",
        &case.portal_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal_list}");
    let portal_med = portal_list
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == json!(med_id))
        .expect("med in portal list");
    assert_eq!(portal_med["is_online"], json!(true));
    assert_eq!(portal_med["video_call"]["id"], json!(call_id));
    assert_eq!(portal_med["video_call"]["state"], "ringing");
}

#[tokio::test]
async fn online_appointment_window_enforcement_and_idempotent_get_or_create() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "online-win").await;
    let (ceo, ceo_bearer) = colleague(&test, "online-win", "ceo").await;

    // 1. Offline appointment -> 422 appointment_not_online.
    let (status, offline) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "medical",
        Some(&berlin_slot(0, 60)),
        false,
        false,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{offline}");
    let offline_id = uuid_of(&offline, "id");
    let (status, body) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{offline_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "appointment_not_online");

    // 2. Too early (starts in +70m, before -15m window and non-overlapping with [0, 60]) -> 409 appointment_outside_window.
    let (status, future_apt) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "medical",
        Some(&berlin_slot(70, 130)),
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{future_apt}");
    let future_id = uuid_of(&future_apt, "id");
    let (status, body) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{future_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "appointment_outside_window");

    // 3. Too late (ended -75m ago, past +60m window) -> 409 appointment_outside_window.
    let (status, past_apt) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "non_medical",
        Some(&berlin_slot(-135, -75)),
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{past_apt}");
    let past_id = uuid_of(&past_apt, "id");
    let (status, body) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{past_id}"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "appointment_outside_window");

    // 4. Inside Berlin [-15m, +60m] window (on a fresh patient to avoid overlap with offline) -> 201 Created, then 200 OK idempotent.
    let case_in = patient_case(&test, "online-win-in").await;
    let (status, active_apt) = create_appointment_via_api(
        &test.app,
        &case_in.manager_bearer,
        case_in.patient,
        "non_medical",
        Some(&berlin_slot(10, 70)),
        false,
        true,
        Some(case_in.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{active_apt}");
    let apt_id = uuid_of(&active_apt, "id");

    let (status, first) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case_in.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let call_id = call_id_of(&first);
    assert_eq!(first["kind"], "appointment");
    assert_eq!(first["appointment_id"], json!(apt_id));
    assert_eq!(first["patient_id"], json!(case_in.patient));
    let room = room_name(&test.pool, call_id).await;
    assert!(!first.to_string().contains(&room));

    let (status, second) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case_in.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["id"], json!(call_id));

    // Another authorized staff member (CEO) opening the existing appointment call joins its participants.
    let (status, ceo_view) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &ceo_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ceo_view}");
    assert_eq!(ceo_view["id"], json!(call_id));
    assert_eq!(participant_state(&ceo_view, ceo), "invited");
    assert_eq!(
        audit_count(&test.pool, call_id, "video_call_participant_added").await,
        1
    );
}

#[tokio::test]
async fn patient_opens_waiting_room_notifies_staff_once_and_gets_rung_when_staff_joins() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "online-wait").await;
    let (interpreter, interpreter_bearer) = colleague(&test, "online-wait", "interpreter").await;
    seed_patient_assignment(&test.pool, case.patient, interpreter, test.admin_id).await;

    let (status, apt) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "medical",
        Some(&berlin_slot(5, 65)),
        false,
        true,
        Some(case.manager),
        Some(interpreter),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{apt}");
    let apt_id = uuid_of(&apt, "id");

    // 1. Patient opens waiting room first -> 201 Created, created_by = patient, staff_joined_at = null.
    let (status, created) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    assert_eq!(created["kind"], "appointment");
    assert_eq!(created["initiator_user_id"], json!(case.portal));
    assert!(created["staff_joined_at"].is_null());

    // Patient can read GET /{call_id} and sees waiting call in GET /active.
    let (status, fetched) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    let (status, active) =
        call_api(&test.app, "GET", "/active", &case.portal_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"].as_array().unwrap().len(), 1, "{active}");
    assert_eq!(active["calls"][0]["id"], json!(call_id));

    // Patient receives 409 video_call_waiting_for_staff on /join before staff enters.
    let (status, waiting_err) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{waiting_err}");
    assert_eq!(waiting_err["code"], "video_call_waiting_for_staff");
    assert!(waiting_err.get("token").is_none());

    // Patient posting /leave while waiting does NOT cancel/close the appointment waiting room.
    let (status, _) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/leave"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(end_state(&test.pool, call_id).await, (false, None));

    // Re-opening is idempotent AND does not duplicate video_call_patient_waiting notices.
    let (status, reopened) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reopened}");
    assert_eq!(reopened["id"], json!(call_id));

    // Owner AND non-declined interpreter each received EXACTLY ONE waiting bell notice.
    let waiting_notices: Vec<_> = call_notices(&test.pool, call_id)
        .await
        .into_iter()
        .filter(|n| n.kind == "video_call_patient_waiting")
        .collect();
    assert_eq!(waiting_notices.len(), 2, "{waiting_notices:?}");
    let notice_users: Vec<Uuid> = waiting_notices.iter().map(|n| n.user_id).collect();
    assert_eq!(users(&notice_users), users(&[case.manager, interpreter]));
    for notice in &waiting_notices {
        assert_eq!(notice.params["appointment_id"], json!(apt_id));
        assert!(notice.params["patient_name"].is_string());
    }

    // 2. Owner staff joins -> patient IS rung (ring_targets fix!) and waiting notices are cleared.
    let (status, staff_joined) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{staff_joined}");
    assert!(staff_joined["token"].is_string());
    wait_for_events(&test.pool, call_id, "video_call.ringing", 1).await;

    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing.len(), 1, "{events:?}");
    assert!(
        ringing[0].targets.contains(&case.portal),
        "patient who opened waiting room must be rung when staff joins: {:?}",
        ringing[0].targets
    );
    assert!(
        ringing[0].targets.contains(&interpreter),
        "non-declined interpreter must be rung too: {:?}",
        ringing[0].targets
    );

    let remaining_waiting: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications
         WHERE entity_type = 'video_call' AND entity_id = $1 AND kind = 'video_call_patient_waiting'",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(
        remaining_waiting, 0,
        "waiting notices must clear on staff join"
    );

    let patient_invite = call_notices(&test.pool, call_id)
        .await
        .into_iter()
        .find(|n| n.user_id == case.portal && n.kind == "video_call_invite")
        .expect("patient must get video_call_invite");
    assert!(patient_invite.params["caller_name"].is_string());

    // 3. Now patient and interpreter can join and receive valid tokens + matching E2EE key.
    let (status, patient_joined) = join(&test.app, &case.portal_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{patient_joined}");
    assert_eq!(patient_joined["e2ee_key"], staff_joined["e2ee_key"]);
    let pt_claims = token_claims(patient_joined["token"].as_str().unwrap());
    assert_eq!(pt_claims["sub"], json!(case.portal.to_string()));

    let (status, interp_joined) = join(&test.app, &interpreter_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{interp_joined}");
    assert_eq!(interp_joined["e2ee_key"], staff_joined["e2ee_key"]);
}

#[tokio::test]
async fn online_appointment_closed_cabinet_and_rbac_denials() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "online-rbac").await;
    let (ceo_assistant, ceo_assistant_bearer) =
        colleague(&test, "online-rbac", "ceo_assistant").await;
    let (billing, billing_bearer) = colleague(&test, "online-rbac", "billing").await;
    let (sales, sales_bearer) = colleague(&test, "online-rbac", "sales").await;
    let (it_admin, it_admin_bearer) = colleague(&test, "online-rbac", "it_admin").await;
    let (declined_interp, declined_interp_bearer) =
        colleague(&test, "online-rbac", "interpreter").await;
    let (other_pm, other_pm_bearer) = colleague(&test, "online-rbac", "patient_manager").await;

    // Even if assigned to the patient, CEO Assistant / Billing / Sales / IT Admin must be denied.
    for staff in [ceo_assistant, billing, sales, it_admin] {
        seed_patient_assignment(&test.pool, case.patient, staff, test.admin_id).await;
    }

    let (status, apt) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "medical",
        Some(&berlin_slot(0, 60)),
        false,
        true,
        Some(case.manager),
        Some(declined_interp),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{apt}");
    let apt_id = uuid_of(&apt, "id");

    // Mark interpreter as declined -> must NOT have access and must NOT get waiting notices.
    sqlx::query("UPDATE appointments SET interpreter_response = 'declined' WHERE id = $1")
        .bind(apt_id)
        .execute(&test.pool)
        .await
        .unwrap();

    // 1. CEO Assistant, Billing, Sales, IT Admin, unassigned PM, declined interpreter -> 404.
    for (label, token) in [
        ("ceo_assistant", &ceo_assistant_bearer),
        ("billing", &billing_bearer),
        ("sales", &sales_bearer),
        ("it_admin", &it_admin_bearer),
        ("unassigned_pm", &other_pm_bearer),
        ("declined_interpreter", &declined_interp_bearer),
    ] {
        let (status, body) = call_api(
            &test.app,
            "POST",
            &format!("/appointments/{apt_id}"),
            token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{label}: {body}");
        assert_eq!(body["code"], "not_found", "{label}: {body}");
    }
    let _ = other_pm;

    // 2. Unreleased appointment (portal_released_at IS NULL) -> patient gets 404.
    sqlx::query("UPDATE appointments SET portal_released_at = NULL WHERE id = $1")
        .bind(apt_id)
        .execute(&test.pool)
        .await
        .unwrap();
    let (status, body) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    sqlx::query("UPDATE appointments SET portal_released_at = now() WHERE id = $1")
        .bind(apt_id)
        .execute(&test.pool)
        .await
        .unwrap();

    // 3. Closed cabinet without appointment exception -> BOTH patient AND staff denied 404.
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(case.patient)
        .bind(test.admin_id)
        .execute(&test.pool)
        .await
        .unwrap();

    for (label, token) in [
        ("patient_closed", &case.portal_bearer),
        ("manager_closed", &case.manager_bearer),
    ] {
        let (status, body) = call_api(
            &test.app,
            "POST",
            &format!("/appointments/{apt_id}"),
            token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{label}: {body}");
    }

    // Add exception for THIS appointment -> NOW both patient and manager succeed.
    sqlx::query(
        "INSERT INTO patient_portal_closure_exceptions (patient_id, item_kind, item_ref)
         VALUES ($1, 'appointment', $2)",
    )
    .bind(case.patient)
    .bind(apt_id.to_string())
    .execute(&test.pool)
    .await
    .unwrap();

    let (status, opened) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{opened}");
    let call_id = call_id_of(&opened);

    // Declined interpreter must NOT have received a waiting notice.
    let declined_notices: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications
         WHERE user_id = $1 AND entity_type = 'video_call' AND entity_id = $2",
    )
    .bind(declined_interp)
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(declined_notices, 0);

    // Manager joins, records presence, then tries adding Billing & CEO Assistant -> refused 403.
    let (status, _) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);
    lifecycle::record_join(
        &test.state,
        call_id,
        case.manager,
        "PA_mgr_rbac",
        Utc::now(),
    )
    .await
    .unwrap();

    for forbidden_staff in [ceo_assistant, billing, sales, it_admin] {
        let (status, body) = call_api(
            &test.app,
            "POST",
            &format!("/{call_id}/participants"),
            &case.manager_bearer,
            Some(json!({ "user_id": forbidden_staff })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["code"], "video_call_invitees_not_allowed");
    }
}

async fn setup_open_rung_appointment_call(
    test: &VideoTest,
    case: &PatientCase,
    slot: &BerlinSlot,
) -> (Uuid, Uuid, String) {
    let (status, apt) = create_appointment_via_api(
        &test.app,
        &case.manager_bearer,
        case.patient,
        "non_medical",
        Some(slot),
        false,
        true,
        Some(case.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{apt}");
    let apt_id = uuid_of(&apt, "id");

    let (status, created) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{apt_id}"),
        &case.manager_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let room = room_name(&test.pool, call_id).await;

    let (status, _) = join(&test.app, &case.manager_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_id, "video_call.ringing", 1).await;
    test.livekit.set_room(&room, &[(case.manager, "PA_mgr")]);
    lifecycle::record_join(&test.state, call_id, case.manager, "PA_mgr", Utc::now())
        .await
        .unwrap();
    (apt_id, call_id, room)
}

async fn assert_closed_appointment_changed_no_missed(test: &VideoTest, call_id: Uuid, room: &str) {
    assert_eq!(
        end_state(&test.pool, call_id).await,
        (true, Some("appointment_changed".to_string()))
    );
    let missed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_notifications
         WHERE entity_type = 'video_call' AND entity_id = $1 AND kind = 'video_call_missed'",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();
    assert_eq!(
        missed, 0,
        "appointment_changed must NOT emit video_call_missed"
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .iter()
            .any(|c| c["room"] == room),
        "DeleteRoom must be called for {room}"
    );
}

#[tokio::test]
async fn appointment_cancel_reschedule_unmark_delete_and_reconciler_close_call_as_appointment_changed()
 {
    let Some(test) = video_test().await else {
        return;
    };
    let slot = berlin_slot(0, 60);

    // 1. Cancel appointment via status endpoint.
    let case1 = patient_case(&test, "apt-cancel").await;
    let (apt1, call1, room1) = setup_open_rung_appointment_call(&test, &case1, &slot).await;
    let (status, body) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/appointments/{apt1}/status"),
        &case1.manager_bearer,
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_closed_appointment_changed_no_missed(&test, call1, &room1).await;

    // 2. Reschedule appointment outside Berlin [-15m, +60m] window.
    let case2 = patient_case(&test, "apt-resched").await;
    let (apt2, call2, room2) = setup_open_rung_appointment_call(&test, &case2, &slot).await;
    let far_date = (app_time::today() + Duration::days(10)).to_string();
    let (status, body) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/appointments/{apt2}/update"),
        &case2.manager_bearer,
        Some(json!({
            "title": "Synthetic Online Consultation",
            "date": far_date,
            "time_start": "10:00",
            "time_end": "11:00",
            "is_online": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_closed_appointment_changed_no_missed(&test, call2, &room2).await;

    // 3. Unmark is_online = false.
    let case3 = patient_case(&test, "apt-unmark").await;
    let (apt3, call3, room3) = setup_open_rung_appointment_call(&test, &case3, &slot).await;
    let mut unmark_payload = json!({
        "title": "Synthetic Online Consultation",
        "date": slot.date,
        "time_start": slot.time_start,
        "time_end": slot.time_end,
        "is_online": false
    });
    if let Some(end_date) = &slot.end_date {
        unmark_payload["end_date"] = json!(end_date);
    }
    let (status, body) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/appointments/{apt3}/update"),
        &case3.manager_bearer,
        Some(unmark_payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_closed_appointment_changed_no_missed(&test, call3, &room3).await;

    // 4. Delete appointment closes open call BEFORE DELETE (ON DELETE SET NULL).
    let case4 = patient_case(&test, "apt-delete").await;
    let (apt4, call4, room4) = setup_open_rung_appointment_call(&test, &case4, &slot).await;
    let (status, body) = api_json(
        &test.app,
        "DELETE",
        &format!("/api/v1/appointments/{apt4}"),
        &case4.manager_bearer,
        None,
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::NO_CONTENT,
        "{status}: {body}"
    );
    assert_closed_appointment_changed_no_missed(&test, call4, &room4).await;
    let detached_apt_id: Option<Uuid> =
        sqlx::query_scalar("SELECT appointment_id FROM video_calls WHERE id = $1")
            .bind(call4)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert!(
        detached_apt_id.is_none(),
        "ON DELETE SET NULL must clear appointment_id after closing"
    );

    // 5. Reconciler closes open appointment call past end_utc + 60m (and keeps waiting call open >5m).
    let case5 = patient_case(&test, "apt-recon").await;
    let waiting_slot = berlin_slot(10, 40);
    let (status, wait_apt) = create_appointment_via_api(
        &test.app,
        &case5.manager_bearer,
        case5.patient,
        "non_medical",
        Some(&waiting_slot),
        false,
        true,
        Some(case5.manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{wait_apt}");
    let wait_apt_id = uuid_of(&wait_apt, "id");
    let (status, wait_call) = call_api(
        &test.app,
        "POST",
        &format!("/appointments/{wait_apt_id}"),
        &case5.portal_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{wait_call}");
    let wait_call_id = call_id_of(&wait_call);
    let wait_room = room_name(&test.pool, wait_call_id).await;

    // 7 minutes after creation (still inside window) -> NOT closed by 5m unentered_limit!
    let still_waiting = Utc::now() + Duration::minutes(7);
    let outcome = reconcile::reconcile_open_calls(&test.state, still_waiting).await;
    assert_eq!(outcome.closed_missed, 0, "{outcome:?}");
    assert_eq!(outcome.closed_appointment_changed, 0, "{outcome:?}");
    assert_eq!(end_state(&test.pool, wait_call_id).await, (false, None));

    // Past end_utc + 60m (appointment ends at +40m, so +105m is past +100m) -> closed appointment_changed!
    let past_window = Utc::now() + Duration::minutes(105);
    let outcome = reconcile::reconcile_open_calls(&test.state, past_window).await;
    assert_eq!(outcome.closed_appointment_changed, 1, "{outcome:?}");
    assert_closed_appointment_changed_no_missed(&test, wait_call_id, &wait_room).await;
}

// ===========================================================================
// Plan 4: Lead Video Calls
// ===========================================================================

#[tokio::test]
async fn lead_video_call_rbac_no_portal_access_and_sales_cannot_call_patients() {
    let Some(test) = video_test().await else {
        return;
    };
    let (_, ceo_bearer) = colleague(&test, "lead-rbac", "ceo").await;
    let (_, pm_bearer) = colleague(&test, "lead-rbac", "patient_manager").await;
    let (_, sales_bearer) = colleague(&test, "lead-rbac", "sales").await;
    let (_, concierge_bearer) = colleague(&test, "lead-rbac", "concierge").await;
    let (_, billing_bearer) = colleague(&test, "lead-rbac", "billing").await;
    let (_, ceo_assistant_bearer) = colleague(&test, "lead-rbac", "ceo_assistant").await;
    let (_, interpreter_bearer) = colleague(&test, "lead-rbac", "interpreter").await;
    let (_, it_admin_bearer) = colleague(&test, "lead-rbac", "it_admin").await;

    let (lead_id, lead_user, lead_bearer) =
        seed_adult_lead_with_login(&test, &pm_bearer, "lead-rbac").await;

    // 1. GET /api/v1/leads/{id} exposes video_call_targets with kind = "self".
    let (status, detail) = api_json(
        &test.app,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let targets = detail["video_call_targets"]
        .as_array()
        .expect("video_call_targets array");
    assert_eq!(targets.len(), 1, "{detail}");
    assert_eq!(targets[0]["user_id"], json!(lead_user));
    assert_eq!(targets[0]["kind"], "self");

    // 2. Concierge, Billing, CEO Assistant, Interpreter, IT Admin, Patient/Lead -> 403.
    for (label, token) in [
        ("concierge", &concierge_bearer),
        ("billing", &billing_bearer),
        ("ceo_assistant", &ceo_assistant_bearer),
        ("interpreter", &interpreter_bearer),
        ("it_admin", &it_admin_bearer),
        ("lead_portal", &lead_bearer),
    ] {
        let (status, body) = call_api(
            &test.app,
            "POST",
            "",
            token,
            Some(json!({ "lead_id": lead_id })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{label}: {body}");
    }
    assert_eq!(call_count(&test.pool, lead_user).await, 0);

    // 3. Passing both lead_id and patient_id -> 422 video_call_invalid_invitees.
    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        &pm_bearer,
        Some(json!({ "lead_id": lead_id, "patient_id": Uuid::new_v4() })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "video_call_invalid_invitees");

    // 4. CEO, PM, and Sales (all LeadsEdit + VideoCallsUse) can start lead calls.
    for (label, token) in [
        ("sales", &sales_bearer),
        ("pm", &pm_bearer),
        ("ceo", &ceo_bearer),
    ] {
        let (status, created) = call_api(
            &test.app,
            "POST",
            "",
            token,
            Some(json!({ "lead_id": lead_id })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{label}: {created}");
        assert_eq!(created["kind"], "direct", "{label}: {created}");
        assert_eq!(created["lead_id"], json!(lead_id), "{label}: {created}");
        assert!(created["patient_id"].is_null(), "{label}: {created}");

        // Second call by same staff reuses the open direct lead call (200 OK).
        let (status, reused) = call_api(
            &test.app,
            "POST",
            "",
            token,
            Some(json!({ "lead_id": lead_id })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{label}: {reused}");
        assert_eq!(reused["id"], created["id"]);
    }

    // 5. Lead with NO active portal login (minor with no guardian issued) -> 422 video_call_lead_no_portal_access.
    let no_login_tag = unique_tag("no-login-minor");
    let (status, no_login_lead) = api_json(
        &test.app,
        "POST",
        "/api/v1/leads",
        &pm_bearer,
        Some(json!({
            "first_name": "NoLogin",
            "last_name": "Child",
            "date_of_birth": "2016-01-01",
            "email": format!("{no_login_tag}@example.com"),
            "phone": "+4915122222222"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{no_login_lead}");
    let no_login_id = uuid_of(&no_login_lead, "id");
    assert!(no_login_lead["portal_account"].is_null());

    let (status, no_login_detail) = api_json(
        &test.app,
        "GET",
        &format!("/api/v1/leads/{no_login_id}"),
        &sales_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{no_login_detail}");
    assert_eq!(no_login_detail["video_call_targets"], json!([]));

    let (status, body) = call_api(
        &test.app,
        "POST",
        "",
        &sales_bearer,
        Some(json!({ "lead_id": no_login_id })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "video_call_lead_no_portal_access");

    // 6. Sales still CANNOT call a patient.
    let p_case = patient_case(&test, "sales-no-pt").await;
    let (status, refused) = call_api(
        &test.app,
        "POST",
        "",
        &sales_bearer,
        Some(json!({ "user_ids": [p_case.portal], "patient_id": p_case.patient })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["code"], "video_call_invitees_not_allowed");
}

#[tokio::test]
async fn minor_lead_calls_both_guardians_and_allows_leads_view_staff_addition() {
    let Some(test) = video_test().await else {
        return;
    };
    let (pm, pm_bearer) = colleague(&test, "lead-minor", "patient_manager").await;
    let (concierge, _) = colleague(&test, "lead-minor", "concierge").await;
    let (billing, _) = colleague(&test, "lead-minor", "billing").await;
    let tag = unique_tag("minor-lead");

    let mother_contact = Uuid::new_v4();
    let father_contact = Uuid::new_v4();
    let (status, created_lead) = api_json(
        &test.app,
        "POST",
        "/api/v1/leads",
        &pm_bearer,
        Some(json!({
            "first_name": "Mila",
            "last_name": format!("Kind {tag}"),
            "date_of_birth": "2016-05-10",
            "email": format!("{tag}-child@example.com"),
            "trusted_contacts": [
                {
                    "id": mother_contact,
                    "name": "Olga Kind",
                    "relation": "mother",
                    "email": format!("{tag}-mother@example.com")
                },
                {
                    "id": father_contact,
                    "name": "Ivan Kind",
                    "relation": "father",
                    "email": format!("{tag}-father@example.com")
                }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created_lead}");
    let lead_id = uuid_of(&created_lead, "id");

    let (status, mother_res) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-guardians"),
        &pm_bearer,
        Some(json!({ "trusted_contact_id": mother_contact })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mother_res}");
    let mother_id = uuid_of(&mother_res, "user_id");
    let mother_bearer = sign_in(&test.pool, mother_id, "patient").await;

    let (status, father_res) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/portal-guardians"),
        &pm_bearer,
        Some(json!({ "trusted_contact_id": father_contact })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{father_res}");
    let father_id = uuid_of(&father_res, "user_id");
    let father_bearer = sign_in(&test.pool, father_id, "patient").await;

    // Detail exposes both guardians with kind = "guardian".
    let (status, detail) = api_json(
        &test.app,
        "GET",
        &format!("/api/v1/leads/{lead_id}"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let targets = detail["video_call_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2, "{detail}");
    assert!(targets.iter().all(|t| t["kind"] == "guardian"));

    // 1. Omitting user_ids invites BOTH guardians in one group call!
    let (status, call_body) = call_api(
        &test.app,
        "POST",
        "",
        &pm_bearer,
        Some(json!({ "lead_id": lead_id })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{call_body}");
    assert_eq!(call_body["kind"], "group");
    assert_eq!(call_body["lead_id"], json!(lead_id));
    let call_id = call_id_of(&call_body);

    let (status, pm_join) = join(&test.app, &pm_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{pm_join}");
    wait_for_events(&test.pool, call_id, "video_call.ringing", 1).await;
    let events = call_events(&test.pool, call_id).await;
    let ringing = events_of(&events, "video_call.ringing");
    assert_eq!(ringing[0].targets, users(&[mother_id, father_id]));

    // Both guardians can join and receive the same E2EE key.
    let (status, m_join) = join(&test.app, &mother_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{m_join}");
    let (status, f_join) = join(&test.app, &father_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{f_join}");
    assert_eq!(m_join["e2ee_key"], pm_join["e2ee_key"]);
    assert_eq!(f_join["e2ee_key"], pm_join["e2ee_key"]);

    // 2. While PM is present, adding staff with LeadsView (Concierge) succeeds;
    // adding staff without LeadsView (Billing) is refused 403.
    lifecycle::record_join(&test.state, call_id, pm, "PA_pm_minor", Utc::now())
        .await
        .unwrap();

    let (status, added) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/participants"),
        &pm_bearer,
        Some(json!({ "user_id": concierge })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{added}");
    assert_eq!(participant_state(&added, concierge), "invited");

    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/participants"),
        &pm_bearer,
        Some(json!({ "user_id": billing })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["code"], "video_call_invitees_not_allowed");
    assert_eq!(refused["refused_user_ids"], json!([billing]));

    // End this scenario before the same people open their next room.
    assert_eq!(
        call_api(
            &test.app,
            "POST",
            &format!("/{call_id}/end"),
            &pm_bearer,
            None,
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    // 3. Starting with 1 guardian then adding the 2nd guardian succeeds (NOT video_call_one_patient_only).
    let (status, one_guard) = call_api(
        &test.app,
        "POST",
        "",
        &pm_bearer,
        Some(json!({ "lead_id": lead_id, "user_ids": [mother_id] })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{one_guard}");
    let one_guard_id = call_id_of(&one_guard);
    let (status, _) = join(&test.app, &pm_bearer, one_guard_id).await;
    assert_eq!(status, StatusCode::OK);
    lifecycle::record_join(&test.state, one_guard_id, pm, "PA_pm_1g", Utc::now())
        .await
        .unwrap();
    let (status, added_father) = call_api(
        &test.app,
        "POST",
        &format!("/{one_guard_id}/participants"),
        &pm_bearer,
        Some(json!({ "user_id": father_id })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{added_father}");
    assert_eq!(participant_state(&added_father, father_id), "invited");
}

#[tokio::test]
async fn lead_only_login_accesses_video_calls_and_notifications_while_patient_paths_stay_blocked() {
    let Some(test) = video_test().await else {
        return;
    };
    let (sales, sales_bearer) = colleague(&test, "lead-guard", "sales").await;
    let (_, pm_bearer) = colleague(&test, "lead-guard", "patient_manager").await;
    let (lead_id, lead_user, lead_bearer) =
        seed_adult_lead_with_login(&test, &pm_bearer, "lead-guard").await;

    // Sales calls the lead and joins so the lead receives ringing + bell notification.
    let (status, created) = call_api(
        &test.app,
        "POST",
        "",
        &sales_bearer,
        Some(json!({ "lead_id": lead_id })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);

    let (status, _) = join(&test.app, &sales_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_id, "video_call.ringing", 1).await;

    // Lead-only login passes BOTH lead_portal_guard AND portal_subscription on /video-calls/* and /notifications/*.
    let (status, active) = call_api(&test.app, "GET", "/active", &lead_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["calls"].as_array().unwrap().len(), 1, "{active}");
    assert_eq!(active["calls"][0]["id"], json!(call_id));

    let (status, fetched) = call_api(
        &test.app,
        "GET",
        &format!("/{call_id}"),
        &lead_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["lead_id"], json!(lead_id));

    let (status, joined) = join(&test.app, &lead_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK, "{joined}");
    assert_eq!(
        token_claims(joined["token"].as_str().unwrap())["sub"],
        json!(lead_user.to_string())
    );

    // The chat of the running call is there for the lead as well.
    for (user, session) in [(sales, "sales"), (lead_user, "lead")] {
        gmed_server::video::lifecycle::record_join(
            &test.state,
            call_id,
            user,
            session,
            chrono::Utc::now(),
        )
        .await
        .unwrap();
    }
    let chat = format!("/{call_id}/chat");
    for bearer in [&sales_bearer, &lead_bearer] {
        let message = json!({ "text": "Hello", "client_id": Uuid::new_v4() });
        let (status, body) = call_api(&test.app, "POST", &chat, bearer, Some(message), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = call_api(&test.app, "GET", &chat, &lead_bearer, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["messages"].as_array().unwrap().len(), 2, "{body}");

    let (status, notifs) = api_json(
        &test.app,
        "GET",
        "/api/v1/notifications",
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{notifs}");
    let notif_list = notifs.as_array().expect("notifications array");
    let invite_notif = notif_list
        .iter()
        .find(|n| n["kind"] == "video_call_invite" && n["entity_id"] == json!(call_id))
        .expect("lead must see video_call_invite in /notifications");
    let notif_id = uuid_of(invite_notif, "id");

    let (status, unread) = api_json(
        &test.app,
        "GET",
        "/api/v1/notifications/unread-count",
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unread}");
    assert!(unread["count"].as_i64().unwrap_or(0) >= 1, "{unread}");

    let (status, _) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/notifications/{notif_id}/read"),
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = api_json(
        &test.app,
        "POST",
        "/api/v1/notifications/read-all",
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Patient-only paths MUST remain blocked with 403 lead_portal_only.
    for blocked in [
        "/api/v1/me/documents",
        "/api/v1/me/appointments",
        "/api/v1/me/invoices",
        "/api/v1/me/next-actions",
        "/api/v1/messages/conversations",
    ] {
        let (status, body) = api_json(&test.app, "GET", blocked, &lead_bearer, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{blocked}: {body}");
        assert_eq!(body["code"], "lead_portal_only", "{blocked}: {body}");
    }
}

#[tokio::test]
async fn convert_lead_carries_video_calls_and_notifications_into_art15_export_and_art17_erasure() {
    let Some(test) = video_test().await else {
        return;
    };
    let (pm, pm_bearer) = colleague(&test, "lead-conv", "patient_manager").await;
    let (_, ceo_bearer) = colleague(&test, "lead-conv", "ceo").await;
    let (lead_id, lead_user, lead_bearer) =
        seed_adult_lead_with_login(&test, &pm_bearer, "lead-conv").await;

    // 1. Run a lead video call with presence + encrypted recording + bell notice.
    let (status, created) = call_api(
        &test.app,
        "POST",
        "",
        &pm_bearer,
        Some(json!({ "lead_id": lead_id })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let room = room_name(&test.pool, call_id).await;

    let (status, _) = join(&test.app, &pm_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);
    wait_for_events(&test.pool, call_id, "video_call.ringing", 1).await;
    let (status, _) = join(&test.app, &lead_bearer, call_id).await;
    assert_eq!(status, StatusCode::OK);

    let now = Utc::now();
    lifecycle::record_join(&test.state, call_id, pm, "PA_conv_pm", now)
        .await
        .unwrap();
    lifecycle::record_join(&test.state, call_id, lead_user, "PA_conv_lead", now)
        .await
        .unwrap();
    let (_rec_id, _storage_key, blob_path) =
        upload_consented_recording(&test, call_id, &pm_bearer, &lead_bearer).await;

    // Keep one lead video_call notification row to verify conversion updates its patient_id too.
    let notif_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM user_notifications WHERE entity_type = 'video_call' AND entity_id = $1 LIMIT 1",
    )
    .bind(call_id)
    .fetch_one(&test.pool)
    .await
    .unwrap();

    // 2. Convert lead -> patient via real /api/v1/leads/{id}/convert.
    seed_complete_lead_onboarding_for_conversion(&test.pool, lead_id, pm).await;
    let (status, converted) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/convert"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{converted}");
    let patient_id = uuid_of(&converted, "patient_id");

    // Verify video_calls.patient_id and user_notifications.patient_id were backfilled!
    let call_patient_id: Option<Uuid> =
        sqlx::query_scalar("SELECT patient_id FROM video_calls WHERE id = $1")
            .bind(call_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(call_patient_id, Some(patient_id));
    let notif_patient_id: Option<Uuid> =
        sqlx::query_scalar("SELECT patient_id FROM user_notifications WHERE id = $1")
            .bind(notif_id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(notif_patient_id, Some(patient_id));

    // 3. Art. 15 export (both staff and patient portal) includes the pre-conversion lead call
    // without leaking the room name.
    let (status, staff_export) = api_json(
        &test.app,
        "GET",
        &format!("/api/v1/admin/compliance/patient/{patient_id}/export?format=json"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{staff_export}");
    let exported_calls = staff_export["video_calls"].as_array().expect("video_calls");
    assert_eq!(exported_calls.len(), 1, "{staff_export}");
    assert!(!staff_export.to_string().contains(&room));

    let (status, portal_export) = api_json(
        &test.app,
        "GET",
        "/api/v1/me/export?format=json",
        &lead_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portal_export}");
    assert_eq!(
        portal_export["video_calls"].as_array().unwrap().len(),
        1,
        "{portal_export}"
    );
    assert!(!portal_export.to_string().contains(&room));

    // 4. GDPR Art. 17 erasure deletes the pre-conversion call, recording blob, and LiveKit room!
    sqlx::query("UPDATE orders SET status = 'completed' WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&test.pool)
        .await
        .unwrap();

    let (status, pr) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/admin/compliance/patient/{patient_id}/privacy-requests"),
        &ceo_bearer,
        Some(json!({
            "request_type": "erasure",
            "source": "admin_intake",
            "reason": "Synthetic Plan 4 converted lead erasure"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{pr}");
    let req_id = uuid_of(&pr, "id");

    let (status, _) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/admin/compliance/privacy-requests/{req_id}/review"),
        &ceo_bearer,
        Some(json!({ "action": "approve" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, exec) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/admin/compliance/privacy-requests/{req_id}/execute"),
        &ceo_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{exec}");
    assert_eq!(exec["execution"]["removed_video_calls"], json!(1), "{exec}");

    let remaining_calls: i64 = sqlx::query_scalar("SELECT count(*) FROM video_calls WHERE id = $1")
        .bind(call_id)
        .fetch_one(&test.pool)
        .await
        .unwrap();
    assert_eq!(remaining_calls, 0);
    assert!(
        !blob_path.exists(),
        "Art. 17 erasure must remove pre-conversion lead recording blob"
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .iter()
            .any(|c| c["room"] == room),
        "Art. 17 erasure must delete live LiveKit room {room}"
    );
}

#[tokio::test]
async fn lead_delete_and_retention_purge_wipe_calls_recordings_blobs_and_livekit_rooms() {
    let Some(test) = video_test().await else {
        return;
    };
    let (pm, pm_bearer) = colleague(&test, "lead-purge", "patient_manager").await;

    // Helper closure to spin up a lead with an open recorded video call.
    let setup_recorded_lead_call = |prefix: &'static str| {
        let test = &test;
        let pm_bearer = &pm_bearer;
        async move {
            let (lead_id, lead_user, lead_bearer) =
                seed_adult_lead_with_login(test, pm_bearer, prefix).await;
            let (status, created) = call_api(
                &test.app,
                "POST",
                "",
                pm_bearer,
                Some(json!({ "lead_id": lead_id })),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{created}");
            let call_id = call_id_of(&created);
            let room = room_name(&test.pool, call_id).await;
            let (status, _) = join(&test.app, pm_bearer, call_id).await;
            assert_eq!(status, StatusCode::OK);
            wait_for_events(&test.pool, call_id, "video_call.ringing", 1).await;
            let (status, _) = join(&test.app, &lead_bearer, call_id).await;
            assert_eq!(status, StatusCode::OK);
            let now = Utc::now();
            lifecycle::record_join(&test.state, call_id, pm, &format!("PA_{prefix}_pm"), now)
                .await
                .unwrap();
            lifecycle::record_join(
                &test.state,
                call_id,
                lead_user,
                &format!("PA_{prefix}_lead"),
                now,
            )
            .await
            .unwrap();
            let (rec_id, _key, blob) =
                upload_consented_recording(test, call_id, pm_bearer, &lead_bearer).await;
            (lead_id, call_id, rec_id, room, blob)
        }
    };

    // 1. Manual failed-flow delete (`POST /api/v1/leads/{id}/failed-flow` resolution = "delete").
    let (del_lead, del_call, del_rec, del_room, del_blob) =
        setup_recorded_lead_call("manual-del").await;
    let (status, res) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/leads/{del_lead}/failed-flow"),
        &pm_bearer,
        Some(json!({ "resolution": "delete", "reason": "no_response" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");

    for (label, sql, id) in [
        (
            "video_calls",
            "SELECT count(*) FROM video_calls WHERE id = $1",
            del_call,
        ),
        (
            "video_call_recordings",
            "SELECT count(*) FROM video_call_recordings WHERE id = $1",
            del_rec,
        ),
        (
            "user_notifications",
            "SELECT count(*) FROM user_notifications WHERE entity_type = 'video_call' AND entity_id = $1",
            del_call,
        ),
    ] {
        let count: i64 = sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(&test.pool)
            .await
            .unwrap();
        assert_eq!(count, 0, "manual delete must remove {label}");
    }
    assert!(
        !del_blob.exists(),
        "manual lead delete must remove encrypted .enc blob"
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .iter()
            .any(|c| c["room"] == del_room),
        "manual lead delete must tear down live LiveKit room {del_room}"
    );

    // 2. 180-day archived retention purge (`auto_purge_stale_archived`).
    let (arch_lead, arch_call, arch_rec, arch_room, arch_blob) =
        setup_recorded_lead_call("arch-purge").await;
    let (status, res) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/leads/{arch_lead}/failed-flow"),
        &pm_bearer,
        Some(json!({ "resolution": "archive", "reason": "no_response" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");

    // Backdate archived age > 180 days and record a prior retention warning so
    // auto_purge_stale_archived picks up this archived lead.
    sqlx::query(
        "UPDATE leads
         SET failed_processed_at = now() - interval '200 days',
             status_changed_at = now() - interval '200 days',
             updated_at = now() - interval '200 days'
         WHERE id = $1",
    )
    .bind(arch_lead)
    .execute(&test.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO lead_archived_retention_warnings (lead_id, warned_at)
         VALUES ($1, now() - interval '10 days')
         ON CONFLICT (lead_id) DO UPDATE SET warned_at = EXCLUDED.warned_at",
    )
    .bind(arch_lead)
    .execute(&test.pool)
    .await
    .unwrap();

    let report = auto_purge_stale_archived(&test.state).await.unwrap();
    assert!(report.anonymized >= 1, "{report:?}");

    let remaining_calls: i64 = sqlx::query_scalar("SELECT count(*) FROM video_calls WHERE id = $1")
        .bind(arch_call)
        .fetch_one(&test.pool)
        .await
        .unwrap();
    assert_eq!(remaining_calls, 0);
    let remaining_recs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM video_call_recordings WHERE id = $1")
            .bind(arch_rec)
            .fetch_one(&test.pool)
            .await
            .unwrap();
    assert_eq!(remaining_recs, 0);
    assert!(
        !arch_blob.exists(),
        "archived retention purge must remove encrypted .enc blob"
    );
    assert!(
        test.livekit
            .calls("DeleteRoom")
            .iter()
            .any(|c| c["room"] == arch_room),
        "archived retention purge must delete live LiveKit room {arch_room}"
    );
}

#[tokio::test]
async fn appointment_call_route_answers_503_when_video_is_not_configured() {
    let Some(suite) = support::suite_context(TEST_SECRET).await else {
        return;
    };
    let ceo_bearer = sign_in(&suite.pool, suite.admin_id, "ceo").await;
    let (status, body) = call_api(
        &suite.app,
        "POST",
        &format!("/appointments/{}", Uuid::new_v4()),
        &ceo_bearer,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "video_not_configured");
}

// ===========================================================================
// Lifecycle fixes of 2026-12-22
// ===========================================================================

/// The people told that the patient waits, and those of them who can open the
/// call from the notice (its participants).
async fn told_about_waiting(test: &VideoTest, call_id: Uuid) -> Vec<Uuid> {
    let mut told: Vec<Uuid> = call_notices(&test.pool, call_id)
        .await
        .into_iter()
        .filter(|notice| notice.kind == "video_call_patient_waiting")
        .map(|notice| notice.user_id)
        .collect();
    told.sort();
    let invited: Vec<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM video_call_participants WHERE call_id = $1")
            .bind(call_id)
            .fetch_all(&test.pool)
            .await
            .unwrap();
    assert!(told.iter().all(|user| invited.contains(user)), "{told:?}");
    told
}

async fn open_waiting_room(test: &VideoTest, bearer: &str, apt_id: Uuid) -> Uuid {
    let path = format!("/appointments/{apt_id}");
    let (status, call) = call_api(&test.app, "POST", &path, bearer, None, None).await;
    assert!(status.is_success(), "{status} {call}");
    call_id_of(&call)
}

#[tokio::test]
async fn a_waiting_patient_without_owner_reaches_the_author_or_the_managers() {
    let Some(test) = video_test().await else {
        return;
    };
    let case = patient_case(&test, "wait-no-owner").await;
    let (author, _) = colleague(&test, "wait-no-owner", "patient_manager").await;
    seed_patient_assignment(&test.pool, case.patient, author, test.admin_id).await;
    // Assigned, but no role that talks with patients.
    let (billing, _) = colleague(&test, "wait-no-owner", "billing").await;
    seed_patient_assignment(&test.pool, case.patient, billing, test.admin_id).await;
    let mut appointments = Vec::new();
    for slot in [berlin_slot(2, 4), berlin_slot(5, 7), berlin_slot(8, 10)] {
        let (status, apt) = create_appointment_via_api(
            &test.app,
            &case.manager_bearer,
            case.patient,
            "non_medical",
            Some(&slot),
            false,
            true,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{apt}");
        appointments.push(uuid_of(&apt, "id"));
    }
    // As a series booking leaves them: no owner, only the author.
    for (apt_id, created_by) in [
        (appointments[0], author),
        (appointments[1], billing),
        (appointments[2], author),
    ] {
        sqlx::query(
            "UPDATE appointments SET owner_user_id = NULL, interpreter_id = NULL, created_by = $2
             WHERE id = $1",
        )
        .bind(apt_id)
        .bind(created_by)
        .execute(&test.pool)
        .await
        .unwrap();
    }

    let call_id = open_waiting_room(&test, &case.portal_bearer, appointments[0]).await;
    assert_eq!(told_about_waiting(&test, call_id).await, vec![author]);

    // The author may not take part: every assigned manager is told.
    let mut managers = vec![author, case.manager];
    managers.sort();
    let call_id = open_waiting_room(&test, &case.portal_bearer, appointments[1]).await;
    assert_eq!(told_about_waiting(&test, call_id).await, managers);

    // The author's account is off; later the appointment gets an owner, and
    // opening the same waiting room again reaches them too.
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(author)
        .execute(&test.pool)
        .await
        .unwrap();
    let call_id = open_waiting_room(&test, &case.portal_bearer, appointments[2]).await;
    assert_eq!(told_about_waiting(&test, call_id).await, vec![case.manager]);
    let (owner, _) = colleague(&test, "wait-no-owner", "concierge").await;
    sqlx::query("UPDATE appointments SET owner_user_id = $2 WHERE id = $1")
        .bind(appointments[2])
        .bind(owner)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(
        open_waiting_room(&test, &case.portal_bearer, appointments[2]).await,
        call_id
    );
    let mut told = vec![case.manager, owner];
    told.sort();
    assert_eq!(told_about_waiting(&test, call_id).await, told);
}

#[tokio::test]
async fn converting_the_lead_during_the_call_switches_to_the_patients_rules() {
    let Some(test) = video_test().await else {
        return;
    };
    let (pm, pm_bearer) = colleague(&test, "lead-live", "patient_manager").await;
    let (sales, sales_bearer) = colleague(&test, "lead-live", "sales").await;
    let (lead_id, lead_user, lead_bearer) =
        seed_adult_lead_with_login(&test, &pm_bearer, "lead-live").await;
    let (status, created) = call_api(
        &test.app,
        "POST",
        "",
        &pm_bearer,
        Some(json!({ "lead_id": lead_id, "user_ids": [lead_user, sales] })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let call_id = call_id_of(&created);
    let room = room_name(&test.pool, call_id).await;
    let people = [
        (pm, &pm_bearer, "PA_live_pm"),
        (sales, &sales_bearer, "PA_live_sales"),
        (lead_user, &lead_bearer, "PA_live_lead"),
    ];
    for (user, bearer, session) in people {
        let (status, body) = join(&test.app, bearer, call_id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        lifecycle::record_join(&test.state, call_id, user, session, Utc::now())
            .await
            .unwrap();
    }
    test.livekit.set_room(
        &room,
        &[
            (pm, "PA_live_pm"),
            (sales, "PA_live_sales"),
            (lead_user, "PA_live_lead"),
        ],
    );

    seed_complete_lead_onboarding_for_conversion(&test.pool, lead_id, pm).await;
    let (status, converted) = api_json(
        &test.app,
        "POST",
        &format!("/api/v1/leads/{lead_id}/convert"),
        &pm_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{converted}");
    let patient_id = uuid_of(&converted, "patient_id");
    // A second guardian of the same patient is in the call as well.
    let (guardian, guardian_bearer) = colleague(&test, "lead-live", "patient").await;
    sqlx::query(
        "INSERT INTO video_call_participants (call_id, user_id, invited_by) VALUES ($1, $2, $3)",
    )
    .bind(call_id)
    .bind(guardian)
    .bind(pm)
    .execute(&test.pool)
    .await
    .unwrap();

    let read = |bearer: String| {
        let app = test.app.clone();
        async move {
            call_api(&app, "GET", &format!("/{call_id}"), &bearer, None, None)
                .await
                .0
        }
    };
    assert_eq!(read(pm_bearer.clone()).await, StatusCode::OK);
    assert_eq!(read(lead_bearer.clone()).await, StatusCode::OK);
    // No link to the patient, no call; a link opens it.
    assert_eq!(read(guardian_bearer.clone()).await, StatusCode::NOT_FOUND);
    seed_patient_assignment(&test.pool, patient_id, guardian, pm).await;
    assert_eq!(read(guardian_bearer.clone()).await, StatusCode::OK);
    // Sales saw the lead, not the patient.
    assert_eq!(read(sales_bearer.clone()).await, StatusCode::NOT_FOUND);

    let outcome = reconcile::reconcile_open_calls(&test.state, Utc::now()).await;
    assert_eq!(outcome.participants_removed, 1, "{outcome:?}");
    let present: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM video_call_presence WHERE call_id = $1 AND left_at IS NULL",
    )
    .bind(call_id)
    .fetch_all(&test.pool)
    .await
    .unwrap();
    assert_eq!(users(&present), users(&[pm, lead_user]));

    // An interpreter with patient access but no right to leads had no access
    // to this call before and gets none by the conversion.
    let (interpreter, _) = colleague(&test, "lead-live", "interpreter").await;
    seed_patient_assignment(&test.pool, patient_id, interpreter, pm).await;
    let (status, refused) = call_api(
        &test.app,
        "POST",
        &format!("/{call_id}/participants"),
        &pm_bearer,
        Some(json!({ "user_id": interpreter })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // A closed cabinet ends it for both sides.
    sqlx::query("INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)")
        .bind(patient_id)
        .bind(pm)
        .execute(&test.pool)
        .await
        .unwrap();
    assert_eq!(read(pm_bearer).await, StatusCode::NOT_FOUND);
    assert_eq!(read(lead_bearer).await, StatusCode::NOT_FOUND);
}
