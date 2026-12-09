//! Consolidated integration test binary: `documents_clinical_suite`.
//! Groups domain test modules into one executable to avoid linking 130
//! separate binaries against `gmed_server` while preserving per-test
//! process isolation under `cargo-nextest`.

mod agent3_clinical_services;
mod bmp_import_api;
mod clinical_redesign_api;
mod document_renewal_api;
mod document_template_imports_api;
mod document_validity_api;
mod documents_api;
mod gwg_staff_training_api;
mod medication_evidence_reviews_api;
mod medication_expiry_api;
mod medication_identity_api;
mod medication_intelligence_api;
mod medication_names_api;
mod personnel_files_api;
mod provider_catalog_api;
mod provider_people_api;
mod provider_taxonomy_api;
mod provider_templates_api;
mod signature_closure_api;
mod signature_packages_api;
mod sops_api;
mod support;
