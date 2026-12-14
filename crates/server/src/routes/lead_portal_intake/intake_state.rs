use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UploadKind {
    Medical,
    Identity,
    RepresentativeIdentity,
    RepresentativeAuthority,
    PayerIdentity,
    PayerFundsProof,
    SelfFundsProof,
    RelationshipProof,
}

pub(crate) const SELF_FUNDS_PROOF_KIND: &str = "self_funds_proof";

pub(crate) const RELATIONSHIP_PROOF_KIND: &str = "relationship_proof";

pub(crate) const PAYER_UPLOAD_KINDS: [&str; 2] = ["payer_identity", "payer_funds_proof"];

impl UploadKind {
    pub(crate) fn after_send(self) -> AfterSend {
        match self {
            UploadKind::Medical => AfterSend::Added,
            UploadKind::Identity | UploadKind::RepresentativeIdentity => AfterSend::IdentityCopy,
            UploadKind::RepresentativeAuthority
            | UploadKind::SelfFundsProof
            | UploadKind::RelationshipProof
            | UploadKind::PayerIdentity
            | UploadKind::PayerFundsProof => AfterSend::FollowUp,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            UploadKind::Medical => "medical",
            UploadKind::Identity => "identity",
            UploadKind::RepresentativeIdentity => lead_representatives::UPLOAD_IDENTITY,
            UploadKind::RepresentativeAuthority => lead_representatives::UPLOAD_AUTHORITY,
            UploadKind::PayerIdentity => PAYER_UPLOAD_KINDS[0],
            UploadKind::PayerFundsProof => PAYER_UPLOAD_KINDS[1],
            UploadKind::SelfFundsProof => SELF_FUNDS_PROOF_KIND,
            UploadKind::RelationshipProof => RELATIONSHIP_PROOF_KIND,
        }
    }

    pub(super) fn consent(self) -> Option<ConsentPurpose> {
        match self {
            UploadKind::Medical => Some(ConsentPurpose::HealthData),
            UploadKind::Identity
            | UploadKind::RepresentativeIdentity
            | UploadKind::RepresentativeAuthority
            | UploadKind::SelfFundsProof
            | UploadKind::RelationshipProof => Some(ConsentPurpose::InquiryProcessing),
            UploadKind::PayerIdentity | UploadKind::PayerFundsProof => None,
        }
    }

    pub(super) fn of_representative(self) -> bool {
        matches!(
            self,
            UploadKind::RepresentativeIdentity | UploadKind::RepresentativeAuthority
        )
    }
}

pub(crate) fn payment_route_by(
    payer: Option<&lead_payer::Declaration>,
    representation: &lead_representatives::Representation,
    caller: Option<Uuid>,
) -> PaymentRouteBy {
    let Some(payer) = payer.filter(|payer| payer.is_third_party() || payer.is_representative())
    else {
        return PaymentRouteBy::Patient;
    };
    let parent = lead_representatives::payer_same_person(representation, Some(payer))
        .and_then(|id| representation.find(id));
    if payer.is_representative() && !parent.is_some_and(|parent| parent.has_login()) {
        return PaymentRouteBy::Patient;
    }
    match (parent, caller) {
        (Some(parent), Some(caller)) if parent.login_user_ids.contains(&caller) => {
            PaymentRouteBy::Guardian
        }
        (Some(parent), None) if parent.has_login() => PaymentRouteBy::Patient,
        _ => PaymentRouteBy::Payer,
    }
}

pub(super) fn route_caller(kind: AccessKind, user_id: Uuid) -> Option<Uuid> {
    (!matches!(kind, AccessKind::Staff)).then_some(user_id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExtraQuestions {
    pub check_required: bool,
    pub required: bool,
    pub funds: bool,
    pub occupation: bool,
    pub sector: bool,
    pub payment_background: bool,
    pub payer_funds: bool,
    pub payer_states_funds: bool,
}

impl ExtraQuestions {
    pub(crate) fn of(
        check_required: bool,
        payer: Option<&lead_payer::Declaration>,
        route_by: PaymentRouteBy,
        _answered_by_payer: bool,
    ) -> Self {
        let third_party = payer.is_some_and(lead_payer::Declaration::is_third_party);
        let self_pays = payer.is_some_and(|payer| payer.payer_kind == lead_payer::PAYER_KIND_SELF);
        let paying_parent = route_by == PaymentRouteBy::Guardian;
        let outside = third_party && !paying_parent && lead_payer::outside_first_circle(payer);
        let required = check_required || outside;
        Self {
            check_required,
            required,
            funds: check_required && self_pays,
            occupation: check_required && !paying_parent,
            sector: check_required,
            payment_background: required && third_party && !paying_parent,
            payer_funds: false,
            payer_states_funds: check_required && third_party && !paying_parent,
        }
    }

    pub(crate) fn for_minor(mut self, minor: bool) -> Self {
        if minor {
            self.occupation = false;
            self.sector = false;
        }
        self
    }

    pub(crate) fn to_json(self) -> Value {
        json!({
            "required": self.required,
            "asks": {
                "payment_background": self.payment_background,
                "payer_funds": self.payer_funds,
                "funds": self.funds,
                "occupation": self.occupation,
                "sector": self.sector,
                "funds_proof": self.funds,
                "payer_states_funds": self.payer_states_funds,
            },
            "funds_source_options": lead_payer::STATED_FUNDS_SOURCES,
        })
    }
}

pub(super) fn enhanced_answers_json(
    payer: Option<&lead_payer::Declaration>,
    identification: &Identification,
) -> Value {
    json!({
        "funds_source": payer.and_then(|payer| payer.self_funds_source.clone()),
        "funds_description": payer.and_then(|payer| payer.self_funds_description.clone()),
        "payer_funds_source": payer.and_then(|payer| payer.payer_funds_source_stated.clone()),
        "payer_funds_description": payer
            .and_then(|payer| payer.payer_funds_description_stated.clone()),
        "occupation": identification.occupation,
        "sector": identification.sector,
    })
}

pub(super) fn enhanced_marker_value(
    payer: Option<&lead_payer::Declaration>,
    identification: &Identification,
) -> String {
    enhanced_answers_json(payer, identification).to_string()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExtraState {
    pub questions: ExtraQuestions,
    pub funds_proof_uploaded: bool,
    pub payer_contact_known: bool,
    pub paying_parent: bool,
}

pub(super) fn missing_extra(
    payer: Option<&lead_payer::Declaration>,
    identification: &Identification,
    extra: ExtraState,
) -> Vec<&'static str> {
    let questions = extra.questions;
    if !questions.required {
        return Vec::new();
    }
    let blank = |value: Option<&String>| value.is_none_or(|value| value.trim().is_empty());
    let mut missing = Vec::new();
    if questions.payment_background && blank(identification.payment_background.as_ref()) {
        missing.push("enhanced_payment_background");
    }
    if questions.payer_funds {
        if payer.is_none_or(|payer| payer.payer_funds_source_stated.is_none()) {
            missing.push("enhanced_payer_funds_source");
        }
        if blank(payer.and_then(|payer| payer.payer_funds_description_stated.as_ref())) {
            missing.push("enhanced_payer_funds_description");
        }
    }
    if questions.funds {
        let (source_missing, description_missing) =
            crate::routes::lead_funds::lead_funds(payer, None)
                .patient
                .missing_parts();
        if source_missing {
            missing.push("enhanced_funds_source");
        }
        if description_missing {
            missing.push("enhanced_funds_description");
        }
    }
    if questions.occupation && blank(identification.occupation.as_ref()) {
        missing.push("enhanced_occupation");
    }
    if questions.sector && blank(identification.sector.as_ref()) {
        missing.push("enhanced_sector");
    }
    if questions.funds && !extra.funds_proof_uploaded {
        missing.push("enhanced_funds_proof_upload");
    }
    missing
}

#[allow(clippy::too_many_arguments)]
pub(super) fn missing_for_submit(
    data: &PersonalData,
    payer: Option<&lead_payer::Declaration>,
    identification: &Identification,
    identity_document_uploaded: bool,
    representation: Vec<String>,
    payment_route_by: PaymentRouteBy,
    extra: ExtraState,
    today: NaiveDate,
    base: &crate::risk::cabinet::BaseExtra,
) -> Vec<String> {
    let mut missing = data.missing_for_submit();
    if crate::routes::leads::is_minor_on(data.date_of_birth, today) {
        missing.retain(|key| *key != "phone");
    }
    missing.extend(lead_payer::portal_missing(payer).into_iter().filter(|key| {
        (payment_route_by != PaymentRouteBy::Guardian && !extra.paying_parent)
            || !matches!(
                *key,
                "payer_contact_consent" | "payer_cost_estimate_consent"
            )
    }));
    if !extra.payer_contact_known
        && !extra.paying_parent
        && payment_route_by != PaymentRouteBy::Guardian
    {
        missing.extend(lead_payer::portal_missing_contact(payer));
    }
    missing.extend(identification.missing_identity(today));
    if !identity_document_uploaded {
        missing.push("id_document_upload");
    }
    let mut missing = missing.into_iter().map(str::to_string).collect::<Vec<_>>();
    missing.extend(representation);
    let minor = crate::routes::leads::is_minor_on(data.date_of_birth, today);
    missing.extend(
        lead_payer::portal_missing_own_account(payer)
            .into_iter()
            .chain(lead_payer::portal_missing_billing(payer, payment_route_by))
            .chain(
                identification
                    .missing_legal()
                    .into_iter()
                    .filter(|key| !(minor && matches!(*key, "pep_self" | "pep_self_details"))),
            )
            .map(str::to_string),
    );
    crate::risk::cabinet::reshape_missing(missing, base)
}

pub(crate) fn with_invoice_recipient(
    missing: Vec<String>,
    recipient: &lead_invoice_recipient::Recipient,
    payer: Option<&lead_payer::Declaration>,
    paying_parent: bool,
    payment_background_given: bool,
) -> Vec<String> {
    const SECTION_SEVEN: [&str; 7] = [
        "invoice_to",
        "invoice_name",
        "invoice_address_supplement",
        "invoice_street",
        "invoice_zip",
        "invoice_city",
        "invoice_country",
    ];
    let fits = lead_invoice_recipient::payer_fits(recipient, payer, paying_parent)
        || (recipient.recipient.is_none() && payer.is_some());
    let organisation_pays =
        fits && !paying_parent && payer.is_some_and(lead_payer::Declaration::is_organisation);
    let mut reshaped: Vec<String> = missing
        .into_iter()
        .filter(|key| !SECTION_SEVEN.contains(&key.as_str()))
        .filter(|key| fits || !(key.starts_with("payer_") || key == "payment_method"))
        .filter(|key| {
            !(organisation_pays
                && matches!(
                    key.as_str(),
                    "payer_relationship_kind" | "payer_relationship"
                ))
        })
        .collect();
    let mut step_three: Vec<String> = lead_invoice_recipient::missing(recipient)
        .into_iter()
        .map(str::to_string)
        .collect();
    if !fits && lead_invoice_recipient::payer_question_reached(recipient) {
        if (recipient.is_third_party() || recipient.representative_contact_id.is_some())
            && recipient.is_payer == Some(true)
        {
            step_three.push("invoice_recipient_is_payer".to_string());
        } else {
            step_three.push("payer_kind".to_string());
        }
    }
    let at = reshaped
        .iter()
        .position(|key| key.starts_with("payer_") || key == "payment_method")
        .unwrap_or(reshaped.len());
    for (offset, key) in step_three.into_iter().enumerate() {
        reshaped.insert(at + offset, key);
    }
    let _ = payment_background_given;
    reshaped
}

pub(crate) fn upload_taken_over(upload: &PgRow) -> bool {
    let time = |column: &str| {
        upload
            .try_get::<Option<DateTime<Utc>>, _>(column)
            .ok()
            .flatten()
    };
    time("reviewed_at").is_some()
        || time("signed_at").is_some()
        || upload
            .try_get::<bool, _>("identity_in_use")
            .unwrap_or(false)
}

pub(crate) fn upload_file_name(upload: &PgRow) -> Option<String> {
    upload
        .try_get::<Option<String>, _>("original_filename")
        .ok()
        .flatten()
        .or_else(|| upload.try_get::<String, _>("auto_name").ok())
}

pub(crate) const REFUSED_UNREADABLE: &str = "unreadable";

pub(crate) const REFUSED_EXPIRED: &str = "expired";

pub(crate) struct RefusedIdentityUpload {
    pub document_id: Uuid,
    pub kind: String,
    pub representative_id: Option<Uuid>,
    pub file_name: Option<String>,
    pub reason: &'static str,
    pub storage_key: Option<String>,
    pub used_elsewhere: bool,
}

impl RefusedIdentityUpload {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "document_id": self.document_id,
            "file_name": self.file_name,
            "reason": self.reason,
            "representative_id": self.representative_id,
        })
    }
}

pub(crate) async fn refused_identity_uploads<'e, E>(
    executor: E,
    lead_id: Uuid,
    today: NaiveDate,
) -> Result<Vec<RefusedIdentityUpload>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let rows = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.representative_id,
                  d.original_filename, d.auto_name, d.storage_key,
                  COALESCE(g.id_document_unreadable, r.id_document_unreadable, false) AS unreadable,
                  (d.patient_id IS NOT NULL OR d.lead_id IS DISTINCT FROM u.lead_id
                   OR d.signed_at IS NOT NULL
                   OR EXISTS (SELECT 1 FROM document_shares s WHERE s.document_id = d.id)
                   OR EXISTS (SELECT 1 FROM document_review_events e WHERE e.document_id = d.id)
                  ) AS used_elsewhere
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           LEFT JOIN lead_gwg_declarations g
             ON u.kind = 'identity' AND g.lead_id = u.lead_id
           LEFT JOIN lead_representatives r
             ON u.kind = 'representative_identity' AND r.lead_id = u.lead_id
            AND r.contact_id = u.representative_id
           WHERE u.lead_id = $1
             AND u.kind IN ('identity', 'representative_identity')
             AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
             AND COALESCE(g.id_data_entered_at, r.id_data_entered_at) IS NOT NULL
             AND u.created_at <= COALESCE(g.id_data_entered_at, r.id_data_entered_at)
             AND (u.reviewed_at IS NULL
                  OR u.reviewed_at <= COALESCE(g.id_data_entered_at, r.id_data_entered_at))
             AND (COALESCE(g.id_document_unreadable, r.id_document_unreadable, false)
                  OR COALESCE(g.id_valid_until, r.id_valid_until) < $2)
           ORDER BY u.created_at, u.document_id"#,
    )
    .bind(lead_id)
    .bind(today)
    .fetch_all(executor)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(RefusedIdentityUpload {
                document_id: row.try_get("document_id")?,
                kind: row.try_get("kind")?,
                representative_id: row.try_get("representative_id")?,
                file_name: upload_file_name(row),
                reason: if row.try_get::<bool, _>("unreadable")? {
                    REFUSED_UNREADABLE
                } else {
                    REFUSED_EXPIRED
                },
                storage_key: row.try_get("storage_key")?,
                used_elsewhere: row.try_get("used_elsewhere")?,
            })
        })
        .collect()
}

#[derive(Default)]
pub(super) struct ReplacedRefusedCopies {
    pub(super) document_ids: Vec<Uuid>,
    pub(super) staged: Vec<crate::routes::documents::StagedDocumentDelete>,
    pub(super) translated_document_files: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn replace_refused_identity_copies(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    upload_kind: UploadKind,
    representative_id: Option<Uuid>,
    new_document_id: Uuid,
    actor: Uuid,
    access_kind: AccessKind,
    withdrawn_at: DateTime<Utc>,
    replaced: &mut ReplacedRefusedCopies,
) -> Result<Result<(), axum::response::Response>, sqlx::Error> {
    if !matches!(
        upload_kind,
        UploadKind::Identity | UploadKind::RepresentativeIdentity
    ) {
        return Ok(Ok(()));
    }
    let today = crate::app_time::today();
    let refused: Vec<RefusedIdentityUpload> = refused_identity_uploads(&mut **tx, lead_id, today)
        .await?
        .into_iter()
        .filter(|copy| {
            copy.kind == upload_kind.as_str()
                && copy.representative_id == representative_id
                && copy.document_id != new_document_id
                && !copy.used_elsewhere
        })
        .collect();
    if refused.is_empty() {
        return Ok(Ok(()));
    }
    let unreadable_cleared = refused.iter().any(|copy| copy.reason == REFUSED_UNREADABLE);
    for copy in &refused {
        let staged =
            match crate::routes::documents::stage_document_file_delete(copy.storage_key.as_deref())
                .await
            {
                Ok(staged) => staged,
                Err(response) => return Ok(Err(response)),
            };
        let file_removed = staged.is_some();
        replaced.staged.extend(staged);
        sqlx::query(
            r#"UPDATE documents
               SET status = 'archived',
                   visibility = 'internal',
                   storage_key = NULL,
                   file_deleted_at = now(),
                   file_deleted_by = $2,
                   file_delete_reason = 'Replaced by a new copy the patient uploaded in the portal'
               WHERE id = $1 AND file_deleted_at IS NULL"#,
        )
        .bind(copy.document_id)
        .bind(actor)
        .execute(&mut **tx)
        .await?;
        let derived = crate::routes::documents::purge_document_derived_content_in_tx(
            tx,
            &[copy.document_id],
            Some(actor),
        )
        .await?;
        replaced
            .translated_document_files
            .extend(derived.translated_document_files.iter().cloned());
        sqlx::query(
            "UPDATE lead_portal_uploads SET withdrawn_at = $2
             WHERE document_id = $1 AND withdrawn_at IS NULL",
        )
        .bind(copy.document_id)
        .bind(withdrawn_at)
        .execute(&mut **tx)
        .await?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "lead_portal_withdraw_document",
                Some(actor),
                "document",
                Some(copy.document_id),
                json!({
                    "lead_id": lead_id,
                    "access_kind": access_kind.as_str(),
                    "kind": copy.kind,
                    "representative_id": copy.representative_id,
                    "replaced_by_document_id": new_document_id,
                    "refusal": copy.reason,
                    "file_removed_from_disk": file_removed,
                    "derived_content_removed": derived,
                    "id_document_unreadable_cleared": unreadable_cleared,
                }),
            ),
        )
        .await?;
        replaced.document_ids.push(copy.document_id);
    }
    if unreadable_cleared {
        match representative_id {
            None => {
                sqlx::query(
                    "UPDATE lead_gwg_declarations SET id_document_unreadable = false
                     WHERE lead_id = $1",
                )
                .bind(lead_id)
                .execute(&mut **tx)
                .await?;
            }
            Some(representative_id) => {
                sqlx::query(
                    "UPDATE lead_representatives SET id_document_unreadable = false
                     WHERE lead_id = $1 AND contact_id = $2",
                )
                .bind(lead_id)
                .bind(representative_id)
                .execute(&mut **tx)
                .await?;
            }
        }
    }
    Ok(Ok(()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReusedIdentityDocument {
    pub document_id: Uuid,
    pub file_name: Option<String>,
    pub size_bytes: Option<i64>,
    pub mime_type: Option<String>,
    pub uploaded_at: DateTime<Utc>,
    pub uploaded_by: Option<Uuid>,
    pub reviewed: bool,
}

pub(crate) async fn reused_own_identity_documents(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    on: NaiveDate,
) -> Result<Vec<ReusedIdentityDocument>, sqlx::Error> {
    let Some(lead) = sqlx::query(
        r#"SELECT l.portal_user_id, l.date_of_birth,
                  g.id_data_entered_at,
                  COALESCE(g.id_document_unreadable, false) AS id_document_unreadable,
                  g.id_valid_until
           FROM leads l
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
           WHERE l.id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let Some(portal_user_id) = lead.try_get::<Option<Uuid>, _>("portal_user_id")? else {
        return Ok(Vec::new());
    };
    let date_of_birth: Option<NaiveDate> = lead.try_get("date_of_birth")?;
    if crate::routes::leads::is_minor_on(date_of_birth, on) {
        return Ok(Vec::new());
    }
    let min_uploaded_at = lead_representatives::min_reused_upload_time(
        lead.try_get("id_data_entered_at")?,
        lead.try_get("id_document_unreadable")?,
        lead.try_get("id_valid_until")?,
        on,
    );
    let rows = sqlx::query(
        r#"SELECT source.source_lead_id, source.source_rep_id, source.id,
                  source.original_filename, source.auto_name, source.file_size,
                  source.mime_type, source.uploaded_at, source.uploaded_by,
                  source.reviewed
           FROM (
               -- 1. The parent's own representative_identity uploaded on a minor child's open request.
               SELECT other.id AS source_lead_id, u.representative_id AS source_rep_id,
                      d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                      u.created_at AS uploaded_at, u.uploaded_by,
                      (u.reviewed_at IS NOT NULL OR d.signed_at IS NOT NULL
                       OR (er.id_data_entered_at IS NOT NULL
                           AND u.created_at <= er.id_data_entered_at)) AS reviewed
               FROM lead_portal_access a
               JOIN leads other ON other.id = a.lead_id
               JOIN lead_portal_uploads u ON u.lead_id = a.lead_id
                    AND u.representative_id = a.trusted_contact_id
                    AND u.kind = 'representative_identity'
                    AND u.withdrawn_at IS NULL
               JOIN documents d ON d.id = u.document_id
               LEFT JOIN lead_representatives er
                    ON er.lead_id = u.lead_id AND er.contact_id = u.representative_id
               WHERE a.lead_id <> $1
                 AND a.user_id = $2
                 AND a.kind = 'guardian'
                 AND a.revoked_at IS NULL
                 AND a.trusted_contact_id IS NOT NULL
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
                 AND NOT (
                     er.id_data_entered_at IS NOT NULL
                     AND u.created_at <= er.id_data_entered_at
                     AND (u.reviewed_at IS NULL OR u.reviewed_at <= er.id_data_entered_at)
                     AND (COALESCE(er.id_document_unreadable, false)
                          OR (er.id_valid_until IS NOT NULL AND er.id_valid_until < $3))
                 )
                 AND NOT (
                     er.id_valid_until IS NOT NULL AND er.id_valid_until < $3
                     AND (er.id_data_entered_at IS NULL OR u.created_at <= er.id_data_entered_at)
                 )

               UNION ALL

               -- 2. Another open adult request of the same login (portal upload).
               SELECT other.id AS source_lead_id, NULL::uuid AS source_rep_id,
                      d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                      u.created_at AS uploaded_at, u.uploaded_by,
                      (u.reviewed_at IS NOT NULL OR d.signed_at IS NOT NULL
                       OR (g.id_data_entered_at IS NOT NULL
                           AND u.created_at <= g.id_data_entered_at)) AS reviewed
               FROM leads other
               JOIN lead_portal_uploads u ON u.lead_id = other.id
                    AND u.kind = 'identity'
                    AND u.withdrawn_at IS NULL
               JOIN documents d ON d.id = u.document_id
               LEFT JOIN lead_gwg_declarations g ON g.lead_id = other.id
               WHERE other.id <> $1
                 AND other.portal_user_id = $2
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
                 AND NOT (other.date_of_birth IS NOT NULL
                          AND other.date_of_birth > ($3::date - INTERVAL '18 years'))
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
                 AND NOT (
                     g.id_data_entered_at IS NOT NULL
                     AND u.created_at <= g.id_data_entered_at
                     AND (u.reviewed_at IS NULL OR u.reviewed_at <= g.id_data_entered_at)
                     AND (COALESCE(g.id_document_unreadable, false)
                          OR (g.id_valid_until IS NOT NULL AND g.id_valid_until < $3))
                 )
                 AND NOT (
                     g.id_valid_until IS NOT NULL AND g.id_valid_until < $3
                     AND (g.id_data_entered_at IS NULL OR u.created_at <= g.id_data_entered_at)
                 )

               UNION ALL

               -- 3. Another open adult request of the same login (staff direct upload).
               SELECT other.id AS source_lead_id, NULL::uuid AS source_rep_id,
                      d.id, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                      d.created_at AS uploaded_at, NULL::uuid AS uploaded_by,
                      (d.signed_at IS NOT NULL
                       OR (g.id_data_entered_at IS NOT NULL
                           AND d.created_at <= g.id_data_entered_at)) AS reviewed
               FROM leads other
               JOIN documents d ON d.lead_id = other.id
               LEFT JOIN lead_gwg_declarations g ON g.lead_id = other.id
               WHERE other.id <> $1
                 AND other.portal_user_id = $2
                 AND other.qualification_status NOT IN ('deleted', 'archived')
                 AND other.converted_patient_id IS NULL
                 AND COALESCE(other.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')
                 AND NOT (other.date_of_birth IS NOT NULL
                          AND other.date_of_birth > ($3::date - INTERVAL '18 years'))
                 AND (d.art = 'identity' OR d.compliance_kind = 'identity')
                 AND d.status = 'active'
                 AND d.file_deleted_at IS NULL
                 AND NOT d.is_medical
                 AND NOT EXISTS (SELECT 1 FROM lead_portal_uploads u WHERE u.document_id = d.id)
                 AND NOT COALESCE(g.id_document_unreadable, false)
                 AND (g.id_valid_until IS NULL OR g.id_valid_until >= $3)
           ) source
           WHERE ($4::timestamptz IS NULL OR source.uploaded_at > $4)
           ORDER BY source.reviewed DESC, source.uploaded_at DESC, source.id"#,
    )
    .bind(lead_id)
    .bind(portal_user_id)
    .bind(on)
    .bind(min_uploaded_at)
    .fetch_all(&mut *conn)
    .await?;
    let Some(first) = rows.first() else {
        return Ok(Vec::new());
    };
    let winning_source = (
        first.try_get::<Uuid, _>("source_lead_id")?,
        first.try_get::<Option<Uuid>, _>("source_rep_id")?,
    );
    let mut selected: Vec<ReusedIdentityDocument> = rows
        .iter()
        .filter(|row| {
            row.try_get::<Uuid, _>("source_lead_id").ok() == Some(winning_source.0)
                && row
                    .try_get::<Option<Uuid>, _>("source_rep_id")
                    .ok()
                    .flatten()
                    == winning_source.1
        })
        .filter_map(|row| {
            Some(ReusedIdentityDocument {
                document_id: row.try_get("id").ok()?,
                file_name: upload_file_name(row),
                size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                uploaded_at: row.try_get::<DateTime<Utc>, _>("uploaded_at").ok()?,
                uploaded_by: row.try_get::<Option<Uuid>, _>("uploaded_by").ok().flatten(),
                reviewed: row.try_get::<bool, _>("reviewed").unwrap_or(false),
            })
        })
        .collect();
    selected.sort_by_key(|doc| (doc.uploaded_at, doc.document_id));
    Ok(selected)
}

pub(super) async fn identity_document_uploaded(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let today = crate::app_time::today();
    let direct: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1 FROM lead_portal_uploads u
               JOIN documents d ON d.id = u.document_id
               WHERE u.lead_id = $1 AND u.kind = 'identity'
                 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
           ) OR EXISTS (
               SELECT 1 FROM documents d JOIN leads l ON l.id = $1
               WHERE (d.lead_id = l.id OR d.patient_id = l.prospect_patient_id)
                 AND d.status = 'active' AND d.file_deleted_at IS NULL
                 AND d.compliance_kind = 'identity'
                 AND (d.lead_id IS NOT DISTINCT FROM l.id
                      OR NOT EXISTS (SELECT 1 FROM patients p
                                     WHERE p.id = l.prospect_patient_id
                                       AND p.passport_expiry < $2))
           )"#,
    )
    .bind(lead_id)
    .bind(today)
    .fetch_one(&mut *conn)
    .await?;
    if direct {
        return Ok(true);
    }
    Ok(!reused_own_identity_documents(conn, lead_id, today)
        .await?
        .is_empty())
}

pub(crate) async fn extra_state(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    payer: Option<&lead_payer::Declaration>,
    representation: &lead_representatives::Representation,
    caller: Option<Uuid>,
) -> Result<ExtraState, sqlx::Error> {
    let check_required = crate::routes::lead_enhanced_check::enhanced_check_triggers(conn, lead_id)
        .await?
        .required;
    let answered_by_payer =
        crate::routes::lead_payer_link::answered_by_payer(conn, lead_id, payer).await?;
    let funds_proof_uploaded: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1 FROM lead_portal_uploads u
               JOIN documents d ON d.id = u.document_id
               WHERE u.lead_id = $1 AND u.kind = 'self_funds_proof'
                 AND u.withdrawn_at IS NULL AND d.file_deleted_at IS NULL
           )"#,
    )
    .bind(lead_id)
    .fetch_one(&mut *conn)
    .await?;
    let route_by = payment_route_by(payer, representation, caller);
    Ok(ExtraState {
        questions: ExtraQuestions::of(check_required, payer, route_by, answered_by_payer)
            .for_minor(representation.minor),
        funds_proof_uploaded,
        payer_contact_known: answered_by_payer
            || !lead_payer::contact_consent_required(payer, representation),
        paying_parent: lead_representatives::payer_same_person(representation, payer).is_some(),
    })
}

pub(super) async fn pays_himself(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(lead_payer::load_declaration(conn, lead_id)
        .await?
        .is_some_and(|declaration| declaration.payer_kind == lead_payer::PAYER_KIND_SELF))
}

pub(super) fn payer_not_self() -> axum::response::Response {
    coded(
        StatusCode::CONFLICT,
        "payer_not_self",
        "The source of funds is asked when you pay yourself",
        json!({}),
    )
}

pub(super) fn payer_template_from_contact(
    contact: &Value,
    row: Option<&lead_representatives::Extras>,
) -> Value {
    let text = |key: &str| {
        contact
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (first_name, last_name) = lead_representatives::name_parts(
        text("name").unwrap_or_default(),
        row.map(|row| row.first_name.as_deref().unwrap_or_default()),
        row.map(|row| row.last_name.as_deref().unwrap_or_default()),
    );
    json!({
        "representative_id": lead_representatives::entry_id(contact),
        "first_name": first_name,
        "last_name": last_name,
        "date_of_birth": text("birth_date")
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
            .map(|date| date.format("%Y-%m-%d").to_string()),
        "email": text("email"),
        "phone": text("phone"),
        "citizenships": row.map(|row| row.citizenships.clone()).unwrap_or_default(),
        "address_supplement": row.and_then(|row| row.address_supplement.clone()),
        "street": row.and_then(|row| row.street.clone()),
        "zip": row.and_then(|row| row.zip.clone()),
        "city": row.and_then(|row| row.city.clone()),
        "country": row.and_then(|row| row.country.clone()),
    })
}

pub(super) async fn guardian_payer_template<'e, E>(
    executor: E,
    lead_id: Uuid,
    user_id: Uuid,
    representation: &lead_representatives::Loaded,
) -> Result<Option<Value>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let contact: Option<Value> = sqlx::query_scalar(
        r#"SELECT contact.entry
           FROM lead_portal_access a
           JOIN leads l ON l.id = a.lead_id
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(l.trusted_contacts) = 'array'
                    THEN l.trusted_contacts ELSE '[]'::jsonb END
           ) AS contact(entry)
           WHERE a.lead_id = $1
             AND a.user_id = $2
             AND a.kind = 'guardian'
             AND a.revoked_at IS NULL
             AND lower(contact.entry->>'id') = a.trusted_contact_id::text
           ORDER BY a.created_at DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    Ok(contact.as_ref().map(|contact| {
        let row = lead_representatives::entry_id(contact)
            .and_then(|contact_id| representation.row_of(contact_id));
        payer_template_from_contact(contact, row)
    }))
}

pub(crate) const CHANGED_SINCE_SUBMIT_SQL: &str = r#"l.portal_submitted_at IS NOT NULL AND (
    EXISTS (
        SELECT 1
        FROM jsonb_each(
            CASE WHEN jsonb_typeof(l.portal_field_updates) = 'object'
                 THEN l.portal_field_updates ELSE '{}'::jsonb END
        ) AS field(name, entry)
        WHERE field.name <> 'trusted_persons'
          -- The paying parent's own payment route after the send goes with its save.
          AND NOT COALESCE((field.entry->>'sent_with_save')::boolean, false)
          AND (field.entry->>'at')::timestamptz > GREATEST(
                l.portal_submitted_at,
                (SELECT ra.follow_up_answered_at FROM lead_risk_assessments ra WHERE ra.lead_id = l.id)
            )
    )
    OR EXISTS (
        SELECT 1 FROM lead_portal_uploads pu
        WHERE pu.lead_id = l.id
          AND pu.kind NOT IN ('payer_identity', 'payer_funds_proof', 'medical', 'identity',
                              'representative_identity')
          AND pu.access_kind <> 'staff'
          AND GREATEST(pu.created_at, pu.withdrawn_at) > GREATEST(
                l.portal_submitted_at,
                (SELECT ra.follow_up_answered_at FROM lead_risk_assessments ra WHERE ra.lead_id = l.id)
            )
    )
)"#;

pub(crate) async fn request_payload(
    state: &AppState,
    lead_id: Uuid,
    user_id: Uuid,
    kind: AccessKind,
) -> Result<Value, sqlx::Error> {
    crate::risk::cabinet::reassess_for_cabinet(&state.db, lead_id, user_id).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {PERSONAL_DATA_COLUMNS}, l.created_at, l.qualification_status,
                  l.services, l.needs_interpreter, l.notes, l.wizard_state,
                  l.compliance_status, l.portal_submitted_at,
                  ({CHANGED_SINCE_SUBMIT_SQL}) AS changed_since_submit
           FROM leads l
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .fetch_one(&state.db)
    .await?;
    let data = PersonalData::from_row(&row);
    let (payer, representation, answered_by_payer, extra, risk, stored_recipient) = {
        let mut conn = state.db.acquire().await?;
        let payer = lead_payer::load_declaration(&mut conn, lead_id).await?;
        let stored_recipient = lead_invoice_recipient::load(&mut conn, lead_id).await?;
        let answered_by_payer =
            crate::routes::lead_payer_link::answered_by_payer(&mut conn, lead_id, payer.as_ref())
                .await?;
        let representation = lead_representatives::load(&mut conn, lead_id)
            .await?
            .unwrap_or_default();
        let extra = extra_state(
            &mut conn,
            lead_id,
            payer.as_ref(),
            &representation.representation,
            route_caller(kind, user_id),
        )
        .await?;
        let risk = (
            crate::risk::cabinet::base_extra(&mut conn, lead_id, payer.as_ref()).await?,
            crate::risk::cabinet::follow_up_json(&mut conn, lead_id, user_id).await?,
            crate::risk::store::review_notice(&mut conn, lead_id).await?,
            crate::risk::cabinet::load_statements(&mut conn, lead_id).await?,
            crate::risk::cabinet::payer_extras(&mut conn, lead_id).await?,
        );
        (
            payer,
            representation,
            answered_by_payer,
            extra,
            risk,
            stored_recipient,
        )
    };
    let (base, mut follow_up, review_notice, statements, (payer_extras, billing_extras)) = risk;
    let (identification, _) = load_identification(&state.db, lead_id).await?;
    let payer_self_template = match kind {
        AccessKind::Guardian => {
            guardian_payer_template(&state.db, lead_id, user_id, &representation).await?
        }
        AccessKind::Own | AccessKind::Staff => None,
    };
    let uploads = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.created_at, u.reviewed_at, u.uploaded_by, u.access_kind,
                  d.original_filename, d.auto_name, d.file_size, d.mime_type, d.patient_id,
                  d.signed_at, d.lead_id,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id) AS in_review,
                  COALESCE(u.created_at <= CASE u.kind
                    WHEN 'identity' THEN (SELECT g.id_data_entered_at FROM lead_gwg_declarations g WHERE g.lead_id = u.lead_id)
                    WHEN 'representative_identity' THEN (SELECT r.id_data_entered_at FROM lead_representatives r WHERE r.lead_id = u.lead_id AND r.contact_id = u.representative_id)
                  END, false) AS identity_in_use
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           ORDER BY u.created_at, u.document_id"#,
    )
    .bind(lead_id)
    .fetch_all(&state.db)
    .await?;
    let sent_at = row
        .try_get::<Option<DateTime<Utc>>, _>("portal_submitted_at")
        .ok()
        .flatten();
    let follow_up_requested = follow_up["required"] == json!(true);
    let uploads_of = |kind: UploadKind| -> Vec<Value> {
        let removable_after_send = kind != UploadKind::Medical && follow_up_requested;
        uploads
            .iter()
            .filter(|upload| {
                upload.try_get::<String, _>("kind").ok().as_deref() == Some(kind.as_str())
            })
            .map(|upload| {
                let reviewed = upload_taken_over(upload);
                let mine = upload
                    .try_get::<Option<Uuid>, _>("uploaded_by")
                    .ok()
                    .flatten()
                    == Some(user_id);
                let moved = upload
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .ok()
                    .flatten()
                    .is_some();
                json!({
                    "id": upload.try_get::<Uuid, _>("document_id").ok(),
                    "file_name": upload_file_name(upload),
                    "size_bytes": upload.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                    "mime_type": upload.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                    "uploaded_at": upload.try_get::<DateTime<Utc>, _>("created_at").ok(),
                    "uploaded_by_me": mine,
                    "reviewed": reviewed,
                    "added_after_submit": sent_at
                        .zip(upload.try_get::<DateTime<Utc>, _>("created_at").ok())
                        .is_some_and(|(sent, uploaded)| uploaded > sent),
                    "can_delete": mine && !reviewed && !moved
                        && (sent_at.is_none() || removable_after_send)
                        && upload.try_get::<Option<Uuid>, _>("lead_id").ok().flatten() == Some(lead_id)
                        && !upload.try_get::<bool, _>("shared").unwrap_or(true)
                        && !upload.try_get::<bool, _>("in_review").unwrap_or(true),
                })
            })
            .collect()
    };
    let documents = uploads_of(UploadKind::Medical);
    let mut identity_documents = uploads_of(UploadKind::Identity);
    let funds_proof_documents = uploads_of(UploadKind::SelfFundsProof);
    let today = crate::app_time::today();
    let identity_uploaded = {
        let mut conn = state.db.acquire().await?;
        if identity_documents.is_empty() {
            for reused in reused_own_identity_documents(&mut conn, lead_id, today).await? {
                identity_documents.push(json!({
                    "id": reused.document_id,
                    "file_name": reused.file_name,
                    "size_bytes": reused.size_bytes,
                    "mime_type": reused.mime_type,
                    "uploaded_at": reused.uploaded_at,
                    "uploaded_by_me": reused.uploaded_by == Some(user_id),
                    "reviewed": reused.reviewed,
                    "added_after_submit": false,
                    "can_delete": false,
                    "from_other_request": true,
                }));
            }
        }
        identity_document_uploaded(&mut conn, lead_id).await?
    };
    let route_by = payment_route_by(
        payer.as_ref(),
        &representation.representation,
        route_caller(kind, user_id),
    );
    let minor_holder = representation
        .representation
        .minor
        .then(|| {
            lead_representatives::payer_same_person(&representation.representation, payer.as_ref())
                .and_then(|id| representation.representation.find(id))
                .or_else(|| {
                    representation
                        .representation
                        .representatives
                        .iter()
                        .find(|person| person.login_user_ids.contains(&user_id))
                })
                .map(lead_representatives::Representative::name)
                .filter(|name| !name.is_empty())
        })
        .flatten();
    let account_holder_suggestion = match route_by {
        PaymentRouteBy::Patient if representation.representation.minor => minor_holder,
        PaymentRouteBy::Patient => Some(
            [data.first_name.trim(), data.last_name.trim()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        )
        .filter(|name| !name.is_empty()),
        PaymentRouteBy::Guardian => representation
            .representation
            .representatives
            .iter()
            .find(|person| person.login_user_ids.contains(&user_id))
            .map(lead_representatives::Representative::name)
            .filter(|name| !name.is_empty()),
        PaymentRouteBy::Payer => None,
    };
    let paying_parent =
        lead_representatives::payer_same_person(&representation.representation, payer.as_ref())
            .is_some();
    let mut recipient = stored_recipient.unwrap_or_default();
    let _ = lead_invoice_recipient::resolve_parent(&mut recipient, &representation.representation);
    let mut missing = with_invoice_recipient(
        missing_for_submit(
            &data,
            payer.as_ref(),
            &identification,
            identity_uploaded,
            lead_representatives::missing_for_submit(&representation, today),
            route_by,
            extra,
            today,
            &base,
        ),
        &recipient,
        payer.as_ref(),
        paying_parent,
        identification
            .payment_background
            .as_deref()
            .is_some_and(|reason| !reason.trim().is_empty()),
    );
    missing.extend(lead_invoice_recipient::parent_recipient_missing(
        &recipient,
        &representation.representation,
    ));
    follow_up["answers"] = enhanced_answers_json(payer.as_ref(), &identification);
    follow_up["funds_source_options"] = json!(lead_payer::STATED_FUNDS_SOURCES);
    follow_up["funds_proof_documents"] = json!(funds_proof_documents);
    follow_up["relationship_proof_documents"] = json!(uploads_of(UploadKind::RelationshipProof));
    let identity_since = follow_up
        .as_object_mut()
        .and_then(|follow_up| follow_up.remove("identity_since"))
        .and_then(|value| serde_json::from_value::<DateTime<Utc>>(value).ok());
    follow_up["identity_documents"] = json!(
        identity_documents
            .iter()
            .filter(|document| {
                identity_since.is_none_or(|since| {
                    document.get("from_other_request") != Some(&json!(true))
                        && uploaded_after(document, since)
                })
            })
            .cloned()
            .collect::<Vec<_>>()
    );
    follow_up["refused_identity_documents"] = json!(
        refused_identity_uploads(&state.db, lead_id, today)
            .await?
            .iter()
            .map(RefusedIdentityUpload::to_json)
            .collect::<Vec<_>>()
    );
    let shown_payer = payer
        .as_ref()
        .map(|payer| payer.with_representative(&representation.representation));
    let mut payer_json = lead_payer::portal_payload(shown_payer.as_ref(), answered_by_payer);
    if !payer_json.is_null() {
        crate::risk::cabinet::merge_into(&mut payer_json, payer_extras);
    }
    let mut billing_json = lead_payer::portal_billing_payload(
        payer.as_ref(),
        route_by,
        account_holder_suggestion.as_deref(),
    );
    let mut billing_extras = billing_extras;
    if let Some(extras) = billing_extras.as_object_mut() {
        extras.remove("expected_total_eur");
    }
    crate::risk::cabinet::merge_into(&mut billing_json, billing_extras);
    crate::risk::cabinet::merge_into(&mut billing_json, recipient.portal_json());
    let payer_questionnaire = if route_by == PaymentRouteBy::Guardian {
        crate::routes::lead_payer_link::cabinet_summary(state, lead_id, user_id).await?
    } else {
        Value::Null
    };
    let mut consents = Map::new();
    let guardianship = under_guardianship(&mut *state.db.acquire().await?, lead_id).await?;
    for purpose in ConsentPurpose::ALL {
        let given = active_consent(&state.db, lead_id, user_id, purpose).await?;
        let withdrawn_at: Option<DateTime<Utc>> = if given.is_none() {
            sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
                "SELECT max(revoked_at) FROM consent_records \
                 WHERE lead_id = $1 AND user_id = $2 AND consent_type = $3 \
                   AND granted = true AND revoked_at IS NOT NULL",
            )
            .bind(lead_id)
            .bind(user_id)
            .bind(purpose.consent_type())
            .fetch_one(&state.db)
            .await?
        } else {
            None
        };
        let texts: Map<String, Value> = CONSENT_LANGUAGES
            .iter()
            .filter_map(|language| {
                purpose
                    .wording(
                        consent_text_kind(kind, data.date_of_birth),
                        language,
                        guardianship,
                    )
                    .map(|text| (language.to_string(), Value::String(text)))
            })
            .collect();
        consents.insert(
            purpose.consent_type().to_string(),
            json!({
                "type": purpose.consent_type(),
                "version": purpose.version(),
                "texts": texts,
                "given_at": given.map(|(_, given_at)| given_at),
                "withdrawn_at": withdrawn_at,
            }),
        );
    }
    let deadline = retention_deadline(state, lead_id).await;
    let consent_choice = consent_choices::current_for(&state.db, Some(lead_id), None).await?;
    let trusted_persons = load_trusted_persons(&state.db, lead_id).await?;
    Ok(json!({
        "lead_id": lead_id,
        "access_kind": kind.as_str(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").ok(),
        "personal_data": data.to_json(),
        "service_preferences": services::payload(&row),
        "progress": {
            "filled": data.filled_count(),
            "total": PROGRESS_FIELDS.len(),
            "missing_by_step": crate::risk::cabinet::missing_by_step(&missing),
            "missing_for_submit": missing,
        },
        "payer": payer_json,
        "payer_self_template": payer_self_template,
        "billing": billing_json,
        "payer_questionnaire": payer_questionnaire,
        "follow_up": follow_up,
        "review_notice": review_notice,
        "identification": crate::risk::cabinet::cabinet_identification(
            identification.to_json(),
            &statements,
        ),
        "minor": crate::routes::leads::is_minor_on(data.date_of_birth, today),
        "representation": lead_representatives::portal_payload(&representation, user_id),
        "documents": documents,
        "identity_documents": identity_documents,
        "max_documents": MAX_PORTAL_UPLOADS,
        "documents_used": uploads.iter().filter(|upload| {
            !PAYER_UPLOAD_KINDS.contains(&upload.try_get::<String, _>("kind").unwrap_or_default().as_str())
                && upload.try_get::<String, _>("access_kind").is_ok_and(|kind| kind != "staff")
        }).count(),
        "consents": consents,
        "consent_form": consent_form_json(consent_choice.as_ref(), user_id),
        "trusted_persons": trusted_persons,
        "disclosure": consent_choice.as_ref().and_then(|c| c.disclosure.as_ref()),
        "disclosure_company_name": disclosure_company_name(&state.db).await?,
        "submitted_at": row
            .try_get::<Option<DateTime<Utc>>, _>("portal_submitted_at")
            .ok()
            .flatten(),
        "changed_since_submit": follow_up_requested
            && row
                .try_get::<bool, _>("changed_since_submit")
                .unwrap_or(false),
        "retention_deadline_at": deadline,
    }))
}

pub(super) fn uploaded_after(document: &Value, since: DateTime<Utc>) -> bool {
    document
        .get("uploaded_at")
        .cloned()
        .and_then(|value| serde_json::from_value::<DateTime<Utc>>(value).ok())
        .is_some_and(|uploaded_at| uploaded_at > since)
}
