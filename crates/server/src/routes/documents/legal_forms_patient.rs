use super::*;

use gmed_doc_pdfs::documents::legal_forms_patient as pdf;
use gmed_doc_pdfs::documents::types::{
    ConsentDisclosurePdfView, ConsentPdfChoices, ConsentPdfInput, ConsentPdfSelection,
};

#[allow(unused_imports)]
pub(super) use pdf::{
    BOLD_WIDTH_FACTOR, LEGAL_SIGNATURE_FRAME_HEIGHT_MM, LEGAL_SIGNATURE_FRAME_WIDTH_MM,
    LEGAL_SIGNATURE_FRAME_X_MM, THIRD_PARTY_DISCLOSURE_INTRO,
    THIRD_PARTY_DISCLOSURE_INTRO_OWN_REPRESENTED, THIRD_PARTY_DISCLOSURE_INTRO_PARENTS,
    THIRD_PARTY_DISCLOSURE_INTRO_REPRESENTED, THIRD_PARTY_DISCLOSURE_INTRO_SOLE_PARENT,
    THIRD_PARTY_DISCLOSURE_INTRO_VORMUND, admin_signature_name_lines, adult_consent_subject_line,
    adult_legal_agency_identity, adult_legal_betreuer, adult_legal_channel, adult_legal_checkbox,
    adult_legal_document_header, adult_legal_footer_lines, adult_legal_identity_block,
    adult_legal_representation_line, adult_legal_signature_count, adult_legal_signature_line,
    adult_legal_signature_lines, agency_data_controller_statement, agency_document_address,
    agency_document_email, agency_document_phone, agency_document_website,
    agency_identity_profile_lines, agency_legal_name, agency_privacy_email,
    agency_responsible_person, build_adult_confidentiality_release_pdf,
    build_adult_confidentiality_release_pdf_for, build_adult_privacy_information_pdf,
    configured_agency_responsible_person, consent_box, consent_caption,
    consent_caption_while_blank, consent_contact_line, consent_labelled_value, consent_person_line,
    fitted_consent_blank, footer_website_display, gwg_reviewer_name_lines,
    gwg_reviewer_signature_line, legal_document_pdf_layout, legal_document_reference,
    legal_signature_caption_lines, legal_signature_line, normalized_agency_person,
    render_adult_privacy_information, strip_trailing_agency_person, third_party_disclosure_wording,
};

fn consent_pdf_choices(chosen: &crate::consent_choices::ConsentChoices) -> ConsentPdfChoices {
    ConsentPdfChoices {
        agency_processing: chosen.agency_processing,
        doctors_to_agency: chosen.doctors_to_agency,
        data_system: chosen.data_system,
        named_recipients: chosen.named_recipients,
        channel_email: chosen.channel_email,
        channel_threema: chosen.channel_threema,
        channel_whatsapp: chosen.channel_whatsapp,
        channel_telegram: chosen.channel_telegram,
    }
}

#[allow(dead_code)]
pub(super) fn consent_channels(
    chosen: &crate::consent_choices::ConsentChoices,
) -> Vec<(&'static str, bool)> {
    pdf::consent_channels(&consent_pdf_choices(chosen))
}

#[allow(dead_code)]
pub(super) fn consent_channel_risk_list(
    chosen: &crate::consent_choices::ConsentChoices,
) -> &'static str {
    pdf::consent_channel_risk_list(&consent_pdf_choices(chosen))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RecipientsConsentWording {
    Adult,
    SoleParent,
    Guardian,
    BothParents,
}

impl RecipientsConsentWording {
    pub(super) fn subject(self, access_kind: &str) -> crate::consent_choices::DisclosureSubject {
        use crate::consent_choices::DisclosureSubject;
        match self {
            Self::Adult => DisclosureSubject::of(access_kind, false),
            Self::SoleParent => DisclosureSubject::Child,
            Self::Guardian => DisclosureSubject::ChildUnderGuardianship,
            Self::BothParents => DisclosureSubject::ChildOfBothParents,
        }
    }
}

fn consent_pdf_selection(
    choice: &crate::consent_choices::OwnConsentChoice,
    wording: RecipientsConsentWording,
) -> ConsentPdfSelection {
    let recipient_lines = choice.recipient_lines();
    let active_disclosure = choice
        .disclosure
        .as_ref()
        .filter(|disclosure| disclosure.allow_disclosure && disclosure.consent_given);
    let named_recipients_consent_text_de = active_disclosure
        .filter(|_| !recipient_lines.is_empty())
        .map(|disclosure| {
            crate::consent_choices::disclosure_consent_text_for(
                "de",
                &disclosure.company_name,
                wording.subject(&disclosure.access_kind),
            )
            .replace("den oben genannten Personen", "den genannten Personen")
        });
    let named_recipients_guardian_intro = active_disclosure.is_some_and(|disclosure| {
        disclosure.access_kind == "guardian" && wording != RecipientsConsentWording::BothParents
    });
    ConsentPdfSelection {
        choices: consent_pdf_choices(&choice.choices),
        recipient_lines,
        named_recipients_consent_text_de,
        named_recipients_guardian_intro,
    }
}

pub(super) fn append_third_party_disclosure_pdf(
    layout: &mut TreatmentPlanPdfLayout,
    section: &mut PayerSectionCounter,
    choice: Option<&crate::consent_choices::OwnConsentChoice>,
    minor: bool,
    custody: Option<&str>,
    has_representative: bool,
) {
    let default_no;
    let disclosure = match choice.and_then(|choice| choice.disclosure.as_ref()) {
        Some(disclosure) => disclosure,
        None if choice.is_some_and(|choice| choice.choices.named_recipients) => return,
        None => {
            default_no = crate::consent_choices::DisclosureDecision::default_no(
                choice
                    .and_then(|choice| choice.access_kind.as_deref())
                    .unwrap_or(if minor { "guardian" } else { "self" }),
            );
            &default_no
        }
    };
    let recipient_lines = choice
        .filter(|_| disclosure.allow_disclosure)
        .map(crate::consent_choices::OwnConsentChoice::recipient_lines)
        .unwrap_or_default();
    let consent_text_de = if disclosure.allow_disclosure {
        crate::consent_choices::disclosure_consent_text_for(
            "de",
            &disclosure.company_name,
            crate::consent_choices::DisclosureSubject::for_custody(
                &disclosure.access_kind,
                minor,
                custody,
            ),
        )
    } else {
        String::new()
    };
    let view = ConsentDisclosurePdfView {
        access_kind: disclosure.access_kind.clone(),
        allow_disclosure: disclosure.allow_disclosure,
        consent_given: disclosure.consent_given,
        recipient_lines,
        consent_text_de,
    };
    pdf::append_third_party_disclosure_pdf_view(
        layout,
        section,
        &view,
        minor,
        custody,
        has_representative,
    );
}

#[allow(dead_code)]
pub(super) fn append_named_recipients_consent_pdf(
    layout: &mut TreatmentPlanPdfLayout,
    choice: Option<&crate::consent_choices::OwnConsentChoice>,
    wording: RecipientsConsentWording,
) {
    let selection = choice.map(|choice| consent_pdf_selection(choice, wording));
    pdf::append_named_recipients_consent_pdf(layout, selection.as_ref());
}

#[cfg(test)]
pub(super) fn build_adult_privacy_consents_pdf(
    party: &DocPartyBlock,
    agency: &AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
    document_reference: &str,
    own_choice: Option<&crate::consent_choices::OwnConsentChoice>,
) -> Result<GeneratedPdf, &'static str> {
    build_adult_privacy_consents_pdf_for(
        party,
        agency,
        bindings,
        document_reference,
        own_choice,
        None,
    )
}

pub(super) fn build_adult_privacy_consents_pdf_for(
    party: &DocPartyBlock,
    agency: &AgencyContractSettings,
    bindings: &DocumentBindingOverrides,
    document_reference: &str,
    own_choice: Option<&crate::consent_choices::OwnConsentChoice>,
    representative: Option<&ContractingDoc>,
) -> Result<GeneratedPdf, &'static str> {
    let selection =
        own_choice.map(|choice| consent_pdf_selection(choice, RecipientsConsentWording::Adult));
    pdf::build_adult_privacy_consents_pdf_for(
        party,
        agency,
        bindings,
        document_reference,
        selection.as_ref(),
        representative,
    )
}

pub(super) fn build_consent_pdf(
    context: &GeneratedConsentContext,
) -> Result<GeneratedPdf, &'static str> {
    let wording = if !context.sole_guardian {
        RecipientsConsentWording::BothParents
    } else if context.court_guardian {
        RecipientsConsentWording::Guardian
    } else {
        RecipientsConsentWording::SoleParent
    };
    let input = ConsentPdfInput {
        sole_guardian: context.sole_guardian,
        court_guardian: context.court_guardian,
        auto_name: context.auto_name.clone(),
        document_reference: context.document_reference.clone(),
        child_name: context.child_name.clone(),
        child_birth_date: context.child_birth_date,
        child_address: context.child_address.clone(),
        guardian_name: context.guardian_name.clone(),
        guardian_label: context.guardian_label.clone(),
        guardian_birth_date: context.guardian_birth_date,
        guardian_address: context.guardian_address.clone(),
        guardian2_name: context.guardian2_name.clone(),
        guardian2_label: context.guardian2_label.clone(),
        guardian2_birth_date: context.guardian2_birth_date,
        extra_release_recipients: context.extra_release_recipients.clone(),
        own_choice: context
            .own_choice
            .as_ref()
            .map(|choice| consent_pdf_selection(choice, wording)),
        agency: context.agency.clone(),
        generated_at: context.generated_at,
    };
    pdf::build_consent_pdf(&input)
}

pub(super) fn consent_form_for_custody(custody: Option<&str>) -> Option<&'static str> {
    match crate::document_signatures::package::consent_forms_for_custody(custody) {
        [only] => Some(*only),
        _ => None,
    }
}
