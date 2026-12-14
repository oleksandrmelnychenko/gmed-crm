use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::Inputs;
use crate::routes::lead_enhanced_check;

pub(crate) fn risk_identity_material(contact: &serde_json::Value) -> serde_json::Value {
    const CONTACT: [&str; 5] = [
        "name",
        "relation",
        "birth_date",
        "date_of_birth",
        "related_patient_id",
    ];
    serde_json::Value::Object(
        CONTACT
            .iter()
            .filter_map(|key| {
                contact
                    .get(*key)
                    .filter(|value| !value.is_null())
                    .map(|value| ((*key).to_string(), value.clone()))
            })
            .collect(),
    )
}

const ORDER_PAYER_SQL: &str = r#"COALESCE(
    'patient:' || o.payer_patient_id::text,
    'relation:' || o.payer_patient_relation_id::text,
    'email:' || lower(NULLIF(btrim(o.payer_contact_email), '')),
    'name:' || lower(NULLIF(btrim(o.payer_contact_name), ''))
)"#;

macro_rules! guardian_pays_sql {
    ($param:literal) => {
        concat!(
            "(h.subject_kind = 'lead_guardian' AND lower(h.subject_ref) = ANY(",
            $param,
            "::uuid[]::text[]))"
        )
    };
}
pub(crate) use guardian_pays_sql;

macro_rules! guardian_receives_sql {
    ($param:literal) => {
        concat!(
            "(h.subject_kind = 'lead_guardian' AND lower(h.subject_ref) = ANY(",
            $param,
            "::uuid[]::text[]))"
        )
    };
}
pub(crate) use guardian_receives_sql;

const PAYER_SIDE_HIT_SQL: &str = concat!(
    "(h.subject_kind IN ('lead_payer', 'lead_recipient', 'payer_contact') \
     OR (h.subject_kind = 'lead_bank' AND h.subject_ref = 'payer-bank') OR ",
    guardian_pays_sql!("$2"),
    " OR ",
    guardian_receives_sql!("$3"),
    ")"
);

const GUARDIAN_PAYS_SQL: &str = guardian_pays_sql!("$2");
const GUARDIAN_RECEIVES_SQL: &str = guardian_receives_sql!("$3");

pub(crate) const MINOR_GUARDIAN_SQL: &str = "(h.subject_kind = 'lead_guardian' \
     AND COALESCE(h.subject_snapshot->>'relation', '') \
         NOT IN ('authorised_representative', 'legal_guardian'))";

pub async fn load(conn: &mut PgConnection, lead_id: Uuid) -> Result<Option<Inputs>, sqlx::Error> {
    load_inner(conn, lead_id, false, None).await
}

pub async fn load_with_config(
    conn: &mut PgConnection,
    lead_id: Uuid,
    config: &super::RiskConfig,
) -> Result<Option<Inputs>, sqlx::Error> {
    load_inner(conn, lead_id, false, Some(config)).await
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncountedParent {
    pub id: Uuid,
    pub name: String,
    pub citizenships: Vec<String>,
    pub residences: Vec<String>,
}

pub async fn uncounted_parents(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<UncountedParent>, sqlx::Error> {
    let Some(roles) = crate::routes::lead_parent_billing_role::current_roles(conn, lead_id).await?
    else {
        return Ok(Vec::new());
    };
    let active = crate::routes::lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    let canonical = crate::services::lead_guardian_identity::load(conn, lead_id).await?;
    Ok(active
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some() && !roles.holds_a_role(person.id))
        .map(|person| {
            let identity = canonical
                .iter()
                .find(|identity| identity.contact_id == Some(person.id));
            UncountedParent {
                id: person.id,
                name: person.name(),
                citizenships: identity
                    .map(|identity| identity.citizenships.clone())
                    .unwrap_or_else(|| person.extras.citizenships.clone()),
                residences: identity
                    .map(|identity| identity.residences.clone())
                    .unwrap_or_else(|| person.extras.country.clone().into_iter().collect()),
            }
        })
        .collect())
}

pub async fn load_with_payer_draft(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Inputs>, sqlx::Error> {
    load_inner(conn, lead_id, true, None).await
}

async fn load_inner(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer_draft: bool,
    preloaded_config: Option<&super::RiskConfig>,
) -> Result<Option<Inputs>, sqlx::Error> {
    let Some(active) = crate::routes::lead_representatives::load(conn, lead_id).await? else {
        return Ok(None);
    };
    let mut cached_declaration: Option<Option<crate::routes::lead_payer::Declaration>> = None;
    let roles = if active.representation.minor {
        let recipient = crate::routes::lead_invoice_recipient::load(conn, lead_id).await?;
        let declaration = crate::routes::lead_payer::load_declaration(conn, lead_id).await?;
        let roles = crate::routes::lead_parent_billing_role::current_roles_from(
            &active.representation,
            recipient.as_ref(),
            declaration.as_ref(),
        );
        cached_declaration = Some(declaration);
        roles
    } else {
        None
    };
    let Some(subjects) =
        lead_enhanced_check::load_subjects_with_roles(conn, lead_id, payer_draft, roles.as_ref())
            .await?
    else {
        return Ok(None);
    };
    let (paying, receiving) = roles
        .as_ref()
        .map(|roles| (roles.paying.as_slice(), roles.receiving.as_slice()))
        .unwrap_or((&[], &[]));
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.date_of_birth,
                  g.former_citizenships, g.has_representative, g.under_guardianship,
                  g.pep_self, g.pep_related, g.sanctions_links, g.id_document_unreadable,
                  g.id_valid_until,
                  d.payer_kind, d.payer_type, d.relationship_kind, d.payment_method,
                  d.via_third_party, d.via_third_party_kind,
                  s.pep_self AS statement_pep_self,
                  s.pep_related AS statement_pep_related,
                  s.sanctions_links AS statement_sanctions_links,
                  -- The payer link's statement not sent yet (a draft, also
                  -- one staff reopened) and what of it the payer answered.
                  (s.lead_id IS NOT NULL AND s.submitted_at IS NULL) AS statement_draft,
                  (s.country IS NOT NULL OR s.habitual_residence_country IS NOT NULL
                   OR COALESCE(cardinality(s.citizenships), 0) > 0) AS statement_countries,
                  -- Section 8 as the payer link last wrote it (a digest).
                  s.payment_route_marker AS statement_route_marker,
                  -- What the cabinet sent last: the request's submit or the
                  -- follow-up's (`follow_up_answered_at`, cleared by a
                  -- "request more"; its history keeps the time).
                  GREATEST(
                      l.portal_submitted_at,
                      ra.follow_up_answered_at,
                      (SELECT max(e.at) FROM lead_risk_events e
                       WHERE e.lead_id = l.id AND e.kind = 'follow_up_answered')
                  ) AS follow_up_sent_at,
                  l.portal_field_updates,
                  (l.portal_submitted_at IS NOT NULL) AS request_sent,
                  l.wizard_state->>'step1_fill_mode' AS fill_mode,
                  (SELECT max(r.updated_at) FROM lead_representatives r
                   JOIN users ru ON ru.id = r.updated_by
                   WHERE r.lead_id = l.id AND ru.role <> 'patient') AS representatives_staff_at,
                  (
                      EXISTS (
                          SELECT 1 FROM lead_portal_uploads u
                          JOIN documents doc ON doc.id = u.document_id
                          WHERE u.lead_id = l.id AND u.kind = 'identity'
                            AND u.withdrawn_at IS NULL AND doc.file_deleted_at IS NULL
                      )
                      OR EXISTS (
                          SELECT 1 FROM documents doc
                          WHERE (doc.lead_id = l.id
                                 OR (l.prospect_patient_id IS NOT NULL
                                     AND doc.patient_id = l.prospect_patient_id))
                            AND doc.status = 'active'
                            AND doc.file_deleted_at IS NULL
                            AND doc.compliance_kind = 'identity'
                      )
                  ) AS identity_on_file,
                  COALESCE(hits.patient_hit, false) AS patient_hit,
                  COALESCE(hits.payer_hit, false) AS payer_hit,
                  COALESCE(hits.recipient_hit, false) AS recipient_hit,
                  COALESCE(hits.payer_hit_confirmed, false) AS payer_hit_confirmed,
                  COALESCE(hits.recipient_hit_confirmed, false) AS recipient_hit_confirmed,
                  COALESCE(lead_orders.order_payers, 0) AS order_payers
           FROM leads l
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
           LEFT JOIN lead_payer_declarations d ON d.lead_id = l.id
           LEFT JOIN lead_payer_statements s ON s.lead_id = l.id
           LEFT JOIN lead_risk_assessments ra ON ra.lead_id = l.id
           LEFT JOIN LATERAL (
               SELECT bool_or(NOT {PAYER_SIDE_HIT_SQL} AND NOT {MINOR_GUARDIAN_SQL})
                          AS patient_hit,
                      bool_or(({PAYER_SIDE_HIT_SQL}
                               AND h.subject_kind NOT IN ('lead_recipient', 'lead_guardian'))
                              OR {GUARDIAN_PAYS_SQL})
                          AS payer_hit,
                      bool_or(h.subject_kind = 'lead_recipient'
                              OR ({GUARDIAN_RECEIVES_SQL} AND NOT {GUARDIAN_PAYS_SQL}))
                          AS recipient_hit,
                      bool_or(({PAYER_SIDE_HIT_SQL}
                               AND h.subject_kind NOT IN ('lead_recipient', 'lead_guardian'))
                              OR {GUARDIAN_PAYS_SQL})
                          FILTER (WHERE h.status = 'confirmed') AS payer_hit_confirmed,
                      bool_or(h.subject_kind = 'lead_recipient'
                              OR ({GUARDIAN_RECEIVES_SQL} AND NOT {GUARDIAN_PAYS_SQL}))
                          FILTER (WHERE h.status = 'confirmed') AS recipient_hit_confirmed
               FROM sanctions_hits h
               -- An open hit of a parent who pays or receives the invoices
               -- counts too (owner 2026-11-04): the full check of all the
               -- parent's data starts at once, the CEO decides after it.
               WHERE (h.status = 'confirmed'
                      OR (h.status = 'open'
                          AND ({GUARDIAN_PAYS_SQL} OR {GUARDIAN_RECEIVES_SQL})))
                 AND ((h.lead_id = l.id AND h.subject_kind <> 'patient')
                      OR (h.subject_kind = 'patient'
                          AND h.patient_id IN (l.prospect_patient_id, l.converted_patient_id)))
           ) hits ON true
           LEFT JOIN LATERAL (
               SELECT count(DISTINCT {ORDER_PAYER_SQL}) AS order_payers
               FROM orders o
               WHERE o.source_lead_id = l.id AND o.status <> 'cancelled'
           ) lead_orders ON true
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .bind(paying)
    .bind(receiving)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let flag = |column: &str| {
        row.try_get::<Option<bool>, _>(column)
            .ok()
            .flatten()
            .unwrap_or(false)
    };
    let today = crate::app_time::today();
    let third_party =
        text("payer_kind").as_deref() == Some(crate::routes::lead_payer::PAYER_KIND_THIRD_PARTY);
    let payer_type = text("payer_type").filter(|_| third_party);
    let active_reps: Vec<&crate::routes::lead_representatives::Representative> = active
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .filter(|person| {
            roles
                .as_ref()
                .is_none_or(|roles| roles.holds_a_role(person.id))
        })
        .collect();
    let representatives = if active_reps.is_empty() {
        Vec::new()
    } else {
        let canonical = crate::services::lead_guardian_identity::load(conn, lead_id).await?;
        let paying_parent = if flag("statement_draft") || !active.representation.minor {
            None
        } else {
            let declaration = match &cached_declaration {
                Some(loaded) => loaded.as_ref(),
                None => {
                    cached_declaration =
                        Some(crate::routes::lead_payer::load_declaration(conn, lead_id).await?);
                    cached_declaration.as_ref().and_then(Option::as_ref)
                }
            };
            crate::routes::lead_representatives::payer_same_person(
                &active.representation,
                declaration.filter(|payer| payer.is_representative()),
            )
        };
        active_reps
            .into_iter()
            .map(|person| {
                use sha2::{Digest, Sha256};
                let identity = canonical
                    .iter()
                    .find(|identity| identity.contact_id == Some(person.id));
                let citizenships = identity
                    .map(|identity| identity.citizenships.clone())
                    .unwrap_or_else(|| person.extras.citizenships.clone());
                let residences = identity
                    .map(|identity| identity.residences.clone())
                    .unwrap_or_else(|| person.extras.country.clone().into_iter().collect());
                let fallback = serde_json::json!({"id":person.id,"name":person.name(),"citizenships":citizenships,"residences":residences});
                let legacy = identity
                    .map(|identity| serde_json::json!({"contact":identity.contact,"extras":identity.extras}))
                    .unwrap_or(fallback);
                let material = identity
                    .map(|identity| risk_identity_material(&identity.contact))
                    .unwrap_or_else(|| serde_json::json!({"id":person.id,"name":person.name()}));
                let mut fields = crate::routes::lead_representatives::representative_question_fields(
                    &person.extras,
                );
                if paying_parent == Some(person.id) {
                    for (column, key) in [
                        ("statement_pep_self", "pep_self"),
                        ("statement_pep_related", "pep_related"),
                        ("statement_sanctions_links", "sanctions_links"),
                    ] {
                        if flag(column) {
                            fields[key] = serde_json::Value::Bool(true);
                        }
                    }
                }
                super::RepresentativeInputs {
                    id: person.id,
                    name: person.name(),
                    citizenships,
                    residences,
                    fields,
                    identity_fingerprint: hex::encode(Sha256::digest(
                        material.to_string().as_bytes(),
                    )),
                    legacy_identity_fingerprint: hex::encode(Sha256::digest(
                        legacy.to_string().as_bytes(),
                    )),
                }
            })
            .collect()
    };
    let statement_draft = third_party && flag("statement_draft");
    let statement_counts = payer_draft || !statement_draft;
    let mut inputs = Inputs {
        representatives,
        patient_citizenships: subjects.patient_citizenships,
        former_citizenships: row
            .try_get::<Option<Vec<String>>, _>("former_citizenships")
            .ok()
            .flatten()
            .unwrap_or_default(),
        patient_residences: subjects.patient_residence,
        third_party,
        payer_type,
        relationship_kind: text("relationship_kind").filter(|_| third_party),
        payer_citizenships: subjects.payer_citizenships,
        payer_residences: subjects.payer_residence,
        via_third_party_person: flag("via_third_party")
            && text("via_third_party_kind").as_deref() == Some("person"),
        order_payers: usize::try_from(row.try_get::<i64, _>("order_payers").unwrap_or(0))
            .unwrap_or(0),
        payment_method: text("payment_method"),
        identity_document_on_file: flag("identity_on_file"),
        id_document_unreadable: flag("id_document_unreadable"),
        id_valid_until: row.try_get("id_valid_until").ok().flatten(),
        minor: crate::routes::leads::is_minor_on(
            row.try_get("date_of_birth").ok().flatten(),
            today,
        ),
        has_representative: flag("has_representative"),
        under_guardianship: flag("under_guardianship"),
        minor_not_by_parents: active.representation.minor_not_by_parents(),
        patient_pep: flag("pep_self") || flag("pep_related"),
        payer_pep: third_party
            && statement_counts
            && (flag("statement_pep_self") || flag("statement_pep_related")),
        patient_sanctions_links: flag("sanctions_links"),
        payer_sanctions_links: third_party && statement_counts && flag("statement_sanctions_links"),
        patient_hit: flag("patient_hit"),
        payer_hit: flag("payer_hit") || flag("recipient_hit"),
        recipient_hit_only: flag("recipient_hit") && !flag("payer_hit"),
        confirmed_hit_patient: flag("patient_hit"),
        confirmed_hit_payer: flag("payer_hit_confirmed") || flag("recipient_hit_confirmed"),
        today: Some(today),
        pending_unsent: Vec::new(),
    };
    inputs.pending_unsent = pending_cabinet(
        conn,
        lead_id,
        &row,
        &active,
        &inputs,
        &mut cached_declaration,
        preloaded_config,
    )
    .await?;
    if !statement_counts {
        let answered = |column: &str| {
            row.try_get::<Option<bool>, _>(column)
                .ok()
                .flatten()
                .is_some()
        };
        let mut pending = Vec::new();
        if answered("statement_pep_self") || answered("statement_pep_related") {
            pending.push("T14");
        }
        if answered("statement_sanctions_links") {
            pending.push("T15");
        }
        if flag("statement_countries") {
            let owned_config;
            let config = match preloaded_config {
                Some(config) => config,
                None => {
                    owned_config = super::store::load_config(conn).await?;
                    &owned_config
                }
            };
            if !super::evaluate(&inputs, config)
                .iter()
                .any(|fired| fired.key == "T6" && fired.subject == PAYER)
            {
                pending.push("T6");
            }
        }
        if let Some(marker) = text("statement_route_marker") {
            let declaration = match &cached_declaration {
                Some(loaded) => loaded.as_ref(),
                None => {
                    cached_declaration =
                        Some(crate::routes::lead_payer::load_declaration(conn, lead_id).await?);
                    cached_declaration.as_ref().and_then(Option::as_ref)
                }
            };
            if let Some(declaration) = declaration
                && crate::routes::lead_payer_link::payment_route_marker(lead_id, declaration)
                    == marker
            {
                pending.push("T9");
                if inputs.order_payers < 2 {
                    pending.push("T8");
                }
            }
        }
        for key in pending {
            if !inputs.pending(key, PAYER) {
                inputs.pending_unsent.push((key, PAYER));
            }
        }
    }
    Ok(Some(inputs))
}

use super::{
    SUBJECT_PATIENT as PATIENT, SUBJECT_PAYER as PAYER, SUBJECT_REPRESENTATIVE as REPRESENTATIVE,
};

async fn pending_cabinet(
    conn: &mut PgConnection,
    lead_id: Uuid,
    row: &sqlx::postgres::PgRow,
    representation: &crate::routes::lead_representatives::Loaded,
    inputs: &Inputs,
    cached_declaration: &mut Option<Option<crate::routes::lead_payer::Declaration>>,
    preloaded_config: Option<&super::RiskConfig>,
) -> Result<Vec<(&'static str, &'static str)>, sqlx::Error> {
    use crate::routes::lead_portal_intake::{self as intake, marker_time, value_marker};
    use chrono::{DateTime, Utc};
    let follow_up_sent_at: Option<DateTime<Utc>> = row.try_get("follow_up_sent_at").ok().flatten();
    let markers: serde_json::Value = row
        .try_get::<Option<serde_json::Value>, _>("portal_field_updates")
        .ok()
        .flatten()
        .unwrap_or_default();
    let after = |at: Option<DateTime<Utc>>, sent_at: Option<DateTime<Utc>>| {
        at.is_some_and(|at| sent_at.is_none_or(|sent_at| at > sent_at))
    };
    let staff_marker = |marker: &serde_json::Value| {
        marker.get("kind").and_then(serde_json::Value::as_str) == Some("staff")
    };
    let staff_after_send = markers.as_object().is_some_and(|all| {
        all.values().any(|marker| {
            staff_marker(marker) && after(marker_time(Some(marker)), follow_up_sent_at)
        })
    });
    let staff_waits = staff_after_send
        && staff_answers_wait(conn, lead_id, row, inputs, preloaded_config).await?;
    let by_staff = |key: &str| !staff_waits && markers.get(key).is_some_and(staff_marker);
    let unsent = |key: &str| {
        markers
            .get(key)
            .and_then(|marker| marker.get("sent_with_save"))
            .and_then(serde_json::Value::as_bool)
            != Some(true)
            && !by_staff(key)
            && after(marker_time(markers.get(key)), follow_up_sent_at)
    };
    let digest_matches = |key: &str, value: String| {
        markers
            .get(key)
            .and_then(|marker| marker.get("hash"))
            .and_then(serde_json::Value::as_str)
            == Some(value_marker(lead_id, key, Some(&value)).as_str())
    };
    let mut pending: Vec<(&'static str, &'static str)> = Vec::new();
    let mut add = |keys: &[&'static str], subject: &'static str| {
        for key in keys {
            if !pending.contains(&(*key, subject)) {
                pending.push((*key, subject));
            }
        }
    };
    if unsent(intake::STATEMENTS_MARKER) || unsent(intake::ENHANCED_DETAILS_MARKER) {
        add(&["T2", "T3", "T14", "T15"], PATIENT);
    }
    if markers.get("citizenships").is_some() || markers.get("country").is_some() {
        let personal = intake::unsent_personal_fields(
            conn,
            lead_id,
            follow_up_sent_at,
            &["citizenships", "country"],
        )
        .await?;
        if personal.contains(&"citizenships") {
            add(&["T1", "T3"], PATIENT);
        }
        if personal.contains(&"country") {
            add(&["T2"], PATIENT);
        }
    }
    let check_payer_marker = unsent(intake::PAYER_MARKER);
    let check_billing_marker = unsent(intake::BILLING_MARKER);
    if check_payer_marker || check_billing_marker {
        let declaration = match cached_declaration {
            Some(loaded) => loaded.as_ref(),
            None => {
                *cached_declaration =
                    Some(crate::routes::lead_payer::load_declaration(conn, lead_id).await?);
                cached_declaration.as_ref().and_then(Option::as_ref)
            }
        };
        if let Some(declaration) = declaration {
            if check_payer_marker
                && digest_matches(
                    intake::PAYER_MARKER,
                    crate::routes::lead_payer::portal_marker_value(declaration),
                )
            {
                add(&["T4", "T5", "T6", "T7"], PAYER);
                add(&["T8", "T9"], PATIENT);
                add(&["T8", "T9"], PAYER);
            }
            if check_billing_marker
                && digest_matches(intake::BILLING_MARKER, declaration.billing_marker_value())
            {
                add(&["T8", "T9"], PATIENT);
                add(&["T8", "T9"], PAYER);
            }
        }
    }
    let staff_saved_representative: Option<DateTime<Utc>> =
        row.try_get("representatives_staff_at").ok().flatten();
    let questions_at = marker_time(markers.get("representative_questions"));
    let questions_by_waiting_staff = staff_waits
        && markers
            .get("representative_questions")
            .is_some_and(staff_marker);
    let questions_unsent = !by_staff("representative_questions")
        && after(questions_at, follow_up_sent_at)
        && (questions_by_waiting_staff
            || questions_at
                .zip(staff_saved_representative)
                .is_none_or(|(answered, staff)| answered > staff));
    let representation_marker = crate::routes::lead_representatives::REPRESENTATION_MARKER;
    let representation_unsent = unsent(representation_marker)
        && digest_matches(
            representation_marker,
            crate::routes::lead_representatives::marker_value(representation),
        );
    if questions_unsent || representation_unsent {
        add(&["T1", "T2", "T14", "T15"], REPRESENTATIVE);
    }
    Ok(pending)
}

async fn staff_answers_wait(
    conn: &mut PgConnection,
    lead_id: Uuid,
    row: &sqlx::postgres::PgRow,
    inputs: &Inputs,
    preloaded_config: Option<&super::RiskConfig>,
) -> Result<bool, sqlx::Error> {
    use super::store;
    if !row.try_get::<bool, _>("request_sent").unwrap_or(false) {
        return Ok(row
            .try_get::<Option<String>, _>("fill_mode")
            .ok()
            .flatten()
            .as_deref()
            == Some("patient"));
    }
    let Some(stored) = store::load(conn, lead_id)
        .await?
        .filter(store::Assessment::started)
    else {
        return Ok(false);
    };
    if matches!(
        stored.status.as_str(),
        store::STATUS_RELEASED | store::STATUS_REJECTED
    ) {
        return Ok(false);
    }
    let owned_config;
    let config = match preloaded_config {
        Some(config) => config,
        None => {
            owned_config = store::load_config(conn).await?;
            &owned_config
        }
    };
    let answers = store::load_block_answers(conn, lead_id, inputs, None).await?;
    Ok(store::block_states(
        &stored.triggers,
        stored.level(),
        &stored.requested_blocks,
        config,
        &answers,
    )
    .iter()
    .any(|(block, state)| {
        super::cabinet::CABINET_BLOCKS.contains(block)
            && state.open
            && state.party == store::PARTY_CABINET
    }))
}

#[cfg(test)]
mod tests {
    use super::risk_identity_material;
    use serde_json::json;

    #[test]
    fn only_who_the_representative_is_counts_for_the_release() {
        let contact = json!({
            "id": "c1", "name": "Olga Kindrisk", "relation": "mother",
            "birth_date": "1988-02-02", "email": "olga@example.test",
            "phone": "+49 30 1", "address": "Hauptstr. 1",
            "citizenships": ["IR"], "country": "DE",
        });
        let before = risk_identity_material(&contact);
        let mut reached = contact.clone();
        reached["email"] = json!("olga.k@example.test");
        reached["phone"] = json!("+49 30 2");
        reached["address"] = json!("Nebenstr. 2");
        reached["citizenships"] = json!(["IR", "SY"]);
        assert_eq!(risk_identity_material(&reached), before);
        let mut other_person = contact.clone();
        other_person["name"] = json!("Max Kindrisk");
        assert_ne!(risk_identity_material(&other_person), before);
        let mut other_birth = contact;
        other_birth["birth_date"] = json!("1987-01-01");
        assert_ne!(risk_identity_material(&other_birth), before);
    }
}
