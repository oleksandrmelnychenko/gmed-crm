use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PayerReason {
    DeclarationMissing,
    BeneficialOwnerMissing,
    SourceOfFundsMissing,
    PayerIdentityIncomplete,
    PayerRepresentativeMissing,
    PayerNotInformed,
    CostAssumptionMissing,
    CostAssumptionOutdated,
    CostAssumptionTermsOutdated,
    CostAssumptionUnsigned,
    ClientOrderSignatureMissing,
    PayerNotIdentified,
    PayerDocumentDataMissing,
    PayerDocumentExpired,
}

impl PayerReason {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::DeclarationMissing => "payer_declaration_missing",
            Self::BeneficialOwnerMissing => "payer_beneficial_owner_missing",
            Self::SourceOfFundsMissing => "payer_source_of_funds_missing",
            Self::PayerIdentityIncomplete => "payer_identity_incomplete",
            Self::PayerRepresentativeMissing => "payer_representative_missing",
            Self::PayerNotInformed => "payer_not_informed",
            Self::CostAssumptionMissing => "cost_assumption_missing",
            Self::CostAssumptionOutdated => "cost_assumption_outdated",
            Self::CostAssumptionTermsOutdated => "cost_assumption_terms_outdated",
            Self::CostAssumptionUnsigned => "cost_assumption_unsigned",
            Self::ClientOrderSignatureMissing => "client_order_signature_missing",
            Self::PayerNotIdentified => "payer_not_identified",
            Self::PayerDocumentDataMissing => "payer_document_data_missing",
            Self::PayerDocumentExpired => "payer_document_expired",
        }
    }

    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::DeclarationMissing => "Payer declaration is missing",
            Self::BeneficialOwnerMissing => "Beneficial owner is not named",
            Self::SourceOfFundsMissing => "Source of funds is missing",
            Self::PayerIdentityIncomplete => "Third-party payer details are incomplete",
            Self::PayerRepresentativeMissing => {
                "Paying parent or legal representative is not named"
            }
            Self::PayerNotInformed => "Payer is not informed about the processing of their data",
            Self::CostAssumptionMissing => "Cost assumption declaration is missing",
            Self::CostAssumptionOutdated => "Cost assumption declaration names another payer",
            Self::CostAssumptionTermsOutdated => "Cost assumption declaration is out of date",
            Self::CostAssumptionUnsigned => "Cost assumption declaration is not signed",
            Self::ClientOrderSignatureMissing => "Customer order signature is missing",
            Self::PayerNotIdentified => "Third-party payer is not identified",
            Self::PayerDocumentDataMissing => "Payer identity document data are not entered",
            Self::PayerDocumentExpired => "Payer identity document has expired",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CostAssumptionDocument {
    pub document_id: Option<Uuid>,
    pub signed_at: Option<DateTime<Utc>>,
    pub current: bool,
    pub terms_only: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PayerState {
    pub declaration: Option<Declaration>,
    pub identity_changed_at: Option<DateTime<Utc>>,
    pub person_changed_at: Option<DateTime<Utc>>,
    pub patient_id: Option<Uuid>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub cost_assumption: CostAssumptionDocument,
    pub lead_citizenships: Vec<String>,
    pub order_id: Option<Uuid>,
    pub order_number: Option<String>,
    pub order_signed_patient: bool,
    pub order_signed_agency: bool,
    pub paying_parent: bool,
    pub minor_self: bool,
    pub funds_optional: bool,
    pub statement_funds: Option<crate::routes::lead_funds::StatementFunds>,
}

#[derive(Clone, Debug)]
pub(crate) struct PayerReadiness {
    pub reasons: Vec<PayerReason>,
    pub aml_countries: Vec<String>,
}

impl Default for PayerReadiness {
    fn default() -> Self {
        Self {
            reasons: vec![PayerReason::DeclarationMissing],
            aml_countries: Vec::new(),
        }
    }
}

impl PayerReadiness {
    #[cfg(test)]
    pub(crate) fn ready() -> Self {
        Self {
            reasons: Vec::new(),
            aml_countries: Vec::new(),
        }
    }

    pub(crate) fn ready_for_conversion(&self) -> bool {
        self.reasons.is_empty()
    }

    pub(crate) fn extend(&self, checks: &mut Vec<Value>, conversion_reasons: &mut Vec<String>) {
        let declaration_passed = !self.reasons.iter().any(|reason| {
            matches!(
                reason,
                PayerReason::DeclarationMissing
                    | PayerReason::BeneficialOwnerMissing
                    | PayerReason::SourceOfFundsMissing
                    | PayerReason::PayerIdentityIncomplete
                    | PayerReason::PayerRepresentativeMissing
                    | PayerReason::PayerNotInformed
            )
        });
        checks.push(json!({
            "key": "payer_declaration_complete",
            "label": "Payer declaration complete",
            "passed": declaration_passed,
            "blocking_for": "conversion",
            "stage": "documents",
        }));
        checks.push(json!({
            "key": "cost_assumption_signed",
            "label": "Cost assumption declaration signed by the third-party payer",
            "passed": !self.reasons.iter().any(|reason| matches!(
                reason,
                PayerReason::CostAssumptionMissing
                    | PayerReason::CostAssumptionOutdated
                    | PayerReason::CostAssumptionTermsOutdated
                    | PayerReason::CostAssumptionUnsigned
            )),
            "blocking_for": "conversion",
            "stage": "documents",
        }));
        checks.push(json!({
            "key": "payer_identified",
            "label": "Third-party payer identified (questionnaire or paper Selbstauskunft, and identity document) at risk level 2",
            "passed": !self.reasons.contains(&PayerReason::PayerNotIdentified),
            "blocking_for": "conversion",
            "stage": "compliance",
        }));
        checks.push(json!({
            "key": "payer_document_data_entered",
            "label": "Third-party payer's identity document data entered and valid",
            "passed": !self.reasons.iter().any(|reason| matches!(
                reason,
                PayerReason::PayerDocumentDataMissing | PayerReason::PayerDocumentExpired
            )),
            "blocking_for": "conversion",
            "stage": "compliance",
        }));
        conversion_reasons.extend(
            self.reasons
                .iter()
                .map(|reason| reason.message().to_string()),
        );
    }
}

impl PayerState {
    pub(super) fn is_third_party(&self) -> bool {
        self.declaration
            .as_ref()
            .is_some_and(Declaration::is_third_party)
    }

    pub(super) fn cost_assumption_required(&self) -> bool {
        self.is_third_party() && !self.paying_parent
    }

    pub(super) fn declaration_reasons(&self) -> Vec<PayerReason> {
        let Some(declaration) = &self.declaration else {
            return vec![PayerReason::DeclarationMissing];
        };
        let mut reasons =
            declaration.missing_with(!self.funds_optional, self.statement_funds.as_ref());
        if self.paying_parent {
            reasons.retain(|reason| *reason != PayerReason::PayerNotInformed);
        }
        if (declaration.is_representative() && !self.paying_parent) || self.minor_self {
            reasons.push(PayerReason::PayerRepresentativeMissing);
        }
        if declaration.is_third_party() && !self.paying_parent {
            match (
                self.cost_assumption.document_id,
                self.cost_assumption.current,
                self.cost_assumption.signed_at,
            ) {
                (None, _, _) => reasons.push(PayerReason::CostAssumptionMissing),
                (Some(_), false, _) if self.cost_assumption.terms_only => {
                    reasons.push(PayerReason::CostAssumptionTermsOutdated);
                }
                (Some(_), false, _) => reasons.push(PayerReason::CostAssumptionOutdated),
                (Some(_), true, None) => reasons.push(PayerReason::CostAssumptionUnsigned),
                (Some(_), true, Some(_)) => {}
            }
        }
        reasons
    }

    pub(crate) fn agency_gate(&self, client_signed_order: bool) -> Vec<PayerReason> {
        let mut reasons = Vec::new();
        if !client_signed_order {
            reasons.push(PayerReason::ClientOrderSignatureMissing);
        }
        reasons.extend(self.declaration_reasons());
        reasons
    }

    pub(crate) fn readiness(&self) -> PayerReadiness {
        let mut aml_countries: Vec<String> = Vec::new();
        let payer_countries = self
            .declaration
            .as_ref()
            .filter(|declaration| declaration.is_third_party())
            .map(|declaration| {
                declaration
                    .country
                    .iter()
                    .chain(declaration.citizenships.iter())
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for code in self.lead_citizenships.iter().chain(payer_countries.iter()) {
            if !aml_countries.contains(code) {
                aml_countries.push(code.clone());
            }
        }
        PayerReadiness {
            reasons: self.declaration_reasons(),
            aml_countries,
        }
    }

    pub(super) fn payload(&self) -> Value {
        let declaration_reasons = self.declaration_reasons();
        let gate = self.agency_gate(self.order_signed_patient);
        let codes = |reasons: &[PayerReason]| {
            reasons
                .iter()
                .map(|reason| reason.code())
                .collect::<Vec<_>>()
        };
        json!({
            "declaration": self.declaration.as_ref().map(|declaration| {
                let mut value = declaration.to_json();
                value["patient_id"] = json!(self.patient_id);
                value["created_at"] = json!(self.created_at.map(|at| at.to_rfc3339()));
                value["updated_at"] = json!(self.updated_at.map(|at| at.to_rfc3339()));
                value
            }),
            "status": {
                "complete": declaration_reasons.is_empty(),
                "paying_parent": self.paying_parent,
                "source_of_funds_required": !self.funds_optional,
                "missing": codes(&declaration_reasons),
                "cost_assumption": {
                    "required": self.cost_assumption_required(),
                    "document_id": self.cost_assumption.document_id,
                    "current": self.cost_assumption.current,
                    "signed": self.cost_assumption.current
                        && self.cost_assumption.signed_at.is_some(),
                    "signed_at": self.cost_assumption.signed_at.map(|at| at.to_rfc3339()),
                },
                "order_id": self.order_id,
                "order_number": self.order_number,
                "client_signed_order": self.order_signed_patient,
                "agency_signed_order": self.order_signed_agency,
                "agency_may_sign": gate.is_empty(),
                "agency_blocking": codes(&gate),
                "aml_countries": self.readiness().aml_countries,
            },
        })
    }
}

pub(super) fn identity_version(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Micros, true)
}

pub(crate) async fn load_payer_state(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<PayerState, sqlx::Error> {
    load_payer_state_with_context(conn, lead_id, None, None).await
}

pub(crate) async fn load_payer_state_with_context(
    conn: &mut PgConnection,
    lead_id: Uuid,
    enhanced_required: Option<bool>,
    preloaded_rep: Option<&lead_representatives::Loaded>,
) -> Result<PayerState, sqlx::Error> {
    let declaration_columns = DECLARATION_COLUMNS
        .split(',')
        .map(|column| format!("d.{}", column.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT lead.citizenships AS lead_citizenships,
                  lead.date_of_birth AS lead_date_of_birth,
                  {declaration_columns},
                  latest_order.id AS order_id, latest_order.order_number,
                  latest_order.signed_patient, latest_order.signed_agency,
                  cost.id AS cost_document_id, cost.signed_at AS cost_signed_at,
                  cost.payer_identity_version, cost.terms_current AS cost_terms_current,
                  sent.lead_id AS statement_lead_id,
                  sent.funds_sources AS statement_funds_sources,
                  sent.funds_description AS statement_funds_description
           FROM leads lead
           LEFT JOIN lead_payer_declarations d ON d.lead_id = lead.id
           LEFT JOIN lead_payer_statements sent
               ON sent.lead_id = lead.id AND sent.submitted_at IS NOT NULL
           LEFT JOIN LATERAL (
               SELECT o.id, o.order_number, o.signed_patient, o.signed_agency
               FROM orders o
               WHERE o.source_lead_id = lead.id
               ORDER BY o.created_at DESC, o.id DESC
               LIMIT 1
           ) latest_order ON true
           LEFT JOIN LATERAL (
               SELECT doc.id, doc.signed_at,
                      doc.generated_bindings ->> '_payer_identity_version' AS payer_identity_version,
                      -- The declaration names the order's services and amounts
                      -- (DEV QA 2026-10-30): one made before the order existed,
                      -- for another order or before the last change of the
                      -- order's terms or prepayment is outdated, like an order
                      -- document or an estimate (`document_terms_current`).
                      (
                          latest_order.id IS NOT DISTINCT FROM doc.order_id
                          AND NOT EXISTS (
                              SELECT 1 FROM orders terms
                              WHERE terms.id = doc.order_id
                                AND GREATEST(terms.client_terms_changed_at,
                                             terms.prepayment_terms_changed_at,
                                             terms.contracting_party_changed_at)
                                    > COALESCE(
                                        (SELECT original.created_at FROM documents original
                                         WHERE original.id = doc.replaces_document_id
                                           AND doc.ursprung IN ('paper_signature',
                                                                'electronic_signature')),
                                        doc.created_at)
                          )
                      ) AS terms_current
               FROM documents doc
               WHERE doc.generated_template_id = 'cost_coverage_declaration'
                 AND doc.status <> 'archived'
                 AND doc.file_deleted_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM documents n WHERE n.replaces_document_id = doc.id)
                 AND (doc.lead_id = lead.id
                      OR doc.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = lead.id))
               ORDER BY doc.created_at DESC, doc.id DESC
               LIMIT 1
           ) cost ON true
           WHERE lead.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(PayerState::default());
    };
    let mut state = PayerState {
        lead_citizenships: row.try_get("lead_citizenships").unwrap_or_default(),
        ..PayerState::default()
    };
    if row
        .try_get::<Option<String>, _>("payer_kind")
        .ok()
        .flatten()
        .is_some()
    {
        state.declaration = Some(Declaration::from_row(&row));
        state.identity_changed_at = row.try_get("identity_changed_at").ok().flatten();
        state.person_changed_at = row.try_get("payer_person_changed_at").ok().flatten();
        state.patient_id = row.try_get("patient_id").unwrap_or_default();
        state.created_at = row.try_get("created_at").ok().flatten();
        state.updated_at = row.try_get("updated_at").ok().flatten();
        if row
            .try_get::<Option<Uuid>, _>("statement_lead_id")
            .ok()
            .flatten()
            .is_some()
        {
            state.statement_funds = Some(crate::routes::lead_funds::StatementFunds {
                sources: row
                    .try_get::<Option<Vec<String>>, _>("statement_funds_sources")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                description: row
                    .try_get("statement_funds_description")
                    .unwrap_or_default(),
            });
        }
        let lead_is_minor = crate::routes::leads::is_minor_on(
            row.try_get::<Option<NaiveDate>, _>("lead_date_of_birth")
                .ok()
                .flatten(),
            crate::app_time::today(),
        );
        if lead_is_minor
            && state.declaration.as_ref().is_some_and(|declaration| {
                declaration.is_representative()
                    || declaration.payer_kind == PAYER_KIND_SELF
                    || (declaration.is_third_party() && !declaration.is_organisation())
            })
        {
            let owned_rep;
            let loaded = match preloaded_rep {
                Some(loaded) => Some(loaded),
                None => {
                    owned_rep = lead_representatives::load(&mut *conn, lead_id).await?;
                    owned_rep.as_ref()
                }
            };
            if let Some(loaded) = loaded {
                state.paying_parent = lead_representatives::payer_same_person(
                    &loaded.representation,
                    state.declaration.as_ref(),
                )
                .is_some();
                state.minor_self = loaded.representation.minor
                    && state
                        .declaration
                        .as_ref()
                        .is_some_and(|declaration| declaration.payer_kind == PAYER_KIND_SELF);
            }
        }
        state.funds_optional = match enhanced_required {
            Some(required) => !required,
            None => {
                !crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut *conn, lead_id)
                    .await?
                    .required
            }
        };
    }
    if let Some(order_id) = row.try_get::<Option<Uuid>, _>("order_id").ok().flatten() {
        state.order_id = Some(order_id);
        state.order_number = row.try_get("order_number").unwrap_or_default();
        state.order_signed_patient = row
            .try_get::<Option<bool>, _>("signed_patient")
            .ok()
            .flatten()
            .unwrap_or(false);
        state.order_signed_agency = row
            .try_get::<Option<bool>, _>("signed_agency")
            .ok()
            .flatten()
            .unwrap_or(false);
    }
    if let Some(document_id) = row
        .try_get::<Option<Uuid>, _>("cost_document_id")
        .ok()
        .flatten()
    {
        let names: Option<String> = row.try_get("payer_identity_version").unwrap_or_default();
        let terms_current = row
            .try_get::<Option<bool>, _>("cost_terms_current")
            .ok()
            .flatten()
            .unwrap_or(true);
        let names_payer =
            names.is_some() && names == state.identity_changed_at.map(identity_version);
        state.cost_assumption = CostAssumptionDocument {
            document_id: Some(document_id),
            signed_at: row.try_get("cost_signed_at").unwrap_or_default(),
            current: names_payer && terms_current,
            terms_only: names_payer && !terms_current,
        };
    }
    Ok(state)
}

pub(crate) async fn load_payer_readiness_with_context(
    conn: &mut PgConnection,
    lead_id: Uuid,
    config: &crate::risk::RiskConfig,
    assessment: Option<&crate::risk::store::Assessment>,
    enhanced_required: bool,
    preloaded_rep: Option<&lead_representatives::Loaded>,
) -> Result<PayerReadiness, sqlx::Error> {
    let state =
        load_payer_state_with_context(conn, lead_id, Some(enhanced_required), preloaded_rep)
            .await?;
    let mut readiness = state.readiness();
    if state.is_third_party() && !state.paying_parent {
        let required =
            payer_identification_required_with_context(conn, lead_id, config, assessment).await?;
        if required && !payer_identified(conn, lead_id).await? {
            readiness.reasons.push(PayerReason::PayerNotIdentified);
        }
    }
    let problems = payer_person_document_problems(conn, lead_id, &state).await?;
    if problems
        .iter()
        .any(|problem| *problem != "id_document_expired")
    {
        readiness
            .reasons
            .push(PayerReason::PayerDocumentDataMissing);
    }
    if problems.contains(&"id_document_expired") {
        readiness.reasons.push(PayerReason::PayerDocumentExpired);
    }
    Ok(readiness)
}

pub(crate) async fn payer_person_document_problems(
    conn: &mut PgConnection,
    lead_id: Uuid,
    state: &PayerState,
) -> Result<Vec<&'static str>, sqlx::Error> {
    let person = state
        .declaration
        .as_ref()
        .is_some_and(|declaration| declaration.is_third_party() && !declaration.is_organisation());
    if !person || state.paying_parent {
        return Ok(Vec::new());
    }
    let Some(row) = sqlx::query(
        r#"SELECT date_of_birth, id_document_type, id_document_number,
                  id_issuing_authority, id_issuing_country, id_issued_on, id_valid_until
           FROM lead_payer_statements
           WHERE lead_id = $1
             AND (submitted_at IS NOT NULL OR adopted_at IS NOT NULL)"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Vec::new());
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let (kind, number, authority, country) = (
        text("id_document_type"),
        text("id_document_number"),
        text("id_issuing_authority"),
        text("id_issuing_country"),
    );
    let document = crate::services::identity_document::Document {
        kind: kind.as_deref(),
        number: number.as_deref(),
        authority: authority.as_deref(),
        country: country.as_deref(),
        issued_on: row.try_get("id_issued_on")?,
        valid_until: row.try_get("id_valid_until")?,
        unreadable: false,
    };
    Ok(crate::services::identity_document::problems(
        &document,
        row.try_get("date_of_birth")?,
        crate::app_time::today(),
    ))
}

pub(crate) async fn payer_person_document_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let state = load_payer_state(conn, lead_id).await?;
    Ok(payer_person_document_problems(conn, lead_id, &state)
        .await?
        .into_iter()
        .map(|problem| format!("payer_{problem}"))
        .collect())
}

pub(super) const PAYER_PERSON_TRIGGERS: [&str; 4] = ["T6", "T14", "T15", "T16"];

pub(super) async fn payer_identification_required(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let assessment = crate::risk::store::load(conn, lead_id).await?;
    let payer_person = |key: &str, subject: &str| {
        subject == crate::risk::SUBJECT_PAYER && PAYER_PERSON_TRIGGERS.contains(&key)
    };
    match assessment {
        Some(assessment) if assessment.started() => Ok(assessment.level() >= 2
            || assessment
                .triggers
                .iter()
                .any(|trigger| payer_person(&trigger.key, &trigger.subject))),
        Some(assessment) if assessment.status == crate::risk::store::STATUS_GRANDFATHERED => {
            Ok(false)
        }
        _ => Ok(crate::risk::store::preview(conn, lead_id)
            .await?
            .is_some_and(|(fired, score, _)| {
                score.level >= 2
                    || fired
                        .iter()
                        .any(|trigger| payer_person(trigger.key, trigger.subject))
            })),
    }
}

async fn payer_identification_required_with_context(
    conn: &mut PgConnection,
    lead_id: Uuid,
    config: &crate::risk::RiskConfig,
    assessment: Option<&crate::risk::store::Assessment>,
) -> Result<bool, sqlx::Error> {
    let payer_person = |key: &str, subject: &str| {
        subject == crate::risk::SUBJECT_PAYER && PAYER_PERSON_TRIGGERS.contains(&key)
    };
    match assessment {
        Some(assessment) if assessment.started() => Ok(assessment.level() >= 2
            || assessment
                .triggers
                .iter()
                .any(|trigger| payer_person(&trigger.key, &trigger.subject))),
        Some(assessment) if assessment.status == crate::risk::store::STATUS_GRANDFATHERED => {
            Ok(false)
        }
        _ => Ok(
            crate::risk::store::preview_with_config(conn, lead_id, config)
                .await?
                .is_some_and(|(fired, score)| {
                    score.level >= 2
                        || fired
                            .iter()
                            .any(|trigger| payer_person(trigger.key, trigger.subject))
                }),
        ),
    }
}

pub(super) async fn payer_identified(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(load_payer_identification(conn, lead_id).await?.identified())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PayerIdentification {
    pub statement_sent: bool,
    pub self_disclosure_signed: bool,
    pub identity_document: bool,
    pub statement_by_staff: bool,
}

impl PayerIdentification {
    pub(crate) fn identified(self) -> bool {
        (self.statement_sent || self.self_disclosure_signed) && self.identity_document
    }
}

pub(crate) async fn load_payer_identification(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<PayerIdentification, sqlx::Error> {
    let (statement_sent, self_disclosure_signed, identity_document, statement_by_staff): (
        bool,
        bool,
        bool,
        bool,
    ) = sqlx::query_as(
            r#"SELECT
                  EXISTS (
                      SELECT 1 FROM lead_payer_statements s
                      WHERE s.lead_id = $1
                        AND (s.submitted_at IS NOT NULL OR s.adopted_at IS NOT NULL)
                  ),
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE (d.lead_id = $1
                             OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                        AND (d.art = 'payer_self_disclosure'
                             OR d.generated_template_id = 'payer_self_disclosure')
                        AND d.signed_at IS NOT NULL
                        AND d.status <> 'archived'
                        AND d.file_deleted_at IS NULL
                  ),
                  EXISTS (
                      SELECT 1 FROM documents d
                      WHERE d.lead_id = $1
                        AND d.art = 'payer_identity'
                        AND d.status <> 'archived'
                        AND d.file_deleted_at IS NULL
                  ),
                  EXISTS (
                      SELECT 1 FROM lead_payer_statements s
                      WHERE s.lead_id = $1 AND s.source = 'staff'
                        AND (s.submitted_at IS NOT NULL OR s.adopted_at IS NOT NULL)
                  )"#,
        )
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(PayerIdentification {
        statement_sent,
        self_disclosure_signed,
        identity_document,
        statement_by_staff,
    })
}

pub(super) async fn identification_status(
    conn: &mut PgConnection,
    lead_id: Uuid,
    state: &PayerState,
) -> Result<Value, sqlx::Error> {
    if !state.is_third_party() || state.paying_parent {
        return Ok(Value::Null);
    }
    let required = payer_identification_required(conn, lead_id).await?;
    let parts = load_payer_identification(conn, lead_id).await?;
    let papers_predate_payer = match state.person_changed_at {
        Some(changed_at) => payer_papers_predate(conn, lead_id, changed_at).await?,
        None => false,
    };
    Ok(json!({
        "required": required,
        "identified": parts.identified(),
        "statement_sent": parts.statement_sent,
        "self_disclosure_signed": parts.self_disclosure_signed,
        "identity_document": parts.identity_document,
        "statement_by_staff": parts.statement_by_staff,
        "payer_since": state.person_changed_at.or(state.created_at).map(|at| at.to_rfc3339()),
        "papers_predate_payer": papers_predate_payer,
    }))
}

pub(super) async fn payer_papers_predate(
    conn: &mut PgConnection,
    lead_id: Uuid,
    changed_at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(bool_or(newest < $2), false)
           FROM (
               SELECT d.art = 'payer_identity' AS identity,
                      max(COALESCE(d.signed_at, d.created_at)) AS newest
               FROM documents d
               WHERE d.status <> 'archived'
                 AND d.file_deleted_at IS NULL
                 AND ((d.art = 'payer_identity' AND d.lead_id = $1)
                      OR ((d.art = 'payer_self_disclosure'
                           OR d.generated_template_id = 'payer_self_disclosure')
                          AND d.signed_at IS NOT NULL
                          AND (d.lead_id = $1
                               OR d.order_id IN (SELECT o.id FROM orders o
                                                 WHERE o.source_lead_id = $1))))
               GROUP BY 1
           ) papers"#,
    )
    .bind(lead_id)
    .bind(changed_at)
    .fetch_one(conn)
    .await
}

pub(super) async fn record_payer_person_change(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: Option<&Declaration>,
    next: &Declaration,
) -> Result<(), sqlx::Error> {
    if previous.is_none_or(|previous| previous.same_payer(next)) {
        return Ok(());
    }
    sqlx::query(
        "UPDATE lead_payer_declarations SET payer_person_changed_at = clock_timestamp()
         WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(conn)
    .await?;
    Ok(())
}

pub(crate) fn gate_response(reasons: &[PayerReason]) -> Response {
    let message = reasons
        .iter()
        .map(|reason| reason.message())
        .collect::<Vec<_>>()
        .join("; ");
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "payer_gate_blocked",
            "message": format!(
                "GMED signs only after the client and the payer: {message}"
            ),
            "reasons": reasons.iter().map(|reason| reason.code()).collect::<Vec<_>>(),
        })),
    )
        .into_response()
}

pub(super) fn database_error(error: sqlx::Error, context: &'static str) -> Response {
    tracing::error!(%error, context, "lead payer declaration");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error": "Internal Server Error", "message": "Failed to check the payer declaration"})),
    )
        .into_response()
}

pub(crate) async fn open_lead_of_order(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT l.id FROM orders o
           JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1 AND l.converted_patient_id IS NULL"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await
}

pub(crate) async fn check_order_agency_signature(
    db: &gmed_db::DbPool,
    order_id: Uuid,
    signed_patient: Option<bool>,
) -> Result<(), Response> {
    let mut conn = db
        .acquire()
        .await
        .map_err(|error| database_error(error, "acquire order gate"))?;
    let current: Option<(bool, bool)> =
        sqlx::query_as("SELECT signed_patient, signed_agency FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| database_error(error, "load order signatures"))?;
    let Some((current_patient, current_agency)) = current else {
        return Ok(());
    };
    if current_agency {
        return Ok(());
    }
    let Some(lead_id) = open_lead_of_order(&mut conn, order_id)
        .await
        .map_err(|error| database_error(error, "load order lead"))?
    else {
        return Ok(());
    };
    let state = load_payer_state(&mut conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load order payer state"))?;
    let reasons = state.agency_gate(signed_patient.unwrap_or(current_patient));
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(gate_response(&reasons))
    }
}

pub(crate) async fn check_contract_agency_signature(
    conn: &mut PgConnection,
    contract_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Result<(), Response> {
    let lead_id = match (lead_id, contract_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(contract_id)) => {
            sqlx::query_scalar("SELECT lead_id FROM framework_contracts WHERE id = $1")
                .bind(contract_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|error| database_error(error, "load contract lead"))?
                .flatten()
        }
        (None, None) => None,
    };
    let patient_id: Option<Uuid> = if let Some(contract_id) = contract_id {
        sqlx::query_scalar("SELECT patient_id FROM framework_contracts WHERE id=$1")
            .bind(contract_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| database_error(error, "load contracting representative patient"))?
            .flatten()
    } else {
        None
    };
    let missing = crate::routes::lead_representatives::contract_subject_details_missing(
        conn, lead_id, patient_id, None,
    )
    .await
    .map_err(|error| database_error(error, "validate contracting representatives"))?;
    if !missing.is_empty() {
        return Err(crate::routes::lead_representatives::contract_details_incomplete(&missing));
    }
    let Some(lead_id) = lead_id else {
        return Ok(());
    };
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM leads WHERE id = $1 AND converted_patient_id IS NULL)",
    )
    .bind(lead_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| database_error(error, "load contract lead state"))?;
    if !open {
        return Ok(());
    }
    let client_signed: bool = sqlx::query_scalar(
        r#"SELECT COALESCE((
               SELECT o.signed_patient FROM orders o
               WHERE o.source_lead_id = $1
               ORDER BY (o.contract_id IS NOT DISTINCT FROM $2) DESC, o.created_at DESC, o.id DESC
               LIMIT 1
           ), false)"#,
    )
    .bind(lead_id)
    .bind(contract_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| database_error(error, "load contract order signature"))?;
    let state = load_payer_state(conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load contract payer state"))?;
    let reasons = state.agency_gate(client_signed);
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(gate_response(&reasons))
    }
}

pub(crate) struct SigningDocument {
    pub template: Option<String>,
    pub art: String,
    pub lead_id: Option<Uuid>,
    pub order_id: Option<Uuid>,
}

pub(crate) async fn check_signature_request(
    db: &gmed_db::DbPool,
    documents: &[SigningDocument],
    signer_roles: &[&str],
) -> Result<(), Response> {
    if !signer_roles.contains(&"agency") {
        return Ok(());
    }
    let countersigned: Vec<&SigningDocument> = documents
        .iter()
        .filter(|document| {
            matches!(
                document.template.as_deref(),
                Some("framework_contract" | "single_order")
            ) || matches!(document.art.as_str(), "framework_contract" | "single_order")
        })
        .collect();
    if countersigned.is_empty() {
        return Ok(());
    }
    let lead_ids: Vec<Uuid> = countersigned.iter().filter_map(|d| d.lead_id).collect();
    let order_ids: Vec<Uuid> = countersigned.iter().filter_map(|d| d.order_id).collect();
    let mut conn = db
        .acquire()
        .await
        .map_err(|error| database_error(error, "acquire signature gate"))?;
    let leads: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT l.id FROM leads l
           WHERE l.converted_patient_id IS NULL
             AND (l.id = ANY($1)
                  OR l.id IN (SELECT o.source_lead_id FROM orders o WHERE o.id = ANY($2)))"#,
    )
    .bind(&lead_ids)
    .bind(&order_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| database_error(error, "load signature leads"))?;
    for lead_id in leads {
        let state = load_payer_state(&mut conn, lead_id)
            .await
            .map_err(|error| database_error(error, "load signature payer state"))?;
        let reasons = state.agency_gate(true);
        if !reasons.is_empty() {
            return Err(gate_response(&reasons));
        }
    }
    Ok(())
}

pub(crate) struct CostAssumptionPayer {
    pub name: String,
    pub date_of_birth: Option<NaiveDate>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub identity_version: String,
}

pub(crate) fn payer_is_representative() -> Response {
    error(
        StatusCode::UNPROCESSABLE_ENTITY,
        "payer_is_representative",
        "A parent or legal representative of the minor pays as the contracting party; \
         no cost assumption declaration is made",
    )
}

pub(crate) async fn representative_pays(
    conn: &mut PgConnection,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let lead_id = match (lead_id, order_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(order_id)) => open_lead_of_order(conn, order_id).await?,
        (None, None) => None,
    };
    let Some(lead_id) = lead_id else {
        return Ok(false);
    };
    let state = load_payer_state(conn, lead_id).await?;
    Ok(state.paying_parent
        || state
            .declaration
            .as_ref()
            .is_some_and(Declaration::is_representative))
}

pub(crate) async fn cost_assumption_payer(
    db: &gmed_db::DbPool,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
) -> Result<Option<CostAssumptionPayer>, Response> {
    let mut conn = db
        .acquire()
        .await
        .map_err(|error| database_error(error, "acquire cost assumption payer"))?;
    let lead_id = match (lead_id, order_id) {
        (Some(lead_id), _) => Some(lead_id),
        (None, Some(order_id)) => open_lead_of_order(&mut conn, order_id)
            .await
            .map_err(|error| database_error(error, "load cost assumption lead"))?,
        (None, None) => None,
    };
    let Some(lead_id) = lead_id else {
        return Ok(None);
    };
    let state = load_payer_state(&mut conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load cost assumption payer"))?;
    if state.paying_parent
        || state
            .declaration
            .as_ref()
            .is_some_and(Declaration::is_representative)
    {
        return Err(payer_is_representative());
    }
    let third_party = state
        .declaration
        .as_ref()
        .filter(|declaration| declaration.is_third_party());
    let (Some(declaration), Some(changed_at)) = (third_party, state.identity_changed_at) else {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "payer_declaration_not_third_party",
                "message": "The payer declaration names no third-party payer",
            })),
        )
            .into_response());
    };
    let legal_form = payer_legal_form(&mut conn, lead_id)
        .await
        .map_err(|error| database_error(error, "load the payer's legal form"))?;
    Ok(Some(CostAssumptionPayer {
        name: declaration
            .payer_full_name(legal_form.as_deref())
            .unwrap_or_default(),
        date_of_birth: declaration.date_of_birth,
        address_supplement: declaration.address_supplement.clone(),
        street: declaration.street.clone(),
        zip: declaration.zip.clone(),
        city: declaration.city.clone(),
        country: declaration.country.clone(),
        email: declaration.email.clone(),
        phone: declaration.phone.clone(),
        identity_version: identity_version(changed_at),
    }))
}

pub(crate) async fn carry_over_to_patient(
    tx: &mut PgConnection,
    lead_id: Uuid,
    patient_id: Uuid,
    converted: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE patients p
           SET citizenships = target.citizenships,
               nationality = COALESCE(target.citizenships[1], p.nationality),
               updated_at = now()
           FROM (
               SELECT CASE
                          WHEN patient.source_lead_id = lead.id THEN lead.citizenships
                          ELSE ARRAY(
                              SELECT code FROM (
                                  SELECT code, min(position) AS position FROM (
                                      SELECT c.code, c.ord AS position
                                      FROM unnest(patient.citizenships) WITH ORDINALITY AS c(code, ord)
                                      UNION ALL
                                      SELECT c.code, 100 + c.ord
                                      FROM unnest(lead.citizenships) WITH ORDINALITY AS c(code, ord)
                                  ) codes GROUP BY code
                              ) ordered ORDER BY position
                          )
                      END AS citizenships
               FROM patients patient, leads lead
               WHERE patient.id = $2 AND lead.id = $1
                 AND cardinality(lead.citizenships) > 0
           ) target
           WHERE p.id = $2
             AND p.citizenships IS DISTINCT FROM target.citizenships"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut *tx)
    .await?;
    if !converted {
        return Ok(());
    }
    let declaration = load_declaration(&mut *tx, lead_id).await?;
    let invoice_to = declaration
        .as_ref()
        .and_then(|declaration| declaration.invoice_to.clone());
    let representative_name = match declaration {
        Some(declaration) if declaration.is_representative() => {
            let representation = lead_representatives::load(&mut *tx, lead_id)
                .await?
                .unwrap_or_default()
                .representation;
            declaration
                .with_representative(&representation)
                .payer_name()
        }
        _ => None,
    };
    sqlx::query(
        r#"WITH linked AS (
               UPDATE lead_payer_declarations
               SET patient_id = $2, updated_at = now()
               WHERE lead_id = $1
               RETURNING payer_kind, acts_on_own_account, source_of_funds,
                         COALESCE(
                             NULLIF(btrim(organisation_name), ''),
                             NULLIF(btrim(concat_ws(' ', first_name, last_name)), '')
                         ) AS payer_name
           )
           UPDATE patients p
           SET legal_status = jsonb_set(
                   COALESCE(p.legal_status, '{}'::jsonb),
                   '{payer_declaration}',
                   jsonb_build_object(
                       'lead_id', $1,
                       'payer_kind', linked.payer_kind,
                       'acts_on_own_account', linked.acts_on_own_account,
                       'source_of_funds', linked.source_of_funds,
                       'payer_name', COALESCE(linked.payer_name, $3),
                       'invoice_to', $4::text,
                       'cost_assumption_document_id', (
                           SELECT d.id FROM documents d
                           WHERE d.generated_template_id = 'cost_coverage_declaration'
                             AND d.signed_at IS NOT NULL
                             AND d.file_deleted_at IS NULL
                             AND (d.lead_id = $1
                                  OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                           ORDER BY d.signed_at DESC LIMIT 1)
                   ),
                   true),
               updated_at = now()
           FROM linked
           WHERE p.id = $2"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(representative_name)
    .bind(invoice_to)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

pub(crate) async fn set_lead_citizenships(
    tx: &mut PgConnection,
    lead_id: Uuid,
    citizenships: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    let previous: Vec<String> =
        sqlx::query_scalar("SELECT citizenships FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *tx)
            .await?
            .unwrap_or_default();
    sqlx::query(
        r#"UPDATE leads
           SET citizenships = $2,
               wizard_state = COALESCE(wizard_state, '{}'::jsonb) - 'registration_country',
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .bind(citizenships)
    .execute(&mut *tx)
    .await?;
    Ok(previous)
}
