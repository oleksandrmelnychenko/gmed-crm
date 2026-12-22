use axum::{Router, http::StatusCode, response::Response};
use uuid::Uuid;

use crate::{auth::middleware::AuthUser, state::AppState};

#[allow(unused_imports)]
pub use gmed_mod_analytics::concierge_expenses::*;

#[derive(Clone, Copy)]
struct ServerConciergeExpensesDeps;

impl ConciergeExpensesDeps for ServerConciergeExpensesDeps {
    fn max_file_size(&self) -> usize {
        super::documents::MAX_FILE_SIZE
    }

    fn external_invoice_service_required(&self) -> &'static str {
        super::orders::EXTERNAL_INVOICE_SERVICE_REQUIRED
    }

    fn coded_err(&self, status: StatusCode, code: &str, message: &str) -> Response {
        super::contracts::coded_err(status, code, message)
    }

    async fn can_access_order(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
    ) -> Result<bool, Response> {
        super::orders::can_access_order_preparation(state, auth, order_id, None).await
    }

    fn ensure_task_for_service(
        &self,
        state: &AppState,
        service_id: Uuid,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::concierge_services::ensure_task_for_service(state, service_id)
    }

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send {
        super::documents::read_document_storage_bytes(
            document_id,
            storage_key,
            mime_type,
            original_filename,
            auto_name,
        )
    }

    fn store_document_blob(
        &self,
        data: &[u8],
        original_filename: &str,
    ) -> impl std::future::Future<Output = Result<(i64, String, String), Response>> + Send {
        super::documents::store_document_blob(data, original_filename)
    }

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::documents::remove_document_blob(storage_key)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerConciergeExpensesDeps)
}
