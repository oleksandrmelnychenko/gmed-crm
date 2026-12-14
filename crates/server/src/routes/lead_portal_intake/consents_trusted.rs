use super::*;

#[derive(Deserialize)]
pub(super) struct ConsentRequest {
    pub(super) purpose: String,
    pub(super) version: String,
    pub(super) language: String,
    #[serde(default)]
    pub(super) recorded_how: Option<String>,
    #[serde(default)]
    pub(super) recorded_note: Option<String>,
}

pub(crate) const STAFF_CONSENT_CHANNELS: &[&str] = &["phone", "in_person", "email", "paper"];

#[allow(clippy::result_large_err)]
pub(crate) fn staff_consent_record(
    how: Option<&str>,
    note: Option<&str>,
    staff: Uuid,
) -> Result<Value, axum::response::Response> {
    let how = how.map(str::trim).unwrap_or_default();
    if !STAFF_CONSENT_CHANNELS.contains(&how) {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "consent_recorded_how_required",
            "Say how the client gave the consent",
            json!({ "field": "recorded_how", "allowed": STAFF_CONSENT_CHANNELS }),
        ));
    }
    let note = note.map(str::trim).filter(|note| !note.is_empty());
    if note.is_some_and(|note| note.chars().count() > 500) {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_field",
            "At most 500 characters",
            json!({ "field": "recorded_note" }),
        ));
    }
    Ok(json!({ "how": how, "note": note, "staff_user_id": staff }))
}

#[derive(Deserialize)]
pub(super) struct ConsentRevokeRequest {
    pub(super) purpose: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ConsentChoicesRequest {
    pub(super) choices: consent_choices::ConsentChoices,
    #[serde(default)]
    pub(super) recipients: Vec<consent_choices::ConsentRecipient>,
    pub(super) version: String,
    pub(super) language: String,
    #[serde(default)]
    pub(super) recorded_how: Option<String>,
    #[serde(default)]
    pub(super) recorded_note: Option<String>,
}

pub(super) fn consent_form_json(
    choice: Option<&consent_choices::OwnConsentChoice>,
    viewer: Uuid,
) -> Value {
    let core_choice = choice.filter(|c| c.disclosure.is_none() || c.choices.has_core());
    json!({
        "version": consent_choices::TEXT_VERSION,
        "choices": core_choice.map(|choice| choice.choices),
        "recipients": choice.map(|choice| choice.recipients.clone()).unwrap_or_default(),
        "max_recipients": consent_choices::MAX_RECIPIENTS,
        "chosen_at": core_choice.map(|choice| choice.chosen_at),
        "chosen_by_me": core_choice.map(|choice| choice.chosen_by == Some(viewer)),
        "chosen_by_staff": core_choice
            .map(|choice| choice.access_kind.as_deref() == Some(AccessKind::Staff.as_str())),
    })
}

pub(super) async fn save_consent_choices(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<ConsentChoicesRequest>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    if body.version != consent_choices::TEXT_VERSION {
        return coded(
            StatusCode::CONFLICT,
            "consent_version_outdated",
            "The consent text has changed; reload the page",
            json!({ "version": consent_choices::TEXT_VERSION }),
        );
    }
    let language = body.language.trim().to_lowercase();
    if !CONSENT_LANGUAGES.contains(&language.as_str()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Unsupported language");
    }
    if !body.choices.has_core() {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            consent_choices::CORE_REQUIRED,
            "The three consents the service needs must be ticked",
            json!({ "required": ["agency_processing", "doctors_to_agency", "data_system"] }),
        );
    }
    let recipients_refusal = |code: &str| {
        coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            code,
            "Name at least one trusted person (at most five) under «Trusted persons»: name, who they are, optionally how to reach them",
            json!({ "field": consent_choices::persons_error_field(code, "recipients"), "max": consent_choices::MAX_RECIPIENTS }),
        )
    };
    let sent_recipients = if body.choices.named_recipients {
        match consent_choices::clean_persons(body.recipients) {
            Ok(recipients) => recipients,
            Err(code) => return recipients_refusal(code),
        }
    } else {
        Vec::new()
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, row) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let recorded = if kind == AccessKind::Staff {
        match staff_consent_record(
            body.recorded_how.as_deref(),
            body.recorded_note.as_deref(),
            auth.user_id,
        ) {
            Ok(record) => Some(record),
            Err(response) => return response,
        }
    } else {
        None
    };
    if kind == AccessKind::Own
        && crate::routes::leads::is_minor_on(
            PersonalData::from_row(&row).date_of_birth,
            crate::app_time::today(),
        )
    {
        return coded(
            StatusCode::CONFLICT,
            consent_choices::BY_GUARDIAN,
            "For a minor, a parent or the legal guardian chooses with their own access",
            json!({}),
        );
    }
    let from_trusted_persons = body.choices.named_recipients && sent_recipients.is_empty();
    let current = match consent_choices::current_for(&mut *tx, Some(lead_id), None).await {
        Ok(current) => current,
        Err(error) => return internal(error, "load disclosure decision"),
    };
    let already_sent = match if kind == AccessKind::Staff {
        Ok(false)
    } else {
        request_sent(&mut tx, lead_id).await
    } {
        Ok(true)
            if !current
                .as_ref()
                .is_some_and(|current| body.choices.only_withdraws(&current.choices)) =>
        {
            return request_already_sent();
        }
        Ok(sent) => sent,
        Err(error) => return internal(error, "check the sent request"),
    };
    let disclosure = current.as_ref().and_then(|c| c.disclosure.clone());
    if let Some(d) = &disclosure
        && body.choices.named_recipients != (d.allow_disclosure && d.consent_given)
    {
        return coded(
            StatusCode::CONFLICT,
            "disclosure_choice_changed",
            "Reload the current disclosure decision; change it on Auskunft an Dritte",
            json!({}),
        );
    }
    let listed = if from_trusted_persons {
        match load_trusted_persons(&mut *tx, lead_id).await {
            Ok(persons) => persons,
            Err(error) => return internal(error, "load trusted persons"),
        }
    } else {
        sent_recipients
    };
    let recipients = match consent_choices::clean_recipients(&body.choices, listed) {
        Ok(recipients) => recipients,
        Err(code) => return recipients_refusal(code),
    };
    if body.choices.named_recipients {
        let permitted = current.as_ref().is_some_and(|c| {
            c.recipients == recipients
                && match &c.disclosure {
                    Some(d) => d.allow_disclosure && d.consent_given,
                    None => c.choices.named_recipients,
                }
        });
        if !permitted {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                consent_choices::DISCLOSURE_REQUIRED,
                "Confirm the people, scope and explicit consent under Auskunft an Dritte",
                json!({}),
            );
        }
    }
    let recipients_json = match serde_json::to_value(&recipients) {
        Ok(value) => value,
        Err(error) => return internal(error, "encode recipients"),
    };
    if body.choices.named_recipients
        && !from_trusted_persons
        && let Err(error) = sqlx::query(
            "UPDATE leads SET portal_trusted_persons = $2, updated_at = now() WHERE id = $1",
        )
        .bind(lead_id)
        .bind(&recipients_json)
        .execute(&mut *tx)
        .await
    {
        return internal(error, "store trusted persons");
    }
    let choices = match serde_json::to_value(body.choices) {
        Ok(value) => value,
        Err(error) => return internal(error, "encode choices"),
    };
    let (choice_id, chosen_at): (Uuid, DateTime<Utc>) = match sqlx::query_as(
        r#"INSERT INTO consent_form_choices (
               template_id, lead_id, patient_id, choices, chosen_by, access_kind,
               source, language, text_version, recipients, chosen_at, disclosure,
               recorded_how, recorded_note)
           SELECT $1, l.id, l.prospect_patient_id, $2, $3, $4,
                  CASE WHEN $10::text IS NULL THEN 'lead_portal' ELSE 'staff_recorded' END,
                  $5, $6, $8, clock_timestamp(), $9, $10, $11
           FROM leads l WHERE l.id = $7
           RETURNING id, chosen_at"#,
    )
    .bind(consent_choices::TEMPLATE)
    .bind(&choices)
    .bind(auth.user_id)
    .bind(kind.as_str())
    .bind(&language)
    .bind(consent_choices::TEXT_VERSION)
    .bind(lead_id)
    .bind(&recipients_json)
    .bind(disclosure.as_ref().map(|d| json!(d)))
    .bind(
        recorded
            .as_ref()
            .and_then(|record| record["how"].as_str().map(str::to_string)),
    )
    .bind(
        recorded
            .as_ref()
            .and_then(|record| record["note"].as_str().map(str::to_string)),
    )
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => return internal(error, "insert consent choices"),
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_consent_choices_saved",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "consent_form_choice_id": choice_id,
                "template": consent_choices::TEMPLATE,
                "choices": choices,
                "recipients_count": recipients.len(),
                "text_version": consent_choices::TEXT_VERSION,
                "language": language,
                "access_kind": kind.as_str(),
            }),
        ),
    )
    .await
    {
        return internal(error, "audit consent choices");
    }
    let consent_update = json!({
        "at": chosen_at,
        "kind": kind.as_str(),
        "sent_with_save": already_sent,
    });
    if let Err(error) = sqlx::query(
        "UPDATE leads SET portal_field_updates = portal_field_updates || jsonb_build_object('consent_form', $2::jsonb), updated_at = now() WHERE id = $1",
    )
    .bind(lead_id)
    .bind(&consent_update)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "mark consent choice update");
    }
    let (invalidated_count, invalidated) =
        match crate::document_signatures::invalidate_consent_choices(
            &mut tx,
            lead_id,
            auth.user_id,
            false,
        )
        .await
        {
            Ok(requests) => requests,
            Err(error) => return internal(error, "invalidate earlier consent invitations"),
        };
    if let Err(error) = tx.commit().await {
        return internal(error, "commit consent choices");
    }
    if invalidated_count > 0 {
        notify_lead_staff(&state, lead_id, "lead_consent_choice_changed", "Consent choice changed", "The patient changed the consent choice. Create a new consent document and signature invitation.").await;
        let signature_state = state.clone();
        tokio::spawn(async move {
            crate::document_signatures::withdraw_invalidated_consents(
                &signature_state,
                &invalidated,
            )
            .await;
        });
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "consent_choices_saved", "access_kind": kind.as_str() }),
    )
    .await;
    let saved = consent_choices::OwnConsentChoice {
        id: choice_id,
        choices: body.choices,
        recipients,
        disclosure,
        chosen_at,
        source: "lead_portal".into(),
        access_kind: Some(kind.as_str().to_string()),
        chosen_by: Some(auth.user_id),
        chosen_by_name: None,
        chosen_by_role: None,
        chosen_by_emails: Vec::new(),
        lead_id: Some(lead_id),
    };
    (
        StatusCode::CREATED,
        Json(consent_form_json(Some(&saved), auth.user_id)),
    )
        .into_response()
}

pub(crate) async fn load_trusted_persons<'e, E>(
    executor: E,
    lead_id: Uuid,
) -> Result<Vec<consent_choices::ConsentRecipient>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT portal_trusted_persons FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(executor)
            .await?;
    Ok(stored
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrustedPersonsRequest {
    pub(super) persons: Vec<consent_choices::ConsentRecipient>,
    pub(super) allow_disclosure: bool,
    pub(super) consent_given: bool,
    pub(super) version: String,
    pub(super) language: String,
    #[serde(default)]
    pub(super) recorded_how: Option<String>,
    #[serde(default)]
    pub(super) recorded_note: Option<String>,
}

pub(crate) async fn disclosure_company_name<'e, E>(executor: E) -> Result<String, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let name: Option<Option<String>> =
        sqlx::query_scalar("SELECT value #>> '{}' FROM system_settings WHERE key = 'agency_name'")
            .fetch_optional(executor)
            .await?;
    Ok(name
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "GMED".into()))
}

pub(super) async fn save_trusted_persons(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<TrustedPersonsRequest>,
) -> axum::response::Response {
    write_trusted_persons(state, auth, lead_id, body, None).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddTrustedPersonRequest {
    pub(super) person: consent_choices::ConsentRecipient,
    pub(super) version: String,
    pub(super) language: String,
    #[serde(default)]
    pub(super) recorded_how: Option<String>,
    #[serde(default)]
    pub(super) recorded_note: Option<String>,
}

pub const TRUSTED_PERSON_EXISTS: &str = "trusted_person_exists";

pub(super) async fn add_trusted_person(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<AddTrustedPersonRequest>,
) -> axum::response::Response {
    if auth.role == Role::Patient {
        return err(
            StatusCode::FORBIDDEN,
            "Only staff add a trusted person here",
        );
    }
    let (request, person) = body.into_parts();
    write_trusted_persons(
        state,
        auth,
        lead_id,
        request,
        Some(StaffPersonChange::Add(person)),
    )
    .await
}

impl AddTrustedPersonRequest {
    pub(super) fn into_parts(self) -> (TrustedPersonsRequest, consent_choices::ConsentRecipient) {
        (
            TrustedPersonsRequest {
                persons: Vec::new(),
                allow_disclosure: true,
                consent_given: true,
                version: self.version,
                language: self.language,
                recorded_how: self.recorded_how,
                recorded_note: self.recorded_note,
            },
            self.person,
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EditTrustedPersonRequest {
    pub(super) base: consent_choices::ConsentRecipient,
    pub(super) person: consent_choices::ConsentRecipient,
    pub(super) version: String,
    pub(super) language: String,
    #[serde(default)]
    pub(super) recorded_how: Option<String>,
    #[serde(default)]
    pub(super) recorded_note: Option<String>,
}

pub(super) async fn edit_trusted_person(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, index)): Path<(Uuid, usize)>,
    Json(body): Json<EditTrustedPersonRequest>,
) -> axum::response::Response {
    if auth.role == Role::Patient {
        return err(
            StatusCode::FORBIDDEN,
            "Only staff change a trusted person here",
        );
    }
    let (request, person) = AddTrustedPersonRequest {
        person: body.person,
        version: body.version,
        language: body.language,
        recorded_how: body.recorded_how,
        recorded_note: body.recorded_note,
    }
    .into_parts();
    write_trusted_persons(
        state,
        auth,
        lead_id,
        request,
        Some(StaffPersonChange::Replace {
            index,
            base: body.base,
            person,
        }),
    )
    .await
}

pub(super) enum StaffPersonChange {
    Add(consent_choices::ConsentRecipient),
    Replace {
        index: usize,
        base: consent_choices::ConsentRecipient,
        person: consent_choices::ConsentRecipient,
    },
}

pub(super) async fn write_trusted_persons(
    state: AppState,
    auth: AuthUser,
    lead_id: Uuid,
    body: TrustedPersonsRequest,
    change: Option<StaffPersonChange>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let (added, replaced) = match change {
        None => (None, None),
        Some(StaffPersonChange::Add(person)) => (Some(person), None),
        Some(StaffPersonChange::Replace {
            index,
            base,
            person,
        }) => (Some(person), Some((index, base))),
    };
    let appending = added.is_some();
    if body.version != consent_choices::DISCLOSURE_VERSION {
        return coded(
            StatusCode::CONFLICT,
            "disclosure_version_outdated",
            "Reload the updated disclosure text",
            json!({ "version": consent_choices::DISCLOSURE_VERSION }),
        );
    }
    let language = body.language.trim().to_lowercase();
    if !CONSENT_LANGUAGES.contains(&language.as_str()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Unsupported language");
    }
    if !body.allow_disclosure && (!body.persons.is_empty() || body.consent_given) {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "disclosure_decision_invalid",
            "No disclosure means no named recipients or consent",
            json!({}),
        );
    }
    if body.allow_disclosure && !body.consent_given {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            consent_choices::DISCLOSURE_REQUIRED,
            "Explicit consent to the named people and stated scope is required",
            json!({}),
        );
    }
    let persons = match consent_choices::clean_persons(match added {
        Some(person) => vec![person],
        None => body.persons,
    }) {
        Ok(persons) => persons,
        Err(code) => {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                "At most five trusted persons: name, who they are, optionally how to reach them",
                json!({ "field": consent_choices::persons_error_field(code, "persons"), "max": consent_choices::MAX_RECIPIENTS }),
            );
        }
    };
    if body.allow_disclosure && persons.is_empty() {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            consent_choices::RECIPIENTS_REQUIRED,
            "Name at least one person",
            json!({}),
        );
    }
    if persons.iter().any(|p| p.scope_codes.is_empty()) {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            consent_choices::RECIPIENTS_INVALID,
            "Choose the scope of information for each person",
            json!({ "field": "scope_codes" }),
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let (kind, lead_row) = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let recorded = if kind == AccessKind::Staff {
        match staff_consent_record(
            body.recorded_how.as_deref(),
            body.recorded_note.as_deref(),
            auth.user_id,
        ) {
            Ok(record) => Some(record),
            Err(response) => return response,
        }
    } else {
        None
    };
    let stored_persons = match load_trusted_persons(&mut *tx, lead_id).await {
        Ok(persons) => persons,
        Err(error) => return internal(error, "load trusted persons"),
    };
    let persons = if appending {
        if kind != AccessKind::Staff {
            return err(
                StatusCode::FORBIDDEN,
                "Only staff add a trusted person here",
            );
        }
        let normalized = |person: &consent_choices::ConsentRecipient| {
            consent_choices::clean_persons(vec![person.clone()])
                .ok()
                .and_then(|mut persons| persons.pop())
                .unwrap_or_else(|| person.clone())
        };
        if let Some((index, base)) = &replaced
            && stored_persons
                .get(*index)
                .is_none_or(|stored| normalized(stored) != normalized(base))
        {
            return coded(
                StatusCode::CONFLICT,
                "trusted_person_changed",
                "The person was changed meanwhile; reload the request",
                json!({}),
            );
        }
        let replaced_index = replaced.as_ref().map(|(index, _)| *index);
        let key = consent_choices::person_name_key(&persons[0].name);
        if stored_persons.iter().enumerate().any(|(at, stored)| {
            Some(at) != replaced_index && consent_choices::person_name_key(&stored.name) == key
        }) {
            return coded(
                StatusCode::CONFLICT,
                TRUSTED_PERSON_EXISTS,
                "This person is named already",
                json!({ "field": "name" }),
            );
        }
        match replaced_index {
            Some(index) => {
                let mut list = stored_persons.clone();
                list[index] = persons[0].clone();
                list
            }
            None => {
                if stored_persons.len() >= consent_choices::MAX_RECIPIENTS {
                    return coded(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        consent_choices::RECIPIENTS_INVALID,
                        "At most five trusted persons",
                        json!({ "field": "persons", "max": consent_choices::MAX_RECIPIENTS }),
                    );
                }
                stored_persons.iter().cloned().chain(persons).collect()
            }
        }
    } else {
        persons
    };
    let persons_json = match serde_json::to_value(&persons) {
        Ok(value) => value,
        Err(error) => return internal(error, "encode trusted persons"),
    };
    match if kind == AccessKind::Staff {
        Ok(false)
    } else {
        request_sent(&mut tx, lead_id).await
    } {
        Ok(true)
            if body.allow_disclosure
                && !persons.iter().all(|person| stored_persons.contains(person)) =>
        {
            return request_already_sent();
        }
        Ok(_) => {}
        Err(error) => return internal(error, "check the sent request"),
    }
    if persons.iter().any(|person| {
        !stored_persons.contains(person)
            && person
                .contact
                .as_deref()
                .is_some_and(|contact| !consent_choices::recipient_contact_valid(contact))
    }) {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            consent_choices::RECIPIENTS_INVALID,
            "The contact of a person is a phone number or an e-mail address",
            json!({ "field": "contact" }),
        );
    }
    let today = crate::app_time::today();
    if let Some((index, field)) = persons.iter().enumerate().find_map(|(index, person)| {
        (!stored_persons.contains(person))
            .then(|| consent_choices::missing_person_field(person, today))
            .flatten()
            .map(|field| (index, field))
    }) {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            consent_choices::RECIPIENTS_INVALID,
            match field {
                "phone" => "Enter the phone number this person will call from",
                "birth_date" => "Enter the date of birth of this person",
                _ => "Choose the scope of information for each person",
            },
            json!({ "field": field, "index": index }),
        );
    }
    let custody = match lead_representatives::load(&mut tx, lead_id).await {
        Ok(loaded) => loaded.and_then(|loaded| loaded.representation.answers.custody),
        Err(error) => return internal(error, "load custody"),
    };
    let subject = consent_choices::DisclosureSubject::for_custody(
        kind.as_str(),
        crate::routes::leads::is_minor_on(
            lead_row
                .try_get::<Option<NaiveDate>, _>("date_of_birth")
                .ok()
                .flatten(),
            crate::app_time::today(),
        ),
        custody.as_deref(),
    );
    let current = match consent_choices::current_for(&mut *tx, Some(lead_id), None).await {
        Ok(current) => current,
        Err(error) => return internal(error, "load consent choice"),
    };
    let company_name = match disclosure_company_name(&mut *tx).await {
        Ok(name) => name,
        Err(error) => return internal(error, "load disclosure company"),
    };
    if let Err(error) = sqlx::query(
        "UPDATE leads SET portal_trusted_persons = $2, updated_at = now() WHERE id = $1",
    )
    .bind(lead_id)
    .bind(&persons_json)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "store trusted persons");
    }
    let now = match portal_update_time(&mut tx).await {
        Ok(now) => now,
        Err(error) => return internal(error, "read portal update time"),
    };
    let disclosure = consent_choices::DisclosureDecision {
        allow_disclosure: body.allow_disclosure,
        consent_given: body.consent_given,
        version: body.version,
        language: language.clone(),
        chosen_at: now,
        chosen_by: auth.user_id,
        chosen_by_name: match sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
            .bind(auth.user_id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(name) => name,
            Err(error) => return internal(error, "load disclosure chooser"),
        },
        access_kind: kind.as_str().into(),
        consent_text: consent_choices::disclosure_consent_text_for(
            &language,
            &company_name,
            subject,
        ),
        company_name,
    };
    let marker = json!({
        TRUSTED_PERSONS_MARKER: {
            "at": now,
            "by": auth.user_id,
            "kind": kind.as_str(),
            "hash": value_marker(lead_id, TRUSTED_PERSONS_MARKER, Some(&persons_json.to_string())),
        }
    });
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
        return internal(error, "mark trusted persons");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_trusted_persons_saved",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "count": persons.len(), "access_kind": kind.as_str(), "allow_disclosure": body.allow_disclosure,
                "consent_given": body.consent_given, "text_version": consent_choices::DISCLOSURE_VERSION, "language": language }),
        ),
    )
    .await
    {
        return internal(error, "audit trusted persons");
    }
    let mut choices = current.as_ref().map(|c| c.choices).unwrap_or_default();
    choices.named_recipients = body.allow_disclosure;
    if let Err(error) = sqlx::query(
        r#"INSERT INTO consent_form_choices (
                   template_id, lead_id, patient_id, choices, chosen_by, access_kind,
                   source, language, text_version, recipients, chosen_at, disclosure,
                   recorded_how, recorded_note)
               SELECT $1, l.id, l.prospect_patient_id, $6, $3, $4,
                      CASE WHEN $11::text IS NULL THEN 'lead_portal' ELSE 'staff_recorded' END,
                      $7, $8, $5, $9, $10, $11, $12
               FROM leads l WHERE l.id = $2"#,
    )
    .bind(consent_choices::TEMPLATE)
    .bind(lead_id)
    .bind(auth.user_id)
    .bind(kind.as_str())
    .bind(&persons_json)
    .bind(json!(choices))
    .bind(&language)
    .bind(consent_choices::TEXT_VERSION)
    .bind(now)
    .bind(json!(disclosure))
    .bind(
        recorded
            .as_ref()
            .and_then(|record| record["how"].as_str().map(str::to_string)),
    )
    .bind(
        recorded
            .as_ref()
            .and_then(|record| record["note"].as_str().map(str::to_string)),
    )
    .execute(&mut *tx)
    .await
    {
        return internal(error, "insert consent choices");
    }
    let invalidated = match crate::document_signatures::invalidate_consent_choices(
        &mut tx,
        lead_id,
        auth.user_id,
        true,
    )
    .await
    {
        Ok(requests) => requests,
        Err(error) => return internal(error, "invalidate earlier consent invitations"),
    };
    if let Err(error) = tx.commit().await {
        return internal(error, "commit trusted persons");
    }
    let (invalidated_count, invalidated) = invalidated;
    if invalidated_count > 0 {
        notify_lead_staff(
            &state,
            lead_id,
            "lead_consent_choice_changed",
            "Consent choice changed",
            "The patient changed the consent choice. Create a new consent document and signature invitation.",
        )
        .await;
        let signature_state = state.clone();
        tokio::spawn(async move {
            crate::document_signatures::withdraw_invalidated_consents(
                &signature_state,
                &invalidated,
            )
            .await;
        });
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "trusted_persons", "access_kind": kind.as_str() }),
    )
    .await;
    match request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => internal(error, "load request"),
    }
}

pub(super) const CORRECTION_REASON_MAX_CHARS: usize = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrustedPersonCorrection {
    pub(super) base: consent_choices::ConsentRecipient,
    pub(super) person: Option<consent_choices::ConsentRecipient>,
    pub(super) reason: String,
}

pub(super) async fn correct_trusted_person(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, index)): Path<(Uuid, usize)>,
    Json(body): Json<TrustedPersonCorrection>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let reason = body.reason.trim().to_string();
    if reason.is_empty() || reason.chars().count() > CORRECTION_REASON_MAX_CHARS {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "correction_reason_required",
            "Say why the person is corrected or removed",
            json!({ "field": "reason", "max": CORRECTION_REASON_MAX_CHARS }),
        );
    }
    if let Some(person) = &body.person
        && (person.relation != body.base.relation
            || person.scope_codes != body.base.scope_codes
            || person.scope != body.base.scope)
    {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "trusted_person_scope_patient_only",
            "Who the person is and what may be told is the patient's choice",
            json!({ "field": "scope_codes" }),
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let open: Option<Uuid> = match sqlx::query_scalar(
        r#"SELECT id FROM leads
           WHERE id = $1 AND qualification_status <> 'deleted' AND converted_patient_id IS NULL
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(open) => open,
        Err(error) => return internal(error, "lock lead"),
    };
    if open.is_none() {
        return not_found();
    }
    let stored = match load_trusted_persons(&mut *tx, lead_id).await {
        Ok(persons) => persons,
        Err(error) => return internal(error, "load trusted persons"),
    };
    let normalized = |person: &consent_choices::ConsentRecipient| {
        consent_choices::clean_persons(vec![person.clone()])
            .ok()
            .and_then(|mut persons| persons.pop())
            .unwrap_or_else(|| person.clone())
    };
    let Some(stored_base) = stored
        .get(index)
        .filter(|person| normalized(person) == normalized(&body.base))
        .cloned()
    else {
        return coded(
            StatusCode::CONFLICT,
            "trusted_person_changed",
            "The person was changed meanwhile; reload the request",
            json!({}),
        );
    };
    let mut persons = stored.clone();
    match &body.person {
        Some(person) => persons[index] = person.clone(),
        None => {
            persons.remove(index);
        }
    }
    let persons = match consent_choices::clean_persons(persons) {
        Ok(persons) => persons,
        Err(code) => {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                "Name, who they are, optionally how to reach them",
                json!({ "field": consent_choices::persons_error_field(code, "name") }),
            );
        }
    };
    if body.person.is_some() {
        let edited = &persons[index];
        if *edited == stored[index] {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "nothing_changed",
                "Nothing was changed",
                json!({}),
            );
        }
        if edited
            .contact
            .as_deref()
            .is_some_and(|contact| !consent_choices::recipient_contact_valid(contact))
        {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                consent_choices::RECIPIENTS_INVALID,
                "The contact of a person is a phone number or an e-mail address",
                json!({ "field": "contact" }),
            );
        }
        if let Some(field) = consent_choices::missing_person_field(edited, crate::app_time::today())
        {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                consent_choices::RECIPIENTS_INVALID,
                match field {
                    "phone" => "Enter the phone number this person will call from",
                    "birth_date" => "Enter the date of birth of this person",
                    _ => "Choose the scope of information for each person",
                },
                json!({ "field": field }),
            );
        }
    }
    let persons_json = match serde_json::to_value(&persons) {
        Ok(value) => value,
        Err(error) => return internal(error, "encode trusted persons"),
    };
    if let Err(error) = sqlx::query(
        "UPDATE leads SET portal_trusted_persons = $2, updated_at = now() WHERE id = $1",
    )
    .bind(lead_id)
    .bind(&persons_json)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "store trusted persons");
    }
    let current = match consent_choices::current_for(&mut *tx, Some(lead_id), None).await {
        Ok(current) => current,
        Err(error) => return internal(error, "load consent choice"),
    };
    let base_normalized = normalized(&stored_base);
    let is_base = |person: &consent_choices::ConsentRecipient| {
        *person == stored_base || normalized(person) == base_normalized
    };
    if let Some(current) = current.filter(|current| current.recipients.iter().any(is_base)) {
        let mut recipients = current.recipients.clone();
        if let Some(position) = recipients.iter().position(is_base) {
            match &body.person {
                Some(_) => recipients[position] = persons[index].clone(),
                None => {
                    recipients.remove(position);
                }
            }
        }
        let mut choices = current.choices;
        let mut disclosure = current.disclosure.clone();
        if recipients.is_empty() {
            choices.named_recipients = false;
            if let Some(disclosure) = disclosure.as_mut() {
                disclosure.allow_disclosure = false;
                disclosure.consent_given = false;
            }
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO consent_form_choices (
                   template_id, lead_id, patient_id, choices, chosen_by, access_kind, source,
                   language, text_version, recipients, chosen_at, disclosure,
                   corrected_by, corrected_at, correction_reason)
               SELECT template_id, lead_id, patient_id, $2, chosen_by, access_kind,
                      'staff_correction', language, text_version, $3, chosen_at, $4,
                      $5, now(), $6
               FROM consent_form_choices WHERE id = $1"#,
        )
        .bind(current.id)
        .bind(json!(choices))
        .bind(json!(recipients))
        .bind(disclosure.map(|disclosure| json!(disclosure)))
        .bind(auth.user_id)
        .bind(&reason)
        .execute(&mut *tx)
        .await
        {
            return internal(error, "insert corrected consent choice");
        }
    }
    let action = if body.person.is_some() {
        "corrected"
    } else {
        "withdrawn"
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_trusted_person_corrected",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "action": action, "index": index, "count": persons.len() }),
        ),
    )
    .await
    {
        return internal(error, "audit trusted person correction");
    }
    let invalidated = match crate::document_signatures::invalidate_consent_choices(
        &mut tx,
        lead_id,
        auth.user_id,
        true,
    )
    .await
    {
        Ok(requests) => requests,
        Err(error) => return internal(error, "invalidate earlier consent invitations"),
    };
    if let Err(error) = tx.commit().await {
        return internal(error, "commit trusted person correction");
    }
    let (invalidated_count, invalidated) = invalidated;
    if invalidated_count > 0 {
        let signature_state = state.clone();
        tokio::spawn(async move {
            crate::document_signatures::withdraw_invalidated_consents(
                &signature_state,
                &invalidated,
            )
            .await;
        });
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "trusted_persons", "access_kind": "staff" }),
    )
    .await;
    Json(json!({ "trusted_persons": persons, "action": action })).into_response()
}

#[allow(clippy::result_large_err)]
pub(super) fn consent_purpose(value: &str) -> Result<ConsentPurpose, axum::response::Response> {
    ConsentPurpose::parse(value).ok_or_else(|| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Purpose must be health_data_processing or lead_inquiry_processing",
        )
    })
}

pub(super) async fn give_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<ConsentRequest>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let purpose = match consent_purpose(&body.purpose) {
        Ok(purpose) => purpose,
        Err(response) => return response,
    };
    if body.version != purpose.version() {
        return coded(
            StatusCode::CONFLICT,
            "consent_version_outdated",
            "The consent text has changed; reload the page",
            json!({ "version": purpose.version() }),
        );
    }
    let language = body.language.trim().to_lowercase();
    if !CONSENT_LANGUAGES.contains(&language.as_str()) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Unsupported language");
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
    let recorded_by_staff = if kind == AccessKind::Staff {
        match staff_consent_record(
            body.recorded_how.as_deref(),
            body.recorded_note.as_deref(),
            auth.user_id,
        ) {
            Ok(record) => Some(record),
            Err(response) => return response,
        }
    } else {
        None
    };
    let text_kind = consent_text_kind(
        kind,
        row.try_get::<Option<NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten(),
    );
    let guardianship = match under_guardianship(&mut tx, lead_id).await {
        Ok(value) => value,
        Err(error) => return internal(error, "load custody"),
    };
    let Some(text) = purpose.wording(text_kind, &language, guardianship) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Unsupported language");
    };
    match active_consent(&mut *tx, lead_id, auth.user_id, purpose).await {
        Ok(Some((_, given_at))) => {
            drop(tx);
            return Json(json!({
                "purpose": purpose.consent_type(),
                "given_at": given_at,
                "version": purpose.version(),
            }))
            .into_response();
        }
        Ok(None) => {}
        Err(error) => return internal(error, "load consent"),
    }
    let mut context = json!({
        "source": "lead_portal",
        "purpose": purpose.purpose(),
        "text_version": purpose.version(),
        "language": language,
        "text": text,
        "text_sha256": hex::encode(Sha256::digest(text.as_bytes())),
        "access_kind": kind.as_str(),
        "source_lead_id": lead_id,
    });
    if let Some(record) = &recorded_by_staff {
        context["recorded_by_staff"] = record.clone();
    }
    let (consent_id, given_at): (Uuid, DateTime<Utc>) = match sqlx::query_as(
        r#"INSERT INTO consent_records (user_id, consent_type, granted, granted_at, context, lead_id)
           VALUES ($1, $2, true, now(), $3, $4)
           RETURNING id, granted_at"#,
    )
    .bind(auth.user_id)
    .bind(purpose.consent_type())
    .bind(&context)
    .bind(lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => return internal(error, "insert consent"),
    };
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_consent_given",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "consent_record_id": consent_id,
                "consent_type": purpose.consent_type(),
                "text_version": purpose.version(),
                "language": language,
                "access_kind": kind.as_str(),
                "recorded_how": recorded_by_staff.as_ref().map(|record| record["how"].clone()),
            }),
        ),
    )
    .await
    {
        return internal(error, "audit consent");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit consent");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({
            "change": "consent_given",
            "purpose": purpose.consent_type(),
            "access_kind": kind.as_str(),
        }),
    )
    .await;
    (
        StatusCode::CREATED,
        Json(json!({
            "purpose": purpose.consent_type(),
            "given_at": given_at,
            "version": purpose.version(),
        })),
    )
        .into_response()
}

pub(super) async fn revoke_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<ConsentRevokeRequest>,
) -> axum::response::Response {
    if let Err(response) = require_cabinet_editor(&auth) {
        return response;
    }
    let purpose = match consent_purpose(&body.purpose) {
        Ok(purpose) => purpose,
        Err(response) => return response,
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let kind = match lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some((kind, _))) => kind,
        Ok(None) => return not_found(),
        Err(error) => return internal(error, "lock request"),
    };
    let revoked: Vec<Uuid> = match sqlx::query_scalar(
        r#"UPDATE consent_records
           SET revoked_at = now()
           WHERE lead_id = $1
             AND (user_id = $2 OR context ? 'recorded_by_staff' OR $4)
             AND consent_type = $3
             AND granted = true AND revoked_at IS NULL
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(auth.user_id)
    .bind(purpose.consent_type())
    .bind(kind == AccessKind::Staff)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(ids) => ids,
        Err(error) => return internal(error, "revoke consent"),
    };
    if revoked.is_empty() {
        drop(tx);
        return Json(json!({ "purpose": purpose.consent_type(), "revoked": false }))
            .into_response();
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_portal_consent_revoked",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "consent_record_ids": revoked,
                "consent_type": purpose.consent_type(),
                "access_kind": kind.as_str(),
                "gdpr_article": "7(3)",
            }),
        ),
    )
    .await
    {
        return internal(error, "audit consent revocation");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit consent revocation");
    }
    let (title, body, consent) = match purpose {
        ConsentPurpose::HealthData => (
            "Patient withdrew the consent to process health data",
            "The patient withdrew the consent in the portal (health data). Decide on the documents already uploaded.",
            "health_data",
        ),
        ConsentPurpose::InquiryProcessing => (
            "Patient withdrew the consent to process the request data",
            "The patient withdrew the consent in the portal (request data). Decide how to continue with the request.",
            "inquiry_processing",
        ),
    };
    let lead_name = sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT NULLIF(btrim(concat_ws(' ', NULLIF(btrim(last_name), ''), NULLIF(btrim(first_name), ''))), '')
           FROM leads WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .flatten();
    notify_lead_staff_with(
        &state,
        lead_id,
        "lead_portal_consent_revoked",
        title,
        body,
        Some(json!({ "consent": consent, "lead_name": lead_name })),
    )
    .await;
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({
            "change": "consent_revoked",
            "purpose": purpose.consent_type(),
            "access_kind": kind.as_str(),
        }),
    )
    .await;
    Json(json!({ "purpose": purpose.consent_type(), "revoked": true })).into_response()
}
