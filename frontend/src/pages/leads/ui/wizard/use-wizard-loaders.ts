import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";

import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import type { LeadDetailRecord } from "../../model/types";
import { moneyInputText } from "@/lib/money";
import {
  useDebouncedRealtimeSubscription,
  useRealtimeSubscription,
} from "@/lib/realtime";
import { NEW_LEAD_COUNTER_REFRESH_EVENT } from "@/lib/use-nav-counters";
import { fetchCaseDetail, fetchCases } from "@/pages/cases/data/case-api";
import { fetchQuotes } from "@/pages/contracts/data/contracts-api";
import type { ContractItem, QuoteItem } from "@/pages/contracts/model/types";
import { fetchDocuments } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import { createOrder, fetchOrder, fetchOrders } from "@/pages/orders/data/order-api";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import type { Leistung, OrderSummary } from "@/pages/orders/model/types";
import type { PatientClinicalProfile } from "@/pages/patients/data/patient-clinical";
import type { PatientDetail } from "@/pages/patients/model/list-model";
import { isSanctionsGateError } from "@/pages/sanctions/model";

import {
  fetchLeadDetail,
  importLeadAttachments,
  updateLeadStatus,
  type LeadAttachmentImportRefusal,
} from "../../data/leads-api";
import { runWithErrorHandling } from "../../model/async-runner";
import { patientDeclarationLeadId } from "../../model/lead-payer";
import {
  LEAD_PURGED_EVENT,
  LEAD_TIME_REFRESH_EVENTS,
  isLeadPurgedEvent,
  touchesLeadTimeState,
} from "../../model/lead-time-events";
import {
  storedTrustedContactDrafts,
  trustedContactsPayload,
  type TrustedContactPayload,
} from "../../model/lead-trusted-contacts";
import {
  localDeadline,
  preferPersistedCommercialLines,
  storedCommercialDraftFromLead,
} from "../../model/lead-wizard-commercial-helpers";
import {
  addConvertedLeadOrderDocuments,
  autosaveSnapshotSignature,
  draftFromLead,
  errorText,
  fetchWizardContracts,
  isConvertedLead,
} from "../../model/lead-wizard-helpers";
import {
  initialOrderDocsSubtab,
  type OrderDocsSubtab,
} from "../../model/lead-wizard-steps";
import {
  recordFromUnknown,
  type AutosaveStatus,
  type CaseListItem,
  type CommercialFlagKey,
  type Draft,
  type MasterFieldKey,
  type StepId,
  type Tx,
  type ValidationContext,
  type WizardDocumentPreview,
} from "../../model/lead-wizard-types";
import { isMinor } from "../../model/lead-wizard.model";
import { SANCTIONS_CONFIRMED_REASON } from "../../model/leads-model";
import type { NewestLoadGuard } from "../../model/newest-load-guard";
import { useLeadPayerDeclaration } from "../../model/use-lead-payer-declaration";

export interface UseWizardLoadersParams {
  open: boolean;
  leadId: string | null;
  lead: LeadDetailRecord | null;
  existingPatient: PatientDetail | null;
  isRepeatIntake: boolean;
  repeatPatientId: string | null;
  tx: Tx;
  refreshPatientReview: () => Promise<unknown>;
  loadPatientClinical: (patientId: string) => Promise<PatientClinicalProfile>;
  hydrateClinicalDraft: (
    value: Draft,
    profile: PatientClinicalProfile,
    caseId: string,
  ) => Draft;
  hydratedRef: MutableRefObject<string | null>;
  currentStepRef: MutableRefObject<StepId>;
  reloadVersionRef: MutableRefObject<number>;
  stateLoadVersionRef: MutableRefObject<number>;
  leadLoadGuardRef: MutableRefObject<NewestLoadGuard>;
  commercialFlagRequestVersionRef: MutableRefObject<
    Record<CommercialFlagKey, number>
  >;
  orderBootstrapRefusedRef: MutableRefObject<string | null>;
  wizardStateBaseRef: MutableRefObject<Record<string, unknown>>;
  currentAutosaveSignatureRef: MutableRefObject<string>;
  lastSavedAutosaveSignatureRef: MutableRefObject<string>;
  lastPersistedLeadIdRef: MutableRefObject<string | null>;
  lastSentTrustedContactsRef: MutableRefObject<TrustedContactPayload[] | null>;
  savedMinorRef: MutableRefObject<boolean>;
  caseIdRef: MutableRefObject<string | null>;
  prospectPatientIdRef: MutableRefObject<string | null>;
  prospectMergeOnlyRef: MutableRefObject<boolean>;
  clinicalLoadFailedRef: MutableRefObject<boolean>;
  replaceDocumentPreview: (nextPreview: WizardDocumentPreview | null) => void;
  showWizardError: (nextError: unknown) => void;
  setLead: Dispatch<SetStateAction<LeadDetailRecord | null>>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setDocuments: Dispatch<SetStateAction<DocumentItem[]>>;
  setAttachmentImportRefused: Dispatch<
    SetStateAction<LeadAttachmentImportRefusal[]>
  >;
  setCases: Dispatch<SetStateAction<CaseListItem[]>>;
  setContracts: Dispatch<SetStateAction<ContractItem[]>>;
  setOrders: Dispatch<SetStateAction<OrderSummary[]>>;
  setQuotes: Dispatch<SetStateAction<QuoteItem[]>>;
  setLines: Dispatch<SetStateAction<ServiceLine[]>>;
  setPersistedOrderLeistungen: Dispatch<SetStateAction<Leistung[] | undefined>>;
  setPrepayment: Dispatch<SetStateAction<boolean>>;
  setPrepaymentAmount: Dispatch<SetStateAction<string>>;
  setPrepaymentDeadline: Dispatch<SetStateAction<string>>;
  setSignedPatient: Dispatch<SetStateAction<boolean>>;
  setSignedAgency: Dispatch<SetStateAction<boolean>>;
  setPaidAmount: Dispatch<SetStateAction<string>>;
  setLoading: Dispatch<SetStateAction<boolean>>;
  setError: Dispatch<SetStateAction<string>>;
  setValidationContext: Dispatch<SetStateAction<ValidationContext | null>>;
  setClinicalLoadFailed: Dispatch<SetStateAction<boolean>>;
  setTrustedContactsBase: Dispatch<SetStateAction<TrustedContactPayload[]>>;
  setInitialServiceOptions: Dispatch<SetStateAction<string[]>>;
  setStep: Dispatch<SetStateAction<StepId>>;
  setOrderDocsSubtab: Dispatch<SetStateAction<OrderDocsSubtab>>;
  setTouchedMasterFields: Dispatch<SetStateAction<Set<MasterFieldKey>>>;
  setMasterValidationAttempted: Dispatch<SetStateAction<boolean>>;
  setServerMasterError: Dispatch<
    SetStateAction<{ field: MasterFieldKey; message: string } | null>
  >;
  setBirthDateEntryError: Dispatch<SetStateAction<string | null>>;
  setOrderValidationAttempted: Dispatch<SetStateAction<boolean>>;
  setAutosaveError: Dispatch<SetStateAction<string>>;
  setAutosaveStatus: Dispatch<SetStateAction<AutosaveStatus>>;
  setPurgedByRetention: Dispatch<SetStateAction<boolean>>;
}

export function useWizardLoaders({
  open,
  leadId,
  lead,
  existingPatient,
  isRepeatIntake,
  repeatPatientId,
  tx,
  refreshPatientReview,
  loadPatientClinical,
  hydrateClinicalDraft,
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
  caseIdRef,
  prospectPatientIdRef,
  prospectMergeOnlyRef,
  clinicalLoadFailedRef,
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
  setClinicalLoadFailed,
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
}: UseWizardLoadersParams) {
  const convertedPatientId = open ? (lead?.converted_patient_id ?? null) : null;
  const [convertedPatientState, setConvertedPatientState] = useState<{
    id: string;
    name: string;
    number: string;
  } | null>(null);

  useEffect(() => {
    if (!convertedPatientId) return;
    let cancelled = false;
    void apiFetch<PatientDetail>(
      `/patients/${encodeURIComponent(convertedPatientId)}`,
    )
      .then((patient) => {
        if (cancelled) return;
        setConvertedPatientState({
          id: convertedPatientId,
          name: [patient.first_name, patient.last_name]
            .filter(Boolean)
            .join(" "),
          number: patient.patient_id ?? "",
        });
      })
      .catch(() => {
        if (!cancelled) {
          setConvertedPatientState({
            id: convertedPatientId,
            name: "",
            number: "",
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [convertedPatientId]);

  const convertedPatient =
    convertedPatientId && convertedPatientState?.id === convertedPatientId
      ? convertedPatientState
      : null;

  const knownRepeatPayerLeadId = useMemo(
    () => (isRepeatIntake ? patientDeclarationLeadId(existingPatient) : null),
    [existingPatient, isRepeatIntake],
  );
  const [fetchedRepeatPayerLead, setFetchedRepeatPayerLead] = useState<{
    patientId: string;
    leadId: string | null;
  } | null>(null);

  useEffect(() => {
    if (!open || !isRepeatIntake || !repeatPatientId || knownRepeatPayerLeadId) {
      return;
    }
    let active = true;
    void apiFetch<PatientDetail>(`/patients/${repeatPatientId}`)
      .then((patient) => {
        if (active) {
          setFetchedRepeatPayerLead({
            patientId: repeatPatientId,
            leadId: patientDeclarationLeadId(patient),
          });
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [isRepeatIntake, knownRepeatPayerLeadId, open, repeatPatientId]);

  const repeatPayerLeadId =
    knownRepeatPayerLeadId ??
    (fetchedRepeatPayerLead?.patientId === repeatPatientId
      ? fetchedRepeatPayerLead.leadId
      : null);
  const previousPayer = useLeadPayerDeclaration(
    open && repeatPayerLeadId && repeatPayerLeadId !== leadId
      ? repeatPayerLeadId
      : null,
  );
  const payerPrefill = isRepeatIntake
    ? (previousPayer.data?.declaration ?? null)
    : null;

  const reload = useCallback(
    async (
      hydrateDraft: boolean,
      hydrateCommercial = false,
      readOnly = false,
      keepStep = false,
    ) => {
      if (!leadId) return;
      const reloadVersion = reloadVersionRef.current + 1;
      reloadVersionRef.current = reloadVersion;
      stateLoadVersionRef.current += 1;
      const leadTicket = leadLoadGuardRef.current.begin();
      const isCurrentReload = () => reloadVersionRef.current === reloadVersion;
      const commercialVersions = { ...commercialFlagRequestVersionRef.current };
      setLoading(true);
      setError("");
      setValidationContext(null);
      replaceDocumentPreview(null);
      return runWithErrorHandling(
        async () => {
        const leadPromise = fetchLeadDetail(leadId);
        const initialDocumentsPromise = fetchDocuments(
          "/documents?lead_id=" +
            encodeURIComponent(leadId) +
            "&include_archived_versions=true",
        ).catch(() => []);
        const documentsPromise = leadPromise.then(async (nextLead) => {
          let attachmentImportError: unknown = null;
          let refused: LeadAttachmentImportRefusal[] = [];
          let nextDocuments = await initialDocumentsPromise;
          if (
            !readOnly &&
            !isConvertedLead(nextLead) &&
            nextLead.attachments?.some(
              (attachment) =>
                !attachment.imported_at && !attachment.import_refused_at,
            )
          ) {
            await runWithErrorHandling(
              async () => {
                const imported = await importLeadAttachments(leadId);
                refused = imported?.refused ?? [];
                nextDocuments = await fetchDocuments(
                  "/documents?lead_id=" +
                    encodeURIComponent(leadId) +
                    "&include_archived_versions=true",
                ).catch(() => nextDocuments);
              },
              (nextError) => {
                attachmentImportError = nextError;
              },
            );
          }
          if (isConvertedLead(nextLead)) {
            nextDocuments = await addConvertedLeadOrderDocuments(
              leadId,
              nextDocuments,
            );
          }
          return { attachmentImportError, documents: nextDocuments, refused };
        });
        const leadOrdersPath = "/orders?lead_id=" + encodeURIComponent(leadId);
        const ordersPromise = Promise.all([
          leadPromise,
          fetchOrders(leadOrdersPath).catch(() => []),
        ]).then(async ([orderLead, existingOrders]) => {
          if (
            readOnly ||
            existingOrders.length > 0 ||
            !["new", "in_progress", "qualified"].includes(
              orderLead.qualification_status,
            ) ||
            (orderLead.readiness?.blocking_reasons ?? []).includes(
              SANCTIONS_CONFIRMED_REASON,
            ) ||
            orderBootstrapRefusedRef.current === leadId
          ) {
            return { bootstrapError: null, orders: existingOrders };
          }
          try {
            await createOrder({ source_lead_id: leadId });
            return {
              bootstrapError: null,
              orders: await fetchOrders(leadOrdersPath),
            };
          } catch (bootstrapError) {
            if (isSanctionsGateError(bootstrapError)) {
              orderBootstrapRefusedRef.current = leadId;
              return { bootstrapError: null, orders: existingOrders };
            }
            return { bootstrapError, orders: existingOrders };
          }
        });

        const [
          nextLead,
          nextDocumentState,
          nextCases,
          nextContracts,
          nextOrderState,
          nextQuotes,
        ] = await Promise.all([
          leadPromise,
          documentsPromise,
          fetchCases("/cases?lead_id=" + encodeURIComponent(leadId)).catch(
            () => [],
          ),
          leadPromise.then(fetchWizardContracts).catch(() => []),
          ordersPromise,
          fetchQuotes("/quotes?lead_id=" + encodeURIComponent(leadId)).catch(
            () => [],
          ),
        ]);
        if (!isCurrentReload()) return;
        const nextOrders = nextOrderState.orders;
        setDocuments(nextDocumentState.documents);
        setAttachmentImportRefused(nextDocumentState.refused);
        if (nextDocumentState.attachmentImportError) {
          setError(
            `${tx("Не удалось импортировать файлы опросника", "Fragebogendateien konnten nicht importiert werden")}: ${errorText(nextDocumentState.attachmentImportError, tx)}`,
          );
        }
        if (nextOrderState.bootstrapError) {
          const foreignOrder =
            nextOrderState.bootstrapError instanceof ApiRequestError &&
            nextOrderState.bootstrapError.code ===
              "lead_order_of_another_manager";
          setError(
            foreignOrder
              ? tx(
                  "Заказ этого обращения ведёт другой менеджер: услуги и смета вам недоступны.",
                  "Den Auftrag dieser Anfrage führt ein anderer Patientenmanager: Leistungen und KV sind für Sie nicht zugänglich.",
                )
              : `${tx("Не удалось создать заказ для лида", "Auftrag für den Lead konnte nicht erstellt werden")}: ${errorText(nextOrderState.bootstrapError, tx)}`,
          );
        }
        const nextOrder = nextOrders[0] ?? null;
        const prospectId =
          nextLead.intake_model === "patient_first"
            ? nextLead.prospect_patient_id
            : null;
        const prospectCaseId =
          nextLead.intake_model === "patient_first"
            ? nextLead.prospect_case_id
            : null;
        const nextCase = prospectCaseId
          ? ({ id: prospectCaseId } as CaseListItem)
          : (nextCases[0] as CaseListItem | undefined);
        let clinicalLoadFailed = false;
        const [nextCaseDetail, nextOrderDetail, prospectClinical] =
          await Promise.all([
            nextCase && hydrateDraft
              ? fetchCaseDetail(nextCase.id).catch(() => null)
              : Promise.resolve(null),
            nextOrder && (hydrateDraft || hydrateCommercial)
              ? fetchOrder(nextOrder.id).catch(() => null)
              : Promise.resolve(null),
            prospectId && hydrateDraft
              ? loadPatientClinical(prospectId).catch(() => {
                  clinicalLoadFailed = true;
                  return null;
                })
              : Promise.resolve(null),
          ]);
        if (!isCurrentReload()) return;
        if (hydrateDraft) {
          clinicalLoadFailedRef.current = clinicalLoadFailed;
          setClinicalLoadFailed(clinicalLoadFailed);
        }
        const paymentQuote = nextOrder
          ? nextQuotes.find((item) => item.order_id === nextOrder.id)
          : nextQuotes[0];
        const storedCommercialDraft = storedCommercialDraftFromLead(nextLead);
        const storedLeadDraft = draftFromLead(nextLead);
        const leadDraft: Draft = {
          ...storedLeadDraft,
          programDateFrom:
            storedLeadDraft.programDateFrom || nextOrder?.date_from || "",
          programDateTo:
            storedLeadDraft.programDateTo || nextOrder?.date_to || "",
        };
        const caseDraft: Draft = {
          ...leadDraft,
          concern: nextCaseDetail?.hauptanfragegrund || leadDraft.concern,
          referrer: nextCaseDetail?.zuweiser || leadDraft.referrer,
        };
        prospectMergeOnlyRef.current =
          nextLead.prospect_patient_lifecycle === "active" ||
          nextLead.prospect_patient_lifecycle === "inactive";
        const leadOwnNarrative =
          Object.keys(
            recordFromUnknown(
              recordFromUnknown(nextLead.wizard_state?.["clinical_draft"])[
                "narrative"
              ],
            ),
          ).length > 0;
        const recordDraft =
          prospectClinical?.narrative && !leadOwnNarrative
            ? { ...caseDraft, narrative: null }
            : caseDraft;
        const nextDraft =
          prospectClinical && prospectCaseId
            ? hydrateClinicalDraft(recordDraft, prospectClinical, prospectCaseId)
            : caseDraft;
        const nextStep: StepId =
          keepStep && hydratedRef.current === leadId
            ? currentStepRef.current
            : "client";
        const nextLines = preferPersistedCommercialLines(
          storedCommercialDraft?.lines ?? [],
          nextOrderDetail?.leistungen,
          storedCommercialDraft?.savedAt ?? null,
          nextOrderDetail?.updated_at ?? null,
        );
        const nextPrepayment = nextOrder
          ? Boolean(nextOrder.prepayment_required)
          : (storedCommercialDraft?.prepayment ?? false);
        const nextPrepaymentAmount =
          nextOrder?.prepayment_amount != null
            ? moneyInputText(nextOrder.prepayment_amount)
            : storedCommercialDraft?.prepaymentAmount ||
              (nextPrepayment && paymentQuote
                ? moneyInputText(paymentQuote.total_gross)
                : "");
        const nextPaidAmount = paymentQuote
          ? String(paymentQuote.paid_amount ?? "")
          : "";

        if (leadLoadGuardRef.current.claim(leadTicket)) setLead(nextLead);
        setCases(nextCase ? [nextCase] : (nextCases as CaseListItem[]));
        caseIdRef.current = nextCase?.id ?? null;
        prospectPatientIdRef.current = prospectId ?? null;
        prospectMergeOnlyRef.current =
          nextLead.prospect_patient_lifecycle === "active" ||
          nextLead.prospect_patient_lifecycle === "inactive";
        setContracts(nextContracts);
        setOrders(nextOrders);
        setQuotes(nextQuotes);
        wizardStateBaseRef.current = nextLead.wizard_state ?? {};
        if (hydrateDraft || hydratedRef.current !== leadId) {
          hydratedRef.current = leadId;
          lastPersistedLeadIdRef.current = leadId;
          setDraft(nextDraft);
          setTrustedContactsBase(
            trustedContactsPayload(
              storedTrustedContactDrafts(
                nextLead.trusted_contacts,
                nextDraft.trustedContacts,
              ),
            ),
          );
          lastSentTrustedContactsRef.current = null;
          savedMinorRef.current = isMinor(nextDraft.birthDate, new Date());
          setInitialServiceOptions(nextDraft.serviceNeeds);
          setStep(nextStep);
          if (!keepStep) {
            setOrderDocsSubtab(
              initialOrderDocsSubtab(nextLead.wizard_state?.["step"]),
            );
          }
          setTouchedMasterFields(new Set());
          setMasterValidationAttempted(false);
          setServerMasterError(null);
          setBirthDateEntryError(null);
          setOrderValidationAttempted(false);
          setValidationContext(null);
        }
        if (hydrateDraft || hydrateCommercial) {
          setLines(nextLines);
          setPersistedOrderLeistungen(nextOrderDetail?.leistungen);
          if (
            commercialVersions.prepayment_required ===
            commercialFlagRequestVersionRef.current.prepayment_required
          ) {
            setPrepayment(nextPrepayment);
          }
          if (
            commercialVersions.prepayment_amount ===
            commercialFlagRequestVersionRef.current.prepayment_amount
          ) {
            setPrepaymentAmount(nextPrepaymentAmount);
          }
          if (
            commercialVersions.prepayment_due_at ===
            commercialFlagRequestVersionRef.current.prepayment_due_at
          ) {
            setPrepaymentDeadline(localDeadline(nextOrder?.prepayment_due_at));
          }
          if (
            commercialVersions.signed_patient ===
            commercialFlagRequestVersionRef.current.signed_patient
          ) {
            setSignedPatient(Boolean(nextOrder?.signed_patient));
          }
          if (
            commercialVersions.signed_agency ===
            commercialFlagRequestVersionRef.current.signed_agency
          ) {
            setSignedAgency(Boolean(nextOrder?.signed_agency));
          }
          setPaidAmount(nextPaidAmount);
        }
        if (hydrateDraft) {
          const signature = autosaveSnapshotSignature({
            draft: nextDraft,
            lines: nextLines,
            paidAmount: nextPaidAmount,
            prepayment: nextPrepayment,
            prepaymentAmount: nextPrepaymentAmount,
            step: nextStep,
          });
          currentAutosaveSignatureRef.current = signature;
          lastSavedAutosaveSignatureRef.current = signature;
          setAutosaveError("");
          setAutosaveStatus("saved");
        }
        return nextLead;
        },
        (nextError) => {
          if (isCurrentReload()) showWizardError(nextError);
          return undefined;
        },
        () => {
          if (isCurrentReload()) setLoading(false);
        },
      );
    },
    [
      caseIdRef,
      clinicalLoadFailedRef,
      commercialFlagRequestVersionRef,
      currentAutosaveSignatureRef,
      currentStepRef,
      hydrateClinicalDraft,
      hydratedRef,
      lastPersistedLeadIdRef,
      lastSavedAutosaveSignatureRef,
      lastSentTrustedContactsRef,
      leadId,
      leadLoadGuardRef,
      loadPatientClinical,
      orderBootstrapRefusedRef,
      prospectMergeOnlyRef,
      prospectPatientIdRef,
      reloadVersionRef,
      replaceDocumentPreview,
      savedMinorRef,
      setAttachmentImportRefused,
      setAutosaveError,
      setAutosaveStatus,
      setBirthDateEntryError,
      setCases,
      setClinicalLoadFailed,
      setContracts,
      setDocuments,
      setDraft,
      setError,
      setInitialServiceOptions,
      setLead,
      setLines,
      setLoading,
      setMasterValidationAttempted,
      setOrderDocsSubtab,
      setOrderValidationAttempted,
      setOrders,
      setPaidAmount,
      setPersistedOrderLeistungen,
      setPrepayment,
      setPrepaymentAmount,
      setPrepaymentDeadline,
      setQuotes,
      setServerMasterError,
      setSignedAgency,
      setSignedPatient,
      setStep,
      setTouchedMasterFields,
      setTrustedContactsBase,
      setValidationContext,
      showWizardError,
      stateLoadVersionRef,
      tx,
      wizardStateBaseRef,
    ],
  );

  const refreshLeadState = useCallback(async () => {
    if (!leadId) return null;
    const ticket = leadLoadGuardRef.current.begin();
    const nextLead = await fetchLeadDetail(leadId);
    if (hydratedRef.current === leadId && leadLoadGuardRef.current.claim(ticket)) {
      setLead(nextLead);
    }
    return nextLead;
  }, [hydratedRef, leadId, leadLoadGuardRef, setLead]);

  const refreshDocumentsState = useCallback(async () => {
    if (!leadId) return;
    const loadVersion = ++stateLoadVersionRef.current;
    const leadTicket = leadLoadGuardRef.current.begin();
    const commercialVersions = { ...commercialFlagRequestVersionRef.current };
    const leadPromise = fetchLeadDetail(leadId);
    const documentsPromise = fetchDocuments(
      "/documents?lead_id=" +
        encodeURIComponent(leadId) +
        "&include_archived_versions=true",
    );
    const ordersPromise = fetchOrders(
      "/orders?lead_id=" + encodeURIComponent(leadId),
    ).catch(() => null);
    const resolvedDocumentsPromise = Promise.all([
      leadPromise,
      documentsPromise,
      ordersPromise,
    ]).then(([nextLead, leadDocuments, nextOrders]) =>
      isConvertedLead(nextLead)
        ? addConvertedLeadOrderDocuments(leadId, leadDocuments, nextOrders)
        : leadDocuments,
    );
    const [nextLead, nextDocuments, nextOrders, nextContracts] =
      await Promise.all([
        leadPromise,
        resolvedDocumentsPromise,
        ordersPromise,
        leadPromise.then(fetchWizardContracts).catch(() => null),
        refreshPatientReview(),
      ]);
    if (hydratedRef.current !== leadId) return;
    if (stateLoadVersionRef.current !== loadVersion) return;
    if (leadLoadGuardRef.current.claim(leadTicket)) setLead(nextLead);
    setDocuments(nextDocuments);
    if (nextContracts) setContracts(nextContracts);
    if (nextOrders) {
      setOrders(nextOrders);
      const nextOrder = nextOrders[0] ?? null;
      if (
        commercialVersions.signed_patient ===
        commercialFlagRequestVersionRef.current.signed_patient
      ) {
        setSignedPatient(Boolean(nextOrder?.signed_patient));
      }
      if (
        commercialVersions.signed_agency ===
        commercialFlagRequestVersionRef.current.signed_agency
      ) {
        setSignedAgency(Boolean(nextOrder?.signed_agency));
      }
    }
  }, [
    commercialFlagRequestVersionRef,
    hydratedRef,
    leadId,
    leadLoadGuardRef,
    refreshPatientReview,
    setContracts,
    setDocuments,
    setLead,
    setOrders,
    setSignedAgency,
    setSignedPatient,
    stateLoadVersionRef,
  ]);

  const refreshCommercialState = useCallback(async () => {
    if (!leadId) return [];
    const targetLeadId = leadId;
    const loadVersion = ++stateLoadVersionRef.current;
    const leadTicket = leadLoadGuardRef.current.begin();
    const signatureVersions = { ...commercialFlagRequestVersionRef.current };
    const leadPromise = fetchLeadDetail(targetLeadId);
    const documentsPromise = fetchDocuments(
      `/documents?lead_id=${encodeURIComponent(targetLeadId)}&include_archived_versions=true`,
    );
    const ordersPromise = fetchOrders(
      `/orders?lead_id=${encodeURIComponent(targetLeadId)}`,
    );
    const resolvedDocumentsPromise = Promise.all([
      leadPromise,
      documentsPromise,
      ordersPromise,
    ]).then(([nextLead, leadDocuments, nextOrders]) =>
      isConvertedLead(nextLead)
        ? addConvertedLeadOrderDocuments(
            targetLeadId,
            leadDocuments,
            nextOrders,
          )
        : leadDocuments,
    );
    const [nextLead, nextDocuments, nextContracts, nextOrders, nextQuotes] =
      await Promise.all([
        leadPromise,
        resolvedDocumentsPromise,
        leadPromise.then(fetchWizardContracts),
        ordersPromise,
        fetchQuotes(`/quotes?lead_id=${encodeURIComponent(targetLeadId)}`),
      ]);
    if (hydratedRef.current !== targetLeadId) return [];
    if (stateLoadVersionRef.current !== loadVersion) return nextDocuments;
    if (leadLoadGuardRef.current.claim(leadTicket)) setLead(nextLead);
    setDocuments(nextDocuments);
    setContracts(nextContracts);
    setOrders(nextOrders);
    setQuotes(nextQuotes);
    const nextOrder = nextOrders[0];
    const nextOrderId = nextOrder?.id;
    if (prospectMergeOnlyRef.current && nextOrder) {
      if (
        signatureVersions.signed_patient ===
        commercialFlagRequestVersionRef.current.signed_patient
      ) {
        setSignedPatient(Boolean(nextOrder.signed_patient));
      }
      if (
        signatureVersions.signed_agency ===
        commercialFlagRequestVersionRef.current.signed_agency
      ) {
        setSignedAgency(Boolean(nextOrder.signed_agency));
      }
    }
    if (nextOrder) {
      if (
        signatureVersions.prepayment_required ===
        commercialFlagRequestVersionRef.current.prepayment_required
      ) {
        setPrepayment(Boolean(nextOrder.prepayment_required));
      }
      if (
        signatureVersions.prepayment_amount ===
        commercialFlagRequestVersionRef.current.prepayment_amount
      ) {
        setPrepaymentAmount(moneyInputText(nextOrder.prepayment_amount));
      }
      if (
        signatureVersions.prepayment_due_at ===
        commercialFlagRequestVersionRef.current.prepayment_due_at
      ) {
        setPrepaymentDeadline(localDeadline(nextOrder.prepayment_due_at));
      }
    }
    const nextQuote = nextQuotes.find(
      (item) => !nextOrderId || item.order_id === nextOrderId,
    );
    setPaidAmount(nextQuote ? String(nextQuote.paid_amount ?? "") : "");
    return nextDocuments;
  }, [
    commercialFlagRequestVersionRef,
    hydratedRef,
    leadId,
    leadLoadGuardRef,
    prospectMergeOnlyRef,
    setContracts,
    setDocuments,
    setLead,
    setOrders,
    setPaidAmount,
    setPrepayment,
    setPrepaymentAmount,
    setPrepaymentDeadline,
    setQuotes,
    setSignedAgency,
    setSignedPatient,
    stateLoadVersionRef,
  ]);

  useDebouncedRealtimeSubscription(
    ["lead.payment_status_changed"],
    (_event, events) => {
      if (!open || !leadId || !events.some((event) => event.entity_id === leadId)) {
        return;
      }
      clearApiCache("/quotes");
      clearApiCache("/orders");
      clearApiCache(`/leads/${leadId}`);
      void refreshCommercialState().catch(() => undefined);
    },
    250,
  );

  useRealtimeSubscription([LEAD_PURGED_EVENT], (event) => {
    if (open && isLeadPurgedEvent(event, leadId)) setPurgedByRetention(true);
  });

  useDebouncedRealtimeSubscription(
    LEAD_TIME_REFRESH_EVENTS,
    (_event, events) => {
      if (!open || !leadId || !touchesLeadTimeState(events, leadId)) return;
      clearApiCache(`/leads/${leadId}`);
      void refreshLeadState().catch(() => undefined);
    },
    250,
  );

  useEffect(() => {
    if (!open || !leadId) return;
    void reload(hydratedRef.current !== leadId);
  }, [hydratedRef, leadId, open, reload]);

  const promotedInProgressRef = useRef<string | null>(null);
  useEffect(() => {
    if (!open || !leadId || lead?.qualification_status !== "new") return;
    if (promotedInProgressRef.current === leadId) return;
    promotedInProgressRef.current = leadId;
    void updateLeadStatus(leadId, "in_progress")
      .then(() => {
        window.dispatchEvent(new Event(NEW_LEAD_COUNTER_REFRESH_EVENT));
        return refreshLeadState();
      })
      .catch(() => undefined);
  }, [open, leadId, lead?.qualification_status, refreshLeadState]);

  return {
    convertedPatient,
    payerPrefill,
    previousPayer,
    reload,
    refreshLeadState,
    refreshDocumentsState,
    refreshCommercialState,
  };
}
