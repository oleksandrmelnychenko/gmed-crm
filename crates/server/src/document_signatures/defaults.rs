use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::Response,
    routing::get,
};
use chrono::{Datelike, NaiveDate};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

use super::{
    SignerPolicy, db_error, error,
    provider::{Signer, normalize_signers},
    signer_policy,
};
use crate::{audit, auth::middleware::AuthUser, routes::patients, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/document-signatures/signer-defaults",
            get(get_defaults).put(save_defaults),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Defaults {
    signers: Vec<Signer>,
}

fn normalize_defaults(signers: Vec<Signer>) -> Result<Vec<Signer>, &'static str> {
    if signers.len() > 5 || signers.iter().any(|s| s.role != "agency") {
        return Err("agency_signers_required");
    }
    if signers.is_empty() {
        return Ok(signers);
    }
    normalize_signers(signers)
}

pub(super) async fn load(state: &AppState) -> Result<Vec<Signer>, Response> {
    let value: Option<Value> =
        sqlx::query_scalar("SELECT signers FROM signature_signer_defaults WHERE singleton=true")
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?;
    serde_json::from_value(value.unwrap_or_else(|| json!([]))).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "signature_defaults_invalid",
        )
    })
}

async fn get_defaults(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Result<Json<Value>, Response> {
    auth.require_capability(Capability::AdminSignatures)?;
    Ok(Json(json!({"signers":load(&state).await?})))
}

async fn save_defaults(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<Defaults>,
) -> Result<Json<Value>, Response> {
    auth.require_capability(Capability::AdminSignatures)?;
    let signers = normalize_defaults(body.signers)
        .map_err(|code| error(StatusCode::UNPROCESSABLE_ENTITY, code))?;
    sqlx::query("INSERT INTO signature_signer_defaults(singleton,signers,updated_by) VALUES(true,$1,$2) ON CONFLICT(singleton) DO UPDATE SET signers=EXCLUDED.signers,updated_by=EXCLUDED.updated_by,updated_at=now()")
        .bind(json!(signers)).bind(auth.user_id).execute(&state.db).await.map_err(db_error)?;
    state.audit_sender.try_send(audit::domain_event(
        "signature_signer_defaults_saved",
        Some(auth.user_id),
        "signature_settings",
        None,
        json!({"representatives":signers.len()}),
    ));
    Ok(Json(json!({"signers":signers})))
}

fn empty(role: &str) -> Signer {
    Signer {
        first_name: String::new(),
        last_name: String::new(),
        email: String::new(),
        role: role.into(),
        positions: Vec::new(),
    }
}

pub(super) fn is_minor(date_of_birth: Option<NaiveDate>) -> bool {
    let Some(date_of_birth) = date_of_birth else {
        return false;
    };
    let today = crate::app_time::today();
    let mut age = today.year() - date_of_birth.year();
    if (today.month(), today.day()) < (date_of_birth.month(), date_of_birth.day()) {
        age -= 1;
    }
    age < 18
}

pub(crate) fn is_guardian_relation(value: Option<&str>) -> bool {
    let value = value.unwrap_or_default().trim().to_lowercase();
    [
        "parent",
        "mother",
        "father",
        "guardian",
        "mutter",
        "vater",
        "vormund",
        "мам",
        "пап",
        "родител",
        "опек",
        "бать",
    ]
    .iter()
    .any(|candidate| value.contains(candidate))
}

fn signer_name(name: &str) -> (String, String) {
    let mut parts = name.split_whitespace().collect::<Vec<_>>();
    if parts.len() <= 1 {
        return (
            parts.first().copied().unwrap_or_default().to_string(),
            String::new(),
        );
    }
    let last_name = parts.pop().unwrap_or_default().to_string();
    (parts.join(" "), last_name)
}

fn contact_signer(contact: &Value) -> Option<Signer> {
    let email = contact.get("email").and_then(Value::as_str)?.trim();
    let name = contact.get("name").and_then(Value::as_str)?.trim();
    if email.is_empty() || name.is_empty() {
        return None;
    }
    let (first_name, last_name) = signer_name(name);
    Some(Signer {
        first_name,
        last_name,
        email: email.to_lowercase(),
        role: "client".into(),
        positions: Vec::new(),
    })
}

fn guardian_signers(contacts: &Value) -> Vec<Signer> {
    let mut signers: Vec<Signer> = Vec::new();
    for contact in contacts.as_array().into_iter().flatten() {
        if !is_guardian_relation(contact.get("relation").and_then(Value::as_str)) {
            continue;
        }
        if let Some(signer) = contact_signer(contact)
            && !signers.iter().any(|known| known.email == signer.email)
        {
            signers.push(signer);
        }
    }
    signers
}

fn named_signer(first_name: &str, last_name: &str, email: Option<&str>) -> Option<Signer> {
    let email = email.map(str::trim).filter(|email| !email.is_empty())?;
    let (first_name, last_name) = (first_name.trim(), last_name.trim());
    if first_name.is_empty() && last_name.is_empty() {
        return None;
    }
    Some(Signer {
        first_name: first_name.into(),
        last_name: last_name.into(),
        email: email.to_lowercase(),
        role: "client".into(),
        positions: Vec::new(),
    })
}

fn unique_signers(signers: impl IntoIterator<Item = Signer>) -> Vec<Signer> {
    let mut unique: Vec<Signer> = Vec::new();
    for signer in signers {
        if !unique.iter().any(|known| known.email == signer.email) {
            unique.push(signer);
        }
    }
    unique
}

fn lead_contracting_signers(
    representation: &crate::routes::lead_representatives::Representation,
) -> Vec<Signer> {
    unique_signers(
        representation
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
            .filter_map(|person| {
                named_signer(
                    &person.first_name,
                    &person.last_name,
                    person.email.as_deref(),
                )
            }),
    )
}

fn patient_contracting_signers(
    representatives: &[crate::services::contracting_party::Representative],
) -> Vec<Signer> {
    unique_signers(representatives.iter().filter_map(|representative| {
        match (&representative.first_name, &representative.last_name) {
            (Some(first), Some(last)) => named_signer(first, last, representative.email.as_deref()),
            _ => {
                let (first, last) = signer_name(&representative.name);
                named_signer(&first, &last, representative.email.as_deref())
            }
        }
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MinorSigners {
    BothParents,
    ContractParty,
    FormParent,
}

pub(crate) fn minor_signers(template: Option<&str>, art: &str) -> MinorSigners {
    match super::legal::document_kind(template, art) {
        "consent_data_release_child"
        | "consent_data_release_single"
        | "consent_data_release"
        | "confidentiality_release" => MinorSigners::BothParents,
        "framework_contract" | "single_order" | "order_cost_estimate" => {
            MinorSigners::ContractParty
        }
        _ => MinorSigners::FormParent,
    }
}

pub(crate) fn parents_represent(
    representation: &crate::routes::lead_representatives::Representation,
) -> bool {
    let custody = representation.answers.custody();
    representation.minor
        && custody != crate::routes::lead_representatives::CUSTODY_GUARDIAN
        && !representation
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
            .any(|person| person.is_guardian_of_minor(custody))
}

pub(crate) fn form_parent_preference(
    representation: &crate::routes::lead_representatives::Representation,
    chooser_emails: &[String],
    paying_parent: Option<Uuid>,
) -> Vec<Uuid> {
    let slotted = || {
        representation
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
    };
    let chooser = slotted()
        .find(|person| {
            person.email.as_deref().is_some_and(|email| {
                chooser_emails.contains(&normalized_email(email)) && !email.trim().is_empty()
            })
        })
        .map(|person| person.id);
    let login = slotted()
        .find(|person| person.has_login())
        .map(|person| person.id);
    [chooser, login, paying_parent]
        .into_iter()
        .flatten()
        .collect()
}

pub(crate) fn narrow_minor_signers<T>(
    people: Vec<T>,
    kind: MinorSigners,
    parents: bool,
    preference: &[Uuid],
    contract_parent: Option<Uuid>,
    contact_id: impl Fn(&T) -> Option<Uuid>,
    email: impl Fn(&T) -> Option<&str>,
) -> Vec<T> {
    match kind {
        MinorSigners::BothParents => people,
        MinorSigners::ContractParty if !parents => people,
        MinorSigners::ContractParty => {
            crate::routes::documents::only_paying_parent(people, contract_parent, contact_id)
        }
        MinorSigners::FormParent if !parents || people.len() < 2 => people,
        MinorSigners::FormParent => {
            let invitable =
                |person: &T| email(person).is_some_and(|email| !email.trim().is_empty());
            let chosen = preference
                .iter()
                .find_map(|id| {
                    people
                        .iter()
                        .position(|person| contact_id(person) == Some(*id) && invitable(person))
                })
                .or_else(|| people.iter().position(&invitable));
            match chosen {
                Some(index) => people.into_iter().nth(index).into_iter().collect(),
                None => people,
            }
        }
    }
}

pub(crate) async fn form_signer_changed(
    conn: &mut sqlx::PgConnection,
    row: &PgRow,
) -> Result<bool, sqlx::Error> {
    let template = row
        .try_get::<Option<String>, _>("generated_template_id")
        .unwrap_or_default();
    let art = row.try_get::<String, _>("art").unwrap_or_default();
    if minor_signers(template.as_deref(), &art) != MinorSigners::FormParent {
        return Ok(false);
    }
    let Some(lead_id) = row
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default()
    else {
        return Ok(false);
    };
    let printed = printed_guardians(&super::package::recorded_anchors(row));
    if printed.is_empty() {
        return Ok(false);
    }
    let Some(loaded) = crate::routes::lead_representatives::load(conn, lead_id).await? else {
        return Ok(false);
    };
    let representation = &loaded.representation;
    if !parents_represent(representation) {
        return Ok(false);
    }
    let paying_parent = crate::routes::documents::paying_parent_contact(conn, lead_id).await?;
    let bindings = row
        .try_get::<Option<Value>, _>("generated_bindings")
        .ok()
        .flatten();
    let preference = form_parent_preference(
        representation,
        &chooser_emails(bindings.as_ref()),
        paying_parent,
    );
    let signing = narrow_minor_signers(
        representation
            .representatives
            .iter()
            .filter(|person| person.slot.is_some())
            .collect::<Vec<_>>(),
        MinorSigners::FormParent,
        true,
        &preference,
        None,
        |person| Some(person.id),
        |person| person.email.as_deref(),
    );
    Ok(signer_differs(
        &printed,
        signing.iter().filter_map(|person| person.email.as_deref()),
    ))
}

fn printed_guardians(anchors: &[crate::routes::documents::SignatureAnchor]) -> Vec<String> {
    let mut printed: Vec<String> = anchors
        .iter()
        .filter(|anchor| anchor.role.starts_with("guardian_"))
        .filter_map(|anchor| anchor.email.as_deref())
        .map(normalized_email)
        .filter(|email| !email.is_empty())
        .collect();
    printed.sort();
    printed.dedup();
    printed
}

fn signer_differs<'a>(printed: &[String], signers: impl IntoIterator<Item = &'a str>) -> bool {
    let mut signers: Vec<String> = signers
        .into_iter()
        .map(normalized_email)
        .filter(|email| !email.is_empty())
        .collect();
    signers.sort();
    signers.dedup();
    printed != signers.as_slice()
}

pub(crate) const SIGNER_CHANGED: &str = "document_signer_changed";

pub(crate) fn chooser_emails(bindings: Option<&Value>) -> Vec<String> {
    crate::consent_choices::OwnConsentChoice::from_bindings(bindings)
        .map(|choice| choice.chosen_by_emails)
        .unwrap_or_default()
}

async fn contracting_signers(
    state: &AppState,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    order_id: Option<Uuid>,
    kind: MinorSigners,
    chooser: &[String],
) -> Result<Option<Vec<Signer>>, Response> {
    use crate::routes::documents::{contracting_parent_contact, paying_parent_contact};
    let mut conn = state.db.acquire().await.map_err(db_error)?;
    if let Some(lead_id) = lead_id {
        let Some(mut loaded) = crate::routes::lead_representatives::load(&mut conn, lead_id)
            .await
            .map_err(db_error)?
        else {
            return Ok(None);
        };
        if kind != MinorSigners::BothParents {
            let paying_parent = paying_parent_contact(&mut conn, lead_id)
                .await
                .map_err(db_error)?;
            let contract_parent = contracting_parent_contact(&mut conn, lead_id)
                .await
                .map_err(db_error)?;
            let representation = &mut loaded.representation;
            let parents = parents_represent(representation);
            let preference = form_parent_preference(representation, chooser, paying_parent);
            let slotted = std::mem::take(&mut representation.representatives)
                .into_iter()
                .filter(|person| person.slot.is_some())
                .collect();
            representation.representatives = narrow_minor_signers(
                slotted,
                kind,
                parents,
                &preference,
                contract_parent,
                |person| Some(person.id),
                |person| person.email.as_deref(),
            );
        }
        return Ok(Some(lead_contracting_signers(&loaded.representation)));
    }
    let Some(patient_id) = patient_id else {
        return Ok(None);
    };
    let mut party = crate::services::contracting_party::resolve(
        &mut conn,
        patient_id,
        order_id,
        None,
        crate::app_time::today(),
    )
    .await
    .map_err(db_error)?;
    if party.representatives.is_empty() {
        return Ok(None);
    }
    if kind != MinorSigners::BothParents && party.representatives.len() > 1 {
        let lead_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM leads WHERE converted_patient_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(patient_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let (contract_parent, preference) = match lead_id {
            Some(lead_id) => {
                let paying_parent = paying_parent_contact(&mut conn, lead_id)
                    .await
                    .map_err(db_error)?;
                let contract_parent = contracting_parent_contact(&mut conn, lead_id)
                    .await
                    .map_err(db_error)?;
                let preference = crate::routes::lead_representatives::load(&mut conn, lead_id)
                    .await
                    .map_err(db_error)?
                    .map(|loaded| {
                        form_parent_preference(&loaded.representation, chooser, paying_parent)
                    })
                    .unwrap_or_default();
                (contract_parent, preference)
            }
            None => (None, Vec::new()),
        };
        let parents =
            party.kind == crate::services::contracting_party::PartyKind::LegalRepresentatives;
        party.representatives = narrow_minor_signers(
            party.representatives,
            kind,
            parents,
            &preference,
            contract_parent,
            |representative| representative.source_contact_id,
            |representative| representative.email.as_deref(),
        );
    }
    Ok(Some(patient_contracting_signers(&party.representatives)))
}

#[cfg(test)]
fn guardian_signer(contacts: &Value) -> Option<Signer> {
    guardian_signers(contacts).into_iter().next()
}

async fn order_payer_signer(state: &AppState, source: &PgRow) -> Result<Option<Signer>, Response> {
    let template = source
        .try_get::<Option<String>, _>("generated_template_id")
        .unwrap_or_default();
    if template.as_deref() != Some("cost_coverage_declaration") {
        return Ok(None);
    }
    let Some(order_id) = source
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default()
    else {
        return Ok(None);
    };
    let patient_id = source
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        .unwrap_or(Uuid::nil());
    let mut conn = state.db.acquire().await.map_err(db_error)?;
    let inherited = crate::routes::invoices::payer::inherited_cost_bearer(
        &mut conn,
        Some(order_id),
        patient_id,
    )
    .await
    .map_err(db_error)?;
    if !inherited.record.is_set() {
        return Ok(None);
    }
    let record = &inherited.record;
    if record.payer_role.as_deref()
        == Some(crate::routes::invoices::payer::PAYER_ROLE_CONTRACTING_PARTY)
        || crate::routes::lead_payer::representative_pays(&mut conn, None, Some(order_id))
            .await
            .map_err(db_error)?
    {
        return Ok(None);
    }
    let recipient: Option<Value> = sqlx::query_scalar(
        "SELECT invoice_recipient_resolve($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(patient_id)
    .bind(record.payer_patient_id)
    .bind(record.payer_patient_relation_id)
    .bind(&record.contact_name)
    .bind(&record.contact_email)
    .bind(&record.address_street)
    .bind(&record.address_zip)
    .bind(&record.address_city)
    .bind(&record.address_country)
    .bind(&record.address_supplement)
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(recipient
        .as_ref()
        .and_then(contact_signer)
        .map(|signer| Signer {
            role: "payer".into(),
            ..signer
        }))
}

pub(super) async fn suggested(
    state: &AppState,
    auth: &AuthUser,
    source: &PgRow,
    policy: SignerPolicy,
) -> Result<Vec<Signer>, Response> {
    let mut clients = vec![empty("client")];
    let patient_id: Option<Uuid> = source.get("patient_id");
    let lead_id: Option<Uuid> = source.get("lead_id");
    let row = match (patient_id, lead_id) {
        (Some(id), None)
            if matches!(auth.role, Role::Ceo | Role::PatientManager)
                && patients::has_patient_access(state, auth, id).await? => {
            sqlx::query(r#"SELECT p.first_name, p.last_name, p.email, p.birth_date,
                        COALESCE(
                          CASE WHEN jsonb_typeof(p.intake_profile->'trusted_contacts') = 'array'
                            THEN p.intake_profile->'trusted_contacts' ELSE '[]'::jsonb END,
                          '[]'::jsonb
                        ) || COALESCE((
                          SELECT jsonb_agg(jsonb_build_object(
                            'name', COALESCE(NULLIF(btrim(concat_ws(' ', rp.first_name, rp.last_name)), ''), pr.related_name),
                            'email', COALESCE(NULLIF(btrim(pr.email), ''), rp.email),
                            'relation', pr.relation_type
                          ))
                          FROM patient_relations pr
                          LEFT JOIN patients rp ON rp.id = pr.related_patient_id
                          WHERE pr.patient_id = p.id AND pr.relation_type IN ('parent', 'mother', 'father', 'guardian')
                        ), '[]'::jsonb) AS guardian_contacts
                      FROM patients p WHERE p.id=$1 AND p.is_active=true"#)
                .bind(id).fetch_optional(&state.db).await.map_err(db_error)?
        }
        (None, Some(id)) if matches!(auth.role, Role::Ceo | Role::PatientManager) => {
            sqlx::query("SELECT first_name,last_name,email,date_of_birth AS birth_date,COALESCE(trusted_contacts,'[]'::jsonb) AS guardian_contacts FROM leads WHERE id=$1 AND qualification_status<>'archived'")
                .bind(id).fetch_optional(&state.db).await.map_err(db_error)?
        }
        _ => None,
    };
    if let Some(row) = row {
        let birth_date = row.get::<Option<NaiveDate>, _>("birth_date");
        if is_minor(birth_date) {
            let template = source
                .try_get::<Option<String>, _>("generated_template_id")
                .unwrap_or_default();
            let art = source.try_get::<String, _>("art").unwrap_or_default();
            let chooser = chooser_emails(
                source
                    .try_get::<Option<Value>, _>("generated_bindings")
                    .ok()
                    .flatten()
                    .as_ref(),
            );
            let guardians = match contracting_signers(
                state,
                patient_id,
                lead_id,
                source
                    .try_get::<Option<Uuid>, _>("order_id")
                    .unwrap_or_default(),
                minor_signers(template.as_deref(), &art),
                &chooser,
            )
            .await?
            {
                Some(signers) => signers,
                None => guardian_signers(&row.get::<Value, _>("guardian_contacts")),
            };
            if !guardians.is_empty() {
                clients = guardians;
            }
        } else {
            let betreuer = {
                let mut conn = state.db.acquire().await.map_err(db_error)?;
                crate::routes::documents::adult_betreuer(
                    &mut conn,
                    patient_id,
                    lead_id,
                    source
                        .try_get::<Option<Uuid>, _>("order_id")
                        .unwrap_or_default(),
                    crate::app_time::today(),
                )
                .await
                .map_err(db_error)?
            };
            let betreuer = patient_contracting_signers(&betreuer);
            if betreuer.is_empty() {
                let client = &mut clients[0];
                client.first_name = row.get("first_name");
                client.last_name = row.get("last_name");
                client.email = row.get::<Option<String>, _>("email").unwrap_or_default();
            } else {
                clients = betreuer;
            }
        }
    }
    if let Some(choice) = crate::consent_choices::OwnConsentChoice::from_bindings(
        source
            .try_get::<Option<Value>, _>("generated_bindings")
            .ok()
            .flatten()
            .as_ref(),
    ) && let Some(position) = clients.iter().position(|signer| {
        choice
            .chosen_by_emails
            .contains(&signer.email.trim().to_lowercase())
    }) {
        let chooser = clients.remove(position);
        clients.insert(0, chooser);
    }
    let mut payer = None;
    if let Some(id) = patient_id
        && matches!(auth.role, Role::Ceo | Role::PatientManager)
        && patients::has_patient_access(state, auth, id).await?
    {
        payer = order_payer_signer(state, source).await?;
    } else if patient_id.is_none()
        && lead_id.is_some()
        && matches!(auth.role, Role::Ceo | Role::PatientManager)
    {
        payer = order_payer_signer(state, source).await?;
    }
    let mut signers = match policy {
        SignerPolicy::AgencyOnly => Vec::new(),
        SignerPolicy::PayerAndAgency | SignerPolicy::PayerPackage => {
            vec![payer.unwrap_or_else(|| empty("payer"))]
        }
        _ => clients,
    };
    if policy == SignerPolicy::ClientOnly {
        return Ok(signers);
    }
    let agency = load(state).await?;
    if agency.is_empty() {
        signers.push(empty("agency"));
    } else {
        signers.extend(agency);
    }
    Ok(signers)
}

pub(super) async fn suggested_for_package(
    state: &AppState,
    auth: &AuthUser,
    rows: &[&PgRow],
) -> Result<Vec<Signer>, Response> {
    let mut merged: Vec<Signer> = Vec::new();
    let mut contracting: Vec<String> = Vec::new();
    for row in rows {
        let template = row
            .try_get::<Option<String>, _>("generated_template_id")
            .unwrap_or_default();
        let art = row.try_get::<String, _>("art").unwrap_or_default();
        let contract = minor_signers(template.as_deref(), &art) == MinorSigners::ContractParty;
        let policy = match signer_policy(row) {
            policy @ (SignerPolicy::PayerAndAgency | SignerPolicy::PayerPackage) => policy,
            _ => SignerPolicy::BothParties,
        };
        for signer in suggested(state, auth, row, policy).await? {
            let email = normalized_email(&signer.email);
            if contract && signer.role == "client" && !email.is_empty() {
                contracting.push(email);
            }
            merge_signer(&mut merged, signer);
        }
    }
    lead_with_contracting_clients(&mut merged, &contracting);
    Ok(merged)
}

fn normalized_email(email: &str) -> String {
    email.trim().to_lowercase()
}

fn merge_signer(merged: &mut Vec<Signer>, signer: Signer) {
    let email = normalized_email(&signer.email);
    if email.is_empty() {
        if !merged.iter().any(|known| known.role == signer.role) {
            let at = insertion_point(merged, &signer.role);
            merged.insert(at, signer);
        }
        return;
    }
    if merged
        .iter()
        .any(|known| normalized_email(&known.email) == email)
    {
        return;
    }
    if let Some(placeholder) = merged
        .iter_mut()
        .find(|known| known.role == signer.role && known.email.trim().is_empty())
    {
        *placeholder = signer;
        return;
    }
    let at = insertion_point(merged, &signer.role);
    merged.insert(at, signer);
}

fn insertion_point(merged: &[Signer], role: &str) -> usize {
    if let Some(last) = merged.iter().rposition(|known| known.role == role) {
        return last + 1;
    }
    if role != "agency"
        && let Some(agency) = merged.iter().position(|known| known.role == "agency")
    {
        return agency;
    }
    merged.len()
}

fn lead_with_contracting_clients(merged: &mut [Signer], contracting: &[String]) {
    if contracting.is_empty() {
        return;
    }
    let positions: Vec<usize> = merged
        .iter()
        .enumerate()
        .filter(|(_, signer)| signer.role == "client")
        .map(|(index, _)| index)
        .collect();
    let mut clients: Vec<Signer> = positions.iter().map(|&i| merged[i].clone()).collect();
    clients.sort_by_key(|signer| !contracting.contains(&normalized_email(&signer.email)));
    for (index, signer) in positions.into_iter().zip(clients) {
        merged[index] = signer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_allow_clearing_but_never_a_global_client_or_duplicate_recipient() {
        assert!(normalize_defaults(vec![]).unwrap().is_empty());
        let agency = Signer {
            first_name: " Max ".into(),
            last_name: " Muster ".into(),
            email: " MAX@EXAMPLE.ORG ".into(),
            role: "agency".into(),
            positions: Vec::new(),
        };
        assert_eq!(
            normalize_defaults(vec![agency.clone()]).unwrap()[0].email,
            "max@example.org"
        );
        assert!(normalize_defaults(vec![agency.clone(), agency.clone()]).is_err());
        assert!(normalize_defaults(vec![agency.clone(); 6]).is_err());
        assert!(
            normalize_defaults(vec![Signer {
                role: "client".into(),
                positions: Vec::new(),
                ..agency
            }])
            .is_err()
        );
    }

    #[test]
    fn guardian_is_used_as_the_minor_document_signer() {
        let signer = guardian_signer(&json!([{
            "name": "Anna Beispiel",
            "email": "ANNA@example.org",
            "relation": "parent"
        }]))
        .unwrap();
        assert_eq!(signer.first_name, "Anna");
        assert_eq!(signer.last_name, "Beispiel");
        assert_eq!(signer.email, "anna@example.org");
        assert_eq!(signer.role, "client");
    }

    fn lead_parent(
        slot: Option<&'static str>,
        first: &str,
        email: Option<&str>,
    ) -> crate::routes::lead_representatives::Representative {
        crate::routes::lead_representatives::Representative {
            id: Uuid::new_v4(),
            slot,
            role: "legal_representative",
            relation: Some("parent".into()),
            first_name: first.into(),
            last_name: "Muster".into(),
            date_of_birth: None,
            email: email.map(str::to_string),
            phone: None,
            login_user_ids: Vec::new(),
            has_data: true,
            extras: Default::default(),
        }
    }

    #[test]
    fn a_minor_leads_signers_follow_the_custody() {
        use crate::routes::lead_representatives::Representation;
        let joint = Representation {
            minor: true,
            answers: Default::default(),
            representatives: vec![
                lead_parent(Some("rep1"), "Ioann", Some("IOANN@example.org")),
                lead_parent(Some("rep2"), "Maria", Some("maria@example.org")),
            ],
        };
        let emails = |signers: Vec<Signer>| {
            signers
                .into_iter()
                .map(|signer| signer.email)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            emails(lead_contracting_signers(&joint)),
            vec!["ioann@example.org", "maria@example.org"]
        );
        let sole = Representation {
            representatives: vec![
                lead_parent(Some("rep1"), "Ioann", Some("ioann@example.org")),
                lead_parent(None, "Maria", Some("maria@example.org")),
            ],
            ..joint.clone()
        };
        assert_eq!(
            emails(lead_contracting_signers(&sole)),
            vec!["ioann@example.org"]
        );
        let no_email = Representation {
            representatives: vec![lead_parent(Some("rep1"), "Ioann", None)],
            ..joint.clone()
        };
        assert!(lead_contracting_signers(&no_email).is_empty());
        let maria = joint.representatives[1].id;
        let contract_only = Representation {
            representatives: crate::routes::documents::only_paying_parent(
                joint.representatives.clone(),
                Some(maria),
                |person| Some(person.id),
            ),
            ..joint.clone()
        };
        assert_eq!(
            emails(lead_contracting_signers(&contract_only)),
            vec!["maria@example.org"]
        );
    }

    #[test]
    fn a_document_printed_for_another_parent_is_outdated() {
        let anchor = |role: &str, email: Option<&str>| crate::routes::documents::SignatureAnchor {
            role: role.into(),
            page: 0,
            x_mm: 0.0,
            y_mm: 0.0,
            width_mm: 1.0,
            height_mm: 1.0,
            email: email.map(str::to_string),
        };
        let printed = printed_guardians(&[
            anchor("guardian_1", Some(" Berta@Example.org ")),
            anchor("agency", Some("staff@example.org")),
        ]);
        assert_eq!(printed, ["berta@example.org"]);
        assert!(!signer_differs(&printed, ["berta@example.org"]));
        assert!(signer_differs(&printed, ["carl@example.org"]));
        let both = printed_guardians(&[
            anchor("guardian_1", Some("berta@example.org")),
            anchor("guardian_2", Some("carl@example.org")),
        ]);
        assert!(signer_differs(&both, ["berta@example.org"]));
        assert!(printed_guardians(&[anchor("guardian_1", None)]).is_empty());
    }

    #[test]
    fn only_the_two_consents_need_both_parents() {
        for kind in [
            "consent_data_release_child",
            "consent_data_release_single",
            "consent_data_release",
            "confidentiality_release",
        ] {
            assert_eq!(minor_signers(Some(kind), ""), MinorSigners::BothParents);
        }
        assert_eq!(
            minor_signers(None, "confidentiality_release"),
            MinorSigners::BothParents
        );
        for kind in ["framework_contract", "single_order", "order_cost_estimate"] {
            assert_eq!(minor_signers(Some(kind), ""), MinorSigners::ContractParty);
        }
        for kind in [
            "privacy_consents",
            "privacy_consent",
            "consent",
            "cost_estimate",
            "cost_coverage_declaration",
            "lead_self_disclosure",
        ] {
            assert_eq!(minor_signers(Some(kind), ""), MinorSigners::FormParent);
        }
        assert_eq!(minor_signers(None, "Sonstiges"), MinorSigners::FormParent);
    }

    #[test]
    fn one_parent_signs_every_other_document_of_a_minor() {
        use crate::routes::lead_representatives::Representation;
        let mut ioann = lead_parent(Some("rep1"), "Ioann", Some("ioann@example.org"));
        let maria = lead_parent(Some("rep2"), "Maria", Some("maria@example.org"));
        let joint = Representation {
            minor: true,
            answers: Default::default(),
            representatives: vec![ioann.clone(), maria.clone()],
        };
        let narrow = |representation: &Representation,
                      kind: MinorSigners,
                      chooser: &[String],
                      paying: Option<Uuid>| {
            let preference = form_parent_preference(representation, chooser, paying);
            narrow_minor_signers(
                representation.representatives.clone(),
                kind,
                parents_represent(representation),
                &preference,
                paying,
                |person| Some(person.id),
                |person| person.email.as_deref(),
            )
            .into_iter()
            .map(|person| person.first_name)
            .collect::<Vec<_>>()
        };
        assert_eq!(
            narrow(&joint, MinorSigners::FormParent, &[], None),
            ["Ioann"]
        );
        assert_eq!(
            narrow(&joint, MinorSigners::BothParents, &[], Some(maria.id)),
            ["Ioann", "Maria"]
        );
        assert_eq!(
            narrow(&joint, MinorSigners::FormParent, &[], Some(maria.id)),
            ["Maria"]
        );
        let mut with_login = joint.clone();
        with_login.representatives[1].login_user_ids = vec![Uuid::new_v4()];
        with_login.representatives.swap(0, 1);
        let ioann_pays = Some(ioann.id);
        assert_eq!(
            narrow(&with_login, MinorSigners::FormParent, &[], ioann_pays),
            ["Maria"]
        );
        assert_eq!(
            narrow(&with_login, MinorSigners::ContractParty, &[], ioann_pays),
            ["Ioann"]
        );
        let form_parent = |representation: &Representation, logins: &[Uuid]| {
            crate::routes::documents::form_parent_contact(representation, logins)
        };
        let maria_id = with_login.representatives[0].id;
        assert_eq!(form_parent(&with_login, &[maria_id]), Some(maria_id));
        assert_eq!(
            narrow(
                &with_login,
                MinorSigners::ContractParty,
                &[],
                form_parent(&with_login, &[maria_id])
            ),
            ["Maria"]
        );
        assert_eq!(
            form_parent(&with_login, &[maria_id, ioann.id]),
            Some(maria_id)
        );
        assert_eq!(form_parent(&joint, &[]), Some(ioann.id));
        let mut first_without_email = joint.clone();
        first_without_email.representatives[0].email = None;
        assert_eq!(
            form_parent(&first_without_email, &[ioann.id]),
            Some(maria.id)
        );
        let mut nobody_with_email = first_without_email.clone();
        nobody_with_email.representatives[1].email = None;
        assert_eq!(form_parent(&nobody_with_email, &[]), Some(ioann.id));
        let single = Representation {
            representatives: vec![joint.representatives[0].clone()],
            ..joint.clone()
        };
        assert_eq!(form_parent(&single, &[]), None);
        assert_eq!(
            narrow(
                &with_login,
                MinorSigners::FormParent,
                &["ioann@example.org".to_string()],
                None
            ),
            ["Ioann"]
        );
        let mut no_email = with_login.clone();
        no_email.representatives[0].email = None;
        assert_eq!(
            narrow(&no_email, MinorSigners::FormParent, &[], None),
            ["Ioann"]
        );
        ioann.relation = Some("Vormund".into());
        let guardians = Representation {
            representatives: vec![ioann, maria],
            ..joint.clone()
        };
        assert!(!parents_represent(&guardians));
        assert_eq!(form_parent(&guardians, &[]), None);
        assert_eq!(
            narrow(&guardians, MinorSigners::FormParent, &[], None),
            ["Ioann", "Maria"]
        );
        let adult = Representation {
            minor: false,
            ..joint
        };
        assert!(!parents_represent(&adult));
    }

    #[test]
    fn a_package_suggests_the_union_of_its_documents_signers() {
        let signer = |email: &str, role: &str| Signer {
            first_name: String::new(),
            last_name: String::new(),
            email: email.into(),
            role: role.into(),
            positions: Vec::new(),
        };
        let mut merged = Vec::new();
        for s in [
            signer("bernd@example.org", "client"),
            signer("anna@example.org", "client"),
            signer("", "agency"),
        ] {
            merge_signer(&mut merged, s);
        }
        for s in [
            signer("Anna@Example.org ", "client"),
            signer("max@example.org", "agency"),
        ] {
            merge_signer(&mut merged, s);
        }
        merge_signer(&mut merged, signer("payer@example.org", "payer"));
        lead_with_contracting_clients(&mut merged, &["anna@example.org".into()]);
        let listed: Vec<(&str, &str)> = merged
            .iter()
            .map(|s| (s.email.as_str(), s.role.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("anna@example.org", "client"),
                ("bernd@example.org", "client"),
                ("payer@example.org", "payer"),
                ("max@example.org", "agency"),
            ]
        );
    }

    #[test]
    fn a_minor_patients_signers_are_the_stored_contracting_parents() {
        use crate::services::contracting_party::Representative;
        let signers = patient_contracting_signers(&[
            Representative {
                name: "Ioann Muster".into(),
                first_name: Some("Ioann".into()),
                last_name: Some("Muster".into()),
                email: Some("Ioann@example.org".into()),
                ..Default::default()
            },
            Representative {
                name: "Maria von Muster".into(),
                email: Some("maria@example.org".into()),
                ..Default::default()
            },
            Representative {
                name: "Ohne Adresse".into(),
                ..Default::default()
            },
        ]);
        assert_eq!(signers.len(), 2);
        assert_eq!(signers[0].first_name, "Ioann");
        assert_eq!(signers[0].email, "ioann@example.org");
        assert_eq!(signers[1].first_name, "Maria von");
        assert_eq!(signers[1].last_name, "Muster");
        assert!(signers.iter().all(|signer| signer.role == "client"));
    }

    #[test]
    fn both_guardians_are_suggested_under_joint_custody() {
        let signers = guardian_signers(&json!([
            { "name": "Anna Beispiel", "email": "anna@example.org", "relation": "parent" },
            { "name": "Oma Beispiel", "email": "oma@example.org", "relation": "relative" },
            { "name": "Ben Beispiel", "email": "ben@example.org", "relation": "guardian" },
            { "name": "Anna Beispiel", "email": "ANNA@example.org", "relation": "mother" }
        ]));
        assert_eq!(
            signers
                .iter()
                .map(|signer| signer.email.as_str())
                .collect::<Vec<_>>(),
            vec!["anna@example.org", "ben@example.org"]
        );
        assert!(signers.iter().all(|signer| signer.role == "client"));
    }
}
