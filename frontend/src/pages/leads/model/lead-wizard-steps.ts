import { PAYER_SECTION_ID, payerReadinessReasonFields, payerReadinessReasonLabels, PAYER_READINESS_REASON_CODES, type Tx } from "./lead-payer";
import { PAYER_PAPER_PATH_ID } from "./lead-payer-paper";

/**
 * The 5-step architecture of the redesigned staff Lead Wizard:
 * 1. `client`           — Person, legal representatives, portal access & identity docs, insurance
 * 2. `request`          — Concern, specialties, clinical intake, medical files & service wishes
 * 3. `payer_compliance` — Invoice recipient, payer (link/paper), payment route, risk, GwG & §15 AML
 * 4. `order_docs`       — Subtab `services` (period, work types, services, KV/prepayment) & `docs` (contract, consents, unified document pack)
 * 5. `signing_release`  — Signing tracker (Client → Payer → GMED), packages, readiness blockers & conversion
 */
export type WizardStepId =
  | "client"
  | "request"
  | "payer_compliance"
  | "order_docs"
  | "signing_release";

export type OrderDocsSubtab = "services" | "docs";

export type WizardStepDefinition = {
  id: WizardStepId;
  ru: string;
  de: string;
  repeatRu?: string;
  repeatDe?: string;
};

export const WIZARD_STEPS: readonly WizardStepDefinition[] = [
  { id: "client", ru: "Клиент", de: "Kunde" },
  { id: "request", ru: "Обращение", de: "Anliegen" },
  { id: "payer_compliance", ru: "Оплата и проверки", de: "Zahlung & Prüfung" },
  {
    id: "order_docs",
    ru: "Заказ и документы",
    de: "Auftrag & Dokumente",
    repeatRu: "Заказ и проверка",
    repeatDe: "Auftrag & Prüfung",
  },
  {
    id: "signing_release",
    ru: "Подписание и завершение",
    de: "Unterschrift & Abschluss",
  },
] as const;

/**
 * Maps any persisted `wizard_state.step` (including legacy 7-step IDs) to the
 * 5-step model so existing drafts reopen smoothly without losing position.
 */
export function normalizeWizardStep(raw: unknown): WizardStepId {
  if (typeof raw !== "string") return "client";
  switch (raw) {
    case "client":
    case "master_data":
      return "client";
    case "request":
    case "medical":
    case "service":
      return "request";
    case "payer_compliance":
    case "documents":
      return "payer_compliance";
    case "order_docs":
    case "order":
    case "commercial":
      return "order_docs";
    case "signing_release":
    case "release":
      return "signing_release";
    default:
      return "client";
  }
}

/**
 * Maps a persisted legacy or current step to the initial Step 4 subtab when
 * resuming directly on `order_docs`.
 */
export function initialOrderDocsSubtab(rawStep: unknown, rawSubtab?: unknown): OrderDocsSubtab {
  if (rawSubtab === "services" || rawSubtab === "docs") return rawSubtab;
  if (rawStep === "order") return "services";
  if (rawStep === "commercial") return "docs";
  return "services";
}

export function wizardStepLabel(id: WizardStepId, tx: Tx, repeatIntake = false): string {
  const def = WIZARD_STEPS.find((item) => item.id === id);
  if (!def) return tx("Проверка данных", "Datenprüfung");
  if (repeatIntake && def.repeatRu && def.repeatDe) return tx(def.repeatRu, def.repeatDe);
  return tx(def.ru, def.de);
}

/** Shared DOM anchor IDs used by validation jumps and readiness blockers. */
export const WIZARD_ANCHOR_IDS = {
  serviceConcern: "lead-wizard-concern",
  serviceSpecialties: "lead-wizard-specialties",
  medicalAnamnese: "lead-wizard-anamnese",
  orderDateFrom: "lead-wizard-program-date-from",
  orderDateTo: "lead-wizard-program-date-to",
  orderServiceSelect: "lead-wizard-order-service-select",
  prepaymentAmount: "lead-wizard-prepayment-amount",
  privacyConsent: "lead-wizard-privacy-consent",
  healthcareConsent: "lead-wizard-healthcare-consent",
  confidentialityRelease: "lead-wizard-confidentiality-release",
  selfDisclosureSection: "lead-wizard-self-disclosure",
  privacyDocument: "lead-wizard-privacy-document",
  identityDocument: "lead-wizard-identity-document",
  riskAssessmentSection: "lead-wizard-risk-assessment",
  gwgSheetsSection: "lead-wizard-gwg-sheets",
  enhancedCheckSection: "lead-wizard-enhanced-check",
  frameworkDocument: "lead-wizard-framework-document",
  costThreshold: "lead-wizard-cost-threshold",
  orderDocument: "lead-wizard-order-document",
  orderCostEstimateDocument: "lead-wizard-order-cost-estimate-document",
  orderSignatures: "lead-wizard-order-signatures",
  signingPackage: "lead-wizard-signing-package",
  payerSigningFlow: "lead-wizard-payer-signing-flow",
  quoteSection: "lead-wizard-quote",
  costEstimateDocument: "lead-wizard-cost-estimate-document",
  costEstimateWorkTypes: "lead-wizard-cost-estimate-work-types",
  payerSection: PAYER_SECTION_ID,
  payerPaperPath: PAYER_PAPER_PATH_ID,
  addressCountry: "lead-wizard-country",
} as const;

export const SELF_DISCLOSURE_UNSIGNED_REASON = "Patient form is not signed";
export const CONTRACT_DETAILS_MISSING_REASON = "Contract details of the representatives are missing";
export const COST_ESTIMATE_WORK_TYPES_REASON = "Medical work types are not selected";
export const COST_ESTIMATE_OUTDATED_REASON = "Preliminary cost calculation document is missing";
export const ADDRESS_COUNTRY_MISSING_REASON = "Address country is missing";
export const SANCTIONS_CONFIRMED_REASON = "Sanctions screening match is confirmed";
export const UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON = "Uncounted parent notice is not acknowledged";

const PAYER_SIGNING_REASONS: ReadonlySet<string> = new Set([
  "Cost assumption declaration is missing",
  "Cost assumption declaration names another payer",
  "Cost assumption declaration is out of date",
  "Cost assumption declaration is not signed",
]);

/**
 * Exact target step for every server readiness blocking reason (42+ strings).
 */
export function readinessReasonWizardStep(reason: string): WizardStepId {
  if (PAYER_SIGNING_REASONS.has(reason)) return "signing_release";
  if (reason in PAYER_READINESS_REASON_CODES) return "payer_compliance";

  switch (reason) {
    case "Birth date is missing":
    case "Legal sex is missing":
    case "Email or phone is required":
    case "Complete street, city and postal code":
    case "Complete city and postal code":
    case ADDRESS_COUNTRY_MISSING_REASON:
    case "Identity document is not verified":
    case CONTRACT_DETAILS_MISSING_REASON:
      return "client";

    case "Requested specialty is missing":
      return "request";

    case "Risk assessment waits for a staff decision":
    case "Enhanced due diligence document is missing":
    case "Enhanced due diligence document is not signed":
    case SANCTIONS_CONFIRMED_REASON:
    case UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON:
      return "payer_compliance";

    case "Lead must be qualified before conversion":
    case "Compliance is not signed yet":
    case "Payer GwG sheet is not signed":
    case "Privacy practices consent is missing":
    case "Healthcare consent is missing":
    case "Signed DSGVO document is missing":
    case "Signed confidentiality release is missing":
    case SELF_DISCLOSURE_UNSIGNED_REASON:
    case "Framework contract was terminated; create a new contract":
    case "Framework contract document is missing":
    case "Onboarding order is missing":
    case "Order needs at least one valid service":
    case "Order document is missing":
    case "Order cost estimate document is missing":
    case "Quote is not accepted":
    case "Required prepayment is not complete":
    case "Cost estimate document is missing":
    case COST_ESTIMATE_OUTDATED_REASON:
    case COST_ESTIMATE_WORK_TYPES_REASON:
      return "order_docs";

    case "Framework contract is not signed":
    case "Customer order signature is missing":
    case "Agency order signature is missing":
    case "Lead is already converted":
      return "signing_release";

    default:
      return "signing_release";
  }
}

/**
 * When a readiness blocker jumps into Step 4 (`order_docs`), chooses whether it
 * lives in subtab `services` (4A) or `docs` (4B).
 */
export function readinessReasonOrderSubtab(reason: string): OrderDocsSubtab | undefined {
  if (readinessReasonWizardStep(reason) !== "order_docs") return undefined;
  switch (reason) {
    case "Onboarding order is missing":
    case "Order needs at least one valid service":
    case "Quote is not accepted":
    case "Required prepayment is not complete":
    case COST_ESTIMATE_WORK_TYPES_REASON:
      return "services";
    default:
      return "docs";
  }
}

/** Maps a server readiness reason to the DOM field/section ID to focus. */
export function readinessReasonTargetFieldId(
  reason: string,
  draft: {
    street?: string;
    city?: string;
    specialties?: readonly string[];
  } | null,
  masterFieldIds: {
    birthDate: string;
    legalSex: string;
    email: string;
    street: string;
    city: string;
    zip: string;
  },
): string | undefined {
  if (PAYER_SIGNING_REASONS.has(reason)) return WIZARD_ANCHOR_IDS.payerSigningFlow;

  const payerFields = payerReadinessReasonFields();
  if (reason in payerFields) return payerFields[reason];

  if (reason === COST_ESTIMATE_WORK_TYPES_REASON) {
    return draft && (draft.specialties?.length ?? 0) === 0
      ? WIZARD_ANCHOR_IDS.serviceSpecialties
      : WIZARD_ANCHOR_IDS.costEstimateWorkTypes;
  }
  if (reason === "Complete street, city and postal code" || reason === "Complete city and postal code") {
    if (!draft?.street?.trim() && reason !== "Complete city and postal code") return masterFieldIds.street;
    if (!draft?.city?.trim()) return masterFieldIds.city;
    return masterFieldIds.zip;
  }

  const fields: Record<string, string> = {
    "Birth date is missing": masterFieldIds.birthDate,
    "Legal sex is missing": masterFieldIds.legalSex,
    "Email or phone is required": masterFieldIds.email,
    "Privacy practices consent is missing": WIZARD_ANCHOR_IDS.privacyConsent,
    "Healthcare consent is missing": WIZARD_ANCHOR_IDS.healthcareConsent,
    "Requested specialty is missing": WIZARD_ANCHOR_IDS.serviceSpecialties,
    [ADDRESS_COUNTRY_MISSING_REASON]: WIZARD_ANCHOR_IDS.addressCountry,
    "Identity document is not verified": WIZARD_ANCHOR_IDS.identityDocument,
    "Signed DSGVO document is missing": WIZARD_ANCHOR_IDS.privacyDocument,
    "Compliance is not signed yet": WIZARD_ANCHOR_IDS.privacyDocument,
    "Signed confidentiality release is missing": WIZARD_ANCHOR_IDS.confidentialityRelease,
    [SELF_DISCLOSURE_UNSIGNED_REASON]: WIZARD_ANCHOR_IDS.selfDisclosureSection,
    "Enhanced due diligence document is missing": WIZARD_ANCHOR_IDS.enhancedCheckSection,
    "Enhanced due diligence document is not signed": WIZARD_ANCHOR_IDS.enhancedCheckSection,
    "Risk assessment waits for a staff decision": WIZARD_ANCHOR_IDS.riskAssessmentSection,
    [UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON]: WIZARD_ANCHOR_IDS.riskAssessmentSection,
    [SANCTIONS_CONFIRMED_REASON]: WIZARD_ANCHOR_IDS.riskAssessmentSection,
    "Payer GwG sheet is not signed": WIZARD_ANCHOR_IDS.gwgSheetsSection,
    "Framework contract is not signed": WIZARD_ANCHOR_IDS.signingPackage,
    "Framework contract was terminated; create a new contract": WIZARD_ANCHOR_IDS.frameworkDocument,
    "Framework contract document is missing": WIZARD_ANCHOR_IDS.frameworkDocument,
    "Onboarding order is missing": WIZARD_ANCHOR_IDS.orderServiceSelect,
    "Order needs at least one valid service": WIZARD_ANCHOR_IDS.orderServiceSelect,
    "Order document is missing": WIZARD_ANCHOR_IDS.orderDocument,
    "Order cost estimate document is missing": WIZARD_ANCHOR_IDS.orderCostEstimateDocument,
    "Customer order signature is missing": WIZARD_ANCHOR_IDS.orderSignatures,
    "Agency order signature is missing": WIZARD_ANCHOR_IDS.orderSignatures,
    "Quote is not accepted": WIZARD_ANCHOR_IDS.quoteSection,
    "Required prepayment is not complete": WIZARD_ANCHOR_IDS.quoteSection,
    "Cost estimate document is missing": WIZARD_ANCHOR_IDS.costEstimateDocument,
    [COST_ESTIMATE_OUTDATED_REASON]: WIZARD_ANCHOR_IDS.costEstimateDocument,
    [CONTRACT_DETAILS_MISSING_REASON]: WIZARD_ANCHOR_IDS.identityDocument,
  };
  return fields[reason];
}

/** Convenience helper used by commercial readiness feedback. */
export function isOrderOrSigningReason(reason: string): boolean {
  const target = readinessReasonWizardStep(reason);
  return target === "order_docs" || target === "signing_release";
}

export { payerReadinessReasonLabels };
