use super::*;

#[derive(Clone, Debug)]
pub(super) struct PayerUpload {
    pub(super) document_id: Uuid,
    pub(super) kind: String,
    pub(super) access_kind: String,
    pub(super) uploaded_by: Option<Uuid>,
    pub(super) uploaded_at: Option<DateTime<Utc>>,
    pub(super) file_name: Option<String>,
    pub(super) size_bytes: Option<i64>,
    pub(super) mime_type: Option<String>,
    pub(super) reviewed: bool,
    pub(super) locked: bool,
    pub(super) register_extract: bool,
}

pub(super) async fn load_payer_uploads(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<PayerUpload>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.access_kind, u.uploaded_by, u.created_at,
                  u.reviewed_at, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                  d.patient_id, d.signed_at,
                  (u.kind = 'payer_identity'
                   AND COALESCE(d.notes, '') LIKE 'Handelsregisterauszug%') AS register_extract,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1
             AND u.kind IN ('payer_identity', 'payer_funds_proof')
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           ORDER BY u.created_at, u.document_id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let reviewed = intake::upload_taken_over(row);
            let moved = row
                .try_get::<Option<Uuid>, _>("patient_id")
                .ok()
                .flatten()
                .is_some();
            Some(PayerUpload {
                document_id: row.try_get("document_id").ok()?,
                kind: row.try_get("kind").ok()?,
                access_kind: row.try_get("access_kind").ok()?,
                uploaded_by: row.try_get::<Option<Uuid>, _>("uploaded_by").ok().flatten(),
                uploaded_at: row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                file_name: intake::upload_file_name(row),
                size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                reviewed,
                locked: reviewed
                    || moved
                    || row.try_get::<bool, _>("shared").unwrap_or(true)
                    || row.try_get::<bool, _>("in_review").unwrap_or(true),
                register_extract: row.try_get::<bool, _>("register_extract").unwrap_or(false),
            })
        })
        .collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Link,
    Cabinet,
}

impl Mode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Mode::Link => "link",
            Mode::Cabinet => "cabinet",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Viewer {
    Payer,
    Parent(Uuid),
    Staff,
}

pub(super) struct LeadContext {
    pub(super) patient_name: String,
    pub(super) primary_language: Option<String>,
    pub(super) converted: bool,
    pub(super) open: bool,
    pub(super) request_submitted_at: Option<DateTime<Utc>>,
    pub(super) staff_fills: bool,
    pub(super) contact_consent_by_staff: bool,
    pub(super) declaration: Option<Declaration>,
    pub(super) organisation_mask: OrganisationMask,
    pub(super) loaded: lead_representatives::Loaded,
    pub(super) statement: Option<Statement>,
    pub(super) uploads: Vec<PayerUpload>,
    pub(super) identity_on_file: bool,
    pub(super) register_extract_on_file: bool,
    pub(super) funds_proof_on_file: bool,
}

pub(super) async fn load_context(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<LeadContext>, sqlx::Error> {
    let Some(lead) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.first_name, l.last_name, l.primary_language, l.portal_submitted_at,
                  l.converted_patient_id, ({PORTAL_LEAD_SQL}) AS open,
                  l.wizard_state->>'step1_fill_mode' AS fill_mode,
                  EXISTS (SELECT 1 FROM lead_payer_declarations declaration
                          WHERE declaration.lead_id = l.id
                            AND declaration.contact_consent_recorded_how IS NOT NULL)
                      AS contact_consent_by_staff
           FROM leads l
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let patient_name = ["first_name", "last_name"]
        .iter()
        .filter_map(|column| lead.try_get::<Option<String>, _>(*column).ok().flatten())
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let declaration = lead_payer::load_declaration(conn, lead_id).await?;
    let organisation_mask = load_organisation_mask(conn, lead_id).await?;
    let loaded = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    let statement = load_statement(conn, lead_id).await?;
    let uploads = load_payer_uploads(conn, lead_id).await?;
    let (identity_on_file, register_extract_on_file, funds_proof_on_file): (bool, bool, bool) =
        sqlx::query_as(
            r#"SELECT
               EXISTS (SELECT 1 FROM documents d
                       WHERE d.lead_id = $1 AND d.art = 'payer_identity'
                         AND d.status <> 'archived' AND d.file_deleted_at IS NULL),
               EXISTS (SELECT 1 FROM documents d
                       WHERE d.lead_id = $1 AND d.art = 'payer_identity'
                         AND d.notes LIKE 'Handelsregisterauszug%'
                         AND d.status <> 'archived' AND d.file_deleted_at IS NULL),
               EXISTS (SELECT 1 FROM documents d
                       WHERE d.lead_id = $1 AND d.art = 'payer_funds_proof'
                         AND d.status <> 'archived' AND d.file_deleted_at IS NULL)"#,
        )
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(Some(LeadContext {
        patient_name,
        primary_language: lead
            .try_get::<Option<String>, _>("primary_language")
            .ok()
            .flatten(),
        converted: lead
            .try_get::<Option<Uuid>, _>("converted_patient_id")
            .ok()
            .flatten()
            .is_some(),
        open: lead.try_get::<bool, _>("open").unwrap_or(false),
        request_submitted_at: lead
            .try_get::<Option<DateTime<Utc>>, _>("portal_submitted_at")
            .ok()
            .flatten(),
        staff_fills: staff_fill_mode(
            lead.try_get::<Option<String>, _>("fill_mode")
                .ok()
                .flatten()
                .as_deref(),
        ),
        contact_consent_by_staff: lead
            .try_get::<bool, _>("contact_consent_by_staff")
            .unwrap_or(false),
        declaration,
        organisation_mask,
        loaded,
        statement,
        uploads,
        identity_on_file,
        register_extract_on_file,
        funds_proof_on_file,
    }))
}

pub(super) fn staff_fill_mode(fill_mode: Option<&str>) -> bool {
    fill_mode.map(str::trim) != Some("patient")
}

impl LeadContext {
    pub(super) fn third_party(&self) -> Option<&Declaration> {
        self.declaration
            .as_ref()
            .filter(|declaration| declaration.is_third_party())
    }

    pub(super) fn paying_parent(&self) -> Option<&Representative> {
        let declaration = self.declaration.as_ref()?;
        let id = lead_representatives::payer_same_person(
            &self.loaded.representation,
            Some(declaration),
        )?;
        self.loaded.representation.find(id)
    }

    pub(super) fn mode(&self) -> Option<Mode> {
        let declaration = self.declaration.as_ref()?;
        if declaration.is_representative() {
            return self
                .paying_parent()
                .filter(|parent| parent.has_login())
                .map(|_| Mode::Cabinet);
        }
        self.third_party()?;
        Some(match self.paying_parent() {
            Some(parent) if parent.has_login() => Mode::Cabinet,
            _ => Mode::Link,
        })
    }

    pub(super) fn blocked_reason(&self) -> Option<&'static str> {
        if self.converted {
            return Some("lead_converted");
        }
        if !self.open {
            return Some("lead_deleted");
        }
        if self.request_submitted_at.is_none() && !self.staff_fills {
            return Some("request_not_submitted");
        }
        if self
            .declaration
            .as_ref()
            .is_some_and(Declaration::is_representative)
        {
            return Some("payer_is_representative");
        }
        let Some(declaration) = self.third_party() else {
            return Some("no_third_party");
        };
        if self.mode() == Some(Mode::Cabinet) {
            return Some("payer_has_cabinet_login");
        }
        if self.paying_parent().is_some() {
            return Some("payer_is_representative");
        }
        if declaration.contact_consent_at.is_none() {
            return Some("contact_consent_missing");
        }
        if !self.staff_fills
            && !self.contact_consent_by_staff
            && declaration.contact_consent_at > self.request_submitted_at
        {
            return Some("request_not_submitted");
        }
        if !declaration.email.as_deref().is_some_and(is_plausible_email) {
            return Some("payer_email_missing");
        }
        None
    }

    pub(super) fn submitted_at(&self) -> Option<DateTime<Utc>> {
        self.statement
            .as_ref()
            .and_then(|statement| statement.submitted_at)
    }
}

pub(super) struct DocumentItem {
    pub(super) id: Uuid,
    pub(super) file_name: Option<String>,
    pub(super) size_bytes: Option<i64>,
    pub(super) mime_type: Option<String>,
    pub(super) uploaded_at: Option<DateTime<Utc>>,
    pub(super) reviewed: bool,
    pub(super) can_delete: bool,
    pub(super) register_extract: bool,
    pub(super) from_patient_record: bool,
    pub(super) from_earlier_request: bool,
    pub(super) from_other_request: bool,
}

impl DocumentItem {
    pub(super) fn to_json(&self) -> Value {
        let mut value = json!({
            "id": self.id,
            "file_name": self.file_name,
            "size_bytes": self.size_bytes,
            "mime_type": self.mime_type,
            "uploaded_at": self.uploaded_at,
            "reviewed": self.reviewed,
            "can_delete": self.can_delete,
            "register_extract": self.register_extract,
        });
        if self.from_patient_record {
            value["from_patient_record"] = json!(true);
        }
        if self.from_earlier_request {
            value["from_earlier_request"] = json!(true);
        }
        if self.from_other_request {
            value["from_other_request"] = json!(true);
        }
        value
    }
}

pub(super) struct Questionnaire {
    pub(super) patient_name: String,
    pub(super) mode: Mode,
    pub(super) payer_type: String,
    pub(super) organisation: bool,
    pub(super) email: Option<String>,
    pub(super) statement: Statement,
    pub(super) answers: Answers,
    pub(super) route: Declaration,
    pub(super) asked: bool,
    pub(super) identity_documents: Vec<DocumentItem>,
    pub(super) funds_proof_documents: Vec<DocumentItem>,
    pub(super) register_extract_on_file: bool,
    pub(super) level: u8,
    pub(super) reasons: Vec<&'static str>,
    pub(super) missing: Vec<&'static str>,
}

pub(super) fn questionnaire(
    context: &LeadContext,
    viewer: Viewer,
    check: &EnhancedCheck,
    today: NaiveDate,
) -> Questionnaire {
    let declaration = context.declaration.clone().unwrap_or_default();
    let parent = match context.mode() {
        Some(Mode::Cabinet) => context.paying_parent(),
        _ => None,
    };
    let mode = if parent.is_some() {
        Mode::Cabinet
    } else {
        Mode::Link
    };
    let statement = context.statement.clone().unwrap_or_default();
    let organisation = declaration.is_organisation();
    let payer_type = declaration
        .payer_type
        .clone()
        .unwrap_or_else(|| lead_payer::PAYER_TYPE_PERSON.to_string());
    let answers = effective_answers(
        &statement.answers,
        &declaration,
        parent,
        &context.organisation_mask,
    );
    let submitted = statement.submitted_at.is_some();
    let may_delete = |access_kind: &str, uploaded_by: Option<Uuid>, locked: bool| {
        !locked
            && !submitted
            && match viewer {
                Viewer::Payer => access_kind == "payer",
                Viewer::Parent(user) => uploaded_by == Some(user),
                Viewer::Staff => false,
            }
    };
    let item = |upload: &PayerUpload| DocumentItem {
        id: upload.document_id,
        file_name: upload.file_name.clone(),
        size_bytes: upload.size_bytes,
        mime_type: upload.mime_type.clone(),
        uploaded_at: upload.uploaded_at,
        reviewed: upload.reviewed,
        can_delete: may_delete(&upload.access_kind, upload.uploaded_by, upload.locked),
        register_extract: upload.register_extract,
        from_patient_record: false,
        from_earlier_request: false,
        from_other_request: false,
    };
    let identity_documents: Vec<DocumentItem> = match parent {
        Some(parent) => context
            .loaded
            .uploads
            .iter()
            .filter(|upload| {
                upload.representative_id == parent.id
                    && upload.kind == lead_representatives::UPLOAD_IDENTITY
            })
            .map(|upload| DocumentItem {
                id: upload.document_id,
                file_name: upload.file_name.clone(),
                size_bytes: upload.size_bytes,
                mime_type: upload.mime_type.clone(),
                uploaded_at: upload.uploaded_at,
                reviewed: upload.reviewed,
                can_delete: may_delete("guardian", upload.uploaded_by, upload.locked),
                register_extract: false,
                from_patient_record: upload.from_patient_record,
                from_earlier_request: upload.from_earlier_request,
                from_other_request: upload.from_other_request,
            })
            .collect(),
        None => context
            .uploads
            .iter()
            .filter(|upload| upload.kind == UploadKind::PayerIdentity.as_str())
            .map(&item)
            .collect(),
    };
    let funds_proof_documents: Vec<DocumentItem> = context
        .uploads
        .iter()
        .filter(|upload| upload.kind == UploadKind::PayerFundsProof.as_str())
        .map(&item)
        .collect();
    let (level, reasons) = check_level(check);
    let asked = mode == Mode::Link;
    let staff = viewer == Viewer::Staff;
    let mut missing = missing_for_submit(
        &answers,
        &Requirements {
            privacy_acknowledged: statement.privacy_ack_at.is_some(),
            payer_type: &payer_type,
            id_uploaded: !identity_documents.is_empty() || (staff && context.identity_on_file),
            register_extract: context.register_extract_on_file,
            funds_required: level == 2,
            funds_proof_required: level == 2,
            funds_proof_uploaded: !funds_proof_documents.is_empty()
                || (staff && context.funds_proof_on_file),
            payment_route: asked.then_some(&declaration),
            organisation_follow_up: check.organisation_follow_up,
            today,
        },
    );
    if mode == Mode::Cabinet {
        missing.retain(|key| {
            !matches!(
                *key,
                "birth_place"
                    | "birth_country"
                    | "id_document_type"
                    | "id_document_number"
                    | "id_issuing_authority"
                    | "id_issuing_country"
                    | "id_issued_on"
                    | "id_valid_until"
            )
        });
    } else if viewer == Viewer::Payer {
        missing.retain(|key| !crate::risk::cabinet::ID_DATA_KEYS.contains(key));
    }
    let email = statement
        .confirmed_email
        .clone()
        .or_else(|| declaration.email.clone())
        .or_else(|| parent.and_then(|parent| parent.email.clone()));
    Questionnaire {
        patient_name: context.patient_name.clone(),
        mode,
        payer_type,
        organisation,
        email,
        statement,
        answers,
        route: declaration,
        asked,
        identity_documents,
        funds_proof_documents,
        register_extract_on_file: context.register_extract_on_file,
        level,
        reasons,
        missing,
    }
}

impl Questionnaire {
    pub(super) fn to_payer_json(&self) -> Value {
        let route = &self.route;
        json!({
            "patient_name": self.patient_name,
            "source": self.mode.as_str(),
            "payer_type": self.payer_type,
            "state": if self.statement.submitted_at.is_some() { "submitted" } else { "draft" },
            "email": self.email,
            "email_confirmed_at": self.statement.email_confirmed_at,
            "privacy": {
                "acknowledged_at": self.statement.privacy_ack_at,
                "text_version": self
                    .statement
                    .privacy_text_version
                    .as_deref()
                    .unwrap_or(PRIVACY_TEXT_VERSION),
                "contact_channels": self.statement.contact_channels,
            },
            "answers": self.answers.to_json(self.organisation),
            "funds_source_options": funds_source_options(self.organisation),
            "payment_route": {
                "payment_method": route.payment_method,
                "payment_method_details": route.payment_method_details,
                "account_country": route.account_country,
                "account_holder": route.account_holder,
                "bank_name": route.bank_name,
                "via_third_party": route.via_third_party,
                "via_third_party_details": route.via_third_party_details,
                "account_holder_suggestion": self.answers.display_name(self.organisation),
                "asked": self.asked,
            },
            "identity_documents": self
                .identity_documents
                .iter()
                .map(DocumentItem::to_json)
                .collect::<Vec<_>>(),
            "funds_proof_documents": self
                .funds_proof_documents
                .iter()
                .map(DocumentItem::to_json)
                .collect::<Vec<_>>(),
            "funds_required": self.level == 2,
            "funds_proof_required": self.level == 2,
            "register_extract_on_file": self.register_extract_on_file,
            "missing_for_submit": self.missing,
            "declared_correct_at": self.statement.declared_correct_at,
            "submitted_at": self.statement.submitted_at,
        })
    }

    pub(super) fn to_staff_json(&self) -> Value {
        let mut value = self.to_payer_json();
        value["check_level"] = json!(self.level);
        value["check_reasons"] = json!(self.reasons);
        value["privacy"]["ip"] = json!(self.statement.privacy_ip);
        value["updated_at"] = json!(self.statement.updated_at);
        value["adopted_at"] = json!(self.statement.adopted_at);
        value["entered_by_staff"] = json!(self.statement.by_staff());
        value
    }
}

pub(super) async fn questionnaire_json(
    state: &AppState,
    lead_id: Uuid,
    viewer: Viewer,
) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(context) = load_context(&mut conn, lead_id).await? else {
        return Ok(Value::Null);
    };
    let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
    let built = questionnaire(&context, viewer, &check, crate::app_time::today());
    Ok(match viewer {
        Viewer::Staff => built.to_staff_json(),
        Viewer::Payer | Viewer::Parent(_) => {
            let mut value = built.to_payer_json();
            value["signature_package"] = crate::routes::lead_payer_package::payer_view(
                &mut conn,
                lead_id,
                built.statement.confirmed_email.as_deref(),
            )
            .await?;
            value
        }
    })
}

pub(super) async fn questionnaire_response(
    state: &AppState,
    lead_id: Uuid,
    viewer: Viewer,
    status: StatusCode,
) -> Response {
    match questionnaire_json(state, lead_id, viewer).await {
        Ok(value) => (status, Json(value)).into_response(),
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

pub(super) async fn publish(
    state: &AppState,
    actor: Option<Uuid>,
    lead_id: Uuid,
    access_kind: Option<&str>,
) {
    let mut payload = json!({ "change": "payer_link" });
    if let Some(access_kind) = access_kind {
        payload["access_kind"] = json!(access_kind);
    }
    crate::realtime::publish_lead_event(state, actor, "lead.portal_updated", lead_id, payload)
        .await;
}

#[derive(Clone, Debug)]
pub(super) struct Link {
    pub(super) id: Uuid,
    pub(super) lead_id: Uuid,
    pub(super) email: String,
    pub(super) language: String,
    pub(super) payer_key: Value,
    pub(super) sent_by: Uuid,
    pub(super) created_at: DateTime<Utc>,
    pub(super) expires_at: DateTime<Utc>,
    pub(super) opened_at: Option<DateTime<Utc>>,
    pub(super) verified_at: Option<DateTime<Utc>>,
    pub(super) code_hash: Option<String>,
    pub(super) code_sent_at: Option<DateTime<Utc>>,
    pub(super) code_expires_at: Option<DateTime<Utc>>,
    pub(super) code_attempts: i32,
    pub(super) code_delivery_channel: String,
    pub(super) failed_attempts: i32,
    pub(super) locked_at: Option<DateTime<Utc>>,
    pub(super) session_hash: Option<String>,
    pub(super) session_expires_at: Option<DateTime<Utc>>,
    pub(super) revoked_at: Option<DateTime<Utc>>,
    pub(super) revoked_reason: Option<String>,
}

pub(super) const LINK_COLUMNS: &str = "k.id, k.lead_id, k.email, k.language, k.payer_key, k.sent_by, \
     k.created_at, k.expires_at, k.opened_at, k.verified_at, k.code_hash, k.code_sent_at, \
     k.code_expires_at, k.code_attempts, k.code_delivery_channel, k.failed_attempts, k.locked_at, k.session_hash, \
     k.session_expires_at, k.revoked_at, k.revoked_reason";

impl Link {
    pub(super) fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Link {
            id: row.try_get("id")?,
            lead_id: row.try_get("lead_id")?,
            email: row.try_get("email")?,
            language: row.try_get("language")?,
            payer_key: row.try_get("payer_key")?,
            sent_by: row.try_get("sent_by")?,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            opened_at: row.try_get("opened_at")?,
            verified_at: row.try_get("verified_at")?,
            code_hash: row.try_get("code_hash")?,
            code_sent_at: row.try_get("code_sent_at")?,
            code_expires_at: row.try_get("code_expires_at")?,
            code_attempts: row.try_get("code_attempts")?,
            code_delivery_channel: row
                .try_get::<Option<String>, _>("code_delivery_channel")
                .ok()
                .flatten()
                .unwrap_or_else(|| "email".to_string()),
            failed_attempts: row.try_get("failed_attempts")?,
            locked_at: row.try_get("locked_at")?,
            session_hash: row.try_get("session_hash")?,
            session_expires_at: row.try_get("session_expires_at")?,
            revoked_at: row.try_get("revoked_at")?,
            revoked_reason: row.try_get("revoked_reason")?,
        })
    }

    pub(super) fn status(&self, statement: Option<&Statement>, now: DateTime<Utc>) -> &'static str {
        if self.revoked_at.is_some() {
            "revoked"
        } else if statement.is_some_and(|statement| {
            statement.submitted_at.is_some() && statement.link_id == Some(self.id)
        }) {
            "submitted"
        } else if self.locked_at.is_some() {
            "locked"
        } else if self.expires_at <= now {
            "expired"
        } else if self.verified_at.is_some() {
            "verified"
        } else if self.opened_at.is_some() {
            "opened"
        } else {
            "sent"
        }
    }
}

pub(super) enum Refusal {
    LinkInvalid,
    LinkRevoked,
    LinkExpired,
    LinkLocked,
    SessionRequired,
    SessionExpired,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        Refusal::Database(error)
    }
}

impl Refusal {
    pub(super) fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Refusal::LinkInvalid => (
                StatusCode::UNAUTHORIZED,
                "link_invalid",
                "This link is not valid",
            ),
            Refusal::LinkRevoked => (
                StatusCode::GONE,
                "link_revoked",
                "This link is no longer valid",
            ),
            Refusal::LinkExpired => (StatusCode::GONE, "link_expired", "This link has expired"),
            Refusal::LinkLocked => (
                StatusCode::LOCKED,
                "link_locked",
                "This link is locked after too many wrong codes",
            ),
            Refusal::SessionRequired => (
                StatusCode::UNAUTHORIZED,
                "session_required",
                "Please confirm the code first",
            ),
            Refusal::SessionExpired => (
                StatusCode::UNAUTHORIZED,
                "session_expired",
                "The session has ended; please confirm a new code",
            ),
            Refusal::Database(error) => return intake::internal(error, "payer link"),
        };
        coded(status, code, message, json!({}))
    }
}

pub(super) async fn resolve_link(
    conn: &mut PgConnection,
    headers: &HeaderMap,
) -> Result<Link, Refusal> {
    resolve_link_with(conn, headers, true).await
}

pub(super) async fn resolve_link_with(
    conn: &mut PgConnection,
    headers: &HeaderMap,
    lock: bool,
) -> Result<Link, Refusal> {
    let Some(token) = headers
        .get(HEADER_LINK)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| is_secret(value))
    else {
        return Err(Refusal::LinkInvalid);
    };
    let token_hash = hash_token(token);
    let Some(lead_id) =
        sqlx::query_scalar::<_, Uuid>("SELECT lead_id FROM lead_payer_links WHERE token_hash = $1")
            .bind(&token_hash)
            .fetch_optional(&mut *conn)
            .await?
    else {
        return Err(Refusal::LinkInvalid);
    };
    if lock {
        sqlx::query("SELECT 1 FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .execute(&mut *conn)
            .await?;
    }
    let lock_clause = if lock { "FOR UPDATE OF k" } else { "" };
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LINK_COLUMNS}, ({PORTAL_LEAD_SQL}) AS lead_open
           FROM lead_payer_links k
           JOIN leads l ON l.id = k.lead_id
           WHERE k.token_hash = $1
           {lock_clause}"#
    )))
    .bind(token_hash)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Err(Refusal::LinkInvalid);
    };
    let link = Link::from_row(&row)?;
    let lead_open = row.try_get::<bool, _>("lead_open").unwrap_or(false);
    check_usable(conn, &link, lead_open).await?;
    Ok(link)
}

pub(super) async fn check_usable(
    conn: &mut PgConnection,
    link: &Link,
    lead_open: bool,
) -> Result<(), Refusal> {
    if link.revoked_at.is_some() || !lead_open {
        return Err(Refusal::LinkRevoked);
    }
    let declaration = lead_payer::load_declaration(conn, link.lead_id).await?;
    let current = declaration.filter(|declaration| {
        declaration.is_third_party()
            && declaration.contact_consent_at.is_some()
            && lead_payer::same_payer_key(&link.payer_key, &declaration.payer_key())
            && normalized_email(declaration.email.as_deref()) == normalized_email(Some(&link.email))
    });
    if current.is_none() {
        return Err(Refusal::LinkRevoked);
    }
    if payer_is_representative(conn, link.lead_id, current.as_ref()).await? {
        return Err(Refusal::LinkRevoked);
    }
    if link.expires_at <= Utc::now() {
        return Err(Refusal::LinkExpired);
    }
    if link.locked_at.is_some() {
        return Err(Refusal::LinkLocked);
    }
    Ok(())
}

pub(super) fn check_session(
    link: &Link,
    headers: &HeaderMap,
    now: DateTime<Utc>,
) -> Result<(), Refusal> {
    let Some(raw) = headers.get(HEADER_SESSION) else {
        return Err(Refusal::SessionRequired);
    };
    let Some(session) = raw
        .to_str()
        .ok()
        .map(str::trim)
        .filter(|value| is_secret(value))
    else {
        return Err(Refusal::SessionExpired);
    };
    match (&link.session_hash, link.session_expires_at) {
        (Some(stored), Some(until)) if until > now && same_hash(&hash_token(session), stored) => {
            Ok(())
        }
        _ => Err(Refusal::SessionExpired),
    }
}

pub(super) async fn payer_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Transaction<'static, Postgres>, Link), Response> {
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| intake::internal(error, "begin payer call"))?;
    let link = resolve_link(&mut tx, headers)
        .await
        .map_err(Refusal::into_response)?;
    let now = Utc::now();
    check_session(&link, headers, now).map_err(Refusal::into_response)?;
    sqlx::query(
        "UPDATE lead_payer_links SET session_expires_at = $2, last_seen_at = $3 WHERE id = $1",
    )
    .bind(link.id)
    .bind(now + Duration::minutes(SESSION_IDLE_MINUTES))
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|error| intake::internal(error, "renew payer session"))?;
    Ok((tx, link))
}

pub(super) async fn refuse(tx: Transaction<'static, Postgres>, response: Response) -> Response {
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    response
}

pub(super) async fn revoke_active(
    conn: &mut PgConnection,
    lead_id: Uuid,
    reason: &str,
    actor: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let revoked: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE lead_payer_links
           SET revoked_at = now(), revoked_by = $3, revoked_reason = $2,
               session_hash = NULL, session_expires_at = NULL,
               code_hash = NULL, code_expires_at = NULL
           WHERE lead_id = $1 AND revoked_at IS NULL
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(reason)
    .bind(actor)
    .fetch_all(&mut *conn)
    .await?;
    for link_id in &revoked {
        audit::write_in_transaction(
            conn,
            &audit::domain_event(
                "payer_link_revoked",
                actor,
                "lead",
                Some(lead_id),
                json!({ "link_id": link_id, "reason": reason }),
            ),
        )
        .await?;
    }
    Ok(revoked)
}

pub(super) enum Writer {
    Link {
        link_id: Uuid,
        ip_hash: Option<String>,
    },
    Parent {
        user_id: Uuid,
    },
    Staff {
        user_id: Uuid,
    },
}

impl Writer {
    pub(super) fn actor(&self) -> Option<Uuid> {
        match self {
            Writer::Link { .. } => None,
            Writer::Parent { user_id } | Writer::Staff { user_id } => Some(*user_id),
        }
    }

    pub(super) fn link_id(&self) -> Option<Uuid> {
        match self {
            Writer::Link { link_id, .. } => Some(*link_id),
            Writer::Parent { .. } | Writer::Staff { .. } => None,
        }
    }

    pub(super) fn access_kind(&self) -> &'static str {
        match self {
            Writer::Link { .. } => "payer",
            Writer::Parent { .. } => "guardian",
            Writer::Staff { .. } => "staff",
        }
    }

    pub(super) fn event(
        &self,
        action: &str,
        entity_type: &str,
        entity_id: Uuid,
        mut context: Value,
    ) -> audit::AuditEvent {
        match self {
            Writer::Link { link_id, .. } => context["link_id"] = json!(link_id),
            Writer::Parent { .. } => context["access_kind"] = json!("guardian"),
            Writer::Staff { .. } => {
                context["access_kind"] = json!("staff");
                context["recorded_how"] = json!("paper");
            }
        }
        let mut event =
            audit::domain_event(action, self.actor(), entity_type, Some(entity_id), context);
        if let Writer::Link { ip_hash, .. } = self {
            event.ip_hash = ip_hash.clone();
        }
        event
    }
}

pub(super) fn consent_required() -> Response {
    coded(
        StatusCode::FORBIDDEN,
        "payer_consent_required",
        "Please read and acknowledge the privacy notice first",
        json!({}),
    )
}

pub(super) fn already_submitted() -> Response {
    coded(
        StatusCode::CONFLICT,
        "payer_submitted",
        "The answers are sent; GMED reopens them for corrections",
        json!({}),
    )
}

pub(super) fn database(error: sqlx::Error) -> Response {
    intake::internal(error, "payer questionnaire")
}

pub(super) fn billing_error(error: PortalBillingError) -> Response {
    match error {
        PortalBillingError::Invalid { field, message } => invalid_field(&field, message),
        PortalBillingError::Database(error) => database(error),
        PortalBillingError::RouteByPayer | PortalBillingError::NotDeclared => {
            invalid_field("payment_method", "The payment route cannot be saved")
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn record_consent(
    conn: &mut PgConnection,
    context: &LeadContext,
    writer: &Writer,
    lead_id: Uuid,
    body: &[u8],
    ip: Option<&str>,
    default_language: Option<&str>,
    payer_informed: Option<bool>,
) -> Result<(), Response> {
    if context.submitted_at().is_some() {
        return Err(already_submitted());
    }
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| invalid_field("body", "A JSON object is expected"))?;
    if value.get("acknowledged") != Some(&Value::Bool(true)) {
        return Err(invalid_field(
            "acknowledged",
            "Please acknowledge the privacy notice",
        ));
    }
    let stored = context.statement.as_ref();
    let channels = match value.get("contact_channels") {
        None => stored
            .map(|statement| statement.contact_channels.clone())
            .unwrap_or_default(),
        Some(channels) => {
            let chosen =
                list_of(channels, "contact_channels").map_err(FieldError::into_response)?;
            if chosen
                .iter()
                .any(|channel| !CONTACT_CHANNELS.contains(&channel.trim()))
            {
                return Err(invalid_field("contact_channels", "Not one of the channels"));
            }
            CONTACT_CHANNELS
                .iter()
                .filter(|channel| chosen.iter().any(|value| value.trim() == **channel))
                .map(|channel| channel.to_string())
                .collect()
        }
    };
    let language = match value.get("language") {
        None | Some(Value::Null) => default_language
            .filter(|language| LANGUAGES.contains(language))
            .map(str::to_string),
        Some(Value::String(language)) if LANGUAGES.contains(&language.trim()) => {
            Some(language.trim().to_string())
        }
        Some(_) => return Err(invalid_field("language", "Not one of the languages")),
    };
    let first = stored.is_none_or(|statement| statement.privacy_ack_at.is_none());
    sqlx::query(
        r#"UPDATE lead_payer_statements
           SET privacy_ack_at = COALESCE(privacy_ack_at, now()),
               privacy_text_version = CASE WHEN privacy_ack_at IS NULL THEN $2
                                           ELSE privacy_text_version END,
               privacy_language = CASE WHEN privacy_ack_at IS NULL THEN $3
                                       ELSE privacy_language END,
               privacy_ip = CASE WHEN privacy_ack_at IS NULL THEN $4 ELSE privacy_ip END,
               contact_channels = $5,
               updated_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(PRIVACY_TEXT_VERSION)
    .bind(language)
    .bind(ip)
    .bind(channels)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    let mut audit_context = json!({ "first": first, "text_version": PRIVACY_TEXT_VERSION });
    if let Some(recorded) = payer_informed {
        audit_context["payer_informed_recorded"] = json!(recorded);
    }
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_consent",
            "lead",
            lead_id,
            audit_context,
        ),
    )
    .await
    .map_err(database)
}

pub(super) async fn save_patch(
    conn: &mut PgConnection,
    context: &LeadContext,
    writer: &Writer,
    lead_id: Uuid,
    body: &[u8],
    today: NaiveDate,
) -> Result<bool, Response> {
    let staff = matches!(writer, Writer::Staff { .. });
    let Some(statement) = context
        .statement
        .as_ref()
        .filter(|statement| staff || statement.privacy_ack_at.is_some())
    else {
        return Err(consent_required());
    };
    if statement.submitted_at.is_some() {
        return Err(already_submitted());
    }
    let declaration = context.declaration.clone().unwrap_or_default();
    let parent = match writer {
        Writer::Parent { .. } => context.paying_parent(),
        Writer::Link { .. } | Writer::Staff { .. } => None,
    };
    let organisation = declaration.is_organisation();
    let (answers_patch, route_patch) = split_patch(
        body,
        PatchScope {
            organisation,
            cabinet: matches!(writer, Writer::Parent { .. }),
        },
    )?;
    let mut next = apply_answers_patch(&statement.answers, &answers_patch, organisation, today)
        .map_err(FieldError::into_response)?;
    let effective = effective_answers(&next, &declaration, parent, &context.organisation_mask);
    if effective.relationship_kind.as_deref() != Some("other") {
        next.relationship = None;
    }
    if effective.habitual_residence_country.is_some()
        && effective.habitual_residence_country == effective.country
    {
        next.habitual_residence_country = None;
    }
    let route = if route_patch.is_empty() {
        None
    } else {
        let patch =
            PortalBillingPatch::parse(&Value::Object(route_patch)).map_err(billing_error)?;
        Some(lead_payer::apply_payment_route_patch(&declaration, &patch).map_err(billing_error)?)
    };
    let mut changed: Vec<&'static str> = ANSWER_KEYS
        .iter()
        .copied()
        .filter(|key| {
            statement.answers.value(key) != next.value(key)
                || statement.answers.is_cleared(key) != next.is_cleared(key)
        })
        .collect();
    if let Some((_, route_changed)) = &route {
        changed.extend(route_changed.iter().copied());
    }
    if changed.is_empty() {
        return Ok(false);
    }
    if next != statement.answers {
        store_answers(conn, lead_id, &next, writer.actor())
            .await
            .map_err(database)?;
    }
    if let Some((declaration, route_changed)) = &route
        && !route_changed.is_empty()
    {
        if let Writer::Staff { user_id } = writer {
            lead_payer::store_payment_route_by_staff(conn, lead_id, declaration, *user_id)
                .await
                .map_err(database)?;
        } else {
            lead_payer::store_payment_route(conn, lead_id, declaration)
                .await
                .map_err(database)?;
            mark_payment_route(conn, lead_id).await.map_err(database)?;
        }
    }
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_update",
            "lead",
            lead_id,
            json!({ "fields": changed }),
        ),
    )
    .await
    .map_err(database)?;
    crate::risk::store::reassess(conn, lead_id, crate::risk::store::Cause::PayerLink, None)
        .await
        .map_err(database)?;
    Ok(true)
}

pub(super) const PAYMENT_ROUTE_MARKER_KEY: &str = "payer_link_payment_route";

pub(crate) fn payment_route_marker(lead_id: Uuid, declaration: &Declaration) -> String {
    intake::value_marker(
        lead_id,
        PAYMENT_ROUTE_MARKER_KEY,
        Some(&declaration.payment_route_marker_value()),
    )
}

pub(super) async fn mark_payment_route(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(stored) = lead_payer::load_declaration(conn, lead_id).await? else {
        return Ok(());
    };
    sqlx::query("UPDATE lead_payer_statements SET payment_route_marker = $2 WHERE lead_id = $1")
        .bind(lead_id)
        .bind(payment_route_marker(lead_id, &stored))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub(super) fn staff_upload_refusal(context: &LeadContext) -> Option<Response> {
    if context.submitted_at().is_some() {
        return Some(already_submitted());
    }
    (context.uploads.len() >= MAX_PAYER_UPLOADS).then(|| {
        coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_documents",
            "Too many documents of the payer",
            json!({ "max_documents": MAX_PAYER_UPLOADS }),
        )
    })
}

pub(super) fn upload_refusal(context: &LeadContext) -> Option<Response> {
    let statement = context
        .statement
        .as_ref()
        .filter(|statement| statement.privacy_ack_at.is_some());
    match statement {
        None => Some(consent_required()),
        Some(statement) if statement.submitted_at.is_some() => Some(already_submitted()),
        Some(_) if context.uploads.len() >= MAX_PAYER_UPLOADS => Some(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_documents",
            "Too many documents of the payer",
            json!({ "max_documents": MAX_PAYER_UPLOADS }),
        )),
        Some(_) => None,
    }
}

pub(super) const REGISTER_EXTRACT_NOTE: &str =
    "Handelsregisterauszug (vom Zahler über den Link hochgeladen)";

pub(super) struct StoredFile {
    pub(super) document_id: Uuid,
    pub(super) file_size: i64,
    pub(super) storage_key: String,
    pub(super) mime_type: String,
    pub(super) sha256: String,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn store_payer_file(
    state: &AppState,
    lead_id: Uuid,
    kind: UploadKind,
    payer_name: &str,
    uploaded_by: Uuid,
    ursprung: &str,
    register_extract: bool,
    multipart: &mut Multipart,
) -> Result<StoredFile, Response> {
    let (file_name, content_type, data) = intake::read_upload_file(multipart).await?;
    if intake::is_heic_upload(&file_name, content_type.as_deref(), &data) {
        return Err(intake::unsupported_upload(true));
    }
    let sha256 = intake::content_sha256(&data);
    let mut conn = state.db.acquire().await.map_err(database)?;
    if intake::is_duplicate_upload(&mut conn, lead_id, kind, None, &sha256)
        .await
        .map_err(database)?
    {
        return Err(intake::duplicate_document());
    }
    drop(conn);
    let mime_type =
        crate::routes::leads::validate_lead_attachment(&file_name, content_type.as_deref(), &data)
            .await?;
    if !intake::IDENTITY_DOCUMENT_MIME_TYPES.contains(&mime_type.as_str()) {
        return Err(intake::unsupported_upload(false));
    }
    let (auto_name, category) = match kind {
        UploadKind::PayerIdentity if register_extract => {
            (format!("Handelsregisterauszug – {payer_name}"), "identity")
        }
        UploadKind::PayerIdentity => (
            format!("Ausweisdokument – Zahler/in {payer_name}"),
            "identity",
        ),
        _ => (
            format!("Nachweis der Mittelherkunft – {payer_name}"),
            "administrative",
        ),
    };
    let input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id: None,
        lead_id: Some(lead_id),
        order_id: None,
        appointment_id: None,
        auto_name: &auto_name,
        original_filename: &file_name,
        art: kind.as_str(),
        category: Some(category),
        status: "active",
        visibility: "internal",
        is_medical: false,
        mime_type: &mime_type,
        klinik: None,
        ursprung: Some(ursprung),
        notes: register_extract.then_some(REGISTER_EXTRACT_NOTE),
        document_direction: Some("incoming"),
        document_variant: Some("original"),
        document_language: None,
        access_category: Some("internal"),
        document_date: Some(crate::app_time::today()),
        source_person: Some("payer"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: Some("GMED"),
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id: None,
        replaces_document_id: None,
        version_number: 1,
        uploaded_by,
    };
    let (document_id, file_size, _, storage_key) =
        persist_document_file(state, &data, &input).await?;
    Ok(StoredFile {
        document_id,
        file_size,
        storage_key,
        mime_type,
        sha256,
    })
}

pub(super) async fn register_payer_file(
    conn: &mut PgConnection,
    lead_id: Uuid,
    kind: UploadKind,
    writer: &Writer,
    file: &StoredFile,
) -> Result<(), Response> {
    if intake::is_duplicate_upload(conn, lead_id, kind, None, &file.sha256)
        .await
        .map_err(database)?
    {
        return Err(intake::duplicate_document());
    }
    sqlx::query(
        r#"INSERT INTO lead_portal_uploads
               (document_id, lead_id, uploaded_by, access_kind, consent_record_id, kind,
                payer_link_id, content_sha256)
           VALUES ($1, $2, $3, $4, NULL, $5, $6, $7)"#,
    )
    .bind(file.document_id)
    .bind(lead_id)
    .bind(writer.actor())
    .bind(writer.access_kind())
    .bind(kind.as_str())
    .bind(writer.link_id())
    .bind(&file.sha256)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_upload",
            "document",
            file.document_id,
            json!({
                "lead_id": lead_id,
                "kind": kind.as_str(),
                "mime_type": file.mime_type,
                "file_size": file.file_size,
            }),
        ),
    )
    .await
    .map_err(database)
}

pub(super) fn adopted_declaration(current: &Declaration, answers: &Answers) -> Declaration {
    let mut next = current.clone();
    if !current.is_representative() {
        adopt_identity(&mut next, answers);
    }
    next
}

pub(super) fn adopt_identity(next: &mut Declaration, answers: &Answers) {
    fn set(target: &mut Option<String>, value: &Option<String>) {
        if value.is_some() {
            target.clone_from(value);
        }
    }
    if next.is_organisation() {
        set(&mut next.organisation_name, &answers.organisation_name);
    } else {
        set(&mut next.first_name, &answers.first_name);
        set(&mut next.last_name, &answers.last_name);
        if answers.date_of_birth.is_some() {
            next.date_of_birth = answers.date_of_birth;
        }
        set(&mut next.place_of_birth, &answers.birth_place);
        if !answers.citizenships.is_empty() {
            next.citizenships.clone_from(&answers.citizenships);
        }
    }
    set(&mut next.address_supplement, &answers.address_supplement);
    set(&mut next.street, &answers.street);
    set(&mut next.zip, &answers.zip);
    set(&mut next.city, &answers.city);
    set(&mut next.country, &answers.country);
    set(&mut next.phone, &answers.phone);
    if let Some(kind) = &answers.relationship_kind {
        next.relationship_kind = Some(kind.clone());
        next.relationship = if kind == "other" {
            answers.relationship.clone()
        } else {
            None
        };
    }
}

pub(crate) fn funds_source_label(source: &str) -> &str {
    match source {
        "employment" => "Gehalt / nichtselbständige Arbeit",
        "business_income" => "Einkünfte aus Unternehmen / selbständiger Tätigkeit",
        "savings" => "Ersparnisse",
        "asset_sale" => "Verkauf von Vermögenswerten",
        "inheritance_gift" => "Erbschaft / Schenkung",
        "business_revenue" => "Geschäftstätigkeit / Umsatz",
        "equity" => "Eigenkapital",
        "loan" => "Darlehen / Kredit",
        "insurance_benefit" => "Versicherungsleistung",
        "donation" => "Spende / Zuwendung",
        "other" => "Sonstiges",
        other => other,
    }
}

pub(super) async fn submit_in_tx(
    conn: &mut PgConnection,
    context: &LeadContext,
    writer: &Writer,
    viewer: Viewer,
    lead_id: Uuid,
    declared_correct: bool,
) -> Result<u8, Response> {
    if context.submitted_at().is_some() {
        return Err(already_submitted());
    }
    let check = lead_enhanced_check::payer_form_check(conn, lead_id)
        .await
        .map_err(database)?;
    let built = questionnaire(context, viewer, &check, crate::app_time::today());
    if !built.missing.is_empty() {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "questionnaire_incomplete",
            "Please complete the questionnaire first",
            json!({ "missing": built.missing }),
        ));
    }
    if !declared_correct {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "declaration_required",
            "Please confirm that your details are complete and correct",
            json!({}),
        ));
    }
    store_answers(conn, lead_id, &built.answers, writer.actor())
        .await
        .map_err(database)?;
    sqlx::query(
        r#"UPDATE lead_payer_statements
           SET declared_correct_at = now(), submitted_at = now(), adopted_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    if let Writer::Staff { user_id } = writer {
        sqlx::query(
            "UPDATE lead_payer_statements SET source = $2, answered_by_user = $3 WHERE lead_id = $1",
        )
        .bind(lead_id)
        .bind(SOURCE_STAFF)
        .bind(user_id)
        .execute(&mut *conn)
        .await
        .map_err(database)?;
        revoke_active(conn, lead_id, "paper_answers", Some(*user_id))
            .await
            .map_err(database)?;
    }
    let adopted = adopted_declaration(&built.route, &built.answers);
    lead_payer::adopt_payer_identity(conn, lead_id, &adopted, writer.actor(), writer.link_id())
        .await
        .map_err(database)?;
    let payer_key = adopted.payer_key();
    sqlx::query(
        "UPDATE lead_payer_links SET payer_key = $2 WHERE lead_id = $1 AND revoked_at IS NULL",
    )
    .bind(lead_id)
    .bind(&payer_key)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    sqlx::query("UPDATE lead_payer_statements SET payer_key = $2 WHERE lead_id = $1")
        .bind(lead_id)
        .bind(payer_key)
        .execute(&mut *conn)
        .await
        .map_err(database)?;
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_submitted",
            "lead",
            lead_id,
            json!({ "check_level": built.level, "check_reasons": built.reasons }),
        ),
    )
    .await
    .map_err(database)?;
    crate::risk::store::reassess(conn, lead_id, crate::risk::store::Cause::PayerLink, None)
        .await
        .map_err(database)?;
    Ok(built.level)
}

pub(super) async fn notify_submitted(state: &AppState, lead_id: Uuid, level: u8) {
    intake::notify_lead_staff_with(
        state,
        lead_id,
        "lead_payer_submitted",
        "Payer sent the cost coverage details",
        &format!(
            "The payer's details are in the lead wizard under \"Angaben des Zahlers\" (check level {level})."
        ),
        Some(json!({ "level": level })),
    )
    .await;
}

pub(super) fn declared_correct(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| value.get("declared_correct").and_then(Value::as_bool))
        .unwrap_or(false)
}
