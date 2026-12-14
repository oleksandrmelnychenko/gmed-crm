pub(crate) mod cabinet;
pub(crate) mod gate;
pub(crate) mod inputs;
pub(crate) mod store;

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::sanctions::normalize::country_code;

pub const CONFIG_SETTING: &str = "risk_assessment_config";

pub const SUBJECT_PATIENT: &str = "patient";
pub const SUBJECT_PAYER: &str = "payer";
pub const SUBJECT_REPRESENTATIVE: &str = "representative";

pub const VARIANT_LIST_1: &str = "list_1";
pub const VARIANT_LIST_2: &str = "list_2";
pub const VARIANT_RECIPIENT: &str = "recipient";

pub const TRIGGER_KEYS: [&str; 14] = [
    "T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8", "T9", "T12", "T13", "T14", "T15", "T16",
];

pub const RETIRED_TRIGGERS: [&str; 2] = ["T10", "T11"];

pub const BLOCKS: [&str; 13] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "R",
];

pub const FAMILY_RELATIONSHIP_KINDS: [&str; 3] = ["spouse", "parent", "child"];

pub fn patient_country_follow_up(key: &str, subject: &str) -> bool {
    subject == SUBJECT_PATIENT && matches!(key, "T1" | "T2" | "T3")
}

pub fn representative_country_follow_up(key: &str, subject: &str) -> bool {
    subject == SUBJECT_REPRESENTATIVE && matches!(key, "T1" | "T2")
}

pub fn country_follow_up(key: &str, subject: &str) -> bool {
    patient_country_follow_up(key, subject) || representative_country_follow_up(key, subject)
}

pub(crate) fn country_preview_triggers(inputs: &Inputs, config: &RiskConfig) -> Vec<Sticky> {
    let mut live = evaluate(inputs, config);
    if !live
        .iter()
        .any(|trigger| country_follow_up(trigger.key, trigger.subject))
    {
        return Vec::new();
    }
    live.retain(|trigger| {
        country_follow_up(trigger.key, trigger.subject)
            || (matches!(trigger.subject, SUBJECT_PATIENT | SUBJECT_REPRESENTATIVE)
                && matches!(trigger.key, "T14" | "T15"))
    });
    merge(&[], &live, Utc::now(), &[]).triggers
}

pub fn trigger_blocks(key: &str) -> &'static [&'static str] {
    match key {
        "T1" | "T2" | "T3" => &["F"],
        "T4" => &["A", "B", "C", "D"],
        "T5" => &["A", "B"],
        "T6" => &["A", "C"],
        "T7" => &["E"],
        "T8" => &["A", "C"],
        "T9" => &["C"],
        "T12" => &["I"],
        "T13" => &["G"],
        "T14" => &["H"],
        "T15" => &["J"],
        _ => &[],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TriggerPoints {
    Single(i32),
    PerList([i32; 2]),
}

impl TriggerPoints {
    fn for_variant(self, variant: Option<&str>) -> i32 {
        match (self, variant) {
            (TriggerPoints::Single(points), _) => points,
            (TriggerPoints::PerList([_, second]), Some(VARIANT_LIST_2)) => second,
            (TriggerPoints::PerList([first, _]), _) => first,
        }
    }

    fn values(self) -> Vec<i32> {
        match self {
            TriggerPoints::Single(points) => vec![points],
            TriggerPoints::PerList(points) => points.to_vec(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RiskConfig {
    pub version: i32,
    pub list_1: Vec<String>,
    pub list_2: Vec<String>,
    pub points: BTreeMap<String, TriggerPoints>,
    pub knockout: Vec<String>,
    pub level_2_from: i32,
    pub level_3_from: i32,
    pub level_2_blocks_automatic: bool,
    #[serde(default)]
    pub reviewers: Vec<Uuid>,
}

fn codes(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

impl Default for RiskConfig {
    fn default() -> Self {
        let mut points = BTreeMap::new();
        for (key, value) in [
            ("T1", TriggerPoints::PerList([2, 4])),
            ("T2", TriggerPoints::PerList([2, 4])),
            ("T3", TriggerPoints::Single(1)),
            ("T4", TriggerPoints::Single(1)),
            ("T5", TriggerPoints::Single(2)),
            ("T6", TriggerPoints::PerList([2, 4])),
            ("T7", TriggerPoints::Single(1)),
            ("T8", TriggerPoints::Single(2)),
            ("T9", TriggerPoints::Single(3)),
            ("T12", TriggerPoints::Single(2)),
            ("T13", TriggerPoints::Single(1)),
        ] {
            points.insert(key.to_string(), value);
        }
        RiskConfig {
            version: 1,
            list_1: codes(&[
                "AF", "AO", "BO", "CD", "CI", "CM", "DZ", "HT", "KE", "LA", "LB", "MC", "NA", "NP",
                "RU", "SS", "SY", "TT", "VE", "VG", "VN", "VU", "YE",
            ]),
            list_2: codes(&["IR", "KP", "MM"]),
            points,
            knockout: codes(&["T14", "T15", "T16"]),
            level_2_from: 4,
            level_3_from: 9,
            level_2_blocks_automatic: true,
            reviewers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub field: &'static str,
    pub message: &'static str,
}

fn config_error(field: &'static str, message: &'static str) -> ConfigError {
    ConfigError { field, message }
}

fn normalized_codes(values: &[String], field: &'static str) -> Result<Vec<String>, ConfigError> {
    crate::sanctions::policy::normalize_country_list(values)
        .map_err(|_| config_error(field, "Countries must be ISO 3166-1 alpha-2 codes"))
}

impl RiskConfig {
    pub fn points_for(&self, key: &str, variant: Option<&str>) -> i32 {
        self.points
            .get(key)
            .map(|points| points.for_variant(variant))
            .unwrap_or(0)
    }

    pub fn is_knockout(&self, key: &str) -> bool {
        self.knockout.iter().any(|known| known == key)
    }

    pub fn list_of(&self, value: &str) -> Option<&'static str> {
        let code = country_value_code(value)?;
        if self.list_2.contains(&code) {
            Some(VARIANT_LIST_2)
        } else if self.list_1.contains(&code) {
            Some(VARIANT_LIST_1)
        } else {
            None
        }
    }

    pub fn validated(mut self) -> Result<Self, ConfigError> {
        self.points
            .retain(|key, _| !RETIRED_TRIGGERS.contains(&key.as_str()));
        self.knockout
            .retain(|key| !RETIRED_TRIGGERS.contains(&key.as_str()));
        self.list_1 = normalized_codes(&self.list_1, "list_1")?;
        self.list_2 = normalized_codes(&self.list_2, "list_2")?;
        let list_2 = self.list_2.clone();
        self.list_1.retain(|code| !list_2.contains(code));
        for (key, points) in &self.points {
            if !TRIGGER_KEYS.contains(&key.as_str()) {
                return Err(config_error("points", "Unknown trigger key"));
            }
            if points
                .values()
                .iter()
                .any(|value| !(0..=20).contains(value))
            {
                return Err(config_error("points", "Points must be between 0 and 20"));
            }
        }
        for key in &self.knockout {
            if !TRIGGER_KEYS.contains(&key.as_str()) {
                return Err(config_error("knockout", "Unknown trigger key"));
            }
        }
        self.knockout.sort_by_key(|key| trigger_order(key));
        self.knockout.dedup();
        if !(self.level_2_from > 0 && self.level_2_from < self.level_3_from) {
            return Err(config_error(
                "level_2_from",
                "Level bounds must be 0 < level_2_from < level_3_from",
            ));
        }
        if self.level_3_from > 1_000 {
            return Err(config_error("level_3_from", "Level bound is too high"));
        }
        if self.version < 1 {
            self.version = 1;
        }
        self.reviewers.sort();
        self.reviewers.dedup();
        Ok(self)
    }

    pub fn from_setting(value: Option<Value>) -> Self {
        value
            .and_then(|value| serde_json::from_value::<RiskConfig>(value).ok())
            .and_then(|config| config.validated().ok())
            .unwrap_or_default()
    }
}

pub fn country_value_code(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    country_code(trimmed).or_else(|| {
        match trimmed.to_lowercase().as_str() {
            "birma" | "myanmar/birma" => Some("MM"),
            "demokratische volksrepublik korea" => Some("KP"),
            "islamische republik iran" => Some("IR"),
            _ => None,
        }
        .map(str::to_string)
    })
}

pub fn trigger_order(key: &str) -> usize {
    TRIGGER_KEYS
        .iter()
        .position(|known| *known == key)
        .unwrap_or(TRIGGER_KEYS.len())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepresentativeInputs {
    pub id: Uuid,
    pub name: String,
    pub citizenships: Vec<String>,
    pub residences: Vec<String>,
    pub fields: Value,
    pub identity_fingerprint: String,
    pub legacy_identity_fingerprint: String,
}

impl RepresentativeInputs {
    pub fn country_questions(&self, config: &RiskConfig) -> bool {
        self.citizenships
            .iter()
            .chain(&self.residences)
            .any(|country| config.list_of(country).is_some())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inputs {
    pub representatives: Vec<RepresentativeInputs>,
    pub patient_citizenships: Vec<String>,
    pub former_citizenships: Vec<String>,
    pub patient_residences: Vec<String>,
    pub third_party: bool,
    pub payer_type: Option<String>,
    pub relationship_kind: Option<String>,
    pub payer_citizenships: Vec<String>,
    pub payer_residences: Vec<String>,
    pub via_third_party_person: bool,
    pub order_payers: usize,
    pub payment_method: Option<String>,
    pub identity_document_on_file: bool,
    pub id_document_unreadable: bool,
    pub id_valid_until: Option<NaiveDate>,
    pub minor: bool,
    pub has_representative: bool,
    pub under_guardianship: bool,
    pub minor_not_by_parents: bool,
    pub patient_pep: bool,
    pub payer_pep: bool,
    pub patient_sanctions_links: bool,
    pub payer_sanctions_links: bool,
    pub patient_hit: bool,
    pub payer_hit: bool,
    pub recipient_hit_only: bool,
    pub confirmed_hit_patient: bool,
    pub confirmed_hit_payer: bool,
    pub today: Option<NaiveDate>,
    pub pending_unsent: Vec<(&'static str, &'static str)>,
}

impl Inputs {
    pub fn pending(&self, key: &str, subject: &str) -> bool {
        self.pending_unsent
            .iter()
            .any(|(pending_key, pending_subject)| {
                *pending_key == key && *pending_subject == subject
            })
    }

    pub fn sent_evaluation(&self, config: &RiskConfig) -> Vec<Fired> {
        let mut fired = evaluate(self, config);
        fired.retain(|fired| !self.pending(fired.key, fired.subject));
        fired
    }

    fn payer_is_person(&self) -> bool {
        self.payer_type
            .as_deref()
            .is_none_or(|kind| kind == crate::routes::lead_payer::PAYER_TYPE_PERSON)
    }

    pub fn who_pays(&self) -> &'static str {
        if self.third_party {
            SUBJECT_PAYER
        } else {
            SUBJECT_PATIENT
        }
    }

    pub fn identity_issue(&self) -> bool {
        !self.identity_document_on_file
            || self.id_document_unreadable
            || matches!(
                (self.id_valid_until, self.today),
                (Some(valid_until), Some(today)) if valid_until < today
            )
    }

    pub fn t16_kept_for(&self) -> Vec<&'static str> {
        let mut kept = Vec::new();
        if self.confirmed_hit_patient {
            kept.push(SUBJECT_PATIENT);
        }
        if self.confirmed_hit_payer {
            kept.push(SUBJECT_PAYER);
        }
        kept
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fired {
    pub key: &'static str,
    pub subject: &'static str,
    pub variant: Option<&'static str>,
    pub points: i32,
    pub knockout: bool,
    pub representative_id: Option<Uuid>,
}

fn highest_list(config: &RiskConfig, values: &[String]) -> Option<&'static str> {
    let lists: Vec<&'static str> = values
        .iter()
        .filter_map(|value| config.list_of(value))
        .collect();
    if lists.contains(&VARIANT_LIST_2) {
        Some(VARIANT_LIST_2)
    } else if lists.contains(&VARIANT_LIST_1) {
        Some(VARIANT_LIST_1)
    } else {
        None
    }
}

pub fn evaluate(inputs: &Inputs, config: &RiskConfig) -> Vec<Fired> {
    let mut fired: Vec<Fired> = Vec::new();
    let mut fire = |key: &'static str,
                    subject: &'static str,
                    variant: Option<&'static str>,
                    representative_id: Option<Uuid>| {
        fired.push(Fired {
            key,
            subject,
            variant,
            points: config.points_for(key, variant),
            knockout: config.is_knockout(key),
            representative_id,
        });
    };
    let representative = |fires: &dyn Fn(&RepresentativeInputs) -> bool| -> Option<Uuid> {
        inputs
            .representatives
            .iter()
            .find(|person| fires(person))
            .map(|person| person.id)
    };
    if let Some(list) = highest_list(config, &inputs.patient_citizenships) {
        fire("T1", SUBJECT_PATIENT, Some(list), None);
    }
    if let Some(list) = highest_list(config, &inputs.patient_residences) {
        fire("T2", SUBJECT_PATIENT, Some(list), None);
    }
    let representative_citizenships: Vec<String> = inputs
        .representatives
        .iter()
        .flat_map(|person| person.citizenships.iter().cloned())
        .collect();
    let representative_residences: Vec<String> = inputs
        .representatives
        .iter()
        .flat_map(|person| person.residences.iter().cloned())
        .collect();
    if let Some(list) = highest_list(config, &representative_citizenships) {
        let person =
            representative(&|person| highest_list(config, &person.citizenships) == Some(list));
        fire("T1", SUBJECT_REPRESENTATIVE, Some(list), person);
    }
    if let Some(list) = highest_list(config, &representative_residences) {
        let person =
            representative(&|person| highest_list(config, &person.residences) == Some(list));
        fire("T2", SUBJECT_REPRESENTATIVE, Some(list), person);
    }
    let mut all_citizenships: Vec<String> = Vec::new();
    for value in inputs
        .patient_citizenships
        .iter()
        .chain(inputs.former_citizenships.iter())
    {
        let code = country_value_code(value).unwrap_or_else(|| value.trim().to_uppercase());
        if !code.is_empty() && !all_citizenships.contains(&code) {
            all_citizenships.push(code);
        }
    }
    if all_citizenships.len() >= 2 && highest_list(config, &all_citizenships).is_some() {
        fire("T3", SUBJECT_PATIENT, None, None);
    }
    if inputs.third_party {
        let parent_pays =
            inputs.payer_is_person() && inputs.relationship_kind.as_deref() == Some("parent");
        if !parent_pays {
            fire("T4", SUBJECT_PAYER, None, None);
        }
        if inputs.payer_is_person()
            && inputs
                .relationship_kind
                .as_deref()
                .is_some_and(|kind| !FAMILY_RELATIONSHIP_KINDS.contains(&kind))
        {
            fire("T5", SUBJECT_PAYER, None, None);
        }
        let mut payer_countries = inputs.payer_residences.clone();
        if inputs.payer_is_person() {
            payer_countries.extend(inputs.payer_citizenships.iter().cloned());
        }
        if let Some(list) = highest_list(config, &payer_countries) {
            fire("T6", SUBJECT_PAYER, Some(list), None);
        }
        if !inputs.payer_is_person() {
            fire("T7", SUBJECT_PAYER, None, None);
        }
    }
    let who_pays = inputs.who_pays();
    if inputs.via_third_party_person || inputs.order_payers >= 2 {
        fire("T8", who_pays, None, None);
    }
    if matches!(inputs.payment_method.as_deref(), Some("cash" | "crypto")) {
        fire("T9", who_pays, None, None);
    }
    if inputs.identity_issue() {
        fire("T12", SUBJECT_PATIENT, None, None);
    }
    let represented_by_others = if inputs.minor {
        inputs.minor_not_by_parents
    } else {
        inputs.has_representative
    };
    if represented_by_others || inputs.under_guardianship {
        fire("T13", SUBJECT_PATIENT, None, None);
    }
    if inputs.patient_pep {
        fire("T14", SUBJECT_PATIENT, None, None);
    }
    if inputs.payer_pep {
        fire("T14", SUBJECT_PAYER, None, None);
    }
    if let Some(person) = representative(&|person| {
        person.fields["pep_self"] == true || person.fields["pep_related"] == true
    }) {
        fire("T14", SUBJECT_REPRESENTATIVE, None, Some(person));
    }
    if inputs.patient_sanctions_links {
        fire("T15", SUBJECT_PATIENT, None, None);
    }
    if inputs.payer_sanctions_links {
        fire("T15", SUBJECT_PAYER, None, None);
    }
    if let Some(person) = representative(&|person| person.fields["sanctions_links"] == true) {
        fire("T15", SUBJECT_REPRESENTATIVE, None, Some(person));
    }
    if inputs.patient_hit {
        fire("T16", SUBJECT_PATIENT, None, None);
    }
    if inputs.payer_hit {
        fire(
            "T16",
            SUBJECT_PAYER,
            inputs.recipient_hit_only.then_some(VARIANT_RECIPIENT),
            None,
        );
    }
    fired
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticky {
    pub key: String,
    pub subject: String,
    pub variant: Option<String>,
    pub points: i32,
    #[serde(default)]
    pub knockout: bool,
    pub first_fired_at: DateTime<Utc>,
    pub last_fired_at: DateTime<Utc>,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inactive_since: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub representative_id: Option<Uuid>,
}

impl Sticky {
    fn same(&self, fired: &Fired) -> bool {
        self.key == fired.key && self.subject == fired.subject
    }
}

pub fn cap_to_config(stored: &[Sticky], config: &RiskConfig) -> Vec<Sticky> {
    stored
        .iter()
        .cloned()
        .map(|mut entry| {
            if let Some(max) = config
                .points
                .get(&entry.key)
                .and_then(|points| points.values().into_iter().max())
            {
                entry.points = entry.points.min(max);
            }
            entry
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub triggers: Vec<Sticky>,
    pub raised: bool,
    pub withdrawn: Vec<String>,
}

fn withdrawable(entry: &Sticky, t16_kept_for: &[&str]) -> bool {
    RETIRED_TRIGGERS.contains(&entry.key.as_str())
        || matches!(entry.key.as_str(), "T12" | "T13")
        || (entry.key == "T16" && !t16_kept_for.contains(&entry.subject.as_str()))
}

pub fn merge(
    stored: &[Sticky],
    live: &[Fired],
    now: DateTime<Utc>,
    t16_kept_for: &[&str],
) -> Merged {
    merge_pending(stored, live, now, t16_kept_for, &[])
}

pub fn merge_pending(
    stored: &[Sticky],
    live: &[Fired],
    now: DateTime<Utc>,
    t16_kept_for: &[&str],
    pending: &[(&'static str, &'static str)],
) -> Merged {
    let mut merged = Merged::default();
    for entry in stored {
        let mut entry = entry.clone();
        if pending
            .iter()
            .any(|(key, subject)| entry.key == *key && entry.subject == *subject)
        {
            merged.triggers.push(entry);
            continue;
        }
        match live.iter().find(|fired| entry.same(fired)) {
            Some(fired) => {
                entry.active = true;
                entry.inactive_since = None;
                entry.last_fired_at = now;
                entry.knockout = entry.knockout || fired.knockout;
                if fired.representative_id.is_some() {
                    entry.representative_id = fired.representative_id;
                }
                if fired.points > entry.points {
                    entry.points = fired.points;
                    entry.variant = fired.variant.map(str::to_string);
                    merged.raised = true;
                } else if entry.key == "T16" || (entry.variant.is_none() && fired.variant.is_some())
                {
                    entry.variant = fired.variant.map(str::to_string);
                }
            }
            None if withdrawable(&entry, t16_kept_for) => {
                merged.withdrawn.push(entry.key.clone());
                continue;
            }
            None => {
                if entry.active {
                    entry.inactive_since = Some(now);
                }
                entry.active = false;
            }
        }
        merged.triggers.push(entry);
    }
    for fired in live {
        if merged.triggers.iter().any(|entry| {
            entry.same(fired) || (entry.key == fired.key && entry.subject == fired.subject)
        }) {
            continue;
        }
        merged.triggers.push(Sticky {
            key: fired.key.to_string(),
            subject: fired.subject.to_string(),
            variant: fired.variant.map(str::to_string),
            points: fired.points,
            knockout: fired.knockout,
            first_fired_at: now,
            last_fired_at: now,
            active: true,
            inactive_since: None,
            representative_id: fired.representative_id,
        });
        merged.raised = true;
    }
    merged.triggers.sort_by(|left, right| {
        (trigger_order(&left.key), &left.subject).cmp(&(trigger_order(&right.key), &right.subject))
    });
    merged
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Score {
    pub patient_points: i32,
    pub payer_points: i32,
    pub points: i32,
    pub knockout: bool,
    pub level: i16,
}

pub fn score(triggers: &[Sticky], config: &RiskConfig) -> Score {
    let mut score = Score::default();
    for trigger in triggers {
        if trigger.subject == SUBJECT_PAYER {
            score.payer_points += trigger.points;
        } else {
            score.patient_points += trigger.points;
        }
        if trigger.knockout || config.is_knockout(&trigger.key) {
            score.knockout = true;
        }
    }
    score.points = score.patient_points.max(score.payer_points);
    score.level = if score.knockout || score.points >= config.level_3_from {
        3
    } else if score.points >= config.level_2_from {
        2
    } else {
        1
    };
    score
}

pub fn score_fired(fired: &[Fired], config: &RiskConfig) -> Score {
    let now = Utc::now();
    let triggers: Vec<Sticky> = merge(&[], fired, now, &[]).triggers;
    score(&triggers, config)
}

pub fn fingerprint(triggers: &[Sticky]) -> String {
    let mut parts: Vec<String> = triggers
        .iter()
        .map(|trigger| format!("{}:{}:{}", trigger.key, trigger.subject, trigger.points))
        .collect();
    parts.sort();
    parts.join(",")
}

pub fn within_release(current: &str, released: &str) -> bool {
    let released: Vec<&str> = released
        .split(',')
        .filter(|part| !part.is_empty())
        .collect();
    current
        .split(',')
        .filter(|part| !part.is_empty())
        .all(|part| released.contains(&part))
}

pub fn blocks_of(triggers: &[Sticky]) -> Vec<&'static str> {
    BLOCKS
        .iter()
        .copied()
        .filter(|block| {
            triggers.iter().any(|trigger| {
                if trigger.subject == SUBJECT_REPRESENTATIVE {
                    return *block == "R"
                        && matches!(trigger.key.as_str(), "T1" | "T2" | "T14" | "T15");
                }
                trigger_blocks(&trigger.key).contains(block)
                    && !(matches!(*block, "H" | "J") && trigger.subject != SUBJECT_PATIENT)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lowered_rule_caps_stored_points_and_corrected_data_does_not() {
        let now = Utc::now();
        let stored = |key: &str, points: i32| Sticky {
            key: key.to_string(),
            subject: SUBJECT_PATIENT.to_string(),
            variant: None,
            points,
            knockout: false,
            first_fired_at: now,
            last_fired_at: now,
            active: true,
            inactive_since: None,
            representative_id: None,
        };
        let config = RiskConfig::default();
        let capped = cap_to_config(&[stored("T9", 4), stored("T10", 7)], &config);
        assert_eq!(capped[0].points, 3);
        assert_eq!(capped[1].points, 7);
        let merged = merge(&capped, &[], now, &[]);
        assert_eq!(score(&merged.triggers, &config).level, 1);
        assert_eq!(
            merged
                .triggers
                .iter()
                .find(|t| t.key == "T9")
                .unwrap()
                .points,
            3
        );
    }

    fn config() -> RiskConfig {
        RiskConfig::default()
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 7).unwrap()
    }

    fn clean() -> Inputs {
        Inputs {
            patient_citizenships: vec!["DE".into()],
            patient_residences: vec!["DE".into()],
            identity_document_on_file: true,
            today: Some(today()),
            ..Inputs::default()
        }
    }

    fn keys(fired: &[Fired]) -> Vec<(&'static str, &'static str, Option<&'static str>, i32)> {
        fired
            .iter()
            .map(|fired| (fired.key, fired.subject, fired.variant, fired.points))
            .collect()
    }

    fn fire(inputs: Inputs) -> Vec<(&'static str, &'static str, Option<&'static str>, i32)> {
        keys(&evaluate(&inputs, &config()))
    }

    fn third_party_person(kind: &str) -> Inputs {
        Inputs {
            third_party: true,
            payer_type: Some("person".into()),
            relationship_kind: Some(kind.into()),
            payer_citizenships: vec!["DE".into()],
            payer_residences: vec!["DE".into()],
            ..clean()
        }
    }

    #[test]
    fn a_clean_lead_fires_nothing() {
        assert!(fire(clean()).is_empty());
        assert_eq!(score_fired(&[], &config()).level, 1);
    }

    #[test]
    fn an_unsent_answer_changes_nothing() {
        let now = Utc::now();
        let unsent = Inputs {
            patient_sanctions_links: true,
            pending_unsent: vec![("T15", SUBJECT_PATIENT), ("T14", SUBJECT_PATIENT)],
            ..clean()
        };
        assert!(unsent.sent_evaluation(&config()).is_empty());
        let merged = merge_pending(
            &[],
            &unsent.sent_evaluation(&config()),
            now,
            &[],
            &unsent.pending_unsent,
        );
        assert!(merged.triggers.is_empty() && !merged.raised);
        let sent = Inputs {
            patient_sanctions_links: true,
            ..clean()
        };
        let stored = merge(&[], &evaluate(&sent, &config()), now, &[]).triggers;
        let corrected = Inputs {
            pending_unsent: vec![("T15", SUBJECT_PATIENT)],
            ..clean()
        };
        let later = now + chrono::Duration::seconds(5);
        let kept = merge_pending(
            &stored,
            &corrected.sent_evaluation(&config()),
            later,
            &[],
            &corrected.pending_unsent,
        );
        assert_eq!(kept.triggers, stored);
        let sent_no = merge(&stored, &evaluate(&clean(), &config()), later, &[]);
        assert_eq!(sent_no.triggers.len(), 1);
        assert!(!sent_no.triggers[0].active);
    }

    #[test]
    fn country_triggers_have_two_variants_and_list_2_wins() {
        assert_eq!(
            fire(Inputs {
                patient_citizenships: vec!["RU".into()],
                ..clean()
            }),
            vec![("T1", "patient", Some("list_1"), 2)]
        );
        assert_eq!(
            fire(Inputs {
                patient_citizenships: vec!["SY".into(), "IR".into()],
                ..clean()
            }),
            vec![
                ("T1", "patient", Some("list_2"), 4),
                ("T3", "patient", None, 1)
            ]
        );
        assert_eq!(
            fire(Inputs {
                patient_residences: vec!["DE".into(), "Iran".into()],
                ..clean()
            }),
            vec![("T2", "patient", Some("list_2"), 4)]
        );
        let mut both = config();
        both.list_1.push("IR".into());
        let both = both.validated().unwrap();
        assert!(!both.list_1.contains(&"IR".to_string()));
        assert_eq!(both.list_of("ir"), Some(VARIANT_LIST_2));
    }

    #[test]
    fn t3_needs_two_citizenships_one_listed_also_a_former_one() {
        assert_eq!(
            fire(Inputs {
                patient_citizenships: vec!["DE".into(), "UA".into()],
                ..clean()
            }),
            vec![]
        );
        assert_eq!(
            fire(Inputs {
                patient_citizenships: vec!["DE".into()],
                former_citizenships: vec!["SY".into()],
                ..clean()
            }),
            vec![("T3", "patient", None, 1)]
        );
    }

    #[test]
    fn each_payer_trigger_alone() {
        assert_eq!(
            fire(third_party_person("friend")),
            vec![("T4", "payer", None, 1), ("T5", "payer", None, 2)]
        );
        assert_eq!(fire(third_party_person("parent")), vec![]);
        for family in ["spouse", "child"] {
            assert_eq!(
                fire(third_party_person(family)),
                vec![("T4", "payer", None, 1)],
                "{family}"
            );
        }
        for other in ["sibling", "grandparent", "relative", "other"] {
            assert!(
                fire(third_party_person(other)).contains(&("T5", "payer", None, 2)),
                "{other}"
            );
        }
        assert!(
            fire(Inputs {
                payer_citizenships: vec!["VE".into()],
                ..third_party_person("spouse")
            })
            .contains(&("T6", "payer", Some("list_1"), 2))
        );
        assert!(
            fire(Inputs {
                payer_residences: vec!["KP".into()],
                ..third_party_person("spouse")
            })
            .contains(&("T6", "payer", Some("list_2"), 4))
        );
        for kind in ["company", "organisation", "insurance"] {
            let fired = fire(Inputs {
                third_party: true,
                payer_type: Some(kind.into()),
                payer_citizenships: vec!["IR".into()],
                ..clean()
            });
            assert_eq!(
                fired,
                vec![("T4", "payer", None, 1), ("T7", "payer", None, 1)],
                "{kind}"
            );
        }
    }

    #[test]
    fn who_pays_triggers_go_to_the_payer_or_the_patient() {
        let route = Inputs {
            via_third_party_person: true,
            payment_method: Some("cash".into()),
            ..clean()
        };
        assert_eq!(
            fire(route.clone()),
            vec![("T8", "patient", None, 2), ("T9", "patient", None, 3)]
        );
        let payer = fire(Inputs {
            third_party: true,
            payer_type: Some("person".into()),
            relationship_kind: Some("spouse".into()),
            ..route
        });
        assert!(payer.contains(&("T8", "payer", None, 2)));
        assert!(payer.contains(&("T9", "payer", None, 3)));
        assert_eq!(
            fire(Inputs {
                order_payers: 2,
                payment_method: Some("crypto".into()),
                ..clean()
            }),
            vec![("T8", "patient", None, 2), ("T9", "patient", None, 3)]
        );
    }

    #[test]
    fn identity_and_representation_triggers() {
        for inputs in [
            Inputs {
                identity_document_on_file: false,
                ..clean()
            },
            Inputs {
                id_document_unreadable: true,
                ..clean()
            },
            Inputs {
                id_valid_until: NaiveDate::from_ymd_opt(2026, 10, 6),
                ..clean()
            },
        ] {
            assert_eq!(fire(inputs), vec![("T12", "patient", None, 2)]);
        }
        assert!(
            fire(Inputs {
                id_valid_until: Some(today()),
                ..clean()
            })
            .is_empty()
        );
        for inputs in [
            Inputs {
                has_representative: true,
                ..clean()
            },
            Inputs {
                has_representative: true,
                under_guardianship: true,
                ..clean()
            },
            Inputs {
                under_guardianship: true,
                ..clean()
            },
            Inputs {
                minor: true,
                minor_not_by_parents: true,
                ..clean()
            },
        ] {
            assert_eq!(fire(inputs), vec![("T13", "patient", None, 1)]);
        }
        for inputs in [
            Inputs {
                minor: true,
                ..clean()
            },
            Inputs {
                minor: true,
                has_representative: true,
                ..clean()
            },
        ] {
            assert!(fire(inputs).is_empty());
        }
    }

    #[test]
    fn knockouts_per_subject_make_level_three() {
        let cases = [
            (
                Inputs {
                    patient_pep: true,
                    ..clean()
                },
                ("T14", "patient"),
            ),
            (
                Inputs {
                    payer_pep: true,
                    ..third_party_person("spouse")
                },
                ("T14", "payer"),
            ),
            (
                Inputs {
                    patient_sanctions_links: true,
                    ..clean()
                },
                ("T15", "patient"),
            ),
            (
                Inputs {
                    payer_sanctions_links: true,
                    ..third_party_person("spouse")
                },
                ("T15", "payer"),
            ),
            (
                Inputs {
                    patient_hit: true,
                    ..clean()
                },
                ("T16", "patient"),
            ),
            (
                Inputs {
                    payer_hit: true,
                    ..third_party_person("spouse")
                },
                ("T16", "payer"),
            ),
        ];
        for (inputs, (key, subject)) in cases {
            let fired = evaluate(&inputs, &config());
            let knockout = fired
                .iter()
                .find(|fired| fired.key == key && fired.subject == subject)
                .unwrap_or_else(|| panic!("{key} {subject}"));
            assert!(knockout.knockout);
            assert_eq!(knockout.points, 0);
            let score = score_fired(&fired, &config());
            assert!(score.knockout, "{key}");
            assert_eq!(score.level, 3, "{key} {subject}");
        }
    }

    #[test]
    fn a_recipient_hit_alone_names_the_recipient() {
        let recipient = evaluate(
            &Inputs {
                payer_hit: true,
                recipient_hit_only: true,
                ..clean()
            },
            &config(),
        );
        let t16 = recipient.iter().find(|fired| fired.key == "T16").unwrap();
        assert_eq!(t16.subject, SUBJECT_PAYER);
        assert_eq!(t16.variant, Some(VARIANT_RECIPIENT));
        assert!(t16.knockout);
        let payer = evaluate(
            &Inputs {
                payer_hit: true,
                ..third_party_person("spouse")
            },
            &config(),
        );
        let now = Utc::now();
        let stored = merge(&[], &recipient, now, &[]).triggers;
        let merged = merge(&stored, &payer, now, &[SUBJECT_PAYER]);
        let t16 = merged
            .triggers
            .iter()
            .find(|trigger| trigger.key == "T16")
            .unwrap();
        assert_eq!(t16.variant, None, "{merged:?}");
    }

    #[test]
    fn level_bounds_and_the_higher_of_patient_and_payer() {
        let at = |patient: i32, payer: i32| {
            let now = Utc::now();
            let sticky = |key: &str, subject: &str, points: i32| Sticky {
                key: key.into(),
                subject: subject.into(),
                variant: None,
                points,
                knockout: false,
                first_fired_at: now,
                last_fired_at: now,
                active: true,
                inactive_since: None,
                representative_id: None,
            };
            score(
                &[
                    sticky("T1", "patient", patient),
                    sticky("T4", "payer", payer),
                ],
                &config(),
            )
        };
        assert_eq!(at(3, 0).level, 1);
        assert_eq!(at(4, 0).level, 2);
        assert_eq!(at(8, 3).level, 2);
        assert_eq!(at(9, 0).level, 3);
        assert_eq!(at(0, 9).level, 3);
        let mixed = at(3, 5);
        assert_eq!(
            (
                mixed.patient_points,
                mixed.payer_points,
                mixed.points,
                mixed.level
            ),
            (3, 5, 5, 2)
        );
        let friend = score_fired(
            &evaluate(&third_party_person("friend"), &config()),
            &config(),
        );
        assert_eq!((friend.payer_points, friend.level), (3, 1));
        let russian = score_fired(
            &evaluate(
                &Inputs {
                    patient_citizenships: vec!["RU".into()],
                    patient_residences: vec!["RU".into()],
                    ..clean()
                },
                &config(),
            ),
            &config(),
        );
        assert_eq!((russian.points, russian.level), (4, 2));
    }

    #[test]
    fn the_ratchet_keeps_triggers_and_points() {
        let config = config();
        let t0 = Utc::now();
        let raised = merge(
            &[],
            &evaluate(
                &Inputs {
                    patient_citizenships: vec!["IR".into()],
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert!(raised.raised);
        assert_eq!(score(&raised.triggers, &config).level, 2);
        let corrected = merge(&raised.triggers, &evaluate(&clean(), &config), t0, &[]);
        assert!(!corrected.raised);
        assert_eq!(corrected.triggers.len(), 1);
        assert!(!corrected.triggers[0].active);
        assert_eq!(corrected.triggers[0].points, 4);
        assert_eq!(score(&corrected.triggers, &config).level, 2);
        let lower = merge(
            &corrected.triggers,
            &evaluate(
                &Inputs {
                    patient_citizenships: vec!["RU".into()],
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert!(!lower.raised);
        assert_eq!(lower.triggers[0].points, 4);
        assert_eq!(lower.triggers[0].variant.as_deref(), Some("list_2"));
        assert!(lower.triggers[0].active);
        let confirmed = Inputs {
            patient_hit: true,
            confirmed_hit_patient: true,
            ..clean()
        };
        let hit = merge(&[], &evaluate(&confirmed, &config), t0, &[]);
        assert_eq!(
            merge(&hit.triggers, &[], t0, &confirmed.t16_kept_for())
                .triggers
                .len(),
            1
        );
        let withdrawn = merge(&hit.triggers, &[], t0, &clean().t16_kept_for());
        assert!(withdrawn.triggers.is_empty());
        assert_eq!(withdrawn.withdrawn, vec!["T16".to_string()]);
        let still = merge(
            &hit.triggers,
            &evaluate(&confirmed, &config),
            t0,
            &clean().t16_kept_for(),
        );
        assert_eq!(still.triggers.len(), 1);
        let payer = Inputs {
            payer_hit: true,
            confirmed_hit_payer: true,
            ..third_party_person("spouse")
        };
        let paid = merge(&[], &evaluate(&payer, &config), t0, &[]);
        let taken_over = Inputs {
            confirmed_hit_payer: true,
            ..clean()
        };
        let kept = merge(
            &paid.triggers,
            &evaluate(&taken_over, &config),
            t0,
            &taken_over.t16_kept_for(),
        );
        assert!(
            kept.triggers
                .iter()
                .any(|trigger| trigger.key == "T16" && trigger.subject == SUBJECT_PAYER)
        );
        assert_eq!(score(&kept.triggers, &config).level, 3);
    }

    #[test]
    fn only_a_confirmed_hit_fires_t16() {
        assert!(fire(clean()).is_empty());
        let open_only = Inputs {
            patient_hit: false,
            payer_hit: false,
            ..third_party_person("spouse")
        };
        assert_eq!(fire(open_only), vec![("T4", "payer", None, 1)]);
        assert_eq!(
            score_fired(&evaluate(&clean(), &config()), &config()).level,
            1
        );
    }

    #[test]
    fn a_trigger_that_stops_firing_records_since_when() {
        let config = config();
        let t0 = Utc::now();
        let t1 = t0 + chrono::Duration::minutes(5);
        let pep = merge(
            &[],
            &evaluate(
                &Inputs {
                    patient_pep: true,
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert_eq!(pep.triggers[0].inactive_since, None);
        let corrected = merge(&pep.triggers, &evaluate(&clean(), &config), t1, &[]);
        assert_eq!(corrected.triggers.len(), 1);
        assert!(!corrected.triggers[0].active);
        assert_eq!(corrected.triggers[0].inactive_since, Some(t1));
        assert_eq!(score(&corrected.triggers, &config).level, 3);
        let later = merge(
            &corrected.triggers,
            &evaluate(&clean(), &config),
            t1 + chrono::Duration::days(1),
            &[],
        );
        assert_eq!(later.triggers[0].inactive_since, Some(t1));
        let again = merge(
            &later.triggers,
            &evaluate(
                &Inputs {
                    patient_pep: true,
                    ..clean()
                },
                &config,
            ),
            t1,
            &[],
        );
        assert!(again.triggers[0].active);
        assert_eq!(again.triggers[0].inactive_since, None);
        let stored: Sticky = serde_json::from_value(serde_json::json!({
            "key": "T14", "subject": "patient", "variant": null, "points": 0,
            "knockout": true, "first_fired_at": t0, "last_fired_at": t0, "active": false
        }))
        .unwrap();
        assert_eq!(stored.inactive_since, None);
    }

    #[test]
    fn representative_triggers_name_the_representative() {
        let config = config();
        let anna = Uuid::new_v4();
        let otto = Uuid::new_v4();
        let person =
            |id: Uuid, name: &str, citizenships: Vec<&str>, pep: bool| RepresentativeInputs {
                id,
                name: name.into(),
                citizenships: citizenships.into_iter().map(String::from).collect(),
                residences: vec!["DE".into()],
                fields: serde_json::json!({ "pep_self": pep }),
                identity_fingerprint: String::new(),
                legacy_identity_fingerprint: String::new(),
            };
        let inputs = Inputs {
            minor: true,
            has_representative: true,
            under_guardianship: true,
            representatives: vec![
                person(anna, "Anna", vec!["DE"], false),
                person(otto, "Otto", vec!["RU"], true),
            ],
            ..clean()
        };
        let fired = evaluate(&inputs, &config);
        let of = |key: &str| {
            fired
                .iter()
                .find(|fired| fired.key == key && fired.subject == SUBJECT_REPRESENTATIVE)
                .unwrap_or_else(|| panic!("{key} representative"))
        };
        assert_eq!(of("T1").representative_id, Some(otto));
        assert_eq!(of("T14").representative_id, Some(otto));
        assert!(
            fired
                .iter()
                .filter(|fired| fired.subject != SUBJECT_REPRESENTATIVE)
                .all(|fired| fired.representative_id.is_none())
        );

        let t0 = Utc::now();
        let stored: Vec<Sticky> = serde_json::from_value(serde_json::json!([{
            "key": "T1", "subject": "representative", "variant": "list_1", "points": 2,
            "knockout": false, "first_fired_at": t0, "last_fired_at": t0, "active": true
        }, {
            "key": "T14", "subject": "representative", "variant": null, "points": 0,
            "knockout": true, "first_fired_at": t0, "last_fired_at": t0, "active": true
        }]))
        .unwrap();
        assert!(stored.iter().all(|entry| entry.representative_id.is_none()));
        let merged = merge(&stored, &fired, Utc::now(), &[]);
        let representative: Vec<&Sticky> = merged
            .triggers
            .iter()
            .filter(|entry| entry.subject == SUBJECT_REPRESENTATIVE)
            .collect();
        assert_eq!(representative.len(), 2);
        assert!(
            representative
                .iter()
                .all(|entry| entry.representative_id == Some(otto))
        );
        assert_eq!(
            fingerprint(&merged.triggers),
            fingerprint(&merge(&[], &fired, t0, &[]).triggers)
        );
        let json = serde_json::to_value(representative[0]).unwrap();
        assert_eq!(json["representative_id"], serde_json::json!(otto));
        let patient = merged
            .triggers
            .iter()
            .find(|entry| entry.subject == SUBJECT_PATIENT)
            .unwrap();
        assert!(
            serde_json::to_value(patient)
                .unwrap()
                .get("representative_id")
                .is_none()
        );
    }

    #[test]
    fn a_representation_taken_back_withdraws_t13() {
        let config = config();
        let t0 = Utc::now();
        let started = merge(
            &[],
            &evaluate(
                &Inputs {
                    under_guardianship: true,
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert!(started.triggers.iter().any(|trigger| trigger.key == "T13"));
        let back = merge(&started.triggers, &evaluate(&clean(), &config), t0, &[]);
        assert!(back.triggers.iter().all(|trigger| trigger.key != "T13"));
        assert!(!back.withdrawn.is_empty());
        let minor = merge(
            &started.triggers,
            &evaluate(
                &Inputs {
                    minor: true,
                    minor_not_by_parents: true,
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert!(minor.triggers.iter().any(|trigger| trigger.key == "T13"));
        let parents_only = merge(
            &started.triggers,
            &evaluate(
                &Inputs {
                    minor: true,
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert!(
            parents_only
                .triggers
                .iter()
                .all(|trigger| trigger.key != "T13")
        );
        assert_eq!(parents_only.withdrawn, vec!["T13".to_string()]);
    }

    #[test]
    fn a_valid_identity_document_withdraws_t12() {
        let config = config();
        let t0 = Utc::now();
        let started = merge(
            &[],
            &evaluate(
                &Inputs {
                    identity_document_on_file: false,
                    patient_citizenships: vec!["IR".into()],
                    ..clean()
                },
                &config,
            ),
            t0,
            &[],
        );
        assert_eq!(score(&started.triggers, &config).points, 6);
        for inputs in [
            Inputs {
                identity_document_on_file: false,
                ..clean()
            },
            Inputs {
                id_document_unreadable: true,
                ..clean()
            },
            Inputs {
                id_valid_until: NaiveDate::from_ymd_opt(2026, 10, 6),
                ..clean()
            },
        ] {
            let kept = merge(&started.triggers, &evaluate(&inputs, &config), t0, &[]);
            assert!(kept.withdrawn.is_empty());
            assert!(kept.triggers.iter().any(|trigger| trigger.key == "T12"));
        }
        for valid_until in [None, Some(today())] {
            let uploaded = merge(
                &started.triggers,
                &evaluate(
                    &Inputs {
                        id_valid_until: valid_until,
                        ..clean()
                    },
                    &config,
                ),
                t0,
                &[],
            );
            assert_eq!(uploaded.withdrawn, vec!["T12".to_string()]);
            assert!(!uploaded.raised);
            assert_eq!(fingerprint(&uploaded.triggers), "T1:patient:4");
            let after = score(&uploaded.triggers, &config);
            assert_eq!((after.points, after.level), (4, 2));
            assert!(within_release(
                &fingerprint(&uploaded.triggers),
                &fingerprint(&started.triggers)
            ));
            let expired = merge(
                &uploaded.triggers,
                &evaluate(
                    &Inputs {
                        id_valid_until: NaiveDate::from_ymd_opt(2026, 10, 6),
                        ..clean()
                    },
                    &config,
                ),
                t0,
                &[],
            );
            assert!(expired.raised);
            assert!(expired.triggers.iter().any(|trigger| trigger.key == "T12"));
        }
    }

    #[test]
    fn fingerprints_and_releases() {
        let config = config();
        let now = Utc::now();
        let first = merge(
            &[],
            &evaluate(&third_party_person("friend"), &config),
            now,
            &[],
        );
        let print = fingerprint(&first.triggers);
        assert_eq!(print, "T4:payer:1,T5:payer:2");
        assert!(within_release(&print, &print));
        assert!(within_release("T4:payer:1", &print));
        assert!(!within_release("T4:payer:1,T5:payer:2,T9:payer:4", &print));
        assert!(!within_release("T4:payer:2", "T4:payer:1"));
        assert!(within_release("", ""));
    }

    #[test]
    fn blocks_follow_the_triggers() {
        let now = Utc::now();
        let merged = merge(
            &[],
            &evaluate(
                &Inputs {
                    payer_pep: true,
                    patient_sanctions_links: true,
                    patient_citizenships: vec!["RU".into()],
                    ..third_party_person("friend")
                },
                &config(),
            ),
            now,
            &[],
        );
        assert_eq!(
            blocks_of(&merged.triggers),
            vec!["A", "B", "C", "D", "F", "J"]
        );
    }

    #[test]
    fn configuration_is_validated_and_defaults_when_broken() {
        let default = RiskConfig::default();
        assert_eq!(default.clone().validated().unwrap(), default);
        assert_eq!(default.points_for("T1", Some("list_2")), 4);
        assert_eq!(default.points_for("T1", Some("list_1")), 2);
        assert_eq!(default.points_for("T14", None), 0);
        let mut bad = default.clone();
        bad.list_1.push("Russia".into());
        assert_eq!(bad.validated().unwrap_err().field, "list_1");
        let mut bad = default.clone();
        bad.points.insert("T9".into(), TriggerPoints::Single(21));
        assert_eq!(bad.validated().unwrap_err().field, "points");
        let mut bad = default.clone();
        bad.points.insert("T99".into(), TriggerPoints::Single(1));
        assert!(bad.validated().is_err());
        let mut bad = default.clone();
        bad.level_2_from = 9;
        assert_eq!(bad.validated().unwrap_err().field, "level_2_from");
        assert_eq!(RiskConfig::from_setting(None), default);
        let mut older = serde_json::to_value(&default).unwrap();
        older["points"]["T10"] = serde_json::json!(1);
        older["points"]["T11"] = serde_json::json!(2);
        older["points"]["T9"] = serde_json::json!(3);
        older["threshold_1_eur"] = serde_json::json!(10_000.0);
        older["threshold_2_eur"] = serde_json::json!(25_000.0);
        let read = RiskConfig::from_setting(Some(older));
        assert_eq!(read.points_for("T9", None), 3, "the CEO's points stay");
        assert!(!read.points.contains_key("T10") && !read.points.contains_key("T11"));
        assert!(!TRIGGER_KEYS.contains(&"T10") && !TRIGGER_KEYS.contains(&"T11"));
        assert_eq!(
            RiskConfig::from_setting(Some(serde_json::json!({"version": "x"}))),
            default
        );
        let stored = serde_json::to_value(&default).unwrap();
        assert_eq!(stored["points"]["T1"], serde_json::json!([2, 4]));
        assert_eq!(stored["points"]["T3"], serde_json::json!(1));
        assert_eq!(RiskConfig::from_setting(Some(stored)), default);
    }
}
