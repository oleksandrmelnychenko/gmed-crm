use super::*;

#[derive(Default)]
pub(super) enum NullableField<T> {
    #[default]
    Missing,
    Null,
    Value(T),
}

impl<'de, T> Deserialize<'de> for NullableField<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Option::<T>::deserialize(deserializer).map(|value| match value {
            Some(value) => Self::Value(value),
            None => Self::Null,
        })
    }
}

impl<T> NullableField<T> {
    pub(super) fn is_supplied(&self) -> bool {
        !matches!(self, Self::Missing)
    }

    pub(super) fn into_option(self) -> Option<T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Missing | Self::Null => None,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct ReviewedCandidate {
    pub(super) id: String,
    pub(super) target: String,
    pub(super) value: String,
    #[serde(default = "default_selected")]
    pub(super) selected: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportedMedicationRequest {
    pub(super) candidate_id: String,
    #[serde(default)]
    pub(super) medication_series_id: Option<Uuid>,
    #[serde(default)]
    pub(super) create_new_series: bool,
    #[serde(default, alias = "active_ingredient")]
    pub(super) wirkstoff: Option<String>,
    #[serde(default, alias = "brand_name")]
    pub(super) handelsname: NullableField<String>,
    #[serde(default)]
    pub(super) category: Option<String>,
    #[serde(default, alias = "strength")]
    pub(super) staerke: NullableField<String>,
    #[serde(default, alias = "dosage_form")]
    pub(super) form: NullableField<String>,
    #[serde(default)]
    pub(super) dose_morgens: NullableField<String>,
    #[serde(default)]
    pub(super) dose_mittags: NullableField<String>,
    #[serde(default)]
    pub(super) dose_abends: NullableField<String>,
    #[serde(default)]
    pub(super) dose_nachts: NullableField<String>,
    #[serde(default)]
    pub(super) einheit: NullableField<String>,
    #[serde(default)]
    pub(super) hinweis: NullableField<String>,
    #[serde(default)]
    pub(super) grund: NullableField<String>,
    #[serde(default, alias = "route")]
    pub(super) einnahmeform: NullableField<String>,
    #[serde(default, alias = "prescribed_on")]
    pub(super) verordnet_am: NullableField<String>,
    #[serde(default, alias = "start_date")]
    pub(super) einnahme_von: NullableField<String>,
    #[serde(default, alias = "end_date")]
    pub(super) einnahme_bis: NullableField<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) on_hold: Option<bool>,
    #[serde(default)]
    pub(super) hold_from: NullableField<String>,
    #[serde(default)]
    pub(super) hold_until: NullableField<String>,
    #[serde(default)]
    pub(super) hold_note: NullableField<String>,
    #[serde(default)]
    pub(super) apothekenpflichtig: Option<bool>,
    #[serde(default)]
    pub(super) rezeptpflichtig: Option<bool>,
    #[serde(default)]
    pub(super) btm: Option<bool>,
    #[serde(default)]
    pub(super) aut_idem_sperre: Option<bool>,
    #[serde(default)]
    pub(super) abgabebeschraenkung: Option<bool>,
    #[serde(default)]
    pub(super) sonstige_vermerke: NullableField<String>,
    #[serde(default, alias = "country_code")]
    pub(super) source_country: Option<String>,
    #[serde(default, alias = "effective_date")]
    pub(super) source_date: Option<String>,
    #[serde(default)]
    pub(super) source_page: Option<i32>,
    #[serde(default, alias = "raw_text")]
    pub(super) source_raw_text: Option<String>,
    #[serde(default, alias = "identifiers")]
    pub(super) source_identifiers: Value,
    #[serde(default, alias = "field_confidence")]
    pub(super) source_field_confidence: Value,
    #[serde(default)]
    pub(super) drug_product_id: Option<Uuid>,
    /// Who prescribed it.
    #[serde(default)]
    pub(super) provider_id: Option<Uuid>,
    #[serde(default)]
    pub(super) doctor_id: Option<Uuid>,
}

pub(super) struct NormalizedImportedMedication {
    pub(super) candidate_id: String,
    pub(super) requested_series_id: Option<Uuid>,
    pub(super) create_new_series: bool,
    pub(super) wirkstoff: String,
    pub(super) handelsname: String,
    pub(super) category: String,
    pub(super) staerke: Option<String>,
    pub(super) form: Option<String>,
    pub(super) dose_morgens: Option<String>,
    pub(super) dose_mittags: Option<String>,
    pub(super) dose_abends: Option<String>,
    pub(super) dose_nachts: Option<String>,
    pub(super) einheit: Option<String>,
    pub(super) hinweis: Option<String>,
    pub(super) grund: Option<String>,
    pub(super) einnahmeform: Option<String>,
    pub(super) verordnet_am: Option<String>,
    pub(super) einnahme_von: Option<String>,
    pub(super) einnahme_bis: Option<String>,
    pub(super) status: String,
    pub(super) on_hold: bool,
    pub(super) hold_from: Option<String>,
    pub(super) hold_until: Option<String>,
    pub(super) hold_note: Option<String>,
    pub(super) apothekenpflichtig: bool,
    pub(super) rezeptpflichtig: bool,
    pub(super) btm: bool,
    pub(super) aut_idem_sperre: bool,
    pub(super) abgabebeschraenkung: bool,
    pub(super) sonstige_vermerke: Option<String>,
    pub(super) source_country: Option<String>,
    pub(super) source_date: Option<chrono::NaiveDate>,
    pub(super) source_page: Option<i32>,
    pub(super) source_raw_text: Option<String>,
    pub(super) source_identifiers: Value,
    pub(super) source_field_confidence: Value,
    pub(super) drug_product_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) doctor_id: Option<Uuid>,
    pub(super) identity_key: String,
    pub(super) supplied_fields: HashSet<&'static str>,
    pub(super) review_fingerprint: String,
    pub(super) fingerprint: String,
}

#[derive(Default, Deserialize)]
pub(super) struct MedicationHistoryQuery {
    pub(super) limit: Option<i64>,
    pub(super) offset: Option<i64>,
}

pub(super) fn default_selected() -> bool {
    true
}

pub(super) fn is_manual_candidate_id(value: &str) -> bool {
    value
        .strip_prefix("manual:")
        .and_then(|id| Uuid::parse_str(id).ok())
        .is_some()
}

pub(super) fn imported_medication_text(
    value: Option<String>,
    field: &str,
    max_len: usize,
) -> Result<Option<String>, axum::response::Response> {
    let value = value.map(|value| value.trim().to_string());
    let value = value.filter(|value| !value.is_empty());
    if value.as_ref().is_some_and(|value| value.len() > max_len) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field} is too long"),
        ));
    }
    Ok(value)
}

pub(super) fn imported_medication_date(
    value: Option<String>,
    field: &str,
) -> Result<Option<String>, axum::response::Response> {
    let value = imported_medication_text(value, field, 10)?;
    match value {
        Some(value) => chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
            .map(|date| Some(date.to_string()))
            .map_err(|_| {
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("{field} must use YYYY-MM-DD"),
                )
            }),
        None => Ok(None),
    }
}

pub(super) fn imported_source_country(
    value: Option<String>,
) -> Result<Option<String>, axum::response::Response> {
    let Some(country) = value else {
        return Ok(None);
    };
    if country != country.trim()
        || country.len() != 2
        || !country.bytes().all(|byte| byte.is_ascii_uppercase())
        || !is_iso_country_code(&country)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source_country must be a canonical ISO-3166 alpha-2 country code",
        ));
    }
    Ok(Some(country))
}

pub(super) fn imported_medication_json_object(
    value: Value,
    field: &str,
    max_bytes: usize,
) -> Result<Value, axum::response::Response> {
    let value = if value.is_null() { json!({}) } else { value };
    if !value.is_object() || serde_json::to_vec(&value).is_ok_and(|bytes| bytes.len() > max_bytes) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field} must be a small JSON object"),
        ));
    }
    Ok(value)
}

pub(super) fn confidence_object_is_valid(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.values().all(|confidence| {
            confidence
                .as_f64()
                .is_some_and(|confidence| (0.0..=1.0).contains(&confidence))
        })
    })
}

pub(super) fn normalize_medication_identity(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn medication_regimen_fingerprint(regimen: &Value) -> String {
    format!(
        "sha256:{}",
        hex::encode(Sha256::digest(
            serde_json::to_vec(regimen).expect("medication regimen JSON serializes")
        ))
    )
}

pub(super) fn medication_snapshot_fingerprint(snapshot: &Value) -> Option<String> {
    let text = |key: &str| {
        snapshot
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let normalized = |key: &str| text(key).map(|value| normalize_medication_identity(&value));
    let regimen = json!({
        "wirkstoff": normalized("wirkstoff")?,
        "handelsname": normalized("handelsname").unwrap_or_default(),
        "category": text("category").unwrap_or_else(|| "dauer".to_string()),
        "staerke": normalized("staerke"),
        "form": normalized("form"),
        "dose_morgens": text("dose_morgens"),
        "dose_mittags": text("dose_mittags"),
        "dose_abends": text("dose_abends"),
        "dose_nachts": text("dose_nachts"),
        "einheit": normalized("einheit"),
        "hinweis": text("hinweis"),
        "grund": text("grund"),
        "einnahmeform": normalized("einnahmeform"),
        "verordnet_am": text("verordnet_am"),
        "einnahme_von": text("einnahme_von"),
        "einnahme_bis": text("einnahme_bis"),
        "status": text("status").unwrap_or_else(|| "aktiv".to_string()),
        "on_hold": snapshot.get("on_hold").and_then(Value::as_bool).unwrap_or(false),
        "hold_from": text("hold_from"),
        "hold_until": text("hold_until"),
        "hold_note": text("hold_note"),
        "apothekenpflichtig": snapshot.get("apothekenpflichtig").and_then(Value::as_bool).unwrap_or(false),
        "rezeptpflichtig": snapshot.get("rezeptpflichtig").and_then(Value::as_bool).unwrap_or(false),
        "btm": snapshot.get("btm").and_then(Value::as_bool).unwrap_or(false),
        "aut_idem_sperre": snapshot.get("aut_idem_sperre").and_then(Value::as_bool).unwrap_or(false),
        "abgabebeschraenkung": snapshot.get("abgabebeschraenkung").and_then(Value::as_bool).unwrap_or(false),
        "sonstige_vermerke": text("sonstige_vermerke"),
    });
    Some(medication_regimen_fingerprint(&regimen))
}

pub(super) fn imported_medication_fingerprint(medication: &NormalizedImportedMedication) -> String {
    medication_regimen_fingerprint(&json!({
        "wirkstoff": medication.identity_key,
        "handelsname": normalize_medication_identity(&medication.handelsname),
        "category": medication.category,
        "staerke": medication.staerke.as_deref().map(normalize_medication_identity),
        "form": medication.form.as_deref().map(normalize_medication_identity),
        "dose_morgens": medication.dose_morgens,
        "dose_mittags": medication.dose_mittags,
        "dose_abends": medication.dose_abends,
        "dose_nachts": medication.dose_nachts,
        "einheit": medication.einheit.as_deref().map(normalize_medication_identity),
        "hinweis": medication.hinweis,
        "grund": medication.grund,
        "einnahmeform": medication.einnahmeform.as_deref().map(normalize_medication_identity),
        "verordnet_am": medication.verordnet_am,
        "einnahme_von": medication.einnahme_von,
        "einnahme_bis": medication.einnahme_bis,
        "status": medication.status,
        "on_hold": medication.on_hold,
        "hold_from": medication.hold_from,
        "hold_until": medication.hold_until,
        "hold_note": medication.hold_note,
        "apothekenpflichtig": medication.apothekenpflichtig,
        "rezeptpflichtig": medication.rezeptpflichtig,
        "btm": medication.btm,
        "aut_idem_sperre": medication.aut_idem_sperre,
        "abgabebeschraenkung": medication.abgabebeschraenkung,
        "sonstige_vermerke": medication.sonstige_vermerke,
    }))
}

pub(super) fn snapshot_text(snapshot: &Value, field: &str) -> Option<String> {
    snapshot
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub(super) fn medication_matches_strong_identity(
    medication: &NormalizedImportedMedication,
    snapshot: &Value,
    stored_identifiers: &Value,
) -> bool {
    let mut selector_count = 0usize;
    let mut matches = true;
    for (field, supplied, value) in [
        (
            "handelsname",
            medication.supplied_fields.contains("handelsname"),
            Some(medication.handelsname.as_str()).filter(|value| !value.is_empty()),
        ),
        (
            "staerke",
            medication.supplied_fields.contains("staerke"),
            medication.staerke.as_deref(),
        ),
        (
            "form",
            medication.supplied_fields.contains("form"),
            medication.form.as_deref(),
        ),
        (
            "einnahmeform",
            medication.supplied_fields.contains("einnahmeform"),
            medication.einnahmeform.as_deref(),
        ),
    ] {
        if supplied && let Some(value) = value {
            selector_count += 1;
            let actual = snapshot_text(snapshot, field)
                .as_deref()
                .map(normalize_medication_identity);
            let expected = normalize_medication_identity(value);
            matches &= actual.as_deref() == Some(expected.as_str());
        }
    }
    if let Some(identifiers) = medication.source_identifiers.as_object()
        && !identifiers.is_empty()
    {
        selector_count += 1;
        matches &= stored_identifiers.as_object().is_some_and(|stored| {
            identifiers
                .iter()
                .all(|(key, value)| stored.get(key) == Some(value))
        });
    }
    selector_count > 0 && matches
}

pub(super) fn medication_has_strong_identity_selector(
    medication: &NormalizedImportedMedication,
) -> bool {
    (medication.supplied_fields.contains("handelsname") && !medication.handelsname.is_empty())
        || (medication.supplied_fields.contains("staerke") && medication.staerke.is_some())
        || (medication.supplied_fields.contains("form") && medication.form.is_some())
        || (medication.supplied_fields.contains("einnahmeform")
            && medication.einnahmeform.is_some())
        || medication
            .source_identifiers
            .as_object()
            .is_some_and(|identifiers| !identifiers.is_empty())
}

pub(super) fn imported_non_lifecycle_regimen_changed(
    medication: &NormalizedImportedMedication,
    snapshot: &Value,
) -> bool {
    let differs_normalized = |field: &'static str, value: Option<&str>| {
        medication.supplied_fields.contains(field)
            && value.map(normalize_medication_identity)
                != snapshot_text(snapshot, field)
                    .as_deref()
                    .map(normalize_medication_identity)
    };
    let differs_exact = |field: &'static str, value: Option<&str>| {
        medication.supplied_fields.contains(field)
            && value.map(str::trim) != snapshot_text(snapshot, field).as_deref().map(str::trim)
    };
    let differs_bool = |field: &'static str, value: bool| {
        medication.supplied_fields.contains(field)
            && snapshot
                .get(field)
                .and_then(Value::as_bool)
                .unwrap_or(false)
                != value
    };
    differs_normalized("handelsname", Some(&medication.handelsname))
        || differs_exact("category", Some(&medication.category))
        || differs_normalized("staerke", medication.staerke.as_deref())
        || differs_normalized("form", medication.form.as_deref())
        || differs_exact("dose_morgens", medication.dose_morgens.as_deref())
        || differs_exact("dose_mittags", medication.dose_mittags.as_deref())
        || differs_exact("dose_abends", medication.dose_abends.as_deref())
        || differs_exact("dose_nachts", medication.dose_nachts.as_deref())
        || differs_normalized("einheit", medication.einheit.as_deref())
        || differs_exact("hinweis", medication.hinweis.as_deref())
        || differs_exact("grund", medication.grund.as_deref())
        || differs_normalized("einnahmeform", medication.einnahmeform.as_deref())
        || differs_exact("verordnet_am", medication.verordnet_am.as_deref())
        || differs_exact("einnahme_von", medication.einnahme_von.as_deref())
        || differs_bool("apothekenpflichtig", medication.apothekenpflichtig)
        || differs_bool("rezeptpflichtig", medication.rezeptpflichtig)
        || differs_bool("btm", medication.btm)
        || differs_bool("aut_idem_sperre", medication.aut_idem_sperre)
        || differs_bool("abgabebeschraenkung", medication.abgabebeschraenkung)
        || differs_exact("sonstige_vermerke", medication.sonstige_vermerke.as_deref())
}

pub(super) fn inherit_unspecified_medication_fields(
    medication: &mut NormalizedImportedMedication,
    snapshot: &Value,
) {
    macro_rules! inherit_text {
        ($field:ident) => {
            if !medication.supplied_fields.contains(stringify!($field)) {
                medication.$field = snapshot_text(snapshot, stringify!($field));
            }
        };
    }
    if !medication.supplied_fields.contains("handelsname") {
        medication.handelsname = snapshot_text(snapshot, "handelsname").unwrap_or_default();
    }
    if !medication.supplied_fields.contains("category") {
        medication.category = snapshot_text(snapshot, "category").unwrap_or_else(|| "dauer".into());
    }
    inherit_text!(staerke);
    inherit_text!(form);
    inherit_text!(dose_morgens);
    inherit_text!(dose_mittags);
    inherit_text!(dose_abends);
    inherit_text!(dose_nachts);
    inherit_text!(einheit);
    inherit_text!(hinweis);
    inherit_text!(grund);
    inherit_text!(einnahmeform);
    inherit_text!(verordnet_am);
    inherit_text!(einnahme_von);
    inherit_text!(einnahme_bis);
    inherit_text!(hold_from);
    inherit_text!(hold_until);
    inherit_text!(hold_note);
    inherit_text!(sonstige_vermerke);
    if !medication.supplied_fields.contains("status")
        && !medication.supplied_fields.contains("on_hold")
    {
        medication.status = snapshot_text(snapshot, "status").unwrap_or_else(|| "aktiv".into());
    }
    if !medication.supplied_fields.contains("on_hold")
        && !medication.supplied_fields.contains("status")
    {
        medication.on_hold = snapshot
            .get("on_hold")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    macro_rules! inherit_bool {
        ($field:ident) => {
            if !medication.supplied_fields.contains(stringify!($field)) {
                medication.$field = snapshot
                    .get(stringify!($field))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
        };
    }
    inherit_bool!(apothekenpflichtig);
    inherit_bool!(rezeptpflichtig);
    inherit_bool!(btm);
    inherit_bool!(aut_idem_sperre);
    inherit_bool!(abgabebeschraenkung);
    medication.fingerprint = imported_medication_fingerprint(medication);
}

pub(super) fn normalize_imported_medication(
    body: ImportedMedicationRequest,
) -> Result<NormalizedImportedMedication, axum::response::Response> {
    let candidate_id = body.candidate_id.trim().to_string();
    if candidate_id.is_empty() || candidate_id.len() > 128 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid candidate_id",
        ));
    }
    if body.medication_series_id.is_some() && body.create_new_series {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "medication_series_id and create_new_series are mutually exclusive",
        ));
    }
    let mut supplied_fields = HashSet::new();
    macro_rules! supplied_option {
        ($($field:ident),+ $(,)?) => {
            $(if body.$field.is_some() {
                supplied_fields.insert(stringify!($field));
            })+
        };
    }
    macro_rules! supplied_nullable {
        ($($field:ident),+ $(,)?) => {
            $(if body.$field.is_supplied() {
                supplied_fields.insert(stringify!($field));
            })+
        };
    }
    supplied_nullable!(
        handelsname,
        staerke,
        form,
        dose_morgens,
        dose_mittags,
        dose_abends,
        dose_nachts,
        einheit,
        hinweis,
        grund,
        einnahmeform,
        verordnet_am,
        einnahme_von,
        einnahme_bis,
        hold_from,
        hold_until,
        hold_note,
        sonstige_vermerke,
    );
    supplied_option!(
        category,
        status,
        on_hold,
        apothekenpflichtig,
        rezeptpflichtig,
        btm,
        aut_idem_sperre,
        abgabebeschraenkung,
    );
    let wirkstoff =
        imported_medication_text(body.wirkstoff, "wirkstoff", 300)?.ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "wirkstoff must be reviewed before a medication can be imported",
            )
        })?;
    let handelsname = imported_medication_text(body.handelsname.into_option(), "handelsname", 300)?
        .unwrap_or_default();
    let category = imported_medication_text(body.category, "category", 32)?
        .unwrap_or_else(|| "dauer".to_string());
    if !matches!(category.as_str(), "dauer" | "besondere" | "selbst") {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid category"));
    }
    let raw_status = imported_medication_text(body.status, "status", 32)?
        .unwrap_or_else(|| "aktiv".to_string())
        .to_lowercase();
    let status = match raw_status.as_str() {
        "aktiv" | "active" => "aktiv",
        "pausiert" | "paused" | "held" | "on_hold" => "pausiert",
        "abgesetzt" | "stopped" | "discontinued" => "abgesetzt",
        "geplant" | "planned" => "geplant",
        _ => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status")),
    }
    .to_string();
    let on_hold = body.on_hold.unwrap_or(false) || status == "pausiert";
    let status = if on_hold {
        "pausiert".to_string()
    } else {
        status
    };
    let verordnet_am = imported_medication_date(body.verordnet_am.into_option(), "verordnet_am")?;
    let einnahme_von = imported_medication_date(body.einnahme_von.into_option(), "einnahme_von")?;
    let einnahme_bis = imported_medication_date(body.einnahme_bis.into_option(), "einnahme_bis")?;
    let hold_from = imported_medication_date(body.hold_from.into_option(), "hold_from")?;
    let hold_until = imported_medication_date(body.hold_until.into_option(), "hold_until")?;
    let source_date = imported_medication_date(body.source_date, "source_date")?.map(|value| {
        chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d").expect("source_date was validated")
    });
    if matches!((&einnahme_von, &einnahme_bis), (Some(from), Some(until)) if until < from) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "einnahme_bis must be on or after einnahme_von",
        ));
    }
    if matches!((&hold_from, &hold_until), (Some(from), Some(until)) if until < from) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hold_until must be on or after hold_from",
        ));
    }
    let source_country = imported_source_country(body.source_country)?;
    if body.source_page.is_some_and(|page| page <= 0) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source_page must be positive",
        ));
    }
    let source_identifiers =
        imported_medication_json_object(body.source_identifiers, "source_identifiers", 8_192)?;
    let source_field_confidence = imported_medication_json_object(
        body.source_field_confidence,
        "source_field_confidence",
        16_384,
    )?;
    if !confidence_object_is_valid(&source_field_confidence) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source_field_confidence values must be numbers between 0 and 1",
        ));
    }

    let staerke = imported_medication_text(body.staerke.into_option(), "staerke", 160)?;
    let form = imported_medication_text(body.form.into_option(), "form", 120)?;
    let dose_morgens =
        imported_medication_text(body.dose_morgens.into_option(), "dose_morgens", 80)?;
    let dose_mittags =
        imported_medication_text(body.dose_mittags.into_option(), "dose_mittags", 80)?;
    let dose_abends = imported_medication_text(body.dose_abends.into_option(), "dose_abends", 80)?;
    let dose_nachts = imported_medication_text(body.dose_nachts.into_option(), "dose_nachts", 80)?;
    let einheit = imported_medication_text(body.einheit.into_option(), "einheit", 80)?;
    let hinweis = imported_medication_text(body.hinweis.into_option(), "hinweis", 2_000)?;
    let grund = imported_medication_text(body.grund.into_option(), "grund", 1_000)?;
    let einnahmeform =
        imported_medication_text(body.einnahmeform.into_option(), "einnahmeform", 120)?;
    let hold_note = imported_medication_text(body.hold_note.into_option(), "hold_note", 1_000)?;
    let sonstige_vermerke = imported_medication_text(
        body.sonstige_vermerke.into_option(),
        "sonstige_vermerke",
        2_000,
    )?;
    let source_raw_text =
        imported_medication_text(body.source_raw_text, "source_raw_text", 20_000)?;
    let identity_key = normalize_medication_identity(&wirkstoff);
    let mut medication = NormalizedImportedMedication {
        candidate_id,
        requested_series_id: body.medication_series_id,
        create_new_series: body.create_new_series,
        wirkstoff,
        handelsname,
        category,
        staerke,
        form,
        dose_morgens,
        dose_mittags,
        dose_abends,
        dose_nachts,
        einheit,
        hinweis,
        grund,
        einnahmeform,
        verordnet_am,
        einnahme_von,
        einnahme_bis,
        status,
        on_hold,
        hold_from,
        hold_until,
        hold_note,
        apothekenpflichtig: body.apothekenpflichtig.unwrap_or(false),
        rezeptpflichtig: body.rezeptpflichtig.unwrap_or(false),
        btm: body.btm.unwrap_or(false),
        aut_idem_sperre: body.aut_idem_sperre.unwrap_or(false),
        abgabebeschraenkung: body.abgabebeschraenkung.unwrap_or(false),
        sonstige_vermerke,
        source_country,
        source_date,
        source_page: body.source_page,
        source_raw_text,
        source_identifiers,
        source_field_confidence,
        drug_product_id: body.drug_product_id,
        provider_id: body.provider_id,
        doctor_id: body.doctor_id,
        identity_key,
        supplied_fields,
        review_fingerprint: String::new(),
        fingerprint: String::new(),
    };
    medication.fingerprint = imported_medication_fingerprint(&medication);
    let mut supplied_fields = medication
        .supplied_fields
        .iter()
        .copied()
        .collect::<Vec<_>>();
    supplied_fields.sort_unstable();
    let mut review = json!({
        "regimen_fingerprint": medication.fingerprint,
        "supplied_fields": supplied_fields,
        "medication_series_id": medication.requested_series_id,
        "create_new_series": medication.create_new_series,
        "source_country": medication.source_country,
        "source_date": medication.source_date,
        "source_page": medication.source_page,
        "source_raw_text": medication.source_raw_text,
        "source_identifiers": medication.source_identifiers,
        "source_field_confidence": medication.source_field_confidence,
        "drug_product_id": medication.drug_product_id,
    });
    // Only when given, so reviews made before keep their fingerprint.
    if medication.provider_id.is_some() || medication.doctor_id.is_some() {
        review["prescriber"] = json!([medication.provider_id, medication.doctor_id]);
    }
    medication.review_fingerprint = medication_regimen_fingerprint(&review);
    Ok(medication)
}
