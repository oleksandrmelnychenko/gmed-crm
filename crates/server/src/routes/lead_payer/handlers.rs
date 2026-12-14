use super::*;

pub(super) fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": code, "message": message}))).into_response()
}

pub(crate) fn may_view(auth: &AuthUser) -> bool {
    auth.can(Capability::LeadsEdit) || auth.role == Role::CeoAssistant
}

pub(super) async fn get_payer_declaration(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !may_view(&auth) {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        );
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => return database_error(error, "acquire payer declaration"),
    };
    match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM leads WHERE id = $1)")
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(true) => {}
        Ok(false) => return error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => return database_error(error, "load payer declaration lead"),
    }
    let mut payer = match load_payer_state(&mut conn, lead_id).await {
        Ok(payer) => payer,
        Err(error) => return database_error(error, "load payer declaration"),
    };
    if payer.declaration.is_none() {
        match crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut conn, lead_id).await
        {
            Ok(check) => payer.funds_optional = !check.required,
            Err(error) => {
                return database_error(error, "load payer declaration enhanced check");
            }
        }
    }
    if let Some(declaration) = payer.declaration.as_mut()
        && let Err(error) = crate::routes::lead_invoice_recipient::fill_section_seven(
            &mut conn,
            lead_id,
            declaration,
        )
        .await
    {
        return database_error(error, "load invoice recipient");
    }
    let representation = match lead_representatives::load(&mut conn, lead_id).await {
        Ok(loaded) => loaded.unwrap_or_default().representation,
        Err(error) => return database_error(error, "load payer declaration representatives"),
    };
    let package = match crate::routes::lead_payer_package::status_summary(&mut conn, lead_id).await
    {
        Ok(package) => package,
        Err(error) => return database_error(error, "load payer signature package"),
    };
    let mut payload = payer.payload();
    payload["funds"] = match crate::routes::lead_funds::load_lead_funds(&mut conn, lead_id).await {
        Ok(funds) => funds
            .as_ref()
            .map(crate::routes::lead_funds::LeadFunds::to_json)
            .unwrap_or(Value::Null),
        Err(error) => return database_error(error, "load payer declaration funds"),
    };
    let required = json!(contact_consent_required(
        payer.declaration.as_ref(),
        &representation
    ));
    payload["status"]["contact_consent_required"] = required.clone();
    payload["status"]["cost_estimate_consent_required"] = required.clone();
    payload["status"]["payer_package"] = package;
    payload["status"]["identification"] =
        match identification_status(&mut conn, lead_id, &payer).await {
            Ok(value) => value,
            Err(error) => return database_error(error, "load payer identification"),
        };
    payload["status"]["minor"] = json!(representation.minor);
    payload["status"]["representatives"] = json!(
        representation
            .representatives
            .iter()
            .filter(|person| representation.minor && person.slot.is_some())
            .map(|person| representative_json(person, &representation))
            .collect::<Vec<_>>()
    );
    payload["status"]["payer_representative"] = payer
        .declaration
        .as_ref()
        .and_then(|declaration| {
            lead_representatives::payer_same_person(&representation, Some(declaration))
        })
        .and_then(|id| representation.find(id))
        .map(|person| representative_json(person, &representation))
        .unwrap_or(Value::Null);
    if payload["declaration"].is_object() {
        payload["declaration"]["contact_consent_required"] = required.clone();
        payload["declaration"]["cost_estimate_consent_required"] = required;
        match consent_recorded_ways(&mut conn, lead_id).await {
            Ok(ways) => {
                for (key, value) in ways {
                    payload["declaration"][key] = value;
                }
            }
            Err(error) => return database_error(error, "load payer consent ways"),
        }
        let (organisation, _) = match crate::risk::cabinet::payer_extras(&mut conn, lead_id).await {
            Ok(extras) => extras,
            Err(error) => return database_error(error, "load payer organisation details"),
        };
        let locked = match payer_statement_submitted(&mut conn, lead_id).await {
            Ok(locked) => locked,
            Err(error) => return database_error(error, "load payer statement"),
        };
        for key in ["organisation_legal_form", "organisation_register_number"] {
            payload["declaration"][key] = organisation[key].clone();
        }
        payload["declaration"]["organisation_details_locked"] = json!(locked);
        let entered_by = match payment_route_entered_by(&mut conn, lead_id).await {
            Ok(entered_by) => entered_by,
            Err(error) => return database_error(error, "load payment route source"),
        };
        payload["declaration"]["payment_route_source"] = json!(
            payer
                .declaration
                .as_ref()
                .and_then(|declaration| payment_route_source(declaration, entered_by.as_deref()))
        );
    }
    Json(payload).into_response()
}

pub(super) fn representative_json(
    person: &lead_representatives::Representative,
    representation: &lead_representatives::Representation,
) -> Value {
    json!({
        "id": person.id,
        "slot": person.slot,
        "relation": person.relation,
        "guardian": person.is_guardian_of_minor(representation.answers.custody()),
        "name": person.name(),
        "first_name": person.first_name,
        "last_name": person.last_name,
        "date_of_birth": person.date_of_birth.map(|date| date.format("%Y-%m-%d").to_string()),
        "address_supplement": person.extras.address_supplement,
        "street": person.extras.street,
        "zip": person.extras.zip,
        "city": person.extras.city,
        "country": person.extras.country,
        "citizenships": person.extras.citizenships,
        "email": person.email,
        "phone": person.phone,
    })
}

pub(crate) fn contact_consent_required(
    declaration: Option<&Declaration>,
    representation: &lead_representatives::Representation,
) -> bool {
    lead_representatives::payer_same_person(representation, declaration).is_none()
}

pub(super) async fn save_payer_declaration(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<DeclarationInput>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return database_error(error, "begin payer declaration"),
    };
    let lead = match sqlx::query(
        r#"SELECT converted_patient_id, qualification_status, prospect_patient_id
           FROM leads WHERE id = $1 FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => return database_error(error, "lock payer declaration lead"),
    };
    if lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
        .is_some()
    {
        return error(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted; its payer declaration belongs to the patient record",
        );
    }
    if lead
        .try_get::<String, _>("qualification_status")
        .unwrap_or_default()
        == "deleted"
    {
        return error(StatusCode::CONFLICT, "lead_deleted", "The lead is deleted");
    }
    let previous = match load_payer_state(&mut tx, lead_id).await {
        Ok(payer) => payer.declaration,
        Err(error) => return database_error(error, "load previous payer declaration"),
    };
    let mut declaration =
        match declaration_from_input(&body, previous.as_ref(), crate::app_time::today()) {
            Ok(declaration) => declaration,
            Err(code) => {
                let field = portal_field_of(code)
                    .strip_prefix("payer_")
                    .unwrap_or("payer");
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({
                        "error": code,
                        "field": field,
                        "message": "Invalid payer declaration",
                    })),
                )
                    .into_response();
            }
        };
    let representation = match lead_representatives::load(&mut tx, lead_id).await {
        Ok(loaded) => loaded.unwrap_or_default().representation,
        Err(error) => return database_error(error, "load payer representatives"),
    };
    let given_birth_date = declaration.date_of_birth;
    if let Err(code) = fit_to_representation(&mut declaration, &representation, previous.as_ref()) {
        let message = match code {
            "payer_self_minor" => {
                "A minor does not pay: a parent or legal representative, or a third party pays"
            }
            "payer_representative_not_minor" => {
                "Only a minor's parent or legal representative can be named as paying representative"
            }
            _ => "Choose a current parent or legal representative of the minor",
        };
        return error(StatusCode::UNPROCESSABLE_ENTITY, code, message);
    }
    if let Err(error) = fill_paying_parent_birth_date(
        &mut tx,
        lead_id,
        &representation,
        &declaration,
        given_birth_date,
        auth.user_id,
    )
    .await
    {
        return database_error(error, "fill the paying parent's birth date");
    }
    declaration.own_account_answered = body.acts_on_own_account.is_some()
        || previous
            .as_ref()
            .is_some_and(|previous| previous.own_account_answered);
    declaration.keep_patient_consents(previous.as_ref());
    if declaration.is_third_party()
        && declaration.payer_informed_at.is_none()
        && let Some(previous) = previous.as_ref().filter(|previous| {
            previous.is_third_party()
                && previous.payer_informed_at.is_some()
                && previous.same_payer(&declaration)
        })
    {
        match crate::routes::lead_payer_link::link_sent_for(
            &mut tx,
            lead_id,
            &declaration.payer_key(),
        )
        .await
        {
            Ok(true) => {
                declaration.payer_informed_at = previous.payer_informed_at;
                declaration.payer_informed_by = previous.payer_informed_by;
                declaration.payer_informed_via = previous.payer_informed_via.clone();
            }
            Ok(false) => {}
            Err(error) => return database_error(error, "load payer link e-mails"),
        }
    }
    if let Some(document_id) = declaration.source_of_funds_document_id {
        let prospect: Option<Uuid> = lead.try_get("prospect_patient_id").unwrap_or_default();
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM documents
                   WHERE id = $1 AND file_deleted_at IS NULL AND status <> 'archived'
                     AND (lead_id = $2 OR ($3::uuid IS NOT NULL AND patient_id = $3)))"#,
        )
        .bind(document_id)
        .bind(lead_id)
        .bind(prospect)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(true) => {}
            Ok(false) => {
                return error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "source_of_funds_document_invalid",
                    "The evidence document does not belong to this lead",
                );
            }
            Err(error) => return database_error(error, "validate source of funds document"),
        }
    }
    if body.payer_informed && declaration.is_third_party() {
        let earlier = previous
            .as_ref()
            .filter(|previous| previous.same_payer(&declaration))
            .filter(|previous| {
                previous.payer_informed_by.is_some()
                    || previous.payer_informed_via.as_deref() == Some(INFORMED_VIA_LINK)
            })
            .and_then(|previous| {
                previous.payer_informed_at.map(|at| {
                    (
                        at,
                        previous.payer_informed_by,
                        previous.payer_informed_via.clone(),
                    )
                })
            });
        let (at, by, via) = match earlier {
            Some(earlier) => earlier,
            None => match crate::routes::lead_portal_intake::portal_update_time(&mut tx).await {
                Ok(at) => (at, Some(auth.user_id), None),
                Err(error) => return database_error(error, "read payer confirmation time"),
            },
        };
        declaration.payer_informed_at = Some(at);
        declaration.payer_informed_by = by;
        declaration.payer_informed_via = via;
    }
    let identity_changed = previous
        .as_ref()
        .is_none_or(|previous| !previous.same_identity(&declaration));
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return database_error(error, "load contracting parents"),
        };
    if previous.as_ref() == Some(&declaration) {
        let mask = match save_staff_organisation_mask(&mut tx, lead_id, &body).await {
            Ok(Ok(changed)) => changed,
            Ok(Err(response)) => return response,
            Err(error) => return database_error(error, "save payer organisation details"),
        };
        if mask.is_empty() {
            drop(tx);
            return get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await;
        }
        let mut event = audit::domain_event(
            "update_lead_payer_declaration",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            Value::Null,
        );
        event.context = json!({
            "changed_fields": mask,
            "lead_id": lead_id,
            "payer_kind": declaration.payer_kind,
            "identity_changed": false,
        });
        if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
            return database_error(error, "audit payer organisation details");
        }
        if let Err(error) = tx.commit().await {
            return database_error(error, "commit payer organisation details");
        }
        crate::realtime::publish_lead_event(
            &state,
            Some(auth.user_id),
            "lead.updated",
            lead_id,
            json!({ "payer_declaration_updated": true }),
        )
        .await;
        return get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await;
    }
    if let Err(error) = store_declaration(
        &mut tx,
        lead_id,
        &declaration,
        Some(auth.user_id),
        identity_changed,
    )
    .await
    {
        return database_error(error, "save payer declaration");
    }
    if let Err(error) =
        record_payer_person_change(&mut tx, lead_id, previous.as_ref(), &declaration).await
    {
        return database_error(error, "record payer person change");
    }
    if let Err(error) = crate::routes::lead_payer_link::payer_changed_in_tx(
        &mut tx,
        lead_id,
        previous.as_ref(),
        &mut declaration,
        Some(auth.user_id),
    )
    .await
    {
        return database_error(error, "reset payer link");
    }
    let mask_changed = match save_staff_organisation_mask(&mut tx, lead_id, &body).await {
        Ok(Ok(changed)) => changed,
        Ok(Err(response)) => return response,
        Err(error) => return database_error(error, "save payer organisation details"),
    };
    let mut changed_fields = changed_json_fields(
        &previous
            .as_ref()
            .map(Declaration::to_json)
            .unwrap_or(Value::Null),
        &declaration.to_json(),
    );
    changed_fields.extend(mask_changed.iter().map(|key| key.to_string()));
    let mut event = audit::domain_event(
        "update_lead_payer_declaration",
        Some(auth.user_id),
        "lead",
        Some(lead_id),
        Value::Null,
    );
    event.context = json!({
        "changed_fields": changed_fields,
        "lead_id": lead_id,
        "payer_kind": declaration.payer_kind,
        "identity_changed": identity_changed,
        "self_funds_entered_by": declaration.self_funds_entered_by,
        "missing": declaration.missing().iter().map(|reason| reason.code()).collect::<Vec<_>>(),
    });
    if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
        return database_error(error, "audit payer declaration");
    }
    if let Err(error) = sync_order_payers(&mut tx, lead_id, &declaration, Some(auth.user_id)).await
    {
        return database_error(error, "sync order payer");
    }
    if let Err(error) = crate::routes::lead_invoice_recipient::follow_staff_payer(
        &mut tx,
        lead_id,
        &declaration,
        auth.user_id,
    )
    .await
    {
        return database_error(error, "follow payer with invoice recipient");
    }
    if let Err(error) = outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        return database_error(error, "outdate framework contract");
    }
    if let Err(error) = tx.commit().await {
        return database_error(error, "commit payer declaration");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.updated",
        lead_id,
        json!({ "payer_declaration_updated": true }),
    )
    .await;
    get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await
}

pub(super) async fn save_staff_payment_route(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let patch = match PortalBillingPatch::parse(&body) {
        Ok(patch) => patch,
        Err(error) => return staff_route_error(error),
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return database_error(error, "begin staff payment route"),
    };
    let lead = match sqlx::query(
        "SELECT converted_patient_id, qualification_status FROM leads WHERE id = $1 FOR UPDATE",
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => return database_error(error, "lock staff payment route lead"),
    };
    if lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
        .is_some()
    {
        return error(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted; its payer declaration belongs to the patient record",
        );
    }
    if lead
        .try_get::<String, _>("qualification_status")
        .unwrap_or_default()
        == "deleted"
    {
        return error(StatusCode::CONFLICT, "lead_deleted", "The lead is deleted");
    }
    let current = match load_declaration(&mut tx, lead_id).await {
        Ok(current) => current,
        Err(error) => return database_error(error, "load staff payment route declaration"),
    };
    let form_sent: bool =
        match sqlx::query_scalar("SELECT portal_submitted_at IS NOT NULL FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_one(&mut *tx)
            .await
        {
            Ok(sent) => sent,
            Err(error) => return database_error(error, "load staff payment route form"),
        };
    let Some(current) = current.filter(|current| form_sent || current.is_third_party()) else {
        return error(
            StatusCode::CONFLICT,
            "payer_not_third_party",
            "Staff enter the payment route of a third-party payer or of a sent form only",
        );
    };
    let (next, changed) = match apply_payment_route_patch(&current, &patch) {
        Ok(applied) => applied,
        Err(error) => return staff_route_error(error),
    };
    if changed.is_empty() {
        drop(tx);
        return get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await;
    }
    if let Err(error) = store_declaration(&mut tx, lead_id, &next, Some(auth.user_id), false).await
    {
        return database_error(error, "save staff payment route");
    }
    if let Err(error) = set_payment_route_entered_by(&mut tx, lead_id, ROUTE_ENTERED_BY_STAFF).await
    {
        return database_error(error, "mark staff payment route");
    }
    if let Err(error) = sqlx::query(
        "UPDATE lead_payer_statements SET payment_route_marker = NULL WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(&mut *tx)
    .await
    {
        return database_error(error, "clear payer link route marker");
    }
    let event = audit::domain_event(
        "lead_payer_payment_route_updated_by_staff",
        Some(auth.user_id),
        "lead",
        Some(lead_id),
        json!({ "fields": changed, "lead_id": lead_id }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
        return database_error(error, "audit staff payment route");
    }
    if let Err(error) = crate::risk::store::reassess(
        &mut tx,
        lead_id,
        crate::risk::store::Cause::Staff,
        Some(auth.user_id),
    )
    .await
    {
        return database_error(error, "reassess risk after staff payment route");
    }
    if let Err(error) = tx.commit().await {
        return database_error(error, "commit staff payment route");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.updated",
        lead_id,
        json!({ "payer_declaration_updated": true }),
    )
    .await;
    get_payer_declaration(State(state), Extension(auth), Path(lead_id)).await
}

pub(super) fn staff_route_error(failure: PortalBillingError) -> Response {
    match failure {
        PortalBillingError::Invalid { field, message } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": "invalid_field", "field": field, "message": message })),
        )
            .into_response(),
        PortalBillingError::Database(failure) => database_error(failure, "staff payment route"),
        PortalBillingError::RouteByPayer | PortalBillingError::NotDeclared => error(
            StatusCode::CONFLICT,
            "payer_not_third_party",
            "Staff enter the payment route of a third-party payer only",
        ),
    }
}

pub(super) async fn payer_statement_submitted(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM lead_payer_statements
                       WHERE lead_id = $1 AND submitted_at IS NOT NULL)",
    )
    .bind(lead_id)
    .fetch_one(conn)
    .await
}

pub(super) async fn save_staff_organisation_mask(
    conn: &mut PgConnection,
    lead_id: Uuid,
    body: &DeclarationInput,
) -> Result<Result<Vec<&'static str>, Response>, sqlx::Error> {
    let mut mask = serde_json::Map::new();
    for (key, value) in [
        ("organisation_legal_form", &body.organisation_legal_form),
        (
            "organisation_register_number",
            &body.organisation_register_number,
        ),
    ] {
        if let Some(value) = value {
            mask.insert(
                key.to_string(),
                value.clone().map(Value::String).unwrap_or(Value::Null),
            );
        }
    }
    if mask.is_empty() || payer_statement_submitted(&mut *conn, lead_id).await? {
        return Ok(Ok(Vec::new()));
    }
    Ok(
        crate::risk::cabinet::save_organisation_mask(conn, lead_id, &mask)
            .await?
            .map_err(|error| error.into_response()),
    )
}

pub(crate) async fn payer_legal_form(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(NULLIF(btrim(s.legal_form), ''),
                           NULLIF(btrim(d.organisation_legal_form), ''))
           FROM lead_payer_declarations d
           LEFT JOIN lead_payer_statements s ON s.lead_id = d.lead_id
           WHERE d.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(conn)
    .await
    .map(Option::flatten)
}

pub(crate) fn organisation_full_name(name: String, legal_form: Option<&str>) -> String {
    let Some(legal_form) = legal_form.map(str::trim).filter(|form| !form.is_empty()) else {
        return name;
    };
    let names_it = name
        .to_lowercase()
        .split_whitespace()
        .any(|word| word == legal_form.to_lowercase());
    if names_it || name.to_lowercase().ends_with(&legal_form.to_lowercase()) {
        name
    } else {
        format!("{name} {legal_form}")
    }
}

pub(super) async fn store_declaration(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
    actor: Option<Uuid>,
    identity_changed: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, acts_on_own_account, beneficial_owner_name,
               beneficial_owner_note, source_of_funds, source_of_funds_description,
               source_of_funds_document_id, first_name, last_name, date_of_birth,
               place_of_birth, address_supplement, street, zip, city, country, citizenships, relationship,
               email, phone, payer_informed_at, payer_informed_by,
               identity_changed_at, created_by, updated_by, own_account_answered,
               payer_type, organisation_name, relationship_kind, contact_consent_at,
               invoice_vat_id, invoice_tax_number,
               payment_method, payment_method_details, account_country, account_holder,
               bank_name, via_third_party, via_third_party_details, identity_adopted_at,
               identity_adopted_key, cost_estimate_consent_at, self_funds_source,
               self_funds_description, payer_funds_source_stated,
               payer_funds_description_stated, messenger, payer_representative_id,
               self_funds_entered_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $49, $13, $14, $15,
                   $16, $17, $18, $19, $20, $23, $24, clock_timestamp(), $21, $21, $25,
                   $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36, $37, $38, $39,
                   $40, $41, $42, $43, $44, $45, $46, $47, $48)
           ON CONFLICT (lead_id) DO UPDATE SET
               payer_kind = EXCLUDED.payer_kind,
               payer_representative_id = EXCLUDED.payer_representative_id,
               payer_type = EXCLUDED.payer_type,
               organisation_name = EXCLUDED.organisation_name,
               relationship_kind = EXCLUDED.relationship_kind,
               contact_consent_at = EXCLUDED.contact_consent_at,
               cost_estimate_consent_at = EXCLUDED.cost_estimate_consent_at,
               -- How a consent was given goes with the consent (QA 2026-11-01, Z2).
               contact_consent_recorded_how = CASE WHEN EXCLUDED.contact_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.contact_consent_recorded_how END,
               contact_consent_recorded_note = CASE WHEN EXCLUDED.contact_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.contact_consent_recorded_note END,
               cost_estimate_consent_recorded_how = CASE WHEN EXCLUDED.cost_estimate_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.cost_estimate_consent_recorded_how END,
               cost_estimate_consent_recorded_note = CASE WHEN EXCLUDED.cost_estimate_consent_at IS NULL
                   THEN NULL ELSE lead_payer_declarations.cost_estimate_consent_recorded_note END,
               acts_on_own_account = EXCLUDED.acts_on_own_account,
               own_account_answered = EXCLUDED.own_account_answered,
               beneficial_owner_name = EXCLUDED.beneficial_owner_name,
               beneficial_owner_note = EXCLUDED.beneficial_owner_note,
               source_of_funds = EXCLUDED.source_of_funds,
               source_of_funds_description = EXCLUDED.source_of_funds_description,
               source_of_funds_document_id = EXCLUDED.source_of_funds_document_id,
               first_name = EXCLUDED.first_name,
               last_name = EXCLUDED.last_name,
               date_of_birth = EXCLUDED.date_of_birth,
               place_of_birth = EXCLUDED.place_of_birth,
               address_supplement = EXCLUDED.address_supplement,
               street = EXCLUDED.street,
               zip = EXCLUDED.zip,
               city = EXCLUDED.city,
               country = EXCLUDED.country,
               citizenships = EXCLUDED.citizenships,
               relationship = EXCLUDED.relationship,
               email = EXCLUDED.email,
               phone = EXCLUDED.phone,
               payer_informed_at = EXCLUDED.payer_informed_at,
               payer_informed_by = EXCLUDED.payer_informed_by,
               -- Where the record came from goes with it (owner decision
               -- 2026-11-13: the payer's own link).
               payer_informed_via = CASE
                   WHEN EXCLUDED.payer_informed_at
                        IS NOT DISTINCT FROM lead_payer_declarations.payer_informed_at
                   THEN lead_payer_declarations.payer_informed_via ELSE NULL END,
               invoice_vat_id = EXCLUDED.invoice_vat_id,
               invoice_tax_number = EXCLUDED.invoice_tax_number,
               payment_method = EXCLUDED.payment_method,
               payment_method_details = EXCLUDED.payment_method_details,
               account_country = EXCLUDED.account_country,
               account_holder = EXCLUDED.account_holder,
               bank_name = EXCLUDED.bank_name,
               via_third_party = EXCLUDED.via_third_party,
               via_third_party_kind = CASE WHEN EXCLUDED.via_third_party IS TRUE
                   THEN lead_payer_declarations.via_third_party_kind ELSE NULL END,
               via_third_party_details = EXCLUDED.via_third_party_details,
               -- Who gave the route stays while the route stays; a write
               -- that changes it names its author afterwards (the payer
               -- link, staff's route endpoint) or leaves none (the cabinet).
               payment_route_entered_by = CASE
                   WHEN ROW(EXCLUDED.payment_method, EXCLUDED.payment_method_details,
                            EXCLUDED.account_country, EXCLUDED.account_holder,
                            EXCLUDED.bank_name, EXCLUDED.via_third_party,
                            EXCLUDED.via_third_party_details)
                        IS NOT DISTINCT FROM
                        ROW(lead_payer_declarations.payment_method,
                            lead_payer_declarations.payment_method_details,
                            lead_payer_declarations.account_country,
                            lead_payer_declarations.account_holder,
                            lead_payer_declarations.bank_name,
                            lead_payer_declarations.via_third_party,
                            lead_payer_declarations.via_third_party_details)
                   THEN lead_payer_declarations.payment_route_entered_by ELSE NULL END,
               identity_adopted_at = EXCLUDED.identity_adopted_at,
               identity_adopted_key = EXCLUDED.identity_adopted_key,
               self_funds_source = EXCLUDED.self_funds_source,
               self_funds_description = EXCLUDED.self_funds_description,
               self_funds_entered_by = EXCLUDED.self_funds_entered_by,
               payer_funds_source_stated = EXCLUDED.payer_funds_source_stated,
               payer_funds_description_stated = EXCLUDED.payer_funds_description_stated,
               messenger = EXCLUDED.messenger,
               identity_changed_at = CASE WHEN $22 THEN clock_timestamp()
                                          ELSE lead_payer_declarations.identity_changed_at END,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(&declaration.payer_kind)
    .bind(declaration.acts_on_own_account)
    .bind(&declaration.beneficial_owner_name)
    .bind(&declaration.beneficial_owner_note)
    .bind(&declaration.source_of_funds)
    .bind(&declaration.source_of_funds_description)
    .bind(declaration.source_of_funds_document_id)
    .bind(&declaration.first_name)
    .bind(&declaration.last_name)
    .bind(declaration.date_of_birth)
    .bind(&declaration.place_of_birth)
    .bind(&declaration.street)
    .bind(&declaration.zip)
    .bind(&declaration.city)
    .bind(&declaration.country)
    .bind(&declaration.citizenships)
    .bind(&declaration.relationship)
    .bind(&declaration.email)
    .bind(&declaration.phone)
    .bind(actor)
    .bind(identity_changed)
    .bind(declaration.payer_informed_at)
    .bind(declaration.payer_informed_by)
    .bind(declaration.own_account_answered)
    .bind(&declaration.payer_type)
    .bind(&declaration.organisation_name)
    .bind(&declaration.relationship_kind)
    .bind(declaration.contact_consent_at)
    .bind(&declaration.invoice_vat_id)
    .bind(&declaration.invoice_tax_number)
    .bind(&declaration.payment_method)
    .bind(&declaration.payment_method_details)
    .bind(&declaration.account_country)
    .bind(&declaration.account_holder)
    .bind(&declaration.bank_name)
    .bind(declaration.via_third_party)
    .bind(&declaration.via_third_party_details)
    .bind(declaration.identity_adopted_at)
    .bind(&declaration.identity_adopted_key)
    .bind(declaration.cost_estimate_consent_at)
    .bind(&declaration.self_funds_source)
    .bind(&declaration.self_funds_description)
    .bind(&declaration.payer_funds_source_stated)
    .bind(&declaration.payer_funds_description_stated)
    .bind(&declaration.messenger)
    .bind(declaration.payer_representative_id)
    .bind(&declaration.self_funds_entered_by)
    .bind(&declaration.address_supplement)
    .execute(conn)
    .await
    .map(|_| ())
}
