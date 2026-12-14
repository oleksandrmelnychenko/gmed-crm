import {
  useEffect,
  useRef,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";

import { ApiRequestError } from "@/lib/api";
import type { LeadDetail } from "@/lib/api/types";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { OrderSummary } from "@/pages/orders/model/types";

import type { LeadPortalIntake } from "../../data/lead-portal-intake-api";
import {
  resolveFailedLead,
  updateLeadStatus,
  wizardConvertLead,
  type ProspectDuplicateCandidate,
} from "../../data/leads-api";
import { runWithErrorHandling, runWithFinally } from "../../model/async-runner";
import { isGwgPayerSheetIncomplete } from "../../model/gwg-identification";
import {
  leadFailureReasonDraft,
  leadFailureReasonError,
  leadFailureReasonValue,
  type LeadFailureReasonDraft,
} from "../../model/lead-failure-reasons";
import {
  PAYER_ID_DATA_CARD_ID,
  PAYER_SECTION_ID,
} from "../../model/lead-payer";
import {
  representativeDocumentFocus,
  representativeDocumentSlot,
} from "../../model/lead-risk-assessment";
import {
  errorText,
  readinessReasonFieldId,
  readinessReasonJumpStep,
  readinessReasonJumpSubtab,
  readinessReasonText,
  riskGateRefusal,
  wizardDocumentComplianceKind,
} from "../../model/lead-wizard-helpers";
import {
  RISK_ASSESSMENT_SECTION_ID,
  type CommercialDocumentKind,
  type Draft,
  type StepId,
  type Tx,
  type ValidationContext,
  type ValidationIssue,
  type WizardDocumentPreview,
} from "../../model/lead-wizard-types";
import { documentSignedFor } from "../../model/wizard-document-signing";
import { wizardDocumentIsArchived } from "../lead-wizard-document-metadata";
import type { WizardSignatureJump } from "./wizard-form-controls";

export interface UseWizardNavigationParams {
  leadId: string | null;
  createMode: boolean;
  lead: LeadDetail | null;
  draft: Draft | null;
  step: StepId;
  order: OrderSummary | null;
  isRepeatIntake: boolean;
  draftIsMinor: boolean;
  loading: boolean;
  busy: string | null;
  isBusy: boolean;
  conversionConfirmed: boolean;
  orderIssues: ValidationIssue[];
  notQualifiedReason: LeadFailureReasonDraft | null;
  documents: DocumentItem[];
  currentPatientEvidence: DocumentItem[];
  commercialDocuments: Record<CommercialDocumentKind, DocumentItem[]>;
  documentPreview: WizardDocumentPreview | null;
  previewList: readonly DocumentItem[] | null;
  portalIntake: LeadPortalIntake | null;
  goToPayerLabel: string;
  tx: Tx;
  convertInFlightRef: MutableRefObject<boolean>;
  stepNavigationInFlightRef: MutableRefObject<boolean>;
  resumeConversionRef: MutableRefObject<boolean>;
  ensureMasterDataReady: () => boolean;
  flushPayerAutosave: () => Promise<boolean>;
  save: (
    target?: StepId,
    trackBusy?: boolean,
    draftOverride?: Draft,
  ) => Promise<boolean>;
  finishIntake: (targetStep: StepId) => Promise<Draft | null>;
  finishOrder: (targetStep: StepId, draftOverride?: Draft) => Promise<boolean>;
  ensureCommercial: (
    overrides?: Record<string, unknown>,
    force?: boolean,
    draftOverride?: Draft,
  ) => Promise<unknown>;
  reload: (
    hydrateDraft: boolean,
    hydrateCommercial?: boolean,
    readOnly?: boolean,
    keepStep?: boolean,
  ) => Promise<unknown>;
  refreshLeadState: () => Promise<LeadDetail | null>;
  ensureProspect: (
    medicalDraft: Draft,
    options?: { attachPatientId?: string; forceCreate?: boolean },
  ) => Promise<{ patientId: string; caseId: string }>;
  hydrateProspectClinical: (
    patientId: string,
    caseId: string,
    fallbackDraft: Draft,
  ) => Promise<Draft>;
  persistMedicalDraft: (medicalDraft: Draft) => Promise<string>;
  settleProspectWaiters: (resolved: boolean) => void;
  openValidationIssue: (issue: ValidationIssue) => void;
  openRepresentativeIdData: (
    representativeId: string,
    focus?: "identity" | "authority" | null,
  ) => void;
  openOrDownloadDocument: (
    document: DocumentItem,
    downloadOnly?: boolean,
    list?: readonly DocumentItem[],
  ) => Promise<void>;
  showWizardError: (nextError: unknown) => void;
  onOpenChange: (open: boolean) => void;
  onConverted?: (patientId: string) => void;
  onArchived?: () => void;
  onOrderCreated?: (orderId: string) => void;
  setStep: Dispatch<SetStateAction<StepId>>;
  setBusy: Dispatch<SetStateAction<string | null>>;
  setError: Dispatch<SetStateAction<string>>;
  setValidationContext: Dispatch<SetStateAction<ValidationContext | null>>;
  setOrderValidationAttempted: Dispatch<SetStateAction<boolean>>;
  setArchiveConfirmOpen: Dispatch<SetStateAction<boolean>>;
  setNotQualifiedReason: Dispatch<
    SetStateAction<LeadFailureReasonDraft | null>
  >;
  setNotQualifiedError: Dispatch<SetStateAction<string>>;
  setProspectCandidates: Dispatch<
    SetStateAction<ProspectDuplicateCandidate[] | null>
  >;
  setProspectResolutionBusy: Dispatch<SetStateAction<boolean>>;
}

export function useWizardNavigation({
  leadId,
  createMode,
  lead,
  draft,
  step,
  order,
  isRepeatIntake,
  draftIsMinor,
  loading,
  busy,
  isBusy,
  conversionConfirmed,
  orderIssues,
  notQualifiedReason,
  documents,
  currentPatientEvidence,
  commercialDocuments,
  documentPreview,
  previewList,
  portalIntake,
  goToPayerLabel,
  tx,
  convertInFlightRef,
  stepNavigationInFlightRef,
  resumeConversionRef,
  ensureMasterDataReady,
  flushPayerAutosave,
  save,
  finishIntake,
  finishOrder,
  ensureCommercial,
  reload,
  refreshLeadState,
  ensureProspect,
  hydrateProspectClinical,
  persistMedicalDraft,
  settleProspectWaiters,
  openValidationIssue,
  openRepresentativeIdData,
  openOrDownloadDocument,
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
  setProspectCandidates,
  setProspectResolutionBusy,
}: UseWizardNavigationParams) {
  const convertRef = useRef<() => Promise<void>>(async () => undefined);

  async function convert() {
    if (!leadId) return;
    if (!conversionConfirmed) {
      setError(
        tx(
          "Подтвердите, что данные проверены и пациента можно создать",
          "Bestätigen Sie, dass die Daten geprüft wurden und der Patient angelegt werden kann",
        ),
      );
      return;
    }
    if (convertInFlightRef.current) return;
    if (orderIssues.length > 0) {
      setError("");
      setValidationContext({ kind: "order" });
      setOrderValidationAttempted(true);
      openValidationIssue(orderIssues[0]);
      return;
    }
    convertInFlightRef.current = true;
    await runWithFinally(
      async () => {
        const intakeDraft = await finishIntake("signing_release");
        if (!intakeDraft) return;
        if (!(await finishOrder("signing_release", intakeDraft))) return;
        setBusy("convert");
        await runWithErrorHandling(
          async () => {
            await ensureCommercial({}, true, intakeDraft);
            const result = await wizardConvertLead(leadId, true);
            if (isRepeatIntake && order?.id && onOrderCreated) {
              onOrderCreated(order.id);
            } else if (onConverted) {
              onConverted(result.patient_id);
            } else {
              onOpenChange(false);
            }
          },
          async (nextError) => {
            await reload(false);
            showWizardError(nextError);
          },
          () => {
            setBusy(null);
          },
        );
      },
      () => {
        convertInFlightRef.current = false;
      },
    );
  }

  useEffect(() => {
    convertRef.current = convert;
  });

  async function archiveLead() {
    if (!leadId) return;
    if (!(await flushPayerAutosave())) return;
    setBusy("archive");
    setError("");
    await runWithErrorHandling(
      async () => {
        await resolveFailedLead(leadId, {
          resolution: "archive",
          reason: lead?.failed_outcome?.reason?.trim() || "not_our_lead",
        });
        setArchiveConfirmOpen(false);
        if (onArchived) onArchived();
        else onOpenChange(false);
      },
      (nextError) => {
        showWizardError(nextError);
      },
      () => {
        setBusy(null);
      },
    );
  }

  function openNotQualified() {
    setNotQualifiedError("");
    setNotQualifiedReason(leadFailureReasonDraft(lead?.failed_outcome?.reason));
  }

  async function markNotQualified() {
    if (!leadId || !notQualifiedReason) return;
    if (!(await flushPayerAutosave())) return;
    const reason = leadFailureReasonValue(notQualifiedReason);
    if (!reason) {
      setNotQualifiedError(leadFailureReasonError(notQualifiedReason, tx) ?? "");
      return;
    }
    setBusy("not_qualified");
    setNotQualifiedError("");
    try {
      await updateLeadStatus(leadId, "not_qualified", reason);
    } catch (nextError) {
      setNotQualifiedError(errorText(nextError, tx));
      setBusy(null);
      return;
    }
    setNotQualifiedReason(null);
    await runWithFinally(
      async () => {
        try {
          await refreshLeadState();
        } catch (nextError) {
          setError(errorText(nextError, tx));
        }
      },
      () => {
        setBusy(null);
      },
    );
  }

  async function createLeadAndNavigate(target: StepId) {
    await runWithFinally(
      async () => {
        if (!ensureMasterDataReady()) return;
        if (await save(target)) setStep(target);
      },
      () => {
        stepNavigationInFlightRef.current = false;
      },
    );
  }

  async function prepareReleaseAndNavigate() {
    await runWithFinally(
      async () => {
        if (!leadId || !draft) return;
        if (!(await flushPayerAutosave())) return;
        setBusy("intake");
        if (!(await save("signing_release", false))) return;
        await refreshLeadState();
        setStep("signing_release");
      },
      () => {
        setBusy(null);
        stepNavigationInFlightRef.current = false;
      },
    );
  }

  async function navigateToStep(target: StepId) {
    if (
      target === step ||
      loading ||
      isBusy ||
      stepNavigationInFlightRef.current
    ) {
      return;
    }
    stepNavigationInFlightRef.current = true;
    await runWithErrorHandling(
      async () => {
        if (!(await flushPayerAutosave())) return;
        setError("");
        setValidationContext(null);
        setOrderValidationAttempted(false);
        if (!leadId && createMode) await createLeadAndNavigate(target);
        else if (target === "signing_release") await prepareReleaseAndNavigate();
        else setStep(target);
      },
      (nextError) => {
        showWizardError(nextError);
      },
      () => {
        stepNavigationInFlightRef.current = false;
      },
    );
  }

  function openReadinessReason(reason: string) {
    if (reason === "Lead must be qualified before conversion") {
      void finishIntake("signing_release");
      return;
    }
    openValidationIssue({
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
    });
  }

  const signatureErrorJump: WizardSignatureJump = (error) => {
    if (
      error instanceof ApiRequestError &&
      error.body?.error === "payer_gate_blocked"
    ) {
      const reasons = Array.isArray(error.body.reasons)
        ? error.body.reasons
        : [];
      if (reasons.length === 1 && reasons[0] === "client_order_signature_missing") {
        return null;
      }
      return {
        label: goToPayerLabel,
        onClick: () =>
          openValidationIssue({
            key: "payer-declaration",
            step: "payer_compliance",
            message: "",
            fieldId: PAYER_SECTION_ID,
          }),
      };
    }
    if (isGwgPayerSheetIncomplete(error)) {
      const fieldId =
        error instanceof ApiRequestError &&
        error.body?.scope === "payer_person"
          ? PAYER_ID_DATA_CARD_ID
          : PAYER_SECTION_ID;
      return {
        label: goToPayerLabel,
        onClick: () =>
          openValidationIssue({
            key: "payer-declaration",
            step: "payer_compliance",
            message: "",
            fieldId,
          }),
      };
    }
    if (riskGateRefusal(error)) {
      return {
        label: tx("Перейти к оценке риска", "Zur Risikobewertung"),
        onClick: () =>
          openValidationIssue({
            key: "risk-assessment",
            step: "payer_compliance",
            message: "",
            fieldId: RISK_ASSESSMENT_SECTION_ID,
          }),
      };
    }
    const slot = representativeDocumentSlot(error);
    const focus = representativeDocumentFocus(error);
    const representativeId =
      slot && slot !== "patient"
        ? (portalIntake?.representation?.representatives.find(
            (person) => person.slot === slot,
          )?.id ?? null)
        : null;
    if (slot === "patient" || representativeId) {
      return {
        label:
          focus === "authority" && representativeId
            ? tx(
                "Загрузить подтверждение полномочий",
                "Vertretungsnachweis hochladen",
              )
            : tx("Перейти к данным документа", "Zu den Ausweisdaten"),
        onClick: () =>
          openRepresentativeIdData(
            representativeId ?? "patient",
            representativeId ? focus : null,
          ),
      };
    }
    return null;
  };

  const cancelProspectCandidates = () => {
    setProspectCandidates(null);
    resumeConversionRef.current = false;
    settleProspectWaiters(false);
  };

  const attachProspectCandidate = (candidateId: string) => {
    void (async () => {
      if (!draft) return;
      setProspectResolutionBusy(true);
      setError("");
      await runWithErrorHandling(
        async () => {
          const subject = await ensureProspect(draft, {
            attachPatientId: candidateId,
          });
          await hydrateProspectClinical(subject.patientId, subject.caseId, draft);
          setProspectCandidates(null);
          settleProspectWaiters(true);
          await refreshLeadState().catch(() => null);
          if (resumeConversionRef.current) {
            resumeConversionRef.current = false;
            void convertRef.current();
          }
        },
        (nextError) => {
          showWizardError(nextError);
        },
        () => {
          setProspectResolutionBusy(false);
        },
      );
    })();
  };

  const forceCreateProspect = () => {
    void (async () => {
      if (!draft) return;
      setProspectResolutionBusy(true);
      setError("");
      await runWithErrorHandling(
        async () => {
          await ensureProspect(draft, { forceCreate: true });
          await persistMedicalDraft(draft);
          setProspectCandidates(null);
          settleProspectWaiters(true);
          if (resumeConversionRef.current) {
            resumeConversionRef.current = false;
            void convertRef.current();
          }
        },
        (nextError) => {
          showWizardError(nextError);
        },
        () => {
          setProspectResolutionBusy(false);
        },
      );
    })();
  };

  const previewedDocument = [...currentPatientEvidence, ...documents].find(
    (item) => item.id === documentPreview?.id,
  );
  const previewPageIndex =
    documentPreview && previewList
      ? previewList.findIndex((item) => item.id === documentPreview.id)
      : -1;
  const previewPage =
    previewList && previewPageIndex >= 0
      ? { index: previewPageIndex, total: previewList.length }
      : null;
  const pagePreview = (delta: number) => {
    if (!previewList || previewPageIndex < 0 || busy) return;
    const next =
      previewList[
        (previewPageIndex + delta + previewList.length) % previewList.length
      ];
    void openOrDownloadDocument(next, false, previewList);
  };
  const pagePreviewRef = useRef(pagePreview);
  useEffect(() => {
    pagePreviewRef.current = pagePreview;
  });
  const previewPageable = Boolean(previewPage);
  useEffect(() => {
    if (!previewPageable) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.isContentEditable ||
          ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
      ) {
        return;
      }
      event.preventDefault();
      pagePreviewRef.current(event.key === "ArrowLeft" ? -1 : 1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [previewPageable]);
  const previewCurrentVersion = Boolean(
    previewedDocument &&
      previewedDocument.is_latest_version !== false &&
      !wizardDocumentIsArchived(previewedDocument),
  );
  const previewComplianceKind = previewedDocument
    ? wizardDocumentComplianceKind(previewedDocument)
    : null;
  const previewDocumentSigned = Boolean(
    previewedDocument &&
      documentSignedFor(previewedDocument, previewComplianceKind),
  );

  return {
    convert,
    archiveLead,
    openNotQualified,
    markNotQualified,
    navigateToStep,
    openReadinessReason,
    signatureErrorJump,
    cancelProspectCandidates,
    attachProspectCandidate,
    forceCreateProspect,
    previewedDocument,
    previewPage,
    pagePreview,
    previewCurrentVersion,
    previewComplianceKind,
    previewDocumentSigned,
  };
}
