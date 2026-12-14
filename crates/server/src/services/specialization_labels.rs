pub use gmed_pdf_core::specialization_labels::{
    SpecializationLabels, normalize_specialization_key,
};

pub async fn load(db: &sqlx::PgPool) -> Result<SpecializationLabels, sqlx::Error> {
    let rows = sqlx::query_as::<_, (String, Option<String>, Option<String>, Option<String>)>(
        "SELECT code, name_de, name_en, name_ru FROM medical_specializations \
         ORDER BY (deleted_at IS NULL) ASC, is_active ASC, sort_order DESC, code DESC",
    )
    .fetch_all(db)
    .await?;
    Ok(SpecializationLabels::from_rows(rows))
}
