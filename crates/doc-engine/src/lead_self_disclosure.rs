use uuid::Uuid;

pub const TEMPLATE: &str = "lead_self_disclosure";

pub const RECORDED_BY_GMED_KEY: &str = "_recorded_by_gmed";

pub fn required(converted_patient_id: Option<Uuid>, repeat_patient_id: Option<Uuid>) -> bool {
    converted_patient_id.is_none() && repeat_patient_id.is_none()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub required: bool,
    pub signed: bool,
}

pub async fn status(db: &sqlx::PgPool, lead_id: Uuid) -> Result<Status, sqlx::Error> {
    let row: Option<(Option<Uuid>, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT l.converted_patient_id, l.repeat_patient_id,
                EXISTS(SELECT 1 FROM documents d
                       WHERE d.lead_id = l.id
                         AND d.generated_template_id = $2
                         AND d.status = 'active'
                         AND d.file_deleted_at IS NULL
                         AND d.signed_at IS NOT NULL
                         -- A form GMED recorded counts until the lead sends
                         -- the request through the cabinet.
                         AND NOT (l.portal_submitted_at IS NOT NULL
                                  AND COALESCE((d.generated_bindings ->> $3)::boolean, false)))
         FROM leads l WHERE l.id = $1",
    )
    .bind(lead_id)
    .bind(TEMPLATE)
    .bind(RECORDED_BY_GMED_KEY)
    .fetch_optional(db)
    .await?;
    Ok(
        row.map_or_else(Status::default, |(converted, repeat, signed)| Status {
            required: required(converted, repeat),
            signed,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_patients_first_onboarding_requires_the_patient_form() {
        let patient = Some(Uuid::new_v4());
        assert!(required(None, None), "new patient, first onboarding");
        assert!(!required(None, patient), "repeat request of a patient");
        assert!(!required(patient, None), "already converted");
        assert!(!required(patient, patient));
    }
}
