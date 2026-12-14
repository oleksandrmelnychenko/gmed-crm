use uuid::Uuid;

use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::retention::*;

#[derive(Clone, Copy)]
struct ServerRetentionDeps;

impl RetentionDeps for ServerRetentionDeps {
    async fn has_open_business_in_tx(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        patient_id: Uuid,
    ) -> Result<bool, sqlx::Error> {
        Ok(
            !super::admin_compliance::load_open_business_in_tx(tx, patient_id)
                .await?
                .is_empty(),
        )
    }
}

pub async fn flag_expired_patient_files(
    state: &AppState,
) -> Result<RetentionSweepReport, sqlx::Error> {
    flag_expired_patient_files_with_deps(&ServerRetentionDeps, state).await
}

pub async fn requeue_closed_business_holds(state: &AppState) -> Result<u64, sqlx::Error> {
    requeue_closed_business_holds_with_deps(&ServerRetentionDeps, state).await
}
