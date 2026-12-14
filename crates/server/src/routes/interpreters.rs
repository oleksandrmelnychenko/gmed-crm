use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::documents::{
    MAX_FILE_SIZE, NewStoredDocument, persist_document_file, read_document_storage_bytes,
};
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::interpreters::*;

#[derive(Clone, Copy)]
struct ServerInterpretersDeps;

impl InterpretersDeps for ServerInterpretersDeps {
    fn max_file_size(&self) -> usize {
        MAX_FILE_SIZE
    }

    fn invalid_citizenship_message(&self) -> &'static str {
        crate::services::citizenships::INVALID_CITIZENSHIP
    }

    fn normalize_citizenships(&self, codes: &[String]) -> Result<Vec<String>, &'static str> {
        crate::services::citizenships::normalize_citizenships(codes)
    }

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, change)
    }

    async fn persist_profile_document(
        &self,
        state: &AppState,
        data: &[u8],
        input: &InterpreterProfileDocumentPersistInput<'_>,
    ) -> Result<(Uuid, i64, String, String), axum::response::Response> {
        let stored = NewStoredDocument {
            medical_specialty: None,
            document_id: None,
            document_number: None,
            patient_id: None,
            lead_id: None,
            order_id: None,
            appointment_id: None,
            auto_name: input.auto_name,
            original_filename: input.original_filename,
            art: "interpreter_profile_document",
            category: Some(input.document_kind),
            status: "active",
            visibility: "internal",
            is_medical: false,
            mime_type: input.mime_type,
            klinik: None,
            ursprung: Some("interpreter_profile"),
            notes: input.notes,
            document_direction: Some("incoming"),
            document_variant: Some("original"),
            document_language: None,
            access_category: Some("internal"),
            document_date: Some(input.document_date),
            source_person: Some("interpreter_profile"),
            source_institution: None,
            addressee_person: None,
            addressee_institution: Some("GMED"),
            financial_status: None,
            payment_due_date: None,
            payment_date: None,
            payment_method: None,
            generated_template_id: None,
            generated_bindings: None,
            generated_manual_text: None,
            version_root_document_id: None,
            replaces_document_id: None,
            version_number: 1,
            uploaded_by: input.uploaded_by,
        };
        persist_document_file(state, data, &stored).await
    }

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send {
        read_document_storage_bytes(
            document_id,
            storage_key,
            mime_type,
            original_filename,
            auto_name,
        )
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerInterpretersDeps)
}
