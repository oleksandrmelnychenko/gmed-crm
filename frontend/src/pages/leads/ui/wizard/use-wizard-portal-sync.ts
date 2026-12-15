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

import { clearApiCache } from "@/lib/api";
import type { LeadDetailRecord } from "../../model/types";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { StepId as ClientFormStepId } from "@/pages/patient-lead/lead-request-steps";

import { saveLeadParentBillingRole } from "../../data/lead-payer-api";
import {
  updateLeadRepresentativeDetails,
  type RepresentativeDetails,
} from "../../data/lead-representation-api";
import {
  saveRepresentativeIdentityDocumentData,
  type IdentityDocumentDataInput,
} from "../../data/lead-risk-api";
import {
  checkLeadContactEmail,
  fetchLeadDetail,
  type ContactEmailLoginOwner,
} from "../../data/leads-api";
import { CLIENT_FORM_SERVICE_DRAFT_KEYS } from "../../model/lead-client-form-steps";
import {
  PORTAL_FIELD_BY_DRAFT_KEY,
  mergePatientUpdates,
} from "../../model/lead-portal-intake";
import { pendingRepresentativeDetailsReady } from "../../model/lead-representative-details";
import {
  leadSelfDisclosureAvailable,
  leadSelfDisclosureRequirement,
  leadSelfDisclosureSourceNote,
  leadSelfDisclosureUnavailableHint,
} from "../../model/lead-self-disclosure";
import {
  createContactEmailLoginCheck,
  mergeTrustedContacts,
  storedTrustedContactDrafts,
  trustedContactsPayload,
  type TrustedContactPayload,
} from "../../model/lead-trusted-contacts";
import { draftFromLead, errorText } from "../../model/lead-wizard-helpers";
import type {
  Draft,
  StepId,
  TrustedContactDraft,
  Tx,
} from "../../model/lead-wizard-types";
import {
  parentBillingRoleBody,
  parentBillingRoleErrorText,
  representativeCountsForRisk,
  type ParentBillingRole,
} from "../../model/parent-billing-role";
import type { NewestLoadGuard } from "../../model/newest-load-guard";
import { useLeadIdentificationStatus } from "../../model/use-lead-identification-status";
import type { useLeadPayerDeclaration } from "../../model/use-lead-payer-declaration";
import type { useLeadPayerLink } from "../../model/use-lead-payer-link";
import { useLeadRiskAssessment } from "../../model/use-lead-risk-assessment";
import { useLeadStep1Portal } from "../../model/use-lead-step1-portal";

export interface UseWizardPortalSyncParams {
  open: boolean;
  leadId: string | null;
  lead: LeadDetailRecord | null;
  leadConverted: boolean;
  step: StepId;
  documents: DocumentItem[];
  payer: ReturnType<typeof useLeadPayerDeclaration>;
  payerLink: ReturnType<typeof useLeadPayerLink>;
  reloadEnhancedCheck: () => Promise<unknown>;
  canEditPayerLink: boolean;
  representationVersion: number;
  autosaveSettled: boolean;
  pendingRepresentativeDetailsVersion: number;
  pendingBillingRolesVersion: number;
  trustedContactEditor: TrustedContactDraft | null;
  trustedContactsBase: TrustedContactPayload[];
  tx: Tx;
  hydratedRef: MutableRefObject<string | null>;
  saveQueueRef: MutableRefObject<Promise<void>>;
  flushLeadAutosaveRef: MutableRefObject<() => Promise<void>>;
  leadLoadGuardRef: MutableRefObject<NewestLoadGuard>;
  trustedContactsBaseRef: MutableRefObject<TrustedContactPayload[]>;
  lastSentTrustedContactsRef: MutableRefObject<TrustedContactPayload[] | null>;
  wizardStateBaseRef: MutableRefObject<Record<string, unknown>>;
  pendingRepresentativeDetailsRef: MutableRefObject<
    Map<string, RepresentativeDetails>
  >;
  pendingRepresentativeDocumentsRef: MutableRefObject<
    Map<string, IdentityDocumentDataInput>
  >;
  pendingBillingRolesRef: MutableRefObject<Map<string, ParentBillingRole>>;
  refreshLeadState: () => Promise<LeadDetailRecord | null>;
  refreshDocumentsState: () => Promise<void>;
  setLead: Dispatch<SetStateAction<LeadDetailRecord | null>>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setTrustedContactsBase: Dispatch<SetStateAction<TrustedContactPayload[]>>;
  setPendingRepresentativeCitizenships: Dispatch<
    SetStateAction<Map<string, readonly string[]>>
  >;
  setServerContactError: Dispatch<
    SetStateAction<{ contactId: string; message: string } | null>
  >;
  setError: Dispatch<SetStateAction<string>>;
}

export function useWizardPortalSync({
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
  refreshLeadState,
  refreshDocumentsState,
  setLead,
  setDraft,
  setTrustedContactsBase,
  setPendingRepresentativeCitizenships,
  setServerContactError,
  setError,
}: UseWizardPortalSyncParams) {
  const [trustedContactLoginOwnerState, setTrustedContactLoginOwnerState] =
    useState<{
      leadId: string;
      editorId: string;
      owner: ContactEmailLoginOwner | null;
    } | null>(null);

  const step1PortalLeadRef = useRef<LeadDetailRecord | null>(null);
  useEffect(() => {
    step1PortalLeadRef.current = lead;
  }, [lead]);
  useEffect(() => {
    trustedContactsBaseRef.current = trustedContactsBase;
  }, [trustedContactsBase, trustedContactsBaseRef]);

  const trustedContactEditorId = trustedContactEditor?.id ?? null;
  const trustedContactEditorEmail = trustedContactEditor?.email ?? "";
  const trustedContactEditorPatientId =
    trustedContactEditor?.relatedPatientId ?? "";
  useEffect(() => {
    if (!open || !leadId || !trustedContactEditorId) {
      return;
    }
    const check = createContactEmailLoginCheck(
      (email) =>
        checkLeadContactEmail(
          leadId,
          email,
          trustedContactEditorId,
          trustedContactEditorPatientId || null,
        ),
      (owner) =>
        setTrustedContactLoginOwnerState({
          leadId,
          editorId: trustedContactEditorId,
          owner,
        }),
    );
    const storedEmail = trustedContactsBaseRef.current.find(
      (contact) => contact.id === trustedContactEditorId,
    )?.email;
    check.update(trustedContactEditorEmail, storedEmail);
    return check.cancel;
  }, [
    leadId,
    open,
    trustedContactEditorEmail,
    trustedContactEditorId,
    trustedContactEditorPatientId,
    trustedContactsBaseRef,
  ]);
  const trustedContactLoginOwner =
    open &&
    leadId &&
    trustedContactEditorId &&
    trustedContactLoginOwnerState?.leadId === leadId &&
    trustedContactLoginOwnerState.editorId === trustedContactEditorId
      ? trustedContactLoginOwnerState.owner
      : null;

  const mergeCabinetChanges = useCallback(
    async (keys?: readonly string[]) => {
      if (!leadId) return;
      await saveQueueRef.current;
      clearApiCache(`/leads/${leadId}`);
      const ticket = leadLoadGuardRef.current.begin();
      const fresh = await fetchLeadDetail(leadId).catch(() => null);
      if (!fresh || hydratedRef.current !== leadId) return;
      if (!leadLoadGuardRef.current.claim(ticket)) return;
      const previous = step1PortalLeadRef.current;
      const next = draftFromLead(fresh);
      if (previous) {
        const base = draftFromLead(previous);
        setDraft((current) =>
          current
            ? (mergePatientUpdates(current, base, next, keys) ?? current)
            : current,
        );
      }
      const freshContacts = storedTrustedContactDrafts(
        fresh.trusted_contacts,
        next.trustedContacts,
      );
      const storedContacts = trustedContactsBaseRef.current;
      setTrustedContactsBase(trustedContactsPayload(freshContacts));
      lastSentTrustedContactsRef.current = null;
      setDraft((current) => {
        if (!current) return current;
        const merged = mergeTrustedContacts(
          current.trustedContacts,
          storedContacts,
          freshContacts,
        );
        return JSON.stringify(merged) === JSON.stringify(current.trustedContacts)
          ? current
          : { ...current, trustedContacts: merged };
      });
      setLead(fresh);
    },
    [
      hydratedRef,
      lastSentTrustedContactsRef,
      leadId,
      leadLoadGuardRef,
      saveQueueRef,
      setDraft,
      setLead,
      setTrustedContactsBase,
      trustedContactsBaseRef,
    ],
  );

  const mergePatientStep1 = useCallback(
    () =>
      mergeCabinetChanges([
        ...Object.keys(PORTAL_FIELD_BY_DRAFT_KEY),
        ...CLIENT_FORM_SERVICE_DRAFT_KEYS,
      ]),
    [mergeCabinetChanges],
  );

  const step1Portal = useLeadStep1Portal({
    leadId,
    open,
    onPatientDataChanged: mergePatientStep1,
  });

  const portalMarkerKinds = useMemo(
    () => step1Portal.intake?.marker_kinds ?? {},
    [step1Portal.intake],
  );
  const patientRequestReason =
    step1Portal.intake?.request_reason?.text.trim() ?? "";

  const complianceStepActive =
    step === "payer_compliance" ||
    step === "order_docs" ||
    step === "signing_release";
  const identification = useLeadIdentificationStatus(
    open && complianceStepActive ? leadId : null,
    documents,
    payer.data?.declaration?.updated_at ?? null,
    representationVersion,
  );
  const risk = useLeadRiskAssessment(
    open && complianceStepActive ? leadId : null,
  );
  const reloadRisk = risk.controller.reload;
  const prevRiskSyncRef = useRef<{
    leadId: string;
    lead: LeadDetailRecord | null;
    payerData: typeof payer.data;
    payerSettled: boolean;
  } | null>(null);
  useEffect(() => {
    if (!open || !complianceStepActive || !leadId) {
      prevRiskSyncRef.current = null;
      return;
    }
    const matchingLead = lead?.id === leadId ? lead : null;
    const payerSettledNow = !payer.loading || payer.data !== null;
    const previous = prevRiskSyncRef.current;
    if (!previous || previous.leadId !== leadId) {
      prevRiskSyncRef.current = {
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
    prevRiskSyncRef.current = {
      leadId,
      lead: matchingLead ?? previous.lead,
      payerData: payer.data ?? previous.payerData,
      payerSettled: previous.payerSettled || payerSettledNow,
    };
    if (leadChanged || payerChanged) {
      void reloadRisk();
    }
  }, [complianceStepActive, lead, leadId, open, payer.data, payer.loading, reloadRisk]);

  const uncountedParentIds = useMemo(
    () =>
      new Set(
        (risk.assessment?.uncounted_parents ?? []).map(
          (parent) => parent.representative_id,
        ),
      ),
    [risk.assessment],
  );
  const payerDeclarationForRisk = payer.data
    ? (payer.data.declaration ?? null)
    : undefined;
  const representativeAmlCountries = useMemo(() => {
    const intake =
      step1Portal.intake && step1Portal.intake.lead_id === leadId
        ? step1Portal.intake
        : null;
    const representation = intake?.representation;
    const minor = Boolean(representation && representation.custody !== null);
    return (representation?.representatives ?? [])
      .filter(
        (person) => person.slot !== null && !uncountedParentIds.has(person.id),
      )
      .filter(
        (person) =>
          representativeCountsForRisk(
            person.id,
            minor,
            intake ? (intake.billing ?? null) : undefined,
            payerDeclarationForRisk,
            person,
          ) !== false,
      )
      .flatMap((person) => [
        ...person.citizenships,
        ...(person.country ? [person.country] : []),
      ]);
  }, [step1Portal.intake, leadId, uncountedParentIds, payerDeclarationForRisk]);

  const riskPayerLinkKey = risk.assessment
    ? [
        risk.assessment.level,
        risk.assessment.status,
        risk.assessment.requested_blocks.join(""),
      ].join("|")
    : "";
  const riskAskedBlocks = useMemo(() => {
    const assessment = risk.assessment;
    if (!assessment) return [];
    return [
      ...new Set([
        ...assessment.blocks
          .filter((block) => block.open)
          .map((block) => block.key),
        ...assessment.requested_blocks,
      ]),
    ];
  }, [risk.assessment]);

  const reloadPayerLink = payerLink.reload;
  const riskPayerLinkRef = useRef<{ leadId: string; key: string } | null>(null);
  useEffect(() => {
    if (!open || !leadId) {
      riskPayerLinkRef.current = null;
      return;
    }
    if (!risk.assessment) return;
    const previous = riskPayerLinkRef.current;
    riskPayerLinkRef.current = { leadId, key: riskPayerLinkKey };
    if (
      previous &&
      previous.leadId === leadId &&
      previous.key !== riskPayerLinkKey &&
      riskPayerLinkKey
    ) {
      void reloadPayerLink();
    }
  }, [leadId, open, reloadPayerLink, risk.assessment, riskPayerLinkKey]);

  const acknowledgedParentsKey = (risk.assessment?.uncounted_parents ?? [])
    .filter((parent) => parent.acknowledged_at)
    .map((parent) => `${parent.representative_id}:${parent.acknowledged_at}`)
    .join("|");
  const acknowledgedParentsRef = useRef<{ leadId: string; key: string } | null>(
    null,
  );
  useEffect(() => {
    if (!open || !leadId) {
      acknowledgedParentsRef.current = null;
      return;
    }
    if (!risk.assessment) return;
    const previous = acknowledgedParentsRef.current;
    acknowledgedParentsRef.current = { leadId, key: acknowledgedParentsKey };
    if (
      previous &&
      previous.leadId === leadId &&
      previous.key !== acknowledgedParentsKey &&
      acknowledgedParentsKey
    ) {
      void refreshLeadState();
    }
  }, [acknowledgedParentsKey, leadId, open, refreshLeadState, risk.assessment]);

  const riskEnhancedCheckKey = risk.assessment
    ? [
        risk.assessment.started_at ?? "",
        risk.assessment.level,
        risk.assessment.status ?? "",
        risk.assessment.decisions.length,
      ].join("|")
    : "";
  const riskEnhancedCheckKeyRef = useRef("");
  useEffect(() => {
    const previous = riskEnhancedCheckKeyRef.current;
    riskEnhancedCheckKeyRef.current = riskEnhancedCheckKey;
    if (previous && riskEnhancedCheckKey && previous !== riskEnhancedCheckKey) {
      void reloadEnhancedCheck();
    }
  }, [riskEnhancedCheckKey, reloadEnhancedCheck]);

  const canReviewPortalUploads = Boolean(
    step1Portal.intake?.can_review_uploads,
  );
  const selfDisclosureIntake = step1Portal.intake
    ? { ...step1Portal.intake, fill_mode: step1Portal.mode }
    : step1Portal.intake;
  const leadRequestSent = leadSelfDisclosureAvailable(selfDisclosureIntake);
  const leadFormUnavailableHint = leadSelfDisclosureUnavailableHint(
    selfDisclosureIntake,
    tx,
  );
  const leadFormSourceNote = leadSelfDisclosureSourceNote(
    selfDisclosureIntake,
    tx,
  );
  const selfDisclosureRequirement = leadConverted
    ? null
    : leadSelfDisclosureRequirement(lead?.readiness.checks);
  const patientUploadDocuments = useMemo(() => {
    const ids = new Set(
      step1Portal.intake?.uploads.map((upload) => upload.document_id) ?? [],
    );
    return documents.filter(
      (item) =>
        ids.has(item.id) &&
        !item.file_deleted_at &&
        item.has_stored_file !== false,
    );
  }, [documents, step1Portal.intake]);

  const reloadStep1PortalState = step1Portal.reload;
  const reloadStep1Portal = useCallback(() => {
    void reloadStep1PortalState();
  }, [reloadStep1PortalState]);

  const [clientForm, setClientForm] = useState<{
    open: boolean;
    step: ClientFormStepId;
    version: number;
  }>({ open: false, step: "person", version: 0 });
  const canEditClientForm = Boolean(leadId) && canEditPayerLink && !leadConverted;
  const openClientForm = useCallback(
    (formStep: ClientFormStepId) => {
      void flushLeadAutosaveRef.current()
        .then(() => refreshLeadState())
        .catch(() => undefined)
        .then(() =>
          setClientForm((current) => ({
            open: true,
            step: formStep,
            version: current.version + 1,
          })),
        );
    },
    [flushLeadAutosaveRef, refreshLeadState],
  );
  const clientFormEdit = useMemo(
    () => (canEditClientForm ? { open: openClientForm, tx } : null),
    [canEditClientForm, openClientForm, tx],
  );
  const reloadPayer = payer.reload;
  const reloadIdentification = identification.reload;
  const clientFormClosedAtRef = useRef(0);
  const closeClientForm = useCallback(() => {
    clientFormClosedAtRef.current = Date.now();
    setClientForm((current) => ({ ...current, open: false }));
    void reloadStep1PortalState();
    void reloadPayer();
    void reloadIdentification();
    void mergeCabinetChanges([
      ...Object.keys(PORTAL_FIELD_BY_DRAFT_KEY),
      ...CLIENT_FORM_SERVICE_DRAFT_KEYS,
    ])
      .then(() => refreshDocumentsState())
      .catch(() => undefined);
  }, [
    mergeCabinetChanges,
    reloadIdentification,
    refreshDocumentsState,
    reloadPayer,
    reloadStep1PortalState,
  ]);

  useEffect(() => {
    if (representationVersion > 0) void reloadStep1PortalState();
  }, [representationVersion, reloadStep1PortalState]);

  const pendingDetailsRepresentation =
    step1Portal.intake && step1Portal.intake.lead_id === leadId
      ? step1Portal.intake.representation
      : null;
  const applyStep1Representation = step1Portal.applyRepresentation;
  useEffect(() => {
    const pending = pendingRepresentativeDetailsRef.current;
    if (
      !leadId ||
      !pendingDetailsRepresentation ||
      !autosaveSettled ||
      pending.size === 0
    ) {
      return;
    }
    const ready = pendingRepresentativeDetailsReady(
      pending,
      pendingDetailsRepresentation.representatives,
    );
    for (const person of pendingDetailsRepresentation.representatives) {
      pending.delete(person.id);
    }
    setPendingRepresentativeCitizenships(
      new Map(
        Array.from(pending.entries(), ([id, details]) => [
          id,
          details.citizenships,
        ]),
      ),
    );
    for (const item of ready) {
      void updateLeadRepresentativeDetails(
        leadId,
        item.id,
        item.values,
        item.base,
      ).then(
        (representation) => applyStep1Representation(representation),
        (cause) => setError(errorText(cause, tx)),
      );
    }
  }, [
    leadId,
    pendingDetailsRepresentation,
    autosaveSettled,
    pendingRepresentativeDetailsVersion,
    applyStep1Representation,
    pendingRepresentativeDetailsRef,
    setPendingRepresentativeCitizenships,
    setError,
    tx,
  ]);

  const applyParentBillingRole = useCallback(
    (contactId: string, role: ParentBillingRole) => {
      if (!leadId) return Promise.resolve();
      return saveLeadParentBillingRole(
        leadId,
        contactId,
        parentBillingRoleBody(role),
      ).then(
        () => {
          void reloadPayer();
          void reloadStep1PortalState();
        },
        (cause: unknown) => {
          setServerContactError({
            contactId,
            message:
              parentBillingRoleErrorText(cause, tx) ?? errorText(cause, tx),
          });
          void reloadPayer();
          void reloadStep1PortalState();
        },
      );
    },
    [leadId, reloadPayer, reloadStep1PortalState, setServerContactError, tx],
  );

  useEffect(() => {
    const pending = pendingRepresentativeDocumentsRef.current;
    if (
      !leadId ||
      !pendingDetailsRepresentation ||
      !autosaveSettled ||
      pending.size === 0
    ) {
      return;
    }
    for (const person of pendingDetailsRepresentation.representatives) {
      const document = pending.get(person.id);
      if (!document) continue;
      pending.delete(person.id);
      void saveRepresentativeIdentityDocumentData(
        leadId,
        person.id,
        document,
      ).then(
        () => void reloadStep1PortalState(),
        (cause: unknown) =>
          setServerContactError({
            contactId: person.id,
            message: errorText(cause, tx),
          }),
      );
    }
  }, [
    leadId,
    pendingDetailsRepresentation,
    autosaveSettled,
    pendingBillingRolesVersion,
    pendingRepresentativeDocumentsRef,
    reloadStep1PortalState,
    setServerContactError,
    tx,
  ]);

  useEffect(() => {
    const pending = pendingBillingRolesRef.current;
    if (
      !leadId ||
      !pendingDetailsRepresentation ||
      !autosaveSettled ||
      pending.size === 0
    ) {
      return;
    }
    for (const person of pendingDetailsRepresentation.representatives) {
      const role = pending.get(person.id);
      if (!role) continue;
      pending.delete(person.id);
      void applyParentBillingRole(person.id, role);
    }
  }, [
    leadId,
    pendingDetailsRepresentation,
    autosaveSettled,
    pendingBillingRolesVersion,
    pendingBillingRolesRef,
    applyParentBillingRole,
  ]);

  useEffect(() => {
    wizardStateBaseRef.current = {
      ...wizardStateBaseRef.current,
      step1_fill_mode: step1Portal.mode,
    };
  }, [step1Portal.mode, wizardStateBaseRef]);

  useEffect(() => {
    if (
      step !== "request" &&
      step !== "payer_compliance" &&
      step !== "order_docs" &&
      step !== "signing_release"
    ) {
      return;
    }
    void refreshDocumentsState().catch(() => {});
  }, [step, refreshDocumentsState]);

  const portalRepresentation = step1Portal.intake?.representation ?? null;

  return {
    trustedContactLoginOwner,
    step1Portal,
    portalMarkerKinds,
    patientRequestReason,
    identification,
    risk,
    representativeAmlCountries,
    riskAskedBlocks,
    canReviewPortalUploads,
    leadRequestSent,
    leadFormUnavailableHint,
    leadFormSourceNote,
    selfDisclosureRequirement,
    patientUploadDocuments,
    reloadStep1Portal,
    reloadStep1PortalState,
    applyStep1Representation,
    portalRepresentation,
    clientForm,
    canEditClientForm,
    openClientForm,
    clientFormEdit,
    closeClientForm,
    clientFormClosedAtRef,
    applyParentBillingRole,
  };
}
