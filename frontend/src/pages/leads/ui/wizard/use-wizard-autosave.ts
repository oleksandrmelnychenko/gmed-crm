import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";

import { toast } from "@/components/ui/toast";
import { apiFetch } from "@/lib/api";
import type { LeadDetail } from "@/lib/api/types";
import type { Lang } from "@/lib/i18n";
import { completeCaseIntake } from "@/pages/cases/data/case-api";
import type { ContractItem, QuoteItem } from "@/pages/contracts/model/types";
import type { DocumentItem } from "@/pages/documents/model/types";
import { createOrder } from "@/pages/orders/data/order-api";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import type { OrderSummary } from "@/pages/orders/model/types";
import type { PatientClinicalProfile } from "@/pages/patients/data/patient-clinical";
import type { RelationItem } from "@/pages/patients/model/detail-tab-types";
import type { PatientDetail } from "@/pages/patients/model/list-model";

import {
  fetchLeadPortalIntake,
  type LeadCustody,
} from "../../data/lead-portal-intake-api";
import {
  createLead,
  createLeadProspect,
  fetchLeadDetail,
  updateLeadStatus,
  updateLeadWizard,
} from "../../data/leads-api";
import type { createPayerAutosaveRegistry } from "../../model/lead-payer-autosave";
import {
  fillMissingFromSeed,
  fillMissingIdentityNames,
  knownPersonContactRefusal,
  prefilledFromSourceNotice,
  seedFromPatientRelation,
  seedFromTrustedContact,
  sourcePepHint,
  type LeadSourcePerson,
} from "../../model/lead-source-person";
import {
  leadUpdateWithChangedContacts,
  repeatIntakeParentContacts,
  storedTrustedContactDrafts,
  trustedContactsPayload,
  type PatientRelationForContact,
  type TrustedContactPayload,
} from "../../model/lead-trusted-contacts";
import {
  autosaveErrorDetailText,
  autosavePayload,
  autosaveSnapshotSignature,
  blankDraft,
  clientFormPayloadValues,
  documentsValidationIssues,
  draftFromExistingPatient,
  draftFromLead,
  errorText,
  qualificationDocumentIssues,
  untouchedPrefillSignature,
  withoutClearedUkrainianLanguage,
  withoutUnchangedClientFormAnswers,
} from "../../model/lead-wizard-helpers";
import type { OrderDocsSubtab } from "../../model/lead-wizard-steps";
import {
  AUTOSAVE_DELAY_MS,
  MASTER_FIELD_IDS,
  MASTER_FIELD_ORDER,
  SERVER_MASTER_FIELDS,
  type AutosaveSnapshot,
  type AutosaveStatus,
  type CaseListItem,
  type CommercialDocumentKind,
  type Draft,
  type MasterFieldKey,
  type StepId,
  type Tx,
  type ValidationContext,
  type ValidationIssue,
  type WizardDocumentKind,
} from "../../model/lead-wizard-types";
import { isMinor } from "../../model/lead-wizard.model";
import {
  isLeadConvertedError,
  leadServerContactError,
  leadServerFieldError,
  normalizeLeadServiceValue,
  updateLeadServiceSelection,
} from "../../model/leads-model";
import type { NewestLoadGuard } from "../../model/newest-load-guard";
import {
  existingParentPatientFromError,
  fillMissingParentProfile,
} from "../../model/parent-profile-reuse";
import type { PortalCredentials } from "../lead-portal-access";

export interface UseWizardAutosaveParams {
  open: boolean;
  createMode: boolean;
  creationKey?: string;
  leadId: string | null;
  lead: LeadDetail | null;
  draft: Draft | null;
  step: StepId;
  lines: ServiceLine[];
  paidAmount: string;
  prepayment: boolean;
  prepaymentAmount: string;
  loading: boolean;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  existingPatient: PatientDetail | null;
  sourcePerson: LeadSourcePerson | null;
  newLeadCustody: LeadCustody | "";
  trustedContactsBase: TrustedContactPayload[];
  autosaveSnapshot: AutosaveSnapshot | null;
  step1PortalMode: string | null;
  patientRequestReason: string;
  masterErrors: Partial<Record<MasterFieldKey, string>>;
  strictMasterErrors: Partial<Record<MasterFieldKey, string>>;
  orderIssues: ValidationIssue[];
  wizardDocuments: Record<WizardDocumentKind, DocumentItem[]>;
  readinessChecks: Map<string, boolean>;
  amlRequired: boolean;
  cabinetConsents: { privacy: boolean; healthcare: boolean };
  touchedMasterFields: Set<MasterFieldKey>;
  masterValidationAttempted: boolean;
  serverMasterError: { field: MasterFieldKey; message: string } | null;
  birthDateEntryError: string | null;
  payerAutosaveRegistry: ReturnType<typeof createPayerAutosaveRegistry>;
  lang: Lang;
  tx: Tx;
  onCreated?: (leadId: string) => void;
  onContactsSavedRef: MutableRefObject<(() => void) | undefined>;
  hydratedRef: MutableRefObject<string | null>;
  activePayerLeadIdRef: MutableRefObject<string | null>;
  wizardStateBaseRef: MutableRefObject<Record<string, unknown>>;
  currentAutosaveSignatureRef: MutableRefObject<string>;
  lastSavedAutosaveSignatureRef: MutableRefObject<string>;
  saveQueueRef: MutableRefObject<Promise<void>>;
  flushLeadAutosaveRef: MutableRefObject<() => Promise<void>>;
  lastPersistedLeadIdRef: MutableRefObject<string | null>;
  lastSentTrustedContactsRef: MutableRefObject<TrustedContactPayload[] | null>;
  savedMinorRef: MutableRefObject<boolean>;
  lastWizardErrorRef: MutableRefObject<string>;
  leadLoadGuardRef: MutableRefObject<NewestLoadGuard>;
  caseIdRef: MutableRefObject<string | null>;
  prospectPatientIdRef: MutableRefObject<string | null>;
  prospectMergeOnlyRef: MutableRefObject<boolean>;
  loadPatientClinical: (patientId: string) => Promise<PatientClinicalProfile>;
  hydrateClinicalDraft: (
    value: Draft,
    profile: PatientClinicalProfile,
    caseId: string,
  ) => Draft;
  persistMedicalDraft: (medicalDraft: Draft) => Promise<string>;
  refreshLeadState: () => Promise<LeadDetail | null>;
  openValidationIssue: (issue: ValidationIssue) => void;
  showWizardError: (nextError: unknown) => void;
  clearServerValidation: () => void;
  resetLookupsForNewLead: () => void;
  resetClinicalState: () => void;
  setCreatedLeadId: Dispatch<SetStateAction<string | null>>;
  setLead: Dispatch<SetStateAction<LeadDetail | null>>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setConvertedByServer: Dispatch<SetStateAction<boolean>>;
  setTrustedContactsBase: Dispatch<SetStateAction<TrustedContactPayload[]>>;
  setNewLeadCustody: Dispatch<SetStateAction<LeadCustody | "">>;
  setRepresentationVersion: Dispatch<SetStateAction<number>>;
  setStep: Dispatch<SetStateAction<StepId>>;
  setOrderDocsSubtab: Dispatch<SetStateAction<OrderDocsSubtab>>;
  setDocuments: Dispatch<SetStateAction<DocumentItem[]>>;
  setCases: Dispatch<SetStateAction<CaseListItem[]>>;
  setContracts: Dispatch<SetStateAction<ContractItem[]>>;
  setOrders: Dispatch<SetStateAction<OrderSummary[]>>;
  setQuotes: Dispatch<SetStateAction<QuoteItem[]>>;
  setLines: Dispatch<SetStateAction<ServiceLine[]>>;
  setPrepayment: Dispatch<SetStateAction<boolean>>;
  setPrepaymentAmount: Dispatch<SetStateAction<string>>;
  setPrepaymentDeadline: Dispatch<SetStateAction<string>>;
  setSignedPatient: Dispatch<SetStateAction<boolean>>;
  setSignedAgency: Dispatch<SetStateAction<boolean>>;
  setPaidAmount: Dispatch<SetStateAction<string>>;
  setLoading: Dispatch<SetStateAction<boolean>>;
  setBusy: Dispatch<SetStateAction<string | null>>;
  setError: Dispatch<SetStateAction<string>>;
  setCommercialDocumentErrors: Dispatch<
    SetStateAction<Partial<Record<CommercialDocumentKind, string>>>
  >;
  setCommercialQuoteError: Dispatch<SetStateAction<string>>;
  setAutosaveStatus: Dispatch<SetStateAction<AutosaveStatus>>;
  setAutosaveError: Dispatch<SetStateAction<string>>;
  setTouchedMasterFields: Dispatch<SetStateAction<Set<MasterFieldKey>>>;
  setMasterValidationAttempted: Dispatch<SetStateAction<boolean>>;
  setServerMasterError: Dispatch<
    SetStateAction<{ field: MasterFieldKey; message: string } | null>
  >;
  setServerContactError: Dispatch<
    SetStateAction<{ contactId: string; message: string } | null>
  >;
  setBirthDateEntryError: Dispatch<SetStateAction<string | null>>;
  setOrderValidationAttempted: Dispatch<SetStateAction<boolean>>;
  setValidationContext: Dispatch<SetStateAction<ValidationContext | null>>;
  setInitialServiceOptions: Dispatch<SetStateAction<string[]>>;
}

export function useWizardAutosave({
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
  autosaveSnapshot,
  step1PortalMode,
  patientRequestReason,
  masterErrors,
  strictMasterErrors,
  orderIssues,
  wizardDocuments,
  readinessChecks,
  amlRequired,
  cabinetConsents,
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
  caseIdRef,
  prospectPatientIdRef,
  prospectMergeOnlyRef,
  loadPatientClinical,
  hydrateClinicalDraft,
  persistMedicalDraft,
  refreshLeadState,
  openValidationIssue,
  showWizardError,
  clearServerValidation,
  resetLookupsForNewLead,
  resetClinicalState,
  setCreatedLeadId,
  setLead,
  setDraft,
  setConvertedByServer,
  setTrustedContactsBase,
  setNewLeadCustody,
  setRepresentationVersion,
  setStep,
  setOrderDocsSubtab,
  setDocuments,
  setCases,
  setContracts,
  setOrders,
  setQuotes,
  setLines,
  setPrepayment,
  setPrepaymentAmount,
  setPrepaymentDeadline,
  setSignedPatient,
  setSignedAgency,
  setPaidAmount,
  setLoading,
  setBusy,
  setError,
  setCommercialDocumentErrors,
  setCommercialQuoteError,
  setAutosaveStatus,
  setAutosaveError,
  setTouchedMasterFields,
  setMasterValidationAttempted,
  setServerMasterError,
  setServerContactError,
  setBirthDateEntryError,
  setOrderValidationAttempted,
  setValidationContext,
  setInitialServiceOptions,
}: UseWizardAutosaveParams) {
  const [issuedPortalAccess, setIssuedPortalAccess] = useState<
    (PortalCredentials & { language: string }) | null
  >(null);
  const [existingParentPatientId, setExistingParentPatientId] = useState<
    string | null
  >(null);
  const [prefilledFromSource, setPrefilledFromSource] = useState<{
    leadId: string;
    notice: string | null;
    pep: boolean;
  } | null>(null);
  const sourcePersonNameRef = useRef<string | null>(null);
  const [autosaveErrorDetail, setAutosaveErrorDetail] = useState("");
  const knownClientFormAnswersRef = useRef<Record<string, unknown> | null>(
    null,
  );
  useEffect(() => {
    knownClientFormAnswersRef.current = lead
      ? clientFormPayloadValues(draftFromLead(lead))
      : null;
  }, [lead]);
  const creationKeyRef = useRef(creationKey ?? crypto.randomUUID());
  const pendingParentProfileLeadRef = useRef<string | null>(null);
  const autosaveSnapshotRef = useRef<AutosaveSnapshot | null>(autosaveSnapshot);
  useEffect(() => {
    autosaveSnapshotRef.current = autosaveSnapshot;
  }, [autosaveSnapshot]);

  useEffect(() => {
    if (!open || !createMode || leadId || hydratedRef.current === "__new__") return;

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

    hydratedRef.current = "__new__";
    setLead(null);
    setDraft(nextDraft);
    setPrefilledFromSource(null);
    sourcePersonNameRef.current = null;
    setTrustedContactsBase([]);
    setNewLeadCustody("");
    lastSentTrustedContactsRef.current = null;
    savedMinorRef.current = false;
    setStep("client");
    setOrderDocsSubtab("services");
    setDocuments([]);
    setCases([]);
    setContracts([]);
    setOrders([]);
    setQuotes([]);
    resetLookupsForNewLead();
    setLines([]);
    setPrepayment(false);
    setPrepaymentAmount("");
    setPrepaymentDeadline("");
    setSignedPatient(false);
    setSignedAgency(false);
    setPaidAmount("");
    setLoading(false);
    setError("");
    setCommercialDocumentErrors({});
    setCommercialQuoteError("");
    setAutosaveError("");
    setAutosaveStatus("idle");
    setTouchedMasterFields(new Set());
    setMasterValidationAttempted(false);
    setServerMasterError(null);
    setBirthDateEntryError(null);
    setOrderValidationAttempted(false);
    setValidationContext(null);
    wizardStateBaseRef.current = {};
    currentAutosaveSignatureRef.current = signature;
    lastSavedAutosaveSignatureRef.current = signature;
    resetClinicalState();
    setInitialServiceOptions([]);
  }, [
    createMode,
    currentAutosaveSignatureRef,
    existingPatient,
    hydratedRef,
    lastSavedAutosaveSignatureRef,
    lastSentTrustedContactsRef,
    leadId,
    open,
    resetClinicalState,
    resetLookupsForNewLead,
    savedMinorRef,
    setAutosaveError,
    setAutosaveStatus,
    setBirthDateEntryError,
    setCases,
    setCommercialDocumentErrors,
    setCommercialQuoteError,
    setContracts,
    setDocuments,
    setDraft,
    setError,
    setInitialServiceOptions,
    setLead,
    setLines,
    setLoading,
    setMasterValidationAttempted,
    setNewLeadCustody,
    setOrderDocsSubtab,
    setOrderValidationAttempted,
    setOrders,
    setPaidAmount,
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
    wizardStateBaseRef,
  ]);

  useEffect(() => {
    if (!open || !createMode || leadId || !sourcePerson) return;
    let active = true;
    const run = async () => {
      if ("patient_id" in sourcePerson) {
        const [patient, relations] = await Promise.all([
          apiFetch<PatientDetail>(`/patients/${sourcePerson.patient_id}`),
          apiFetch<RelationItem[]>(
            `/patients/${sourcePerson.patient_id}/relations`,
          ),
        ]);
        const relation = relations.find(
          (item) => item.id === sourcePerson.relation_id,
        );
        return {
          name: [patient.first_name, patient.last_name]
            .filter(Boolean)
            .join(" ")
            .trim(),
          seed: relation ? seedFromPatientRelation(relation) : null,
        };
      }
      const [child, childPortal] = await Promise.all([
        fetchLeadDetail(sourcePerson.lead_id),
        fetchLeadPortalIntake(sourcePerson.lead_id).catch(() => null),
      ]);
      const contact = child.trusted_contacts?.find(
        (item) => item.id === sourcePerson.contact_id,
      );
      const representative =
        childPortal?.representation?.representatives.find(
          (item) => item.id === sourcePerson.contact_id,
        ) ?? null;
      return {
        name: [child.first_name, child.last_name]
          .filter(Boolean)
          .join(" ")
          .trim(),
        seed: contact ? seedFromTrustedContact(contact, representative) : null,
      };
    };
    void run()
      .then(({ name, seed }) => {
        if (!active || hydratedRef.current !== "__new__") return;
        sourcePersonNameRef.current = name || null;
        if (seed) {
          setDraft((current) =>
            current ? fillMissingFromSeed(current, seed) : current,
          );
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [createMode, hydratedRef, leadId, open, setDraft, sourcePerson]);

  useEffect(() => {
    if (!open || !createMode || leadId || !existingPatient?.id) return;
    if (!isMinor(existingPatient.birth_date?.trim() ?? "", new Date())) return;
    let active = true;
    void apiFetch<PatientRelationForContact[]>(
      `/patients/${existingPatient.id}/relations`,
    )
      .then((relations) => {
        if (!active || hydratedRef.current !== "__new__") return;
        const parents = repeatIntakeParentContacts(relations);
        if (parents.length === 0) return;
        const snapshot = autosaveSnapshotRef.current;
        if (snapshot && snapshot.draft.trustedContacts.length === 0) {
          const baseline = untouchedPrefillSignature(
            snapshot,
            lastSavedAutosaveSignatureRef.current,
            (current) => ({ ...current, trustedContacts: parents }),
          );
          if (baseline !== null) {
            lastSavedAutosaveSignatureRef.current = baseline;
          }
        }
        setDraft((current) =>
          current && current.trustedContacts.length === 0
            ? { ...current, trustedContacts: parents }
            : current,
        );
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [
    createMode,
    existingPatient?.id,
    existingPatient?.birth_date,
    hydratedRef,
    lastSavedAutosaveSignatureRef,
    leadId,
    open,
    setDraft,
  ]);

  const existingPatientId = existingPatient?.id;
  const leadPrimaryLanguage = lead?.primary_language;
  const leadProspectPatientId = lead?.prospect_patient_id;

  const persistSnapshot = useCallback(
    (snapshot: AutosaveSnapshot, force = false, knownSignature?: string) => {
      const signature = knownSignature ?? autosaveSnapshotSignature(snapshot);
      const previousWizardState = wizardStateBaseRef.current;
      const knownClientFormAnswers = knownClientFormAnswersRef.current;
      const payload = withoutClearedUkrainianLanguage(
        withoutUnchangedClientFormAnswers(
          autosavePayload(
            snapshot,
            previousWizardState,
            !leadProspectPatientId,
            !prospectMergeOnlyRef.current,
          ),
          knownClientFormAnswers,
        ),
        leadPrimaryLanguage,
      );

      const run = async () => {
        if (!force && currentAutosaveSignatureRef.current !== signature) return;
        if (!force && lastSavedAutosaveSignatureRef.current === signature) {
          return;
        }

        let targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
        let stage = "lead-create";
        let inheritedDraft = snapshot.draft;
        const initializing = !leadId;
        if (
          (hydratedRef.current === targetLeadId ||
            (!targetLeadId && hydratedRef.current === "__new__")) &&
          currentAutosaveSignatureRef.current === signature
        ) {
          setAutosaveError("");
          setAutosaveStatus("saving");
        }

        try {
          if (!targetLeadId) {
            setExistingParentPatientId(null);
            const created = await createLead({
              creation_key: creationKeyRef.current,
              ...(existingPatientId
                ? { repeat_patient_id: existingPatientId }
                : {}),
              ...(sourcePerson ? { source_person: sourcePerson } : {}),
              first_name: snapshot.draft.firstName.trim(),
              last_name: snapshot.draft.lastName.trim(),
              email: snapshot.draft.email.trim() || null,
              phone: snapshot.draft.phone.trim() || null,
              date_of_birth: snapshot.draft.birthDate || null,
              trusted_contacts: snapshot.draft.trustedContacts.map((contact) => ({
                id: contact.id,
                related_patient_id: contact.relatedPatientId || null,
                name: contact.name.trim(),
                phone: contact.phone.trim() || null,
                email: contact.email.trim() || null,
                relation: contact.relation.trim() || null,
                birth_date: contact.birthDate || null,
                address: contact.address.trim() || null,
              })),
              source: "manual",
              country: snapshot.draft.country.trim() || null,
              ...(newLeadCustody && isMinor(snapshot.draft.birthDate, new Date())
                ? { custody: newLeadCustody }
                : {}),
              internal_note: snapshot.draft.servicesInternalNote.trim() || null,
            });
            targetLeadId = created.id;
            hydratedRef.current = targetLeadId;
            lastPersistedLeadIdRef.current = targetLeadId;
            const portalPassword = created.portal_account?.one_time_password;
            if (created.portal_account?.reused) {
              pendingParentProfileLeadRef.current = created.id;
              toast.success(
                lang === "de"
                  ? "Bestehender Elternzugang verknüpft. Passwort und Zugang zu den Kindern bleiben erhalten."
                  : "Подключён существующий аккаунт родителя. Пароль и доступ к детям сохранены.",
              );
            }
            if (created.portal_account && portalPassword) {
              setIssuedPortalAccess({
                email: created.portal_account.email,
                password: portalPassword,
                firstName: snapshot.draft.firstName.trim(),
                language: snapshot.draft.language,
                leadId: created.id,
                userId: created.portal_account.user_id,
              });
            }
            if (created.prefilled_from_source) {
              pendingParentProfileLeadRef.current = created.id;
              const notice = prefilledFromSourceNotice(
                created.prefilled_from_source,
                sourcePersonNameRef.current,
                tx,
              );
              setPrefilledFromSource({
                leadId: created.id,
                notice,
                pep: sourcePepHint(created.prefilled_from_source),
              });
              if (notice) toast.success(notice);
            }
          }

          if (pendingParentProfileLeadRef.current === targetLeadId) {
            const profile = await fetchLeadDetail(targetLeadId);
            inheritedDraft = fillMissingIdentityNames(
              fillMissingParentProfile(snapshot.draft, profile),
              profile,
            );
            Object.assign(
              payload,
              autosavePayload(
                { ...snapshot, draft: inheritedDraft },
                previousWizardState,
                !leadProspectPatientId,
              ),
            );
            setDraft((current) =>
              hydratedRef.current === targetLeadId && current
                ? fillMissingIdentityNames(
                    fillMissingParentProfile(current, profile),
                    profile,
                  )
                : current,
            );
          }

          lastPersistedLeadIdRef.current = targetLeadId;
          stage = "lead-update";
          const update = leadUpdateWithChangedContacts(
            payload,
            snapshot.draft.trustedContacts,
            lastSentTrustedContactsRef.current ?? trustedContactsBase,
          );
          await updateLeadWizard(targetLeadId, update.body);
          if (update.contacts) onContactsSavedRef.current?.();
          if (pendingParentProfileLeadRef.current === targetLeadId) {
            pendingParentProfileLeadRef.current = null;
          }
          if (hydratedRef.current !== targetLeadId) return;
          if (update.contacts) {
            lastSentTrustedContactsRef.current = update.contacts;
            setTrustedContactsBase(update.contacts);
          }
          const savedMinor = isMinor(snapshot.draft.birthDate, new Date());
          if (update.contacts || savedMinor !== savedMinorRef.current) {
            savedMinorRef.current = savedMinor;
            setRepresentationVersion((version) => version + 1);
          }

          let savedDraft = inheritedDraft;
          if (
            existingPatientId &&
            !prospectPatientIdRef.current &&
            !leadProspectPatientId
          ) {
            stage = "prospect";
            const prospect = await createLeadProspect(targetLeadId, {
              attach_patient_id: existingPatientId,
              hauptanfragegrund: snapshot.draft.concern.trim(),
              zuweiser: snapshot.draft.referrer.trim(),
            });
            if (prospect.patient_id !== existingPatientId || !prospect.case_id) {
              throw new Error(
                tx(
                  "Не удалось привязать повторное обращение к пациенту",
                  "Die erneute Anfrage konnte dem Patienten nicht zugeordnet werden",
                ),
              );
            }
            prospectPatientIdRef.current = prospect.patient_id;
            caseIdRef.current = prospect.case_id;
            prospectMergeOnlyRef.current = true;
            setCases([{ id: prospect.case_id }]);
          }

          if (initializing) {
            if (existingPatientId && caseIdRef.current) {
              const clinical = await loadPatientClinical(existingPatientId);
              savedDraft = hydrateClinicalDraft(
                snapshot.draft,
                clinical,
                caseIdRef.current,
              );
            }
            stage = "order-create";
            await createOrder({ source_lead_id: targetLeadId });
          }

          wizardStateBaseRef.current = payload.wizard_state;
          knownClientFormAnswersRef.current = {
            ...knownClientFormAnswers,
            ...clientFormPayloadValues(snapshot.draft),
          };
          if (initializing) {
            const freshTicket = leadLoadGuardRef.current.begin();
            const fresh = await fetchLeadDetail(targetLeadId);
            const freshContacts = storedTrustedContactDrafts(
              fresh.trusted_contacts,
              draftFromLead(fresh).trustedContacts,
            );
            if (
              snapshot.draft.trustedContacts.length === 0 &&
              freshContacts.length > 0
            ) {
              const base = trustedContactsPayload(freshContacts);
              lastSentTrustedContactsRef.current = base;
              setTrustedContactsBase(base);
              savedDraft = { ...savedDraft, trustedContacts: freshContacts };
              setDraft((current) =>
                current &&
                current.trustedContacts.length === 0 &&
                hydratedRef.current === targetLeadId
                  ? { ...current, trustedContacts: freshContacts }
                  : current,
              );
              setRepresentationVersion((version) => version + 1);
            }
            if (leadLoadGuardRef.current.claim(freshTicket)) setLead(fresh);
          }
          lastSavedAutosaveSignatureRef.current = signature;
          setServerMasterError(null);
          setServerContactError(null);
          if (currentAutosaveSignatureRef.current === signature) {
            if (savedDraft !== snapshot.draft) {
              const savedSignature = autosaveSnapshotSignature({
                ...snapshot,
                draft: savedDraft,
              });
              setDraft(savedDraft);
              currentAutosaveSignatureRef.current = savedSignature;
              lastSavedAutosaveSignatureRef.current = savedSignature;
            }
            setAutosaveError("");
            setAutosaveStatus("saved");
          } else {
            setAutosaveStatus("dirty");
          }
          if (initializing) {
            setCreatedLeadId(targetLeadId);
            onCreated?.(targetLeadId);
          }
        } catch (nextError) {
          if (
            (hydratedRef.current === targetLeadId ||
              (!targetLeadId && hydratedRef.current === "__new__")) &&
            currentAutosaveSignatureRef.current === signature
          ) {
            if (isLeadConvertedError(nextError)) {
              setConvertedByServer(true);
              setAutosaveError("");
              setAutosaveStatus("saved");
              if (targetLeadId) {
                void fetchLeadDetail(targetLeadId)
                  .then(setLead)
                  .catch(() => undefined);
              }
              throw nextError;
            }
            setExistingParentPatientId(
              existingParentPatientFromError(nextError)?.patientId ?? null,
            );
            const refusedField =
              SERVER_MASTER_FIELDS[leadServerFieldError(nextError) ?? ""];
            const refusalText =
              (sourcePerson ? knownPersonContactRefusal(nextError, tx) : null) ??
              errorText(nextError, tx);
            setServerMasterError(
              refusedField
                ? { field: refusedField, message: refusalText }
                : null,
            );
            const refusedContact = leadServerContactError(nextError);
            setServerContactError(
              refusedContact
                ? {
                    contactId: refusedContact.contactId,
                    message: errorText(nextError, tx),
                  }
                : null,
            );
            setAutosaveError(refusalText);
            setAutosaveErrorDetail(autosaveErrorDetailText(stage, nextError));
            setAutosaveStatus("error");
          }
          throw nextError;
        }
      };

      const queued = saveQueueRef.current.then(run, run);
      saveQueueRef.current = queued.then(
        () => undefined,
        () => undefined,
      );
      return queued;
    },
    [
      caseIdRef,
      currentAutosaveSignatureRef,
      existingPatientId,
      hydrateClinicalDraft,
      hydratedRef,
      lang,
      lastPersistedLeadIdRef,
      lastSavedAutosaveSignatureRef,
      lastSentTrustedContactsRef,
      leadPrimaryLanguage,
      leadProspectPatientId,
      leadId,
      leadLoadGuardRef,
      loadPatientClinical,
      newLeadCustody,
      onContactsSavedRef,
      onCreated,
      prospectMergeOnlyRef,
      prospectPatientIdRef,
      saveQueueRef,
      savedMinorRef,
      setAutosaveError,
      setAutosaveStatus,
      setCases,
      setConvertedByServer,
      setCreatedLeadId,
      setDraft,
      setLead,
      setRepresentationVersion,
      setServerContactError,
      setServerMasterError,
      setTrustedContactsBase,
      sourcePerson,
      trustedContactsBase,
      tx,
      wizardStateBaseRef,
    ],
  );

  useEffect(() => {
    if (!open || !autosaveSnapshot || loading) return;
    if (leadConverted) return;

    const signature = autosaveSnapshotSignature(autosaveSnapshot);
    currentAutosaveSignatureRef.current = signature;

    if (signature === lastSavedAutosaveSignatureRef.current) {
      setAutosaveError("");
      setAutosaveStatus("saved");
      return;
    }

    setAutosaveError("");
    setAutosaveStatus("dirty");
    if (!leadId) return;
    const timer = window.setTimeout(() => {
      void persistSnapshot(autosaveSnapshot, false, signature).catch(
        () => undefined,
      );
    }, AUTOSAVE_DELAY_MS);

    return () => window.clearTimeout(timer);
  }, [
    autosaveSnapshot,
    currentAutosaveSignatureRef,
    lastSavedAutosaveSignatureRef,
    leadConverted,
    leadId,
    loading,
    open,
    persistSnapshot,
    setAutosaveError,
    setAutosaveStatus,
  ]);

  useEffect(() => {
    flushLeadAutosaveRef.current = async () => {
      await saveQueueRef.current;
      const snapshot = autosaveSnapshotRef.current;
      if (!snapshot || !leadId || leadConverted) return;
      const signature = autosaveSnapshotSignature(snapshot);
      if (signature === lastSavedAutosaveSignatureRef.current) return;
      currentAutosaveSignatureRef.current = signature;
      await persistSnapshot(snapshot, true, signature);
    };
  }, [
    currentAutosaveSignatureRef,
    flushLeadAutosaveRef,
    lastSavedAutosaveSignatureRef,
    leadConverted,
    leadId,
    persistSnapshot,
    saveQueueRef,
  ]);

  const patch = <K extends keyof Draft>(key: K, value: Draft[K]) => {
    setError("");
    clearServerValidation();
    setServerMasterError((current) => (current?.field === key ? null : current));
    setDraft((current) => (current ? { ...current, [key]: value } : current));
  };

  const toggleServiceNeed = (value: string, checked: boolean) => {
    setError("");
    clearServerValidation();
    setDraft((current) => {
      if (!current) return current;
      const serviceNeeds = updateLeadServiceSelection(
        current.serviceNeeds,
        value,
        checked,
      );
      return {
        ...current,
        serviceNeeds,
      };
    });
  };

  const patchServiceComment = (value: string, comment: string) => {
    const normalized = normalizeLeadServiceValue(value);
    setError("");
    clearServerValidation();
    setDraft((current) =>
      current
        ? {
            ...current,
            serviceComments: {
              ...current.serviceComments,
              [normalized]: comment,
            },
          }
        : current,
    );
  };

  const touchMasterField = (field: MasterFieldKey) => {
    setTouchedMasterFields((current) => {
      if (current.has(field)) return current;
      const nextFields = new Set(current);
      nextFields.add(field);
      return nextFields;
    });
  };

  const visibleMasterError = (field: MasterFieldKey) =>
    (masterValidationAttempted || touchedMasterFields.has(field)
      ? masterErrors[field]
      : undefined) ??
    (serverMasterError?.field === field
      ? serverMasterError.message
      : undefined);

  const birthDateEntryText =
    !birthDateEntryError || !touchedMasterFields.has("birthDate")
      ? undefined
      : birthDateEntryError === "maxDate" ||
          birthDateEntryError === "disableFuture"
        ? tx(
            "Дата рождения не может быть в будущем",
            "Das Geburtsdatum darf nicht in der Zukunft liegen",
          )
        : birthDateEntryError === "minDate"
          ? tx(
              "Дата рождения не может быть раньше 01.01.1900",
              "Das Geburtsdatum darf nicht vor dem 01.01.1900 liegen",
            )
          :
            tx(
              "Такой даты нет, или дата введена не полностью. Проверьте день, месяц и год (ДД.ММ.ГГГГ).",
              "Dieses Datum gibt es nicht oder es ist unvollständig. Bitte prüfen Sie Tag, Monat und Jahr (TT.MM.JJJJ).",
            );
  const birthDateError = birthDateEntryText ?? visibleMasterError("birthDate");

  const ensureMasterDataReady = () => {
    const firstInvalid = MASTER_FIELD_ORDER.find((field) => masterErrors[field]);
    if (!firstInvalid) {
      setValidationContext((current) =>
        current?.kind === "master" ? null : current,
      );
      return true;
    }
    setError("");
    setValidationContext({ kind: "master" });
    setMasterValidationAttempted(true);
    setStep("client");
    window.requestAnimationFrame(() => {
      document.getElementById(MASTER_FIELD_IDS[firstInvalid])?.focus();
    });
    return false;
  };

  async function flushPayerAutosave(): Promise<boolean> {
    try {
      const saved = await payerAutosaveRegistry.flush(leadId);
      if (activePayerLeadIdRef.current !== leadId) return false;
      if (saved) return true;
      const message = tx(
        "Данные плательщика не сохранены. Проверьте блок «Кто платит» и повторите сохранение.",
        "Die Zahlerangaben sind nicht gespeichert. Prüfen Sie „Wer zahlt“ und versuchen Sie das Speichern erneut.",
      );
      lastWizardErrorRef.current = message;
      if (hydratedRef.current === leadId) setError(message);
    } catch (nextError) {
      lastWizardErrorRef.current = errorText(nextError, tx);
      if (hydratedRef.current === leadId) setError(lastWizardErrorRef.current);
    }
    return false;
  }

  async function save(
    target = step,
    trackBusy = true,
    draftOverride?: Draft,
  ): Promise<boolean> {
    const source = draftOverride ?? draft;
    if (!source || (!leadId && !createMode)) return false;
    if (!(await flushPayerAutosave())) return false;
    if (trackBusy) setBusy("save");
    setError("");
    setValidationContext(null);
    try {
      const snapshot: AutosaveSnapshot = {
        draft: source,
        lines,
        paidAmount,
        prepayment,
        prepaymentAmount,
        step: target,
      };
      currentAutosaveSignatureRef.current = autosaveSnapshotSignature(snapshot);
      await persistSnapshot(snapshot, true);
      return true;
    } catch (nextError) {
      showWizardError(nextError);
      return false;
    } finally {
      if (trackBusy) setBusy(null);
    }
  }

  async function finishOrder(
    targetStep: StepId,
    draftOverride?: Draft,
  ): Promise<boolean> {
    if (!leadId || !draft) return false;
    if (!(await flushPayerAutosave())) return false;
    const issues = orderIssues;
    if (issues.length > 0) {
      setError("");
      setValidationContext({ kind: "order" });
      setOrderValidationAttempted(true);
      openValidationIssue(issues[0]);
      return false;
    }
    const saved = await save(targetStep, true, draftOverride);
    if (saved) setOrderValidationAttempted(false);
    return saved;
  }

  async function completeMedicalIntake(source: Draft) {
    const id = await persistMedicalDraft(source);
    await completeCaseIntake(id, true, {
      hauptanfragegrund: source.concern.trim(),
    });
  }

  async function finishIntake(targetStep: StepId): Promise<Draft | null> {
    if (!leadId || !draft) return null;
    if (!(await flushPayerAutosave())) return null;
    setError("");
    if (
      step1PortalMode === "patient" &&
      Object.keys(masterErrors).length === 0 &&
      Object.keys(strictMasterErrors).length > 0
    ) {
      setError(
        tx(
          "Ждём данные пациента: заполните данные клиента или дождитесь, пока пациент заполнит их в портале.",
          "Warten auf die Daten des Patienten: Personendaten ausfüllen oder warten, bis der Patient sie im Portal einträgt.",
        ),
      );
      setStep("client");
      return null;
    }
    if (!ensureMasterDataReady()) return null;
    let intakeDraft = draft;
    if (!draft.concern.trim() && patientRequestReason) {
      intakeDraft = { ...draft, concern: patientRequestReason };
      setDraft((current) =>
        current && !current.concern.trim()
          ? { ...current, concern: patientRequestReason }
          : current,
      );
    }
    const documentIssues = qualificationDocumentIssues(
      documentsValidationIssues(
        intakeDraft,
        wizardDocuments,
        tx,
        isRepeatIntake ? readinessChecks : undefined,
        amlRequired,
        lead?.readiness.demo_onboarding?.credited_checks,
        cabinetConsents,
        readinessChecks.get("risk_assessment_released") === false,
        readinessChecks.get("identity_document_verified") === true,
      ),
    );
    if (documentIssues.length > 0) {
      setValidationContext({ kind: "documents", scope: "qualification" });
      openValidationIssue(documentIssues[0]);
      return null;
    }
    setBusy("intake");
    setValidationContext(null);
    try {
      await completeMedicalIntake(intakeDraft);
      const saved = await save(targetStep, false, intakeDraft);
      if (saved && lead?.qualification_status !== "qualified") {
        await updateLeadStatus(leadId, "qualified");
      }
      if (saved) await refreshLeadState();
      return saved ? intakeDraft : null;
    } catch (nextError) {
      showWizardError(nextError);
      return null;
    } finally {
      setBusy(null);
    }
  }

  const resetAutosaveOnClose = useCallback(() => {
    pendingParentProfileLeadRef.current = null;
  }, []);

  return {
    issuedPortalAccess,
    setIssuedPortalAccess,
    existingParentPatientId,
    prefilledFromSource,
    autosaveErrorDetail,
    patch,
    toggleServiceNeed,
    patchServiceComment,
    touchMasterField,
    visibleMasterError,
    birthDateError,
    ensureMasterDataReady,
    flushPayerAutosave,
    save,
    finishOrder,
    finishIntake,
    resetAutosaveOnClose,
  };
}
