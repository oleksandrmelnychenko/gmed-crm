use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::documents::{
    DocumentPatientScope, MAX_FILE_SIZE, NewStoredDocument, caller_can_view_document,
    load_assignment_set, persist_document_file, remove_document_blob,
};
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::provider_documents::*;

#[derive(Clone, Copy)]
struct ServerProviderDocumentsDeps;

impl ProviderDocumentsDeps for ServerProviderDocumentsDeps {
    type DocumentScope = DocumentPatientScope;

    fn max_file_size(&self) -> usize {
        MAX_FILE_SIZE
    }

    fn load_assignment_set(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::DocumentScope, axum::response::Response>> + Send
    {
        load_assignment_set(state, auth)
    }

    fn caller_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
        assignments: &Self::DocumentScope,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        caller_can_view_document(state, auth, document_id, assignments)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_edit_access(state, auth, patient_id)
    }

    async fn persist_provider_document(
        &self,
        state: &AppState,
        data: &[u8],
        input: &ProviderDocumentPersistInput<'_>,
    ) -> Result<(Uuid, i64, String, String), axum::response::Response> {
        let stored = NewStoredDocument {
            medical_specialty: None,
            document_id: None,
            document_number: None,
            patient_id: input.patient_id,
            lead_id: None,
            order_id: None,
            appointment_id: None,
            auto_name: input.auto_name,
            original_filename: input.original_filename,
            art: if input.is_medical {
                "medical_document"
            } else {
                "provider_document"
            },
            category: Some(if input.is_medical {
                "medical"
            } else {
                "provider"
            }),
            status: "active",
            visibility: "internal",
            is_medical: input.is_medical,
            mime_type: input.mime_type,
            klinik: Some(input.provider_name),
            ursprung: Some("provider_upload"),
            notes: input.notes,
            document_direction: Some("incoming"),
            document_variant: Some("original"),
            document_language: None,
            access_category: Some(if input.is_medical {
                "medical"
            } else {
                "provider"
            }),
            document_date: None,
            source_person: None,
            source_institution: Some(input.provider_name),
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

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send {
        remove_document_blob(storage_key)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerProviderDocumentsDeps)
}
