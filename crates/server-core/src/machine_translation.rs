use std::ops::Deref;

pub use gmed_doc_engine::machine_translation::{
    GlossaryOverrideEntry, LOCAL_PROVIDER_ID, MAX_SOURCE_CHARS, MachineTranslation,
    MachineTranslationBatch, MachineTranslationBatchItem, MachineTranslationCapability,
    MachineTranslationError, normalize_language, normalize_protected_terms,
};

#[derive(Clone)]
pub struct MachineTranslator(gmed_doc_engine::machine_translation::MachineTranslator);

impl MachineTranslator {
    pub fn new(config: crate::config::MachineTranslationConfig) -> Self {
        Self(
            gmed_doc_engine::machine_translation::MachineTranslator::from_env_with_production(
                gmed_doc_engine::machine_translation::MachineTranslationConfig {
                    service_url: config.service_url,
                },
                crate::config::is_production_env_from_process(),
            ),
        )
    }
}

impl Deref for MachineTranslator {
    type Target = gmed_doc_engine::machine_translation::MachineTranslator;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
