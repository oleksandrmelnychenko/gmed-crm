//! Names of a document's category and medical specialty, as the directory has them.

use super::*;

const NAMED_KEYS: [(&str, &str, &str); 3] = [
    (
        "medical_specialty",
        "medical_specialty_name_de",
        "medical_specialty_name_ru",
    ),
    ("category", "category_name_de", "category_name_ru"),
    (
        "document_category",
        "document_category_name_de",
        "document_category_name_ru",
    ),
];

fn named(item: &mut Value, names: &HashMap<String, (String, String)>) {
    for (field, field_de, field_ru) in NAMED_KEYS {
        let Some((name_de, name_ru)) = item
            .get(field)
            .and_then(Value::as_str)
            .and_then(|key| names.get(key))
        else {
            continue;
        };
        item[field_de] = json!(name_de);
        item[field_ru] = json!(name_ru);
    }
}

/// Adds the German and Russian names of the category and the specialty to
/// documents, their previous versions included.
pub(crate) async fn attach_directory_names(
    state: &AppState,
    items: &mut [Value],
) -> Result<(), axum::response::Response> {
    let mut keys = HashSet::new();
    for item in items.iter() {
        let versions = item.get("previous_versions").and_then(Value::as_array);
        for document in std::iter::once(item).chain(versions.into_iter().flatten()) {
            for (field, _, _) in NAMED_KEYS {
                if let Some(key) = document.get(field).and_then(Value::as_str) {
                    keys.insert(key.to_string());
                }
            }
        }
    }
    if keys.is_empty() {
        return Ok(());
    }
    let names = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id, name_de, COALESCE(name_ru, name_de) FROM ref_document_categories WHERE id = ANY($1)",
    )
    .bind(keys.into_iter().collect::<Vec<_>>())
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, "load directory names of documents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load documents",
        )
    })?
    .into_iter()
    .map(|(id, name_de, name_ru)| (id, (name_de, name_ru)))
    .collect::<HashMap<_, _>>();
    for item in items {
        named(item, &names);
        if let Some(versions) = item
            .get_mut("previous_versions")
            .and_then(Value::as_array_mut)
        {
            for version in versions {
                named(version, &names);
            }
        }
    }
    Ok(())
}
