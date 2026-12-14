use serde_json::{Value, json};

pub const LANGUAGES: [&str; 3] = ["de", "ru", "en"];

pub const FALLBACK_LANGUAGE: &str = "en";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texts {
    pub de: String,
    pub ru: String,
    pub uk: String,
    pub en: String,
}

impl Texts {
    pub fn new(
        de: impl Into<String>,
        ru: impl Into<String>,
        uk: impl Into<String>,
        en: impl Into<String>,
    ) -> Self {
        Self {
            de: de.into(),
            ru: ru.into(),
            uk: uk.into(),
            en: en.into(),
        }
    }

    pub fn same(value: &str) -> Self {
        Self::new(value, value, value, value)
    }

    pub fn to_json(&self) -> Value {
        json!({ "de": self.de, "ru": self.ru, "uk": self.uk, "en": self.en })
    }

    pub fn in_language(&self, language: &str) -> &str {
        match language {
            "de" => &self.de,
            "ru" => &self.ru,
            _ => &self.en,
        }
    }
}

fn normalize(value: &str) -> Option<&'static str> {
    let value = value.trim().to_ascii_lowercase();
    let primary = value.split(['-', '_']).next().unwrap_or_default();
    match primary {
        "de" => Some("de"),
        "ru" => Some("ru"),
        "en" => Some("en"),
        _ => None,
    }
}

pub fn resolve(preferred_language: Option<&str>, patient_languages: &[String]) -> &'static str {
    preferred_language
        .and_then(normalize)
        .or_else(|| patient_languages.iter().find_map(|value| normalize(value)))
        .unwrap_or(FALLBACK_LANGUAGE)
}

pub fn language_sql(user_alias: &str, patient_id_sql: &str) -> String {
    format!(
        r#"COALESCE(
               (SELECT split_part(translate(lower(btrim({user_alias}.preferred_language)), '_', '-'), '-', 1)
                WHERE split_part(translate(lower(btrim({user_alias}.preferred_language)), '_', '-'), '-', 1)
                      IN ('de', 'ru', 'en')),
               (SELECT split_part(translate(lower(btrim(spoken.code)), '_', '-'), '-', 1)
                FROM patients notice_patient
                CROSS JOIN LATERAL unnest(notice_patient.languages)
                     WITH ORDINALITY AS spoken(code, position)
                WHERE notice_patient.id = {patient_id_sql}
                  AND split_part(translate(lower(btrim(spoken.code)), '_', '-'), '-', 1)
                      IN ('de', 'ru', 'en')
                ORDER BY spoken.position
                LIMIT 1),
               '{FALLBACK_LANGUAGE}'
           )"#
    )
}

pub fn text_sql(texts_param: &str, user_alias: &str, patient_id_sql: &str) -> String {
    format!(
        "COALESCE({texts_param}::jsonb ->> ({language}), {texts_param}::jsonb ->> '{FALLBACK_LANGUAGE}')",
        language = language_sql(user_alias, patient_id_sql),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_language_wins_then_the_patients_then_english() {
        let languages = |values: &[&str]| {
            values
                .iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(resolve(Some("ru"), &languages(&["de", "en"])), "ru");
        assert_eq!(resolve(Some(" DE-de "), &languages(&["ru"])), "de");
        assert_eq!(resolve(None, &languages(&["de", "en"])), "de");
        assert_eq!(resolve(Some(""), &languages(&["fr", "ru"])), "ru");
        assert_eq!(resolve(Some("uk"), &languages(&["UA", "de"])), "de");
        assert_eq!(resolve(Some("uk-UA"), &languages(&["uk"])), "en");
        assert_eq!(resolve(Some("fr"), &languages(&["en_GB"])), "en");
        assert_eq!(resolve(None, &[]), "en");
        assert_eq!(resolve(Some("fr"), &languages(&["es"])), "en");
    }

    #[test]
    fn every_language_has_its_wording() {
        let texts = Texts::new(
            "Termin bestätigt",
            "Визит подтверждён",
            "Візит підтверджено",
            "Visit confirmed",
        );
        for language in LANGUAGES {
            assert_eq!(texts.to_json()[language], texts.in_language(language));
        }
        assert_eq!(texts.in_language("fr"), "Visit confirmed");
        let sql = text_sql("$3", "u", "pa.patient_id");
        assert!(sql.contains("$3::jsonb ->> 'en'"), "{sql}");
        assert!(sql.contains("u.preferred_language"), "{sql}");
        assert!(sql.contains("notice_patient.id = pa.patient_id"), "{sql}");
    }
}
