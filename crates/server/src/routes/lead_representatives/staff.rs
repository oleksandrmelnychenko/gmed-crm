use super::*;

pub(crate) async fn upload_lead_representative_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    multipart: Multipart,
) -> axum::response::Response {
    store_staff_upload(
        state,
        auth,
        lead_id,
        representative_id,
        multipart,
        UploadKind::RepresentativeIdentity,
    )
    .await
}

pub(crate) async fn upload_lead_representative_authority_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    multipart: Multipart,
) -> axum::response::Response {
    store_staff_upload(
        state,
        auth,
        lead_id,
        representative_id,
        multipart,
        UploadKind::RepresentativeAuthority,
    )
    .await
}

pub(super) async fn store_staff_upload(
    state: AppState,
    auth: AuthUser,
    lead_id: Uuid,
    representative_id: Uuid,
    mut multipart: Multipart,
    upload_kind: UploadKind,
) -> axum::response::Response {
    if let Err(response) = require_staff_editor(&auth) {
        return response;
    }
    {
        let mut tx = match state.db.begin().await {
            Ok(tx) => tx,
            Err(error) => return intake::internal(error, "begin"),
        };
        if let Err(response) = lock_open_lead(&mut tx, lead_id).await {
            return response;
        }
    }
    let person = match upload_target(&state, lead_id, representative_id).await {
        Ok(Some(name)) => name,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Representative not found"),
        Err(error) => return intake::internal(error, "resolve representative"),
    };
    let (file_name, content_type, data) = match intake::read_upload_file(&mut multipart).await {
        Ok(file) => file,
        Err(response) => return response,
    };
    let sha256 = intake::content_sha256(&data);
    let duplicate = match state.db.acquire().await {
        Ok(mut conn) => {
            intake::is_duplicate_upload(
                &mut conn,
                lead_id,
                upload_kind,
                Some(representative_id),
                &sha256,
            )
            .await
        }
        Err(error) => Err(error),
    };
    match duplicate {
        Ok(false) => {}
        Ok(true) => return intake::duplicate_document(),
        Err(error) => return intake::internal(error, "check duplicate upload"),
    }
    let stored = match intake::store_upload_document(
        &state,
        lead_id,
        upload_kind,
        &person,
        &file_name,
        content_type.as_deref(),
        &data,
        auth.user_id,
        true,
    )
    .await
    {
        Ok(stored) => stored,
        Err(response) => return response,
    };
    let action = match upload_kind {
        UploadKind::RepresentativeAuthority => "staff_upload_representative_authority",
        _ => "staff_upload_representative_identity",
    };
    let registered: Result<Result<Loaded, axum::response::Response>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        if let Err(response) = lock_open_lead(&mut tx, lead_id).await {
            return Ok(Err(response));
        }
        if !ensure_row_for_upload(&mut tx, lead_id, representative_id, auth.user_id).await? {
            return Ok(Err(intake::err(
                StatusCode::NOT_FOUND,
                "Representative not found",
            )));
        }
        sqlx::query(
            r#"INSERT INTO lead_portal_uploads
                   (document_id, lead_id, uploaded_by, access_kind, consent_record_id, kind,
                    representative_id, reviewed_at, reviewed_by)
               VALUES ($1, $2, $3, $4, NULL, $5, $6, now(), $3)"#,
        )
        .bind(stored.document_id)
        .bind(lead_id)
        .bind(auth.user_id)
        .bind(ACCESS_STAFF)
        .bind(upload_kind.as_str())
        .bind(representative_id)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                action,
                Some(auth.user_id),
                "document",
                Some(stored.document_id),
                json!({
                    "lead_id": lead_id,
                    "representative_id": representative_id,
                    "kind": upload_kind.as_str(),
                    "mime_type": stored.mime_type,
                    "file_size": stored.file_size,
                }),
            ),
        )
        .await?;
        let Some(loaded) = load(&mut tx, lead_id).await? else {
            return Ok(Err(intake::err(StatusCode::NOT_FOUND, "Lead not found")));
        };
        tx.commit().await?;
        Ok(Ok(loaded))
    }
    .await;
    let loaded = match registered {
        Ok(Ok(loaded)) => loaded,
        Ok(Err(response)) => {
            intake::discard_stored_document(&state, stored.document_id, &stored.storage_key).await;
            return response;
        }
        Err(error) => {
            intake::discard_stored_document(&state, stored.document_id, &stored.storage_key).await;
            return intake::internal(error, "register staff upload");
        }
    };
    publish_staff_change(&state, lead_id, auth.user_id).await;
    (
        StatusCode::CREATED,
        Json(json!({
            "document_id": stored.document_id,
            "representation": staff_payload(&loaded),
        })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
pub(super) fn require_staff_editor(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::LeadsEdit)?;
    if lead_payer::may_view(auth) {
        Ok(())
    } else {
        Err(intake::err(
            StatusCode::FORBIDDEN,
            "Insufficient permissions",
        ))
    }
}

pub(super) async fn lock_open_lead(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<(), axum::response::Response> {
    let lead = sqlx::query(
        "SELECT converted_patient_id, qualification_status FROM leads WHERE id = $1 FOR UPDATE",
    )
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| intake::internal(error, "lock lead"))?
    .ok_or_else(|| intake::err(StatusCode::NOT_FOUND, "Lead not found"))?;
    if lead
        .try_get::<String, _>("qualification_status")
        .is_ok_and(|status| status == "deleted")
    {
        return Err(intake::coded(
            StatusCode::CONFLICT,
            "lead_deleted",
            "The lead is deleted",
            json!({}),
        ));
    }
    if lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten()
        .is_some()
    {
        return Err(intake::coded(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted; its representation belongs to the patient record",
            json!({}),
        ));
    }
    Ok(())
}

pub(super) async fn publish_staff_change(state: &AppState, lead_id: Uuid, user_id: Uuid) {
    crate::realtime::publish_lead_event(
        state,
        Some(user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": REPRESENTATION_MARKER }),
    )
    .await;
}

pub(crate) const CUSTODY_CHANGE_PAYER_ROLE: &str = "custody_change_payer_role";

pub(crate) struct BillingRolesBefore {
    pub(super) placed: Vec<(Uuid, String)>,
    pub(super) roles: crate::routes::lead_parent_billing_role::CurrentRoles,
}

impl BillingRolesBefore {
    pub(super) async fn load(
        conn: &mut PgConnection,
        lead_id: Uuid,
        before: &Representation,
    ) -> Result<Option<Self>, sqlx::Error> {
        let Some(roles) =
            crate::routes::lead_parent_billing_role::current_roles(conn, lead_id).await?
        else {
            return Ok(None);
        };
        let placed = before
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
            .map(|person| (person.id, person.name()))
            .collect();
        Ok(Some(Self { placed, roles }))
    }

    pub(crate) async fn load_before_contacts(
        conn: &mut PgConnection,
        lead_id: Uuid,
    ) -> Result<Option<Self>, sqlx::Error> {
        let Some(loaded) = load(conn, lead_id).await? else {
            return Ok(None);
        };
        Self::load(conn, lead_id, &loaded.representation).await
    }

    pub(crate) async fn contacts_refusal(
        &self,
        conn: &mut PgConnection,
        lead_id: Uuid,
    ) -> Result<Option<axum::response::Response>, sqlx::Error> {
        let after = load(conn, lead_id)
            .await?
            .unwrap_or_default()
            .representation;
        Ok(after.minor.then(|| self.refusal(&after)).flatten())
    }

    pub(super) fn refusal(&self, after: &Representation) -> Option<axum::response::Response> {
        let losing = |id: &&Uuid| {
            self.placed.iter().any(|(placed, _)| placed == *id)
                && !after.find(**id).is_some_and(|person| person.slot.is_some())
        };
        let (person, role) = self
            .roles
            .paying
            .iter()
            .find(losing)
            .map(|id| (*id, "payer"))
            .or_else(|| {
                self.roles
                    .receiving
                    .iter()
                    .find(losing)
                    .map(|id| (*id, "invoice_recipient"))
            })?;
        Some(intake::coded(
            StatusCode::CONFLICT,
            CUSTODY_CHANGE_PAYER_ROLE,
            "The parent who loses the custody pays or receives the invoices; name another payer or invoice recipient first",
            json!({
                "field": "custody",
                "contact_id": person,
                "contact_name": after.find(person).map(Representative::name).or_else(|| {
                    self.placed
                        .iter()
                        .find(|(placed, _)| *placed == person)
                        .map(|(_, name)| name.clone())
                }),
                "role": role,
            }),
        ))
    }
}

pub(crate) async fn set_lead_custody(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = require_staff_editor(&auth) {
        return response;
    }
    let custody = match body.as_object().and_then(|body| body.get("custody")) {
        Some(value)
            if body.as_object().is_some_and(|body| {
                body.keys()
                    .all(|key| key == "custody" || key == "custodian_id")
            }) =>
        {
            match parse_custody(value) {
                Ok(custody) => custody,
                Err(()) => {
                    return invalid_key("custody", "joint, sole_parent or guardian is expected");
                }
            }
        }
        _ => return invalid_key("custody", "Only the custody is stated here"),
    };
    let custodian = match body.get("custodian_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => match Uuid::parse_str(text.trim()) {
            Ok(id) => Some(id),
            Err(_) => return invalid_key("custodian_id", "A trusted contact id is expected"),
        },
        Some(_) => return invalid_key("custodian_id", "A trusted contact id is expected"),
    };
    if custodian.is_some() && custody.as_deref() != Some(CUSTODY_SOLE_PARENT) {
        return invalid_key("custodian_id", "Named only with the custody sole_parent");
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    if let Err(response) = lock_open_lead(&mut tx, lead_id).await {
        return response;
    }
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return intake::internal(error, "load contracting parents"),
        };
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load representation"),
    };
    if !loaded.representation.minor {
        return intake::coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "custody_minor_only",
            "The custody is stated for a minor only",
            json!({ "field": "custody" }),
        );
    }
    let previous = loaded.representation.answers.custody.clone();
    if previous != custody
        && custody.as_deref() != Some(CUSTODY_GUARDIAN)
        && let Some((index, person)) = loaded
            .representation
            .representatives
            .iter()
            .enumerate()
            .find(|(_, person)| {
                crate::routes::leads::is_legal_guardian_relation(person.relation.as_deref())
            })
    {
        return intake::coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::routes::leads::RELATION_GUARDIAN_NEEDS_CUSTODY,
            "A contact is marked as guardian (Vormund); change its relation to mother or father first",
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
    if let Some(custodian) = custodian
        && !loaded.representation.find(custodian).is_some_and(|person| {
            !crate::routes::leads::is_legal_guardian_relation(person.relation.as_deref())
        })
    {
        return intake::coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "custodian_not_a_parent",
            "The parent who keeps the custody must be a parent of the child on file",
            json!({ "field": "custodian_id" }),
        );
    }
    let previous_custodian = loaded.representation.answers.sole_custodian;
    let next_custodian = if custody.as_deref() == Some(CUSTODY_SOLE_PARENT) {
        custodian.or(if previous == custody {
            previous_custodian
        } else {
            None
        })
    } else {
        None
    };
    let changed = previous != custody || next_custodian != previous_custodian;
    let confirmed = !changed && custody.is_some() && !loaded.custody_set_by_staff;
    let billing_before = if changed {
        match BillingRolesBefore::load(&mut tx, lead_id, &loaded.representation).await {
            Ok(roles) => roles,
            Err(error) => return intake::internal(error, "load billing roles"),
        }
    } else {
        None
    };
    let mut invalidated = Vec::new();
    let mut access_ended = false;
    if changed {
        let written = async {
            sqlx::query(
                r#"INSERT INTO lead_gwg_declarations
                       (lead_id, custody, custody_set_by_staff, sole_custodian_contact_id)
                   VALUES ($1, $2, $2 IS NOT NULL, $3)
                   ON CONFLICT (lead_id) DO UPDATE SET
                       custody = EXCLUDED.custody,
                       custody_set_by_staff = EXCLUDED.custody_set_by_staff,
                       sole_custodian_contact_id = EXCLUDED.sole_custodian_contact_id"#,
            )
            .bind(lead_id)
            .bind(&custody)
            .bind(next_custodian)
            .execute(&mut *tx)
            .await?;
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "set_lead_custody",
                    Some(auth.user_id),
                    "lead",
                    Some(lead_id),
                    json!({
                        "custody": custody,
                        "previous": previous,
                        "custodian_id": next_custodian,
                        "previous_custodian_id": previous_custodian,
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
            let revoked = revoke_unplaced_parent_access(&mut tx, lead_id, auth.user_id).await?;
            access_ended = !revoked.is_empty();
            end_patient_access_after_staff_change(&mut tx, lead_id, &revoked, auth.user_id).await?;
            Ok::<(), sqlx::Error>(())
        }
        .await;
        if let Err(error) = written {
            return intake::internal(error, "store custody");
        }
    } else if confirmed {
        let written = async {
            sqlx::query(
                "UPDATE lead_gwg_declarations SET custody_set_by_staff = true WHERE lead_id = $1",
            )
            .bind(lead_id)
            .execute(&mut *tx)
            .await?;
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "set_lead_custody",
                    Some(auth.user_id),
                    "lead",
                    Some(lead_id),
                    json!({ "custody": custody, "previous": previous, "confirmed": true }),
                ),
            )
            .await
        }
        .await;
        if let Err(error) = written {
            return intake::internal(error, "confirm custody");
        }
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "reload representation"),
    };
    if let Some(refusal) = billing_before
        .as_ref()
        .and_then(|before| before.refusal(&loaded.representation))
    {
        return refusal;
    }
    if let Err(error) = crate::risk::store::reassess(
        &mut tx,
        lead_id,
        crate::risk::store::Cause::Staff,
        Some(auth.user_id),
    )
    .await
    {
        return intake::internal(error, "reassess risk after custody");
    }
    if let Err(error) = crate::routes::lead_payer::outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        return intake::internal(error, "outdate framework contract");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit custody");
    }
    crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
    if access_ended {
        notify_custody_access_ended(&state, lead_id).await;
    }
    if changed || confirmed {
        publish_staff_change(&state, lead_id, auth.user_id).await;
    }
    Json(json!({ "representation": staff_payload(&loaded) })).into_response()
}

pub(crate) const ACCESS_REVOKED_CUSTODY_CHANGED: &str = "custody_changed";

pub(crate) async fn revoke_unplaced_parent_access(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let Some(loaded) = load(tx, lead_id).await? else {
        return Ok(Vec::new());
    };
    if !loaded.representation.minor {
        return Ok(Vec::new());
    }
    let unplaced: Vec<Uuid> = loaded
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_none())
        .map(|person| person.id)
        .collect();
    if unplaced.is_empty() {
        return Ok(Vec::new());
    }
    let revoked: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE lead_portal_access
           SET revoked_at = now(), revoked_by = $3, revoked_reason = $4
           WHERE lead_id = $1 AND kind = 'guardian' AND revoked_at IS NULL
             AND trusted_contact_id = ANY($2)
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(&unplaced)
    .bind(actor)
    .bind(ACCESS_REVOKED_CUSTODY_CHANGED)
    .fetch_all(&mut **tx)
    .await?;
    if !revoked.is_empty() {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "lead_guardian_access_revoked",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({
                    "lead_id": lead_id,
                    "revoked_access_ids": revoked,
                    "reason": ACCESS_REVOKED_CUSTODY_CHANGED,
                }),
            ),
        )
        .await?;
    }
    Ok(revoked)
}

pub(crate) async fn revoke_access_of_former_guardians(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let contacts: Option<Value> =
        sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut **tx)
            .await?
            .flatten();
    let guardians: Vec<Uuid> = contacts
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|contact| {
            crate::routes::leads::is_parent_or_guardian_relation(
                contact.get("relation").and_then(Value::as_str),
            )
        })
        .filter_map(entry_id)
        .collect();
    let revoked: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE lead_portal_access
           SET revoked_at = now(), revoked_by = $3, revoked_reason = $4
           WHERE lead_id = $1 AND kind = 'guardian' AND revoked_at IS NULL
             AND trusted_contact_id IS NOT NULL
             AND trusted_contact_id <> ALL($2)
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(&guardians)
    .bind(actor)
    .bind(ACCESS_REVOKED_CUSTODY_CHANGED)
    .fetch_all(&mut **tx)
    .await?;
    if !revoked.is_empty() {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "lead_guardian_access_revoked",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({
                    "lead_id": lead_id,
                    "revoked_access_ids": revoked,
                    "reason": ACCESS_REVOKED_CUSTODY_CHANGED,
                    "cause": "relation_changed",
                }),
            ),
        )
        .await?;
    }
    Ok(revoked)
}

pub(crate) async fn end_patient_access_after_staff_change(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    revoked_access_ids: &[Uuid],
    actor: Uuid,
) -> Result<Option<(Uuid, Vec<Uuid>)>, sqlx::Error> {
    if revoked_access_ids.is_empty() {
        return Ok(None);
    }
    let patient_id: Option<Uuid> =
        sqlx::query_scalar("SELECT repeat_patient_id FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut **tx)
            .await?
            .flatten();
    let Some(patient_id) = patient_id else {
        return Ok(None);
    };
    let users: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT user_id FROM lead_portal_access WHERE id = ANY($1) AND lead_id = $2",
    )
    .bind(revoked_access_ids)
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut ended = Vec::new();
    for user_id in users {
        if crate::routes::patients::end_guardian_child_access_in_tx(
            tx,
            patient_id,
            user_id,
            actor,
            ACCESS_REVOKED_CUSTODY_CHANGED,
            json!({ "lead_id": lead_id, "change": "lead_representation" }),
        )
        .await?
        .is_some()
        {
            ended.push(user_id);
        }
    }
    Ok(Some((patient_id, ended)))
}

pub(crate) async fn notify_custody_access_ended(state: &AppState, lead_id: Uuid) {
    intake::notify_lead_staff(
        state,
        lead_id,
        "lead_guardian_access_custody_ended",
        "Parent's access ended",
        "A custody change ended a parent's access to this request.",
    )
    .await;
}

pub(super) const STAFF_DETAIL_FIELDS: [&str; 10] = [
    "first_name",
    "last_name",
    "birth_place",
    "birth_country",
    "citizenships",
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
];

#[allow(clippy::result_large_err)]
pub(super) fn staff_details_patch(body: &Value) -> Result<PersonPatch, axum::response::Response> {
    let Some(object) = body.as_object() else {
        return Err(invalid_key("body", "A JSON object is expected"));
    };
    if let Some(key) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "values" | "base"))
    {
        return Err(invalid_key(key, "Unknown field"));
    }
    let Some(values) = object.get("values").and_then(Value::as_object) else {
        return Err(invalid_key("values", "The values are expected"));
    };
    let base = object.get("base").and_then(Value::as_object);
    let empty = |value: Option<&Value>| match value {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(text)) if text.trim().is_empty() => Value::Null,
        Some(Value::Array(items)) if items.is_empty() => Value::Null,
        Some(value) => value.clone(),
    };
    let mut changed = Map::new();
    for (key, value) in values {
        if !STAFF_DETAIL_FIELDS.contains(&key.as_str()) {
            return Err(invalid_key(key, "Staff change these data elsewhere"));
        }
        let loaded = base.map(|base| empty(base.get(key)));
        if loaded.is_some_and(|loaded| loaded == empty(Some(value))) {
            continue;
        }
        changed.insert(key.clone(), value.clone());
    }
    parse_person_patch(&Value::Object(changed))
}

pub(crate) async fn update_lead_representative_details(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = require_staff_editor(&auth) {
        return response;
    }
    let patch = match staff_details_patch(&body) {
        Ok(patch) => patch,
        Err(response) => return response,
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    if let Err(response) = lock_open_lead(&mut tx, lead_id).await {
        return response;
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load representation"),
    };
    let Some(person) = loaded.representation.find(representative_id) else {
        return intake::err(StatusCode::NOT_FOUND, "Representative not found");
    };
    let current = Person::of(person);
    let next = match apply_person_patch(&current, &patch, crate::app_time::today()) {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    let fields = changed_person_fields(&current, &next);
    if fields.is_empty() {
        drop(tx);
        return Json(json!({ "representation": staff_payload(&loaded) })).into_response();
    }
    let role = person.role;
    let mut contacts = loaded.contacts.clone();
    let relation = person.relation.clone().unwrap_or_default();
    let contact_name_before = contacts
        .iter()
        .find(|entry| entry_id(entry) == Some(representative_id))
        .and_then(|entry| entry.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| current.name());
    let mut renamed_logins = Vec::new();
    write_entry(
        &mut contacts,
        representative_id,
        &next,
        &relation,
        patch.sends_address(),
    );
    let mut invalidated = Vec::new();
    let written = async {
        store_staff_person(
            &mut tx,
            lead_id,
            &loaded.representation,
            representative_id,
            role,
            &next,
            auth.user_id,
        )
        .await?;
        store_lead(&mut tx, lead_id, Some(contacts.as_slice()), &json!({})).await?;
        if fields.contains(&"first_name") || fields.contains(&"last_name") {
            renamed_logins = crate::routes::lead_portal_account::sync_guardian_names_in_tx(
                &mut tx,
                lead_id,
                &[(representative_id, contact_name_before.clone(), next.name())],
            )
            .await?;
        }
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "update_lead_representative_details",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "representative_id": representative_id,
                    "role": role,
                    "fields": fields,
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
        crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await?;
        Ok::<_, sqlx::Error>(())
    }
    .await;
    if let Err(error) = written {
        return intake::internal(error, "store representative details");
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "reload representation"),
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit representative details");
    }
    crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
    for user_id in renamed_logins {
        crate::realtime::publish_user_profile_event(
            &state,
            Some(auth.user_id),
            user_id,
            json!({ "change": "name", "source": "lead_representative", "lead_id": lead_id }),
        )
        .await;
    }
    publish_staff_change(&state, lead_id, auth.user_id).await;
    Json(json!({ "representation": staff_payload(&loaded) })).into_response()
}

pub(crate) async fn remove_lead_representative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = require_staff_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    if let Err(response) = lock_open_lead(&mut tx, lead_id).await {
        return response;
    }
    let removed = async {
        let unlinked: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM lead_portal_uploads
               WHERE lead_id = $1 AND representative_id = $2"#,
        )
        .bind(lead_id)
        .bind(representative_id)
        .fetch_one(&mut *tx)
        .await?;
        let role: Option<String> = sqlx::query_scalar(
            r#"DELETE FROM lead_representatives
               WHERE lead_id = $1 AND contact_id = $2
               RETURNING role"#,
        )
        .bind(lead_id)
        .bind(representative_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(role) = role else {
            return Ok::<_, sqlx::Error>(false);
        };
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "remove_lead_representative",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({
                    "representative_id": representative_id,
                    "role": role,
                    "upload_links_removed": unlinked,
                }),
            ),
        )
        .await?;
        Ok(true)
    }
    .await;
    match removed {
        Ok(true) => {}
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Representative not found"),
        Err(error) => return intake::internal(error, "remove representative"),
    }
    let invalidated = match crate::document_signatures::invalidate_representative_identity(
        &mut tx,
        lead_id,
        auth.user_id,
    )
    .await
    {
        Ok((_, remote)) => remote,
        Err(error) => return intake::internal(error, "invalidate representative invitation"),
    };
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "reload representation"),
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit representative removal");
    }
    crate::document_signatures::withdraw_invalidated_consents(&state, &invalidated).await;
    publish_staff_change(&state, lead_id, auth.user_id).await;
    Json(json!({ "representation": staff_payload(&loaded) })).into_response()
}

pub(crate) async fn remove_lead_trusted_contact(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(response) = require_staff_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    if let Err(response) = lock_open_lead(&mut tx, lead_id).await {
        return response;
    }
    let loaded = match load(&mut tx, lead_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load contact"),
    };
    let mut contacts = loaded.contacts;
    let previous_len = contacts.len();
    contacts.retain(|contact| entry_id(contact) != Some(representative_id));
    if contacts.len() == previous_len {
        return intake::err(StatusCode::NOT_FOUND, "Contact not found");
    }
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return intake::internal(error, "load contracting parents"),
        };
    let written = async {
        sqlx::query("DELETE FROM lead_representatives WHERE lead_id = $1 AND contact_id = $2")
            .bind(lead_id)
            .bind(representative_id)
            .execute(&mut *tx)
            .await?;
        crate::routes::lead_invoice_recipient::forget_removed_parent(
            &mut tx,
            lead_id,
            representative_id,
            auth.user_id,
        )
        .await?;
        let revoked: Vec<Uuid> = sqlx::query_scalar(
            r#"UPDATE lead_portal_access
               SET revoked_at = now(), revoked_by = $3, revoked_reason = 'contact_removed'
               WHERE lead_id = $1 AND trusted_contact_id = $2
                 AND kind = 'guardian' AND revoked_at IS NULL
               RETURNING id"#,
        )
        .bind(lead_id)
        .bind(representative_id)
        .bind(auth.user_id)
        .fetch_all(&mut *tx)
        .await?;
        end_patient_access_after_staff_change(&mut tx, lead_id, &revoked, auth.user_id).await?;
        store_lead(&mut tx, lead_id, Some(&contacts), &json!({})).await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "remove_lead_trusted_contact",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "representative_id": representative_id, "revoked_access_ids": revoked }),
            ),
        )
        .await?;
        crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await?;
        let (_, remote) = crate::document_signatures::invalidate_representative_identity(
            &mut tx,
            lead_id,
            auth.user_id,
        )
        .await?;
        crate::routes::lead_payer::outdate_framework_for_contracting_parents(
            &mut tx,
            lead_id,
            &contracting_before,
            Some(auth.user_id),
        )
        .await?;
        let loaded = load(&mut tx, lead_id).await?.unwrap_or_default();
        tx.commit().await?;
        Ok::<_, sqlx::Error>((loaded, remote))
    }
    .await;
    let (loaded, remote) = match written {
        Ok(result) => result,
        Err(error) => return intake::internal(error, "remove trusted contact"),
    };
    crate::document_signatures::withdraw_invalidated_consents(&state, &remote).await;
    publish_staff_change(&state, lead_id, auth.user_id).await;
    Json(json!({ "representation": staff_payload(&loaded) })).into_response()
}

pub(crate) async fn keep_represented_contacts(
    conn: &mut PgConnection,
    lead_id: Uuid,
    incoming: Value,
    base: Option<&Value>,
) -> Result<Value, sqlx::Error> {
    let stored: Option<Value> =
        sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await?;
    let represented: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT contact_id FROM lead_representatives WHERE lead_id = $1
           UNION
           SELECT trusted_contact_id FROM lead_portal_access
           WHERE lead_id = $1 AND kind = 'guardian' AND revoked_at IS NULL
             AND trusted_contact_id IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    let incoming = match base {
        Some(base) => merge_with_base(stored.as_ref(), base, incoming),
        None => incoming,
    };
    Ok(drop_added_duplicates(
        stored.as_ref(),
        merge_represented_contacts(stored.as_ref(), &represented, incoming),
    ))
}

pub(super) fn same_contact_person(left: &Value, right: &Value) -> bool {
    if let (Some(a), Some(b)) = (
        entry_text(left, "related_patient_id"),
        entry_text(right, "related_patient_id"),
    ) {
        return a.eq_ignore_ascii_case(&b);
    }
    match (
        entry_text(left, "name"),
        entry_text(right, "name"),
        entry_text(left, "birth_date"),
        entry_text(right, "birth_date"),
    ) {
        (Some(left_name), Some(right_name), Some(left_birth), Some(right_birth)) => {
            left_birth == right_birth && same_person_name(&left_name, &right_name)
        }
        _ => false,
    }
}

pub(super) fn drop_added_duplicates(stored: Option<&Value>, merged: Value) -> Value {
    let Value::Array(mut contacts) = merged else {
        return merged;
    };
    let stored_ids = stored
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(entry_id)
        .collect::<Vec<_>>();
    let is_stored = |entry: &Value| entry_id(entry).is_some_and(|id| stored_ids.contains(&id));
    let twins = (0..contacts.len())
        .filter(|&added| !is_stored(&contacts[added]))
        .filter_map(|added| {
            (0..contacts.len())
                .find(|&kept| {
                    kept != added
                        && is_stored(&contacts[kept])
                        && same_contact_person(&contacts[kept], &contacts[added])
                })
                .map(|kept| (added, kept))
        })
        .collect::<Vec<_>>();
    for &(added, kept) in &twins {
        let source = contacts[added].clone();
        if let Some(object) = contacts[kept].as_object_mut() {
            for field in CONTACT_ENTRY_FIELDS {
                let empty = object
                    .get(field)
                    .is_none_or(|value| value.is_null() || value.as_str() == Some(""));
                if let Some(value) = source.get(field).filter(|value| !value.is_null())
                    && empty
                {
                    object.insert(field.to_string(), value.clone());
                }
            }
        }
    }
    let dropped = twins.iter().map(|&(added, _)| added).collect::<Vec<_>>();
    let mut index = 0;
    contacts.retain(|_| {
        let keep = !dropped.contains(&index);
        index += 1;
        keep
    });
    Value::Array(contacts)
}

pub(super) const CONTACT_ENTRY_FIELDS: [&str; 7] = [
    "related_patient_id",
    "name",
    "email",
    "phone",
    "relation",
    "birth_date",
    "address",
];

pub(super) fn merge_with_base(stored: Option<&Value>, base: &Value, incoming: Value) -> Value {
    let Value::Array(mut contacts) = incoming else {
        return incoming;
    };
    let stored = stored
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let base = base.as_array().cloned().unwrap_or_default();
    let find = |list: &[Value], id: Uuid| -> Option<Value> {
        list.iter()
            .find(|entry| entry_id(entry) == Some(id))
            .cloned()
    };
    for entry in contacts.iter_mut() {
        let Some(id) = entry_id(entry) else { continue };
        let (Some(loaded), Some(current)) = (find(&base, id), find(&stored, id)) else {
            continue;
        };
        let Some(object) = entry.as_object_mut() else {
            continue;
        };
        for field in CONTACT_ENTRY_FIELDS {
            let sent = object.get(field).cloned().unwrap_or(Value::Null);
            if sent == loaded.get(field).cloned().unwrap_or(Value::Null) {
                object.insert(
                    field.to_string(),
                    current.get(field).cloned().unwrap_or(Value::Null),
                );
            }
        }
    }
    let named = contacts.iter().filter_map(entry_id).collect::<Vec<_>>();
    for entry in &stored {
        if let Some(id) = entry_id(entry)
            && !named.contains(&id)
            && find(&base, id).is_none()
        {
            contacts.push(entry.clone());
        }
    }
    Value::Array(contacts)
}

pub(super) fn merge_represented_contacts(
    stored: Option<&Value>,
    represented: &[Uuid],
    incoming: Value,
) -> Value {
    let Value::Array(mut contacts) = incoming else {
        return incoming;
    };
    let named = contacts.iter().filter_map(entry_id).collect::<Vec<_>>();
    for entry in stored.and_then(Value::as_array).into_iter().flatten() {
        if let Some(id) = entry_id(entry)
            && represented.contains(&id)
            && !named.contains(&id)
        {
            contacts.push(entry.clone());
        }
    }
    Value::Array(contacts)
}
