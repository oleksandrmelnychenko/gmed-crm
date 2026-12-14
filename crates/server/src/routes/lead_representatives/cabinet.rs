use super::*;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct AnswersPatch {
    pub(super) has_representative: Option<Option<bool>>,
    pub(super) under_guardianship: Option<Option<bool>>,
    pub(super) custody: Option<Option<String>>,
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_answers_patch(
    body: &Value,
    minor: bool,
) -> Result<AnswersPatch, axum::response::Response> {
    let Some(object) = body.as_object() else {
        return Err(invalid_key("body", "A JSON object is expected"));
    };
    let mut patch = AnswersPatch::default();
    for (key, value) in object {
        match key.as_str() {
            "has_representative" | "under_guardianship" => {
                if minor {
                    return Err(invalid_key(
                        key,
                        "Not asked for a minor: the legal representatives act",
                    ));
                }
                let answer = match value {
                    Value::Null => None,
                    Value::Bool(answer) => Some(*answer),
                    _ => return Err(invalid_key(key, "true, false or null is expected")),
                };
                if key == "has_representative" {
                    patch.has_representative = Some(answer);
                } else {
                    patch.under_guardianship = Some(answer);
                }
            }
            "custody" => {
                if !minor {
                    return Err(invalid_key(key, "Only asked for a minor"));
                }
                patch.custody = Some(parse_custody(value).map_err(|()| {
                    invalid_key(key, "joint, sole_parent or guardian is expected")
                })?);
            }
            _ => return Err(invalid_key(key, "Unknown field")),
        }
    }
    Ok(patch)
}

pub(super) fn parse_custody(value: &Value) -> Result<Option<String>, ()> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => {
            let text = text.trim().to_lowercase();
            if text.is_empty() {
                Ok(None)
            } else if CUSTODY_VALUES.contains(&text.as_str()) {
                Ok(Some(text))
            } else {
                Err(())
            }
        }
        _ => Err(()),
    }
}

pub(super) async fn store_answers(
    conn: &mut PgConnection,
    lead_id: Uuid,
    answers: &Answers,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations (
               lead_id, has_representative, under_guardianship, custody, updated_by)
           VALUES ($1, $2, $3, $4, $5)
           ON CONFLICT (lead_id) DO UPDATE SET
               has_representative = EXCLUDED.has_representative,
               under_guardianship = EXCLUDED.under_guardianship,
               custody = EXCLUDED.custody,
               -- A custody the cabinet states is the cabinet's.
               custody_set_by_staff = lead_gwg_declarations.custody_set_by_staff
                   AND lead_gwg_declarations.custody IS NOT DISTINCT FROM EXCLUDED.custody,
               -- The parent staff named as sole custodian belongs to that custody.
               sole_custodian_contact_id = CASE
                   WHEN lead_gwg_declarations.custody IS NOT DISTINCT FROM EXCLUDED.custody
                   THEN lead_gwg_declarations.sole_custodian_contact_id END,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(answers.has_representative)
    .bind(answers.under_guardianship)
    .bind(&answers.custody)
    .bind(actor)
    .execute(conn)
    .await
    .map(|_| ())
}

pub(super) const CUSTODY_ENDS_OWN_ACCESS: &str = "custody_ends_own_access";

pub(crate) async fn update_my_representation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let kind = match intake::lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some((kind, _))) => kind,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "lock request"),
    };
    if let Some(refusal) =
        intake::after_send_refusal(&mut tx, lead_id, auth.user_id, intake::AfterSend::FollowUp)
            .await
    {
        return refusal;
    }
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return intake::internal(error, "load contracting parents"),
        };
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "load representation"),
    };
    let representation = &loaded.representation;
    let patch = match parse_answers_patch(&body, representation.minor) {
        Ok(patch) => patch,
        Err(response) => return response,
    };
    if patch.custody.as_ref().is_some_and(|custody| {
        loaded.custody_set_by_staff && *custody != representation.answers.custody
    }) {
        return intake::coded(
            StatusCode::CONFLICT,
            "custody_set_by_staff",
            "GMED staff stated the custody; it is changed by GMED only",
            json!({ "field": "custody" }),
        );
    }
    let mut next = representation.answers.clone();
    let mut removed: Vec<Uuid> = Vec::new();
    if let Some(answer) = patch.has_representative {
        next.has_representative = answer;
    }
    if let Some(answer) = patch.under_guardianship {
        next.under_guardianship = answer;
    }
    if !representation.minor && next.has_representative != Some(true) {
        next.under_guardianship = None;
    }
    if !representation.minor {
        for role in [ROLE_AUTHORISED_REPRESENTATIVE, ROLE_LEGAL_GUARDIAN] {
            let Some(person) = representation
                .with_role(role)
                .filter(|person| person.slot.is_some())
            else {
                continue;
            };
            if !next.keeps_adult_role(role, true) {
                if !loaded.can_remove(person) {
                    continue;
                }
                removed.push(person.id);
            } else if role == ROLE_AUTHORISED_REPRESENTATIVE
                && next.under_guardianship == Some(true)
                && representation.answers.under_guardianship != Some(true)
                && loaded.can_remove(person)
            {
                removed.push(person.id);
            }
        }
    }
    if let Some(custody) = patch.custody {
        let before = representation.answers.custody().to_string();
        next.custody = custody;
        if kind == AccessKind::Guardian
            && next.custody() != before
            && next.custody() != CUSTODY_JOINT
            && representation.representatives.iter().any(|person| {
                person.slot == Some(SLOT_REP2) && person.login_user_ids.contains(&auth.user_id)
            })
        {
            return intake::coded(
                StatusCode::CONFLICT,
                CUSTODY_ENDS_OWN_ACCESS,
                "This answer would end your own access; GMED changes it",
                json!({ "field": "custody" }),
            );
        }
        if kind == AccessKind::Guardian
            && next.custody() != before
            && next.custody() != CUSTODY_JOINT
            && representation.representatives.iter().any(|person| {
                person.slot == Some(SLOT_REP2)
                    && person.has_login()
                    && !person.login_user_ids.contains(&auth.user_id)
            })
        {
            return intake::coded(
                StatusCode::CONFLICT,
                "custody_other_parent_active",
                "Another parent with active access is linked; GMED changes custody on proof",
                json!({ "field": "custody" }),
            );
        }
        if next.custody() != before && next.custody() != CUSTODY_JOINT {
            removed.extend(
                representation
                    .representatives
                    .iter()
                    .filter(|person| person.slot != Some(SLOT_REP1) && loaded.can_remove(person))
                    .map(|person| person.id),
            );
        }
        if next.custody != representation.answers.custody
            && next.custody.as_deref() != Some(CUSTODY_GUARDIAN)
            && let Some((index, person)) =
                representation
                    .representatives
                    .iter()
                    .enumerate()
                    .find(|(_, person)| {
                        !removed.contains(&person.id)
                            && crate::routes::leads::is_legal_guardian_relation(
                                person.relation.as_deref(),
                            )
                    })
        {
            return intake::coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                crate::routes::leads::RELATION_GUARDIAN_NEEDS_CUSTODY,
                "A contact is marked as guardian (Vormund); GMED changes its relation first",
                json!({
                    "error": crate::routes::leads::RELATION_GUARDIAN_NEEDS_CUSTODY,
                    "field": "custody",
                    "contact_index": index,
                    "contact_id": person.id,
                    "contact_name": person.name(),
                    "contact_field": "relation",
                }),
            );
        }
    }
    let fields = [
        (
            "has_representative",
            next.has_representative != representation.answers.has_representative,
        ),
        (
            "under_guardianship",
            next.under_guardianship != representation.answers.under_guardianship,
        ),
        ("custody", next.custody != representation.answers.custody),
    ]
    .into_iter()
    .filter_map(|(field, changed)| changed.then_some(field))
    .collect::<Vec<_>>();
    if fields.is_empty() && removed.is_empty() {
        drop(tx);
        return request_response(&state, lead_id, auth.user_id, kind, StatusCode::OK).await;
    }

    let billing_before = if fields.contains(&"custody") {
        match BillingRolesBefore::load(&mut tx, lead_id, representation).await {
            Ok(roles) => roles,
            Err(error) => return intake::internal(error, "load billing roles"),
        }
    } else {
        None
    };
    let mut staged = StagedFiles::default();
    let mut contacts = loaded.contacts.clone();
    let mut invalidated = Vec::new();
    let mut access_ended = false;
    let written = async {
        if !fields.is_empty() {
            store_answers(&mut tx, lead_id, &next, auth.user_id)
                .await
                .map_err(|error| intake::internal(error, "store representation"))?;
        }
        for representative_id in &removed {
            remove_person(
                &mut tx,
                &mut staged,
                lead_id,
                &mut contacts,
                *representative_id,
                auth.user_id,
                kind,
            )
            .await?;
        }
        if let Some(before) = &billing_before {
            let after = load(&mut tx, lead_id)
                .await
                .map_err(|error| intake::internal(error, "reload representation"))?
                .unwrap_or_default()
                .representation;
            if let Some(refusal) = before.refusal(&after) {
                return Err(refusal);
            }
        }
        finish_cabinet_write(
            &mut tx,
            lead_id,
            (!removed.is_empty()).then_some(contacts.as_slice()),
            auth.user_id,
            kind,
        )
        .await
        .map_err(|error| intake::internal(error, "mark representation"))?;
        invalidated = crate::document_signatures::invalidate_representative_identity(
            &mut tx,
            lead_id,
            auth.user_id,
        )
        .await
        .map_err(|error| intake::internal(error, "invalidate representative invitation"))?
        .1;
        if fields.contains(&"custody") {
            access_ended = !revoke_unplaced_parent_access(&mut tx, lead_id, auth.user_id)
                .await
                .map_err(|error| intake::internal(error, "end parents' access"))?
                .is_empty();
        }
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_portal_update_representation",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "fields": fields,
                    "removed_representatives": removed,
                    "access_kind": kind.as_str(),
                }),
            ),
        )
        .await
        .map_err(|error| intake::internal(error, "audit representation"))?;
        crate::routes::lead_payer::outdate_framework_for_contracting_parents(
            &mut tx,
            lead_id,
            &contracting_before,
            Some(auth.user_id),
        )
        .await
        .map_err(|error| intake::internal(error, "outdate framework contract"))?;
        Ok::<_, axum::response::Response>(())
    }
    .await;
    if let Err(response) = written {
        staged.rollback().await;
        return response;
    }
    if let Err(error) = tx.commit().await {
        staged.rollback().await;
        return intake::internal(error, "commit representation");
    }
    staged.finalize().await;
    crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
    if access_ended {
        notify_custody_access_ended(&state, lead_id).await;
    }
    publish_cabinet_change(&state, lead_id, auth.user_id, kind).await;
    request_response(&state, lead_id, auth.user_id, kind, StatusCode::OK).await
}

pub(super) fn role_fits(role: &str, minor: bool) -> Option<&'static str> {
    match (role, minor) {
        (ROLE_LEGAL_REPRESENTATIVE, true) => Some(ROLE_LEGAL_REPRESENTATIVE),
        (ROLE_AUTHORISED_REPRESENTATIVE, false) => Some(ROLE_AUTHORISED_REPRESENTATIVE),
        (ROLE_LEGAL_GUARDIAN, false) => Some(ROLE_LEGAL_GUARDIAN),
        _ => None,
    }
}

pub(super) fn role_invalid() -> axum::response::Response {
    intake::coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "representative_role_invalid",
        "This role does not fit the request or the person",
        json!({ "field": "role" }),
    )
}

pub(crate) async fn upsert_my_representative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let patch = match parse_person_patch(&body) {
        Ok(patch) => patch,
        Err(response) => return response,
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let kind = match intake::lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some((kind, _))) => kind,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "lock request"),
    };
    if let Some(refusal) =
        intake::after_send_refusal(&mut tx, lead_id, auth.user_id, intake::AfterSend::FollowUp)
            .await
    {
        return refusal;
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "load representation"),
    };
    let representation = &loaded.representation;
    let answers = &representation.answers;
    let known = representation.find(representative_id);

    let role = match (known, patch.role.as_deref()) {
        (Some(person), None) => person.role,
        (Some(person), Some(role)) if role == person.role => person.role,
        (Some(_), Some(_)) => return role_invalid(),
        (None, role) => match role.and_then(|role| role_fits(role, representation.minor)) {
            Some(role) => role,
            None => return role_invalid(),
        },
    };
    let declared = match role {
        ROLE_AUTHORISED_REPRESENTATIVE | ROLE_LEGAL_GUARDIAN => {
            answers.keeps_adult_role(role, known.is_some())
        }
        _ => true,
    };
    if !declared {
        return intake::coded(
            StatusCode::CONFLICT,
            "representation_not_declared",
            "Answer the question with yes before entering this person",
            json!({}),
        );
    }
    if known.is_none() {
        if loaded
            .contacts
            .iter()
            .any(|entry| entry_id(entry) == Some(representative_id))
            || loaded.rows.contains_key(&representative_id)
        {
            return intake::coded(
                StatusCode::CONFLICT,
                "representative_id_taken",
                "This id belongs to another contact of the request",
                json!({}),
            );
        }
        let taken = if representation.minor {
            let places = if answers.custody() == CUSTODY_JOINT {
                2
            } else {
                1
            };
            representation.representatives.len() >= places
        } else {
            representation.with_role(role).is_some()
        };
        if taken {
            return intake::coded(
                StatusCode::CONFLICT,
                "representative_limit",
                "Nobody else can be entered here",
                json!({}),
            );
        }
    }

    let parent_relation = match patch.relation.as_deref() {
        None => None,
        Some(relation) => {
            let parent = representation.minor
                && answers.custody() != CUSTODY_GUARDIAN
                && known.is_none_or(|person| {
                    !crate::routes::leads::is_legal_guardian_relation(person.relation.as_deref())
                });
            if !parent || !PARENT_RELATIONS.contains(&relation) {
                return invalid_key("relation", "Choose mother or father of a minor's parent");
            }
            Some(relation)
        }
    };
    let relation_changed = parent_relation.is_some_and(|relation| {
        known.and_then(|person| person.relation.as_deref()) != Some(relation)
    });

    let current = known.map(Person::of).unwrap_or_default();
    let next = match apply_person_patch(&current, &patch, crate::app_time::today()) {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    if kind == AccessKind::Guardian
        && let Some(person) = known
        && loaded.identity_locked(person, auth.user_id)
    {
        let other_has_own_login =
            person.has_login() && !person.login_user_ids.contains(&auth.user_id);
        let protected_field = if next.first_name != current.first_name {
            Some("first_name")
        } else if next.last_name != current.last_name {
            Some("last_name")
        } else if next.date_of_birth != current.date_of_birth {
            Some("date_of_birth")
        } else if other_has_own_login {
            changed_person_fields(&current, &next)
                .into_iter()
                .next()
                .or(relation_changed.then_some("relation"))
        } else {
            None
        };
        if let Some(field) = protected_field {
            return intake::coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "representative_not_yours",
                "Only this representative can change their own details; contact GMED for corrections",
                json!({ "field": field }),
            );
        }
    }
    if next.email != current.email {
        if known.is_some_and(Representative::has_login) {
            return intake::coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "representative_email_is_login",
                "This address is the login; GMED changes it on request",
                json!({ "field": "email" }),
            );
        }
        if representation.minor && known.is_some_and(Representative::email_set_by_staff) {
            return intake::coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "representative_email_staff",
                "GMED entered this address; GMED changes it on request",
                json!({ "field": "email" }),
            );
        }
        let duplicate = next.email.as_deref().is_some_and(|email| {
            representation.representatives.iter().any(|other| {
                other.id != representative_id
                    && other
                        .email
                        .as_deref()
                        .is_some_and(|other| other.trim().eq_ignore_ascii_case(email))
            })
        });
        if duplicate {
            return intake::coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "representative_email_duplicate",
                "Another representative already has this e-mail address",
                json!({ "field": "email" }),
            );
        }
    }
    let mut fields = changed_person_fields(&current, &next);
    let id_data_changed = fields
        .iter()
        .copied()
        .find(|field| crate::risk::cabinet::is_id_data_key(field));
    if let Some(field) = id_data_changed
        && kind != AccessKind::Staff
        && known.is_some_and(|person| person.extras.id_data_entered_at.is_some())
    {
        return crate::risk::cabinet::staff_only(field);
    }
    if relation_changed {
        fields.push("relation");
    }
    if known.is_some() && fields.is_empty() {
        drop(tx);
        return request_response(&state, lead_id, auth.user_id, kind, StatusCode::OK).await;
    }

    let relation = match role {
        ROLE_AUTHORISED_REPRESENTATIVE => "representative",
        ROLE_LEGAL_GUARDIAN => "guardian",
        _ if answers.custody() == CUSTODY_GUARDIAN => "guardian",
        _ => parent_relation.unwrap_or("parent"),
    };
    let origin = if known.is_some() {
        ORIGIN_STAFF
    } else {
        ORIGIN_PORTAL
    };
    let parent_payer = match lead_payer::load_declaration(&mut tx, lead_id).await {
        Ok(payer) => payer.filter(|payer| {
            payer.is_third_party()
                && payer_same_person(representation, Some(payer)) == Some(representative_id)
        }),
        Err(error) => return intake::internal(error, "load parent payer"),
    };
    let mut contacts = loaded.contacts.clone();
    let mut invalidated = Vec::new();
    write_entry(
        &mut contacts,
        representative_id,
        &next,
        relation,
        patch.sends_address(),
    );
    if let Some(relation) = parent_relation.filter(|_| relation_changed)
        && let Some(entry) = contacts
            .iter_mut()
            .find(|entry| entry_id(entry) == Some(representative_id))
            .and_then(Value::as_object_mut)
    {
        entry.insert("relation".into(), json!(relation));
    }
    let written = async {
        if let Some(mut payer) = parent_payer {
            payer.first_name = next.first_name.clone();
            payer.last_name = next.last_name.clone();
            payer.date_of_birth = next.date_of_birth;
            payer.place_of_birth = next.birth_place.clone();
            payer.citizenships = next.citizenships.clone();
            payer.address_supplement = next.address_supplement.clone();
            payer.street = next.street.clone();
            payer.zip = next.zip.clone();
            payer.city = next.city.clone();
            payer.country = next.country.clone();
            payer.email = next.email.clone();
            payer.phone = next.phone.clone();
            lead_payer::adopt_payer_identity(&mut tx, lead_id, &payer, Some(auth.user_id), None)
                .await?;
        }
        store_row(
            &mut tx,
            lead_id,
            representative_id,
            role,
            origin,
            &next,
            auth.user_id,
        )
        .await?;
        if next.email != current.email {
            sqlx::query(
                r#"UPDATE lead_representatives
                   SET cabinet_email = CASE WHEN $4 THEN NULLIF(lower(btrim($3)), '') END
                   WHERE lead_id = $1 AND contact_id = $2"#,
            )
            .bind(lead_id)
            .bind(representative_id)
            .bind(next.email.as_deref().unwrap_or_default())
            .bind(kind != AccessKind::Staff)
            .execute(&mut *tx)
            .await?;
        }
        if id_data_changed.is_some() {
            sqlx::query(
                r#"UPDATE lead_representatives SET
                       id_document_type = $3,
                       id_document_number = $4,
                       id_issuing_authority = $5,
                       id_issuing_country = $6,
                       id_issued_on = $7,
                       id_valid_until = $8,
                       id_data_client_at = CASE WHEN $9 THEN now() ELSE id_data_client_at END,
                       -- Typed by staff in the client's form: staff's entry, as in
                       -- the wizard (QA 2026-11-13: it was stored without a name),
                       -- and read-only in the cabinet from then on.
                       id_data_entered_by = CASE WHEN $9 THEN id_data_entered_by ELSE $10 END,
                       id_data_entered_at = CASE WHEN $9 THEN id_data_entered_at ELSE GREATEST(
                           clock_timestamp(),
                           (SELECT max(u.created_at) FROM lead_portal_uploads u
                            WHERE u.lead_id = $1 AND u.kind = 'representative_identity'
                              AND u.representative_id = $2 AND u.withdrawn_at IS NULL)) END
                   WHERE lead_id = $1 AND contact_id = $2"#,
            )
            .bind(lead_id)
            .bind(representative_id)
            .bind(&next.id_document_type)
            .bind(&next.id_document_number)
            .bind(&next.id_issuing_authority)
            .bind(&next.id_issuing_country)
            .bind(next.id_issued_on)
            .bind(next.id_valid_until)
            .bind(kind != AccessKind::Staff)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await?;
        }
        finish_cabinet_write(
            &mut tx,
            lead_id,
            Some(contacts.as_slice()),
            auth.user_id,
            kind,
        )
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_portal_update_representative",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "representative_id": representative_id,
                    "role": role,
                    "created": known.is_none(),
                    "fields": fields,
                    "access_kind": kind.as_str(),
                }),
            ),
        )
        .await?;
        invalidated = crate::document_signatures::invalidate_representative_identity(
            &mut tx,
            lead_id,
            auth.user_id,
        )
        .await?
        .1;
        tx.commit().await
    }
    .await;
    if let Err(error) = written {
        return intake::internal(error, "store representative");
    }
    crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
    publish_cabinet_change(&state, lead_id, auth.user_id, kind).await;
    let status = if known.is_some() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    request_response(&state, lead_id, auth.user_id, kind, status).await
}

pub(crate) async fn remove_my_representative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let kind = match intake::lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some((kind, _))) => kind,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "lock request"),
    };
    if let Some(refusal) =
        intake::after_send_refusal(&mut tx, lead_id, auth.user_id, intake::AfterSend::FollowUp)
            .await
    {
        return refusal;
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "load representation"),
    };
    let Some(person) = loaded.representation.find(representative_id) else {
        return intake::err(StatusCode::NOT_FOUND, "Representative not found");
    };
    if !loaded.can_remove(person) {
        return in_use();
    }
    let mut staged = StagedFiles::default();
    let mut contacts = loaded.contacts.clone();
    let mut invalidated = Vec::new();
    let written = async {
        remove_person(
            &mut tx,
            &mut staged,
            lead_id,
            &mut contacts,
            representative_id,
            auth.user_id,
            kind,
        )
        .await?;
        finish_cabinet_write(
            &mut tx,
            lead_id,
            Some(contacts.as_slice()),
            auth.user_id,
            kind,
        )
        .await
        .map_err(|error| intake::internal(error, "mark representation"))?;
        invalidated = crate::document_signatures::invalidate_representative_identity(
            &mut tx,
            lead_id,
            auth.user_id,
        )
        .await
        .map_err(|error| intake::internal(error, "invalidate removed representative invitation"))?
        .1;
        Ok::<(), axum::response::Response>(())
    }
    .await;
    if let Err(response) = written {
        staged.rollback().await;
        return response;
    }
    if let Err(error) = tx.commit().await {
        staged.rollback().await;
        return intake::internal(error, "commit representative removal");
    }
    staged.finalize().await;
    crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
    publish_cabinet_change(&state, lead_id, auth.user_id, kind).await;
    request_response(&state, lead_id, auth.user_id, kind, StatusCode::OK).await
}

pub(crate) async fn upload_my_representative_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    multipart: Multipart,
) -> axum::response::Response {
    intake::store_my_upload(
        state,
        auth,
        lead_id,
        multipart,
        UploadKind::RepresentativeIdentity,
        Some(representative_id),
    )
    .await
}

pub(crate) async fn upload_my_representative_authority_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    multipart: Multipart,
) -> axum::response::Response {
    intake::store_my_upload(
        state,
        auth,
        lead_id,
        multipart,
        UploadKind::RepresentativeAuthority,
        Some(representative_id),
    )
    .await
}

pub(super) const COUNTRY_QUESTION_FIELDS: [&str; 16] = [
    "birth_place",
    "birth_country",
    "residence_since",
    "stay_reason",
    "stay_reason_details",
    "pep_self",
    "pep_related",
    "sanctions_links",
    "pep_office",
    "pep_country",
    "pep_period",
    "pep_relationship",
    "pep_wealth_origin",
    "sanctions_link_name",
    "sanctions_link_kind",
    "sanctions_link_since_extent",
];

pub(crate) fn country_question_fields(stored: &Value) -> Value {
    Value::Object(
        COUNTRY_QUESTION_FIELDS
            .iter()
            .map(|key| {
                (
                    (*key).to_string(),
                    stored.get(*key).cloned().unwrap_or(Value::Null),
                )
            })
            .collect(),
    )
}

pub(crate) fn representative_question_fields(extras: &Extras) -> Value {
    let mut fields = country_question_fields(&extras.country_questions);
    fields["birth_place"] = json!(extras.birth_place);
    fields["birth_country"] = json!(extras.birth_country);
    fields
}

pub(crate) fn country_question_missing(fields: &Value) -> Vec<String> {
    let blank = |key: &str| {
        fields[key]
            .as_str()
            .is_none_or(|value| value.trim().is_empty())
    };
    let mut missing = Vec::new();
    for field in ["birth_place", "birth_country"] {
        if blank(field) {
            missing.push(field.to_string());
        }
    }
    for field in ["pep_self", "pep_related", "sanctions_links"] {
        if fields[field].as_bool().is_none() {
            missing.push(field.to_string());
        }
    }
    if blank("residence_since") {
        missing.push("residence_since".to_string());
    }
    if blank("stay_reason") {
        missing.push("stay_reason".to_string());
    }
    if fields["stay_reason"] == "other" && blank("stay_reason_details") {
        missing.push("stay_reason_details".to_string());
    }
    if fields["pep_self"] == true || fields["pep_related"] == true {
        for key in [
            "pep_office",
            "pep_country",
            "pep_period",
            "pep_wealth_origin",
        ] {
            if blank(key) {
                missing.push(key.to_string());
            }
        }
        if fields["pep_related"] == true && blank("pep_relationship") {
            missing.push("pep_relationship".to_string());
        }
    }
    if fields["sanctions_links"] == true {
        for key in [
            "sanctions_link_name",
            "sanctions_link_kind",
            "sanctions_link_since_extent",
        ] {
            if blank(key) {
                missing.push(key.to_string());
            }
        }
    }
    missing
}

pub(super) fn pep_missing(slot: &str, person: &Representative) -> Vec<String> {
    const KEYS: [&str; 11] = [
        "pep_self",
        "pep_related",
        "sanctions_links",
        "pep_office",
        "pep_country",
        "pep_period",
        "pep_relationship",
        "pep_wealth_origin",
        "sanctions_link_name",
        "sanctions_link_kind",
        "sanctions_link_since_extent",
    ];
    country_question_missing(&representative_question_fields(&person.extras))
        .into_iter()
        .filter(|key| KEYS.contains(&key.as_str()))
        .map(|key| format!("{slot}_{key}"))
        .collect()
}

pub(super) fn apply_country_questions(current: &Value, body: &Value) -> Result<Value, FieldError> {
    let object = body
        .as_object()
        .ok_or_else(|| field_error("body", "A JSON object is expected"))?;
    let mut next = country_question_fields(current);
    for (key, value) in object {
        let Some(field) = COUNTRY_QUESTION_FIELDS
            .iter()
            .copied()
            .find(|field| *field == key)
        else {
            return Err(field_error(
                "body",
                "An unknown representative question was sent",
            ));
        };
        if matches!(field, "birth_place" | "birth_country") {
            let text = if value.is_null() {
                ""
            } else {
                value
                    .as_str()
                    .ok_or_else(|| field_error(field, "Text is expected"))?
            };
            next[field] = json!(if field == "birth_country" {
                iso_country(text, "birth_country")?
            } else {
                intake::clean_text(text, "birth_place", 200)?
            });
        } else if matches!(field, "pep_self" | "pep_related" | "sanctions_links") {
            if !value.is_null() && !value.is_boolean() {
                return Err(field_error(field, "Answer yes or no"));
            }
            next[field] = value.clone();
        } else {
            let patch = Map::from_iter([(field.to_string(), value.clone())]);
            let cleaned = crate::risk::cabinet::apply_statements(
                &crate::risk::cabinet::Statements::default(),
                &patch,
            )?;
            next[field] = cleaned
                .gwg_json()
                .get(field)
                .cloned()
                .unwrap_or(Value::Null);
        }
    }
    if next["stay_reason"] != "other" {
        next["stay_reason_details"] = Value::Null;
    }
    if next["pep_related"] == false {
        next["pep_relationship"] = Value::Null;
    }
    if next["pep_self"] == false && next["pep_related"] == false {
        for key in [
            "pep_office",
            "pep_country",
            "pep_period",
            "pep_relationship",
            "pep_wealth_origin",
        ] {
            next[key] = Value::Null;
        }
    }
    if next["sanctions_links"] == false {
        for key in [
            "sanctions_link_name",
            "sanctions_link_kind",
            "sanctions_link_since_extent",
        ] {
            next[key] = Value::Null;
        }
    }
    Ok(next)
}

pub(crate) async fn save_my_country_questions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin representative questions"),
    };
    let kind = match intake::lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some((kind, _))) => kind,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "lock representative questions"),
    };
    if let Some(refusal) =
        intake::after_send_refusal(&mut tx, lead_id, auth.user_id, intake::AfterSend::FollowUp)
            .await
    {
        return refusal;
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "load representative questions"),
    };
    let Some(person) = loaded
        .representation
        .find(representative_id)
        .filter(|person| person.slot.is_some())
    else {
        return intake::err(StatusCode::NOT_FOUND, "Acting representative not found");
    };
    if kind == AccessKind::Guardian
        && person.has_login()
        && !person.login_user_ids.contains(&auth.user_id)
    {
        return intake::coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "representative_not_yours",
            "Only this representative can answer their own compliance questions",
            json!({}),
        );
    }
    let current = representative_question_fields(&person.extras);
    let next = match apply_country_questions(&current, &body) {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    let fields: Vec<&str> = COUNTRY_QUESTION_FIELDS
        .iter()
        .copied()
        .filter(|key| current[*key] != next[*key])
        .collect();
    let new_legal_yes = ["pep_self", "pep_related", "sanctions_links"]
        .iter()
        .any(|key| current[*key] != true && next[*key] == true);
    let birth_changed = ["birth_place", "birth_country"]
        .iter()
        .any(|key| current[*key] != next[*key]);
    let questions_changed = fields
        .iter()
        .any(|key| !matches!(*key, "birth_place" | "birth_country"));
    let mut stored_questions = next.clone();
    if let Some(object) = stored_questions.as_object_mut() {
        object.remove("birth_place");
        object.remove("birth_country");
    }
    let mut invalidated = Vec::new();
    if !fields.is_empty() {
        let saved = async {
            sqlx::query("INSERT INTO lead_representatives (lead_id,contact_id,role,contact_origin,country_questions,updated_by,birth_place,birth_country) VALUES ($1,$2,$3,'staff',$4,$5,$6,$7) ON CONFLICT (lead_id,contact_id) DO UPDATE SET country_questions=CASE WHEN $10 THEN EXCLUDED.country_questions ELSE lead_representatives.country_questions END,birth_place=CASE WHEN $8 THEN EXCLUDED.birth_place ELSE lead_representatives.birth_place END,birth_country=CASE WHEN $9 THEN EXCLUDED.birth_country ELSE lead_representatives.birth_country END,updated_by=EXCLUDED.updated_by,updated_at=now()")
                .bind(lead_id).bind(representative_id).bind(person.role)
                .bind(if questions_changed { stored_questions.clone() } else { json!({}) }).bind(auth.user_id)
                .bind(body.get("birth_place").and_then(|_| next["birth_place"].as_str()))
                .bind(body.get("birth_country").and_then(|_| next["birth_country"].as_str()))
                .bind(body.get("birth_place").is_some()).bind(body.get("birth_country").is_some())
                .bind(questions_changed)
                .execute(&mut *tx).await?;
            let at = intake::portal_update_time(&mut tx).await?;
            let marker = json!({"representative_questions": {
                "at":at,"by":auth.user_id,"kind":kind.as_str(),
                "hash":intake::value_marker(lead_id,"representative_questions",Some(&next.to_string())),
            }});
            store_lead(&mut tx, lead_id, None, &marker).await?;
            audit::write_in_transaction(&mut tx, &audit::domain_event(
                "lead_portal_representative_country_questions", Some(auth.user_id), "lead", Some(lead_id),
                json!({"representative_id":representative_id,"fields":fields,"access_kind":kind.as_str()}),
            )).await?;
            crate::risk::store::reassess(&mut tx, lead_id, crate::risk::store::Cause::Cabinet, Some(auth.user_id)).await?;
            if new_legal_yes || birth_changed {
                invalidated = crate::document_signatures::invalidate_representative_identity(&mut tx, lead_id, auth.user_id).await?.1;
            }
            tx.commit().await
        }.await;
        if let Err(error) = saved {
            return intake::internal(error, "save representative questions");
        }
        crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
        publish_cabinet_change(&state, lead_id, auth.user_id, kind).await;
    } else {
        drop(tx);
    }
    request_response(&state, lead_id, auth.user_id, kind, StatusCode::OK).await
}
