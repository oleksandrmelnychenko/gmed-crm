use super::*;

#[derive(Clone, Debug, Default)]
pub struct BlockAnswers {
    pub representatives: Vec<RepresentativeQuestions>,
    pub minor_representation: bool,
    pub document_stage: bool,
    pub payer: Option<Declaration>,
    pub via_third_party_kind: Option<String>,
    pub occupation: Option<String>,
    pub sector: Option<String>,
    pub payment_background: Option<String>,
    pub relationship_since: Option<String>,
    pub residence_since: Option<String>,
    pub stay_reason: Option<String>,
    pub stay_reason_details: Option<String>,
    pub pep_related: bool,
    pub pep_office: Option<String>,
    pub pep_country: Option<String>,
    pub pep_period: Option<String>,
    pub pep_relationship: Option<String>,
    pub pep_wealth_origin: Option<String>,
    pub sanctions_link_name: Option<String>,
    pub sanctions_link_kind: Option<String>,
    pub sanctions_link_since_extent: Option<String>,
    pub birth_place: Option<String>,
    pub birth_country: Option<String>,
    pub pep_self_answer: Option<bool>,
    pub pep_related_answer: Option<bool>,
    pub sanctions_links_answer: Option<bool>,
    pub funds_proof_uploaded: bool,
    pub relationship_proof_uploaded: bool,
    pub identity_issue: bool,
    pub identity_uploaded_since_entry: bool,
    pub identity_entered_at: Option<DateTime<Utc>>,
    pub representation_missing: Vec<String>,
    pub route_by: Option<PaymentRouteBy>,
    pub paying_parent: bool,
    pub paying_parent_funds_missing: (bool, bool),
    pub statement_submitted: bool,
    pub route_entered_by_staff: bool,
    pub statement_legal_form: Option<String>,
    pub statement_payment_reason: Option<String>,
    pub minor: bool,
    pub follow_up_unsent: bool,
}

pub const FOLLOW_UP_SUBMIT: &str = "follow_up_submit";

#[derive(Clone, Debug, Serialize)]
pub struct RepresentativeQuestions {
    pub id: Uuid,
    pub name: String,
    pub fields: Value,
    pub country_questions: bool,
    pub missing: Vec<String>,
}

pub(super) fn representative_ids(
    inputs: &Inputs,
    config: &RiskConfig,
    stored: &[Uuid],
) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = inputs
        .representatives
        .iter()
        .filter(|person| {
            stored.contains(&person.id)
                || person.country_questions(config)
                || person.fields["pep_self"] == true
                || person.fields["pep_related"] == true
                || person.fields["sanctions_links"] == true
        })
        .map(|person| person.id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

pub(super) fn representative_questions(
    inputs: &Inputs,
    required: &[Uuid],
) -> Vec<RepresentativeQuestions> {
    inputs
        .representatives
        .iter()
        .map(|person| {
            let country_questions = required.contains(&person.id);
            RepresentativeQuestions {
                id: person.id,
                name: person.name.clone(),
                fields: person.fields.clone(),
                country_questions,
                missing: if country_questions {
                    lead_representatives::country_question_missing(&person.fields)
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

fn blank(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|value| value.trim().is_empty())
}

pub async fn load_block_answers(
    conn: &mut PgConnection,
    lead_id: Uuid,
    inputs: &Inputs,
    caller: Option<Uuid>,
) -> Result<BlockAnswers, sqlx::Error> {
    let payer = lead_payer::load_declaration(conn, lead_id).await?;
    let representation = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    let paying_parent =
        lead_representatives::payer_same_person(&representation.representation, payer.as_ref())
            .is_some();
    let route_by = crate::routes::lead_portal_intake::payment_route_by(
        payer.as_ref(),
        &representation.representation,
        caller,
    );
    let today = inputs.today.unwrap_or_else(crate::app_time::today);
    let config = load_config(conn).await?;
    let stored = load(conn, lead_id).await?;
    let submitted: bool =
        sqlx::query_scalar("SELECT portal_submitted_at IS NOT NULL FROM leads WHERE id=$1")
            .bind(lead_id)
            .fetch_one(&mut *conn)
            .await?;
    let stored_ids = stored
        .as_ref()
        .filter(|assessment| submitted && assessment.started())
        .map(|assessment| assessment.representative_country_ids.as_slice())
        .unwrap_or(&[]);
    let follow_up_unsent = submitted
        && stored.as_ref().is_some_and(|assessment| {
            assessment.started() && assessment.follow_up_answered_at.is_none()
        });
    let representatives =
        representative_questions(inputs, &representative_ids(inputs, &config, stored_ids));
    let representation_missing: Vec<String> = (if representation.representation.minor {
        lead_representatives::missing_for_contract(&representation, today)
    } else {
        lead_representatives::missing_for_submit(&representation, today)
    })
    .into_iter()
    .filter(|key| {
        representation.representation.minor
            || crate::risk::cabinet::is_adult_representative_key(key)
    })
    .filter(|key| !crate::risk::cabinet::is_id_data_key(key))
    .collect();
    let row = sqlx::query(
        r#"SELECT g.occupation, g.sector, g.payment_background, g.relationship_since,
                  g.residence_since, g.stay_reason, g.stay_reason_details, g.pep_related,
                  g.pep_office, g.pep_country, g.pep_period, g.pep_relationship,
                  g.pep_wealth_origin, g.sanctions_link_name, g.sanctions_link_kind,
                  g.sanctions_link_since_extent, g.id_data_entered_at, g.birth_place,
                  g.birth_country, g.pep_self, g.sanctions_links,
                  d.via_third_party_kind,
                  (d.payment_route_entered_by = 'staff') AS route_entered_by_staff,
                  s.submitted_at AS statement_submitted_at,
                  COALESCE(NULLIF(btrim(s.legal_form), ''),
                           NULLIF(btrim(d.organisation_legal_form), '')) AS statement_legal_form,
                  COALESCE(NULLIF(btrim(s.payment_reason), ''),
                           NULLIF(btrim(g.payment_background), '')) AS statement_payment_reason,
                  EXISTS (
                      SELECT 1 FROM lead_portal_uploads u
                      JOIN documents doc ON doc.id = u.document_id
                      WHERE u.lead_id = l.id AND u.kind = 'self_funds_proof'
                        AND u.withdrawn_at IS NULL AND doc.file_deleted_at IS NULL
                  ) AS funds_proof_uploaded,
                  EXISTS (
                      SELECT 1 FROM lead_portal_uploads u
                      JOIN documents doc ON doc.id = u.document_id
                      WHERE u.lead_id = l.id AND u.kind = 'relationship_proof'
                        AND u.withdrawn_at IS NULL AND doc.file_deleted_at IS NULL
                  ) AS relationship_proof_uploaded,
                  (
                      SELECT max(u.created_at) FROM lead_portal_uploads u
                      JOIN documents doc ON doc.id = u.document_id
                      WHERE u.lead_id = l.id AND u.kind = 'identity'
                        AND u.withdrawn_at IS NULL AND doc.file_deleted_at IS NULL
                  ) AS identity_uploaded_at
           FROM leads l
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
           LEFT JOIN lead_payer_declarations d ON d.lead_id = l.id
           LEFT JOIN lead_payer_statements s ON s.lead_id = l.id
           WHERE l.id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(BlockAnswers::default());
    };
    let paying_parent_funds_missing = if paying_parent {
        let statement = crate::routes::lead_funds::load_statement_funds(conn, lead_id).await?;
        crate::routes::lead_funds::lead_funds(payer.as_ref(), statement.as_ref())
            .payer
            .map(|funds| funds.missing_parts())
            .unwrap_or_default()
    } else {
        (false, false)
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let identity_uploaded_at: Option<DateTime<Utc>> =
        row.try_get("identity_uploaded_at").ok().flatten();
    let entered_at: Option<DateTime<Utc>> = row.try_get("id_data_entered_at").ok().flatten();
    Ok(BlockAnswers {
        representatives,
        minor_representation: representation.representation.minor,
        document_stage: representation.document_stage,
        payer,
        via_third_party_kind: text("via_third_party_kind"),
        occupation: text("occupation"),
        sector: text("sector"),
        payment_background: text("payment_background"),
        relationship_since: text("relationship_since"),
        residence_since: text("residence_since"),
        stay_reason: text("stay_reason"),
        stay_reason_details: text("stay_reason_details"),
        pep_related: row
            .try_get::<Option<bool>, _>("pep_related")
            .ok()
            .flatten()
            .unwrap_or(false),
        pep_office: text("pep_office"),
        pep_country: text("pep_country"),
        pep_period: text("pep_period"),
        pep_relationship: text("pep_relationship"),
        pep_wealth_origin: text("pep_wealth_origin"),
        birth_place: text("birth_place"),
        birth_country: text("birth_country"),
        pep_self_answer: row.try_get::<Option<bool>, _>("pep_self").ok().flatten(),
        pep_related_answer: row.try_get::<Option<bool>, _>("pep_related").ok().flatten(),
        sanctions_links_answer: row
            .try_get::<Option<bool>, _>("sanctions_links")
            .ok()
            .flatten(),
        sanctions_link_name: text("sanctions_link_name"),
        sanctions_link_kind: text("sanctions_link_kind"),
        sanctions_link_since_extent: text("sanctions_link_since_extent"),
        funds_proof_uploaded: row.try_get("funds_proof_uploaded").unwrap_or(false),
        relationship_proof_uploaded: row.try_get("relationship_proof_uploaded").unwrap_or(false),
        identity_issue: inputs.identity_issue(),
        identity_uploaded_since_entry: match (identity_uploaded_at, entered_at) {
            (Some(uploaded), Some(entered)) => uploaded > entered,
            (Some(_), None) => true,
            _ => false,
        },
        identity_entered_at: entered_at,
        representation_missing,
        route_by: Some(route_by),
        paying_parent,
        paying_parent_funds_missing,
        statement_submitted: row
            .try_get::<Option<DateTime<Utc>>, _>("statement_submitted_at")
            .ok()
            .flatten()
            .is_some(),
        route_entered_by_staff: row
            .try_get::<Option<bool>, _>("route_entered_by_staff")
            .ok()
            .flatten()
            .unwrap_or(false),
        statement_legal_form: text("statement_legal_form"),
        statement_payment_reason: text("statement_payment_reason"),
        minor: inputs.minor,
        follow_up_unsent,
    })
}

const PAYMENT_ROUTE_KEYS: [&str; 7] = [
    "payment_method",
    "payment_method_details",
    "account_country",
    "account_holder",
    "bank_name",
    "via_third_party",
    "via_third_party_details",
];

pub(super) fn block_missing(block: &str, answers: &BlockAnswers) -> (&'static str, Vec<String>) {
    if block == "R" {
        return (
            PARTY_CABINET,
            answers
                .representatives
                .iter()
                .filter(|person| person.country_questions)
                .flat_map(|person| {
                    person
                        .missing
                        .iter()
                        .map(move |field| format!("representative:{}:{field}", person.id))
                })
                .collect(),
        );
    }
    let payer = answers.payer.as_ref();
    let third_party = payer.is_some_and(Declaration::is_third_party);
    let paying_parent = answers.paying_parent;
    let mut missing: Vec<&str> = Vec::new();
    let link_submit = |missing: &mut Vec<&str>| {
        if !answers.statement_submitted {
            missing.push("payer_link_submit");
        }
    };
    let party = match block {
        "A" => {
            let self_payer =
                payer.is_some_and(|payer| payer.payer_kind == lead_payer::PAYER_KIND_SELF);
            if self_payer {
                let (source_missing, description_missing) =
                    crate::routes::lead_funds::lead_funds(payer, None)
                        .patient
                        .missing_parts();
                if source_missing {
                    missing.push("funds_source");
                }
                if description_missing {
                    missing.push("funds_description");
                }
            }
            if paying_parent {
                let (source_missing, description_missing) = answers.paying_parent_funds_missing;
                if source_missing {
                    missing.push(PAYER_FUNDS_KEYS[0]);
                }
                if description_missing {
                    missing.push(PAYER_FUNDS_KEYS[1]);
                }
            }
            if !paying_parent && !answers.minor && blank(&answers.occupation) {
                missing.push("occupation");
            }
            if !answers.minor && blank(&answers.sector) {
                missing.push("sector");
            }
            if self_payer && !answers.funds_proof_uploaded {
                missing.push("funds_proof_upload");
            }
            PARTY_CABINET
        }
        "B" => {
            if third_party {
                if !paying_parent && blank(&answers.payment_background) {
                    missing.push("payment_background");
                }
                if blank(&answers.relationship_since) {
                    missing.push("relationship_since");
                }
                if !answers.relationship_proof_uploaded {
                    missing.push("relationship_proof_upload");
                }
            }
            PARTY_CABINET
        }
        "C" => {
            let route_by = answers.route_by.unwrap_or(PaymentRouteBy::Patient);
            if route_by.asks() {
                for key in lead_payer::portal_missing_billing(payer, route_by) {
                    if PAYMENT_ROUTE_KEYS.contains(&key) {
                        missing.push(key);
                    }
                }
                if payer.is_some_and(|payer| payer.via_third_party == Some(true))
                    && answers.via_third_party_kind.is_none()
                {
                    missing.push("via_third_party_kind");
                }
                PARTY_CABINET
            } else if answers.route_entered_by_staff {
                for key in lead_payer::portal_missing_billing(payer, PaymentRouteBy::Patient) {
                    if PAYMENT_ROUTE_KEYS.contains(&key) {
                        missing.push(key);
                    }
                }
                PARTY_PAYER_LINK
            } else {
                link_submit(&mut missing);
                PARTY_PAYER_LINK
            }
        }
        "D" => {
            link_submit(&mut missing);
            PARTY_PAYER_LINK
        }
        "E" => {
            if blank(&answers.statement_legal_form) {
                missing.push("legal_form");
            }
            if blank(&answers.statement_payment_reason) {
                missing.push("payment_reason");
            }
            link_submit(&mut missing);
            PARTY_PAYER_LINK
        }
        "F" => {
            if blank(&answers.residence_since) {
                missing.push("residence_since");
            }
            match answers.stay_reason.as_deref() {
                None => missing.push("stay_reason"),
                Some("other") if blank(&answers.stay_reason_details) => {
                    missing.push("stay_reason_details");
                }
                Some(_) => {}
            }
            PARTY_CABINET
        }
        "G" => {
            return (PARTY_CABINET, answers.representation_missing.clone());
        }
        "H" => {
            if answers.pep_self_answer != Some(true) && answers.pep_related_answer != Some(true) {
                return (PARTY_CABINET, Vec::new());
            }
            for (key, value) in [
                ("pep_office", &answers.pep_office),
                ("pep_country", &answers.pep_country),
                ("pep_period", &answers.pep_period),
                ("pep_wealth_origin", &answers.pep_wealth_origin),
            ] {
                if blank(value) {
                    missing.push(key);
                }
            }
            if answers.pep_related && blank(&answers.pep_relationship) {
                missing.push("pep_relationship");
            }
            PARTY_CABINET
        }
        "I" => {
            if answers.identity_issue && !answers.identity_uploaded_since_entry {
                missing.push("id_document_upload");
            }
            PARTY_CABINET
        }
        "J" => {
            if answers.sanctions_links_answer != Some(true) {
                return (PARTY_CABINET, Vec::new());
            }
            for (key, value) in [
                ("sanctions_link_name", &answers.sanctions_link_name),
                ("sanctions_link_kind", &answers.sanctions_link_kind),
                (
                    "sanctions_link_since_extent",
                    &answers.sanctions_link_since_extent,
                ),
            ] {
                if blank(value) {
                    missing.push(key);
                }
            }
            PARTY_CABINET
        }
        "L" => {
            for (key, answer) in [
                ("pep_self", answers.pep_self_answer),
                ("pep_related", answers.pep_related_answer),
                ("sanctions_links", answers.sanctions_links_answer),
            ] {
                if answer.is_none() && !(answers.minor && key == "pep_self") {
                    missing.push(key);
                }
            }
            if !answers.minor {
                missing.extend(lead_payer::portal_missing_own_account(
                    answers.payer.as_ref(),
                ));
            }
            PARTY_CABINET
        }
        "K" => {
            if blank(&answers.birth_place) {
                missing.push("birth_place");
            }
            if blank(&answers.birth_country) {
                missing.push("birth_country");
            }
            PARTY_CABINET
        }
        _ => PARTY_CABINET,
    };
    (party, missing.into_iter().map(str::to_string).collect())
}

pub(super) fn requests_cabinet_answer(blocks: &[String], answers: &BlockAnswers) -> bool {
    blocks
        .iter()
        .any(|block| block_missing(block, answers).0 == PARTY_CABINET)
}

pub async fn follow_up_requested_at(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    let cabinet: Vec<String> = crate::risk::cabinet::CABINET_BLOCKS
        .iter()
        .map(|block| block.to_string())
        .collect();
    sqlx::query_scalar(
        r#"SELECT max(decided_at) FROM lead_risk_decisions
           WHERE lead_id = $1 AND decision = 'request_more' AND blocks && $2::text[]"#,
    )
    .bind(lead_id)
    .bind(&cabinet)
    .fetch_one(&mut *conn)
    .await
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BlockState {
    pub open: bool,
    pub party: &'static str,
    pub answered: bool,
    pub missing: Vec<String>,
}

const FUNDS_KEYS: [&str; 5] = [
    "funds_source",
    "funds_description",
    "funds_proof_upload",
    PAYER_FUNDS_KEYS[0],
    PAYER_FUNDS_KEYS[1],
];

pub const PAYER_FUNDS_KEYS: [&str; 2] = ["payer_funds_source", "payer_funds_description"];

pub fn funds_asked(level: i16, requested: &[String]) -> bool {
    requested.iter().any(|block| block == "A") || level >= 2
}

pub fn block_states(
    triggers: &[Sticky],
    level: i16,
    requested: &[String],
    config: &RiskConfig,
    answers: &BlockAnswers,
) -> BTreeMap<&'static str, BlockState> {
    let funds = funds_asked(level, requested);
    let automatic = if level >= 2 && config.level_2_blocks_automatic {
        blocks_of(triggers)
    } else {
        Vec::new()
    };
    let sticky = |key: &str| triggers.iter().any(|trigger| trigger.key == key);
    let patient_country = triggers
        .iter()
        .any(|trigger| crate::risk::patient_country_follow_up(&trigger.key, &trigger.subject));
    let mut states = BTreeMap::new();
    for block in BLOCKS {
        let (party, mut missing) = block_missing(block, answers);
        if block == "A" && !funds {
            missing.retain(|key| !FUNDS_KEYS.contains(&key.as_str()));
        }
        let requested = requested.iter().any(|known| known == block);
        if requested && party == PARTY_CABINET && answers.follow_up_unsent {
            missing.push(FOLLOW_UP_SUBMIT.to_string());
        }
        let open = match block {
            "G" => {
                requested
                    || (!missing.is_empty()
                        && if answers.minor_representation {
                            answers.document_stage
                        } else {
                            sticky("T13")
                        })
            }
            "I" => requested || (sticky("T12") && !missing.is_empty()),
            "H" => {
                requested
                    || triggers.iter().any(|trigger| {
                        trigger.key == "T14" && trigger.subject == crate::risk::SUBJECT_PATIENT
                    })
            }
            "J" => {
                requested
                    || triggers.iter().any(|trigger| {
                        trigger.key == "T15" && trigger.subject == crate::risk::SUBJECT_PATIENT
                    })
            }
            "A" | "K" | "L" => requested || level >= 2,
            "F" => requested || automatic.contains(&block) || patient_country,
            "R" => {
                requested
                    || triggers
                        .iter()
                        .any(|trigger| trigger.subject == crate::risk::SUBJECT_REPRESENTATIVE)
                    || answers
                        .representatives
                        .iter()
                        .any(|person| person.country_questions)
            }
            _ => requested || automatic.contains(&block),
        };
        states.insert(
            block,
            BlockState {
                open,
                party,
                answered: missing.is_empty(),
                missing,
            },
        );
    }
    states
}

pub async fn block_open(
    conn: &mut PgConnection,
    lead_id: Uuid,
    block: &str,
) -> Result<bool, sqlx::Error> {
    let Some(assessment) = load(conn, lead_id).await?.filter(|assessment| {
        assessment.started()
            && !matches!(
                assessment.status.as_str(),
                STATUS_RELEASED | STATUS_REJECTED
            )
    }) else {
        return Ok(false);
    };
    let config = load_config(conn).await?;
    let states = block_states(
        &assessment.triggers,
        assessment.level(),
        &assessment.requested_blocks,
        &config,
        &BlockAnswers::default(),
    );
    Ok(states.get(block).is_some_and(|state| state.open))
}

pub(super) fn computed_status(
    level: i16,
    states: &BTreeMap<&'static str, BlockState>,
) -> &'static str {
    if states
        .values()
        .any(|state| state.open && !state.missing.is_empty())
    {
        STATUS_AWAITING
    } else if level <= 1 {
        STATUS_CLEAR
    } else {
        STATUS_REVIEW
    }
}
