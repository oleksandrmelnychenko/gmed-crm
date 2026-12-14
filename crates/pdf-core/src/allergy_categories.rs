pub const CRITICAL_ALLERGY_CATEGORIES: &[&str] =
    &["medication", "plaster", "contrast_media", "iodine", "latex"];

pub const ALLERGY_CATEGORIES: &[&str] = &[
    "medication",
    "plaster",
    "contrast_media",
    "iodine",
    "latex",
    "other",
    NO_KNOWN_ALLERGIES,
];

pub const NO_KNOWN_ALLERGIES: &str = "none";

pub fn is_critical_allergy_category(category: Option<&str>) -> bool {
    category.is_some_and(|value| CRITICAL_ALLERGY_CATEGORIES.contains(&value))
}

pub fn allergy_category_sort_rank(category: Option<&str>) -> u8 {
    match category {
        Some("medication") => 0,
        Some("plaster") => 1,
        Some("contrast_media") => 2,
        Some("iodine") => 3,
        Some("latex") => 4,
        Some("other") => 5,
        Some(NO_KNOWN_ALLERGIES) => 7,
        _ => 6,
    }
}

pub fn parse_allergy_category_input(
    is_allergie: bool,
    raw: Option<&str>,
) -> Result<Option<&'static str>, &'static str> {
    if !is_allergie {
        return Ok(None);
    }
    let Some(trimmed) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let lower = trimmed.to_ascii_lowercase();
    ALLERGY_CATEGORIES
        .iter()
        .copied()
        .find(|candidate| *candidate == lower)
        .map(Some)
        .ok_or("Invalid allergy_category")
}
