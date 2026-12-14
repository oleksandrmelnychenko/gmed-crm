pub mod bmp;
pub mod crypto;
pub mod datev_provider;
pub mod email_domain;
pub mod mail_templates;
pub mod medication_labels;
pub mod money;
pub mod pdf_logo;
pub mod pep_review;
pub mod signature_legal;
pub mod tax_exemptions;
pub mod tsa;

pub use gmed_domain::role::Role;

pub mod api {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize)]
    pub struct HealthResponse {
        pub status: String,
        pub version: String,
    }

    #[derive(Debug, Serialize, Deserialize)]
    pub struct ErrorResponse {
        pub error: String,
        pub message: String,
    }

    #[derive(Debug, Serialize, Deserialize)]
    pub struct LoginRequest {
        pub email: String,
        pub password: String,
    }

    #[derive(Debug, Serialize, Deserialize)]
    pub struct LoginResponse {
        pub token: String,
        pub user: UserInfo,
    }

    #[derive(Debug, Serialize, Deserialize)]
    pub struct UserInfo {
        pub id: String,
        pub email: String,
        pub name: String,
        pub role: super::Role,
    }
}
