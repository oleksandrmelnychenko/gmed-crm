#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod bmp_imports;
pub mod cases;
pub mod clinical_document_imports;
pub mod drug_products;
pub mod interpreters;
pub mod medication_identity;
pub mod medication_intelligence;
pub mod patient_vaccinations;
pub mod provider_documents;
pub mod providers;

#[cfg(test)]
mod router_wiring_tests {
    use axum::response::Response;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use serde_json::Value;
    use uuid::Uuid;

    use crate::{
        bmp_imports::BmpImportsDeps,
        cases::{CasePatientViewRuleSummary, CasesDeps},
        clinical_document_imports::{ClinicalDocumentImportsDeps, NormalizedCandidateProvenance},
        drug_products::DrugProductsDeps,
        interpreters::{InterpreterProfileDocumentPersistInput, InterpretersDeps},
        medication_identity::MedicationIdentityDeps,
        patient_vaccinations::PatientVaccinationsDeps,
        provider_documents::{ProviderDocumentPersistInput, ProviderDocumentsDeps},
        providers::{PatientViewRuleScopeData, ProvidersDeps},
    };

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubScope;

    impl BmpImportsDeps for StubDeps {
        async fn ensure_patient_processing_allows(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
            _blocked: &str,
        ) -> Result<(), Response> {
            Ok(())
        }
    }

    impl MedicationIdentityDeps for StubDeps {
        async fn ensure_patient_processing_allows(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
            _blocked: &str,
        ) -> Result<(), Response> {
            Ok(())
        }
    }

    impl DrugProductsDeps for StubDeps {
        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }
    }

    impl PatientVaccinationsDeps for StubDeps {
        fn require_clinical_record_access(&self, _auth: &AuthUser) -> Result<(), Response> {
            Ok(())
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn load_patient_clinical_retention_years(
            &self,
            _state: &AppState,
            default: i64,
        ) -> i64 {
            default
        }

        async fn load_vaccinations_snapshot(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _patient_id: Uuid,
        ) -> Result<Value, sqlx::Error> {
            Ok(Value::Null)
        }

        async fn log_vaccinations_version(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _patient_id: Uuid,
            _user_id: Uuid,
            _retention_years: i64,
            _old_value: Value,
            _new_value: Value,
        ) -> Result<(), sqlx::Error> {
            Ok(())
        }
    }

    impl ProvidersDeps for StubDeps {
        async fn load_patient_view_rules(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<PatientViewRuleScopeData, Response> {
            Ok(PatientViewRuleScopeData {
                allowed_record_ids: Vec::new(),
                record_rule_ids: Vec::new(),
                all_decision: None,
            })
        }

        fn is_blocked_slot(&self, _auth: &AuthUser, _appointment_type: &str) -> bool {
            false
        }
    }

    impl ProviderDocumentsDeps for StubDeps {
        type DocumentScope = StubScope;

        fn max_file_size(&self) -> usize {
            25 * 1024 * 1024
        }

        async fn load_assignment_set(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::DocumentScope, Response> {
            Ok(StubScope)
        }

        async fn caller_can_view_document(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _document_id: Uuid,
            _assignments: &Self::DocumentScope,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn persist_provider_document(
            &self,
            _state: &AppState,
            _data: &[u8],
            _input: &ProviderDocumentPersistInput<'_>,
        ) -> Result<(Uuid, i64, String, String), Response> {
            Ok((Uuid::nil(), 0, String::new(), String::new()))
        }

        async fn remove_document_blob(&self, _storage_key: &str) {}
    }

    impl CasesDeps for StubDeps {
        async fn load_patient_view_rule_summary(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<CasePatientViewRuleSummary, Response> {
            Ok(CasePatientViewRuleSummary {
                denied_patient_ids: Vec::new(),
                allowed_patient_ids: Vec::new(),
                deny_all_patients: false,
                allow_all_patients: false,
            })
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }
    }

    impl InterpretersDeps for StubDeps {
        fn max_file_size(&self) -> usize {
            25 * 1024 * 1024
        }

        fn invalid_citizenship_message(&self) -> &'static str {
            "Invalid citizenship"
        }

        fn normalize_citizenships(&self, codes: &[String]) -> Result<Vec<String>, &'static str> {
            Ok(codes.to_vec())
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        async fn persist_profile_document(
            &self,
            _state: &AppState,
            _data: &[u8],
            _input: &InterpreterProfileDocumentPersistInput<'_>,
        ) -> Result<(Uuid, i64, String, String), Response> {
            Ok((Uuid::nil(), 0, String::new(), String::new()))
        }

        async fn read_document_storage_bytes(
            &self,
            _document_id: Uuid,
            _storage_key: &str,
            _mime_type: Option<&str>,
            _original_filename: Option<&str>,
            _auto_name: Option<&str>,
        ) -> Result<Vec<u8>, std::io::Error> {
            Ok(Vec::new())
        }
    }

    impl ClinicalDocumentImportsDeps for StubDeps {
        type DocumentScope = StubScope;

        fn nfkc(&self, value: &str) -> String {
            value.to_string()
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn load_assignment_set(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::DocumentScope, Response> {
            Ok(StubScope)
        }

        async fn caller_can_view_document(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _document_id: Uuid,
            _assignments: &Self::DocumentScope,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn current_user_can_view_document(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _document_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn current_user_can_use_document(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _document_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn read_document_storage_bytes(
            &self,
            _document_id: Uuid,
            _storage_key: &str,
            _mime_type: Option<&str>,
            _original_filename: Option<&str>,
            _auto_name: Option<&str>,
        ) -> Result<Vec<u8>, std::io::Error> {
            Ok(Vec::new())
        }

        fn validate_lab_result_payload(
            &self,
            _raw_body: &Value,
        ) -> Result<NormalizedCandidateProvenance, Response> {
            Ok(NormalizedCandidateProvenance {
                source_candidate_id: None,
                source_import_id: None,
                source_country: None,
            })
        }

        fn validate_vital_measurement_payload(
            &self,
            _raw_body: &Value,
        ) -> Result<NormalizedCandidateProvenance, Response> {
            Ok(NormalizedCandidateProvenance {
                source_candidate_id: None,
                source_import_id: None,
                source_country: None,
            })
        }
    }

    #[test]
    fn all_extracted_routers_construct_without_route_conflicts() {
        let _protected = axum::Router::<AppState>::new()
            .merge(crate::bmp_imports::router_with_deps(StubDeps))
            .merge(crate::cases::router_with_deps(StubDeps))
            .merge(crate::clinical_document_imports::router_with_deps(StubDeps))
            .merge(crate::drug_products::router_with_deps(StubDeps))
            .merge(crate::interpreters::router_with_deps(StubDeps))
            .merge(crate::medication_identity::router_with_deps(StubDeps))
            .merge(crate::medication_intelligence::router())
            .merge(crate::patient_vaccinations::router_with_deps(StubDeps))
            .merge(crate::provider_documents::router_with_deps(StubDeps))
            .merge(crate::providers::router_with_deps(StubDeps));
    }
}
