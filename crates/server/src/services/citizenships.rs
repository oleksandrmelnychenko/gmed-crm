use crate::routes::patients::ISO_3166_ALPHA_2_COUNTRY_CODES;

pub const MAX_CITIZENSHIPS: usize = 10;

pub const INVALID_CITIZENSHIP: &str = "Invalid citizenship (ISO 3166-1 alpha-2 code expected)";
pub const TOO_MANY_CITIZENSHIPS: &str = "Too many citizenships";
pub const INVALID_COUNTRY: &str = "Invalid country (ISO 3166-1 alpha-2 code expected)";

pub fn is_country_code(value: &str) -> bool {
    let code = value.trim().to_ascii_uppercase();
    code.len() == 2 && ISO_3166_ALPHA_2_COUNTRY_CODES.contains(&code.as_str())
}

pub fn normalize_citizenships(values: &[String]) -> Result<Vec<String>, &'static str> {
    let mut codes: Vec<String> = Vec::with_capacity(values.len());
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !is_country_code(trimmed) {
            return Err(INVALID_CITIZENSHIP);
        }
        let code = trimmed.to_ascii_uppercase();
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    if codes.len() > MAX_CITIZENSHIPS {
        return Err(TOO_MANY_CITIZENSHIPS);
    }
    Ok(codes)
}

pub fn normalize_country_code(value: Option<&str>) -> Result<Option<String>, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) if is_country_code(value) => Ok(Some(value.to_ascii_uppercase())),
        Some(_) => Err(INVALID_COUNTRY),
    }
}

pub fn lead_citizenships(
    stored: &[String],
    legacy_registration_country: Option<&str>,
) -> Vec<String> {
    let stored: Vec<String> = stored
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect();
    if !stored.is_empty() {
        return stored;
    }
    legacy_registration_country
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| vec![value.to_string()])
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn citizenships_are_upper_case_unique_and_known() {
        assert_eq!(
            normalize_citizenships(&strings(&["de", " UA ", "DE", ""])).unwrap(),
            strings(&["DE", "UA"])
        );
        assert_eq!(
            normalize_citizenships(&strings(&["XX"])),
            Err(INVALID_CITIZENSHIP)
        );
        assert_eq!(
            normalize_citizenships(&strings(&["Germany"])),
            Err(INVALID_CITIZENSHIP)
        );
        assert!(normalize_citizenships(&[]).unwrap().is_empty());
    }

    #[test]
    fn the_stored_citizenships_win_over_the_legacy_registration_country() {
        assert_eq!(
            lead_citizenships(&strings(&["DE", "UA"]), Some("IR")),
            strings(&["DE", "UA"])
        );
        assert_eq!(lead_citizenships(&[], Some(" Iran ")), strings(&["Iran"]));
        assert_eq!(
            lead_citizenships(&strings(&[" "]), Some("UA")),
            strings(&["UA"])
        );
        assert!(lead_citizenships(&[], Some("  ")).is_empty());
        assert!(lead_citizenships(&[], None).is_empty());
    }

    #[test]
    fn too_many_citizenships_are_rejected() {
        let codes = strings(&[
            "DE", "AT", "CH", "FR", "IT", "ES", "PT", "NL", "BE", "LU", "PL",
        ]);
        assert_eq!(normalize_citizenships(&codes), Err(TOO_MANY_CITIZENSHIPS));
    }

    #[test]
    fn country_code_is_optional_and_validated() {
        assert_eq!(normalize_country_code(None), Ok(None));
        assert_eq!(normalize_country_code(Some("  ")), Ok(None));
        assert_eq!(normalize_country_code(Some("at")), Ok(Some("AT".into())));
        assert_eq!(
            normalize_country_code(Some("Austria")),
            Err(INVALID_COUNTRY)
        );
    }

    #[test]
    fn mrz_iso_country_codes_match_patient_profile_list() {
        assert_eq!(
            gmed_identity_ocr::mrz::ISO_3166_ALPHA_2_COUNTRY_CODES,
            ISO_3166_ALPHA_2_COUNTRY_CODES
        );
    }
}
