use crate::state::AppState;

pub use gmed_medication_intel::bfarm_rote_hand::{
    BFARM_ROTE_HAND_RSS_URL, BFARM_ROTE_HAND_SOURCE_ID, BfarmConnectorError, BfarmRunOutcome,
    FetchedBfarmFeed, ParsedBfarmFeed, complete_bfarm_job_from_payload, normalize_substance_key,
    parse_bfarm_rss, run_bfarm_rote_hand_once_with_pool, spawn_bfarm_rote_hand_scheduler_with_pool,
};

pub fn spawn_bfarm_rote_hand_scheduler(state: AppState) {
    spawn_bfarm_rote_hand_scheduler_with_pool(state.db);
}

pub async fn run_bfarm_rote_hand_once(
    state: &AppState,
    worker_id: &str,
) -> Result<BfarmRunOutcome, BfarmConnectorError> {
    run_bfarm_rote_hand_once_with_pool(&state.db, worker_id).await
}
