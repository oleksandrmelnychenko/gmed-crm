import {
  useEffect,
  useMemo,
  useRef,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";

import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import { useEmailDomainStatus } from "@/lib/email-domain-check";
import type { Lang } from "@/lib/i18n";
import { toCents } from "@/lib/money";
import type { ContractItem, QuoteItem } from "@/pages/contracts/model/types";
import type { DocumentItem } from "@/pages/documents/model/types";
import { documentMatchesOrderTerms } from "@/pages/orders/model/client-signature";
import { isContractUsable } from "@/pages/orders/model/order-intake";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import { money } from "@/pages/orders/model/order-service-presentation";
import type { Leistung, OrderSummary } from "@/pages/orders/model/types";
import type { PatientDetail } from "@/pages/patients/model/list-model";

import { PAYER_PACKAGE_TEMPLATE_IDS } from "../../data/lead-payer-package-api";
import type { LeadRepresentation } from "../../data/lead-portal-intake-api";
import {
  enhancedCheckRequired,
  enhancedCheckRiskTier,
  isBlacklistCountry,
} from "../../model/enhanced-check";
import {
  currentEstimateDocument,
  estimateConfirmationStep,
} from "../../model/estimate-confirmation";
import { adultActingPersons, gwgSheetPlan } from "../../model/gwg-identification";
import { cabinetConsentsOf } from "../../model/lead-cabinet-consents";
import { representativeName } from "../../model/lead-gwg-statements";
import { payerSamePerson } from "../../model/lead-identification";
import {
  identityDocumentDraft,
  identityDocumentFieldErrors,
  identityDocumentStatus,
  identityDocumentStatusText,
} from "../../model/lead-identity-document-data";
import {
  PORTAL_FIELD_BY_DRAFT_KEY,
  patientDataPending,
  relaxMasterErrors,
  withPatientDataPending,
} from "../../model/lead-portal-intake";
import {
  calculateServiceLineEstimate,
  commercialReadinessFeedback,
  mergeCommercialQuoteReadiness,
  orderLinesDifferFromOrder,
  orderValidationIssues,
  quoteMatchesCurrentServices,
  serviceStepHasContent,
} from "../../model/lead-wizard-commercial-helpers";
import {
  amlEnhancedCheckHints,
  amlEnhancedCheckRequiredText,
  amlRiskForCountries,
  documentsValidationIssues,
  estimateDocumentOutdatedText,
  masterValidationIssues,
  qualificationDocumentIssues,
  readinessReasonFieldId,
  readinessReasonJumpStep,
  readinessReasonJumpSubtab,
  readinessReasonText,
  untouchedPrefillSignature,
  validateMasterDraft,
  wizardDocumentKind,
} from "../../model/lead-wizard-helpers";
import {
  computeLeadNextAction,
  computeWizardStepStatuses,
} from "../../model/lead-wizard-next-action";
import { readinessReasonOrderSubtab } from "../../model/lead-wizard-steps";
import {
  ORDER_DATE_FROM_ID,
  STEPS,
  type AutosaveSnapshot,
  type CommercialDocumentKind,
  type CommercialSaveFeedback,
  type Draft,
  type StepId,
  type StoredPersonFields,
  type Tx,
  type ValidationContext,
  type ValidationIssue,
  type WizardDocumentKind,
} from "../../model/lead-wizard-types";
import {
  isMinor,
  prepaymentDueAtPatch,
  validCostThresholdInput,
  validMoneyInput,
} from "../../model/lead-wizard.model";
import {
  LEAD_WIZARD_SERVICE_OPTIONS,
  leadConversionRunnable,
  leadIntakeTypeFromLead,
  leadOpenBlockingReasons,
} from "../../model/leads-model";
import { medicalStepHasContent } from "../../model/medical-step-content";
import { orderPeriodWarnings } from "../../model/order-period-warnings";
import { pepPersons } from "../../model/pep-review";
import type { useLeadEnhancedCheck } from "../../model/use-lead-enhanced-check";
import type { useLeadIdentificationStatus } from "../../model/use-lead-identification-status";
import type { useLeadPayerDeclaration } from "../../model/use-lead-payer-declaration";
import type { useLeadPayerLink } from "../../model/use-lead-payer-link";
import type { useLeadRiskAssessment } from "../../model/use-lead-risk-assessment";
import type { useLeadStep1Portal } from "../../model/use-lead-step1-portal";
import type { useRepeatPatientReview } from "../../model/use-repeat-patient-review";
import type { useRiskCountryLists } from "../../model/use-risk-country-lists";
import { orderClientSignatureState } from "../../model/wizard-document-signing";
import { wizardDocumentIsArchived } from "../lead-wizard-document-metadata";
import type { WizardHeaderBadge } from "./lead-wizard-shell";

const PATIENT_EVIDENCE_KINDS = new Set<string>([
  "identity",
  "confidentiality_release",
  "privacy_information",
  "privacy_consents",
]);

const COMMERCIAL_TEMPLATE_IDS = new Set<string>([
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "cost_estimate",
  "cost_coverage_declaration",
]);

const PAYER_PACKAGE_TEMPLATE_ID_SET = new Set<string>(
  PAYER_PACKAGE_TEMPLATE_IDS,
);

const QUOTE_PREPAYMENT_BLOCKING_REASONS = new Set<string>([
  "Quote is not accepted",
  "Required prepayment is not complete",
]);

const ORDER_AND_ESTIMATE_TEMPLATES = new Set<string>([
  "single_order",
  "order_cost_estimate",
]);

export interface UseWizardDerivedStateParams {
  leadId: string | null;
  createMode: boolean;
  lead: LeadDetail | null;
  draft: Draft | null;
  step: StepId;
  existingPatient: PatientDetail | null;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  repeatPatientNumber: string | null;
  documents: DocumentItem[];
  contracts: ContractItem[];
  orders: OrderSummary[];
  quotes: QuoteItem[];
  lines: ServiceLine[];
  orderServiceLines: ServiceLine[];
  persistedOrderLeistungen: Leistung[] | undefined;
  paidAmount: string;
  prepayment: boolean;
  prepaymentAmount: string;
  prepaymentDeadline: string;
  signedPatient: boolean;
  patientReview: ReturnType<typeof useRepeatPatientReview>;
  payer: ReturnType<typeof useLeadPayerDeclaration>;
  payerLink: ReturnType<typeof useLeadPayerLink>;
  payerCountries: readonly string[];
  representativeAmlCountries: readonly string[];
  enhancedCheck: ReturnType<typeof useLeadEnhancedCheck>["check"];
  riskCountryLists: ReturnType<typeof useRiskCountryLists>;
  step1Portal: ReturnType<typeof useLeadStep1Portal>;
  portalRepresentation: LeadRepresentation | null;
  identification: ReturnType<typeof useLeadIdentificationStatus>;
  risk: ReturnType<typeof useLeadRiskAssessment>;
  patientUploadDocuments: DocumentItem[];
  validationContext: ValidationContext | null;
  orderValidationAttempted: boolean;
  commercialSaveFeedback: CommercialSaveFeedback | null;
  initialServiceOptions: string[];
  lastSavedAutosaveSignatureRef: MutableRefObject<string>;
  lang: Lang;
  tx: Tx;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setCommercialSaveFeedback: Dispatch<
    SetStateAction<CommercialSaveFeedback | null>
  >;
  setCommercialQuoteError: Dispatch<SetStateAction<string>>;
  setConversionConfirmed: Dispatch<SetStateAction<boolean>>;
}

export function useWizardDerivedState({
  leadId,
  createMode,
  lead,
  draft,
  step,
  existingPatient,
  leadConverted,
  isRepeatIntake,
  repeatPatientNumber,
  documents,
  contracts,
  orders,
  quotes,
  lines,
  orderServiceLines,
  persistedOrderLeistungen,
  paidAmount,
  prepayment,
  prepaymentAmount,
  prepaymentDeadline,
  signedPatient,
  patientReview,
  payer,
  payerLink,
  payerCountries,
  representativeAmlCountries,
  enhancedCheck,
  riskCountryLists,
  step1Portal,
  portalRepresentation,
  identification,
  risk,
  patientUploadDocuments,
  validationContext,
  orderValidationAttempted,
  commercialSaveFeedback,
  initialServiceOptions,
  lastSavedAutosaveSignatureRef,
  tx,
  lang,
  setDraft,
  setCommercialSaveFeedback,
  setCommercialQuoteError,
  setConversionConfirmed,
}: UseWizardDerivedStateParams) {
  const costThresholdError =
    draft && !validCostThresholdInput(draft.costThreshold)
      ? tx(
          "Укажите сумму в евро не меньше 0, например 500 или 1.500,00 — без букв и знака минус",
          "Geben Sie einen Betrag in Euro ab 0 an, z. B. 500 oder 1.500,00 — ohne Buchstaben und Minuszeichen",
        )
      : undefined;

  const order = orders[0] ?? null;
  const contract = draft?.frameworkContractId
    ? ([...contracts, ...patientReview.contracts].find(
        (item) => item.id === draft.frameworkContractId,
      ) ?? null)
    : (contracts.find(
        (item) => item.status !== "terminated" && item.status !== "expired",
      ) ?? null);
  const attachedPatientId = existingPatient?.id ?? lead?.prospect_patient_id;
  const inheritedContract = Boolean(
    contract?.patient_id && contract.patient_id === attachedPatientId,
  );
  const periodWarnings = draft
    ? orderPeriodWarnings(draft.programDateFrom, draft.programDateTo)
    : [];

  const autoContractRef = useRef(false);
  useEffect(() => {
    if (
      !isRepeatIntake ||
      !draft ||
      draft.frameworkContractId ||
      autoContractRef.current
    ) {
      return;
    }
    if (contracts.length > 0 || patientReview.contracts.length === 0) return;
    const preferred = patientReview.contracts
      .filter(isContractUsable)
      .sort((left, right) =>
        (right.signed_at ?? right.created_at).localeCompare(
          left.signed_at ?? left.created_at,
        ),
      )[0];
    if (!preferred) return;
    autoContractRef.current = true;
    if (createMode && !leadId) {
      const baseline = untouchedPrefillSignature(
        { draft, lines, paidAmount, prepayment, prepaymentAmount, step },
        lastSavedAutosaveSignatureRef.current,
        (current) => ({ ...current, frameworkContractId: preferred.id }),
      );
      if (baseline !== null) lastSavedAutosaveSignatureRef.current = baseline;
    }
    setDraft((current) =>
      current ? { ...current, frameworkContractId: preferred.id } : current,
    );
  }, [
    contracts.length,
    createMode,
    draft,
    isRepeatIntake,
    lastSavedAutosaveSignatureRef,
    leadId,
    lines,
    paidAmount,
    patientReview.contracts,
    prepayment,
    prepaymentAmount,
    setDraft,
    step,
  ]);

  const currentPatientEvidence = useMemo(
    () =>
      patientReview.documents.filter(
        (item) =>
          item.is_latest_version &&
          item.status === "active" &&
          !item.file_deleted_at &&
          PATIENT_EVIDENCE_KINDS.has(wizardDocumentKind(item) ?? ""),
      ),
    [patientReview.documents],
  );
  const estimate = useMemo(() => calculateServiceLineEstimate(lines), [lines]);
  const orderServicesEstimate = useMemo(
    () => calculateServiceLineEstimate(orderServiceLines),
    [orderServiceLines],
  );
  const orderQuotes = useMemo(
    () =>
      quotes.filter(
        (item) =>
          (!order || item.order_id === order.id) &&
          item.status !== "superseded",
      ),
    [order, quotes],
  );
  const quote = orderQuotes[0] ?? null;

  const draftCountry = draft?.country;
  const draftCitizenships = draft?.citizenships;
  const amlRisk = useMemo(
    () =>
      draftCitizenships !== undefined
        ? amlRiskForCountries(
            riskCountryLists,
            draftCountry ?? "",
            ...draftCitizenships,
            ...payerCountries,
            ...representativeAmlCountries,
          )
        : null,
    [
      riskCountryLists,
      draftCountry,
      draftCitizenships,
      payerCountries,
      representativeAmlCountries,
    ],
  );
  const step1FilledDraftKeys = useMemo(() => {
    if (!draft) return [];
    const values = draft as unknown as Record<string, unknown>;
    return Object.keys(PORTAL_FIELD_BY_DRAFT_KEY).filter((key) => {
      const value = values[key];
      if (Array.isArray(value)) return value.length > 0;
      if (typeof value === "string") return value.trim() !== "";
      return value !== null && value !== undefined;
    });
  }, [draft]);
  const amlPepTriggered = Boolean(
    draft?.amlEnhancedDueDiligence.pepContractPartner ||
      draft?.amlEnhancedDueDiligence.pepBeneficialOwner ||
      Object.values(draft?.amlEnhancedDueDiligence.pepReviews ?? {}).some(
        (review) => review.isPep,
      ),
  );
  const amlBlacklistCountries = useMemo(
    () =>
      amlRisk?.countries.filter((code) =>
        isBlacklistCountry(code, riskCountryLists),
      ) ?? [],
    [amlRisk, riskCountryLists],
  );
  const amlRequired = enhancedCheckRequired(
    enhancedCheck,
    amlBlacklistCountries,
  );
  const amlRequiredText = amlEnhancedCheckRequiredText(
    enhancedCheck,
    amlBlacklistCountries,
    tx,
    lang,
  );
  const amlHints = amlEnhancedCheckHints({
    check: enhancedCheck,
    required: amlRequired,
    highRiskCountries:
      amlRisk?.countries.filter(
        (code) => !isBlacklistCountry(code, riskCountryLists),
      ) ?? [],
    pep: amlPepTriggered,
    tx,
    lang,
  });
  const amlDocumentRiskTier = enhancedCheckRiskTier({
    check: enhancedCheck,
    blacklistHit: amlBlacklistCountries.length > 0,
    highRiskHint: Boolean(amlRisk),
    pep: amlPepTriggered,
  });
  const amlTriggeredCountries = useMemo(
    () => [
      ...new Set([
        ...(amlRisk?.countries ?? []),
        ...(enhancedCheck?.countries ?? []),
      ]),
    ],
    [amlRisk, enhancedCheck],
  );
  const amlCountryFieldsRequired =
    amlDocumentRiskTier === "blacklist" ||
    amlDocumentRiskTier === "high_risk" ||
    amlTriggeredCountries.length > 0;

  const wizardDocuments = useMemo(() => {
    const grouped: Record<WizardDocumentKind, DocumentItem[]> = {
      identity: [],
      confidentiality_release: [],
      privacy_information: [],
      privacy_consents: [],
      enhanced_due_diligence: [],
      gwg_identification: [],
      lead_self_disclosure: [],
    };
    const seenDocumentIds = new Set<string>();
    [...currentPatientEvidence, ...documents].forEach((item) => {
      if (item.file_deleted_at || item.has_stored_file === false) return;
      if (seenDocumentIds.has(item.id)) return;
      const kind = wizardDocumentKind(item);
      if (kind) {
        seenDocumentIds.add(item.id);
        grouped[kind].push(item);
      }
    });
    return grouped;
  }, [documents, currentPatientEvidence]);

  const commercialDocuments = useMemo(() => {
    const grouped: Record<CommercialDocumentKind, DocumentItem[]> = {
      framework_contract: [],
      single_order: [],
      order_cost_estimate: [],
      cost_estimate: [],
    };
    documents.forEach((item) => {
      if (item.file_deleted_at || item.has_stored_file === false) return;
      const templateId = item.generated_template_id as CommercialDocumentKind | null;
      if (templateId && templateId in grouped) grouped[templateId].push(item);
    });
    return grouped;
  }, [documents]);

  const estimateDocumentOutdated = commercialDocuments.order_cost_estimate.some(
    (item) =>
      item.is_latest_version &&
      !wizardDocumentIsArchived(item) &&
      item.terms_current === false,
  );
  const medicalDocuments = useMemo(
    () =>
      documents.filter(
        (item) =>
          !item.file_deleted_at &&
          item.has_stored_file !== false &&
          item.is_medical &&
          !item.generated_template_id &&
          !wizardDocumentKind(item),
      ),
    [documents],
  );
  const hasMedicalRecords =
    lead?.has_medical_records === "yes" || medicalDocuments.length > 0;
  const representativeDocumentIds = useMemo(
    () =>
      new Set(
        (step1Portal.intake?.representation?.representatives ?? []).flatMap(
          (person) =>
            [...person.identity_documents, ...person.authority_documents].map(
              (item) => item.id,
            ),
        ),
      ),
    [step1Portal.intake],
  );
  const supplementaryDocuments = useMemo(
    () =>
      documents.filter(
        (item) =>
          !item.file_deleted_at &&
          item.has_stored_file !== false &&
          !representativeDocumentIds.has(item.id) &&
          !wizardDocumentKind(item) &&
          !(item.is_medical && !item.generated_template_id) &&
          !COMMERCIAL_TEMPLATE_IDS.has(item.generated_template_id ?? "") &&
          !PAYER_PACKAGE_TEMPLATE_ID_SET.has(item.generated_template_id ?? ""),
      ),
    [documents, representativeDocumentIds],
  );
  const costAssumptionDocuments = useMemo(
    () =>
      documents.filter(
        (item) =>
          !item.file_deleted_at &&
          item.has_stored_file !== false &&
          item.generated_template_id === "cost_coverage_declaration",
      ),
    [documents],
  );

  const intakeType = lead ? leadIntakeTypeFromLead(lead) : null;
  const isQuestionnaireLead = intakeType === "questionnaire";
  const isExternalIntakeLead =
    intakeType === "questionnaire" || intakeType === "form";
  const readinessChecks = useMemo(
    () =>
      new Map(
        (lead?.readiness.checks ?? []).map((item) => [item.key, item.passed]),
      ),
    [lead?.readiness.checks],
  );
  const quoteIsCurrent = useMemo(
    () => Boolean(quote && quoteMatchesCurrentServices(quote, lines, estimate.gross)),
    [estimate.gross, lines, quote],
  );
  const acceptedQuote =
    quote?.status === "accepted" && quoteIsCurrent ? quote : null;
  const estimateDocument = currentEstimateDocument(
    commercialDocuments.order_cost_estimate.filter(
      (item) => item.is_latest_version && !wizardDocumentIsArchived(item),
    ),
  );
  const estimateStep = estimateConfirmationStep(
    Boolean(acceptedQuote),
    estimateDocument,
  );
  const quoteTotal = quote ? money(quote.total_gross) : 0;
  const persistedPrepayment = quote ? money(quote.paid_amount) : 0;
  const enteredPrepayment = money(paidAmount);
  const requiredPrepayment = prepayment
    ? money(prepaymentAmount) || quoteTotal
    : 0;
  const requiredPrepaymentValid =
    !prepayment ||
    (validMoneyInput(prepaymentAmount) &&
      requiredPrepayment > 0 &&
      toCents(requiredPrepayment) <= toCents(quoteTotal));
  const prepaymentRemaining = Math.max(
    requiredPrepayment - enteredPrepayment,
    0,
  );
  const serverQuoteAccepted = readinessChecks.get("quote_accepted");
  const clientQuoteAndPrepaymentReady =
    Boolean(acceptedQuote) || serverQuoteAccepted === true;
  const serverPrepaymentReady = readinessChecks.get("prepayment_ready");
  const quoteAndPrepaymentReady = mergeCommercialQuoteReadiness(
    clientQuoteAndPrepaymentReady,
    serverQuoteAccepted,
    serverPrepaymentReady,
  );
  const acceptedQuoteKey = acceptedQuote
    ? `${acceptedQuote.id}:${acceptedQuote.current_version_number ?? ""}`
    : null;
  const lastAcceptedQuoteKeyRef = useRef(acceptedQuoteKey);
  useEffect(() => {
    if (!acceptedQuoteKey) return;
    const previous = lastAcceptedQuoteKeyRef.current;
    lastAcceptedQuoteKeyRef.current = acceptedQuoteKey;
    if (previous === acceptedQuoteKey) return;
    setCommercialSaveFeedback((current) =>
      current?.signatureKept ? null : current,
    );
  }, [acceptedQuoteKey, setCommercialSaveFeedback]);
  useEffect(() => {
    setCommercialSaveFeedback((current) =>
      current?.signatureKept ? null : current,
    );
  }, [setCommercialSaveFeedback, step]);

  const quoteStateLabel = !quote
    ? tx("Смета ещё не рассчитана", "Kostenvoranschlag noch nicht berechnet")
    : !quoteIsCurrent
      ? tx(
          "Услуги изменены — пересчитайте смету",
          "Leistungen geändert — Kostenvoranschlag neu berechnen",
        )
      : estimateDocumentOutdated
        ? estimateDocumentOutdatedText(tx)
        : quote.status !== "accepted"
          ? tx(
              "Смета ожидает подписи клиента",
              "Kostenvoranschlag wartet auf die Unterschrift des Kunden",
            )
          : serverQuoteAccepted === false
            ? tx(
                "Смета не соответствует текущему заказу — пересчитайте",
                "Kostenvoranschlag stimmt nicht mit dem aktuellen Auftrag überein — neu berechnen",
              )
            : prepayment &&
                (!requiredPrepaymentValid ||
                  toCents(persistedPrepayment) < toCents(requiredPrepayment) ||
                  serverPrepaymentReady === false)
              ? tx(
                  "Смета подтверждена, ожидается предоплата",
                  "Kostenvoranschlag angenommen, Vorauszahlung ausstehend",
                )
              : tx(
                  "Смета и предоплата актуальны",
                  "Kostenvoranschlag und Vorauszahlung sind aktuell",
                );

  const commercialQuoteSettled =
    quoteAndPrepaymentReady && !estimateDocumentOutdated;
  useEffect(() => {
    if (commercialQuoteSettled) setCommercialQuoteError("");
  }, [commercialQuoteSettled, setCommercialQuoteError]);

  const masterEmailNoMail =
    useEmailDomainStatus(draft?.email ?? "") === "no_mail";
  const cabinetConsents = useMemo(
    () => cabinetConsentsOf(lead?.readiness),
    [lead?.readiness],
  );
  const storedPerson = useMemo<StoredPersonFields>(
    () => ({
      firstName: lead?.first_name,
      lastName: lead?.last_name,
      middleName: lead?.middle_name,
      city: lead?.city,
      phone: lead?.phone,
      email: lead?.email,
    }),
    [
      lead?.first_name,
      lead?.last_name,
      lead?.middle_name,
      lead?.city,
      lead?.phone,
      lead?.email,
    ],
  );
  const strictMasterErrors = useMemo(
    () =>
      validateMasterDraft(
        draft,
        tx,
        isRepeatIntake,
        masterEmailNoMail,
        cabinetConsents.healthcare,
        storedPerson,
      ),
    [
      draft,
      isRepeatIntake,
      masterEmailNoMail,
      tx,
      cabinetConsents.healthcare,
      storedPerson,
    ],
  );
  const masterErrors = useMemo(
    () =>
      relaxMasterErrors(strictMasterErrors, step1Portal.mode, (key) => {
        const value = draft?.[key as keyof Draft];
        return typeof value === "string" ? value.trim() !== "" : Boolean(value);
      }),
    [draft, step1Portal.mode, strictMasterErrors],
  );
  const waitingForPatientData = patientDataPending(step1Portal.mode, draft);
  const masterOpenIssues = useMemo(
    () =>
      leadId
        ? masterValidationIssues(
            withPatientDataPending(
              masterErrors,
              strictMasterErrors,
              waitingForPatientData,
            ),
            tx,
          )
        : [],
    [leadId, masterErrors, strictMasterErrors, tx, waitingForPatientData],
  );
  const orderIssues = useMemo(() => orderValidationIssues(draft, tx), [draft, tx]);
  const todayKey = appDateKey();
  const todayDate = useMemo(
    () => new Date(`${todayKey}T12:00:00Z`),
    [todayKey],
  );
  const draftBirthDate = draft?.birthDate ?? "";
  const draftIsMinor = useMemo(
    () => Boolean(draftBirthDate && isMinor(draftBirthDate, todayDate)),
    [draftBirthDate, todayDate],
  );

  const validationIssues = useMemo<ValidationIssue[]>(() => {
    if (!validationContext) return [];
    if (validationContext.kind === "master") {
      return masterValidationIssues(masterErrors, tx);
    }
    if (validationContext.kind === "documents") {
      const issues = documentsValidationIssues(
        draft,
        wizardDocuments,
        tx,
        isRepeatIntake ? readinessChecks : undefined,
        amlRequired,
        lead?.readiness.demo_onboarding?.credited_checks,
        cabinetConsents,
        readinessChecks.get("risk_assessment_released") === false,
        readinessChecks.get("identity_document_verified") === true,
      );
      return validationContext.scope === "qualification"
        ? qualificationDocumentIssues(issues)
        : issues;
    }
    if (validationContext.kind === "order") {
      return orderIssues;
    }
    return validationContext.reasons.map((reason) => ({
      key: reason,
      step: readinessReasonJumpStep(reason),
      subtab: readinessReasonJumpSubtab(reason),
      message: readinessReasonText(
        reason,
        tx,
        draftIsMinor,
        lead?.readiness,
        commercialDocuments.order_cost_estimate.length > 0,
      ),
      fieldId: readinessReasonFieldId(reason, draft),
    }));
  }, [
    draft,
    draftIsMinor,
    masterErrors,
    orderIssues,
    tx,
    validationContext,
    wizardDocuments,
    isRepeatIntake,
    readinessChecks,
    amlRequired,
    lead?.readiness,
    cabinetConsents,
    commercialDocuments.order_cost_estimate.length,
  ]);
  const visibleOrderErrors = orderValidationAttempted ? orderIssues : [];
  const orderFieldError = (...keys: string[]) => {
    const keySet = new Set(keys);
    return visibleOrderErrors.find((issue) => keySet.has(issue.key))?.message;
  };
  const programEndError =
    orderFieldError("program-date-to", "program-date-range") ??
    orderIssues.find((issue) => issue.key === "program-date-range")?.message;
  const autosaveSnapshot = useMemo<AutosaveSnapshot | null>(
    () =>
      draft
        ? { draft, lines, paidAmount, prepayment, prepaymentAmount, step }
        : null,
    [draft, lines, paidAmount, prepayment, prepaymentAmount, step],
  );

  useEffect(() => {
    setConversionConfirmed(false);
  }, [leadId, setConversionConfirmed, step]);

  const prepaymentDeadlineUnsaved =
    Boolean(order) &&
    prepaymentDueAtPatch(
      prepayment,
      prepaymentDeadline,
      order?.prepayment_due_at,
    ) !== undefined;
  const orderLinesUnsaved =
    !leadConverted &&
    Boolean(order) &&
    orderLinesDifferFromOrder(lines, persistedOrderLeistungen);
  const privacyConsentGiven =
    Boolean(draft?.privacyConsent) || cabinetConsents.privacy;
  const healthcareConsentGiven =
    Boolean(draft?.healthcareConsent) || cabinetConsents.healthcare;
  const payerPackageRefreshKey = [
    quote?.id ?? "",
    quote?.status ?? "",
    quote?.updated_at ?? "",
    String(order?.prepayment_required ?? ""),
    order?.prepayment_amount ?? "",
    lead?.updated_at ?? "",
  ].join("|");
  const stepIndex = STEPS.findIndex((item) => item.id === step);
  const previousStep = STEPS[stepIndex - 1];
  const nextStep = STEPS[stepIndex + 1];
  const demoSignatureChecks =
    lead?.readiness.demo_onboarding?.credited_checks ?? [];
  const visibleCommercialSaveFeedback = commercialSaveFeedback?.followsReadiness
    ? commercialReadinessFeedback(lead?.readiness, tx)
    : commercialSaveFeedback;
  const openBlockingReasons = useMemo(
    () =>
      leadOpenBlockingReasons(lead?.readiness, lead?.qualification_status),
    [lead?.qualification_status, lead?.readiness],
  );
  const periodIssues = useMemo(
    () =>
      orderIssues.filter((issue) => issue.key.startsWith("program-date")),
    [orderIssues],
  );
  const masterDataComplete =
    Object.keys(masterErrors).length === 0 &&
    !(
      step1Portal.mode === "patient" &&
      Object.keys(strictMasterErrors).length > 0
    );
  const readinessRunnable = leadConversionRunnable(
    lead?.readiness,
    lead?.qualification_status,
  );
  const conversionRunnable =
    readinessRunnable && quoteAndPrepaymentReady && periodIssues.length === 0;
  const conversionReady = conversionRunnable && masterDataComplete;
  const orderDocumentPeriodIssues: ValidationIssue[] =
    periodIssues.length > 0 ||
    !draft ||
    draft.programDateFrom ||
    draft.programDateTo
      ? periodIssues
      : [
          {
            key: "program-date-from",
            step: "order_docs",
            subtab: "services",
            message: tx("Укажите период программы", "Programmzeitraum angeben"),
            fieldId: ORDER_DATE_FROM_ID,
          },
        ];
  const completionBlockerCount =
    openBlockingReasons.length +
    periodIssues.length +
    (!quoteAndPrepaymentReady &&
    !(lead?.readiness.blocking_reasons ?? []).some((reason) =>
      QUOTE_PREPAYMENT_BLOCKING_REASONS.has(reason),
    )
      ? 1
      : 0);
  const requestTabHasContent = Boolean(
    draft &&
      (medicalStepHasContent({
        ...draft,
        hasMedicalRecords,
        medicalDocumentCount: medicalDocuments.length,
      }) ||
        serviceStepHasContent(draft) ||
        draft.specialties.length > 0),
  );
  const amlSigned =
    readinessChecks.get("enhanced_due_diligence_signed") === true ||
    wizardDocuments.enhanced_due_diligence.some((item) =>
      Boolean(item.signed_at),
    ) ||
    demoSignatureChecks.includes("enhanced_due_diligence_signed");
  const riskHeld =
    readinessChecks.get("risk_assessment_released") === false ||
    risk.assessment?.status === "review_required" ||
    risk.assessment?.status === "rejected";
  const payerLinkWaiting = Boolean(
    payerLink.data?.link &&
      ["prepared", "sent", "opened", "verified"].includes(
        payerLink.data.link.status,
      ) &&
      !payerLink.data.questionnaire?.submitted_at,
  );
  const masterErrorCount = Object.keys(masterErrors).length;
  const portalSubmitted = Boolean(step1Portal.intake?.submitted_at);
  const hasSpecialties = Boolean(draft && draft.specialties.length > 0);
  const riskLevel = risk.assessment?.level ?? null;
  const riskStatus = risk.assessment?.status ?? null;
  const amlPending = amlRequired && !amlSigned;
  const periodIssueCount = periodIssues.length;
  const hasDraft = Boolean(draft);
  const wizardStatusInput = useMemo(
    () => ({
      leadId,
      leadConverted,
      isRepeatIntake,
      isMinor: draftIsMinor,
      masterErrorCount,
      waitingForPatientData,
      portalSubmitted,
      requestHasContent: requestTabHasContent,
      hasSpecialties,
      riskHeld,
      riskLevel,
      riskStatus,
      payerLinkWaiting,
      amlPending,
      orderLinesUnsaved,
      periodIssueCount,
      quoteAndPrepaymentReady,
      openBlockingReasons,
      conversionReady,
    }),
    [
      amlPending,
      conversionReady,
      draftIsMinor,
      hasSpecialties,
      isRepeatIntake,
      leadConverted,
      leadId,
      masterErrorCount,
      openBlockingReasons,
      orderLinesUnsaved,
      payerLinkWaiting,
      periodIssueCount,
      portalSubmitted,
      quoteAndPrepaymentReady,
      requestTabHasContent,
      riskHeld,
      riskLevel,
      riskStatus,
      waitingForPatientData,
    ],
  );
  const wizardStepStatuses = useMemo(
    () => computeWizardStepStatuses(wizardStatusInput, tx),
    [tx, wizardStatusInput],
  );
  const leadNextAction = useMemo(
    () => (hasDraft ? computeLeadNextAction(wizardStatusInput, tx) : null),
    [hasDraft, tx, wizardStatusInput],
  );
  const payerKind = payer.data?.declaration?.payer_kind;
  const payerType = payer.data?.declaration?.payer_type;
  const payingParent = payer.data?.status.paying_parent;
  const wizardHeaderBadges = useMemo<WizardHeaderBadge[]>(() => {
    const badges: WizardHeaderBadge[] = [];
    if (draftIsMinor) {
      badges.push({
        key: "minor",
        label: tx("Несовершеннолетний", "Minderjährig"),
        tone: "info",
      });
    }
    if (isRepeatIntake) {
      badges.push({
        key: "repeat",
        label: repeatPatientNumber
          ? `${tx("Повторное", "Erneut")} · ${repeatPatientNumber}`
          : tx("Повторное обращение", "Erneute Anfrage"),
        tone: "info",
      });
    }
    if (payerKind === "third_party" && payingParent !== true) {
      badges.push({
        key: "payer",
        label:
          payerType === "organisation"
            ? tx("Плательщик: организация", "Zahler: Organisation")
            : tx("Сторонний плательщик", "Dritter Zahler"),
        tone: "neutral",
      });
    }
    if (
      riskLevel !== null &&
      (riskLevel >= 2 ||
        riskStatus === "rejected" ||
        riskStatus === "review_required")
    ) {
      badges.push({
        key: "risk",
        label:
          riskStatus === "rejected"
            ? tx("Риск: отклонён", "Risiko: abgelehnt")
            : tx(`Риск: уровень ${riskLevel}`, `Risiko: Stufe ${riskLevel}`),
        tone:
          riskStatus === "rejected" || riskLevel >= 3 ? "error" : "warning",
      });
    }
    return badges;
  }, [
    draftIsMinor,
    isRepeatIntake,
    payerKind,
    payerType,
    payingParent,
    repeatPatientNumber,
    riskLevel,
    riskStatus,
    tx,
  ]);
  const orderServicesAttentionCount =
    periodIssues.length +
    (orderLinesUnsaved ? 1 : 0) +
    openBlockingReasons.filter(
      (reason) => readinessReasonOrderSubtab(reason) === "services",
    ).length +
    (!quoteAndPrepaymentReady &&
    !openBlockingReasons.some((reason) =>
      QUOTE_PREPAYMENT_BLOCKING_REASONS.has(reason),
    )
      ? 1
      : 0);
  const orderDocsAttentionCount = openBlockingReasons.filter(
    (reason) => readinessReasonOrderSubtab(reason) === "docs",
  ).length;
  const nonMedicalPatientUploads = useMemo(() => {
    const medicalIds = new Set(medicalDocuments.map((medical) => medical.id));
    return patientUploadDocuments.filter((item) => !medicalIds.has(item.id));
  }, [medicalDocuments, patientUploadDocuments]);

  const orderLinesUnsavedText = orderLinesUnsaved
    ? tx(
        "Позиции заказа изменены и ещё не сохранены: нажмите «Сохранить договор и заказ» и создайте новую версию документа",
        "Auftragspositionen geändert und noch nicht gespeichert: „Vertrag und Auftrag speichern“ klicken und eine neue Dokumentversion erstellen",
      )
    : null;
  const paperSignatureBlocker = (
    document: Pick<DocumentItem, "generated_template_id" | "terms_current">,
  ): string | null => {
    const template = document.generated_template_id ?? "";
    if (orderLinesUnsavedText && ORDER_AND_ESTIMATE_TEMPLATES.has(template)) {
      return orderLinesUnsavedText;
    }
    const failing = (key: string) =>
      document.terms_current === false || readinessChecks.get(key) === false;
    if (template === "single_order" && failing("order_document_outdated")) {
      return tx(
        "Документ заказа устарел — создайте новую версию и подпишите её",
        "Einzelauftrag veraltet – neue Version erstellen und unterschreiben lassen",
      );
    }
    if (
      template === "order_cost_estimate" &&
      failing("estimate_document_outdated")
    ) {
      return tx(
        "Документ сметы создан до последнего изменения сумм или предоплаты — создайте новую версию",
        "Kostenvoranschlag vor der letzten Änderung von Beträgen oder Vorauszahlung erstellt – neue Version erstellen",
      );
    }
    if (template === "framework_contract" && document.terms_current === false) {
      return tx(
        "Договор называет другого заказчика — создайте новую версию и подпишите её",
        "Der Vertrag nennt einen anderen Auftraggeber – neue Version erstellen und unterschreiben lassen",
      );
    }
    return null;
  };

  const identityConfirmBlocked = (() => {
    const intake = step1Portal.intake;
    if (
      !draft ||
      !intake ||
      intake.identification_hidden ||
      !intake.identification
    ) {
      return null;
    }
    const today = appDateKey();
    const document = identityDocumentDraft(
      intake.identification,
      draft.passportExpiry,
    );
    const status = identityDocumentStatus(document, {
      today,
      scans: null,
      errors: identityDocumentFieldErrors(document, {
        today,
        birthDate: draft.birthDate || null,
      }),
    });
    if (status.kind === "complete") return null;
    return status.kind === "incomplete"
      ? tx(
          "Сначала заполните данные документа в форме ниже",
          "Zuerst die Ausweisdaten im Formular unten ausfüllen",
        )
      : identityDocumentStatusText(status, tx);
  })();

  const amlPayerQuestionnaire = payerLink.data?.questionnaire ?? null;
  const amlPayerSent =
    amlPayerQuestionnaire &&
    amlPayerQuestionnaire.source !== "cabinet" &&
    (amlPayerQuestionnaire.submitted_at ||
      amlPayerQuestionnaire.state === "submitted")
      ? amlPayerQuestionnaire
      : null;
  const amlPayerDeclaration = payer.data?.declaration ?? null;
  const draftAmlFields = draft?.amlEnhancedDueDiligence;
  const draftFirstName = draft?.firstName ?? "";
  const draftLastName = draft?.lastName ?? "";
  const amlPepPersons = useMemo(
    () =>
      draftAmlFields
        ? pepPersons({
            fields: draftAmlFields,
            patientName: `${draftFirstName} ${draftLastName}`,
            patientAnswers: step1Portal.intake?.identification_hidden
              ? null
              : (step1Portal.intake?.identification ?? null),
            representatives: portalRepresentation?.representatives ?? [],
            thirdPartyPayer:
              amlPayerDeclaration?.payer_kind === "third_party" &&
              payingParent !== true,
            payerName:
              amlPayerSent?.answers.organisation_name?.trim() ||
              [
                amlPayerSent?.answers.first_name,
                amlPayerSent?.answers.last_name,
              ]
                .filter(Boolean)
                .join(" ") ||
              amlPayerDeclaration?.organisation_name?.trim() ||
              [amlPayerDeclaration?.first_name, amlPayerDeclaration?.last_name]
                .filter(Boolean)
                .join(" "),
            payerAnswers: amlPayerSent?.answers ?? null,
          })
        : [],
    [
      amlPayerDeclaration,
      amlPayerSent,
      draftAmlFields,
      draftFirstName,
      draftLastName,
      payingParent,
      portalRepresentation?.representatives,
      step1Portal.intake?.identification,
      step1Portal.intake?.identification_hidden,
    ],
  );

  const gwgDataContactIds = useMemo(
    () =>
      new Set(
        (portalRepresentation?.representatives ?? []).flatMap((person) =>
          person.has_data ? [person.id] : [],
        ),
      ),
    [portalRepresentation?.representatives],
  );
  const gwgSheets = useMemo(
    () =>
      gwgSheetPlan({
        minor:
          identification.status?.minor ??
          step1Portal.intake?.minor ??
          draftIsMinor,
        representatives: identification.status
          ? identification.status.representatives
          : (portalRepresentation?.representatives ?? [])
              .filter((person) => person.slot !== null)
              .map((person) => ({
                id: person.id,
                name: representativeName(person),
              })),
        actingPersons: adultActingPersons(
          portalRepresentation?.representatives,
        ).map((person) => ({
          id: person.id,
          name: representativeName(person),
        })),
        payer: amlPayerDeclaration,
        payerSamePersonName:
          payerSamePerson(identification.status)?.name ?? null,
        payerSamePersonUnknown: !identification.loaded,
      }),
    [
      amlPayerDeclaration,
      draftIsMinor,
      identification.loaded,
      identification.status,
      portalRepresentation?.representatives,
      step1Portal.intake?.minor,
    ],
  );

  const orderClientSignature = useMemo(
    () =>
      orderClientSignatureState(
        commercialDocuments.single_order.filter(
          (document) =>
            Boolean(document.signed_at) ||
            documentMatchesOrderTerms(
              document.created_at,
              order?.client_signature?.terms_changed_at,
            ),
        ),
        signedPatient,
      ),
    [
      commercialDocuments.single_order,
      order?.client_signature?.terms_changed_at,
      signedPatient,
    ],
  );
  const payerSigningDocuments = useMemo(
    () =>
      documents.filter(
        (item) =>
          !item.file_deleted_at &&
          item.has_stored_file !== false &&
          PAYER_PACKAGE_TEMPLATE_ID_SET.has(item.generated_template_id ?? ""),
      ),
    [documents],
  );
  const draftServiceNeeds = draft?.serviceNeeds;
  const serviceOptionValues = useMemo(
    () =>
      draftServiceNeeds
        ? Array.from(
            new Set([
              ...LEAD_WIZARD_SERVICE_OPTIONS,
              ...initialServiceOptions,
              ...draftServiceNeeds,
            ]),
          )
        : [],
    [draftServiceNeeds, initialServiceOptions],
  );

  return {
    costThresholdError,
    order,
    contract,
    inheritedContract,
    periodWarnings,
    currentPatientEvidence,
    estimate,
    orderServicesEstimate,
    orderQuotes,
    quote,
    amlRisk,
    step1FilledDraftKeys,
    amlPepTriggered,
    amlBlacklistCountries,
    amlRequired,
    amlRequiredText,
    amlHints,
    amlDocumentRiskTier,
    amlTriggeredCountries,
    amlCountryFieldsRequired,
    amlSigned,
    amlPepPersons,
    wizardDocuments,
    commercialDocuments,
    estimateDocumentOutdated,
    medicalDocuments,
    hasMedicalRecords,
    supplementaryDocuments,
    costAssumptionDocuments,
    payerSigningDocuments,
    nonMedicalPatientUploads,
    isQuestionnaireLead,
    isExternalIntakeLead,
    readinessChecks,
    quoteIsCurrent,
    acceptedQuote,
    estimateDocument,
    estimateStep,
    quoteTotal,
    persistedPrepayment,
    requiredPrepayment,
    requiredPrepaymentValid,
    prepaymentRemaining,
    quoteAndPrepaymentReady,
    quoteStateLabel,
    cabinetConsents,
    strictMasterErrors,
    masterErrors,
    waitingForPatientData,
    masterOpenIssues,
    orderIssues,
    validationIssues,
    orderFieldError,
    programEndError,
    autosaveSnapshot,
    draftIsMinor,
    prepaymentDeadlineUnsaved,
    orderLinesUnsaved,
    privacyConsentGiven,
    healthcareConsentGiven,
    payerPackageRefreshKey,
    stepIndex,
    previousStep,
    nextStep,
    demoSignatureChecks,
    visibleCommercialSaveFeedback,
    openBlockingReasons,
    periodIssues,
    conversionRunnable,
    conversionReady,
    orderDocumentPeriodIssues,
    completionBlockerCount,
    wizardStepStatuses,
    leadNextAction,
    wizardHeaderBadges,
    orderServicesAttentionCount,
    orderDocsAttentionCount,
    orderLinesUnsavedText,
    paperSignatureBlocker,
    identityConfirmBlocked,
    gwgDataContactIds,
    gwgSheets,
    orderClientSignature,
    serviceOptionValues,
  };
}
