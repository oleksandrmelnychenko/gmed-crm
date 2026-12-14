use super::*;

pub(super) async fn list_my_lead_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(response) = require_patient(&auth) {
        return response;
    }
    let leads = match accessible_leads(&state.db, auth.user_id).await {
        Ok(leads) => leads,
        Err(error) => return internal(error, "list requests"),
    };
    let own_access_closed = match own_login_closed(&state.db, auth.user_id, None).await {
        Ok(closed) => closed,
        Err(error) => return internal(error, "check the minor's own login"),
    };
    if own_access_closed {
        notify_parents_access_missing(&state, auth.user_id).await;
    }
    let guardian_access_ended = match guardian_access_ended(&state.db, auth.user_id).await {
        Ok(ended) => ended,
        Err(error) => return internal(error, "check the parents' access"),
    };
    let request_archived = leads.is_empty()
        && match request_archived(&state.db, auth.user_id).await {
            Ok(archived) => archived,
            Err(error) => return internal(error, "check archived requests"),
        };
    let mut requests = Vec::with_capacity(leads.len());
    for (lead_id, kind) in leads {
        match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => requests.push(payload),
            Err(error) => return internal(error, "load request"),
        }
    }
    Json(json!({
        "requests": requests,
        "own_access_closed": own_access_closed,
        "guardian_access_ended": guardian_access_ended.is_some(),
        "guardian_access_ended_reason": guardian_access_ended,
        "request_archived": request_archived,
    }))
    .into_response()
}

pub(super) async fn request_archived(
    db: &gmed_db::DbPool,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS (
                   SELECT 1 FROM leads l
                   WHERE l.portal_user_id = $1 AND {ARCHIVED_LEAD_SQL}
               )
               OR EXISTS (
                   SELECT 1 FROM lead_portal_access a
                   JOIN leads l ON l.id = a.lead_id
                   WHERE a.user_id = $1 AND a.kind = 'guardian'
                     AND {ARCHIVED_LEAD_SQL}
               )"#
    )))
    .bind(user_id)
    .fetch_one(db)
    .await
}

pub(super) async fn guardian_access_ended(
    db: &gmed_db::DbPool,
    user_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT CASE
               WHEN EXISTS (
                   SELECT 1 FROM lead_portal_access a
                   JOIN leads l ON l.id = a.lead_id
                   WHERE a.user_id = $1
                     AND a.kind = 'guardian'
                     AND {GUARDIAN_ACCESS_OR_CAME_OF_AGE_SQL}
                     AND l.date_of_birth IS NOT NULL
                     AND {PORTAL_LEAD_SQL}
                     AND NOT {OWN_LOGIN_CLOSED_SQL}
               ) THEN 'came_of_age'
               ELSE (
                   SELECT a.revoked_reason FROM lead_portal_access a
                   JOIN leads l ON l.id = a.lead_id
                   WHERE a.user_id = $1
                     AND a.kind = 'guardian'
                     AND a.revoked_at IS NOT NULL
                     AND {PORTAL_LEAD_SQL}
                     AND NOT EXISTS (
                         SELECT 1 FROM lead_portal_access other
                         WHERE other.user_id = a.user_id AND other.lead_id = a.lead_id
                           AND other.revoked_at IS NULL
                     )
                   ORDER BY a.revoked_at DESC
                   LIMIT 1
               )
           END"#
    )))
    .bind(user_id)
    .fetch_one(db)
    .await
}

pub(super) const GUARDIAN_ACCESS_OR_CAME_OF_AGE_SQL: &str = r#"(
    a.revoked_at IS NULL
    OR (a.revoked_by IS NULL AND a.revoked_reason = 'patient_came_of_age'))"#;

pub(super) async fn notify_parents_access_missing(state: &AppState, user_id: Uuid) {
    let leads: Vec<Uuid> = match sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id FROM leads l
           WHERE l.portal_user_id = $1
             AND {PORTAL_LEAD_SQL}
             AND {OWN_LOGIN_CLOSED_SQL}
             AND NOT EXISTS (
                 SELECT 1 FROM lead_portal_access a
                 WHERE a.lead_id = l.id AND a.kind = 'guardian' AND a.revoked_at IS NULL
             )
             AND NOT EXISTS (
                 SELECT 1 FROM user_notifications n
                 WHERE n.entity_type = 'lead' AND n.entity_id = l.id
                   AND n.kind = 'lead_portal_minor'
                   AND n.created_at >= COALESCE((
                       SELECT max(a.revoked_at) FROM lead_portal_access a
                       WHERE a.lead_id = l.id AND a.kind = 'guardian'
                   ), '-infinity'::timestamptz)
             )"#
    )))
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(leads) => leads,
        Err(error) => {
            tracing::warn!(%error, "find minors without parents' access");
            return;
        }
    };
    for lead_id in leads {
        notify_lead_staff_once(
            state,
            lead_id,
            "lead_portal_minor",
            "Patient is under 18: issue the parents' access",
            "The patient signed in with the own login, but is under 18. A minor has no own login; issue access to a parent or legal guardian.",
            false,
        )
        .await;
    }
}

pub(super) async fn get_my_lead_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let kind = match my_lead_access(&state, lead_id, auth.user_id).await {
        Ok(Some(kind)) => kind,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "resolve request"),
    };
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(super) async fn update_my_personal_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(patch): Json<PersonalDataPatch>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, row) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    if let Some(refusal) =
        after_send_refusal(&mut tx, lead_id, auth.user_id, AfterSend::Closed).await
    {
        return refusal;
    }
    let current = PersonalData::from_row(&row);
    let today = crate::app_time::today();
    let next = match apply_personal_data_patch(&current, &patch, today) {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    if patch.date_of_birth.is_some()
        && ((kind == AccessKind::Guardian
            && current.date_of_birth.is_some()
            && next.date_of_birth != current.date_of_birth)
            || (kind == AccessKind::Guardian
                && !crate::routes::leads::is_minor_on(next.date_of_birth, today))
            || (current.date_of_birth.is_some() && next.date_of_birth.is_none()))
    {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dob_staff_only",
            "Ask GMED to correct this date of birth",
            json!({ "field": "date_of_birth" }),
        );
    }
    if kind == AccessKind::Own
        && next.date_of_birth != current.date_of_birth
        && crate::routes::leads::is_minor_on(next.date_of_birth, today)
    {
        drop(tx);
        notify_lead_staff_once(
            &state,
            lead_id,
            "lead_portal_minor",
            "Patient is under 18: issue the parents' access",
            "The patient entered a date of birth under 18 in the portal. A minor has no own login; issue access to a parent or legal guardian.",
            true,
        )
        .await;
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "minor_needs_guardian",
            "Under 18 the parents or the legal guardian fill in the request",
            json!({ "field": "date_of_birth" }),
        );
    }
    let changed = changed_fields(&current, &next);
    if changed.is_empty() {
        drop(tx);
        return match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => internal(error, "load request"),
        };
    }

    let now = match portal_update_time(&mut tx).await {
        Ok(now) => now,
        Err(error) => return internal(error, "read portal update time"),
    };
    let mut markers = Map::new();
    for field in &changed {
        markers.insert(
            field.to_string(),
            json!({
                "at": now,
                "by": auth.user_id,
                "kind": kind.as_str(),
                "hash": value_marker(lead_id, field, next.value(field).as_deref()),
            }),
        );
    }
    let citizenships_changed = changed.contains(&"citizenships");
    if let Err(error) = sqlx::query(
        r#"UPDATE leads
           SET first_name = $2,
               middle_name = $3,
               last_name = $4,
               date_of_birth = $5,
               legal_sex = $6,
               citizenships = $7,
               address_supplement = $21,
               street_address = $8,
               zip_code = $9,
               city = $10,
               country = $11,
               phone = $12,
               primary_language = $13,
               has_insurance = $16,
               insurance_type = $17,
               insurance_provider = $18,
               insurance_number = $19,
               insurance_covers_germany = $20,
               -- `citizenships` is the one source: the legacy single
               -- registration country goes once the list is written.
               wizard_state = CASE
                   WHEN $14 THEN wizard_state - 'registration_country'
                   ELSE wizard_state
               END,
               portal_field_updates = portal_field_updates || $15::jsonb,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(&next.first_name)
    .bind(&next.middle_name)
    .bind(&next.last_name)
    .bind(next.date_of_birth)
    .bind(&next.legal_sex)
    .bind(&next.citizenships)
    .bind(&next.street_address)
    .bind(&next.zip_code)
    .bind(&next.city)
    .bind(&next.country)
    .bind(&next.phone)
    .bind(&next.primary_language)
    .bind(citizenships_changed)
    .bind(Value::Object(markers))
    .bind(next.has_insurance)
    .bind(&next.insurance_type)
    .bind(&next.insurance_provider)
    .bind(&next.insurance_number)
    .bind(&next.insurance_covers_germany)
    .bind(&next.address_supplement)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "update personal data");
    }
    let renamed_login = if changed.contains(&"first_name") || changed.contains(&"last_name") {
        match crate::routes::lead_portal_account::sync_name_in_tx(&mut tx, lead_id).await {
            Ok(synced) => synced,
            Err(error) => return internal(error, "sync login name"),
        }
    } else {
        None
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_update_personal_data",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "fields": changed, "access_kind": kind.as_str() }),
        ),
    )
    .await
    {
        return internal(error, "audit personal data");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit personal data");
    }
    if let Some(user_id) = renamed_login {
        crate::realtime::publish_user_profile_event(
            &state,
            Some(auth.user_id),
            user_id,
            json!({ "change": "name", "source": "lead", "lead_id": lead_id }),
        )
        .await;
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "personal_data", "fields": changed, "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(super) async fn update_my_payer(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(mut body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let mask = crate::risk::cabinet::take_keys(&mut body, &crate::risk::cabinet::ORGANISATION_KEYS);
    let payer_replacement_confirmed = body
        .as_object_mut()
        .and_then(|object| object.remove(lead_invoice_recipient::PAYER_REPLACEMENT_CONFIRMED_KEY))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let input: PortalPayerInput = match serde_json::from_value(body) {
        Ok(input) => input,
        Err(error) => {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_body",
                &error.to_string(),
                json!({}),
            );
        }
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, lead) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    if let Some(refusal) =
        after_send_refusal(&mut tx, lead_id, auth.user_id, AfterSend::FollowUp).await
    {
        return refusal;
    }
    if input.payer_kind.trim() == lead_payer::PAYER_KIND_SELF
        && crate::routes::leads::is_minor_on(
            PersonalData::from_row(&lead).date_of_birth,
            crate::app_time::today(),
        )
    {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payer_kind_invalid",
            "A minor's payer must be a parent or another adult",
            json!({ "field": "payer_kind" }),
        );
    }
    let declared = match lead_payer::load_declaration(&mut tx, lead_id).await {
        Ok(declared) => declared,
        Err(error) => return internal(error, "load payer"),
    };
    let own_account_after_payer = match crate::routes::lead_payer_link::answered_by_payer(
        &mut tx,
        lead_id,
        declared.as_ref(),
    )
    .await
    {
        Ok(false) => false,
        Ok(true) if input.answers_own_account() => true,
        Ok(true) => {
            return coded(
                StatusCode::CONFLICT,
                "payer_answered_by_payer",
                "The payer has answered through its own link; GMED changes the payer",
                json!({}),
            );
        }
        Err(error) => return internal(error, "load payer"),
    };
    let sent_by_client = kind != AccessKind::Staff
        && match request_sent(&mut tx, lead_id).await {
            Ok(sent) => sent,
            Err(error) => return internal(error, "check the sent request"),
        };
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return internal(error, "load contracting parents"),
        };
    let replacement_guarded = !payer_replacement_confirmed
        && !own_account_after_payer
        && declared
            .as_ref()
            .is_some_and(lead_payer::Declaration::is_third_party)
        && match crate::routes::lead_payer_link::payer_has_records(&mut tx, lead_id).await {
            Ok(recorded) => recorded,
            Err(error) => return internal(error, "load payer records"),
        };
    let saved = if own_account_after_payer {
        lead_payer::save_own_account_from_portal(&mut tx, lead_id, auth.user_id, &input).await
    } else {
        lead_payer::save_from_portal(
            &mut tx,
            lead_id,
            auth.user_id,
            kind.as_str(),
            &input,
            crate::app_time::today(),
        )
        .await
    };
    let saved = match saved {
        Ok(saved) => saved,
        Err(PortalPayerError::Invalid { code, field }) => {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                "Invalid payer data",
                json!({ "field": field }),
            );
        }
        Err(PortalPayerError::Database(error)) => return internal(error, "save payer"),
    };
    if replacement_guarded && let (Some(before), Some(after)) = (declared.as_ref(), saved.as_ref())
    {
        match crate::routes::lead_payer_link::names_another_payer(&mut tx, lead_id, before, after)
            .await
        {
            Ok(false) => {}
            Ok(true) => {
                return coded(
                    StatusCode::CONFLICT,
                    lead_invoice_recipient::PAYER_REPLACEMENT_UNCONFIRMED,
                    "Another payer is on file; replacing it needs a confirmation",
                    json!({}),
                );
            }
            Err(error) => return internal(error, "compare payers"),
        }
    }
    if saved.is_some()
        && let Err(error) =
            lead_invoice_recipient::follow_paying_parent(&mut tx, lead_id, auth.user_id).await
    {
        return internal(error, "invoice follows the paying parent");
    }
    if let Err(error) = lead_payer::outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        return internal(error, "outdate framework contract");
    }
    if sent_by_client
        && saved.as_ref().is_some_and(|after| {
            declared
                .as_ref()
                .is_none_or(|before| !payer_answer_open_after_send(before, after))
        })
    {
        return request_already_sent();
    }
    let mask_changed = if own_account_after_payer {
        Vec::new()
    } else {
        match crate::risk::cabinet::save_organisation_mask(&mut tx, lead_id, &mask).await {
            Ok(Ok(changed)) => changed,
            Ok(Err(error)) => return error.into_response(),
            Err(error) => return internal(error, "save organisation"),
        }
    };
    if sent_by_client && !mask_changed.is_empty() {
        return request_already_sent();
    }
    if !mask_changed.is_empty()
        && let Err(error) = crate::risk::cabinet::audit_keys(
            &mut tx,
            "lead_portal_update_payer_organisation",
            auth.user_id,
            lead_id,
            &mask_changed,
            kind.as_str(),
        )
        .await
    {
        return internal(error, "audit organisation");
    }
    let synced = match lead_invoice_recipient::audit_section_seven_change(
        &mut tx,
        lead_id,
        declared.as_ref(),
        auth.user_id,
        kind.as_str(),
    )
    .await
    {
        Ok(synced) => synced,
        Err(error) => return internal(error, "derive invoice recipient"),
    };
    let mut markers = Map::new();
    if !synced.is_empty() {
        match billing_marker(&mut tx, lead_id, auth.user_id, kind).await {
            Ok(Some(marker)) => {
                markers.insert(BILLING_MARKER.to_string(), marker);
            }
            Ok(None) => {}
            Err(error) => return internal(error, "load payer"),
        }
    }
    let Some(declaration) = saved else {
        if !mask_changed.is_empty() || !synced.is_empty() {
            if let Err(error) = sqlx::query(
                r#"UPDATE leads
                       SET portal_field_updates = portal_field_updates || $2::jsonb,
                           updated_at = now()
                       WHERE id = $1"#,
            )
            .bind(lead_id)
            .bind(Value::Object(markers))
            .execute(&mut *tx)
            .await
            {
                return internal(error, "mark billing");
            }
            if let Err(error) = tx.commit().await {
                return internal(error, "commit organisation");
            }
            crate::realtime::publish_lead_event(
                &state,
                Some(auth.user_id),
                "lead.portal_updated",
                lead_id,
                json!({ "change": "payer", "access_kind": kind.as_str() }),
            )
            .await;
        } else {
            drop(tx);
        }
        return match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => internal(error, "load request"),
        };
    };
    let now = match portal_update_time(&mut tx).await {
        Ok(now) => now,
        Err(error) => return internal(error, "read portal update time"),
    };
    let own_interest_only = declared
        .as_ref()
        .is_some_and(|before| only_own_interest_changed(before, &declaration));
    let previous_payer_update = if own_interest_only {
        match previous_marker(&mut tx, lead_id, PAYER_MARKER).await {
            Ok(previous) => previous,
            Err(error) => return internal(error, "load payer marker"),
        }
    } else {
        None
    };
    let payer_hash = value_marker(
        lead_id,
        PAYER_MARKER,
        Some(&lead_payer::portal_marker_value(&declaration)),
    );
    match previous_payer_update {
        Some(mut previous) => {
            previous["hash"] = json!(payer_hash);
            markers.insert(PAYER_MARKER.to_string(), previous);
            let mut statements_marker = json!({
                "at": now,
                "by": auth.user_id,
                "kind": kind.as_str(),
                "hash": value_marker(lead_id, STATEMENTS_MARKER, Some(&format!("own_account|{now}"))),
            });
            if let Err(error) = add_field_times(
                &mut tx,
                lead_id,
                STATEMENTS_MARKER,
                &mut statements_marker,
                &["acts_on_own_account"],
                now,
            )
            .await
            {
                return internal(error, "load statements marker");
            }
            markers.insert(STATEMENTS_MARKER.to_string(), statements_marker);
        }
        None => {
            markers.insert(
                PAYER_MARKER.to_string(),
                json!({
                    "at": now,
                    "by": auth.user_id,
                    "kind": kind.as_str(),
                    "hash": payer_hash,
                }),
            );
        }
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE leads
           SET portal_field_updates = portal_field_updates || $2::jsonb, updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(Value::Object(markers))
    .execute(&mut *tx)
    .await
    {
        return internal(error, "mark payer");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit payer");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "payer", "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(super) async fn update_my_billing(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(mut body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let invalid = |field: &str, message: &str| {
        coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_field",
            message,
            json!({ "field": field }),
        )
    };
    let block_c = crate::risk::cabinet::take_keys(&mut body, &crate::risk::cabinet::BLOCK_C_KEYS);
    let recipient_expected = body
        .as_object_mut()
        .and_then(|object| object.remove(lead_invoice_recipient::RECIPIENT_EXPECTED_KEY));
    let payer_replacement_confirmed = body
        .as_object_mut()
        .and_then(|object| object.remove(lead_invoice_recipient::PAYER_REPLACEMENT_CONFIRMED_KEY))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let recipient_body =
        crate::risk::cabinet::take_keys(&mut body, &lead_invoice_recipient::RECIPIENT_KEYS);
    let patch = match PortalBillingPatch::parse(&body) {
        Ok(patch) => patch,
        Err(PortalBillingError::Invalid { field, message }) => return invalid(&field, message),
        Err(_) => return invalid("body", "The body could not be read"),
    };
    let sections_sent = body.as_object().is_none_or(|object| !object.is_empty());
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, _) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let payer = match lead_payer::load_declaration(&mut tx, lead_id).await {
        Ok(payer) => payer,
        Err(error) => return internal(error, "load payer"),
    };
    let representation = match lead_representatives::load(&mut tx, lead_id).await {
        Ok(representation) => representation.unwrap_or_default(),
        Err(error) => return internal(error, "load representation"),
    };
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return internal(error, "load contracting parents"),
        };
    let route_by = payment_route_by(
        payer.as_ref(),
        &representation.representation,
        route_caller(kind, auth.user_id),
    );
    let sent_with_save =
        match refused_after_send(&mut tx, lead_id, auth.user_id, AfterSend::FollowUp).await {
            Ok(outside_follow_up) => outside_follow_up,
            Err(error) => return internal(error, "check the sent request"),
        };
    if sent_with_save && !(route_by == PaymentRouteBy::Guardian && recipient_body.is_empty()) {
        return request_already_sent();
    }
    if !block_c.is_empty() {
        if payer.is_none() {
            return coded(
                StatusCode::CONFLICT,
                "payer_not_declared",
                "Please answer who pays first",
                json!({}),
            );
        }
        if !route_by.asks() {
            return coded(
                StatusCode::CONFLICT,
                "payment_route_by_payer",
                "The payer states the payment route; the cabinet does not ask for it",
                json!({}),
            );
        }
    }
    let saved = if !sections_sent {
        Ok(None)
    } else {
        lead_payer::save_billing_from_portal(
            &mut tx,
            lead_id,
            auth.user_id,
            kind.as_str(),
            &patch,
            route_by,
        )
        .await
    };
    let saved = match saved {
        Ok(saved) => saved,
        Err(PortalBillingError::Invalid { field, message }) => return invalid(&field, message),
        Err(PortalBillingError::RouteByPayer) => {
            return coded(
                StatusCode::CONFLICT,
                "payment_route_by_payer",
                "The payer states the payment route; the cabinet does not ask for it",
                json!({}),
            );
        }
        Err(PortalBillingError::NotDeclared) => {
            return coded(
                StatusCode::CONFLICT,
                "payer_not_declared",
                "Please answer who pays first",
                json!({}),
            );
        }
        Err(PortalBillingError::Database(error)) => return internal(error, "save billing"),
    };
    let block_c_changed = match crate::risk::cabinet::save_block_c(&mut tx, lead_id, &block_c).await
    {
        Ok(Ok(changed)) => changed,
        Ok(Err(error)) => return error.into_response(),
        Err(error) => return internal(error, "save payment route"),
    };
    if !block_c_changed.is_empty()
        && let Err(error) = crate::risk::cabinet::audit_keys(
            &mut tx,
            "lead_portal_update_payment_route_details",
            auth.user_id,
            lead_id,
            &block_c_changed,
            kind.as_str(),
        )
        .await
    {
        return internal(error, "audit payment route");
    }
    let mut recipient_marker = None;
    let mut payer_recorded = None;
    if !recipient_body.is_empty() {
        let stored = match lead_invoice_recipient::load(&mut tx, lead_id).await {
            Ok(stored) => stored,
            Err(error) => return internal(error, "load invoice recipient"),
        };
        let mut current = stored.clone().unwrap_or_default();
        let _ =
            lead_invoice_recipient::resolve_parent(&mut current, &representation.representation);
        if let Some(expected) = &recipient_expected
            && lead_invoice_recipient::recipient_changed_since(
                expected,
                stored.as_ref(),
                &current,
                &recipient_body,
            )
        {
            return coded(
                StatusCode::CONFLICT,
                "recipient_changed",
                "The invoice recipient changed meanwhile; reload the request",
                json!({}),
            );
        }
        let mut next = match lead_invoice_recipient::apply(&current, &recipient_body) {
            Ok(next) => next,
            Err(error) => return error.into_response(),
        };
        lead_invoice_recipient::default_parent_to_viewer(
            &mut next,
            &representation.representation,
            auth.user_id,
        );
        if let Err(error) =
            lead_invoice_recipient::resolve_parent(&mut next, &representation.representation)
        {
            return error.into_response();
        }
        if lead_invoice_recipient::names_the_non_paying_parent(
            &next,
            &representation.representation,
            payer.as_ref(),
        ) && let Some(paying) =
            lead_representatives::payer_same_person(&representation.representation, payer.as_ref())
        {
            next = lead_invoice_recipient::Recipient {
                recipient: Some(lead_invoice_recipient::RECIPIENT_SELF.into()),
                is_payer: Some(true),
                representative_contact_id: Some(paying),
                ..lead_invoice_recipient::Recipient::default()
            };
            let _ =
                lead_invoice_recipient::resolve_parent(&mut next, &representation.representation);
        }
        let keeps_payer = !payer_replacement_confirmed
            && lead_invoice_recipient::replaces_third_party_payer(
                &next,
                &representation.representation,
                payer.as_ref(),
            );
        if keeps_payer {
            if recipient_body
                .get("invoice_recipient_is_payer")
                .and_then(Value::as_bool)
                == Some(true)
            {
                return coded(
                    StatusCode::CONFLICT,
                    lead_invoice_recipient::PAYER_REPLACEMENT_UNCONFIRMED,
                    "Another payer is on file; replacing it needs a confirmation",
                    json!({}),
                );
            }
            if recipient_body.contains_key("invoice_recipient")
                || recipient_body.contains_key("recipient_representative_id")
            {
                next.is_payer = Some(false);
            }
        }
        let changed = lead_invoice_recipient::changed_keys(&current, &next);
        if !changed.is_empty() || stored.is_none() {
            if let Err(error) =
                lead_invoice_recipient::store(&mut tx, lead_id, &next, auth.user_id).await
            {
                return internal(error, "store invoice recipient");
            }
            if let Err(error) = crate::risk::cabinet::audit_keys(
                &mut tx,
                "lead_portal_update_invoice_recipient",
                auth.user_id,
                lead_id,
                &changed,
                kind.as_str(),
            )
            .await
            {
                return internal(error, "audit invoice recipient");
            }
            recipient_marker = Some(next.marker_value());
        }
        payer_recorded = if keeps_payer {
            None
        } else {
            match lead_invoice_recipient::record_as_payer(
                &mut tx,
                lead_id,
                auth.user_id,
                kind.as_str(),
                &next,
                &representation.representation,
                payer.as_ref(),
            )
            .await
            {
                Ok(recorded) => recorded,
                Err(error) => return internal(error, "record invoice recipient as payer"),
            }
        };
    }
    let synced = match lead_invoice_recipient::audit_section_seven_change(
        &mut tx,
        lead_id,
        payer.as_ref(),
        auth.user_id,
        kind.as_str(),
    )
    .await
    {
        Ok(synced) => synced,
        Err(error) => return internal(error, "derive invoice recipient"),
    };
    if let Err(error) = lead_payer::outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        return internal(error, "outdate framework contract");
    }
    if saved.is_none()
        && block_c_changed.is_empty()
        && recipient_marker.is_none()
        && payer_recorded.is_none()
        && synced.is_empty()
    {
        drop(tx);
        return match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => internal(error, "load request"),
        };
    }
    let mut markers = Map::new();
    if saved.is_some() || !synced.is_empty() {
        match billing_marker(&mut tx, lead_id, auth.user_id, kind).await {
            Ok(Some(mut marker)) => {
                if sent_with_save {
                    marker["sent_with_save"] = json!(true);
                }
                markers.insert(BILLING_MARKER.to_string(), marker);
            }
            Ok(None) => {}
            Err(error) => return internal(error, "load payer"),
        }
    }
    if let Some(value) = &recipient_marker {
        let now = match portal_update_time(&mut tx).await {
            Ok(now) => now,
            Err(error) => return internal(error, "read portal update time"),
        };
        markers.insert(
            INVOICE_RECIPIENT_MARKER.to_string(),
            json!({
                "at": now,
                "by": auth.user_id,
                "kind": kind.as_str(),
                "hash": value_marker(lead_id, INVOICE_RECIPIENT_MARKER, Some(value)),
            }),
        );
    }
    if let Some(declaration) = &payer_recorded {
        let now = match portal_update_time(&mut tx).await {
            Ok(now) => now,
            Err(error) => return internal(error, "read portal update time"),
        };
        markers.insert(
            PAYER_MARKER.to_string(),
            json!({
                "at": now,
                "by": auth.user_id,
                "kind": kind.as_str(),
                "hash": value_marker(
                    lead_id,
                    PAYER_MARKER,
                    Some(&lead_payer::portal_marker_value(declaration)),
                ),
            }),
        );
    }
    if !markers.is_empty()
        && let Err(error) = sqlx::query(
            r#"UPDATE leads
               SET portal_field_updates = portal_field_updates || $2::jsonb, updated_at = now()
               WHERE id = $1"#,
        )
        .bind(lead_id)
        .bind(Value::Object(markers))
        .execute(&mut *tx)
        .await
    {
        return internal(error, "mark billing");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit billing");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": BILLING_MARKER, "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnhancedDetailsPatch {
    #[serde(default, deserialize_with = "sent")]
    pub(super) funds_source: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) funds_description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) payer_funds_source: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) payer_funds_description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) occupation: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) sector: Option<Option<String>>,
}

impl EnhancedDetailsPatch {
    pub(super) fn funds(&self) -> PortalFundsPatch {
        PortalFundsPatch {
            funds_source: self.funds_source.clone(),
            funds_description: self.funds_description.clone(),
            payer_funds_source: self.payer_funds_source.clone(),
            payer_funds_description: self.payer_funds_description.clone(),
        }
    }
}

pub(crate) fn apply_profile_patch(
    current: &Identification,
    patch: &EnhancedDetailsPatch,
) -> Result<(Identification, Vec<&'static str>), FieldError> {
    let text = |value: &Option<String>| value.as_deref().unwrap_or_default().to_string();
    let mut next = current.clone();
    if let Some(value) = &patch.occupation {
        next.occupation = clean_text(&text(value), "occupation", 200)?;
    }
    if let Some(value) = &patch.sector {
        next.sector = clean_text(&text(value), "sector", 200)?;
    }
    let mut changed = Vec::new();
    if next.occupation != current.occupation {
        changed.push("occupation");
    }
    if next.sector != current.sector {
        changed.push("sector");
    }
    Ok((next, changed))
}

pub(super) async fn update_my_enhanced_details(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let invalid = |field: &str, message: &str| {
        coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_field",
            message,
            json!({ "field": field }),
        )
    };
    if let Some(unknown) = body.as_object().and_then(|object| {
        object.keys().find(|key| {
            ![
                "funds_source",
                "funds_description",
                "payer_funds_source",
                "payer_funds_description",
                "occupation",
                "sector",
            ]
            .contains(&key.as_str())
        })
    }) {
        return invalid(unknown.as_str(), "Unknown field");
    }
    let patch: EnhancedDetailsPatch = match serde_json::from_value(body) {
        Ok(patch) => patch,
        Err(_) => return invalid("body", "The body could not be read"),
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, _) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    if let Some(refusal) =
        after_send_refusal(&mut tx, lead_id, auth.user_id, AfterSend::FollowUp).await
    {
        return refusal;
    }
    let current = match load_identification(&mut *tx, lead_id).await {
        Ok((current, _)) => current,
        Err(error) => return internal(error, "load identification"),
    };
    let (statements, mut changed) = match apply_profile_patch(&current, &patch) {
        Ok(applied) => applied,
        Err(error) => return error.into_response(),
    };
    let funds = patch.funds();
    let declaration = if funds.is_empty() {
        match lead_payer::load_declaration(&mut tx, lead_id).await {
            Ok(declaration) => declaration,
            Err(error) => return internal(error, "load payer"),
        }
    } else {
        match lead_payer::save_funds_from_portal(&mut tx, lead_id, auth.user_id, &funds).await {
            Ok(Some((declaration, funds_changed))) => {
                changed.extend(funds_changed);
                Some(declaration)
            }
            Ok(None) => match lead_payer::load_declaration(&mut tx, lead_id).await {
                Ok(declaration) => declaration,
                Err(error) => return internal(error, "load payer"),
            },
            Err(PortalFundsError::Invalid { field, message }) => return invalid(field, message),
            Err(PortalFundsError::NotDeclared) => {
                return coded(
                    StatusCode::CONFLICT,
                    "payer_not_declared",
                    "Please answer who pays first",
                    json!({}),
                );
            }
            Err(PortalFundsError::NotSelf) => return payer_not_self(),
            Err(PortalFundsError::NotThirdParty) => {
                return coded(
                    StatusCode::CONFLICT,
                    "payer_not_third_party",
                    "The payer's funds are asked when another person pays",
                    json!({}),
                );
            }
            Err(PortalFundsError::Database(error)) => return internal(error, "save funds"),
        }
    };
    if changed.is_empty() {
        drop(tx);
        return match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => internal(error, "load request"),
        };
    }
    if statements != current
        && let Err(error) = store_identification(&mut tx, lead_id, &statements, auth.user_id).await
    {
        return internal(error, "store profession");
    }
    let now = match portal_update_time(&mut tx).await {
        Ok(now) => now,
        Err(error) => return internal(error, "read portal update time"),
    };
    let mut enhanced_marker = json!({
        "at": now,
        "by": auth.user_id,
        "kind": kind.as_str(),
        "hash": value_marker(
            lead_id,
            ENHANCED_DETAILS_MARKER,
            Some(&enhanced_marker_value(declaration.as_ref(), &statements)),
        ),
    });
    if let Err(error) = add_field_times(
        &mut tx,
        lead_id,
        ENHANCED_DETAILS_MARKER,
        &mut enhanced_marker,
        &changed,
        now,
    )
    .await
    {
        return internal(error, "load enhanced details marker");
    }
    let marker = json!({ ENHANCED_DETAILS_MARKER: enhanced_marker });
    if let Err(error) = sqlx::query(
        r#"UPDATE leads
           SET portal_field_updates = portal_field_updates || $2::jsonb, updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(marker)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "mark enhanced details");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_update_enhanced_details",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "fields": changed, "access_kind": kind.as_str() }),
        ),
    )
    .await
    {
        return internal(error, "audit enhanced details");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit enhanced details");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": ENHANCED_DETAILS_MARKER, "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(super) async fn update_my_identification(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let (body, statements_body) = match crate::risk::cabinet::split_identification_body(body) {
        Ok(split) => split,
        Err(response) => return response,
    };
    let patch: IdentificationPatch = match serde_json::from_value(body) {
        Ok(patch) => patch,
        Err(error) => {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_body",
                &error.to_string(),
                json!({}),
            );
        }
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, _) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let reason_sent = statements_body.contains_key("request_reason");
    if let Some(refusal) = after_send_refusal(
        &mut tx,
        lead_id,
        auth.user_id,
        if reason_sent {
            AfterSend::Closed
        } else {
            AfterSend::FollowUp
        },
    )
    .await
    {
        return refusal;
    }
    let current = match load_identification(&mut *tx, lead_id).await {
        Ok((current, _)) => current,
        Err(error) => return internal(error, "load identification"),
    };
    let next = match apply_identification_patch(&current, &patch, crate::app_time::today()) {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    let changed = changed_identification_fields(&current, &next);
    if statements_body
        .get("request_reason")
        .and_then(Value::as_str)
        .is_some_and(|reason| !reason.trim().is_empty())
    {
        match active_consent(&mut *tx, lead_id, auth.user_id, ConsentPurpose::HealthData).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return coded(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "health_consent_required",
                    "Give consent to health data processing before describing your concern",
                    json!({ "field": "request_reason" }),
                );
            }
            Err(error) => return internal(error, "load health consent"),
        }
    }
    let statements_changed = match crate::risk::cabinet::save_statements(
        &mut tx,
        lead_id,
        &statements_body,
        auth.user_id,
    )
    .await
    {
        Ok(Ok(changed)) => changed,
        Ok(Err(error)) => return error.into_response(),
        Err(error) => return internal(error, "store statements"),
    };
    if changed.is_empty() && statements_changed.is_empty() {
        drop(tx);
        return match request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => internal(error, "load request"),
        };
    }
    if !changed.is_empty()
        && let Err(error) = store_identification(&mut tx, lead_id, &next, auth.user_id).await
    {
        return internal(error, "store identification");
    }
    if kind == AccessKind::Staff
        && changed.iter().any(|field| field.starts_with("id_"))
        && let Err(error) = sqlx::query(
            r#"UPDATE lead_gwg_declarations SET
                   id_data_entered_by = $2,
                   id_data_entered_at = GREATEST(
                       clock_timestamp(),
                       (SELECT max(u.created_at) FROM lead_portal_uploads u
                        WHERE u.lead_id = $1 AND u.kind = 'identity'
                          AND u.withdrawn_at IS NULL))
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
    {
        return internal(error, "store identity data author");
    }
    let now = match portal_update_time(&mut tx).await {
        Ok(now) => now,
        Err(error) => return internal(error, "read portal update time"),
    };
    let mut marker = json!({});
    let organisation_pays = if changed.contains(&"payment_background") {
        match lead_payer::load_declaration(&mut tx, lead_id).await {
            Ok(declaration) => declaration
                .as_ref()
                .is_some_and(lead_payer::Declaration::is_organisation),
            Err(error) => return internal(error, "load payer"),
        }
    } else {
        false
    };
    let (base_changed, follow_up_changed): (Vec<&str>, Vec<&str>) =
        changed.iter().copied().partition(|field| {
            BASE_FORM_IDENTIFICATION_FIELDS.contains(field)
                || (*field == "payment_background" && organisation_pays)
        });
    if !base_changed.is_empty() {
        let mut base_marker = json!({
            "at": now,
            "by": auth.user_id,
            "kind": kind.as_str(),
            "hash": value_marker(lead_id, IDENTIFICATION_MARKER, Some(&next.marker_value())),
        });
        if let Err(error) = add_field_times(
            &mut tx,
            lead_id,
            IDENTIFICATION_MARKER,
            &mut base_marker,
            &base_changed,
            now,
        )
        .await
        {
            return internal(error, "load identification marker");
        }
        marker[IDENTIFICATION_MARKER] = base_marker;
    }
    if statements_changed.contains(&"request_reason") {
        marker["request_reason"] = json!({ "at": now, "by": auth.user_id, "kind": kind.as_str() });
    }
    let follow_up_keys: Vec<&str> = follow_up_changed
        .iter()
        .copied()
        .chain(
            statements_changed
                .iter()
                .copied()
                .filter(|key| *key != "request_reason"),
        )
        .collect();
    if !follow_up_keys.is_empty() {
        let mut statements_marker = json!({
            "at": now,
            "by": auth.user_id,
            "kind": kind.as_str(),
            "hash": value_marker(
                lead_id,
                STATEMENTS_MARKER,
                Some(&format!("{}|{}", follow_up_keys.join(","), now)),
            ),
        });
        if let Err(error) = add_field_times(
            &mut tx,
            lead_id,
            STATEMENTS_MARKER,
            &mut statements_marker,
            &follow_up_keys,
            now,
        )
        .await
        {
            return internal(error, "load statements marker");
        }
        marker[STATEMENTS_MARKER] = statements_marker;
    }
    let changed: Vec<&str> = changed.into_iter().chain(statements_changed).collect();
    if let Err(error) = sqlx::query(
        r#"UPDATE leads
           SET portal_field_updates = portal_field_updates || $2::jsonb, updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(marker)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "mark identification");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_update_identification",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "fields": changed, "access_kind": kind.as_str() }),
        ),
    )
    .await
    {
        return internal(error, "audit identification");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit identification");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "identification", "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}
