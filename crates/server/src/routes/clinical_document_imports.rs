use axum::Router;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::routes::documents::{
    DocumentPatientScope, caller_can_view_document, current_user_can_use_document,
    current_user_can_view_document, load_assignment_set, read_document_storage_bytes,
};
use crate::routes::patients::{
    has_patient_access, has_patient_edit_access, normalize_patient_lab_result_payload,
    normalize_patient_vital_measurement_payload,
};
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_clinical::clinical_document_imports::*;

#[derive(Clone, Copy)]
struct ServerClinicalDocumentImportsDeps;

impl ClinicalDocumentImportsDeps for ServerClinicalDocumentImportsDeps {
    type DocumentScope = DocumentPatientScope;

    fn nfkc(&self, value: &str) -> String {
        value.nfkc().collect()
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        has_patient_access(state, auth, patient_id)
    }

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        has_patient_edit_access(state, auth, patient_id)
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

    fn current_user_can_view_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        current_user_can_view_document(state, auth, document_id)
    }

    fn current_user_can_use_document(
        &self,
        state: &AppState,
        auth: &AuthUser,
        document_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        current_user_can_use_document(state, auth, document_id)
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

    fn validate_lab_result_payload(
        &self,
        raw_body: &Value,
    ) -> Result<NormalizedCandidateProvenance, axum::response::Response> {
        let lab = normalize_patient_lab_result_payload(raw_body)?;
        Ok(NormalizedCandidateProvenance {
            source_candidate_id: lab.source_candidate_id,
            source_import_id: lab.source_import_id,
            source_country: lab.source_country,
        })
    }

    fn validate_vital_measurement_payload(
        &self,
        raw_body: &Value,
    ) -> Result<NormalizedCandidateProvenance, axum::response::Response> {
        let vital = normalize_patient_vital_measurement_payload(raw_body)?;
        Ok(NormalizedCandidateProvenance {
            source_candidate_id: vital.source_candidate_id,
            source_import_id: vital.source_import_id,
            source_country: vital.source_country,
        })
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerClinicalDocumentImportsDeps)
}
