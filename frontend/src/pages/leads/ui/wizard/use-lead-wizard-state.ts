import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";

const RESOLVED_PROMISE: Promise<void> = Promise.resolve();
const EMPTY_ATTACHMENT_REFUSALS: LeadAttachmentImportRefusal[] = [];

import {
  CONFIRMED_DISMISS_REASON,
  auxiliaryOverlayEscapedRecently,
} from "@/components/ui/dismissal-guard";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useCan } from "@/lib/permissions";
import type { LeadDetailRecord } from "../../model/types";
import type { ContractItem, QuoteItem } from "@/pages/contracts/model/types";
import { revokeDocumentPreviewObjectUrl } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import type { Leistung, OrderSummary } from "@/pages/orders/model/types";

import { daysUntilRetentionDeadline } from "../../appearance/status-appearance";
import type {
  LeadCustody,
  LeadRepresentative,
} from "../../data/lead-portal-intake-api";
import type { RepresentativeDetails } from "../../data/lead-representation-api";
import type {
  IdentityDocumentDataInput,
  RepresentativeUploadKind,
} from "../../data/lead-risk-api";
import {
  fetchLeadDetail,
  updateLeadStatus,
  type LeadAttachmentImportRefusal,
} from "../../data/leads-api";
import { refusedLeadAttachments } from "../../model/lead-attachment-import";
import type { LeadFailureReasonDraft } from "../../model/lead-failure-reasons";
import { payerAmlCountries } from "../../model/lead-payer";
import { createPayerAutosaveRegistry } from "../../model/lead-payer-autosave";
import { canIssueLeadPortalPassword } from "../../model/lead-portal-access";
import { EMPTY_REPRESENTATIVE_DETAILS } from "../../model/lead-representative-details";
import { sourcePepHintActive } from "../../model/lead-source-person";
import type { TrustedContactPayload } from "../../model/lead-trusted-contacts";
import { useLeadWizardAmlActions } from "../../model/lead-wizard-aml-actions";
import { useLeadWizardCommercialActions } from "../../model/lead-wizard-commercial-actions";
import { useLeadWizardDocumentActions } from "../../model/lead-wizard-document-actions";
import {
  autosaveSnapshotSignature,
  blankDraft,
  draftFromExistingPatient,
  errorText,
  isConvertedLead,
  readinessReasonFieldId,
  readinessReasonJumpStep,
  readinessReasonJumpSubtab,
  readinessReasonText,
} from "../../model/lead-wizard-helpers";
import type { OrderDocsSubtab } from "../../model/lead-wizard-steps";
import { useLeadWizardTrustedContactActions } from "../../model/lead-wizard-trusted-contacts-actions";
import {
  type AutosaveStatus,
  type CaseListItem,
  type CommercialDocumentKind,
  type CommercialFlagKey,
  type CommercialSaveFeedback,
  type Draft,
  type GuardianCandidatePrefill,
  type LeadWizardProps,
  type MasterFieldKey,
  type StepId,
  type TrustedContactDraft,
  type Tx,
  type ValidationContext,
  type WizardDocumentPreview,
} from "../../model/lead-wizard-types";
import {
  isRepeatIntakeLead,
  repeatIntakePatientId,
  repeatIntakePatientNumber,
} from "../../model/lead-wizard.model";
import {
  isLeadConvertedError,
  leadErrorBlockingReasons,
  useLeadLabels,
} from "../../model/leads-model";
import {
  createNewestLoadGuard,
  type NewestLoadGuard,
} from "../../model/newest-load-guard";
import type { ParentBillingRole } from "../../model/parent-billing-role";
import { useLeadEnhancedCheck } from "../../model/use-lead-enhanced-check";
import { useLeadPayerDeclaration } from "../../model/use-lead-payer-declaration";
import { useLeadPayerLink } from "../../model/use-lead-payer-link";
import { usePreviousRequests } from "../../model/use-previous-requests";
import { useRepeatPatientReview } from "../../model/use-repeat-patient-review";
import { useRiskCountryLists } from "../../model/use-risk-country-lists";
import type { StaffTrustedPersonTarget } from "../lead-staff-trusted-person-dialog";
import type { WizardDocumentRowErrorState } from "../wizard-document-row-error";
import { useWizardAutosave } from "./use-wizard-autosave";
import { useWizardClinical } from "./use-wizard-clinical";
import { useWizardDerivedState } from "./use-wizard-derived-state";
import { useWizardLoaders } from "./use-wizard-loaders";
import { useWizardLookups } from "./use-wizard-lookups";
import { useWizardNavigation } from "./use-wizard-navigation";
import { useWizardPortalSync } from "./use-wizard-portal-sync";
import { useWizardStepPill } from "./use-wizard-step-pill";
import { useWizardFocusHelpers } from "./wizard-focus-helpers";
import type {
  WizardPayerDeclarationProps,
  WizardPayerSignatureFlowProps,
} from "./wizard-payer-sections";
import { renderRepresentativeFileRows } from "./wizard-representative-files";

export function useLeadWizardState({
  leadId: requestedLeadId,
  open,
  createMode: createModeProp,
  entryPoint,
  creationKey,
  existingPatient: existingPatientProp,
  sourcePerson: sourcePersonProp,
  onNewRequestForPerson,
  onOpenChange,
  onCreated,
  onContactsSaved,
  onConverted,
  onArchived,
  onShowDetails,
  onOrderCreated,
}: LeadWizardProps) {
  const createMode = createModeProp ?? false;
  const existingPatient = existingPatientProp ?? null;
  const sourcePerson = sourcePersonProp ?? null;
  const onContactsSavedRef = useRef(onContactsSaved);
  useEffect(() => {
    onContactsSavedRef.current = onContactsSaved;
  }, [onContactsSaved]);

  const {
    knownLeadProgramServiceLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadPreferredLocationLabel,
    leadVisitTimingLabel,
  } = useLeadLabels();
  const { user } = useAuth();
  const canIssuePortalAccess = canIssueLeadPortalPassword(user?.role);
  const [portalAccessOpen, setPortalAccessOpen] = useState(false);
  const [portalAccessVersion, setPortalAccessVersion] = useState(0);
  const { lang, t } = useLang();
  const tx: Tx = useCallback((ru, de) => (lang === "de" ? de : ru), [lang]);

  const [createdLeadId, setCreatedLeadId] = useState<string | null>(null);
  const leadId = requestedLeadId ?? createdLeadId;
  const activePayerLeadIdRef = useRef(leadId);
  useEffect(() => {
    activePayerLeadIdRef.current = leadId;
  }, [leadId]);

  const [lead, setLead] = useState<LeadDetailRecord | null>(null);
  const [convertedByServerState, setConvertedByServerState] = useState<{
    leadId: string | null;
    value: boolean;
  }>({ leadId: null, value: false });
  const convertedByServer =
    convertedByServerState.leadId === leadId
      ? convertedByServerState.value
      : false;
  const setConvertedByServer: Dispatch<SetStateAction<boolean>> = useCallback(
    (update) => {
      setConvertedByServerState((current) => {
        const base = current.leadId === leadId ? current.value : false;
        const next = typeof update === "function" ? update(base) : update;
        return { leadId, value: next };
      });
    },
    [leadId],
  );
  const leadConverted = convertedByServer || isConvertedLead(lead);
  const [attachmentImportRefusedState, setAttachmentImportRefusedState] =
    useState<{
      leadId: string | null;
      value: LeadAttachmentImportRefusal[];
    }>({ leadId: null, value: EMPTY_ATTACHMENT_REFUSALS });
  const attachmentImportRefused =
    attachmentImportRefusedState.leadId === leadId
      ? attachmentImportRefusedState.value
      : EMPTY_ATTACHMENT_REFUSALS;
  const setAttachmentImportRefused: Dispatch<
    SetStateAction<LeadAttachmentImportRefusal[]>
  > = useCallback(
    (update) => {
      setAttachmentImportRefusedState((current) => {
        const base =
          current.leadId === leadId ? current.value : EMPTY_ATTACHMENT_REFUSALS;
        const next = typeof update === "function" ? update(base) : update;
        return { leadId, value: next };
      });
    },
    [leadId],
  );
  const refusedAttachments = useMemo(
    () => refusedLeadAttachments(lead?.attachments, attachmentImportRefused),
    [attachmentImportRefused, lead?.attachments],
  );
  const [signatureEnabled, setSignatureEnabled] = useState<boolean | null>(
    null,
  );
  const [purgedByRetentionState, setPurgedByRetentionState] = useState<{
    leadId: string | null;
    value: boolean;
  }>({ leadId: null, value: false });
  const purgedByRetention =
    purgedByRetentionState.leadId === leadId
      ? purgedByRetentionState.value
      : false;
  const setPurgedByRetention: Dispatch<SetStateAction<boolean>> = useCallback(
    (update) => {
      setPurgedByRetentionState((current) => {
        const base = current.leadId === leadId ? current.value : false;
        const next = typeof update === "function" ? update(base) : update;
        return { leadId, value: next };
      });
    },
    [leadId],
  );

  const payer = useLeadPayerDeclaration(open ? leadId : null);
  const goToPayerLabel = tx("Перейти к плательщику", "Zur zahlenden Person");
  const [payerAutosaveRegistry] = useState(createPayerAutosaveRegistry);
  const registerPayerAutosave = useCallback(
    (flush: () => Promise<boolean>) =>
      payerAutosaveRegistry.register(leadId, flush),
    [leadId, payerAutosaveRegistry],
  );
  const payerLink = useLeadPayerLink(open ? leadId : null);
  const canEditPayerLink = useCan("leads.edit");
  const payerCountries = useMemo(
    () => payerAmlCountries(payer.data),
    [payer.data],
  );
  const reloadPayer = payer.reload;
  const payerSyncLeadId = open && lead ? lead.id : null;
  const payerSyncKey = open && lead ? `${lead.id}:${lead.updated_at ?? ""}` : "";
  const lastPayerSyncRef = useRef<{ leadId: string; key: string } | null>(null);
  useEffect(() => {
    if (!payerSyncLeadId || !payerSyncKey) {
      lastPayerSyncRef.current = null;
      return;
    }
    const previous = lastPayerSyncRef.current;
    lastPayerSyncRef.current = { leadId: payerSyncLeadId, key: payerSyncKey };
    if (
      previous &&
      previous.leadId === payerSyncLeadId &&
      previous.key !== payerSyncKey
    ) {
      void reloadPayer();
    }
  }, [payerSyncKey, payerSyncLeadId, reloadPayer]);

  const enhancedCheckState = useLeadEnhancedCheck(open ? leadId : null);
  const enhancedCheck = enhancedCheckState.check;
  const riskCountryLists = useRiskCountryLists(open);
  const reloadEnhancedCheck = enhancedCheckState.reload;
  const prevEnhancedSyncRef = useRef<{
    leadId: string;
    lead: LeadDetailRecord | null;
    payerData: typeof payer.data;
    payerSettled: boolean;
  } | null>(null);
  useEffect(() => {
    if (!open || !leadId) {
      prevEnhancedSyncRef.current = null;
      return;
    }
    const matchingLead = lead?.id === leadId ? lead : null;
    const payerSettledNow = !payer.loading || payer.data !== null;
    const previous = prevEnhancedSyncRef.current;
    if (!previous || previous.leadId !== leadId) {
      prevEnhancedSyncRef.current = {
        leadId,
        lead: matchingLead,
        payerData: payer.data,
        payerSettled: payerSettledNow,
      };
      return;
    }
    const leadChanged =
      previous.lead !== null &&
      matchingLead !== null &&
      previous.lead !== matchingLead;
    const payerChanged =
      previous.payerSettled &&
      payer.data !== null &&
      previous.payerData !== payer.data;
    prevEnhancedSyncRef.current = {
      leadId,
      lead: matchingLead ?? previous.lead,
      payerData: payer.data ?? previous.payerData,
      payerSettled: previous.payerSettled || payerSettledNow,
    };
    if (leadChanged || payerChanged) {
      void reloadEnhancedCheck();
    }
  }, [lead, leadId, open, payer.data, payer.loading, reloadEnhancedCheck]);
  const retentionDeadline = lead?.retention_deadline_at ?? null;
  const retentionDays = daysUntilRetentionDeadline(retentionDeadline);

  const isRepeatIntake = isRepeatIntakeLead(entryPoint, lead);
  const repeatPatientId = repeatIntakePatientId(
    open && isRepeatIntake,
    existingPatient?.id,
    lead,
  );
  const repeatPatientNumber = isRepeatIntake
    ? repeatIntakePatientNumber(existingPatient?.patient_id, lead)
    : null;
  const isRepeatIntakeRef = useRef(isRepeatIntake);
  useEffect(() => {
    isRepeatIntakeRef.current = isRepeatIntake;
  }, [isRepeatIntake]);
  const patientReview = useRepeatPatientReview(repeatPatientId);
  const previousRequests = usePreviousRequests(
    repeatPatientId,
    lead?.id ?? null,
  );

  const [initialNewLead] = useState(() => {
    if (!open || !createMode || requestedLeadId) return null;
    const nextDraft = existingPatient
      ? draftFromExistingPatient(existingPatient)
      : blankDraft();
    const signature = autosaveSnapshotSignature({
      draft: nextDraft,
      lines: [],
      paidAmount: "",
      prepayment: false,
      prepaymentAmount: "",
      step: "client",
    });
    return { draft: nextDraft, signature };
  });

  const [draft, setDraft] = useState<Draft | null>(
    () => initialNewLead?.draft ?? null,
  );
  const [step, setStep] = useState<StepId>("client");
  const [orderDocsSubtab, setOrderDocsSubtab] =
    useState<OrderDocsSubtab>("services");
  const currentStepRef = useRef<StepId>("client");
  useEffect(() => {
    currentStepRef.current = step;
  }, [step]);

  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [, setCases] = useState<CaseListItem[]>([]);
  const [contracts, setContracts] = useState<ContractItem[]>([]);
  const [orders, setOrders] = useState<OrderSummary[]>([]);
  const [quotes, setQuotes] = useState<QuoteItem[]>([]);
  const [lines, setLines] = useState<ServiceLine[]>([]);
  const [persistedOrderLeistungen, setPersistedOrderLeistungen] = useState<
    Leistung[] | undefined
  >(undefined);
  const [prepayment, setPrepayment] = useState(false);
  const [signedPatient, setSignedPatient] = useState(false);
  const [signedAgency, setSignedAgency] = useState(false);
  const [paidAmount, setPaidAmount] = useState("");
  const [prepaymentAmount, setPrepaymentAmount] = useState("");
  const [prepaymentDeadline, setPrepaymentDeadline] = useState("");
  const [commercialFlagsBusyCount, setCommercialFlagsBusyCount] = useState(0);
  const [commercialFlagsBackgroundCount, setCommercialFlagsBackgroundCount] =
    useState(0);
  const [conversionConfirmed, setConversionConfirmed] = useState(false);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [documentRowError, setDocumentRowError] =
    useState<WizardDocumentRowErrorState>(null);
  const [commercialSaveFeedback, setCommercialSaveFeedback] =
    useState<CommercialSaveFeedback | null>(null);
  const [commercialDocumentErrors, setCommercialDocumentErrors] = useState<
    Partial<Record<CommercialDocumentKind, string>>
  >({});
  const [commercialQuoteError, setCommercialQuoteError] = useState("");
  const [autosaveStatus, setAutosaveStatus] = useState<AutosaveStatus>("idle");
  const [autosaveError, setAutosaveError] = useState("");
  const [archiveConfirmOpen, setArchiveConfirmOpen] = useState(false);
  const [notQualifiedReason, setNotQualifiedReason] =
    useState<LeadFailureReasonDraft | null>(null);
  const [notQualifiedError, setNotQualifiedError] = useState("");
  const [serviceReportOpen, setServiceReportOpen] = useState(false);
  const [
    collapsedWorkTypeSpecializationIds,
    setCollapsedWorkTypeSpecializationIds,
  ] = useState<Set<string>>(() => new Set());
  const [workTypesExpanded, setWorkTypesExpanded] = useState(true);
  const [reportWorkTypesExpanded, setReportWorkTypesExpanded] = useState(true);
  const [deleteServiceLine, setDeleteServiceLine] =
    useState<ServiceLine | null>(null);
  const [deleteDocument, setDeleteDocument] = useState<DocumentItem | null>(
    null,
  );
  const [gwgDataRemoval, setGwgDataRemoval] =
    useState<TrustedContactDraft | null>(null);
  const [trustedContactRemoval, setTrustedContactRemoval] =
    useState<TrustedContactDraft | null>(null);
  const [deleteReason, setDeleteReason] = useState("");
  const [deleteError, setDeleteError] = useState("");

  const [trustedContactEditor, setTrustedContactEditor] =
    useState<TrustedContactDraft | null>(null);
  const [staffPersonTarget, setStaffPersonTarget] = useState<
    (StaffTrustedPersonTarget & { fromContact?: TrustedContactDraft }) | null
  >(null);
  const [trustedContactFromPeople, setTrustedContactFromPeople] =
    useState(false);
  const [trustedContactEditorError, setTrustedContactEditorError] =
    useState("");
  const [trustedContactRelationError, setTrustedContactRelationError] =
    useState("");
  const [newLeadCustody, setNewLeadCustody] = useState<LeadCustody | "">("");
  const [trustedContactEmailError, setTrustedContactEmailError] = useState("");
  const [trustedContactPhoneError, setTrustedContactPhoneError] = useState("");
  const [trustedContactBirthDateError, setTrustedContactBirthDateError] =
    useState("");
  const [trustedContactEditorGuardian, setTrustedContactEditorGuardian] =
    useState(false);
  const [trustedContactPendingDetails, setTrustedContactPendingDetails] =
    useState<RepresentativeDetails>(EMPTY_REPRESENTATIVE_DETAILS);
  const [trustedContactCandidatePrefill, setTrustedContactCandidatePrefill] =
    useState<GuardianCandidatePrefill | null>(null);
  const trustedContactDetailsDraftRef = useRef<{
    contactId: string;
    draft: RepresentativeDetails;
    loaded: RepresentativeDetails;
  } | null>(null);
  const pendingRepresentativeDetailsRef = useRef(
    new Map<string, RepresentativeDetails>(),
  );
  const [
    pendingRepresentativeCitizenships,
    setPendingRepresentativeCitizenships,
  ] = useState<Map<string, readonly string[]>>(() => new Map());
  const pendingRepresentativeDocumentsRef = useRef(
    new Map<string, IdentityDocumentDataInput>(),
  );
  const [trustedContactBillingRole, setTrustedContactBillingRole] = useState<
    ParentBillingRole | ""
  >("");
  const [trustedContactBillingRoleError, setTrustedContactBillingRoleError] =
    useState("");
  const pendingBillingRolesRef = useRef(new Map<string, ParentBillingRole>());
  const [pendingBillingRolesVersion, setPendingBillingRolesVersion] =
    useState(0);
  const documentGenerationRef = useRef(false);
  const [
    pendingRepresentativeDetailsVersion,
    setPendingRepresentativeDetailsVersion,
  ] = useState(0);
  const [trustedContactsBase, setTrustedContactsBase] = useState<
    TrustedContactPayload[]
  >([]);
  const trustedContactsBaseRef = useRef(trustedContactsBase);
  const lastSentTrustedContactsRef = useRef<TrustedContactPayload[] | null>(
    null,
  );
  const [representationVersion, setRepresentationVersion] = useState(0);
  const savedMinorRef = useRef(false);

  const [amlSheetOpen, setAmlSheetOpen] = useState(false);
  const [amlSheetError, setAmlSheetError] = useState("");
  const lastWizardErrorRef = useRef("");
  const [payerAmlSlot, setPayerAmlSlot] = useState<HTMLDivElement | null>(null);
  const [amlReviewers, setAmlReviewers] = useState<
    { id: string; name: string }[]
  >([]);
  const amlRiskFindingTouchedRef = useRef(false);
  const [documentPreview, setDocumentPreview] =
    useState<WizardDocumentPreview | null>(null);
  const documentPreviewClosedAtRef = useRef(0);
  const [signedTermsAsk, setSignedTermsAsk] = useState<{
    text: string;
    resolve: (yes: boolean) => void;
  } | null>(null);
  const convertInFlightRef = useRef(false);
  const orderBootstrapRefusedRef = useRef<string | null>(null);
  const [documentPreviewError, setDocumentPreviewError] = useState("");
  const [previewList, setPreviewList] = useState<
    readonly DocumentItem[] | null
  >(null);
  const [documentPreviewJump, setDocumentPreviewJump] = useState<string | null>(
    null,
  );
  const [touchedMasterFields, setTouchedMasterFields] = useState<
    Set<MasterFieldKey>
  >(() => new Set());
  const [masterValidationAttempted, setMasterValidationAttempted] =
    useState(false);
  const [serverMasterError, setServerMasterError] = useState<{
    field: MasterFieldKey;
    message: string;
  } | null>(null);
  const [serverContactError, setServerContactError] = useState<{
    contactId: string;
    message: string;
  } | null>(null);
  const [birthDateEntryError, setBirthDateEntryError] = useState<string | null>(
    null,
  );
  const [orderValidationAttempted, setOrderValidationAttempted] =
    useState(false);
  const [validationContext, setValidationContext] =
    useState<ValidationContext | null>(null);
  const hydratedRef = useRef<string | null>(
    initialNewLead ? "__new__" : null,
  );
  const stepNavRef = useRef<HTMLElement | null>(null);
  const stepPanelRef = useRef<HTMLElement | null>(null);
  const stepTabsRef = useRef<HTMLDivElement | null>(null);
  const stepPillRef = useRef<HTMLSpanElement | null>(null);
  const wizardStateBaseRef = useRef<Record<string, unknown>>({});
  const currentAutosaveSignatureRef = useRef(initialNewLead?.signature ?? "");
  const lastSavedAutosaveSignatureRef = useRef(initialNewLead?.signature ?? "");
  const saveQueueRef = useRef<Promise<void>>(RESOLVED_PROMISE);
  const flushLeadAutosaveRef = useRef<() => Promise<void>>(async () => {});
  const stepNavigationInFlightRef = useRef(false);
  const commercialGenerationInFlightRef = useRef(false);
  const reloadVersionRef = useRef(0);
  const stateLoadVersionRef = useRef(0);
  const [initialLeadLoadGuard] = useState(createNewestLoadGuard);
  const leadLoadGuardRef = useRef<NewestLoadGuard>(initialLeadLoadGuard);
  const documentPreviewUrlRef = useRef<string | null>(null);
  const lastPersistedLeadIdRef = useRef<string | null>(null);
  const [initialServiceOptions, setInitialServiceOptions] = useState<string[]>(
    [],
  );
  const commercialFlagRequestVersionRef = useRef<
    Record<CommercialFlagKey, number>
  >({
    signed_patient: 0,
    signed_agency: 0,
    prepayment_required: 0,
    prepayment_amount: 0,
    prepayment_due_at: 0,
  });

  const showWizardError = useCallback(
    (nextError: unknown) => {
      lastWizardErrorRef.current = errorText(nextError, tx);
      if (isLeadConvertedError(nextError)) {
        setConvertedByServer(true);
        setError("");
        setValidationContext(null);
        if (leadId) {
          void fetchLeadDetail(leadId)
            .then(setLead)
            .catch(() => undefined);
        }
        return;
      }
      const reasons = leadErrorBlockingReasons(nextError);
      if (reasons.length > 0) {
        const firstReason = reasons[0];
        if (!firstReason) return;
        lastWizardErrorRef.current = readinessReasonText(
          firstReason,
          tx,
          false,
          null,
        );
        setError("");
        setValidationContext({ kind: "server", reasons });
        const targetStep = readinessReasonJumpStep(firstReason);
        setStep(targetStep);
        const targetSubtab = readinessReasonJumpSubtab(firstReason);
        if (targetSubtab) setOrderDocsSubtab(targetSubtab);
        const fieldId = readinessReasonFieldId(firstReason, null);
        if (fieldId) {
          window.requestAnimationFrame(() =>
            document.getElementById(fieldId)?.focus(),
          );
        }
        return;
      }
      setValidationContext(null);
      setError(errorText(nextError, tx));
    },
    [
      leadId,
      tx,
      setConvertedByServer,
      setError,
      setValidationContext,
      setLead,
      setStep,
      setOrderDocsSubtab,
    ],
  );

  const clearServerValidation = useCallback(() => {
    setValidationContext((current) =>
      current?.kind === "server" ? null : current,
    );
  }, [setValidationContext]);

  const replaceDocumentPreview = useCallback(
    (nextPreview: WizardDocumentPreview | null) => {
      const currentUrl = documentPreviewUrlRef.current;
      if (currentUrl && currentUrl !== nextPreview?.url) {
        revokeDocumentPreviewObjectUrl(currentUrl);
      }
      documentPreviewUrlRef.current = nextPreview?.url ?? null;
      if (!nextPreview) documentPreviewClosedAtRef.current = Date.now();
      setDocumentPreview(nextPreview);
      setDocumentPreviewError("");
      setDocumentPreviewJump(null);
    },
    [setDocumentPreview, setDocumentPreviewError, setDocumentPreviewJump],
  );

  useEffect(
    () => () => {
      if (documentPreviewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
        documentPreviewUrlRef.current = null;
      }
    },
    [],
  );

  const { openValidationIssue, openRepresentativeIdData } =
    useWizardFocusHelpers({ setStep, setOrderDocsSubtab, stepPanelRef });

  const clinical = useWizardClinical({
    leadId,
    entryPoint,
    existingPatient,
    isRepeatIntakeRef,
    flushLeadAutosaveRef,
    convertInFlightRef,
    tx,
    setCases,
    setLead,
    setDraft,
    setError,
    clearServerValidation,
  });

  const lookups = useWizardLookups({
    open,
    step,
    leadId,
    isRepeatIntake,
    draft,
    lines,
    trustedContactEditor,
    lang,
    tx,
    setDraft,
    setError,
    clearServerValidation,
  });

  const loaders = useWizardLoaders({
    open,
    leadId,
    lead,
    existingPatient,
    isRepeatIntake,
    repeatPatientId,
    tx,
    refreshPatientReview: patientReview.refresh,
    loadPatientClinical: clinical.loadPatientClinical,
    hydrateClinicalDraft: clinical.hydrateClinicalDraft,
    hydratedRef,
    currentStepRef,
    reloadVersionRef,
    stateLoadVersionRef,
    leadLoadGuardRef,
    commercialFlagRequestVersionRef,
    orderBootstrapRefusedRef,
    wizardStateBaseRef,
    currentAutosaveSignatureRef,
    lastSavedAutosaveSignatureRef,
    lastPersistedLeadIdRef,
    lastSentTrustedContactsRef,
    savedMinorRef,
    caseIdRef: clinical.caseIdRef,
    prospectPatientIdRef: clinical.prospectPatientIdRef,
    prospectMergeOnlyRef: clinical.prospectMergeOnlyRef,
    clinicalLoadFailedRef: clinical.clinicalLoadFailedRef,
    replaceDocumentPreview,
    showWizardError,
    setLead,
    setDraft,
    setDocuments,
    setAttachmentImportRefused,
    setCases,
    setContracts,
    setOrders,
    setQuotes,
    setLines,
    setPersistedOrderLeistungen,
    setPrepayment,
    setPrepaymentAmount,
    setPrepaymentDeadline,
    setSignedPatient,
    setSignedAgency,
    setPaidAmount,
    setLoading,
    setError,
    setValidationContext,
    setClinicalLoadFailed: clinical.setClinicalLoadFailed,
    setTrustedContactsBase,
    setInitialServiceOptions,
    setStep,
    setOrderDocsSubtab,
    setTouchedMasterFields,
    setMasterValidationAttempted,
    setServerMasterError,
    setBirthDateEntryError,
    setOrderValidationAttempted,
    setAutosaveError,
    setAutosaveStatus,
    setPurgedByRetention,
  });

  const autosaveSettled =
    autosaveStatus !== "dirty" && autosaveStatus !== "saving";

  const portalSync = useWizardPortalSync({
    open,
    leadId,
    lead,
    leadConverted,
    step,
    documents,
    payer,
    payerLink,
    reloadEnhancedCheck,
    canEditPayerLink,
    representationVersion,
    autosaveSettled,
    pendingRepresentativeDetailsVersion,
    pendingBillingRolesVersion,
    trustedContactEditor,
    trustedContactsBase,
    tx,
    hydratedRef,
    saveQueueRef,
    flushLeadAutosaveRef,
    leadLoadGuardRef,
    trustedContactsBaseRef,
    lastSentTrustedContactsRef,
    wizardStateBaseRef,
    pendingRepresentativeDetailsRef,
    pendingRepresentativeDocumentsRef,
    pendingBillingRolesRef,
    refreshLeadState: loaders.refreshLeadState,
    refreshDocumentsState: loaders.refreshDocumentsState,
    setLead,
    setDraft,
    setTrustedContactsBase,
    setPendingRepresentativeCitizenships,
    setServerContactError,
    setError,
  });

  const derived = useWizardDerivedState({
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
    orderServiceLines: lookups.orderServiceLines,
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
    representativeAmlCountries: portalSync.representativeAmlCountries,
    enhancedCheck,
    riskCountryLists,
    step1Portal: portalSync.step1Portal,
    portalRepresentation: portalSync.portalRepresentation,
    identification: portalSync.identification,
    risk: portalSync.risk,
    patientUploadDocuments: portalSync.patientUploadDocuments,
    validationContext,
    orderValidationAttempted,
    commercialSaveFeedback,
    initialServiceOptions,
    lastSavedAutosaveSignatureRef,
    lang,
    tx,
    setDraft,
    setCommercialSaveFeedback,
    setCommercialQuoteError,
    setConversionConfirmed,
  });

  const autosave = useWizardAutosave({
    open,
    createMode,
    creationKey,
    leadId,
    lead,
    draft,
    step,
    lines,
    paidAmount,
    prepayment,
    prepaymentAmount,
    loading,
    leadConverted,
    isRepeatIntake,
    existingPatient,
    sourcePerson,
    newLeadCustody,
    trustedContactsBase,
    autosaveSnapshot: derived.autosaveSnapshot,
    step1PortalMode: portalSync.step1Portal.mode,
    patientRequestReason: portalSync.patientRequestReason,
    masterErrors: derived.masterErrors,
    strictMasterErrors: derived.strictMasterErrors,
    orderIssues: derived.orderIssues,
    wizardDocuments: derived.wizardDocuments,
    readinessChecks: derived.readinessChecks,
    amlRequired: derived.amlRequired,
    cabinetConsents: derived.cabinetConsents,
    touchedMasterFields,
    masterValidationAttempted,
    serverMasterError,
    birthDateEntryError,
    payerAutosaveRegistry,
    lang,
    tx,
    onCreated,
    onContactsSavedRef,
    hydratedRef,
    activePayerLeadIdRef,
    wizardStateBaseRef,
    currentAutosaveSignatureRef,
    lastSavedAutosaveSignatureRef,
    saveQueueRef,
    flushLeadAutosaveRef,
    lastPersistedLeadIdRef,
    lastSentTrustedContactsRef,
    savedMinorRef,
    lastWizardErrorRef,
    leadLoadGuardRef,
    caseIdRef: clinical.caseIdRef,
    prospectPatientIdRef: clinical.prospectPatientIdRef,
    prospectMergeOnlyRef: clinical.prospectMergeOnlyRef,
    loadPatientClinical: clinical.loadPatientClinical,
    hydrateClinicalDraft: clinical.hydrateClinicalDraft,
    persistMedicalDraft: clinical.persistMedicalDraft,
    refreshLeadState: loaders.refreshLeadState,
    openValidationIssue,
    showWizardError,
    clearServerValidation,
    setCreatedLeadId,
    setLead,
    setDraft,
    setConvertedByServer,
    setTrustedContactsBase,
    setRepresentationVersion,
    setStep,
    setCases,
    setBusy,
    setError,
    setAutosaveStatus,
    setAutosaveError,
    setTouchedMasterFields,
    setMasterValidationAttempted,
    setServerMasterError,
    setServerContactError,
    setOrderValidationAttempted,
    setValidationContext,
  });

  useWizardStepPill({
    open,
    step,
    lang,
    stepNavRef,
    stepPanelRef,
    stepTabsRef,
    stepPillRef,
  });

  const amlActions = useLeadWizardAmlActions({
    leadId,
    lastPersistedLeadIdRef,
    draft,
    amlRisk: derived.amlRisk,
    amlRequired: derived.amlRequired,
    enhancedCheck,
    riskCountryLists,
    payerCountries,
    representativeAmlCountries: portalSync.representativeAmlCountries,
    payerLink,
    reloadPayer,
    reloadPayerLink: payerLink.reload,
    wizardDocuments: derived.wizardDocuments,
    amlRiskFindingTouchedRef,
    setDraft,
    setError,
    setAmlSheetError,
    setAmlSheetOpen,
    setAmlReviewers,
    clearServerValidation,
  });

  const trustedContactActions = useLeadWizardTrustedContactActions({
    leadId,
    draft,
    lang,
    tx,
    step1Portal: portalSync.step1Portal,
    payer,
    newLeadCustody,
    guardianPatients: lookups.guardianPatients,
    trustedContactEditor,
    trustedContactEditorError,
    trustedContactEditorGuardian,
    trustedContactPendingDetails,
    trustedContactCandidatePrefill,
    trustedContactBillingRole,
    autosaveSnapshot: derived.autosaveSnapshot,
    trustedContactDetailsDraftRef,
    pendingRepresentativeDetailsRef,
    pendingRepresentativeDocumentsRef,
    pendingBillingRolesRef,
    trustedContactsBaseRef,
    lastSentTrustedContactsRef,
    currentAutosaveSignatureRef,
    lastSavedAutosaveSignatureRef,
    saveQueueRef,
    applyParentBillingRole: portalSync.applyParentBillingRole,
    clearServerValidation,
    showWizardError,
    setBusy,
    setDraft,
    setError,
    setGuardianSearch: lookups.setGuardianSearch,
    setGwgDataRemoval,
    setPendingBillingRolesVersion,
    setPendingRepresentativeCitizenships,
    setPendingRepresentativeDetailsVersion,
    setRepresentationVersion,
    setSelectedGuardianCandidate: lookups.setSelectedGuardianCandidate,
    setServerContactError,
    setTrustedContactBillingRole,
    setTrustedContactBillingRoleError,
    setTrustedContactBirthDateError,
    setTrustedContactCandidatePrefill,
    setTrustedContactEditor,
    setTrustedContactEditorError,
    setTrustedContactEditorGuardian,
    setTrustedContactEmailError,
    setTrustedContactFromPeople,
    setTrustedContactPendingDetails,
    setTrustedContactPhoneError,
    setTrustedContactRelationError,
    setTrustedContactRemoval,
    setTrustedContactsBase,
  });

  const documentActions = useLeadWizardDocumentActions({
    leadId,
    lastPersistedLeadIdRef,
    lead,
    draft,
    order: derived.order,
    tx,
    goToPayerLabel,
    step1Portal: portalSync.step1Portal,
    wizardDocuments: derived.wizardDocuments,
    amlDocumentRiskTier: derived.amlDocumentRiskTier,
    amlTriggeredCountries: derived.amlTriggeredCountries,
    deleteDocument,
    deleteReason,
    documentGenerationRef,
    lastWizardErrorRef,
    flushPayerAutosave: autosave.flushPayerAutosave,
    save: autosave.save,
    refreshDocumentsState: loaders.refreshDocumentsState,
    refreshLeadState: loaders.refreshLeadState,
    replaceDocumentPreview,
    openValidationIssue,
    openRepresentativeIdData,
    showWizardError,
    setBusy,
    setError,
    setDocuments,
    setPreviewList,
    setValidationContext,
    setDocumentPreviewError,
    setDocumentPreviewJump,
    setDocumentRowError,
    setDeleteDocument,
    setDeleteReason,
    setDeleteError,
    setAmlSheetError,
    setAmlSheetOpen,
  });

  const commercialActions = useLeadWizardCommercialActions({
    leadId,
    lead,
    draft,
    lang,
    t,
    tx,
    knownLeadProgramServiceLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadPreferredLocationLabel,
    leadVisitTimingLabel,
    contract: derived.contract,
    inheritedContract: derived.inheritedContract,
    order: derived.order,
    quote: derived.quote,
    quotes,
    quoteIsCurrent: derived.quoteIsCurrent,
    lines,
    persistedOrderLeistungen,
    prepayment,
    prepaymentAmount,
    prepaymentDeadline,
    requiredPrepayment: derived.requiredPrepayment,
    requiredPrepaymentValid: derived.requiredPrepaymentValid,
    costEstimateHint: lookups.costEstimateHint,
    costThresholdError: derived.costThresholdError,
    selectedCostEstimateWorkTypes: lookups.selectedCostEstimateWorkTypes,
    specialties: lookups.specialties,
    agencyServiceById: lookups.agencyServiceById,
    commercialDocuments: derived.commercialDocuments,
    step1Portal: portalSync.step1Portal,
    hydratedRef,
    commercialFlagRequestVersionRef,
    commercialGenerationInFlightRef,
    save: autosave.save,
    reload: loaders.reload,
    refreshCommercialState: loaders.refreshCommercialState,
    refreshDocumentsState: loaders.refreshDocumentsState,
    openOrDownloadDocument: documentActions.openOrDownloadDocument,
    showWizardError,
    setBusy,
    setError,
    setDraft,
    setLines,
    setPersistedOrderLeistungen,
    setContracts,
    setOrders,
    setQuotes,
    setPaidAmount,
    setPrepayment,
    setPrepaymentAmount,
    setPrepaymentDeadline,
    setSignedPatient,
    setSignedAgency,
    setCommercialFlagsBusyCount,
    setCommercialFlagsBackgroundCount,
    setCommercialSaveFeedback,
    setCommercialDocumentErrors,
    setCommercialQuoteError,
    setDocumentPreviewError,
    setSignedTermsAsk,
    setValidationContext,
  });

  const isBusy = busy !== null || commercialFlagsBusyCount > 0;

  const navigation = useWizardNavigation({
    leadId,
    createMode,
    lead,
    draft,
    step,
    order: derived.order,
    isRepeatIntake,
    draftIsMinor: derived.draftIsMinor,
    loading,
    busy,
    isBusy,
    conversionConfirmed,
    orderIssues: derived.orderIssues,
    notQualifiedReason,
    documents,
    currentPatientEvidence: derived.currentPatientEvidence,
    commercialDocuments: derived.commercialDocuments,
    documentPreview,
    previewList,
    portalIntake: portalSync.step1Portal.intake,
    goToPayerLabel,
    tx,
    convertInFlightRef,
    stepNavigationInFlightRef,
    resumeConversionRef: clinical.resumeConversionRef,
    ensureMasterDataReady: autosave.ensureMasterDataReady,
    flushPayerAutosave: autosave.flushPayerAutosave,
    save: autosave.save,
    finishIntake: autosave.finishIntake,
    finishOrder: autosave.finishOrder,
    ensureCommercial: commercialActions.ensureCommercial,
    reload: loaders.reload,
    refreshLeadState: loaders.refreshLeadState,
    ensureProspect: clinical.ensureProspect,
    hydrateProspectClinical: clinical.hydrateProspectClinical,
    persistMedicalDraft: clinical.persistMedicalDraft,
    settleProspectWaiters: clinical.settleProspectWaiters,
    openValidationIssue,
    openRepresentativeIdData,
    openOrDownloadDocument: documentActions.openOrDownloadDocument,
    showWizardError,
    onOpenChange,
    onConverted,
    onArchived,
    onOrderCreated,
    setStep,
    setBusy,
    setError,
    setValidationContext,
    setOrderValidationAttempted,
    setArchiveConfirmOpen,
    setNotQualifiedReason,
    setNotQualifiedError,
    setProspectCandidates: clinical.setProspectCandidates,
    setProspectResolutionBusy: clinical.setProspectResolutionBusy,
  });

  const autosaveIsDirty =
    autosaveStatus === "dirty" ||
    autosaveStatus === "saving" ||
    autosaveStatus === "error";
  const saveInProgress = isBusy || autosaveStatus === "saving";
  const createModeUnsaved =
    createMode && !leadId && !saveInProgress && autosaveIsDirty;
  const sessionPrefill =
    autosave.prefilledFromSource &&
    autosave.prefilledFromSource.leadId === (leadId ?? createdLeadId)
      ? autosave.prefilledFromSource
      : null;
  const showSourcePepHint = sourcePepHintActive(lead, {
    sessionHint: Boolean(sessionPrefill?.pep),
    pepAnswer: portalSync.step1Portal.intake?.identification?.pep_self,
  });
  const editingTrustedContact = Boolean(
    trustedContactEditor &&
      draft?.trustedContacts.some(
        (contact) => contact.id === trustedContactEditor.id,
      ),
  );

  const representativeFileRows = (
    person: LeadRepresentative,
    kind: RepresentativeUploadKind,
  ) =>
    renderRepresentativeFileRows({
      person,
      kind,
      documents,
      lang,
      busy,
      disabled: isBusy,
      tx,
      onOpen: (document) => void documentActions.openOrDownloadDocument(document),
      onDownload: (document) => void documentActions.downloadDocument(document),
      onDelete: (document) => {
        setDeleteError("");
        setDeleteReason("");
        setDeleteDocument(document);
      },
      onChanged: () => {
        void loaders.refreshDocumentsState();
      },
    });

  const afterRepresentativeUpload = () => {
    void portalSync.reloadStep1PortalState();
    void portalSync.risk.controller.reload();
    void loaders.refreshDocumentsState();
  };

  const payerDeclarationProps: WizardPayerDeclarationProps | null =
    leadId && draft
      ? {
          leadId,
          data: payer.data,
          loading: payer.loading,
          loadError: payer.error,
          disabled: isBusy,
          lang,
          tx,
          patientMarker: portalSync.step1Portal.intake?.patient_payer ?? null,
          portalIntake: portalSync.step1Portal.intake,
          enhancedDetails:
            portalSync.step1Portal.intake?.enhanced_details ?? null,
          amlSlot: payerAmlSlot,
          prefill: loaders.payerPrefill,
          prefillRepresentative: loaders.payerPrefill
            ? (loaders.previousPayer.data?.status.payer_representative ?? null)
            : null,
          payerLink,
          payerLinkCanEdit: canEditPayerLink,
          leadLanguage: draft.language,
          documents,
          onPayerLinkSent: () => void payer.reload(),
          onOpenDocument: (document) =>
            void documentActions.openOrDownloadDocument(document),
          onShowError: showWizardError,
          registerAutosave: registerPayerAutosave,
          onSave: async (form) => {
            const targetLeadId = leadId;
            const saved = await payer.save(form);
            if (hydratedRef.current !== targetLeadId) return;
            amlActions.handleAmlCountryChange({
              payerCountries: payerAmlCountries(saved),
            });
            void portalSync.reloadStep1PortalState();
            await loaders.refreshCommercialState().catch(() => undefined);
          },
        }
      : null;

  const payerSignatureFlowProps: WizardPayerSignatureFlowProps | null = leadId
    ? {
        leadId,
        packagePanel: true,
        demoChecks: lead?.readiness.demo_onboarding?.credited_checks,
        singleOrderDocuments: derived.commercialDocuments.single_order,
        frameworkContractDocuments:
          derived.commercialDocuments.framework_contract,
        inheritedContract: derived.inheritedContract,
        status: payer.data?.status ?? null,
        costAssumptionDocuments: derived.costAssumptionDocuments,
        allDocuments: documents,
        disabled: isBusy,
        canEditPayerLink,
        payerPackageRefreshKey: derived.payerPackageRefreshKey,
        lang,
        busy,
        tx,
        onSignatureEnabled: setSignatureEnabled,
        onOpenDocument: (document) =>
          void documentActions.openOrDownloadDocument(document),
        onDownloadDocument: (document) =>
          void documentActions.downloadDocument(document),
        onSignDocument: (documentId, kind) =>
          void documentActions.signDocument(documentId, kind),
        onDeleteDocument: (document) => {
          setDeleteError("");
          setDeleteReason("");
          setDeleteDocument(document);
        },
        onReloadPayer: () => {
          void reloadPayer();
        },
        onRefreshDocuments: () => {
          void loaders.refreshDocumentsState().catch(showWizardError);
        },
        onShowError: showWizardError,
      }
    : null;

  const handleDialogOpenChange = (
    nextOpen: boolean,
    details: { reason: unknown; cancel: () => void },
  ) => {
    if (
      !nextOpen &&
      details.reason === "escape-key" &&
      (documentPreview || Date.now() - documentPreviewClosedAtRef.current < 500)
    ) {
      details.cancel();
      if (documentPreview) replaceDocumentPreview(null);
      return;
    }
    if (
      !nextOpen &&
      details.reason === "escape-key" &&
      (portalSync.clientForm.open ||
        Date.now() - portalSync.clientFormClosedAtRef.current < 500 ||
        auxiliaryOverlayEscapedRecently())
    ) {
      details.cancel();
      return;
    }
    if (!nextOpen && saveInProgress) {
      details.cancel();
      return;
    }
    if (!nextOpen && String(details.reason) === CONFIRMED_DISMISS_REASON) {
      onOpenChange(false);
      return;
    }
    if (!nextOpen) {
      details.cancel();
      const targetLeadId = leadId;
      const pendingDraft =
        Boolean(targetLeadId) &&
        !leadConverted &&
        (autosaveIsDirty ||
          (derived.autosaveSnapshot !== null &&
            autosaveSnapshotSignature(derived.autosaveSnapshot) !==
              lastSavedAutosaveSignatureRef.current));
      void (async () => {
        if (!(await autosave.flushPayerAutosave())) return;
        if (pendingDraft && !(await autosave.save(step, false))) return;
        if (
          activePayerLeadIdRef.current === targetLeadId &&
          (hydratedRef.current === targetLeadId ||
            (!targetLeadId && hydratedRef.current === "__new__"))
        ) {
          onOpenChange(false);
        }
      })();
      return;
    }
    onOpenChange(nextOpen);
  };

  const handleFlushAutosave = () => flushLeadAutosaveRef.current();

  const handleShowDetails = () => {
    if (!onShowDetails || !leadId) return;
    void flushLeadAutosaveRef
      .current()
      .then(() => onShowDetails(leadId))
      .catch(showWizardError);
  };

  const handleRefresh = () => {
    void flushLeadAutosaveRef
      .current()
      .then(() =>
        Promise.all([
          loaders.reload(true, false, false, true),
          patientReview.refresh(),
        ]),
      )
      .catch(showWizardError);
  };

  const handleReopen = () => {
    if (!leadId) return;
    void updateLeadStatus(leadId, "in_progress")
      .then(() => loaders.refreshLeadState())
      .catch((nextError) => setError(errorText(nextError, tx)));
  };

  const anySecondaryDialogOpen = Boolean(
    (leadId && portalSync.clientForm.open) ||
      deleteServiceLine ||
      deleteDocument ||
      autosave.issuedPortalAccess ||
      (staffPersonTarget && leadId) ||
      trustedContactRemoval ||
      gwgDataRemoval ||
      signedTermsAsk ||
      notQualifiedReason !== null ||
      archiveConfirmOpen ||
      clinical.prospectCandidates != null,
  );

  return {
    open,
    createMode,
    existingPatient,
    onNewRequestForPerson,
    onOpenChange,
    onShowDetails,
    lang,
    tx,
    leadId,
    lead,
    draft,
    setDraft,
    step,
    setStep,
    orderDocsSubtab,
    setOrderDocsSubtab,
    documents,
    contracts,
    lines,
    setLines,
    prepayment,
    setPrepayment,
    prepaymentAmount,
    setPrepaymentAmount,
    prepaymentDeadline,
    setPrepaymentDeadline,
    signedPatient,
    setSignedPatient,
    signedAgency,
    setSignedAgency,
    commercialFlagsBusyCount,
    commercialFlagsBackgroundCount,
    conversionConfirmed,
    setConversionConfirmed,
    loading,
    busy,
    setBusy,
    isBusy,
    error,
    setError,
    documentRowError,
    setCommercialSaveFeedback,
    commercialDocumentErrors,
    commercialQuoteError,
    autosaveStatus,
    autosaveError,
    autosaveIsDirty,
    saveInProgress,
    createModeUnsaved,
    archiveConfirmOpen,
    setArchiveConfirmOpen,
    notQualifiedReason,
    setNotQualifiedReason,
    notQualifiedError,
    setNotQualifiedError,
    serviceReportOpen,
    setServiceReportOpen,
    collapsedWorkTypeSpecializationIds,
    setCollapsedWorkTypeSpecializationIds,
    workTypesExpanded,
    setWorkTypesExpanded,
    reportWorkTypesExpanded,
    setReportWorkTypesExpanded,
    deleteServiceLine,
    setDeleteServiceLine,
    deleteDocument,
    setDeleteDocument,
    gwgDataRemoval,
    setGwgDataRemoval,
    trustedContactRemoval,
    setTrustedContactRemoval,
    deleteReason,
    setDeleteReason,
    deleteError,
    setDeleteError,
    trustedContactEditor,
    setTrustedContactEditor,
    staffPersonTarget,
    setStaffPersonTarget,
    trustedContactFromPeople,
    setTrustedContactFromPeople,
    trustedContactEditorError,
    trustedContactRelationError,
    newLeadCustody,
    setNewLeadCustody,
    trustedContactEmailError,
    trustedContactPhoneError,
    trustedContactBirthDateError,
    trustedContactEditorGuardian,
    trustedContactPendingDetails,
    setTrustedContactPendingDetails,
    trustedContactCandidatePrefill,
    pendingRepresentativeCitizenships,
    trustedContactBillingRole,
    setTrustedContactBillingRole,
    trustedContactBillingRoleError,
    setTrustedContactBillingRoleError,
    amlSheetOpen,
    setAmlSheetOpen,
    amlSheetError,
    setPayerAmlSlot,
    amlReviewers,
    documentPreview,
    documentPreviewError,
    setDocumentPreviewError,
    previewList,
    documentPreviewJump,
    signedTermsAsk,
    setSignedTermsAsk,
    masterValidationAttempted,
    setMasterValidationAttempted,
    serverContactError,
    setBirthDateEntryError,
    validationContext,
    setValidationContext,
    portalAccessOpen,
    setPortalAccessOpen,
    portalAccessVersion,
    setPortalAccessVersion,
    canIssuePortalAccess,
    leadConverted,
    refusedAttachments,
    signatureEnabled,
    purgedByRetention,
    payer,
    goToPayerLabel,
    payerLink,
    canEditPayerLink,
    reloadPayer,
    retentionDeadline,
    retentionDays,
    isRepeatIntake,
    repeatPatientId,
    patientReview,
    previousRequests,
    stepNavRef,
    stepPanelRef,
    stepTabsRef,
    stepPillRef,
    showWizardError,
    clearServerValidation,
    replaceDocumentPreview,
    openValidationIssue,
    openRepresentativeIdData,
    clinical,
    lookups,
    loaders,
    portalSync,
    derived,
    autosave,
    amlActions,
    trustedContactActions,
    documentActions,
    commercialActions,
    navigation,
    sessionPrefill,
    showSourcePepHint,
    editingTrustedContact,
    representativeFileRows,
    afterRepresentativeUpload,
    payerDeclarationProps,
    payerSignatureFlowProps,
    anySecondaryDialogOpen,
    handleDialogOpenChange,
    handleFlushAutosave,
    handleShowDetails,
    handleRefresh,
    handleReopen,
    trustedContactDetailsDraftRef,
  };
}

export type LeadWizardController = ReturnType<typeof useLeadWizardState>;
