use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreatePatientLabResultRequest {
    pub(super) measured_at: String,
    pub(super) panel: Option<String>,
    pub(super) laboratory_name: Option<String>,
    pub(super) analyte_name: String,
    pub(super) result_text: String,
    pub(super) numeric_result: Option<f64>,
    pub(super) comparator: Option<String>,
    pub(super) unit: Option<String>,
    pub(super) reference_text: Option<String>,
    pub(super) reference_low: Option<f64>,
    pub(super) reference_high: Option<f64>,
    pub(super) interpretation_note: Option<String>,
    pub(super) abnormal_flag: Option<String>,
    pub(super) source_country: Option<String>,
    pub(super) source_import_id: Option<Uuid>,
    pub(super) source_candidate_id: Option<String>,
    pub(super) source_page: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeletePatientLabResultRequest {
    pub(super) deletion_note: String,
}

pub(crate) struct NormalizedPatientLabResult {
    pub(super) measured_at: chrono::DateTime<chrono::Utc>,
    pub(super) measured_at_precision: &'static str,
    pub(super) panel: Option<String>,
    pub(super) laboratory_name: Option<String>,
    pub(super) analyte_name: String,
    pub(super) result_text: String,
    pub(super) numeric_result: Option<f64>,
    pub(super) comparator: Option<String>,
    pub(super) unit: Option<String>,
    pub(super) reference_text: Option<String>,
    pub(super) reference_low: Option<f64>,
    pub(super) reference_high: Option<f64>,
    pub(super) interpretation_note: Option<String>,
    pub(super) abnormal_flag: String,
    pub(crate) source_country: Option<String>,
    pub(crate) source_import_id: Option<Uuid>,
    pub(crate) source_candidate_id: Option<String>,
    pub(super) source_page: Option<i32>,
}

#[allow(clippy::result_large_err)]
pub(crate) fn normalize_patient_lab_result_payload(
    raw_body: &Value,
) -> Result<NormalizedPatientLabResult, axum::response::Response> {
    let body = serde_json::from_value::<CreatePatientLabResultRequest>(raw_body.clone()).map_err(
        |_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid lab result payload",
            )
        },
    )?;
    let measured_at = parse_clinical_timestamp(&body.measured_at, "measured_at")?;
    let measured_at_precision =
        if chrono::NaiveDate::parse_from_str(body.measured_at.trim(), "%Y-%m-%d").is_ok() {
            "date"
        } else {
            "datetime"
        };
    let analyte_name = body.analyte_name.trim().to_string();
    let result_text = body.result_text.trim().to_string();
    if analyte_name.is_empty() || analyte_name.len() > 160 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid analyte_name",
        ));
    }
    if result_text.is_empty() || result_text.len() > 160 {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid result_text"));
    }
    let panel = normalize_optional_text(body.panel, "panel", 160)?;
    let laboratory_name = normalize_optional_text(body.laboratory_name, "laboratory_name", 160)?;
    let unit = normalize_optional_text(body.unit, "unit", 80)?;
    let reference_text = normalize_optional_text(body.reference_text, "reference_text", 240)?;
    let interpretation_note =
        normalize_optional_text(body.interpretation_note, "interpretation_note", 4000)?;
    let source_candidate_id =
        normalize_optional_text(body.source_candidate_id, "source_candidate_id", 128)?;
    if body.numeric_result.is_some_and(|value| !value.is_finite())
        || body.reference_low.is_some_and(|value| !value.is_finite())
        || body.reference_high.is_some_and(|value| !value.is_finite())
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Laboratory numbers must be finite",
        ));
    }
    if matches!((body.reference_low, body.reference_high), (Some(low), Some(high)) if low > high) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid reference range",
        ));
    }
    let comparator = match body.comparator.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value @ ("<" | "<=" | "=" | ">=" | ">")) => Some(value.to_string()),
        Some(_) => {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid comparator"));
        }
    };
    let abnormal_flag = body.abnormal_flag.as_deref().unwrap_or("unknown").trim();
    if !matches!(
        abnormal_flag,
        "normal" | "low" | "high" | "abnormal" | "unknown"
    ) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid abnormal_flag",
        ));
    }
    if body.source_page.is_some_and(|page| page <= 0) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid source_page"));
    }
    let source_country = match body.source_country {
        Some(value) => {
            let normalized = value.trim();
            if normalized != value
                || normalized.len() != 2
                || !normalized.bytes().all(|byte| byte.is_ascii_uppercase())
                || !is_iso_country_code(normalized)
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid source_country",
                ));
            }
            Some(normalized.to_string())
        }
        None => None,
    };
    if body.source_import_id.is_some() != source_candidate_id.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source_import_id and source_candidate_id are required together",
        ));
    }
    if body.source_import_id.is_some()
        && measured_at_precision == "datetime"
        && chrono::DateTime::parse_from_rfc3339(body.measured_at.trim()).is_err()
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Imported lab measured_at must be a date or include an explicit timezone offset",
        ));
    }

    Ok(NormalizedPatientLabResult {
        measured_at,
        measured_at_precision,
        panel,
        laboratory_name,
        analyte_name,
        result_text,
        numeric_result: body.numeric_result,
        comparator,
        unit,
        reference_text,
        reference_low: body.reference_low,
        reference_high: body.reference_high,
        interpretation_note,
        abnormal_flag: abnormal_flag.to_string(),
        source_country,
        source_import_id: body.source_import_id,
        source_candidate_id,
        source_page: body.source_page,
    })
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_patient_lab_result_correction_payload(
    raw_body: &Value,
) -> Result<(NormalizedPatientLabResult, String), axum::response::Response> {
    const EDITABLE_FIELDS: &[&str] = &[
        "measured_at",
        "panel",
        "laboratory_name",
        "analyte_name",
        "result_text",
        "numeric_result",
        "comparator",
        "unit",
        "reference_text",
        "reference_low",
        "reference_high",
        "interpretation_note",
        "abnormal_flag",
        "correction_note",
    ];

    let Some(object) = raw_body.as_object() else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lab result correction payload",
        ));
    };
    if object
        .keys()
        .any(|key| !EDITABLE_FIELDS.contains(&key.as_str()))
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lab result correction payload",
        ));
    }
    let correction_note = object
        .get("correction_note")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.chars().count() <= 500)
        .ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "correction_note is required and must not exceed 500 characters",
            )
        })?
        .to_string();

    let mut measurement = raw_body.clone();
    measurement
        .as_object_mut()
        .expect("validated lab correction object")
        .remove("correction_note");
    let normalized = normalize_patient_lab_result_payload(&measurement)?;
    validate_patient_lab_result_correction_consistency(&normalized)?;
    Ok((normalized, correction_note))
}

pub(super) enum ParsedLabResultText {
    Textual,
    ComplexTextual,
    InvalidNumeric,
    Numeric {
        candidates: Vec<f64>,
        comparator: Option<&'static str>,
        unit_suffix: Option<String>,
        annotated_flag: Option<&'static str>,
    },
}

pub(super) fn split_lab_flag_annotation(value: &str) -> (&str, Option<&'static str>) {
    for (annotation, flag) in [
        ("(H)", "high"),
        ("(h)", "high"),
        ("[H]", "high"),
        ("[h]", "high"),
        ("(L)", "low"),
        ("(l)", "low"),
        ("[L]", "low"),
        ("[l]", "low"),
        ("(A)", "abnormal"),
        ("(a)", "abnormal"),
        ("[A]", "abnormal"),
        ("[a]", "abnormal"),
        ("(N)", "normal"),
        ("(n)", "normal"),
        ("[N]", "normal"),
        ("[n]", "normal"),
    ] {
        if let Some(unit) = value.strip_suffix(annotation) {
            return (unit.trim_end(), Some(flag));
        }
    }
    (value, None)
}

pub(super) fn plausible_lab_unit_suffix(value: &str) -> bool {
    let Some(first) = value.chars().next() else {
        return false;
    };
    (first.is_alphabetic()
        || first.is_ascii_digit()
        || matches!(first, '/' | '%' | '‰' | 'µ' | 'μ' | '°'))
        && !value
            .chars()
            .any(|character| matches!(character, ':' | ';' | '+' | '(' | ')' | '[' | ']'))
        && (value.chars().any(char::is_alphanumeric) || matches!(value, "%" | "‰"))
}

pub(super) fn grouped_lab_integer(value: &str, separator: char) -> bool {
    let groups = value.split(separator).collect::<Vec<_>>();
    groups.len() > 1
        && (1..=3).contains(&groups[0].len())
        && groups[0].bytes().all(|byte| byte.is_ascii_digit())
        && groups[1..]
            .iter()
            .all(|group| group.len() == 3 && group.bytes().all(|byte| byte.is_ascii_digit()))
}

pub(super) fn parse_localized_lab_number_candidates(token: &str) -> Vec<f64> {
    let (sign, unsigned) = if let Some(rest) = token.strip_prefix('-') {
        ("-", rest)
    } else {
        ("", token.strip_prefix('+').unwrap_or(token))
    };
    let (mantissa, exponent) = unsigned.find(['e', 'E']).map_or((unsigned, ""), |index| {
        (&unsigned[..index], &unsigned[index..])
    });
    let dots = mantissa.matches('.').count();
    let commas = mantissa.matches(',').count();
    let mut normalized = Vec::new();

    if dots == 0 && commas == 0 {
        if !mantissa.is_empty() && mantissa.bytes().all(|byte| byte.is_ascii_digit()) {
            normalized.push(mantissa.to_string());
        }
    } else if dots == 0 || commas == 0 {
        let separator = if dots > 0 { '.' } else { ',' };
        let separator_count = dots + commas;
        if separator_count == 1 {
            let (integer, fraction) = mantissa
                .split_once(separator)
                .expect("single localized numeric separator");
            if (integer.is_empty() || integer.bytes().all(|byte| byte.is_ascii_digit()))
                && !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
            {
                normalized.push(format!(
                    "{}.{}",
                    if integer.is_empty() { "0" } else { integer },
                    fraction
                ));
            }
        }
        if grouped_lab_integer(mantissa, separator) {
            normalized.push(mantissa.replace(separator, ""));
        }
    } else {
        let last_dot = mantissa.rfind('.').expect("dot count checked");
        let last_comma = mantissa.rfind(',').expect("comma count checked");
        let (decimal_separator, grouping_separator, decimal_index) = if last_comma > last_dot {
            (',', '.', last_comma)
        } else {
            ('.', ',', last_dot)
        };
        let integer = &mantissa[..decimal_index];
        let fraction = &mantissa[decimal_index + decimal_separator.len_utf8()..];
        let valid_integer = if integer.contains(grouping_separator) {
            grouped_lab_integer(integer, grouping_separator)
        } else {
            !integer.is_empty() && integer.bytes().all(|byte| byte.is_ascii_digit())
        };
        if valid_integer
            && !fraction.is_empty()
            && fraction.bytes().all(|byte| byte.is_ascii_digit())
        {
            normalized.push(format!(
                "{}.{}",
                integer.replace(grouping_separator, ""),
                fraction
            ));
        }
    }

    let mut candidates = Vec::new();
    for mantissa in normalized {
        if let Ok(value) = format!("{sign}{mantissa}{exponent}").parse::<f64>()
            && value.is_finite()
            && !candidates
                .iter()
                .any(|candidate| lab_numbers_match(*candidate, value))
        {
            candidates.push(value);
        }
    }
    candidates
}

pub(super) fn parse_lab_result_text_projection(result_text: &str) -> ParsedLabResultText {
    let trimmed = result_text.trim();
    let (comparator, numeric_text) = if let Some(rest) = trimmed.strip_prefix("<=") {
        (Some("<="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix(">=") {
        (Some(">="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('≤') {
        (Some("<="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('≥') {
        (Some(">="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('<') {
        (Some("<"), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('>') {
        (Some(">"), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('=') {
        (Some("="), rest.trim_start())
    } else {
        (None, trimmed)
    };
    let Some(first_character) = numeric_text.chars().next() else {
        return if comparator.is_some() {
            ParsedLabResultText::InvalidNumeric
        } else {
            ParsedLabResultText::Textual
        };
    };
    if !first_character.is_ascii_digit() && !matches!(first_character, '+' | '-' | '.' | ',') {
        return if comparator.is_some() {
            ParsedLabResultText::InvalidNumeric
        } else {
            ParsedLabResultText::Textual
        };
    }

    let mut index = 0usize;
    let mut token = String::new();
    if matches!(first_character, '+' | '-') {
        token.push(first_character);
        index += first_character.len_utf8();
    }
    let mut digit_count = 0usize;
    while index < numeric_text.len() {
        let character = numeric_text[index..]
            .chars()
            .next()
            .expect("index remains on a character boundary");
        if character.is_ascii_digit() || matches!(character, '.' | ',') {
            digit_count += usize::from(character.is_ascii_digit());
            token.push(character);
            index += character.len_utf8();
            continue;
        }
        if character.is_whitespace() {
            let mut after_spaces = index;
            while after_spaces < numeric_text.len() {
                let next = numeric_text[after_spaces..]
                    .chars()
                    .next()
                    .expect("index remains on a character boundary");
                if !next.is_whitespace() {
                    break;
                }
                after_spaces += next.len_utf8();
            }
            if after_spaces < numeric_text.len()
                && numeric_text[after_spaces..]
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_ascii_digit())
            {
                index = after_spaces;
                continue;
            }
        }
        break;
    }
    if digit_count == 0 {
        return ParsedLabResultText::InvalidNumeric;
    }
    if index < numeric_text.len()
        && numeric_text[index..]
            .chars()
            .next()
            .is_some_and(|character| matches!(character, 'e' | 'E'))
    {
        token.push('e');
        index += 1;
        if index < numeric_text.len()
            && numeric_text[index..]
                .chars()
                .next()
                .is_some_and(|character| matches!(character, '+' | '-'))
        {
            token.push(numeric_text.as_bytes()[index] as char);
            index += 1;
        }
        let exponent_digits_start = index;
        while index < numeric_text.len() && numeric_text.as_bytes()[index].is_ascii_digit() {
            token.push(numeric_text.as_bytes()[index] as char);
            index += 1;
        }
        if index == exponent_digits_start {
            return ParsedLabResultText::InvalidNumeric;
        }
    }

    let candidates = parse_localized_lab_number_candidates(&token);
    if candidates.is_empty() {
        return ParsedLabResultText::InvalidNumeric;
    }
    let raw_suffix = numeric_text[index..].trim();
    let (unit_suffix, annotated_flag) = split_lab_flag_annotation(raw_suffix);
    if !unit_suffix.is_empty() && !plausible_lab_unit_suffix(unit_suffix) {
        return if comparator.is_some() {
            ParsedLabResultText::InvalidNumeric
        } else {
            ParsedLabResultText::ComplexTextual
        };
    }
    ParsedLabResultText::Numeric {
        candidates,
        comparator,
        unit_suffix: (!unit_suffix.is_empty()).then(|| unit_suffix.to_string()),
        annotated_flag,
    }
}

pub(super) fn normalized_lab_unit(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn lab_numbers_match(left: f64, right: f64) -> bool {
    let tolerance = left.abs().max(right.abs()).max(1.0) * 1e-9;
    (left - right).abs() <= tolerance
}

pub(super) fn canonical_lab_comparator(value: Option<&str>) -> &str {
    match value {
        None | Some("") | Some("=") => "=",
        Some(value) => value,
    }
}

pub(super) fn unambiguous_lab_flag(
    numeric_result: f64,
    comparator: Option<&str>,
    reference_low: f64,
    reference_high: f64,
) -> Option<&'static str> {
    match comparator {
        None | Some("") | Some("=") => Some(if numeric_result < reference_low {
            "low"
        } else if numeric_result > reference_high {
            "high"
        } else {
            "normal"
        }),
        Some("<") if numeric_result <= reference_low => Some("low"),
        Some("<=") if numeric_result < reference_low => Some("low"),
        Some(">") if numeric_result >= reference_high => Some("high"),
        Some(">=") if numeric_result > reference_high => Some("high"),
        _ => None,
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_patient_lab_result_correction_consistency(
    lab: &NormalizedPatientLabResult,
) -> Result<(), axum::response::Response> {
    match parse_lab_result_text_projection(&lab.result_text) {
        ParsedLabResultText::Textual | ParsedLabResultText::ComplexTextual => {
            if lab.numeric_result.is_some() || lab.comparator.is_some() {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Textual or complex result_text cannot retain numeric_result or comparator",
                ));
            }
        }
        ParsedLabResultText::InvalidNumeric => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid numeric result_text",
            ));
        }
        ParsedLabResultText::Numeric {
            candidates,
            comparator,
            unit_suffix,
            annotated_flag,
        } => {
            let Some(numeric_result) = lab.numeric_result else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Numeric result_text requires numeric_result",
                ));
            };
            if !candidates
                .iter()
                .any(|candidate| lab_numbers_match(*candidate, numeric_result))
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text does not match numeric_result",
                ));
            }
            if canonical_lab_comparator(comparator)
                != canonical_lab_comparator(lab.comparator.as_deref())
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text comparator does not match comparator",
                ));
            }
            if let Some(unit_suffix) = unit_suffix
                && lab.unit.as_deref().is_none_or(|unit| {
                    normalized_lab_unit(unit) != normalized_lab_unit(&unit_suffix)
                })
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text unit does not match unit",
                ));
            }
            if annotated_flag.is_some_and(|expected| lab.abnormal_flag != expected) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text abnormal annotation contradicts abnormal_flag",
                ));
            }
        }
    }

    if let (Some(numeric_result), Some(reference_low), Some(reference_high)) =
        (lab.numeric_result, lab.reference_low, lab.reference_high)
        && let Some(expected) = unambiguous_lab_flag(
            numeric_result,
            lab.comparator.as_deref(),
            reference_low,
            reference_high,
        )
        && lab.abnormal_flag != expected
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "abnormal_flag contradicts numeric_result and reference range",
        ));
    }
    Ok(())
}
