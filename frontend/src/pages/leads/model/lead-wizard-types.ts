import type { ConsentRecipientScope } from "@/lib/consent-recipient-scope";
import type { AssetOriginEvidence } from "@/pages/documents/model/asset-origin-evidence";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import type {
  ClinicalDiagnosis,
  ClinicalMedication,
  ClinicalNarrative,
  ClinicalWarning,
} from "@/pages/patients/data/patient-clinical";
import type { PatientDetail } from "@/pages/patients/model/list-model";

import type { RepresentativeDetails } from "../data/lead-representation-api";
import type { LeadSourcePerson } from "./lead-source-person";
import type { TrustedContactRepresentativeDetails } from "./lead-trusted-contacts";
import { WIZARD_STEPS, type OrderDocsSubtab, type WizardStepId } from "./lead-wizard-steps";
import type { LeadWizardEntryPoint } from "./lead-wizard.model";
import type { PepReviews } from "./pep-review";

export type Tx = (ru: string, de: string) => string;
export type StepId = WizardStepId;
export type CaseListItem = { id: string };

export type LeadWizardProps = {
  leadId: string | null;
  open: boolean;
  createMode?: boolean;
  entryPoint: LeadWizardEntryPoint;
  creationKey?: string;
  existingPatient?: PatientDetail | null;
  sourcePerson?: LeadSourcePerson | null;
  onNewRequestForPerson?: (source: LeadSourcePerson) => void;
  onOpenChange: (open: boolean) => void;
  onCreated?: (leadId: string) => void;
  onContactsSaved?: () => void;
  onConverted?: (patientId: string) => void;
  onArchived?: () => void;
  onShowDetails?: (leadId: string) => void;
  onOrderCreated?: (orderId: string) => void;
};

export type TrustedContactDraft = {
  id: string;
  relatedPatientId: string;
  relatedPatientLabel: string;
  name: string;
  phone: string;
  email: string;
  relation: string;
  birthDate: string;
  address: string;
  scopeCodes?: ConsentRecipientScope[];
  representativeDetails?: TrustedContactRepresentativeDetails;
};

export type GuardianCandidatePrefill = {
  key: string;
  values: RepresentativeDetails;
  hasDetails: boolean;
  source: "patient" | "lead" | "contact";
  displayId: string | null;
  document: {
    type: string | null;
    number: string | null;
    validUntil: string | null;
    issuingAuthority?: string | null;
    issuingCountry?: string | null;
    issuedOn?: string | null;
  } | null;
};

export type AmlRiskTier = "high_risk" | "blacklist";

export type AmlEnhancedDueDiligenceDraft = {
  internalRiskAnalysis: boolean;
  individualReview: boolean;
  riskReason: string;
  assetOrigin: string;
  assetOriginEvidence: AssetOriginEvidence[];
  pepContractPartner: boolean;
  pepBeneficialOwner: boolean;
  pepStatusChecked: boolean;
  pepReviews: PepReviews;
  pepOfficeFunction: string;
  pepAssetOrigin: string;
  sanctionsLinks: string;
  highRiskCountryTransaction: boolean;
  highRiskCountryResident: boolean;
  affectedThirdCountry: string;
  additionalContractPartnerInfo: string;
  additionalBeneficialOwnerInfo: string;
  intendedBusinessRelationshipInfo: string;
  contractPartnerAssetInfo: string;
  beneficialOwnerAssetInfo: string;
  transactionReasons: string;
  plannedAssetUse: string;
  managerApprovalName: string;
  unusualComplexOrLarge: boolean;
  unusualPattern: boolean;
  noLawfulPurpose: boolean;
  investigationResults: string;
  continuousMonitoring: string;
  additionalMeasures: string;
  reviewerName: string;
  reviewDate: string;
};

export type CostEstimateDocumentLanguage = "de" | "ru" | "de-ru";
export type CostEstimateAdditionalLanguage = "" | "ru" | "en" | "es";

export type Draft = {
  firstName: string;
  middleName: string;
  lastName: string;
  suffix: string;
  birthDate: string;
  legalSex: string;
  email: string;
  phone: string;
  addressSupplement: string;
  street: string;
  city: string;
  state: string;
  zip: string;
  country: string;
  citizenships: string[];
  passportExpiry: string;
  amlEnhancedDueDiligence: AmlEnhancedDueDiligenceDraft;
  language: string;
  whatsappNumber: string;
  hasInsurance: "" | "yes" | "no";
  insuranceCoversGermany: string;
  insuranceType: string;
  insuranceProvider: string;
  insuranceNumber: string;
  trustedContacts: TrustedContactDraft[];
  concern: string;
  anamnese: string;
  narrative: ClinicalNarrative | null;
  diagnoses: ClinicalDiagnosis[];
  medications: ClinicalMedication[];
  allergies: ClinicalWarning[];
  caves: ClinicalWarning[];
  serviceNeeds: string[];
  serviceComments: Record<string, string>;
  discoverySource: string;
  discoverySourceOther: string;
  referrerPatientId: string;
  referrerPatientLabel: string;
  referrer: string;
  serviceNotes: string;
  servicesInternalNote: string;
  specialties: string[];
  selectedSpecializationWorkTypeIds: string[];
  costEstimateAdditionalLanguage: CostEstimateAdditionalLanguage;
  programDateFrom: string;
  programDateTo: string;
  frameworkContractId: string;
  contractValidFrom: string;
  costThreshold: string;
  privacyConsent: boolean;
  healthcareConsent: boolean;
};

export type AutosaveStatus = "idle" | "dirty" | "saving" | "saved" | "error";
export type WizardDocumentKind =
  | "identity"
  | "confidentiality_release"
  | "privacy_information"
  | "privacy_consents"
  | "enhanced_due_diligence"
  | "gwg_identification"
  | "lead_self_disclosure";
export type CommercialDocumentKind =
  | "framework_contract"
  | "single_order"
  | "order_cost_estimate"
  | "cost_estimate";

export const CONTRACT_START_DOCUMENTS: readonly CommercialDocumentKind[] = [
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "cost_estimate",
];

export type AutosaveSnapshot = {
  draft: Draft;
  lines: ServiceLine[];
  paidAmount: string;
  prepayment: boolean;
  prepaymentAmount: string;
  step: StepId;
};

export type StoredCommercialDraft = {
  lines: ServiceLine[];
  savedAt: string | null;
  paidAmount: string;
  prepayment: boolean;
  prepaymentAmount: string;
};

export type CommercialFlagsPatch = {
  signed_patient?: boolean;
  signed_agency?: boolean;
  prepayment_required?: boolean;
  prepayment_amount?: string;
  prepayment_due_at?: string;
};

export type CommercialFlagKey = keyof CommercialFlagsPatch;

export type MasterFieldKey =
  | "referrerPatientId"
  | "guardian"
  | "firstName"
  | "lastName"
  | "middleName"
  | "birthDate"
  | "legalSex"
  | "email"
  | "phone"
  | "street"
  | "city"
  | "zip"
  | "insuranceType"
  | "insuranceProvider"
  | "insuranceNumber";

export type MasterValidationErrors = Partial<Record<MasterFieldKey, string>>;

export type ValidationIssue = {
  key: string;
  step: StepId;
  subtab?: OrderDocsSubtab;
  message: string;
  fieldId?: string;
};

export type ValidationContext =
  | { kind: "master" }
  | { kind: "documents"; scope?: "qualification" }
  | { kind: "order" }
  | { kind: "server"; reasons: string[] };

export type WizardDocumentPreview = {
  contentType: string;
  id: string;
  kind: "image" | "pdf";
  title: string;
  url: string;
};

export type LeadClinicalDraftSection =
  | "narrative"
  | "diagnoses"
  | "medications"
  | "allergies"
  | "caves";

export type CommercialSaveFeedback = {
  tone: "error" | "success" | "warning";
  message: string;
  followsReadiness?: boolean;
  signatureKept?: boolean;
};

export type StoredPersonFields = {
  firstName?: string | null;
  lastName?: string | null;
  middleName?: string | null;
  city?: string | null;
  phone?: string | null;
  email?: string | null;
};

export class ProspectDuplicateError extends Error {}

export const ESTIMATED_OUTLAYS_DESCRIPTION = "Voraussichtliche Auslagen";
export const ESTIMATED_OUTLAYS_REFERENCE_SUFFIX = ":estimated-outlays";
export const ignoreDocumentPreviewReady = () => undefined;
export const AUTOSAVE_DELAY_MS = 800;
export const MAX_DOCUMENT_FILE_SIZE = 25 * 1024 * 1024;
export const SERVICE_CONCERN_ID = "lead-wizard-concern";
export const SERVICE_NOTES_ID = "lead-wizard-service-notes";
export const SERVICES_INTERNAL_NOTE_ID = "lead-wizard-services-internal-note";
export const RISK_ASSESSMENT_SECTION_ID = "lead-wizard-risk-assessment";
export const GWG_SHEETS_SECTION_ID = "lead-wizard-gwg-sheets";
export const ENHANCED_CHECK_SECTION_ID = "lead-wizard-enhanced-check";
export const PREVIEW_JUMP_RISK = "risk-assessment";
export const PREVIEW_JUMP_PAYER = "payer-declaration";
export const AUTHORITY_JUMP = "#authority";
export const SERVICE_SPECIALTIES_ID = "lead-wizard-specialties";
export const MEDICAL_ANAMNESE_ID = "lead-wizard-anamnese";
export const ORDER_DATE_FROM_ID = "lead-wizard-program-date-from";
export const ORDER_DATE_TO_ID = "lead-wizard-program-date-to";
export const ORDER_SERVICE_SELECT_ID = "lead-wizard-order-service-select";
export const PREPAYMENT_AMOUNT_ID = "lead-wizard-prepayment-amount";
export const PRIVACY_CONSENT_ID = "lead-wizard-privacy-consent";
export const HEALTHCARE_CONSENT_ID = "lead-wizard-healthcare-consent";
export const CONFIDENTIALITY_RELEASE_ID = "lead-wizard-confidentiality-release";
export const SELF_DISCLOSURE_SECTION_ID = "lead-wizard-self-disclosure";
export const SELF_DISCLOSURE_UNSIGNED_REASON = "Patient form is not signed";
export const CONTRACT_DETAILS_MISSING_REASON = "Contract details of the representatives are missing";
export const PRIVACY_DOCUMENT_ID = "lead-wizard-privacy-document";
export const IDENTITY_DOCUMENT_ID = "lead-wizard-identity-document";
export const FRAMEWORK_DOCUMENT_ID = "lead-wizard-framework-document";
export const COST_THRESHOLD_ID = "lead-wizard-cost-threshold";
export const ORDER_DOCUMENT_ID = "lead-wizard-order-document";
export const ORDER_COST_ESTIMATE_DOCUMENT_ID = "lead-wizard-order-cost-estimate-document";
export const QUOTE_SECTION_ID = "lead-wizard-quote";
export const COST_ESTIMATE_DOCUMENT_ID = "lead-wizard-cost-estimate-document";
export const COST_ESTIMATE_WORK_TYPES_ID = "lead-wizard-cost-estimate-work-types";
export const COST_ESTIMATE_WORK_TYPES_REASON = "Medical work types are not selected";
export const COST_ESTIMATE_OUTDATED_REASON = "Preliminary cost calculation document is missing";
export const COST_ESTIMATE_WORK_TYPES_STEP = { ru: "Заказ и документы", de: "Auftrag & Dokumente" };
export const DELETE_REASON_MIN_CHARS = 5;
export const WIZARD_DOCUMENT_SECTION_CLASS = "min-w-0 space-y-2 rounded-xl border border-border bg-card p-3";

export const DISCOVERY_SOURCE_OPTIONS = [
  { value: "customer_referral", ru: "Рекомендация клиента", de: "Empfehlung eines Kunden" },
  { value: "online", ru: "Онлайн", de: "Online" },
  { value: "employee_referral", ru: "Рекомендация сотрудника", de: "Empfehlung eines Mitarbeiters" },
  { value: "medical_referral", ru: "Рекомендация врача или клиники", de: "Empfehlung eines Arztes oder einer Klinik" },
  { value: "partner_referral", ru: "Партнёр или агентство", de: "Partner oder Agentur" },
  { value: "insurance_referral", ru: "Страховая компания", de: "Versicherung" },
  { value: "social_media", ru: "Социальные сети", de: "Soziale Medien" },
  { value: "advertising", ru: "Реклама", de: "Werbung" },
  { value: "event", ru: "Мероприятие", de: "Veranstaltung" },
  { value: "other", ru: "Другое", de: "Sonstiges" },
] as const;

export const MASTER_FIELD_ORDER: MasterFieldKey[] = [
  "referrerPatientId",
  "guardian",
  "firstName",
  "lastName",
  "middleName",
  "birthDate",
  "legalSex",
  "email",
  "phone",
  "street",
  "zip",
  "city",
  "insuranceType",
  "insuranceProvider",
  "insuranceNumber",
];

export const ADDRESS_COUNTRY_FIELD_ID = "lead-wizard-country";

export const MASTER_FIELD_IDS: Record<MasterFieldKey, string> = {
  referrerPatientId: "lead-wizard-referrer-patient",
  guardian: "lead-wizard-guardian",
  firstName: "lead-wizard-first-name",
  lastName: "lead-wizard-last-name",
  middleName: "lead-wizard-middle-name",
  birthDate: "lead-wizard-birth-date",
  legalSex: "lead-wizard-legal-sex",
  email: "lead-wizard-email",
  phone: "lead-wizard-phone",
  street: "lead-wizard-street",
  city: "lead-wizard-city",
  zip: "lead-wizard-zip",
  insuranceType: "lead-wizard-insurance-type",
  insuranceProvider: "lead-wizard-insurance-provider",
  insuranceNumber: "lead-wizard-insurance-number",
};

export const SERVER_MASTER_FIELDS: Record<string, MasterFieldKey> = {
  first_name: "firstName",
  last_name: "lastName",
  date_of_birth: "birthDate",
  legal_sex: "legalSex",
  email: "email",
  phone: "phone",
};

export const STEP1_CONTROL_IDS = {
  discoverySource: "lead-wizard-discovery-source",
  discoverySourceOther: "lead-wizard-discovery-source-other",
  middleName: "lead-wizard-middle-name",
  suffix: "lead-wizard-name-suffix",
  whatsapp: "lead-wizard-whatsapp",
  language: "lead-wizard-language",
  region: "lead-wizard-region",
  citizenships: "lead-wizard-citizenships",
  hasInsurance: "lead-wizard-has-insurance",
  insuranceCoversGermany: "lead-wizard-insurance-covers-germany",
} as const;

export const STEP1_PORTAL_ERROR_IDS: Record<string, string> = {
  firstName: `${MASTER_FIELD_IDS.firstName}-error`,
  lastName: `${MASTER_FIELD_IDS.lastName}-error`,
  birthDate: `${MASTER_FIELD_IDS.birthDate}-error`,
  legalSex: `${MASTER_FIELD_IDS.legalSex}-error`,
  phone: `${MASTER_FIELD_IDS.phone}-error`,
  street: `${MASTER_FIELD_IDS.street}-error`,
  city: `${MASTER_FIELD_IDS.city}-error`,
  zip: `${MASTER_FIELD_IDS.zip}-error`,
};

export const STEPS = WIZARD_STEPS;

export const CLIENT_FORM_PAYLOAD_KEYS = [
  "has_insurance",
  "insurance_covers_germany",
  "insurance_type",
  "insurance_provider",
  "insurance_number",
  "phone",
  "middle_name",
] as const;

export const LEAD_CLINICAL_DRAFT_SECTIONS: readonly LeadClinicalDraftSection[] = [
  "narrative",
  "diagnoses",
  "medications",
  "allergies",
  "caves",
];

export const COMMERCIAL_DOCUMENT_TEMPLATE_IDS: ReadonlySet<string> = new Set<CommercialDocumentKind>([
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "cost_estimate",
]);

export const SIGNATURE_ROW_REASONS: Readonly<Record<string, string>> = {
  "Framework contract is not signed": FRAMEWORK_DOCUMENT_ID,
  "Customer order signature is missing": ORDER_DOCUMENT_ID,
  "Agency order signature is missing": ORDER_DOCUMENT_ID,
};

export const QUALIFICATION_DOCUMENT_ISSUE_KEYS: ReadonlySet<string> = new Set([
  "risk-assessment",
  "privacy-consent",
  "healthcare-consent",
  "privacy-document",
]);

export const EARLIEST_BIRTH_DATE = "1900-01-01";

export function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

export function inputString(value: unknown, fallback = "") {
  return typeof value === "string" || typeof value === "number"
    ? String(value)
    : fallback;
}

export function inputStringArray(value: unknown) {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string" && item.trim().length > 0)
    : [];
}

export function recordFromUnknown(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : {};
}

export function firstString(record: Record<string, unknown>, ...keys: string[]) {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "string" && value.trim()) return value;
  }
  return "";
}

export function nullableString(record: Record<string, unknown>, ...keys: string[]) {
  return firstString(record, ...keys).trim() || null;
}

export function firstBoolean(record: Record<string, unknown>, ...keys: string[]) {
  return keys.some((key) => record[key] === true);
}
