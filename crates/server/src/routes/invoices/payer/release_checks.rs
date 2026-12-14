use super::*;

#[derive(Deserialize, Default, Clone, Copy, Debug)]
pub(crate) struct ReleaseConfirmations {
    #[serde(default)]
    pub confirm_minor_recipient: bool,
    #[serde(default)]
    pub confirm_recipient_not_party: bool,
    #[serde(default)]
    pub confirm_advance_recipient_mismatch: bool,
}

#[derive(Debug)]
pub(crate) enum ReleaseRecipientBlock {
    Incomplete(Vec<&'static str>),
    Refused {
        code: &'static str,
        message: &'static str,
        details: Value,
    },
    NeedsConfirmation {
        code: &'static str,
        message: &'static str,
        field: &'static str,
        details: Value,
    },
    Database(sqlx::Error),
}

impl From<sqlx::Error> for ReleaseRecipientBlock {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl ReleaseRecipientBlock {
    pub fn into_response(self, invoice_id: Uuid) -> axum::response::Response {
        match self {
            Self::Incomplete(missing) => coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "recipient_address_incomplete",
                "The invoice recipient needs a full name and postal address with country before release",
                json!({ "missing": missing }),
            ),
            Self::Refused {
                code,
                message,
                details,
            } => coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message, details),
            Self::NeedsConfirmation {
                code,
                message,
                field,
                details,
            } => coded_err(
                StatusCode::CONFLICT,
                code,
                message,
                json!({ "confirm_field": field, "details": details }),
            ),
            Self::Database(error) => {
                tracing::error!(%error, %invoice_id, "check invoice recipient for release");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update invoice",
                )
            }
        }
    }
}

fn confirmation(actor_id: Uuid, at: &str) -> Value {
    json!({ "by": actor_id, "at": at })
}

struct RecipientEvaluation {
    live: Value,
    recipient: document::InvoiceRecipient,
    missing: Vec<&'static str>,
    party: ContractingParty,
    payer_role: Option<String>,
    minor_recipient: bool,
    is_party: bool,
    patient_plain_name: String,
    mismatched_advances: Vec<MismatchedAdvance>,
    same_person_advances: Vec<MismatchedAdvance>,
}

struct MismatchedAdvance {
    invoice_number: Option<String>,
    recipient_name: Option<String>,
    total_gross: Decimal,
    paid_gross: Decimal,
    open_gross: Decimal,
}

pub(crate) fn advance_names_same_person(
    advance_name: Option<&str>,
    advance_role: Option<&str>,
    recipient_name: &str,
    recipient_role: Option<&str>,
) -> bool {
    advance_role != Some(PAYER_ROLE_COST_BEARER)
        && recipient_role != Some(PAYER_ROLE_COST_BEARER)
        && advance_name.is_some_and(|name| same_name(name, recipient_name))
}

impl MismatchedAdvance {
    fn to_json(&self) -> Value {
        json!({
            "invoice_number": self.invoice_number,
            "recipient_name": self.recipient_name,
            "total_gross": crate::money::money_string(self.total_gross),
            "paid_gross": crate::money::money_string(self.paid_gross),
            "open_gross": crate::money::money_string(self.open_gross),
        })
    }
}

fn mismatched_numbers(advances: &[MismatchedAdvance]) -> Vec<Option<String>> {
    advances
        .iter()
        .map(|advance| advance.invoice_number.clone())
        .collect()
}

fn mismatched_json(advances: &[MismatchedAdvance]) -> Vec<Value> {
    advances.iter().map(MismatchedAdvance::to_json).collect()
}

impl RecipientEvaluation {
    fn needs_party_confirmation(&self) -> bool {
        !self.is_party
            && !self.minor_recipient
            && !matches!(
                self.payer_role.as_deref(),
                Some(PAYER_ROLE_COST_BEARER | PAYER_ROLE_INVOICE_ADDRESS)
            )
    }

    fn service_recipient_name(&self) -> Option<String> {
        if self.is_party || recipient_is_named_party(Some(&self.recipient.name), &self.party) {
            None
        } else {
            Some(self.party.debtor_name())
        }
    }

    fn invoice_address_names_party(&self) -> bool {
        invoice_address_names_party(&self.recipient.name, &self.party, &self.patient_plain_name)
    }

    fn invoice_address_of_third_party(&self) -> bool {
        self.payer_role.as_deref() == Some(PAYER_ROLE_INVOICE_ADDRESS)
            && !self.is_party
            && !self.invoice_address_names_party()
    }
}

fn invoice_address_names_party(
    recipient_name: &str,
    party: &ContractingParty,
    patient_plain_name: &str,
) -> bool {
    recipient_is_named_party(Some(recipient_name), party)
        || (party.kind != PartyKind::LegalRepresentatives
            && same_name(recipient_name, patient_plain_name))
        || party
            .representatives
            .iter()
            .any(|representative| same_name(&representative.name, recipient_name))
}

async fn contracting_role_names_party(
    conn: &mut PgConnection,
    evaluation: &RecipientEvaluation,
) -> Result<bool, sqlx::Error> {
    let name = evaluation.recipient.name.as_str();
    let party = &evaluation.party;
    if invoice_address_names_party(name, party, &evaluation.patient_plain_name) {
        return Ok(true);
    }
    let comparable = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if comparable.is_empty() {
        return Ok(false);
    }
    if party.patient_is_minor || party.kind != PartyKind::Patient {
        let related = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM patient_relations relation
                   LEFT JOIN patients person ON person.id = relation.related_patient_id
                   WHERE relation.patient_id = $1
                     AND relation.relation_type IN ('mother', 'father', 'parent', 'guardian')
                     AND lower(regexp_replace(btrim(COALESCE(
                             NULLIF(btrim(relation.related_name), ''),
                             concat_ws(' ', person.first_name, person.last_name)
                         )), '\s+', ' ', 'g')) = $2
               )"#,
        )
        .bind(party.patient_id)
        .bind(&comparable)
        .fetch_one(&mut *conn)
        .await?;
        if related {
            return Ok(true);
        }
    }
    let Some(declared) = lead_payer::patient_declaration(conn, party.patient_id).await? else {
        return Ok(false);
    };
    let on = crate::app_time::date_of(declared.converted_at);
    Ok(
        crate::routes::lead_representatives::load_on(conn, declared.lead_id, on)
            .await?
            .is_some_and(|loaded| {
                loaded.representation.minor
                    && loaded
                        .representation
                        .representatives
                        .iter()
                        .any(|person| same_name(&person.name(), name))
            }),
    )
}

async fn evaluate_recipient(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<RecipientEvaluation, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT invoice.patient_id, invoice.order_id, invoice.invoice_type, invoice.payer_role,
                  patient.birth_date,
                  btrim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_plain_name
           FROM invoices invoice
           JOIN patients patient ON patient.id = invoice.patient_id
           WHERE invoice.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_one(&mut *conn)
    .await?;
    let patient_id = row.try_get::<Uuid, _>("patient_id")?;
    let order_id = row.try_get::<Option<Uuid>, _>("order_id")?;
    let invoice_type = row.try_get::<String, _>("invoice_type")?;
    let payer_role = row.try_get::<Option<String>, _>("payer_role")?;
    let birth_date = row.try_get::<Option<NaiveDate>, _>("birth_date")?;
    let patient_plain_name = row
        .try_get::<Option<String>, _>("patient_plain_name")?
        .unwrap_or_default();

    let live = document::resolve_live_recipient(conn, invoice_id).await?;
    let recipient = document::InvoiceRecipient::from_json(&live, false);
    let missing = document::missing_address_parts(&recipient);
    let today = crate::app_time::today();
    let party = contracting_party::resolve(conn, patient_id, order_id, None, today).await?;
    let minor_recipient = recipient.kind == "patient" && is_minor_on(birth_date, today);
    let is_party = party.is_recipient(&live);
    let other_record_advances = match (invoice_type.as_str(), order_id) {
        ("final", Some(order_id)) => {
            let sql = format!(
                r#"SELECT advance.invoice_number,
                          advance.recipient_snapshot ->> 'name' AS recipient_name,
                          advance.payer_role AS advance_payer_role,
                          advance.total_gross, advance.paid_amount,
                          GREATEST(
                              advance.total_gross - advance.credited_amount - advance.paid_amount,
                              0
                          ) AS open_gross
                   FROM invoices final_invoice
                   JOIN invoices advance
                     ON advance.order_id = final_invoice.order_id
                    AND advance.patient_id = final_invoice.patient_id
                   WHERE final_invoice.id = $4
                     AND advance.order_id = $1
                     AND advance.patient_id = $2
                     AND advance.invoice_type = 'advance'
                     AND advance.released_at IS NOT NULL
                     AND advance.status <> 'cancelled'
                     AND invoice_recipient_identity(advance.recipient_snapshot)
                         IS DISTINCT FROM invoice_recipient_identity($3::jsonb)
                     AND advance.total_gross - advance.credited_amount
                         - COALESCE((
                             SELECT SUM(allocation.amount_gross)
                             FROM invoice_prepayment_allocations allocation
                             WHERE allocation.advance_invoice_id = advance.id
                         ), 0) > 0
                     AND {covers}
                   ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
                covers = super::super::advance_settlement::FINAL_QUOTE_COVERS_ADVANCE,
            );
            sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
                .bind(order_id)
                .bind(patient_id)
                .bind(&live)
                .bind(invoice_id)
                .fetch_all(&mut *conn)
                .await?
                .into_iter()
                .map(|row| {
                    let advance_role: Option<String> = row.try_get("advance_payer_role")?;
                    Ok((
                        MismatchedAdvance {
                            invoice_number: row.try_get("invoice_number")?,
                            recipient_name: row.try_get("recipient_name")?,
                            total_gross: row.try_get("total_gross")?,
                            paid_gross: row.try_get("paid_amount")?,
                            open_gross: row.try_get("open_gross")?,
                        },
                        advance_role,
                    ))
                })
                .collect::<Result<Vec<_>, sqlx::Error>>()?
        }
        _ => Vec::new(),
    };
    let (same_person_advances, mismatched_advances): (Vec<_>, Vec<_>) = other_record_advances
        .into_iter()
        .partition(|(advance, advance_role)| {
            advance_names_same_person(
                advance.recipient_name.as_deref(),
                advance_role.as_deref(),
                &recipient.name,
                payer_role.as_deref(),
            )
        });
    let same_person_advances: Vec<MismatchedAdvance> = same_person_advances
        .into_iter()
        .map(|(advance, _)| advance)
        .collect();
    let mismatched_advances: Vec<MismatchedAdvance> = mismatched_advances
        .into_iter()
        .map(|(advance, _)| advance)
        .collect();
    Ok(RecipientEvaluation {
        live,
        recipient,
        missing,
        party,
        payer_role,
        minor_recipient,
        is_party,
        patient_plain_name,
        mismatched_advances,
        same_person_advances,
    })
}

pub(crate) const PAYER_NOT_IDENTIFIED: &str = "payer_not_identified";

async fn later_payer_missing(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    evaluation: &RecipientEvaluation,
) -> Result<Vec<&'static str>, sqlx::Error> {
    if evaluation.is_party || evaluation.recipient.kind == "patient" {
        return Ok(Vec::new());
    }
    let names_party = match evaluation.payer_role.as_deref() {
        Some(PAYER_ROLE_CONTRACTING_PARTY) => {
            contracting_role_names_party(conn, evaluation).await?
        }
        Some(PAYER_ROLE_INVOICE_ADDRESS) => evaluation.invoice_address_names_party(),
        _ => false,
    };
    if names_party {
        return Ok(Vec::new());
    }
    let sql = format!(
        r#"SELECT i.patient_id, i.order_id, {columns},
                  GREATEST(i.payer_updated_at, o.payer_updated_at) AS payer_since
           FROM invoices i LEFT JOIN orders o ON o.id = i.order_id
           WHERE i.id = $1"#,
        columns = payer_columns("i", ""),
    );
    let row = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_one(&mut *conn)
        .await?;
    let patient_id: Uuid = row.try_get("patient_id")?;
    let order_id: Option<Uuid> = row.try_get("order_id")?;
    let since: Option<chrono::DateTime<Utc>> = row.try_get("payer_since")?;
    let mut record = PayerRecord::from_row(&row, "");
    if !record.is_set() {
        let inherited = inherited_invoice_payer(conn, order_id, patient_id).await?;
        if inherited.source == "payer_declaration" || !inherited.record.is_set() {
            return Ok(Vec::new());
        }
        record = inherited.record;
    }
    if let Some(declared) = lead_payer::patient_declaration(conn, patient_id).await?
        && declared.declaration.is_third_party()
    {
        let legal_form = lead_payer::payer_legal_form(conn, declared.lead_id).await?;
        let named = [legal_form.as_deref(), None].into_iter().any(|form| {
            declared
                .declaration
                .order_payer_record(record.notes.clone(), form)
                .is_some_and(|written| {
                    PayerRecord {
                        payer_role: record.payer_role.clone(),
                        ..written
                    }
                    .same_apart_from_organisation_box(&record)
                })
        });
        if named {
            return Ok(Vec::new());
        }
    }
    let (coverage, identity) = sqlx::query_as::<_, (bool, bool)>(
        r#"SELECT
              EXISTS (
                  SELECT 1 FROM documents d
                  WHERE d.patient_id = $1
                    AND ($2::uuid IS NULL OR d.order_id = $2)
                    AND (d.generated_template_id = 'cost_coverage_declaration'
                         OR d.art = 'cost_coverage_declaration')
                    AND d.signed_at IS NOT NULL
                    AND d.status <> 'archived'
                    AND d.file_deleted_at IS NULL
                    AND COALESCE(
                            (SELECT original.created_at FROM documents original
                             WHERE original.id = d.replaces_document_id),
                            d.created_at) >= COALESCE($3, '-infinity'::timestamptz)
              ),
              EXISTS (
                  SELECT 1 FROM documents d
                  WHERE d.patient_id = $1
                    AND d.art = 'payer_identity'
                    AND d.status <> 'archived'
                    AND d.file_deleted_at IS NULL
                    AND d.created_at >= COALESCE($3, '-infinity'::timestamptz)
              ) OR EXISTS (
                  -- A payer who is a patient was identified on the own record.
                  SELECT 1 FROM patients payer
                  WHERE payer.id = $4
                    AND NULLIF(btrim(payer.passport_number), '') IS NOT NULL
              )"#,
    )
    .bind(patient_id)
    .bind(order_id)
    .bind(since)
    .bind(record.payer_patient_id)
    .fetch_one(&mut *conn)
    .await?;
    let mut missing = Vec::new();
    if !coverage {
        missing.push("cost_coverage_signed");
    }
    if !identity {
        missing.push("payer_identity_document");
    }
    Ok(missing)
}

pub(crate) async fn draft_release_checks(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    _viewer: Uuid,
) -> Result<Value, sqlx::Error> {
    let invoice_patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_one(&mut *conn)
            .await?;
    if invoice_patient_id.is_none() {
        let mut warnings = Vec::new();
        if !super::super::release::issuer_tax_registration_configured(conn).await? {
            warnings
                .push(json!({ "code": super::super::release::ISSUER_TAX_REGISTRATION_MISSING }));
        }
        let live = document::resolve_live_recipient(conn, invoice_id).await?;
        let recipient = document::InvoiceRecipient::from_json(&live, false);
        let missing = document::missing_address_parts(&recipient);
        if !missing.is_empty() {
            warnings.push(json!({
                "code": "recipient_address_incomplete",
                "missing": missing,
            }));
        }
        return Ok(json!({
            "warnings": warnings,
            "contracting_party": Value::Null,
            "recipient_is_contracting_party": true,
        }));
    }

    let evaluation = evaluate_recipient(conn, invoice_id).await?;
    let mut warnings = Vec::new();
    if !super::super::release::issuer_tax_registration_configured(conn).await? {
        warnings.push(json!({ "code": super::super::release::ISSUER_TAX_REGISTRATION_MISSING }));
    }
    if !evaluation.missing.is_empty() {
        warnings.push(json!({
            "code": "recipient_address_incomplete",
            "missing": evaluation.missing,
        }));
    }
    if evaluation
        .party
        .recipient_renames_representative(&evaluation.live)
    {
        warnings.push(
            json!({ "code": crate::routes::lead_invoice_recipient::RECIPIENT_NOT_CONTRACTING }),
        );
    }
    let payer_missing = later_payer_missing(conn, invoice_id, &evaluation).await?;
    if !payer_missing.is_empty() {
        warnings.push(json!({
            "code": PAYER_NOT_IDENTIFIED,
            "missing": payer_missing,
            "invoice_address_not_party": evaluation.invoice_address_of_third_party(),
            "contracting_party_name": evaluation.party.debtor_name(),
        }));
    }
    if evaluation.minor_recipient {
        warnings.push(json!({ "code": "minor_patient_recipient" }));
    }
    if evaluation.needs_party_confirmation() {
        warnings.push(json!({ "code": "recipient_not_contracting_party" }));
    }
    if !evaluation.mismatched_advances.is_empty() {
        warnings.push(json!({
            "code": "advance_recipient_mismatch",
            "advance_invoice_numbers": mismatched_numbers(&evaluation.mismatched_advances),
            "advances": mismatched_json(&evaluation.mismatched_advances),
        }));
    }
    let (invoice_type, order_id, line_items) = sqlx::query_as::<_, (String, Option<Uuid>, Value)>(
        "SELECT invoice_type, order_id, line_items FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_one(&mut *conn)
    .await?;
    let (_, not_rendered) = super::super::document::load_invoice_service_timing(
        conn,
        &invoice_type,
        order_id,
        &line_items,
    )
    .await?;
    if not_rendered.any() {
        warnings.push(json!({
            "code": "services_not_delivered",
            "scope": if not_rendered == super::super::document::ServicesNotRendered::All {
                "all"
            } else {
                "some"
            },
        }));
    }
    Ok(json!({
        "warnings": warnings,
        "contracting_party": party_summary(&evaluation.party),
        "recipient_is_contracting_party": evaluation.is_party,
    }))
}

pub(crate) async fn release_recipient_snapshot(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    confirmations: ReleaseConfirmations,
    actor_id: Uuid,
) -> Result<Value, ReleaseRecipientBlock> {
    let invoice_patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_one(&mut *conn)
            .await?;
    if invoice_patient_id.is_none() {
        let live = document::resolve_live_recipient(conn, invoice_id).await?;
        let recipient = document::InvoiceRecipient::from_json(&live, false);
        let missing = document::missing_address_parts(&recipient);
        if !missing.is_empty() {
            return Err(ReleaseRecipientBlock::Incomplete(missing));
        }
        let now = Utc::now().to_rfc3339();
        let mut snapshot = match live {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        snapshot.insert("service_recipient_name".into(), Value::Null);
        snapshot.insert("contracting_party".into(), Value::Null);
        snapshot.insert("confirmations".into(), Value::Object(Map::new()));
        snapshot.insert("captured".into(), json!("release"));
        snapshot.insert("captured_at".into(), json!(now));
        snapshot.insert("captured_by".into(), json!(actor_id));
        return Ok(Value::Object(snapshot));
    }

    let evaluation = evaluate_recipient(conn, invoice_id).await?;
    if !evaluation.missing.is_empty() {
        return Err(ReleaseRecipientBlock::Incomplete(evaluation.missing));
    }
    if evaluation
        .party
        .recipient_renames_representative(&evaluation.live)
    {
        return Err(ReleaseRecipientBlock::Refused {
            code: crate::routes::lead_invoice_recipient::RECIPIENT_NOT_CONTRACTING,
            message: "A parent contracts for the minor patient and receives the invoice; address it to that parent or record another payer",
            details: json!({
                "recipient_name": evaluation.recipient.name,
                "contracting_party": party_summary(&evaluation.party),
            }),
        });
    }
    let payer_missing = later_payer_missing(conn, invoice_id, &evaluation).await?;
    if !payer_missing.is_empty() {
        return Err(ReleaseRecipientBlock::Refused {
            code: PAYER_NOT_IDENTIFIED,
            message: "A third party pays: the signed cost coverage declaration and the payer's identity document are needed first",
            details: json!({
                "missing": payer_missing,
                "recipient_name": evaluation.recipient.name,
                "invoice_address_not_party": evaluation.invoice_address_of_third_party(),
                "contracting_party_name": evaluation.party.debtor_name(),
            }),
        });
    }
    let now = Utc::now().to_rfc3339();
    let mut confirmed = Map::new();

    if evaluation.minor_recipient {
        if !confirmations.confirm_minor_recipient {
            return Err(ReleaseRecipientBlock::NeedsConfirmation {
                code: "minor_patient_recipient",
                message: "The invoice is addressed to a minor patient; set the payer (e.g. a parent) or confirm",
                field: "confirm_minor_recipient",
                details: json!({ "contracting_party": party_summary(&evaluation.party) }),
            });
        }
        confirmed.insert(
            "minor_patient_recipient".into(),
            confirmation(actor_id, &now),
        );
    }

    if evaluation.needs_party_confirmation() {
        if !confirmations.confirm_recipient_not_party {
            return Err(ReleaseRecipientBlock::NeedsConfirmation {
                code: "recipient_not_contracting_party",
                message: "The invoice recipient is not the contracting party; mark the payer as cost bearer or confirm",
                field: "confirm_recipient_not_party",
                details: json!({
                    "recipient_name": evaluation.recipient.name,
                    "contracting_party": party_summary(&evaluation.party),
                }),
            });
        }
        confirmed.insert(
            "recipient_not_contracting_party".into(),
            confirmation(actor_id, &now),
        );
    }

    if !evaluation.mismatched_advances.is_empty() {
        if !confirmations.confirm_advance_recipient_mismatch {
            return Err(ReleaseRecipientBlock::NeedsConfirmation {
                code: "advance_recipient_mismatch",
                message: "Advance invoices of this order went to another recipient; the final invoice deducts advances of the same recipient only",
                field: "confirm_advance_recipient_mismatch",
                details: json!({
                    "advance_invoice_numbers": mismatched_numbers(&evaluation.mismatched_advances),
                    "advances": mismatched_json(&evaluation.mismatched_advances),
                }),
            });
        }
        let mut numbers = mismatched_numbers(&evaluation.mismatched_advances);
        numbers.extend(mismatched_numbers(&evaluation.same_person_advances));
        confirmed.insert(
            "advance_recipient_mismatch".into(),
            json!({
                "by": actor_id,
                "at": now,
                "advance_invoice_numbers": numbers,
                "advances": mismatched_json(&evaluation.mismatched_advances),
                "same_person_advance_invoice_numbers":
                    mismatched_numbers(&evaluation.same_person_advances),
            }),
        );
    } else if !evaluation.same_person_advances.is_empty() {
        confirmed.insert(
            "advance_recipient_mismatch".into(),
            json!({
                "at": now,
                "same_person": true,
                "advance_invoice_numbers":
                    mismatched_numbers(&evaluation.same_person_advances),
                "same_person_advance_invoice_numbers":
                    mismatched_numbers(&evaluation.same_person_advances),
            }),
        );
    }

    let service_recipient_name = evaluation.service_recipient_name();
    let mut snapshot = match evaluation.live {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    snapshot.insert(
        "service_recipient_name".into(),
        json!(service_recipient_name),
    );
    snapshot.insert("contracting_party".into(), party_summary(&evaluation.party));
    snapshot.insert("payer_role".into(), json!(evaluation.payer_role));
    snapshot.insert("confirmations".into(), Value::Object(confirmed));
    snapshot.insert("captured".into(), json!("release"));
    snapshot.insert("captured_at".into(), json!(now));
    snapshot.insert("captured_by".into(), json!(actor_id));
    Ok(Value::Object(snapshot))
}

pub(crate) fn party_summary(party: &ContractingParty) -> Value {
    json!({
        "kind": party.kind.as_str(),
        "explicit": party.explicit,
        "debtor_name": party.debtor_name(),
        "patient_is_minor": party.patient_is_minor,
        "representatives": party.representatives.iter().map(|representative| json!({
            "relation_id": representative.relation_id,
            "name": representative.name,
        })).collect::<Vec<_>>(),
    })
}
