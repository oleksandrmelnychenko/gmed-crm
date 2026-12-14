use super::*;

pub(super) const PROVIDER_TEMPLATE_ID_PREFIX: &str = "provider_template:";
pub(super) const MAX_GENERATED_MANUAL_TEXT_LEN: usize = 30_000;

#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::country::{german_country_names, german_iso_country_name};
pub(crate) use gmed_doc_pdfs::country::{german_document_country, is_iso_country_code};
#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::types::{
    AgencyContractSettings, DocPartyBlock, DocumentTemplateDefinition,
    GeneratedAppointmentConfirmationContext, GeneratedAppointmentLine, GeneratedContractLineItem,
    GeneratedCostCoverageContext, GeneratedCostEstimateContext, GeneratedFrameworkContractContext,
    GeneratedMedicationLine, GeneratedMedicationSummaryContext, GeneratedProviderTemplateContext,
    GeneratedSingleOrderContext, GeneratedTreatmentPlanContext, GeneratedVisaInvitationContext,
    ProviderDocumentTemplate, TextBlockDefinition, TreatmentPlanLineKind,
};

pub(super) async fn exemption_reasons_or_500(
    state: &AppState,
    items: &mut [GeneratedContractLineItem],
) -> Result<(), axum::response::Response> {
    let result = match state.db.acquire().await {
        Ok(mut conn) => apply_contract_exemption_reasons(&mut conn, items).await,
        Err(error) => Err(error),
    };
    result.map_err(|error| {
        tracing::error!(%error, "load the exemption reasons of the tax profiles");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load tax profiles",
        )
    })
}

pub(super) async fn apply_contract_exemption_reasons(
    conn: &mut sqlx::PgConnection,
    items: &mut [GeneratedContractLineItem],
) -> Result<(), sqlx::Error> {
    if items.is_empty() {
        return Ok(());
    }
    let catalog = crate::tax_exemptions::ExemptionCatalog::load(conn).await?;
    for item in items {
        item.exemption_reason = catalog
            .resolve(
                contract_line_vat_rate(item),
                item.is_cost_passthrough || is_estimated_outlays_item(item),
                item.tax_profile_id,
                item.vat_category.as_deref(),
            )
            .map(|exemption| exemption.reason);
    }
    Ok(())
}

pub(super) struct GeneratedCostEstimateCatalogSelection {
    pub(super) work_type_ids: Vec<Uuid>,
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) total_range: String,
}

pub(super) const COST_ESTIMATE_WORK_TYPE_IDS_BINDING_KEY: &str = "_cost_estimate_work_type_ids";
pub(super) const COST_ESTIMATE_WORK_TYPES_REQUIRED: &str =
    "Select medical work types before creating the preliminary cost calculation";
pub(super) const COST_ESTIMATE_MEDICAL_LINES_REQUIRED: &str =
    "Enter the medical services before creating the preliminary cost calculation";

pub(super) struct CostEstimateLines {
    pub(super) line_items: Vec<GeneratedContractLineItem>,
    pub(super) total_range: Option<String>,
    pub(super) work_type_ids: Vec<Uuid>,
}

pub(super) fn resolve_cost_estimate_lines(
    selection: Option<GeneratedCostEstimateCatalogSelection>,
    work_types_are_the_source: bool,
    bindings: &DocumentBindingOverrides,
) -> Result<CostEstimateLines, &'static str> {
    if let Some(selection) = selection.filter(|selection| !selection.line_items.is_empty()) {
        return Ok(CostEstimateLines {
            line_items: selection.line_items,
            total_range: Some(selection.total_range),
            work_type_ids: selection.work_type_ids,
        });
    }
    if work_types_are_the_source {
        return Err(COST_ESTIMATE_WORK_TYPES_REQUIRED);
    }
    let line_items = service_lines_to_items(&bindings.service_lines);
    if line_items.is_empty() {
        return Err(COST_ESTIMATE_MEDICAL_LINES_REQUIRED);
    }
    Ok(CostEstimateLines {
        line_items,
        total_range: bindings
            .estimate_total
            .clone()
            .filter(|value| !value.trim().is_empty()),
        work_type_ids: Vec::new(),
    })
}

#[allow(dead_code)]
pub(super) struct GeneratedPatientStickerContext {
    pub(super) patient_pid: String,
    pub(super) patient_title: Option<String>,
    pub(super) patient_salutation: String,
    pub(super) patient_first_name: String,
    pub(super) patient_last_name: String,
    pub(super) birth_date: NaiveDate,
    pub(super) country_code: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) kt1: Option<String>,
    pub(super) kt2: Option<String>,
    pub(super) cost_code: Option<String>,
    pub(super) agency: PatientLabelAgencySettings,
    pub(super) format: PatientLabelFormat,
    pub(super) auto_name: String,
    pub(super) language: String,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

pub(super) async fn order_has_flat_fee(state: &AppState, order_id: Option<Uuid>) -> bool {
    let Some(order_id) = order_id else {
        return true;
    };
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM order_leistungen line
               JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
               WHERE line.order_id = $1
                 AND line.status <> 'cancelled'
                 AND catalog.due_in_full_on_termination)"#,
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or_else(|error| {
        tracing::error!(%error, %order_id, "check the flat fee of an order");
        false
    })
}

#[allow(dead_code)]
pub(super) struct GeneratedConsentContext {
    pub(super) sole_guardian: bool,
    pub(super) court_guardian: bool,
    pub(super) auto_name: String,
    pub(super) document_reference: String,
    pub(super) child_name: Option<String>,
    pub(super) child_birth_date: Option<NaiveDate>,
    pub(super) child_address: Option<String>,
    pub(super) guardian_name: Option<String>,
    pub(super) guardian_label: Option<String>,
    pub(super) guardian_birth_date: Option<NaiveDate>,
    pub(super) guardian_address: Option<String>,
    pub(super) guardian2_name: Option<String>,
    pub(super) guardian2_label: Option<String>,
    pub(super) guardian2_birth_date: Option<NaiveDate>,
    pub(super) extra_release_recipients: Option<String>,
    pub(super) own_choice: Option<crate::consent_choices::OwnConsentChoice>,
    pub(super) agency: AgencyContractSettings,
    pub(super) generated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ConsentGuardian {
    pub(super) name: Option<String>,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) address: Option<String>,
    pub(super) email: Option<String>,
}

pub(super) async fn lead_consent_guardians(
    state: &AppState,
    lead_id: Uuid,
    choice: Option<&crate::consent_choices::OwnConsentChoice>,
) -> Result<Vec<ConsentGuardian>, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(loaded) = crate::routes::lead_representatives::load(&mut conn, lead_id).await? else {
        return Ok(Vec::new());
    };
    let mut people = loaded
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .collect::<Vec<_>>();
    if let Some(choice) = choice
        && let Some(position) = people.iter().position(|person| {
            person.email.as_deref().is_some_and(|email| {
                choice
                    .chosen_by_emails
                    .contains(&email.trim().to_lowercase())
            })
        })
    {
        let chooser = people.remove(position);
        people.insert(0, chooser);
    }
    Ok(people
        .into_iter()
        .map(|person| ConsentGuardian {
            name: Some(person.name()).filter(|name| !name.is_empty()),
            birth_date: person.date_of_birth,
            address: DocPartyBlock {
                address_supplement: person.extras.address_supplement.clone(),
                street: person.extras.street.clone(),
                zip: person.extras.zip.clone(),
                city: person.extras.city.clone(),
                country: person.extras.country.clone(),
                ..Default::default()
            }
            .address_line(),
            email: person.email.clone(),
        })
        .collect())
}

#[derive(Clone, Copy)]
pub(super) struct PatientUploadPreset {
    pub(super) kind: &'static str,
    pub(super) art: &'static str,
    pub(super) category: &'static str,
    pub(super) default_title: &'static str,
    pub(super) is_medical: bool,
}

pub(super) const DOCUMENT_TEMPLATES: &[DocumentTemplateDefinition] = &[
    DocumentTemplateDefinition {
        id: "free_text_document",
        label: "Freies Dokument",
        description: "Individuelles PDF mit frei definierbarem Titel und Text.",
        art: "free_text_document",
        category: "administrative",
        default_auto_name: "Freies Dokument",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de", "en", "ru"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "treatment_plan",
        label: "Untersuchungsplan",
        description: "Druckfertiges Programm der medizinischen Untersuchungen nach Tagen mit wiederverwendbaren Hinweisblöcken.",
        art: "treatment_plan",
        category: "treatment_plan",
        default_auto_name: "Untersuchungsplan",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: true,
        languages: &["de"],
        text_block_keys: &[
            "fasting",
            "bring_documents",
            "morning_medication",
            "payment_clearance",
            "interpreter_briefing",
        ],
    },
    DocumentTemplateDefinition {
        id: "medication_summary",
        label: "Medikamentenübersicht",
        description: "Konsolidierte Medikamentenübersicht für den ausgewählten Patientenkontext.",
        art: "medication_summary",
        category: "medication_summary",
        default_auto_name: "Medikamentenübersicht",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: true,
        languages: &["de"],
        text_block_keys: &[
            "doctor_changes_only",
            "carry_updated_list",
            "temporary_medication_review",
        ],
    },
    DocumentTemplateDefinition {
        id: "framework_contract",
        label: "Rahmendienstleistungsvertrag",
        description: "Patientenseitiger Rahmendienstleistungsvertrag aus Vertragsdaten und Klauseln.",
        art: "framework_contract",
        category: "contract",
        default_auto_name: "Rahmendienstleistungsvertrag",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[
            "contract_scope_clause",
            "quote_reference_clause",
            "cost_passthrough_clause",
            "privacy_contract_clause",
        ],
    },
    DocumentTemplateDefinition {
        id: "visa_invitation_letter",
        label: "Einladungsschreiben (Visum)",
        description: "Formelles Einladungsschreiben für Botschaft oder Konsulat aus Patient- und Terminkontext.",
        art: "visa_invitation",
        category: "visa_invitation_letter",
        default_auto_name: "Einladungsschreiben (Visum)",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_sticker_compact",
        label: "Patientenetikett · Kompakt 90 x 48 mm",
        description: "Kompaktes Patientenetikett mit Kontaktblock der Agentur.",
        art: "patient_sticker",
        category: "administrative",
        default_auto_name: "Patientenetikett",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_sticker_standard",
        label: "Patientenetikett · Standard 105 x 74 mm",
        description: "Standard-Patientenetikett mit Kontaktblock der Agentur.",
        art: "patient_sticker",
        category: "administrative",
        default_auto_name: "Patientenetikett",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_sticker_sheet",
        label: "Patientenetikett · Bogen 70 x 36 mm (HERMA 4360)",
        description: "Kleines Patientenetikett im Bogenformat mit Kontaktblock der Agentur.",
        art: "patient_sticker",
        category: "administrative",
        default_auto_name: "Patientenetikett",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "single_order",
        label: "Einzelauftrag",
        description: "Einzelauftrag zum Rahmendienstleistungsvertrag mit Leistungsumfang und optionaler Kostenübernahme durch Dritte.",
        art: "single_order",
        category: "administrative_single_order",
        default_auto_name: "Einzelauftrag",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "order_cost_estimate",
        label: "Kostenvoranschlag zum Einzelauftrag",
        description: "Separate Anlage 1 zum Einzelauftrag mit Leistungen, Preisen, Summen, Bankverbindung und Unterschriften.",
        art: "order_cost_estimate",
        category: "finance_order_cost_estimate",
        default_auto_name: "Kostenvoranschlag zum Einzelauftrag",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "cost_coverage_declaration",
        label: "Kostenübernahmeerklärung",
        description: "Kostenübernahmeerklärung durch Dritte mit Vergütung, Kostenvoranschlag und Bankdaten der Agentur.",
        art: "cost_coverage_declaration",
        category: "finance_cost_coverage",
        default_auto_name: "Kostenübernahmeerklärung",
        default_status: "draft",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "cost_estimate",
        label: "Vorläufige Kostenkalkulation",
        description: "Unverbindlicher vorläufiger Kostenrahmen für medizinische Untersuchungen und Leistungen.",
        art: "cost_estimate",
        category: "finance_cost_estimate",
        default_auto_name: "Vorläufige Kostenkalkulation",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de", "ru", "de-ru"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "appointment_confirmation",
        label: "Terminbestätigung",
        description: "Formelle Terminbestätigung mit Kliniken, Untersuchungsdaten und Ansprechpartnern.",
        art: "appointment_confirmation",
        category: "administrative_appointment_confirmation",
        default_auto_name: "Terminbestätigung",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "confidentiality_release",
        label: "Schweigepflichtsentbindung",
        description: "Schweigepflichtsentbindung für volljährige Patientinnen und Patienten.",
        art: "confidentiality_release",
        category: "consent",
        default_auto_name: "Schweigepflichtsentbindung",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "privacy_consents",
        label: "Einverständniserklärung zur Datenübermittlung",
        description: "Einverständnis zur Verarbeitung und Übermittlung personenbezogener und medizinischer Daten.",
        art: "privacy_consents",
        category: "consent",
        default_auto_name: "Einverständniserklärung zur Datenübermittlung",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "privacy_information",
        label: "Informationsblatt zum Datenschutz",
        description: "Rechtlich festes Informationsblatt zur Verarbeitung personenbezogener Daten und zu Betroffenenrechten.",
        art: "privacy_information",
        category: "consent",
        default_auto_name: "Informationsblatt zum Datenschutz",
        default_status: "active",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "enhanced_due_diligence",
        label: "Verstärkte AML-Prüfung (Orientierung § 15 GwG)",
        description: "Interner Dokumentationsbogen der verstärkten Prüfung bei erhöhtem Geldwäscherisiko (freiwillige Anwendung, GMED ist kein Verpflichteter nach § 2 GwG).",
        art: "enhanced_due_diligence",
        category: "compliance_aml",
        default_auto_name: "Durchführung verstärkter Sorgfaltspflichten",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "gwg_identification",
        label: "Dokumentationsbogen natürliche Personen (GwG)",
        description: "Interner Dokumentationsbogen zur Identifizierung des Vertragspartners nach dem Geldwäschegesetz, aus den Angaben der Anfrage ausgefüllt.",
        art: "gwg_identification",
        category: "compliance_aml",
        default_auto_name: "Dokumentationsbogen natürliche Personen",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "lead_self_disclosure",
        label: "Patientenformular – Angaben und Erklärungen",
        description: "Angaben der Patientin / des Patienten aus dem gesendeten Patientenformular nach dem Geldwäschegesetz, ohne medizinische Angaben; unterschreibt die Patientenseite.",
        art: "lead_self_disclosure",
        category: "compliance_aml",
        default_auto_name: "Patientenformular – Angaben und Erklärungen",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "payer_self_disclosure",
        label: "Selbstauskunft der zahlenden Person",
        description: "Angaben der zahlenden Person (Zahler/in) für die freiwilligen GwG-Sorgfaltsmaßnahmen von GMED, aus ihrem gesendeten Fragebogen; unterschreibt die zahlende Person.",
        art: "payer_self_disclosure",
        category: "compliance_aml",
        default_auto_name: "Selbstauskunft der zahlenden Person",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "patient_payer_statement",
        label: "Erklärung zur Kostenübernahme durch Dritte",
        description: "Angaben der Patientenseite zur zahlenden Person und Bestätigung der zahlenden Person.",
        art: "patient_payer_statement",
        category: "compliance_aml",
        default_auto_name: "Erklärung zur Kostenübernahme durch Dritte",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "payer_cost_estimate",
        label: "Kostenvoranschlag für die zahlende Person",
        description: "Ausfertigung des Kostenvoranschlags für die zahlende Person: Leistungsarten und Beträge, ohne Angaben zu Diagnosen oder Behandlungen.",
        art: "payer_cost_estimate",
        category: "finance_payer_cost_estimate",
        default_auto_name: "Kostenvoranschlag (Ausfertigung Zahler/in)",
        default_status: "active",
        default_visibility: "internal",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "consent_data_release_child",
        label: "Einverständniserklärung · Kind (zwei Sorgeberechtigte)",
        description: "DSGVO-Datenübermittlung und Schweigepflichtsentbindung für ein minderjähriges Kind mit zwei Sorgeberechtigten.",
        art: "consent_data_release",
        category: "consent",
        default_auto_name: "Einverständniserklärung (Kind)",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
    DocumentTemplateDefinition {
        id: "consent_data_release_single",
        label: "Einverständniserklärung · Alleiniges Sorgerecht",
        description: "DSGVO-Datenübermittlung und Schweigepflichtsentbindung für ein minderjähriges Kind mit alleinigem Sorgerecht.",
        art: "consent_data_release",
        category: "consent",
        default_auto_name: "Einverständniserklärung (alleiniges Sorgerecht)",
        default_status: "draft",
        default_visibility: "patient_visible",
        mime_type: "application/pdf",
        file_extension: "pdf",
        is_medical: false,
        languages: &["de"],
        text_block_keys: &[],
    },
];

pub(super) const LEAD_ONLY_DOCUMENT_TEMPLATES: &[&str] = &[
    "gwg_identification",
    "lead_self_disclosure",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
];

pub(super) const DOCUMENT_TEXT_BLOCKS: &[TextBlockDefinition] = &[
    TextBlockDefinition {
        key: "fasting",
        label: "Fasting required",
        description: "Use when the patient must remain fasting before diagnostics or intervention.",
        de: "Hinweis: Bitte nüchtern bleiben und vor dem Termin weder essen noch trinken, falls die Klinik keine andere Anweisung gegeben hat.",
        en: "Note: Please remain fasting before the appointment and do not eat or drink unless the clinic instructed otherwise.",
        uk: "Увага: перед візитом залишайтеся натще та не їжте і не пийте, якщо клініка не надала інших вказівок.",
    },
    TextBlockDefinition {
        key: "bring_documents",
        label: "Bring original documents",
        description: "Reminder to carry passport, prior findings and insurance/payment proofs.",
        de: "Bitte bringen Sie Reisepass, vorhandene Befunde, Medikamentenliste sowie Kostenübernahme- oder Zahlungsnachweise im Original mit.",
        en: "Please bring your passport, previous findings, medication list and any insurance approval or payment proof in original form.",
        uk: "Будь ласка, візьміть із собою паспорт, попередні висновки, список ліків та оригінали підтвердження оплати або страхового покриття.",
    },
    TextBlockDefinition {
        key: "morning_medication",
        label: "Morning medication note",
        description: "Reminder to coordinate usual medication intake before the visit.",
        de: "Falls Sie morgens regelmäßig Medikamente einnehmen, stimmen Sie die Einnahme bitte vorab mit Ihrem behandelnden Arzt oder unserem Team ab.",
        en: "If you take regular morning medication, please coordinate the intake in advance with your treating physician or our team.",
        uk: "Якщо ви постійно приймаєте ранкові ліки, будь ласка, заздалегідь узгодьте їх прийом із вашим лікарем або нашою командою.",
    },
    TextBlockDefinition {
        key: "payment_clearance",
        label: "Payment or coverage clearance",
        description: "Reminder about prepayment, insurance approval or quote confirmation.",
        de: "Vor dem Termin prüfen wir nochmals die Freigabe der Kostenübernahme oder den Eingang einer erforderlichen Vorauszahlung.",
        en: "Before the appointment we will verify coverage approval or receipt of any required prepayment once again.",
        uk: "Перед візитом ми додатково перевіримо погодження покриття витрат або надходження необхідної передоплати.",
    },
    TextBlockDefinition {
        key: "interpreter_briefing",
        label: "Interpreter coordination",
        description: "Reminder that an interpreter or coordinator will brief the patient before the visit.",
        de: "Ein Dolmetscher oder Koordinator wird Sie vor dem Termin separat briefen, falls für den Termin eine sprachliche Begleitung vorgesehen ist.",
        en: "An interpreter or coordinator will brief you separately before the appointment if language support is planned.",
        uk: "Перекладач або координатор окремо проведе для вас брифінг перед візитом, якщо для нього заплановано мовний супровід.",
    },
    TextBlockDefinition {
        key: "contract_scope_clause",
        label: "Agency scope",
        description: "Defines the agency's coordination scope under the framework contract.",
        de: "Die Agentur koordiniert Organisation, Kommunikation und administrative Vorbereitung der vereinbarten Leistungen im dokumentierten Auftragskontext.",
        en: "The agency coordinates organization, communication and administrative preparation of the agreed services in the documented order context.",
        uk: "Агенція координує організацію, комунікацію та адміністративну підготовку погоджених послуг у задокументованому контексті замовлення.",
    },
    TextBlockDefinition {
        key: "quote_reference_clause",
        label: "Quote reference",
        description: "Clarifies that concrete commercial positions are governed by the linked quote.",
        de: "Konkrete kommerzielle Positionen, Preise und Gültigkeiten richten sich nach dem jeweils verknüpften Kostenvoranschlag beziehungsweise dessen aktualisierter Version.",
        en: "Concrete commercial positions, prices and validity periods are governed by the linked quote and its latest approved revision.",
        uk: "Конкретні комерційні позиції, ціни та строки дії визначаються прив’язаним кошторисом і його актуальною погодженою версією.",
    },
    TextBlockDefinition {
        key: "cost_passthrough_clause",
        label: "Cost passthrough",
        description: "Explains external pass-through costs and reimbursement logic.",
        de: "Externe Kostenübernahmen oder Fremdleistungen werden transparent, nachvollziehbar und entsprechend der zugrunde liegenden Belege weitergegeben.",
        en: "External pass-through costs and third-party services are passed on transparently and in line with the underlying supporting documents.",
        uk: "Зовнішні витрати, що передаються далі, та сторонні послуги відображаються прозоро й відповідно до підтвердних документів.",
    },
    TextBlockDefinition {
        key: "privacy_contract_clause",
        label: "Data processing notice",
        description: "Short contractual privacy and confidentiality notice.",
        de: "Personen- und Gesundheitsdaten werden nur im erforderlichen Umfang, zweckgebunden und gemäß den jeweils geltenden Datenschutz- und Vertraulichkeitsregeln verarbeitet.",
        en: "Personal and health data are processed only to the required extent, for a defined purpose and in line with applicable privacy and confidentiality rules.",
        uk: "Персональні та медичні дані обробляються лише в необхідному обсязі, для визначеної мети та відповідно до чинних правил конфіденційності й захисту даних.",
    },
    TextBlockDefinition {
        key: "doctor_changes_only",
        label: "Changes only by physician",
        description: "Reminds the patient that medication changes require medical confirmation.",
        de: "Bitte ändern oder beenden Sie Medikamente nur nach Rücksprache mit dem behandelnden Arzt oder der Klinik.",
        en: "Please change or stop medication only after confirming this with the treating physician or clinic.",
        uk: "Будь ласка, змінюйте або припиняйте прийом ліків лише після погодження з лікуючим лікарем або клінікою.",
    },
    TextBlockDefinition {
        key: "carry_updated_list",
        label: "Carry this list",
        description: "Reminder to keep the current medication list available during visits and travel.",
        de: "Bitte führen Sie diese aktuelle Medikamentenliste zu jedem Termin sowie bei Reisen und Krankenhausaufenthalten mit sich.",
        en: "Please keep this current medication list with you for every visit, trip and hospital stay.",
        uk: "Будь ласка, майте цей актуальний список ліків із собою на кожному візиті, під час подорожей і госпіталізацій.",
    },
    TextBlockDefinition {
        key: "temporary_medication_review",
        label: "Temporary medication review",
        description: "Reminder to re-check temporary prescriptions and stop dates.",
        de: "Zeitlich begrenzte Medikamente sollten mit Arzt oder Klinik regelmäßig auf Enddatum, Nutzen und Nebenwirkungen überprüft werden.",
        en: "Temporary medication should be reviewed with the physician or clinic for stop date, benefit and side effects.",
        uk: "Тимчасові препарати слід регулярно переглядати з лікарем або клінікою щодо дати завершення, користі та побічних ефектів.",
    },
];
