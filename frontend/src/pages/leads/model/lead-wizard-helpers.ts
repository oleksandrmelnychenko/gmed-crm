import { emailDomainWarningText } from "@/components/email-domain-warning";
import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { countryCodeForDisplay, countryCodeFromStoredValue, countryLabel } from "@/components/ui/country-select";
import { LANGUAGE_OPTIONS } from "@/components/ui/language-multi-select";
import { ApiRequestError } from "@/lib/api";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import { normalizeScopeCodes } from "@/lib/consent-recipient-scope";
import { isValidEmailAddress } from "@/lib/contact-validation";
import type { Lang } from "@/lib/i18n";
import { PERSON_CITY_MAX, PERSON_NAME_MAX, isValidPersonPhone, oneLine } from "@/lib/person-fields";
import { serviceDescriptionItems } from "@/lib/service-description";
import { fetchContract, fetchContracts } from "@/pages/contracts/data/contracts-api";
import type { ContractItem } from "@/pages/contracts/model/types";
import { fetchDocuments, type DocumentComplianceKind } from "@/pages/documents/data/document-api";
import { AML_ASSET_ORIGIN_EVIDENCE_ART, parseAssetOriginEvidence } from "@/pages/documents/model/asset-origin-evidence";
import type { DocumentItem } from "@/pages/documents/model/types";
import { fetchOrders } from "@/pages/orders/data/order-api";
import type { PatientDetail } from "@/pages/patients/model/list-model";
import { nationalityCountryCode } from "@/pages/patients/model/nationalities";

import type { LeadReferrerPatientOption } from "../data/leads-api";
import {
  RISK_ASSESSMENT_REASON,
  SANCTIONS_REVIEW_PENDING,
  enhancedCheckReasonsText,
  enhancedCheckTriggers,
  highRiskCountryHint,
  isBlacklistCountry,
  isRiskCountry,
  pepEnhancedCheckHint,
  type LeadEnhancedCheck,
  type RiskCountryLists,
} from "./enhanced-check";
import { GWG_IDENTIFICATION_TEMPLATE, gwgSheetErrorText, isOtherPersonUploadArt } from "./gwg-identification";
import { NO_CABINET_CONSENTS, type CabinetConsents } from "./lead-cabinet-consents";
import { identificationErrorText } from "./lead-identification";
import { payerGateErrorText, payerReadinessReasonLabels } from "./lead-payer";
import {
  representativeDocumentFieldsMissing,
  representativeMissingText,
  riskGateErrorText,
} from "./lead-risk-assessment";
import { LEAD_SELF_DISCLOSURE_TEMPLATE, leadSelfDisclosureErrorText } from "./lead-self-disclosure";
import { emailChangedOnSave, isParentOrGuardianRelation } from "./lead-trusted-contacts";
import { clinicalRowsFromLead } from "./lead-wizard-clinical-helpers";
import {
  normalizeWizardStep,
  readinessReasonOrderSubtab,
  readinessReasonTargetFieldId,
  readinessReasonWizardStep,
  wizardStepLabel,
  type OrderDocsSubtab,
} from "./lead-wizard-steps";
import {
  CLIENT_FORM_PAYLOAD_KEYS,
  COMMERCIAL_DOCUMENT_TEMPLATE_IDS,
  CONFIDENTIALITY_RELEASE_ID,
  CONTRACT_DETAILS_MISSING_REASON,
  COST_ESTIMATE_WORK_TYPES_REASON,
  EARLIEST_BIRTH_DATE,
  ENHANCED_CHECK_SECTION_ID,
  HEALTHCARE_CONSENT_ID,
  IDENTITY_DOCUMENT_ID,
  MASTER_FIELD_IDS,
  MASTER_FIELD_ORDER,
  PRIVACY_CONSENT_ID,
  PRIVACY_DOCUMENT_ID,
  QUALIFICATION_DOCUMENT_ISSUE_KEYS,
  RISK_ASSESSMENT_SECTION_ID,
  SELF_DISCLOSURE_UNSIGNED_REASON,
  SIGNATURE_ROW_REASONS,
  asRecord,
  inputString,
  inputStringArray,
  recordFromUnknown,
  type AmlEnhancedDueDiligenceDraft,
  type AmlRiskTier,
  type AutosaveSnapshot,
  type CostEstimateAdditionalLanguage,
  type Draft,
  type MasterFieldKey,
  type MasterValidationErrors,
  type StepId,
  type StoredPersonFields,
  type TrustedContactDraft,
  type Tx,
  type ValidationIssue,
  type WizardDocumentKind,
} from "./lead-wizard-types";
import {
  discoveryReferrerMissing,
  insuranceAnswerFromStored,
  isMinor,
  offeredPreferredLanguage,
  patientInsuranceCoversGermany,
  validCostThresholdInput,
} from "./lead-wizard.model";
import {
  SANCTIONS_CONFIRMED_REASON,
  UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON,
  leadErrorMessage,
  leadIntakeTypeFromLead,
  leadPassportNameError,
  normalizeLeadServiceSelection,
  normalizeLeadServiceValue,
  sanctionsConfirmedReasonText,
  uncountedParentUnacknowledgedReasonText,
} from "./leads-model";
import { parsePepReviews } from "./pep-review";
import { documentVersionExistsErrorText, isMedicalUpload } from "./wizard-document-signing";

export function prospectMatchLabel(matchedOn: string[] | undefined, tx: (ru: string, de: string) => string) {
  const labels: Record<string, string> = {
    name_birth_date: tx("имя и дата рождения", "Name und Geburtsdatum"),
    email: tx("e-mail", "E-Mail"),
    phone: tx("телефон", "Telefon"),
  };
  return (matchedOn ?? ["name_birth_date"]).map((key) => labels[key] ?? key).join(", ");
}

export function prospectDuplicateQuestion(
  candidates: { matched_on?: string[] }[] | null,
  tx: (ru: string, de: string) => string,
) {
  return (candidates ?? []).some((candidate) => candidate.matched_on?.includes("name_birth_date") !== false)
    ? tx(
      "Данные совпадают с существующей карточкой: что именно, указано у пациента. Привязать обращение к ней или создать нового пациента?",
      "Angaben stimmen mit einer bestehenden Patientenakte überein: was genau, steht beim Patienten. Anfrage mit ihr verknüpfen oder einen neuen Patienten anlegen?",
    )
    : tx(
      "Совпадают только контактные данные: что именно, указано у пациента. Привязать можно лишь при том же имени и дате рождения. Создать нового пациента?",
      "Nur Kontaktdaten stimmen überein: was genau, steht beim Patienten. Verknüpfen geht nur bei gleichem Namen und Geburtsdatum. Neuen Patienten anlegen?",
    );
}

export function amlRiskForCountries(
  lists: RiskCountryLists,
  ...values: Array<string | null | undefined>
): {
  tier: AmlRiskTier;
  countries: string[];
} | null {
  const countries = [...new Set(values.map((value) => countryCodeFromStoredValue(value)).filter(Boolean))]
    .filter((code) => isRiskCountry(code, lists));
  if (countries.length === 0) return null;
  return {
    tier: countries.some((code) => isBlacklistCountry(code, lists)) ? "blacklist" : "high_risk",
    countries,
  };
}

export function amlCountryBoxes(
  lists: RiskCountryLists,
  country: string | null | undefined,
  citizenships: readonly string[],
  payerCountries: readonly string[],
): { resident: boolean; transaction: boolean } {
  return {
    resident: amlRiskForCountries(lists, country) !== null,
    transaction: amlRiskForCountries(lists, ...citizenships, ...payerCountries) !== null,
  };
}

export function amlEnhancedCheckRequiredText(
  check: LeadEnhancedCheck | null,
  blacklistCountries: readonly string[],
  tx: Tx,
  lang: Lang,
): string {
  const triggers = enhancedCheckTriggers(check);
  const ruleTriggers = triggers.filter((reason) => reason !== RISK_ASSESSMENT_REASON);
  const reasons = ruleTriggers.length > 0
    ? enhancedCheckReasonsText(ruleTriggers, tx)
    : blacklistCountries.length > 0
      ? tx("страна из чёрного списка", "Land auf der Blacklist")
      : enhancedCheckReasonsText(triggers, tx);
  if (!reasons) return "";
  const countries = [...new Set([...(check?.countries ?? []), ...blacklistCountries])]
    .map((code) => countryLabel(code, lang))
    .join(", ");
  return countries ? `${reasons} (${countries})` : reasons;
}

export function amlCheckSettled(check: LeadEnhancedCheck | null): boolean {
  return Boolean(check) && !check?.reasons.includes(SANCTIONS_REVIEW_PENDING);
}

export function amlEnhancedCheckHints({
  check,
  required,
  highRiskCountries,
  pep,
  tx,
  lang,
}: {
  check: LeadEnhancedCheck | null;
  required: boolean;
  highRiskCountries: readonly string[];
  pep: boolean;
  tx: Tx;
  lang: Lang;
}): string[] {
  const hints: string[] = [];
  if (check?.reasons.includes(SANCTIONS_REVIEW_PENDING)) {
    hints.push(enhancedCheckReasonsText([SANCTIONS_REVIEW_PENDING], tx));
  }
  if (highRiskCountries.length > 0 && !required) {
    hints.push(
      highRiskCountryHint(highRiskCountries.map((code) => countryLabel(code, lang)).join(", "), tx, amlCheckSettled(check)),
    );
  }
  if (pep) hints.push(pepEnhancedCheckHint(tx));
  return hints;
}

export function blankAmlEnhancedDueDiligence(): AmlEnhancedDueDiligenceDraft {
  return {
    internalRiskAnalysis: false,
    individualReview: false,
    riskReason: "",
    assetOrigin: "",
    assetOriginEvidence: [],
    pepContractPartner: false,
    pepBeneficialOwner: false,
    pepStatusChecked: false,
    pepReviews: {},
    pepOfficeFunction: "",
    pepAssetOrigin: "",
    sanctionsLinks: "",
    highRiskCountryTransaction: false,
    highRiskCountryResident: false,
    affectedThirdCountry: "",
    additionalContractPartnerInfo: "",
    additionalBeneficialOwnerInfo: "",
    intendedBusinessRelationshipInfo: "",
    contractPartnerAssetInfo: "",
    beneficialOwnerAssetInfo: "",
    transactionReasons: "",
    plannedAssetUse: "",
    managerApprovalName: "",
    unusualComplexOrLarge: false,
    unusualPattern: false,
    noLawfulPurpose: false,
    investigationResults: "",
    continuousMonitoring: "",
    additionalMeasures: "",
    reviewerName: "",
    reviewDate: appDateKey(),
  };
}

export function referrerPatientOptionLabel(option: LeadReferrerPatientOption) {
  const name = [option.title, option.first_name, option.last_name]
    .map((value) => value?.trim())
    .filter(Boolean)
    .join(" ");
  return [option.patient_id, name].filter(Boolean).join(" · ");
}

export function costEstimateAdditionalLanguage(value: unknown): CostEstimateAdditionalLanguage {
  const normalized = inputString(value).toLowerCase();
  return normalized === "ru" || normalized === "en" || normalized === "es"
    ? normalized
    : "";
}

export function germanDocumentDate(value: string) {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value.trim());
  return match ? `${match[3]}.${match[2]}.${match[1]}` : value.trim();
}

export function questionnairePayload(lead: LeadDetail) {
  const raw = asRecord(lead.raw_payload);
  return asRecord(raw?.["payload"]);
}

export function questionnaireText(lead: LeadDetail, ...keys: string[]) {
  const payload = questionnairePayload(lead);
  for (const key of keys) {
    const value = payload?.[key];
    if (typeof value === "string" && value.trim()) return value.trim();
  }
  return "";
}

export function emptyTrustedContact(): TrustedContactDraft {
  return {
    id: crypto.randomUUID(),
    relatedPatientId: "",
    relatedPatientLabel: "",
    name: "",
    phone: "",
    email: "",
    relation: "",
    birthDate: "",
    address: "",
  };
}

export function trustedContactsFromLead(lead: LeadDetail): TrustedContactDraft[] {
  const storedContacts = Array.isArray(lead.trusted_contacts)
    ? lead.trusted_contacts.flatMap((contact) => {
        const name = contact.name?.trim();
        if (!name) return [];
        return [{
          id: contact.id || crypto.randomUUID(),
          relatedPatientId: contact.related_patient_id ?? "",
          relatedPatientLabel: name,
          name,
          phone: contact.phone ?? "",
          email: contact.email ?? "",
          relation: contact.relation ?? "",
          birthDate: contact.birth_date ?? "",
          address: contact.address ?? "",
          scopeCodes: normalizeScopeCodes(contact.scope_codes ?? []),
        }];
      })
    : [];
  if (storedContacts.length > 0) return storedContacts;

  const legacyName = lead.trusted_contact_name
    ?? questionnaireText(lead, "emergencyContactName", "trustedContactName");
  if (!legacyName.trim()) return [];
  return [{
    id: crypto.randomUUID(),
    relatedPatientId: "",
    relatedPatientLabel: "",
    name: legacyName.trim(),
    phone: lead.trusted_contact_phone
      ?? questionnaireText(lead, "emergencyContactPhone", "trustedContactPhone"),
    email: lead.trusted_contact_email
      ?? questionnaireText(lead, "emergencyContactEmail", "trustedContactEmail"),
    relation: lead.trusted_contact_relation
      ?? questionnaireText(lead, "emergencyContactRelation", "trustedContactRelation"),
    birthDate: lead.trusted_contact_birth_date ?? "",
    address: lead.trusted_contact_address
      ?? questionnaireText(lead, "emergencyContactAddress", "trustedContactAddress"),
  }];
}

export function autosaveErrorDetailText(stage: string, error: unknown) {
  const status = error instanceof ApiRequestError && error.status ? ` · HTTP ${error.status}` : "";
  const message = error instanceof Error ? error.message.trim().slice(0, 200) : "";
  return `${stage}${status}${message ? ` · ${message}` : ""}`;
}

export function autosaveSnapshotSignature(snapshot: AutosaveSnapshot) {
  return JSON.stringify({
    draft: snapshot.draft,
    lines: snapshot.lines,
    paidAmount: snapshot.paidAmount,
    prepayment: snapshot.prepayment,
    prepaymentAmount: snapshot.prepaymentAmount,
  });
}

export function untouchedPrefillSignature(
  snapshot: AutosaveSnapshot | null,
  savedSignature: string,
  nextDraft: (draft: Draft) => Draft,
) {
  if (!snapshot || autosaveSnapshotSignature(snapshot) !== savedSignature) return null;
  return autosaveSnapshotSignature({ ...snapshot, draft: nextDraft(snapshot.draft) });
}

export function clientFormPayloadValues(draft: Draft): Record<(typeof CLIENT_FORM_PAYLOAD_KEYS)[number], unknown> {
  return {
    has_insurance: draft.hasInsurance ? draft.hasInsurance === "yes" : null,
    insurance_covers_germany: draft.insuranceCoversGermany,
    insurance_type: draft.insuranceType || null,
    insurance_provider: draft.insuranceProvider.trim(),
    insurance_number: draft.insuranceNumber.trim(),
    phone: draft.phone.trim(),
    middle_name: draft.middleName.trim(),
  };
}

export function withoutUnchangedClientFormAnswers<T extends Record<string, unknown>>(
  payload: T,
  known: Partial<Record<string, unknown>> | null,
): T {
  if (!known) return payload;
  const next: Record<string, unknown> = { ...payload };
  for (const key of CLIENT_FORM_PAYLOAD_KEYS) {
    if (key in next && key in known && JSON.stringify(next[key]) === JSON.stringify(known[key])) delete next[key];
  }
  return next as T;
}

export function autosavePayload(
  snapshot: AutosaveSnapshot,
  previousWizardState: Record<string, unknown>,
  includeClinicalDraft = true,
  includeLeadAnamnese = true,
) {
  const { draft, lines, paidAmount, prepayment, prepaymentAmount, step } = snapshot;
  const payload: Record<string, unknown> & { wizard_state: Record<string, unknown> } = {
    date_of_birth: draft.birthDate || undefined,
    legal_sex: draft.legalSex || undefined,
    email: draft.email.trim(),
    phone: draft.phone.trim(),
    middle_name: draft.middleName.trim(),
    suffix: draft.suffix.trim(),
    whatsapp_number: draft.whatsappNumber.trim(),
    has_insurance: draft.hasInsurance ? draft.hasInsurance === "yes" : null,
    insurance_covers_germany: draft.insuranceCoversGermany,
    insurance_type: draft.insuranceType || null,
    insurance_provider: draft.insuranceProvider.trim(),
    insurance_number: draft.insuranceNumber.trim(),
    trusted_contacts: draft.trustedContacts.map((contact) => ({
      id: contact.id,
      related_patient_id: contact.relatedPatientId || null,
      name: contact.name.trim(),
      phone: contact.phone.trim() || null,
      email: contact.email.trim() || null,
      relation: contact.relation.trim() || null,
      birth_date: contact.birthDate || null,
      address: contact.address.trim() || null,
    })),
    address_supplement: draft.addressSupplement.trim(),
    street_address: draft.street.trim(),
    city: draft.city.trim(),
    state: draft.state.trim(),
    zip_code: draft.zip.trim(),
    country: draft.country.trim(),
    citizenships: normalizeCitizenships(draft.citizenships),
    primary_language: draft.language.trim(),
    primary_concern_text: draft.concern.trim(),
    additional_concerns: draft.anamnese.trim(),
    services: draft.serviceNeeds,
    needs_interpreter: draft.serviceNeeds.includes("interpreter_support"),
    notes: draft.serviceNotes.trim(),
    services_internal_note: draft.servicesInternalNote.trim(),
    requested_specialties: draft.specialties,
    consent_privacy_practices: draft.privacyConsent,
    consent_healthcare: draft.healthcareConsent,
    referrer_patient_id: draft.discoverySource === "customer_referral"
      ? draft.referrerPatientId
      : "",
    wizard_state: {
      ...previousWizardState,
      step,
      onboarding_version: 3,
      discovery_source: draft.discoverySource,
      discovery_source_other: draft.discoverySource === "other"
        ? draft.discoverySourceOther
        : "",
      referrer_patient_id: draft.discoverySource === "customer_referral"
        ? draft.referrerPatientId || null
        : null,
      referrer_patient_label: draft.discoverySource === "customer_referral"
        ? draft.referrerPatientLabel
        : "",
      referrer: draft.referrer,
      program_date_from: draft.programDateFrom,
      program_date_to: draft.programDateTo,
      framework_contract_id: draft.frameworkContractId || null,
      contract_valid_from: draft.contractValidFrom,
      cost_threshold: validCostThresholdInput(draft.costThreshold)
        ? draft.costThreshold
        : typeof previousWizardState.cost_threshold === "string" && validCostThresholdInput(previousWizardState.cost_threshold)
          ? previousWizardState.cost_threshold
          : "",
      registration_country: undefined,
      passport_expiry: undefined,
      aml_enhanced_due_diligence: draft.amlEnhancedDueDiligence,
      selected_specialization_work_type_ids:
        draft.selectedSpecializationWorkTypeIds,
      cost_estimate_additional_language:
        draft.costEstimateAdditionalLanguage || null,
      service_comments: draft.serviceNeeds.reduce<Record<string, string>>((comments, value) => {
        const comment = draft.serviceComments[value];
        if (comment?.trim()) comments[value] = comment;
        return comments;
      }, {}),
      clinical_draft: includeClinicalDraft
        ? {
            narrative: draft.narrative,
            diagnoses: draft.diagnoses,
            medications: draft.medications,
            allergies: draft.allergies,
            caves: draft.caves,
          }
        : null,
      commercial_draft: {
        lines: lines.map((line) => ({
          id: line.id,
          agency_service_id: line.agencyServiceId,
          agency_service_price_version_id: line.agencyServicePriceVersionId,
          client_reference: line.clientReference,
          managed_by_wizard: line.managedByWizard !== false,
          is_cost_passthrough: line.isCostPassthrough === true,
          description: line.description,
          catalog_description: line.catalogDescription,
          catalog_description_items: serviceDescriptionItems(line.catalogDescriptionItems, line.catalogDescription),
          catalog_unit_label: line.catalogUnitLabel,
          currency: line.currency,
          quantity: line.quantity,
          price: line.price,
          vat: line.vat,
          discount: line.discount ?? "",
        })),
        paid_amount: paidAmount,
        prepayment,
        prepayment_amount: prepaymentAmount,
        saved_at: new Date().toISOString(),
      },
    },
  };

  if (draft.firstName.trim()) payload.first_name = draft.firstName.trim();
  if (draft.lastName.trim()) payload.last_name = draft.lastName.trim();

  if (!includeLeadAnamnese) delete payload.additional_concerns;
  return payload;
}

export function amlEnhancedDueDiligenceFromLead(lead: LeadDetail): AmlEnhancedDueDiligenceDraft {
  const stored = recordFromUnknown(lead.wizard_state?.["aml_enhanced_due_diligence"]);
  const defaults = blankAmlEnhancedDueDiligence();
  return {
    internalRiskAnalysis: stored["internalRiskAnalysis"] === true,
    individualReview: stored["individualReview"] === true,
    riskReason: inputString(stored["riskReason"]),
    assetOrigin: inputString(stored["assetOrigin"]),
    assetOriginEvidence: parseAssetOriginEvidence(stored["assetOriginEvidence"]),
    pepContractPartner: stored["pepContractPartner"] === true,
    pepBeneficialOwner: stored["pepBeneficialOwner"] === true,
    pepStatusChecked: stored["pepStatusChecked"] === true,
    pepReviews: parsePepReviews(stored["pepReviews"]),
    pepOfficeFunction: inputString(stored["pepOfficeFunction"]),
    pepAssetOrigin: inputString(stored["pepAssetOrigin"]),
    sanctionsLinks: inputString(stored["sanctionsLinks"]),
    highRiskCountryTransaction: stored["highRiskCountryTransaction"] === true,
    highRiskCountryResident: stored["highRiskCountryResident"] === true,
    affectedThirdCountry: inputString(stored["affectedThirdCountry"]),
    additionalContractPartnerInfo: inputString(stored["additionalContractPartnerInfo"]),
    additionalBeneficialOwnerInfo: inputString(stored["additionalBeneficialOwnerInfo"]),
    intendedBusinessRelationshipInfo: inputString(stored["intendedBusinessRelationshipInfo"]),
    contractPartnerAssetInfo: inputString(stored["contractPartnerAssetInfo"]),
    beneficialOwnerAssetInfo: inputString(stored["beneficialOwnerAssetInfo"]),
    transactionReasons: inputString(stored["transactionReasons"]),
    plannedAssetUse: inputString(stored["plannedAssetUse"]),
    managerApprovalName: inputString(stored["managerApprovalName"]),
    unusualComplexOrLarge: stored["unusualComplexOrLarge"] === true,
    unusualPattern: stored["unusualPattern"] === true,
    noLawfulPurpose: stored["noLawfulPurpose"] === true,
    investigationResults: inputString(stored["investigationResults"]),
    continuousMonitoring: inputString(stored["continuousMonitoring"]),
    additionalMeasures: inputString(stored["additionalMeasures"]),
    reviewerName: inputString(stored["reviewerName"]),
    reviewDate: inputString(stored["reviewDate"], defaults.reviewDate),
  };
}

export function serviceCommentsFromLead(lead: LeadDetail) {
  const stored = recordFromUnknown(lead.wizard_state?.["service_comments"]);
  return Object.entries(stored).reduce<Record<string, string>>((comments, [value, comment]) => {
    if (typeof comment !== "string" || !value.trim()) return comments;
    comments[normalizeLeadServiceValue(value)] = comment;
    return comments;
  }, {});
}

export function normalizedLanguageCode(value: string | null | undefined) {
  const key = value?.trim().toLowerCase().replaceAll("_", "-");
  if (!key) return "";
  const aliases: Record<string, string> = {
    deutsch: "de",
    german: "de",
    englisch: "en",
    english: "en",
    russisch: "ru",
    russian: "ru",
    "русский": "ru",
    ukrainisch: "uk",
    ukrainian: "uk",
    "українська": "uk",
    arabisch: "ar",
    arabic: "ar",
    portugiesisch: "pt",
    portuguese: "pt",
    "französisch": "fr",
    french: "fr",
    spanisch: "es",
    spanish: "es",
    italienisch: "it",
    italian: "it",
    "türkisch": "tr",
    turkish: "tr",
    polnisch: "pl",
    polish: "pl",
    tschechisch: "cs",
    czech: "cs",
    "dänisch": "da",
    danish: "da",
    griechisch: "el",
    greek: "el",
    lettisch: "lv",
    latvian: "lv",
    chinesisch: "zh",
    chinese: "zh",
    persisch: "fa",
    persian: "fa",
    farsi: "fa",
    urdu: "ur",
  };
  const normalized = aliases[key] ?? key.split("-")[0] ?? "";
  return LANGUAGE_OPTIONS.some((option) => option.value === normalized) ? normalized : "";
}

export function storedUkrainianLanguage(value: string | null | undefined) {
  return Boolean(value?.trim()) && (offeredPreferredLanguage(value) === "" || normalizedLanguageCode(value) === "uk");
}

export function withoutClearedUkrainianLanguage<T extends Record<string, unknown>>(
  payload: T,
  storedLanguage: string | null | undefined,
): T {
  if (payload.primary_language !== "" || !storedUkrainianLanguage(storedLanguage)) return payload;
  const next: Record<string, unknown> = { ...payload };
  delete next.primary_language;
  return next as T;
}

export function draftFromLead(lead: LeadDetail): Draft {
  const clinical = clinicalRowsFromLead(lead);
  return {
    firstName: lead.first_name ?? "",
    middleName: lead.middle_name ?? "",
    lastName: lead.last_name ?? "",
    suffix: lead.suffix ?? "",
    birthDate: lead.date_of_birth ?? "",
    legalSex: lead.legal_sex ?? "",
    email: lead.email ?? "",
    phone: lead.phone ?? "",
    addressSupplement: lead.address_supplement ?? "",
    street: lead.street_address ?? "",
    city: lead.city ?? "",
    state: lead.state ?? "",
    zip: lead.zip_code ?? "",
    country: countryCodeFromStoredValue(lead.country),
    citizenships: lead.citizenships?.length
      ? normalizeCitizenships(lead.citizenships)
      : normalizeCitizenships([countryCodeFromStoredValue(inputString(lead.wizard_state?.["registration_country"]))]),
    passportExpiry: inputString(lead.wizard_state?.["passport_expiry"]),
    amlEnhancedDueDiligence: amlEnhancedDueDiligenceFromLead(lead),
    language: storedUkrainianLanguage(lead.primary_language)
      ? ""
      : normalizedLanguageCode(lead.primary_language) || offeredPreferredLanguage(normalizedLanguageCode(lead.locale)),
    whatsappNumber: lead.whatsapp_number ?? "",
    hasInsurance: insuranceAnswerFromStored({
      hasInsurance: lead.has_insurance,
      insuranceType: lead.insurance_type,
      insuranceProvider: lead.insurance_provider,
      insuranceNumber: lead.insurance_number,
    }),
    insuranceCoversGermany: lead.insurance_covers_germany ?? "",
    insuranceType: lead.insurance_type ?? "",
    insuranceProvider: lead.insurance_type === "self_pay" ? "" : lead.insurance_provider ?? "",
    insuranceNumber: lead.insurance_type === "self_pay" ? "" : lead.insurance_number ?? "",
    trustedContacts: trustedContactsFromLead(lead),
    concern: lead.primary_concern_text ?? "",
    anamnese: clinical.narrative?.anamnese_aktuelle ?? lead.additional_concerns ?? "",
    narrative: clinical.narrative,
    diagnoses: clinical.diagnoses,
    medications: clinical.medications,
    allergies: clinical.allergies,
    caves: clinical.caves,
    serviceNeeds: normalizeLeadServiceSelection([
      ...(lead.services ?? []),
      ...(lead.needs_interpreter ? ["interpreter_support"] : []),
    ]),
    serviceComments: serviceCommentsFromLead(lead),
    discoverySource: inputString(lead.wizard_state?.["discovery_source"]) || questionnaireText(lead, "discoverySource", "howDidYouHearAboutUs", "referralSource"),
    discoverySourceOther: inputString(lead.wizard_state?.["discovery_source_other"]),
    referrerPatientId: lead.referrer_patient_id ?? "",
    referrerPatientLabel: lead.referrer_patient_id
      ? lead.referrer_patient_name
        ? [lead.referrer_patient_pid, lead.referrer_patient_name].filter(Boolean).join(" · ")
        : inputString(lead.wizard_state?.["referrer_patient_label"])
      : "",
    referrer: inputString(lead.wizard_state?.["referrer"]),
    serviceNotes: lead.notes ?? "",
    servicesInternalNote: lead.services_internal_note ?? "",
    specialties: lead.requested_specialties ?? [],
    selectedSpecializationWorkTypeIds: inputStringArray(
      lead.wizard_state?.["selected_specialization_work_type_ids"]
      ?? lead.wizard_state?.["selectedSpecializationWorkTypeIds"],
    ),
    costEstimateAdditionalLanguage: costEstimateAdditionalLanguage(
      lead.wizard_state?.["cost_estimate_additional_language"]
      ?? lead.wizard_state?.["costEstimateAdditionalLanguage"],
    ),
    programDateFrom: inputString(lead.wizard_state?.["program_date_from"]),
    programDateTo: inputString(lead.wizard_state?.["program_date_to"]),
    frameworkContractId: inputString(lead.wizard_state?.["framework_contract_id"]),
    contractValidFrom: inputString(lead.wizard_state?.["contract_valid_from"]) || appDateKey(),
    costThreshold: inputString(lead.wizard_state?.["cost_threshold"]),
    privacyConsent: lead.consent_privacy_practices,
    healthcareConsent: lead.consent_healthcare,
  };
}

export function blankDraft(): Draft {
  return {
    firstName: "",
    middleName: "",
    lastName: "",
    suffix: "",
    birthDate: "",
    legalSex: "",
    email: "",
    phone: "",
    addressSupplement: "",
    street: "",
    city: "",
    state: "",
    zip: "",
    country: "",
    citizenships: [],
    passportExpiry: "",
    amlEnhancedDueDiligence: blankAmlEnhancedDueDiligence(),
    language: "",
    whatsappNumber: "",
    hasInsurance: "",
    insuranceCoversGermany: "",
    insuranceType: "",
    insuranceProvider: "",
    insuranceNumber: "",
    trustedContacts: [],
    concern: "",
    anamnese: "",
    narrative: null,
    diagnoses: [],
    medications: [],
    allergies: [],
    caves: [],
    serviceNeeds: [],
    serviceComments: {},
    discoverySource: "",
    discoverySourceOther: "",
    referrerPatientId: "",
    referrerPatientLabel: "",
    referrer: "",
    serviceNotes: "",
    servicesInternalNote: "",
    specialties: [],
    selectedSpecializationWorkTypeIds: [],
    costEstimateAdditionalLanguage: "",
    programDateFrom: "",
    programDateTo: "",
    frameworkContractId: "",
    contractValidFrom: appDateKey(),
    costThreshold: "",
    privacyConsent: false,
    healthcareConsent: false,
  };
}

export function patientLegalSex(value: string | null | undefined) {
  const normalized = value?.trim().toLowerCase();
  if (["male", "m", "mann", "männlich", "м", "мужской"].includes(normalized ?? "")) {
    return "male";
  }
  if (["female", "f", "frau", "weiblich", "ж", "женский"].includes(normalized ?? "")) {
    return "female";
  }
  if (["diverse", "divers", "other", "другое"].includes(normalized ?? "")) {
    return "diverse";
  }
  return "";
}

export function draftFromExistingPatient(patient: PatientDetail): Draft {
  const draft = blankDraft();
  const insuranceProvider = patient.insurance_provider?.trim() ?? "";
  const insuranceNumber = patient.insurance_number?.trim() ?? "";
  const insuranceType = patient.insurance_type?.trim() ?? "";

  return {
    ...draft,
    firstName: patient.first_name?.trim() ?? "",
    lastName: patient.last_name?.trim() ?? "",
    birthDate: patient.birth_date?.trim() ?? "",
    legalSex: patientLegalSex(patient.gender),
    email: patient.email?.trim() ?? "",
    phone: patient.phone_primary?.trim() ?? "",
    addressSupplement: patient.address_supplement?.trim() ?? "",
    street: patient.address_street?.trim() ?? "",
    city: patient.address_city?.trim() ?? "",
    zip: patient.address_zip?.trim() ?? "",
    country: countryCodeForDisplay(patient.address_country) || countryCodeForDisplay(patient.residence_country),
    citizenships: patient.citizenships?.length
      ? normalizeCitizenships(patient.citizenships)
      : normalizeCitizenships([nationalityCountryCode(patient.nationality)]),
    passportExpiry: "",
    language: offeredPreferredLanguage(normalizedLanguageCode(patient.languages?.[0])),
    hasInsurance: insuranceAnswerFromStored({
      hasInsurance: null,
      insuranceType,
      insuranceProvider,
      insuranceNumber,
    }),
    insuranceCoversGermany: patientInsuranceCoversGermany(patient.intake_profile),
    privacyConsent: false,
    insuranceType,
    insuranceProvider: insuranceType === "self_pay" ? "" : insuranceProvider,
    insuranceNumber: insuranceType === "self_pay" ? "" : insuranceNumber,
  };
}

export function intakeTypeLabel(lead: LeadDetail, tx: Tx) {
  switch (leadIntakeTypeFromLead(lead)) {
    case "questionnaire":
      return tx("Опросник", "Fragebogen");
    case "form":
      return tx("Форма", "Formular");
    default:
      return tx("Внутреннее обращение", "Interne Anfrage");
  }
}

export function intakeTypeTone(lead: LeadDetail) {
  switch (leadIntakeTypeFromLead(lead)) {
    case "questionnaire":
      return "brand" as const;
    case "form":
      return "warning" as const;
    default:
      return "info" as const;
  }
}

export function intakeFlowLabel(value: string | null | undefined, tx: Tx) {
  const normalized = value?.trim().toLowerCase().replace(/[\s-]+/g, "_");
  const labels: Record<string, [string, string]> = {
    medical: ["Медицинский", "Medizinisch"],
    contact: ["Контактная форма", "Kontaktformular"],
    standard: ["Стандартный", "Standard"],
    website_wizard: ["Опросник на сайте", "Website-Fragebogen"],
    repeat_patient: ["Повторное обращение", "Erneute Anfrage"],
  };
  const label = normalized ? labels[normalized] : null;
  return label ? tx(label[0], label[1]) : value || tx("Не указано", "Nicht angegeben");
}

export function yesNoValue(value: boolean | null, tx: Tx) {
  if (value == null) return tx("Не указано", "Nicht angegeben");
  return value ? tx("Да", "Ja") : tx("Нет", "Nein");
}

export function phoneTypeLabel(value: string | null | undefined, tx: Tx) {
  const labels: Record<string, [string, string]> = {
    mobile: ["Мобильный", "Mobil"],
    home: ["Домашний", "Privat"],
    private: ["Личный", "Privat"],
    work: ["Рабочий", "Geschäftlich"],
    other: ["Другой", "Sonstige"],
  };
  const normalized = value?.trim().toLowerCase();
  const label = normalized ? labels[normalized] : null;
  return label ? tx(label[0], label[1]) : value || tx("Не указано", "Nicht angegeben");
}

export function serviceNeedLabel(value: string, tx: Tx) {
  const normalized = value.trim().toLowerCase().replace(/[\s-]+/g, "_");
  const labels: Record<string, [string, string]> = {
    medical: ["Медицинское сопровождение", "Medizinische Betreuung"],
    medical_support: ["Медицинское сопровождение", "Medizinische Betreuung"],
    treatment: ["Организация лечения", "Behandlungsorganisation"],
    driver: ["Водитель", "Fahrer"],
    chauffeur: ["Водитель", "Fahrer"],
    transfer: ["Трансфер", "Transfer"],
    airport_transfer: ["Трансфер из аэропорта", "Flughafentransfer"],
    concierge: ["Консьерж", "Concierge"],
    concierge_support: ["Консьерж", "Concierge"],
    interpreter: ["Переводчик", "Dolmetscher"],
  };
  const label = labels[normalized];
  return label ? tx(label[0], label[1]) : value;
}

export function wizardDocumentKind(item: DocumentItem): WizardDocumentKind | null {
  if (item.art === AML_ASSET_ORIGIN_EVIDENCE_ART) return null;
  if (isOtherPersonUploadArt(item.art)) return null;
  const templateId = item.generated_template_id?.trim().toLowerCase();
  if (templateId === "privacy_information") return "privacy_information";
  if (templateId === "enhanced_due_diligence") return "enhanced_due_diligence";
  if (templateId === GWG_IDENTIFICATION_TEMPLATE) return "gwg_identification";
  if (templateId === LEAD_SELF_DISCLOSURE_TEMPLATE) return "lead_self_disclosure";

  const complianceKind = item.compliance_kind?.trim().toLowerCase();
  if (complianceKind === "identity" || complianceKind === "confidentiality_release") {
    return complianceKind;
  }
  if (complianceKind === "dsgvo") return "privacy_consents";

  if (templateId === "confidentiality_release") return "confidentiality_release";
  if (
    templateId === "privacy_consents"
    || templateId === "consent_data_release_child"
    || templateId === "consent_data_release_single"
  ) {
    return "privacy_consents";
  }

  if (isMedicalUpload(item)) return null;
  const classification = [item.art, item.category, item.auto_name, item.original_filename]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  if (classification.includes("identity") || classification.includes("passport") || classification.includes("ausweis")) {
    return "identity";
  }
  if (classification.includes("schweigepflicht")) {
    return "confidentiality_release";
  }
  if (classification.includes("dsgvo") || classification.includes("datenschutz") || classification.includes("einwilligung")) {
    return "privacy_consents";
  }
  return null;
}

export function wizardDocumentFilename(document: DocumentItem) {
  const filename = document.original_filename || document.auto_name || "document";
  const mimeType = document.mime_type?.split(";", 1)[0]?.trim().toLowerCase();
  if (mimeType !== "application/pdf" || /\.pdf$/i.test(filename)) return filename;
  const filenameWithoutExtension = filename.replace(/\.[a-z0-9]{1,10}$/i, "");
  return `${filenameWithoutExtension || "document"}.pdf`;
}

export function wizardDocumentComplianceKind(document: DocumentItem): DocumentComplianceKind | null {
  if (document.generated_template_id === "framework_contract") return "framework_contract";
  if (document.generated_template_id === "cost_coverage_declaration") return "cost_coverage_declaration";
  const kind = wizardDocumentKind(document);
  if (kind === "privacy_consents") return "dsgvo";
  if (kind === "gwg_identification" || kind === "lead_self_disclosure") return "other";
  return kind === "privacy_information" ? null : kind;
}

export function wizardDocumentPreviewKind(document: DocumentItem): "image" | "pdf" | null {
  const mimeType = document.mime_type?.trim().toLowerCase() ?? "";
  const filename = wizardDocumentFilename(document).toLowerCase();
  if (mimeType.startsWith("image/") || /\.(?:avif|bmp|gif|jpe?g|png|webp)$/.test(filename)) {
    return "image";
  }
  if (mimeType === "application/pdf" || filename.endsWith(".pdf")) return "pdf";
  return null;
}

export function isConvertedLead(lead: Pick<LeadDetail, "converted_patient_id" | "qualification_status"> | null | undefined): boolean {
  return Boolean(lead && (lead.converted_patient_id || lead.qualification_status === "converted"));
}

export function withConvertedOrderDocuments(own: DocumentItem[], orderDocuments: DocumentItem[]): DocumentItem[] {
  const seen = new Set(own.map((item) => item.id));
  const moved = orderDocuments.filter((item) => {
    if (seen.has(item.id) || !item.generated_template_id) return false;
    seen.add(item.id);
    return COMMERCIAL_DOCUMENT_TEMPLATE_IDS.has(item.generated_template_id) || wizardDocumentKind(item) !== null;
  });
  return moved.length > 0 ? [...own, ...moved] : own;
}

export async function addConvertedLeadOrderDocuments(
  leadId: string,
  own: DocumentItem[],
  knownOrders?: readonly { id: string }[] | null,
): Promise<DocumentItem[]> {
  const orders = knownOrders ?? await fetchOrders("/orders?lead_id=" + encodeURIComponent(leadId)).catch(() => []);
  const orderDocuments = await Promise.all(orders.map((order) => fetchDocuments(
    "/documents?order_id=" + encodeURIComponent(order.id) + "&include_archived_versions=true",
  ).catch(() => [])));
  return withConvertedOrderDocuments(own, orderDocuments.flat());
}

export function saveBlobAs(blob: Blob, fileName: string) {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

export function outdatedDocumentSignErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.error ?? error.body?.code ?? error.code;
  if (code === "order_document_outdated") {
    return tx(
      "Документ заказа устарел: заказ изменился после его создания. Создайте новую версию документа заказа и подпишите её.",
      "Der Einzelauftrag ist veraltet: Der Auftrag wurde nach seiner Erstellung geändert. Erstellen Sie eine neue Version des Einzelauftrags und lassen Sie diese unterschreiben.",
    );
  }
  if (code === "estimate_document_outdated") {
    return tx(
      "Смета устарела: заказ изменился после её создания. Пересчитайте смету, создайте новую версию документа и подпишите её.",
      "Der Kostenvoranschlag ist veraltet: Der Auftrag wurde nach seiner Erstellung geändert. Berechnen Sie ihn neu, erstellen Sie eine neue Version und lassen Sie diese unterschreiben.",
    );
  }
  if (code === "framework_document_outdated") {
    return tx(
      "Рамочный договор устарел: заказчик изменился после его создания. Создайте новую версию договора и подпишите её.",
      "Der Rahmenvertrag ist veraltet: Der Auftraggeber wurde nach seiner Erstellung geändert. Erstellen Sie eine neue Version und lassen Sie diese unterschreiben.",
    );
  }
  return null;
}

export function commercialDocumentErrorId(templateId: string): string {
  return `lead-commercial-document-error-${templateId}`;
}

export function frameworkContractSignErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError) || error.body?.error !== "payer_gate_blocked") return null;
  const reasons = Array.isArray(error.body.reasons) ? error.body.reasons : [];
  if (reasons.length !== 1 || reasons[0] !== "client_order_signature_missing") return null;
  return tx(
    "Подпись рамочного договора подтверждается после подписи заказа: сначала загрузите скан подписанного документа заказа («Подписано на бумаге» в блоке «Подписи») или подпишите его электронно, затем подтвердите подпись договора.",
    "Die Unterschrift des Rahmenvertrags wird nach der Unterschrift des Auftrags bestätigt: zuerst den Scan des unterschriebenen Einzelauftrags hochladen („Auf Papier unterschrieben“ unter „Unterschriften“) oder ihn elektronisch unterschreiben lassen, dann die Vertragsunterschrift bestätigen.",
  );
}

export function wizardSignatureErrorText(error: unknown, tx: Tx): string | null {
  return frameworkContractSignErrorText(error, tx)
    ?? payerGateErrorText(error, tx)
    ?? riskGateErrorText(error, tx)
    ?? outdatedDocumentSignErrorText(error, tx)
    ?? gwgSheetErrorText(error, tx);
}

export function errorText(error: unknown, tx: Tx): string {
  const payerGate = payerGateErrorText(error, tx) ?? riskGateErrorText(error, tx) ?? outdatedDocumentSignErrorText(error, tx);
  if (payerGate) return payerGate;
  const representation = gwgSheetErrorText(error, tx)
    ?? identificationErrorText(error, tx)
    ?? leadSelfDisclosureErrorText(error, tx)
    ?? documentVersionExistsErrorText(error, tx);
  if (representation) return representation;
  if (error instanceof Error && error.message === "Generate the current order document before confirming its signatures") {
    return tx("Сначала создайте актуальную версию документа заказа, затем подтвердите подписи", "Erstellen Sie zuerst die aktuelle Auftragsversion und bestätigen Sie anschließend die Unterschriften");
  }
  return leadErrorMessage(error, tx);
}

export function readinessStepLabel(key: string, tx: Tx, repeatIntake = false) {
  return wizardStepLabel(normalizeWizardStep(key), tx, repeatIntake);
}

export function riskGateRefusal(error: unknown): boolean {
  if (!(error instanceof ApiRequestError)) return false;
  return (error.body?.error ?? error.body?.code ?? error.code) === "risk_review_required";
}

export function minorIdentityReasonLabel(tx: Tx) {
  return tx(
    "Подтвердите документы, удостоверяющие личность родителей или опекуна",
    "Ausweisdokumente der Eltern bzw. des Vormunds bestätigen",
  );
}

export function estimateDocumentOutdatedText(tx: Tx) {
  return tx("Смета к заказу устарела — создайте новую версию", "Kostenvoranschlag zum Auftrag veraltet – neue Version erstellen");
}

export function readinessReasonLabel(reason: string, tx: Tx, minor = false) {
  if (minor && reason === "Identity document is not verified") return minorIdentityReasonLabel(tx);
  const labels: Record<string, string> = {
    "Lead must be qualified before conversion": tx("Подтвердите данные обращения", "Angaben zum Anliegen bestätigen"),
    "Compliance is not signed yet": tx("Нет подписанного пакета DSGVO (форма согласия, приложение 1)", "Unterschriebenes DSGVO-Paket fehlt (Einverständniserklärung, Anlage 1)"),
    "Payer GwG sheet is not signed": tx("Подпишите лист идентификации GwG плательщика", "GwG-Identifizierungsbogen des Zahlers unterschreiben"),
    "Birth date is missing": tx("Укажите дату рождения", "Geburtsdatum angeben"),
    "Legal sex is missing": tx("Укажите пол по документам", "Geschlecht laut Ausweisdokument angeben"),
    "Email or phone is required": tx("Укажите электронную почту или телефон", "E-Mail-Adresse oder Telefonnummer angeben"),
    "Privacy practices consent is missing": tx("Получите согласие на обработку запроса (в кабинете или на бумаге)", "Einwilligung zur Bearbeitung der Anfrage einholen (Kundenkabinett oder Papier)"),
    "Healthcare consent is missing": tx("Получите согласие на обработку медицинских данных", "Einwilligung zur Verarbeitung von Gesundheitsdaten einholen"),
    "Complete street, city and postal code": tx("Заполните улицу, город и почтовый индекс", "Straße, Ort und Postleitzahl vollständig angeben"),
    "Complete city and postal code": tx("Заполните город и почтовый индекс", "Ort und Postleitzahl vollständig angeben"),
    "Requested specialty is missing": tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
    "Identity document is not verified": tx("Подтвердите документ, удостоверяющий личность", "Ausweisdokument bestätigen"),
    "Signed DSGVO document is missing": tx("Нет подписанного пакета DSGVO (форма согласия, приложение 1)", "Unterschriebenes DSGVO-Paket fehlt (Einverständniserklärung, Anlage 1)"),
    "Signed confidentiality release is missing": tx("Нужно подписанное освобождение от медицинской тайны", "Unterzeichnete Schweigepflichtsentbindung erforderlich"),
    [SELF_DISCLOSURE_UNSIGNED_REASON]: tx("Анкета пациента не подписана — обязательна при первичном оформлении нового пациента", "Patientenformular nicht unterschrieben – Pflicht bei der Erstaufnahme eines neuen Patienten"),
    "Enhanced due diligence document is missing": tx("Заполните усиленную AML-проверку и создайте документ", "Verstärkte AML-Sorgfaltsprüfung ausfüllen und Dokument erstellen"),
    "Enhanced due diligence document is not signed": tx("Получите подпись на документе усиленной AML-проверки", "Unterschrift für die verstärkte AML-Sorgfaltsprüfung einholen"),
    "Risk assessment waits for a staff decision": tx("Нужно решение по оценке риска (Оплата и проверки → «Оценка риска»)", "Entscheidung zur Risikobewertung nötig (Zahlung & Prüfung → „Risikobewertung“)"),
    "Framework contract is not signed": tx("Подпишите рамочный договор", "Rahmenvertrag unterzeichnen"),
    "Framework contract was terminated; create a new contract": tx("Рамочный договор расторгнут — оформите новый договор", "Rahmenvertrag wurde gekündigt – neuen Vertrag erstellen"),
    "Framework contract document is missing": tx("Создайте документ рамочного договора", "Rahmenvertragsdokument erstellen"),
    "Onboarding order is missing": tx("Создайте заказ", "Auftrag erstellen"),
    "Order needs at least one valid service": tx("Добавьте в заказ хотя бы одну услугу", "Mindestens eine Leistung zum Auftrag hinzufügen"),
    "Order document is missing": tx("Создайте документ заказа", "Einzelauftrag erstellen"),
    "Order cost estimate document is missing": tx("Создайте смету к заказу", "Kostenvoranschlag zum Einzelauftrag erstellen"),
    "Customer order signature is missing": tx("Получите подпись клиента на заказе", "Unterschrift des Kunden für den Auftrag einholen"),
    "Agency order signature is missing": tx("Подтвердите заказ со стороны агентства", "Auftrag durch die Agentur bestätigen"),
    "Quote is not accepted": tx("Получите подпись клиента на смете (электронно или скан)", "Unterschrift des Kunden auf dem Kostenvoranschlag einholen (elektronisch oder Scan)"),
    "Cost estimate document is missing": tx("Создайте предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation erstellen"),
    "Preliminary cost calculation document is missing": tx("Создайте предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation erstellen"),
    [COST_ESTIMATE_WORK_TYPES_REASON]: tx("Выберите медицинские виды работ для предварительного расчёта", "Medizinische Leistungsarten für die vorläufige Kostenkalkulation auswählen"),
    "Required prepayment is not complete": tx("Предоплата получена не полностью", "Vorauszahlung noch nicht vollständig eingegangen"),
    "Lead is already converted": tx("Пациент уже создан", "Patient wurde bereits angelegt"),
    [CONTRACT_DETAILS_MISSING_REASON]: tx("Данные представителей для договора неполные", "Angaben der Vertreter für den Vertrag unvollständig"),
    [SANCTIONS_CONFIRMED_REASON]: sanctionsConfirmedReasonText(tx),
    [UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON]: uncountedParentUnacknowledgedReasonText(tx),
    "Address country is missing": tx("Укажите страну в адресе", "Land in der Anschrift angeben"),
    "Preferred language is missing": tx("Укажите предпочитаемый язык", "Bevorzugte Sprache angeben"),
    "First and last name are required": tx("Укажите имя и фамилию", "Vor- und Nachnamen angeben"),
    "Cost assumption declaration is missing": tx("Создайте заявление о принятии расходов", "Kostenübernahmeerklärung erstellen"),
    "Cost assumption declaration is not signed": tx("Получите подпись на заявлении о принятии расходов", "Unterschrift auf der Kostenübernahmeerklärung einholen"),
    "Payer declaration is missing": tx("Нет заявления плательщика", "Erklärung des Zahlers fehlt"),
    "Source of funds is missing": tx("Укажите происхождение средств", "Mittelherkunft angeben"),
    ...payerReadinessReasonLabels(tx),
  };
  return labels[reason] ?? tx(`Проверьте данные: ${reason}`, `Angaben prüfen: ${reason}`);
}

export function contractDetailsMissingOf(readiness: unknown): string[] {
  const value = readiness && typeof readiness === "object" ? (readiness as { contract_details_missing?: unknown }).contract_details_missing : null;
  return Array.isArray(value) ? value.filter((key): key is string => typeof key === "string") : [];
}

export function readinessReasonText(reason: string, tx: Tx, minor: boolean, readiness: unknown, estimateDocumentExists = false): string {
  if (reason === "Order cost estimate document is missing" && estimateDocumentExists) return estimateDocumentOutdatedText(tx);
  const label = readinessReasonLabel(reason, tx, minor);
  if (reason !== CONTRACT_DETAILS_MISSING_REASON) return label;
  const missing = contractDetailsMissingOf(readiness);
  const detail = representativeMissingText(missing, tx);
  if (!detail) return label;
  const where = representativeDocumentFieldsMissing(missing)
    ? tx(
      "Вносится на шаге «Клиент» в блоке «Документы, удостоверяющие личность», в карточке этого лица.",
      "Wird im Schritt „Kunde“ im Block „Ausweisdokumente“ in der Karte dieser Person erfasst.",
    )
    : tx("Вносится в карточке представителя на шаге «Клиент».", "Wird in der Vertreterkarte im Schritt „Kunde“ erfasst.");
  return `${label}. ${detail} ${where}`;
}

export function readinessReasonStep(reason: string): StepId {
  return readinessReasonWizardStep(reason);
}

export function readinessReasonJumpStep(reason: string): StepId {
  return SIGNATURE_ROW_REASONS[reason] ? "order_docs" : readinessReasonStep(reason);
}

export function readinessReasonJumpSubtab(reason: string): OrderDocsSubtab | undefined {
  return SIGNATURE_ROW_REASONS[reason] ? "docs" : readinessReasonOrderSubtab(reason);
}

export function readinessReasonFieldId(reason: string, draft: Draft | null) {
  return SIGNATURE_ROW_REASONS[reason] ?? readinessReasonTargetFieldId(reason, draft, MASTER_FIELD_IDS);
}

export function masterValidationIssues(errors: MasterValidationErrors, tx: Tx): ValidationIssue[] {
  const labels: Record<MasterFieldKey, string> = {
    referrerPatientId: tx("Рекомендовавший клиент", "Empfehlender Kunde"),
    guardian: tx("Родитель или законный представитель", "Elternteil oder gesetzlicher Vertreter"),
    firstName: tx("Имя", "Vorname"),
    lastName: tx("Фамилия", "Nachname"),
    middleName: tx("Отчество / второе имя", "Zweiter Vorname"),
    birthDate: tx("Дата рождения", "Geburtsdatum"),
    legalSex: tx("Пол согласно документам", "Geschlecht laut Ausweisdokument"),
    email: tx("Электронная почта", "E-Mail-Adresse"),
    phone: tx("Телефон", "Telefonnummer"),
    street: tx("Улица и дом", "Straße und Hausnummer"),
    city: tx("Город", "Ort"),
    zip: tx("Почтовый индекс", "Postleitzahl"),
    insuranceType: tx("Тип страхования", "Versicherungsart"),
    insuranceProvider: tx("Страховая компания", "Versicherer"),
    insuranceNumber: tx("Номер полиса", "Versicherungsnummer"),
  };
  const sharedContactError = errors.email && errors.email === errors.phone
    ? errors.email
    : null;

  return MASTER_FIELD_ORDER.flatMap((field) => {
    const message = errors[field];
    if (!message) return [];
    if (field === "phone" && sharedContactError) return [];
    if (field === "email" && sharedContactError) {
      return [{
        key: "primary-contact",
        step: "client" as const,
        message: sharedContactError,
        fieldId: MASTER_FIELD_IDS.email,
      }];
    }
    return [{
      key: field,
      step: "client" as const,
      message: `${labels[field]}: ${message}`,
      fieldId: MASTER_FIELD_IDS[field],
    }];
  });
}

export function qualificationDocumentIssues(issues: ValidationIssue[]): ValidationIssue[] {
  return issues.filter((issue) => QUALIFICATION_DOCUMENT_ISSUE_KEYS.has(issue.key));
}

export function documentsValidationIssues(
  draft: Draft | null,
  documents: Record<WizardDocumentKind, DocumentItem[]>,
  tx: Tx,
  existingChecks?: Map<string, boolean>,
  amlRequired = false,
  demoChecks: readonly string[] = [],
  cabinet: CabinetConsents = NO_CABINET_CONSENTS,
  riskHeld = false,
  identityVerifiedByServer = false,
): ValidationIssue[] {
  if (!draft) return [];
  const issues: ValidationIssue[] = [];
  if (riskHeld) {
    issues.push({
      key: "risk-assessment",
      step: "payer_compliance",
      message: readinessReasonLabel("Risk assessment waits for a staff decision", tx),
      fieldId: RISK_ASSESSMENT_SECTION_ID,
    });
  }
  if (!draft.privacyConsent && !cabinet.privacy) {
    issues.push({
      key: "privacy-consent",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Privacy practices consent is missing", tx),
      fieldId: PRIVACY_CONSENT_ID,
    });
  }
  if (!draft.healthcareConsent && !cabinet.healthcare) {
    issues.push({
      key: "healthcare-consent",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Healthcare consent is missing", tx),
      fieldId: HEALTHCARE_CONSENT_ID,
    });
  }
  if (!demoChecks.includes("confidentiality_release_signed") && !existingChecks?.get("confidentiality_release_signed") && !documents.confidentiality_release.some((document) => (
    document.signed_at && document.compliance_kind === "confidentiality_release"
  )) && !documents.privacy_consents.some((document) => (
    document.signed_at
    && ["consent_data_release_child", "consent_data_release_single"].includes(document.generated_template_id ?? "")
  ))) {
    issues.push({
      key: "confidentiality-release",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Signed confidentiality release is missing", tx),
      fieldId: CONFIDENTIALITY_RELEASE_ID,
    });
  }
  if (!demoChecks.includes("dsgvo_document_signed") && !existingChecks?.get("dsgvo_document_signed") && !documents.privacy_consents.some((document) => (
    document.signed_at && document.compliance_kind === "dsgvo"
  ))) {
    issues.push({
      key: "privacy-document",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Signed DSGVO document is missing", tx),
      fieldId: PRIVACY_DOCUMENT_ID,
    });
  }
  if (!existingChecks?.get("identity_document_verified") && !identityVerifiedByServer && !documents.identity.some((document) => (
    document.signed_at && document.compliance_kind === "identity"
  ))) {
    issues.push({
      key: "identity-document",
      step: "client",
      message: isMinor(draft.birthDate, new Date())
        ? minorIdentityReasonLabel(tx)
        : readinessReasonLabel("Identity document is not verified", tx),
      fieldId: IDENTITY_DOCUMENT_ID,
    });
  }
  if (amlRequired && !demoChecks.includes("enhanced_due_diligence_document_signed") && !documents.enhanced_due_diligence.some((document) => (
    document.signed_at && document.compliance_kind === "enhanced_due_diligence"
  ))) {
    const documentGenerated = documents.enhanced_due_diligence.length > 0;
    issues.push({
      key: "enhanced-due-diligence-document",
      step: "payer_compliance",
      message: readinessReasonLabel(
        documentGenerated
          ? "Enhanced due diligence document is not signed"
          : "Enhanced due diligence document is missing",
        tx,
      ),
      fieldId: ENHANCED_CHECK_SECTION_ID,
    });
  }
  return issues;
}

export function minorEmailOptional(draft: Pick<Draft, "birthDate">): boolean {
  return isMinor(draft.birthDate, new Date());
}

export function validateMasterDraft(
  draft: Draft | null,
  tx: Tx,
  repeatIntake: boolean,
  emailNoMail = false,
  cabinetHealthcare = false,
  stored: StoredPersonFields = {},
): MasterValidationErrors {
  if (!draft) return {};

  const errors: MasterValidationErrors = {};
  const required = tx("Обязательное поле", "Pflichtfeld");
  if (discoveryReferrerMissing(draft, repeatIntake)) {
    errors.referrerPatientId = required;
  }
  const changedValue = (value: string, before: string | null | undefined) => oneLine(value) !== oneLine(before);
  const nameTooLong = tx(`Не более ${PERSON_NAME_MAX} символов`, `Höchstens ${PERSON_NAME_MAX} Zeichen`);
  if (!draft.firstName.trim()) errors.firstName = required;
  else if (changedValue(draft.firstName, stored.firstName) && oneLine(draft.firstName).length > PERSON_NAME_MAX) errors.firstName = nameTooLong;
  if (!draft.lastName.trim()) errors.lastName = required;
  else if (changedValue(draft.lastName, stored.lastName) && oneLine(draft.lastName).length > PERSON_NAME_MAX) errors.lastName = nameTooLong;
  if (!repeatIntake) {
    const passportName = {
      firstName: leadPassportNameError(draft.firstName, stored.firstName, tx),
      lastName: leadPassportNameError(draft.lastName, stored.lastName, tx),
      middleName: leadPassportNameError(draft.middleName, stored.middleName, tx),
    };
    if (!errors.firstName && passportName.firstName) errors.firstName = passportName.firstName;
    if (!errors.lastName && passportName.lastName) errors.lastName = passportName.lastName;
    if (passportName.middleName) errors.middleName = passportName.middleName;
  }
  if (changedValue(draft.city, stored.city) && oneLine(draft.city).length > PERSON_CITY_MAX) {
    errors.city = tx(`Не более ${PERSON_CITY_MAX} символов`, `Höchstens ${PERSON_CITY_MAX} Zeichen`);
  }
  if (!draft.birthDate) {
    errors.birthDate = required;
  } else if (draft.birthDate > appDateKey()) {
    errors.birthDate = tx(
      "Дата рождения не может быть в будущем",
      "Das Geburtsdatum darf nicht in der Zukunft liegen",
    );
  } else if (draft.birthDate < EARLIEST_BIRTH_DATE) {
    errors.birthDate = tx(
      "Дата рождения не может быть раньше 01.01.1900",
      "Das Geburtsdatum darf nicht vor dem 01.01.1900 liegen",
    );
  }
  if (isMinor(draft.birthDate, new Date())) {
    const guardian = draft.trustedContacts.find((contact) => (
      isParentOrGuardianRelation(contact.relation)
      && contact.name.trim()
      && (contact.email.trim() || contact.phone.trim())
    ));
    if (!guardian) {
      errors.guardian = tx(
        "Для несовершеннолетнего укажите мать, отца или законного представителя с контактными данными",
        "Für Minderjährige Elternteil oder gesetzlichen Vertreter mit Kontaktdaten angeben",
      );
    }
  }
  if (!draft.legalSex) errors.legalSex = required;

  const email = draft.email.trim();
  const phone = draft.phone.trim();
  if (!repeatIntake && !email && !minorEmailOptional(draft)) {
    errors.email = tx(
      "Обязательное поле — это логин пациента в портале",
      "Pflichtfeld – Login des Patienten im Portal",
    );
    if (phone && changedValue(phone, stored.phone) && !isValidPersonPhone(phone)) {
      errors.phone = tx(
        "Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .",
        "Gültige Telefonnummer eingeben: mindestens 6 Ziffern, nur Ziffern, +, Leerzeichen, ( ) - / .",
      );
    }
  } else if (repeatIntake && !email && !phone && !minorEmailOptional(draft)) {
    const contactRequired = tx(
      "Укажите электронную почту или телефон",
      "E-Mail oder Telefonnummer angeben",
    );
    errors.email = contactRequired;
    errors.phone = contactRequired;
  } else {
    if (email && !isValidEmailAddress(email)) {
      errors.email = tx(
        "Введите корректный адрес электронной почты",
        "Gültige E-Mail-Adresse eingeben",
      );
    } else if (email && emailNoMail && emailChangedOnSave(email, stored.email)) {
      errors.email = emailDomainWarningText(email, tx("ru", "de"));
    }
    if (phone && changedValue(phone, stored.phone) && !isValidPersonPhone(phone)) {
      errors.phone = tx(
        "Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .",
        "Gültige Telefonnummer eingeben: mindestens 6 Ziffern, nur Ziffern, +, Leerzeichen, ( ) - / .",
      );
    }
  }

  if (draft.healthcareConsent || cabinetHealthcare) {
    if (!draft.street.trim()) errors.street = required;
    if (!draft.city.trim()) errors.city = required;
    if (!draft.zip.trim()) errors.zip = required;
  }
  if (draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay") {
    if (!draft.insuranceType) errors.insuranceType = required;
    if (!draft.insuranceProvider.trim()) errors.insuranceProvider = required;
    if (!draft.insuranceNumber.trim()) errors.insuranceNumber = required;
  }
  return errors;
}

export async function fetchWizardContracts(lead: LeadDetail): Promise<ContractItem[]> {
  const contracts = await fetchContracts(`/framework-contracts?lead_id=${encodeURIComponent(lead.id)}`);
  const selectedId = inputString(lead.wizard_state?.["framework_contract_id"]);
  if (!selectedId || contracts.some(item => item.id === selectedId)) return contracts;
  const selected = await fetchContract(selectedId).catch(() => null);
  return selected ? [...contracts, selected] : contracts;
}
