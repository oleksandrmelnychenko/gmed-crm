use gmed_medication_intel::medication_ai_provider::{
    AiEvidenceSnapshot, AiMedicationGeneration, MedicationAiProviderConfig,
    MedicationAiProviderCore,
};
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;

use crate::config::MedicationAiConfig;

pub use gmed_medication_intel::medication_ai_provider::{
    AiDraftItem, AiMedicationDraft, MEDICATION_AI_PROMPT_VERSION, MedicationAiCapability,
    MedicationAiProviderError,
};

#[derive(Clone)]
pub struct MedicationAiProvider {
    core: MedicationAiProviderCore,
    api_key: Option<SecretString>,
}

impl MedicationAiProvider {
    pub fn new(config: MedicationAiConfig) -> Self {
        let api_key = config.openai_api_key;
        let core = MedicationAiProviderCore::new(MedicationAiProviderConfig {
            enabled: config.enabled,
            explicitly_configured: config.explicitly_configured,
            patient_data_transfer_approved: config.patient_data_transfer_approved,
            governance_review_id: config.governance_review_id,
            api_key_present: api_key.is_some(),
            openai_model: config.openai_model,
        });
        let api_key = if core.capability().external_calls_enabled {
            api_key
        } else {
            None
        };
        Self { core, api_key }
    }

    pub fn capability(&self) -> MedicationAiCapability {
        self.core.capability()
    }

    pub fn governance_review_id(&self) -> Option<&str> {
        self.core.governance_review_id()
    }

    pub async fn generate<T: Serialize>(
        &self,
        snapshot: &T,
    ) -> Result<AiMedicationGeneration, MedicationAiProviderError> {
        let Some(api_key) = &self.api_key else {
            return Err(MedicationAiProviderError::Unavailable);
        };
        let value =
            serde_json::to_value(snapshot).map_err(|_| MedicationAiProviderError::InvalidOutput)?;
        let ai_snapshot: AiEvidenceSnapshot =
            serde_json::from_value(value).map_err(|_| MedicationAiProviderError::InvalidOutput)?;
        self.core
            .generate_with_api_key(api_key.expose_secret(), &ai_snapshot)
            .await
    }
}
