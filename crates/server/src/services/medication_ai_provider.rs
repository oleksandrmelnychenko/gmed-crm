use gmed_medication_intel::medication_ai_provider::{
    AiDraftItem, AiEvidenceBenefitAssessment, AiEvidenceCitation, AiEvidenceFinding,
    AiEvidenceMissingData, AiEvidenceSnapshot, AiEvidenceSource, AiEvidenceSummary,
    AiMedicationDraft, MedicationAiProviderConfig, MedicationAiProviderCore,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

use crate::config::MedicationAiConfig;
use crate::services::medication_evidence_reviews::{DraftItem, EvidenceSnapshot};

pub use gmed_medication_intel::medication_ai_provider::{
    MEDICATION_AI_PROMPT_VERSION, MedicationAiCapability, MedicationAiProviderError,
};

#[derive(Clone)]
pub struct MedicationAiProvider {
    core: MedicationAiProviderCore,
    api_key: Option<SecretString>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MedicationAiDraft {
    pub evidence_summary: Vec<DraftItem>,
    pub verification_questions: Vec<DraftItem>,
    pub limitations: Vec<DraftItem>,
    #[serde(default)]
    pub citation_refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MedicationAiGeneration {
    pub draft: MedicationAiDraft,
    pub response_id: String,
    pub model: String,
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

    pub(crate) fn governance_review_id(&self) -> Option<&str> {
        self.core.governance_review_id()
    }

    pub async fn generate(
        &self,
        snapshot: &EvidenceSnapshot,
    ) -> Result<MedicationAiGeneration, MedicationAiProviderError> {
        let Some(api_key) = &self.api_key else {
            return Err(MedicationAiProviderError::Unavailable);
        };
        let ai_snapshot = to_ai_snapshot(snapshot);
        let generation = self
            .core
            .generate_with_api_key(api_key.expose_secret(), &ai_snapshot)
            .await?;
        Ok(MedicationAiGeneration {
            draft: from_ai_draft(generation.draft),
            response_id: generation.response_id,
            model: generation.model,
        })
    }
}

pub fn input_fingerprint(snapshot: &EvidenceSnapshot) -> Result<String, MedicationAiProviderError> {
    let ai_snapshot = to_ai_snapshot(snapshot);
    gmed_medication_intel::medication_ai_provider::input_fingerprint(&ai_snapshot)
}

fn to_ai_snapshot(snapshot: &EvidenceSnapshot) -> AiEvidenceSnapshot {
    AiEvidenceSnapshot {
        summary: AiEvidenceSummary {
            active_medications: snapshot.summary.active_medications,
            identified_medications: snapshot.summary.identified_medications,
            unresolved_medications: snapshot.summary.unresolved_medications,
            findings_total: snapshot.summary.findings_total,
            high_priority_findings: snapshot.summary.high_priority_findings,
            missing_data_total: snapshot.summary.missing_data_total,
            benefit_assessments_total: snapshot.summary.benefit_assessments_total,
        },
        medication_ids: snapshot.medication_ids.clone(),
        findings: snapshot
            .findings
            .iter()
            .map(|finding| AiEvidenceFinding {
                id: finding.id.clone(),
                severity: finding.severity.clone(),
                category: finding.category.clone(),
                title_ru: finding.title_ru.clone(),
                title_de: finding.title_de.clone(),
                medication_ids: finding.medication_ids.clone(),
                evidence_refs: finding.evidence_refs.clone(),
                source_id: finding.source_id.clone(),
                published_at: finding.published_at.clone(),
                source_url: finding.source_url.clone(),
                substances: finding.substances.clone(),
                citation_ref: finding.citation_ref.clone(),
            })
            .collect(),
        missing_data: snapshot
            .missing_data
            .iter()
            .map(|entry| AiEvidenceMissingData {
                code: entry.code.clone(),
                reason_ru: entry.reason_ru.clone(),
                reason_de: entry.reason_de.clone(),
                citation_ref: entry.citation_ref.clone(),
            })
            .collect(),
        sources: snapshot
            .sources
            .iter()
            .map(|source| AiEvidenceSource {
                id: source.id.clone(),
                label: source.label.clone(),
                authority: source.authority.clone(),
                kind: source.kind.clone(),
                url: source.url.clone(),
                machine_readable: source.machine_readable,
                ingestion_status: source.ingestion_status.clone(),
                health: source.health.clone(),
                citation_ref: source.citation_ref.clone(),
            })
            .collect(),
        citations: snapshot
            .citations
            .iter()
            .map(|citation| AiEvidenceCitation {
                id: citation.id.clone(),
                kind: citation.kind.clone(),
                source_id: citation.source_id.clone(),
                source_url: citation.source_url.clone(),
                evidence_refs: citation.evidence_refs.clone(),
            })
            .collect(),
        benefit_assessments: snapshot
            .benefit_assessments
            .iter()
            .map(|item| AiEvidenceBenefitAssessment {
                evidence_ref: item.evidence_ref.clone(),
                medication_id: item.medication_id,
                decision_id: item.decision_id.clone(),
                dossier_reference: item.dossier_reference.clone(),
                official_url: item.official_url.clone(),
                decision_date: item.decision_date.clone(),
                indication_short: item.indication_short.clone(),
                patient_group: item.patient_group.clone(),
                benefit_extent: item.benefit_extent.clone(),
                benefit_probability: item.benefit_probability.clone(),
                assessed_substances: item.assessed_substances.clone(),
                citation_ref: item.citation_ref.clone(),
            })
            .collect(),
    }
}

fn from_ai_draft(draft: AiMedicationDraft) -> MedicationAiDraft {
    let map_items = |items: Vec<AiDraftItem>| {
        items
            .into_iter()
            .map(|item| DraftItem {
                text_ru: item.text_ru,
                text_de: item.text_de,
                citation_refs: item.citation_refs,
            })
            .collect()
    };
    MedicationAiDraft {
        evidence_summary: map_items(draft.evidence_summary),
        verification_questions: map_items(draft.verification_questions),
        limitations: map_items(draft.limitations),
        citation_refs: draft.citation_refs,
    }
}
