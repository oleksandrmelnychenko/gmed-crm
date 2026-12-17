//! Names of a document's medical specialty, as the specialty directory has them.

use super::*;

fn named(item: &mut Value, names: &HashMap<String, (String, String)>) {
    let Some((name_de, name_ru)) = item
        .get("medical_specialty")
        .and_then(Value::as_str)
        .and_then(|key| names.get(key))
    else {
        return;
    };
    item["medical_specialty_name_de"] = json!(name_de);
    item["medical_specialty_name_ru"] = json!(name_ru);
}

/// Adds `medical_specialty_name_de` and `medical_specialty_name_ru` to
/// documents with a specialty, their previous versions included.
pub(crate) async fn attach_specialty_names(
    state: &AppState,
    items: &mut [Value],
) -> Result<(), axum::response::Response> {
    let mut keys = HashSet::new();
    for item in items.iter() {
        let versions = item.get("previous_versions").and_then(Value::as_array);
        for document in std::iter::once(item).chain(versions.into_iter().flatten()) {
            if let Some(key) = document.get("medical_specialty").and_then(Value::as_str) {
                keys.insert(key.to_string());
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
        tracing::error!(%error, "load specialty names of documents");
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
