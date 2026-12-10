//! Names of medical specialisations for server-printed documents.
//!
//! `provider_doctors.fachbereich` (and `providers.fachbereich`) stores the
//! catalogue key («innere_medizin»), which documents printed raw (owner
//! 2026-12-10, clinical summary «… | innere_medizin | …»). The catalogue
//! `medical_specializations` is the one source of names, as in the frontend
//! (`specialization-labels.ts`); deactivated and soft-deleted rows are loaded
//! too so legacy keys still get a name. A value the catalogue does not know
//! is free text and prints as typed.

use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Names {
    de: Option<String>,
    en: Option<String>,
    ru: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SpecializationLabels {
    by_key: HashMap<String, Names>,
}

/// The same key the frontend matches on: case, `_`/`-` and spacing ignored.
pub fn normalize_specialization_key(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .split(|c: char| c == '_' || c == '-' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

impl SpecializationLabels {
    pub async fn load(db: &sqlx::PgPool) -> Result<Self, sqlx::Error> {
        let rows = sqlx::query_as::<_, (String, Option<String>, Option<String>, Option<String>)>(
            "SELECT code, name_de, name_en, name_ru FROM medical_specializations \
             ORDER BY (deleted_at IS NULL) ASC, is_active ASC, sort_order DESC, code DESC",
        )
        .fetch_all(db)
        .await?;
        Ok(Self::from_rows(rows))
    }

    /// Rows `(code, name_de, name_en, name_ru)`. A later row wins a shared key,
    /// so `load` orders active catalogue rows last.
    pub fn from_rows<I>(rows: I) -> Self
    where
        I: IntoIterator<Item = (String, Option<String>, Option<String>, Option<String>)>,
    {
        let mut by_key = HashMap::new();
        for (code, de, en, ru) in rows {
            let names = Names {
                de: clean(de),
                en: clean(en),
                ru: clean(ru),
            };
            // A code is the stronger match than another row's name.
            for key in [names.de.clone(), names.en.clone(), names.ru.clone()]
                .into_iter()
                .flatten()
            {
                by_key.insert(normalize_specialization_key(&key), names.clone());
            }
            by_key.insert(normalize_specialization_key(&code), names);
        }
        by_key.remove("");
        Self { by_key }
    }

    /// The catalogue name in `language` («ru»/«uk» Russian, «en» English,
    /// anything else German), German when that name is missing; `None` when
    /// the catalogue does not know the value.
    pub fn lookup(&self, value: &str, language: &str) -> Option<String> {
        let names = self.by_key.get(&normalize_specialization_key(value))?;
        let own = match language {
            "ru" | "uk" => names.ru.clone(),
            "en" => names.en.clone(),
            _ => None,
        };
        own.or_else(|| names.de.clone())
    }

    /// `lookup`, else the value as typed (trimmed).
    pub fn label(&self, value: &str, language: &str) -> String {
        self.lookup(value, language)
            .unwrap_or_else(|| value.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        code: &str,
        de: &str,
        en: &str,
        ru: &str,
    ) -> (String, Option<String>, Option<String>, Option<String>) {
        (
            code.to_string(),
            Some(de.to_string()),
            Some(en.to_string()),
            Some(ru.to_string()),
        )
    }

    fn labels() -> SpecializationLabels {
        SpecializationLabels::from_rows([
            row(
                "innere_medizin",
                "Innere Medizin",
                "Innere Medizin",
                "Внутренние болезни",
            ),
            row(
                "endokrinologie_und_diabetologie",
                "Endokrinologie und Diabetologie",
                "Endokrinologie und Diabetologie",
                "Эндокринология и диабетология",
            ),
            (
                "vorsorge".to_string(),
                Some("Vorsorge".to_string()),
                None,
                None,
            ),
        ])
    }

    #[test]
    fn catalogue_key_prints_its_name_in_the_document_language() {
        let labels = labels();
        assert_eq!(labels.label("innere_medizin", "de"), "Innere Medizin");
        assert_eq!(labels.label("innere_medizin", "ru"), "Внутренние болезни");
        assert_eq!(
            labels.label(" Endokrinologie-und_Diabetologie ", "ru"),
            "Эндокринология и диабетология"
        );
        // A typed catalogue name also resolves.
        assert_eq!(labels.label("innere medizin", "ru"), "Внутренние болезни");
        // No Russian name: German.
        assert_eq!(labels.label("vorsorge", "ru"), "Vorsorge");
    }

    #[test]
    fn free_text_prints_as_typed() {
        let labels = labels();
        assert_eq!(labels.lookup("Sportmedizin (privat)", "de"), None);
        assert_eq!(
            labels.label("  Sportmedizin (privat) ", "ru"),
            "Sportmedizin (privat)"
        );
        assert_eq!(labels.label("", "de"), "");
    }

    #[test]
    fn key_normalization_matches_the_frontend() {
        assert_eq!(
            normalize_specialization_key("  Innere_Medizin--Vorsorge  x"),
            "innere medizin vorsorge x"
        );
    }
}
