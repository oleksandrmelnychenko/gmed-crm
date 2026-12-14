use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use gmed_domain::access::capabilities::{Capability, STAFF_ROLES};

use crate::auth::middleware::AuthUser;
use crate::routes::lead_payer;
use crate::state::AppState;

pub const BLACK_LIST_COUNTRY_CODES: &[&str] = &["KP", "IR", "MM"];

pub const REASON_PATIENT_RESIDENCE_BLACKLIST: &str = "patient_residence_blacklist";
pub const REASON_PATIENT_CITIZENSHIP_BLACKLIST: &str = "patient_citizenship_blacklist";
pub const REASON_PAYER_RESIDENCE_BLACKLIST: &str = "payer_residence_blacklist";
pub const REASON_PAYER_CITIZENSHIP_BLACKLIST: &str = "payer_citizenship_blacklist";
pub const REASON_PATIENT_SANCTIONED: &str = "patient_sanctioned";
pub const REASON_PAYER_SANCTIONED: &str = "payer_sanctioned";
pub const REASON_RECIPIENT_SANCTIONED: &str = "recipient_sanctioned";
pub const REASON_SANCTIONS_REVIEW_PENDING: &str = "sanctions_review_pending";
pub const REASON_RISK_ASSESSMENT: &str = "risk_assessment";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/leads/{lead_id}/enhanced-check", get(get_enhanced_check))
        .route("/leads/{lead_id}/aml-reviewers", get(list_aml_reviewers))
}

fn reviewer_roles() -> Vec<String> {
    STAFF_ROLES
        .iter()
        .filter(|role| role.can(Capability::LeadsEdit))
        .filter_map(|role| serde_json::to_value(role).ok()?.as_str().map(str::to_owned))
        .collect()
}

async fn list_aml_reviewers(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(_lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        );
    }
    let rows = match sqlx::query(
        r#"SELECT id, name, role FROM users
           WHERE is_active AND role = ANY($1)
           ORDER BY (id = $2) DESC, lower(name), id"#,
    )
    .bind(reviewer_roles())
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return database_error(error),
    };
    let reviewers: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.try_get::<Uuid, _>("id").ok(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "role": row.try_get::<String, _>("role").unwrap_or_default(),
            })
        })
        .collect();
    Json(json!({ "reviewers": reviewers, "me": auth.user_id })).into_response()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EnhancedCheck {
    pub required: bool,
    pub reasons: Vec<&'static str>,
    pub countries: Vec<String>,
    pub organisation_follow_up: bool,
}

impl EnhancedCheck {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "required": self.required,
            "reasons": self.reasons,
            "countries": self.countries,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Screening {
    #[default]
    Clear,
    ReviewPending,
    Confirmed,
}

impl Screening {
    fn from_counts(confirmed: i64, open: i64) -> Self {
        if confirmed > 0 {
            Self::Confirmed
        } else if open > 0 {
            Self::ReviewPending
        } else {
            Self::Clear
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Subjects {
    pub patient_residence: Vec<String>,
    pub patient_citizenships: Vec<String>,
    pub payer_residence: Vec<String>,
    pub payer_citizenships: Vec<String>,
    pub patient_screening: Screening,
    pub payer_screening: Screening,
    pub recipient_screening: Screening,
    pub review_pending: bool,
}

pub(crate) fn black_list_code_in(value: &str, black_list: &[String]) -> Option<String> {
    let code = crate::risk::country_value_code(value)?;
    black_list.contains(&code).then_some(code)
}

#[cfg(test)]
pub(crate) fn black_list_code(value: &str) -> Option<String> {
    black_list_code_in(value, &default_black_list())
}

#[cfg(test)]
pub(crate) fn default_black_list() -> Vec<String> {
    BLACK_LIST_COUNTRY_CODES
        .iter()
        .map(|code| code.to_string())
        .collect()
}

#[cfg(test)]
pub(crate) fn evaluate(subjects: &Subjects) -> EnhancedCheck {
    evaluate_with(subjects, &default_black_list())
}

pub(crate) fn evaluate_with(subjects: &Subjects, black_list: &[String]) -> EnhancedCheck {
    let mut check = EnhancedCheck::default();
    let mut black_listed = |values: &[String], reason: &'static str| {
        let codes: Vec<String> = values
            .iter()
            .filter_map(|value| black_list_code_in(value, black_list))
            .collect();
        if codes.is_empty() {
            return;
        }
        check.reasons.push(reason);
        for code in codes {
            if !check.countries.contains(&code) {
                check.countries.push(code);
            }
        }
    };
    black_listed(
        &subjects.patient_residence,
        REASON_PATIENT_RESIDENCE_BLACKLIST,
    );
    black_listed(
        &subjects.patient_citizenships,
        REASON_PATIENT_CITIZENSHIP_BLACKLIST,
    );
    black_listed(&subjects.payer_residence, REASON_PAYER_RESIDENCE_BLACKLIST);
    black_listed(
        &subjects.payer_citizenships,
        REASON_PAYER_CITIZENSHIP_BLACKLIST,
    );
    if subjects.patient_screening == Screening::Confirmed {
        check.reasons.push(REASON_PATIENT_SANCTIONED);
    }
    if subjects.payer_screening == Screening::Confirmed {
        check.reasons.push(REASON_PAYER_SANCTIONED);
    }
    if subjects.recipient_screening == Screening::Confirmed {
        check.reasons.push(REASON_RECIPIENT_SANCTIONED);
    }
    check.required = !check.reasons.is_empty();
    if subjects.review_pending {
        check.reasons.push(REASON_SANCTIONS_REVIEW_PENDING);
    }
    check
}

fn push_text(target: &mut Vec<String>, value: Option<String>) {
    if let Some(value) = value.map(|value| value.trim().to_string())
        && !value.is_empty()
        && !target.contains(&value)
    {
        target.push(value);
    }
}

fn push_all(target: &mut Vec<String>, values: Vec<String>) {
    for value in values {
        push_text(target, Some(value));
    }
}

pub(crate) async fn load_subjects(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Subjects>, sqlx::Error> {
    load_subjects_inner(conn, lead_id, false).await
}

pub(crate) async fn load_subjects_with_payer_draft(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Subjects>, sqlx::Error> {
    load_subjects_inner(conn, lead_id, true).await
}

async fn load_subjects_inner(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer_draft: bool,
) -> Result<Option<Subjects>, sqlx::Error> {
    let roles = crate::routes::lead_parent_billing_role::current_roles(conn, lead_id).await?;
    load_subjects_with_roles(conn, lead_id, payer_draft, roles.as_ref()).await
}

pub(crate) async fn load_subjects_with_roles(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer_draft: bool,
    roles: Option<&crate::routes::lead_parent_billing_role::CurrentRoles>,
) -> Result<Option<Subjects>, sqlx::Error> {
    let (paying, receiving) = roles
        .map(|roles| (roles.paying.as_slice(), roles.receiving.as_slice()))
        .unwrap_or((&[], &[]));
    let guardian_pays = crate::risk::inputs::guardian_pays_sql!("$3");
    let guardian_receives = crate::risk::inputs::guardian_receives_sql!("$4");
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.country,
                  l.citizenships,
                  l.wizard_state ->> 'registration_country' AS registration_country,
                  g.habitual_residence_country,
                  d.payer_kind,
                  d.payer_type,
                  d.country AS payer_country,
                  d.citizenships AS payer_citizenships,
                  -- The payer's statement: sent answers only, unless the
                  -- payer form previews its own draft ($2).
                  CASE WHEN s.submitted_at IS NOT NULL OR $2 THEN s.country END
                      AS statement_country,
                  CASE WHEN s.submitted_at IS NOT NULL OR $2
                       THEN s.habitual_residence_country END
                      AS statement_habitual_residence_country,
                  CASE WHEN s.submitted_at IS NOT NULL OR $2 THEN s.citizenships END
                      AS statement_citizenships,
                  d.payer_representative_id,
                  pr.country AS representative_payer_country,
                  pr.citizenships AS representative_payer_citizenships,
                  hits.patient_confirmed,
                  hits.patient_open,
                  hits.payer_confirmed,
                  hits.payer_open,
                  hits.recipient_confirmed,
                  hits.recipient_open
           FROM leads l
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
           LEFT JOIN lead_payer_declarations d ON d.lead_id = l.id
           LEFT JOIN lead_payer_statements s ON s.lead_id = l.id
           -- A paying parent (2026-10-19) keeps the identity on the
           -- representative row, never on the declaration. The row is the
           -- fallback: the canonical identity (`lead_guardian_identity`)
           -- is read below.
           LEFT JOIN lead_representatives pr
                  ON d.payer_kind = 'representative'
                 AND pr.lead_id = l.id
                 AND pr.contact_id = d.payer_representative_id
           LEFT JOIN LATERAL (
               SELECT COUNT(*) FILTER (
                          WHERE h.subject_kind IN ('lead_patient', 'patient', 'lead_bank')
                            AND h.subject_ref <> 'payer-bank'
                            AND h.status = 'confirmed'
                      ) AS patient_confirmed,
                      COUNT(*) FILTER (
                          WHERE h.subject_kind IN ('lead_patient', 'patient', 'lead_bank')
                            AND h.subject_ref <> 'payer-bank'
                            AND h.status = 'open'
                      ) AS patient_open,
                      COUNT(*) FILTER (
                          WHERE (h.subject_kind IN ('lead_payer', 'payer_contact')
                                 OR (h.subject_kind = 'lead_bank' AND h.subject_ref = 'payer-bank')
                                 OR {guardian_pays})
                            AND h.status = 'confirmed'
                      ) AS payer_confirmed,
                      COUNT(*) FILTER (
                          WHERE (h.subject_kind IN ('lead_payer', 'payer_contact')
                                 OR (h.subject_kind = 'lead_bank' AND h.subject_ref = 'payer-bank')
                                 OR {guardian_pays})
                            AND h.status = 'open'
                      ) AS payer_open,
                      COUNT(*) FILTER (
                          WHERE (h.subject_kind = 'lead_recipient'
                                 OR ({guardian_receives} AND NOT {guardian_pays}))
                            AND h.status = 'confirmed'
                      ) AS recipient_confirmed,
                      COUNT(*) FILTER (
                          WHERE (h.subject_kind = 'lead_recipient'
                                 OR ({guardian_receives} AND NOT {guardian_pays}))
                            AND h.status = 'open'
                      ) AS recipient_open
               FROM sanctions_hits h
               -- A hit on the bank counts for whoever pays through it; a hit
               -- on the third-party invoice recipient who does not pay counts
               -- for the payer's side (owner decisions 2026-10-11), a payer
               -- contact staff named on the lead's order is a payer
               -- (2026-10-12). A minor's parent who pays is screened once, as
               -- the guardian with the payer role noted (2026-10-19), and one
               -- who receives the invoices counts for the recipient's side
               -- (owner 2026-11-02); a parent with neither is screened only.
               WHERE (h.lead_id = l.id
                      AND (h.subject_kind IN ('lead_patient', 'lead_payer', 'lead_bank',
                                              'lead_recipient', 'payer_contact')
                           OR {guardian_pays}
                           OR {guardian_receives}))
                  -- The patient record of a repeat intake or of the converted lead.
                  OR (h.subject_kind = 'patient'
                      AND h.patient_id IN (l.prospect_patient_id, l.converted_patient_id))
           ) hits ON true
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .bind(payer_draft)
    .bind(paying)
    .bind(receiving)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let list = |column: &str| {
        row.try_get::<Option<Vec<String>>, _>(column)
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    let count = |column: &str| {
        row.try_get::<Option<i64>, _>(column)
            .ok()
            .flatten()
            .unwrap_or(0)
    };
    let mut subjects = Subjects {
        patient_screening: Screening::from_counts(
            count("patient_confirmed"),
            count("patient_open"),
        ),
        payer_screening: Screening::from_counts(count("payer_confirmed"), count("payer_open")),
        recipient_screening: Screening::from_counts(
            count("recipient_confirmed"),
            count("recipient_open"),
        ),
        review_pending: count("patient_open") > 0
            || count("payer_open") > 0
            || count("recipient_open") > 0,
        ..Subjects::default()
    };
    push_text(&mut subjects.patient_residence, text("country"));
    push_text(
        &mut subjects.patient_residence,
        text("habitual_residence_country"),
    );
    push_all(
        &mut subjects.patient_citizenships,
        crate::services::citizenships::lead_citizenships(
            &list("citizenships"),
            text("registration_country").as_deref(),
        ),
    );
    if text("payer_kind").as_deref() == Some(lead_payer::PAYER_KIND_THIRD_PARTY) {
        let organisation = text("payer_type")
            .is_some_and(|payer_type| payer_type != lead_payer::PAYER_TYPE_PERSON);
        push_text(&mut subjects.payer_residence, text("payer_country"));
        push_text(&mut subjects.payer_residence, text("statement_country"));
        if !organisation {
            push_text(
                &mut subjects.payer_residence,
                text("statement_habitual_residence_country"),
            );
            push_all(&mut subjects.payer_citizenships, list("payer_citizenships"));
            push_all(
                &mut subjects.payer_citizenships,
                list("statement_citizenships"),
            );
        }
    } else if text("payer_kind").as_deref() == Some(lead_payer::PAYER_KIND_REPRESENTATIVE)
        && row
            .try_get::<Option<Uuid>, _>("payer_representative_id")
            .ok()
            .flatten()
            .is_some_and(|id| paying.contains(&id))
    {
        let payer_representative_id = row
            .try_get::<Option<Uuid>, _>("payer_representative_id")
            .ok()
            .flatten();
        let canonical = match payer_representative_id {
            Some(contact_id) => crate::services::lead_guardian_identity::load(conn, lead_id)
                .await?
                .into_iter()
                .find(|identity| identity.contact_id == Some(contact_id)),
            None => None,
        };
        match canonical {
            Some(identity) => {
                push_all(&mut subjects.payer_residence, identity.residences);
                push_all(&mut subjects.payer_citizenships, identity.citizenships);
            }
            None => {
                push_text(
                    &mut subjects.payer_residence,
                    text("representative_payer_country"),
                );
                push_all(
                    &mut subjects.payer_citizenships,
                    list("representative_payer_citizenships"),
                );
            }
        }
    }
    Ok(Some(subjects))
}

pub(crate) async fn enhanced_check_required_with_context(
    conn: &mut PgConnection,
    lead_id: Uuid,
    config: &crate::risk::RiskConfig,
    assessment: Option<&crate::risk::store::Assessment>,
    roles: Option<&crate::routes::lead_parent_billing_role::CurrentRoles>,
) -> Result<bool, sqlx::Error> {
    let level = assessment
        .filter(|assessment| assessment.started())
        .map_or(1, crate::risk::store::Assessment::level);
    if level >= 2 {
        return Ok(true);
    }
    let Some(subjects) = load_subjects_with_roles(conn, lead_id, false, roles).await? else {
        return Ok(false);
    };
    Ok(evaluate_with(&subjects, &config.list_2).required)
}

pub(crate) async fn enhanced_check_triggers(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<EnhancedCheck, sqlx::Error> {
    let Some(subjects) = load_subjects(conn, lead_id).await? else {
        return Ok(EnhancedCheck::default());
    };
    let config = crate::risk::store::load_config(conn).await?;
    let check = evaluate_with(&subjects, &config.list_2);
    let assessment = crate::risk::store::load(conn, lead_id)
        .await?
        .filter(crate::risk::store::Assessment::started);
    let level = assessment
        .as_ref()
        .map_or(1, crate::risk::store::Assessment::level);
    let mut check = with_risk_level(check, level);
    check.organisation_follow_up = crate::risk::store::block_open(conn, lead_id, "E").await?;
    Ok(check)
}

pub(crate) async fn payer_form_check(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<EnhancedCheck, sqlx::Error> {
    let Some(subjects) = load_subjects_with_payer_draft(conn, lead_id).await? else {
        return Ok(EnhancedCheck::default());
    };
    let config = crate::risk::store::load_config(conn).await?;
    let check = evaluate_with(&subjects, &config.list_2);
    let preview = crate::risk::store::payer_form_preview(conn, lead_id).await?;
    let mut check = with_risk_level(check, preview.level);
    check.organisation_follow_up = preview.organisation_follow_up;
    Ok(check)
}

pub(crate) fn with_risk_level(mut check: EnhancedCheck, level: i16) -> EnhancedCheck {
    if level >= 2 && !check.required {
        check.required = true;
        check.reasons.insert(0, REASON_RISK_ASSESSMENT);
    }
    check
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": code, "code": code, "message": message})),
    )
        .into_response()
}

fn database_error(error: sqlx::Error) -> Response {
    tracing::error!(%error, "load lead enhanced check");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error": "Internal Server Error", "message": "Failed to load the enhanced check"})),
    )
        .into_response()
}

async fn get_enhanced_check(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        );
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => return database_error(error),
    };
    match load_subjects(&mut conn, lead_id).await {
        Ok(Some(_)) => match enhanced_check_triggers(&mut conn, lead_id).await {
            Ok(check) => Json(check.to_json()).into_response(),
            Err(error) => database_error(error),
        },
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found", "Lead not found"),
        Err(error) => database_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_staff_who_edit_leads_carry_out_the_check() {
        assert_eq!(reviewer_roles(), ["ceo", "patient_manager", "sales"]);
    }

    fn codes(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn check(subjects: Subjects) -> (bool, Vec<&'static str>) {
        let check = evaluate(&subjects);
        (check.required, check.reasons)
    }

    #[test]
    fn nothing_on_the_black_list_needs_no_check() {
        assert_eq!(
            check(Subjects {
                patient_residence: codes(&["DE"]),
                patient_citizenships: codes(&["UA", "PL"]),
                payer_residence: codes(&["AT"]),
                payer_citizenships: codes(&["AT"]),
                ..Subjects::default()
            }),
            (false, vec![])
        );
    }

    #[test]
    fn each_trigger_alone_requires_the_check() {
        let cases: [(Subjects, &str); 7] = [
            (
                Subjects {
                    patient_residence: codes(&["IR"]),
                    ..Subjects::default()
                },
                REASON_PATIENT_RESIDENCE_BLACKLIST,
            ),
            (
                Subjects {
                    patient_citizenships: codes(&["DE", "KP"]),
                    ..Subjects::default()
                },
                REASON_PATIENT_CITIZENSHIP_BLACKLIST,
            ),
            (
                Subjects {
                    payer_residence: codes(&["MM"]),
                    ..Subjects::default()
                },
                REASON_PAYER_RESIDENCE_BLACKLIST,
            ),
            (
                Subjects {
                    payer_citizenships: codes(&["IR"]),
                    ..Subjects::default()
                },
                REASON_PAYER_CITIZENSHIP_BLACKLIST,
            ),
            (
                Subjects {
                    patient_screening: Screening::Confirmed,
                    ..Subjects::default()
                },
                REASON_PATIENT_SANCTIONED,
            ),
            (
                Subjects {
                    payer_screening: Screening::Confirmed,
                    ..Subjects::default()
                },
                REASON_PAYER_SANCTIONED,
            ),
            (
                Subjects {
                    recipient_screening: Screening::Confirmed,
                    ..Subjects::default()
                },
                REASON_RECIPIENT_SANCTIONED,
            ),
        ];
        for (subjects, reason) in cases {
            assert_eq!(check(subjects), (true, vec![reason]), "{reason}");
        }
    }

    #[test]
    fn a_russian_citizen_or_residence_needs_no_check() {
        assert_eq!(
            check(Subjects {
                patient_residence: codes(&["RU", "Russland"]),
                patient_citizenships: codes(&["RU", "SY"]),
                payer_residence: codes(&["VE"]),
                payer_citizenships: codes(&["RU"]),
                ..Subjects::default()
            }),
            (false, vec![])
        );
    }

    #[test]
    fn a_pep_alone_needs_no_check() {
        assert_eq!(check(Subjects::default()), (false, vec![]));
    }

    #[test]
    fn an_open_match_is_reported_but_needs_no_check() {
        let pending = Subjects {
            patient_screening: Screening::ReviewPending,
            review_pending: true,
            ..Subjects::default()
        };
        assert_eq!(
            check(pending),
            (false, vec![REASON_SANCTIONS_REVIEW_PENDING])
        );
        let confirmed = Subjects {
            payer_screening: Screening::Confirmed,
            patient_screening: Screening::ReviewPending,
            review_pending: true,
            ..Subjects::default()
        };
        assert_eq!(
            check(confirmed),
            (
                true,
                vec![REASON_PAYER_SANCTIONED, REASON_SANCTIONS_REVIEW_PENDING]
            )
        );
    }

    #[test]
    fn a_confirmed_match_requires_the_check() {
        assert_eq!(
            Screening::from_counts(1, 0),
            Screening::Confirmed,
            "confirmed"
        );
        assert_eq!(Screening::from_counts(1, 2), Screening::Confirmed);
        assert_eq!(Screening::from_counts(0, 2), Screening::ReviewPending);
        assert_eq!(Screening::from_counts(0, 0), Screening::Clear);
        assert_eq!(
            check(Subjects {
                patient_screening: Screening::from_counts(1, 0),
                ..Subjects::default()
            }),
            (true, vec![REASON_PATIENT_SANCTIONED])
        );
    }

    #[test]
    fn names_of_older_rows_and_the_order_of_the_reasons() {
        let all = evaluate(&Subjects {
            patient_residence: codes(&["Iran"]),
            patient_citizenships: codes(&["Nordkorea"]),
            payer_residence: codes(&["Myanmar/Birma"]),
            payer_citizenships: codes(&["ir"]),
            patient_screening: Screening::Confirmed,
            payer_screening: Screening::Confirmed,
            recipient_screening: Screening::Confirmed,
            review_pending: false,
        });
        assert!(all.required);
        assert_eq!(
            all.reasons,
            [
                REASON_PATIENT_RESIDENCE_BLACKLIST,
                REASON_PATIENT_CITIZENSHIP_BLACKLIST,
                REASON_PAYER_RESIDENCE_BLACKLIST,
                REASON_PAYER_CITIZENSHIP_BLACKLIST,
                REASON_PATIENT_SANCTIONED,
                REASON_PAYER_SANCTIONED,
                REASON_RECIPIENT_SANCTIONED,
            ]
        );
        assert_eq!(all.countries, ["IR", "KP", "MM"]);
        assert_eq!(
            all.to_json(),
            json!({
                "required": true,
                "reasons": all.reasons,
                "countries": ["IR", "KP", "MM"],
            })
        );
    }

    #[test]
    fn a_stored_level_two_requires_the_check_too() {
        let none = with_risk_level(EnhancedCheck::default(), 2);
        assert!(none.required);
        assert_eq!(none.reasons, vec![REASON_RISK_ASSESSMENT]);
        assert_eq!(
            with_risk_level(EnhancedCheck::default(), 1),
            EnhancedCheck::default()
        );
        let black_list = evaluate(&Subjects {
            patient_residence: codes(&["IR"]),
            ..Subjects::default()
        });
        assert_eq!(with_risk_level(black_list.clone(), 3), black_list);
        let pending = with_risk_level(
            EnhancedCheck {
                reasons: vec![REASON_SANCTIONS_REVIEW_PENDING],
                ..EnhancedCheck::default()
            },
            3,
        );
        assert!(pending.required);
        assert_eq!(
            pending.reasons,
            vec![REASON_RISK_ASSESSMENT, REASON_SANCTIONS_REVIEW_PENDING]
        );
    }

    #[test]
    fn the_black_list_is_north_korea_iran_and_myanmar() {
        assert_eq!(BLACK_LIST_COUNTRY_CODES, ["KP", "IR", "MM"]);
        for value in ["KP", "ir", " MM ", "Iran", "north korea", "Burma", "Birma"] {
            assert!(black_list_code(value).is_some(), "{value}");
        }
        for value in ["", "RU", "DE", "Syria", "Atlantis"] {
            assert!(black_list_code(value).is_none(), "{value}");
        }
    }

    #[test]
    fn the_default_black_list_is_list_two_of_the_risk_configuration() {
        let mut configured = crate::risk::RiskConfig::default().list_2;
        configured.sort();
        let mut default = default_black_list();
        default.sort();
        assert_eq!(configured, default);
    }

    #[test]
    fn the_rule_follows_the_configured_black_list() {
        let subjects = Subjects {
            patient_citizenships: codes(&["SY"]),
            payer_residence: codes(&["Iran"]),
            ..Subjects::default()
        };
        let configured = codes(&["KP", "SY"]);
        let check = evaluate_with(&subjects, &configured);
        assert!(check.required);
        assert_eq!(check.reasons, vec![REASON_PATIENT_CITIZENSHIP_BLACKLIST]);
        assert_eq!(check.countries, ["SY"]);
        assert!(!evaluate_with(&subjects, &[]).required);
    }
}
