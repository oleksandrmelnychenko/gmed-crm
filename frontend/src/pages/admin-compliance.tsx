import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useMemo,
  useReducer,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  FilePlus2,
  ClipboardCheck,
  Download,
  FileDown,
  FileLock2,
  History,
  ListChecks,
  RefreshCcw,
  ShieldAlert,
} from "lucide-react";
import { useSearchParams } from "react-router-dom";

import { AdminGuideButton } from "@/components/admin-guide";
import {
  AdminSectionTitle,
  AdminSheetScaffold,
  AdminTableCard,
} from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { ComplianceSection } from "@/pages/admin/ui/compliance-section";
import { useAuth } from "@/lib/auth";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  uiText,
  useLang,
  type Lang,
  type TranslationKey,
  type Translations,
  useLanguageBound,
} from "@/lib/i18n";
import {
  Banner,
  EmptyCell,
  Field,
  PageHeader,
  SuccessBanner,
  TabLoader,
  textareaClass,
} from "@/components/ui-shell";
import { ReadOnlyBanner } from "@/components/read-only-scope";
import { hasCapability } from "@/lib/permissions";
import {
  createPatientPrivacyRequest,
  downloadPatientComplianceExport,
  executeCompliancePrivacyRequest,
  fetchCompliancePrivacyQueue,
  fetchPatientCompliancePrivacyRequests,
  reviewCompliancePrivacyRequest,
} from "@/pages/admin/data/admin-api";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import {
  openBusinessHoldReasonText,
  patientTextLanguage,
  patientTextLanguageName,
  retentionHoldReasonText,
} from "@/lib/privacy-decision-texts";
import { appDateKeyOf, formatAppDate } from "@/lib/app-time-zone";
import { useRealtimeSubscription } from "@/lib/realtime";
import { IncidentRegisterSection } from "@/pages/admin/ui/incident-register-section";
import { PatientPrivacySections } from "@/pages/admin/ui/patient-privacy-sections";
import {
  PrivacyRequestSteps,
  type PrivacyRequestStepFacts,
} from "@/pages/admin/ui/privacy-request-steps";
import { privacyExecutionSummary } from "@/pages/admin-compliance-execution";
import {
  canExportPatientData,
  canWritePrivacyRegister,
  offersOpenBusinessHold,
  privacyRequestErrorMessage,
  patientLabel as composePatientLabel,
  privacySourceUiKey,
  registerPatientReady,
  resolveActivePatientLabel,
} from "@/pages/admin-compliance.helpers";

interface RecordSummary {
  appointments?: number;
  cases?: number;
  orders?: number;
  documents?: number;
  invoices?: number;
  active_assignments?: number;
}

interface PrivacyRequestRecord {
  id: string;
  patient_id: string;
  patient_pid: string;
  patient_name: string;
  requested_by_name: string;
  reviewed_by_name?: string | null;
  executed_by_name?: string | null;
  request_type: string;
  source: string;
  /** How the request reached the register (portal, staff, retention sweep). */
  created_via?: string | null;
  status: string;
  reason?: string | null;
  due_at: string | null;
  /** Snapshot of the patient's retention taken when the request was filed. */
  retention_until: string | null;
  /** The live end of the medical documentation's retention, while it runs. */
  patient_retention_until?: string | null;
  /** An open erasure that may not run before the retention ends. */
  erasure_blocked_by_retention?: boolean;
  review_note?: string | null;
  decision_reason?: string | null;
  identity_verification_required?: boolean;
  requested_at: string;
  reviewed_at: string | null;
  executed_at: string | null;
  record_summary?: RecordSummary | null;
  manual_override: boolean;
  is_overdue: boolean;
  identity_verification?: PrivacyRequestStepFacts["identity_verification"];
  deadline_extension?: PrivacyRequestStepFacts["deadline_extension"];
  subject_notification?: PrivacyRequestStepFacts["subject_notification"];
  /** Why a held request waits: the retention, open business or a date. */
  hold_reason?: "retention" | "open_business" | "date" | null;
  /**
   * The patient still has running orders or invoices with an open amount:
   * only then does a hold wait for them (QA 2026-10-12 B3-05).
   */
  patient_open_business?: boolean;
  /** The languages the patient speaks: the reason is written in the first known one. */
  patient_languages?: string[] | null;
}

type PrivacyRequestType =
  | "erasure"
  | "restriction"
  | "third_party_revoke"
  | "access"
  | "rectification"
  | "portability"
  | "objection";
type PrivacyReviewAction = "approve" | "hold" | "reject";

const PRIVACY_REQUEST_TYPE_VALUES = [
  "erasure",
  "restriction",
  "third_party_revoke",
  "access",
  "rectification",
  "portability",
  "objection",
] as const;

const PRIVACY_SOURCE_LABEL_KEYS = {
  patient_request: "compliance_privacy_source_patient_request",
  admin_intake: "compliance_privacy_source_admin_intake",
  legal_hold: "compliance_privacy_source_legal_hold",
  patient_portal: "compliance_privacy_source_patient_portal",
  manual: "compliance_privacy_source_manual",
  system: "compliance_privacy_source_system",
  compliance_workspace: "compliance_privacy_source_compliance_workspace",
} as const satisfies Partial<Record<string, TranslationKey>>;

const COMPLIANCE_REALTIME_EVENTS = [
  "privacy_request.created",
  "privacy_request.reviewed",
  "privacy_request.executed",
] as const;

/** Berlin day of an instant as DD.MM.YYYY, the one date format of the UI. */
function compactDt(dt: string | null | undefined): string {
  if (!dt) return "\u2014";
  return formatAppDate(dt) || dt;
}

/** Sortable Berlin day ("YYYY-MM-DD") for table sorting; "" when empty. */
function dateSortKey(dt: string | null | undefined): string {
  return dt ? appDateKeyOf(dt) : "";
}

function privacyRequestTypeLabel(
  requestType: string,
  t: Translations,
): string {
  switch (requestType) {
    case "erasure":
      return t.compliance_request_type_erasure;
    case "restriction":
      return t.compliance_request_type_restriction;
    case "third_party_revoke":
      return t.compliance_request_type_third_party_revoke;
    case "access":
      return t.compliance_request_type_access;
    case "rectification":
      return t.compliance_request_type_rectification;
    case "portability":
      return t.compliance_request_type_portability;
    case "objection":
      return t.compliance_request_type_objection;
    default:
      return formatUnknownValue(requestType, t);
  }
}

/**
 * The status of a request; a hold that waits only for open orders and
 * invoices is not a retention hold (QA 2026-10-12 B2-10).
 */
function privacyRecordStatusLabel(
  record: Pick<PrivacyRequestRecord, "status" | "hold_reason">,
  t: Translations,
  lang: Lang,
) {
  if (record.status === "retention_hold" && record.hold_reason === "open_business") {
    return uiText("privacy_status_open_business_hold", lang);
  }
  return privacyStatusLabel(record.status, t);
}

function privacyStatusLabel(status: string, t: Translations) {
  switch (status) {
    case "requested":
      return t.compliance_privacy_status_requested;
    case "retention_hold":
      return t.compliance_privacy_status_retention_hold;
    case "approved":
      return t.compliance_privacy_status_approved;
    case "rejected":
      return t.compliance_privacy_status_rejected;
    case "completed":
      return t.compliance_privacy_status_completed;
    default:
      return formatUnknownValue(status, t);
  }
}

function privacySourceLabel(
  source: string,
  t: Translations,
  createdVia?: string | null,
): string {
  const uiKey = privacySourceUiKey(source, createdVia);
  return uiKey ? uiText(uiKey) : formatEnumLabelFromKeys(source, PRIVACY_SOURCE_LABEL_KEYS, t);
}

/** Where a staff member records a request from: the person or GMED itself. */
type PrivacyRequestSource = "patient_request" | "admin_intake";

function privacyStatusTone(status: string): StatusChipTone {
  switch (status) {
    case "requested":
      return "warning";
    case "retention_hold":
      return "warning";
    case "approved":
      return "info";
    case "rejected":
      return "neutral";
    case "completed":
      return "success";
    default:
      return "neutral";
  }
}

function patientLabel(patientPid?: string | null, patientName?: string | null) {
  return composePatientLabel(patientPid, patientName) || "\u2014";
}

function recordSummaryLabel(summary: RecordSummary | null | undefined, t: Translations) {
  if (!summary) {
    return "\u2014";
  }

  return [
    `${t.admin_system_record_count_appointments}: ${summary.appointments ?? 0}`,
    `${t.admin_system_record_count_cases}: ${summary.cases ?? 0}`,
    `${t.admin_system_record_count_orders}: ${summary.orders ?? 0}`,
    `${t.admin_system_record_count_documents}: ${summary.documents ?? 0}`,
    `${t.admin_system_record_count_invoices}: ${summary.invoices ?? 0}`,
  ].join(" - ");
}

function privacyNotesLabel(record: PrivacyRequestRecord, lang: Lang) {
  const decisionReason = record.decision_reason?.trim();
  const parts = [
    record.reason?.trim(),
    decisionReason
      ? `${uiText("privacy_decision_reason_label", lang)}: ${decisionReason}`
      : undefined,
    record.review_note?.trim(),
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" / ") : "\u2014";
}

function canExecutePrivacyRequest(
  role: string | null | undefined,
  requestType: string,
) {
  if (role === "ceo" || role === "it_admin") {
    return true;
  }

  // Erasure and restriction change the record itself and stay with CEO / IT.
  return (
    role === "patient_manager" &&
    requestType !== "erasure" &&
    requestType !== "restriction"
  );
}

type AdminComplianceState = {
  privacyQueue: PrivacyRequestRecord[];
  privacyQueueLoading: boolean;
  patientInput: string;
  activePatientId: string;
  patientPrivacyRequests: PrivacyRequestRecord[];
  patientLoading: boolean;
  patientError: string;
  /** Empty until the staff member picks a type: a legal request is never pre-chosen. */
  privacyRequestType: PrivacyRequestType | "";
  /** Empty until chosen: the person asked, or GMED decided on its own. */
  privacyRequestSource: PrivacyRequestSource | "";
  privacyReason: string;
  privacyCreateBusy: boolean;
  privacyActionBusy: string | null;
  privacySheetOpen: boolean;
  reviewSheetRecord: PrivacyRequestRecord | null;
  exportResult: string | null;
  actionError: string;
};

type AdminCompliancePatch =
  | Partial<AdminComplianceState>
  | ((current: AdminComplianceState) => Partial<AdminComplianceState>);

function adminComplianceReducer(
  current: AdminComplianceState,
  patch: AdminCompliancePatch,
): AdminComplianceState {
  return {
    ...current,
    ...(typeof patch === "function" ? patch(current) : patch),
  };
}

function resolveAdminComplianceStateAction<T>(
  action: SetStateAction<T>,
  current: T,
): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function createAdminComplianceFieldPatch<K extends keyof AdminComplianceState>(
  field: K,
  nextValue: SetStateAction<AdminComplianceState[K]>,
): AdminCompliancePatch {
  return (current) => ({
    [field]: resolveAdminComplianceStateAction(nextValue, current[field]),
  } as Partial<AdminComplianceState>);
}

function useAdminCompliancePageContent() {
  const { privacySourceLabel } = useLanguageHelpers();
  const { lang, t } = useLang();
  const { user } = useAuth();
  // CEO Assistant: the register is shown, nothing is offered to change it.
  const readOnly = !canWritePrivacyRegister(user);
  const [searchParams, setSearchParams] = useSearchParams();
  const patientParam = searchParams.get("patient") ?? "";

  const [complianceState, dispatchComplianceState] = useReducer(
    adminComplianceReducer,
    undefined,
    (): AdminComplianceState => ({
      privacyQueue: [],
      privacyQueueLoading: true,
      patientInput: patientParam,
      activePatientId: patientParam,
      patientPrivacyRequests: [],
      patientLoading: false,
      patientError: "",
      privacyRequestType: "",
      privacyRequestSource: "",
      privacyReason: "",
      privacyCreateBusy: false,
      privacyActionBusy: null,
      privacySheetOpen: false,
      reviewSheetRecord: null,
      exportResult: null,
      actionError: "",
    }),
  );
  const {
    actionError,
    activePatientId,
    exportResult,
    patientError,
    patientInput,
    patientLoading,
    patientPrivacyRequests,
    privacyActionBusy,
    privacyCreateBusy,
    privacyQueue,
    privacyQueueLoading,
    privacyReason,
    privacyRequestSource,
    privacyRequestType,
    privacySheetOpen,
    reviewSheetRecord,
  } = complianceState;
  const setComplianceField = <K extends keyof AdminComplianceState>(
    field: K,
    nextValue: SetStateAction<AdminComplianceState[K]>,
  ) =>
    dispatchComplianceState(createAdminComplianceFieldPatch(field, nextValue));
  const setPrivacyQueue = (
    nextValue: SetStateAction<PrivacyRequestRecord[]>,
  ) => setComplianceField("privacyQueue", nextValue);
  const setPrivacyQueueLoading = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("privacyQueueLoading", nextValue);
  const setPatientInput = (nextValue: SetStateAction<string>) =>
    setComplianceField("patientInput", nextValue);
  const setActivePatientId = (nextValue: SetStateAction<string>) =>
    setComplianceField("activePatientId", nextValue);
  const setPatientPrivacyRequests = (
    nextValue: SetStateAction<PrivacyRequestRecord[]>,
  ) => setComplianceField("patientPrivacyRequests", nextValue);
  const setPatientLoading = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("patientLoading", nextValue);
  const setPatientError = (nextValue: SetStateAction<string>) =>
    setComplianceField("patientError", nextValue);
  const setPrivacyRequestType = (
    nextValue: SetStateAction<PrivacyRequestType | "">,
  ) => setComplianceField("privacyRequestType", nextValue);
  const setPrivacyRequestSource = (
    nextValue: SetStateAction<PrivacyRequestSource | "">,
  ) => setComplianceField("privacyRequestSource", nextValue);
  const setPrivacyReason = (nextValue: SetStateAction<string>) =>
    setComplianceField("privacyReason", nextValue);
  const setPrivacyCreateBusy = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("privacyCreateBusy", nextValue);
  const setPrivacyActionBusy = (nextValue: SetStateAction<string | null>) =>
    setComplianceField("privacyActionBusy", nextValue);
  const setPrivacySheetOpen = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("privacySheetOpen", nextValue);
  const setReviewSheetRecord = (
    nextValue: SetStateAction<PrivacyRequestRecord | null>,
  ) => setComplianceField("reviewSheetRecord", nextValue);
  const setExportResult = (nextValue: SetStateAction<string | null>) =>
    setComplianceField("exportResult", nextValue);
  const setActionError = (nextValue: SetStateAction<string>) =>
    setComplianceField("actionError", nextValue);

  const privacyCounters = useMemo(() => {
    const requested = privacyQueue.filter(
      (record) => record.status === "requested",
    ).length;
    const retentionHold = privacyQueue.filter(
      (record) => record.status === "retention_hold",
    ).length;
    const approved = privacyQueue.filter(
      (record) => record.status === "approved",
    ).length;
    // A held request was answered (Art. 12 Abs. 3 DSGVO); it is not late.
    const overdue = privacyQueue.filter(
      (record) =>
        record.is_overdue &&
        (record.status === "requested" || record.status === "approved"),
    ).length;

    return {
      requested,
      retentionHold,
      approved,
      overdue,
      open: requested + retentionHold + approved,
    };
  }, [privacyQueue]);

  const syncPatientQuery = useCallback(
    (value: string) => {
      const normalized = value.trim();
      const current = searchParams.get("patient") ?? "";
      if (normalized === current) {
        return;
      }

      const next = new URLSearchParams(searchParams);
      if (normalized) {
        next.set("patient", normalized);
      } else {
        next.delete("patient");
      }
      setSearchParams(next, { replace: true });
    },
    [searchParams, setSearchParams],
  );

  const loadPrivacyQueue = useCallback(async () => {
    setPrivacyQueueLoading(true);
    try {
      const items = await fetchCompliancePrivacyQueue<PrivacyRequestRecord>();
      setPrivacyQueue(items);
    } catch {
      setPrivacyQueue([]);
    } finally {
      setPrivacyQueueLoading(false);
    }
  }, []);

  // The patient whose history was last requested: opening the page with
  // ?patient=… loads it once (QA B-23 b: the history stayed empty).
  const requestedPatientRef = useRef("");
  const loadPatientWorkspace = useCallback(async (patientId: string) => {
    requestedPatientRef.current = patientId;
    setPatientLoading(true);
    setPatientError("");
    // A slower answer for the patient picked before never lands on the
    // patient picked now (QA 2026-10-12 B3-02).
    const stillRequested = () => requestedPatientRef.current === patientId;

    try {
      const privacyRequests =
        await fetchPatientCompliancePrivacyRequests<PrivacyRequestRecord>(patientId);
      if (stillRequested()) setPatientPrivacyRequests(privacyRequests);
    } catch (error) {
      if (stillRequested()) {
        setPatientPrivacyRequests([]);
        setPatientError(privacyRequestErrorMessage(error, t));
      }
    } finally {
      if (stillRequested()) setPatientLoading(false);
    }
  }, [t]);

  const [decisionReason, setDecisionReason] = useState("");
  const [reviewNote, setReviewNote] = useState("");
  // Restrict processing (Art. 18) while an erasure waits for open business:
  // only when the handler ticks it (QA 2026-10-12 B2-10).
  const [restrictDuringBusinessHold, setRestrictDuringBusinessHold] = useState(false);
  const [patientOptions, setPatientOptions] = useState<
    Array<{ id: string; label: string }>
  >([]);
  const [patientOptionsLoaded, setPatientOptionsLoaded] = useState(false);
  // A compliance handler without patient access (IT Admin) picks the patient
  // from the number-and-name lookup of the DSGVO page (QA E-41).
  const patientPickerPath = hasCapability(user, "patients.view")
    ? "/patients"
    : "/admin/compliance/patient-lookup";
  useEffect(() => {
    let cancelled = false;
    void apiFetch<Array<{ id: string; patient_id: string; first_name: string | null; last_name: string | null }>>(
      patientPickerPath,
    )
      .then((rows) => {
        if (cancelled) return;
        setPatientOptions(
          (rows ?? []).map((row) => ({
            id: row.id,
            label: `${row.patient_id} · ${[row.first_name, row.last_name].filter(Boolean).join(" ")}`,
          })),
        );
      })
      .catch(() => undefined)
      .finally(() => {
        if (!cancelled) setPatientOptionsLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [patientPickerPath]);

  // A patient missing from the picker (and without requests yet) is named
  // from the patient record, so the page never shows the raw record id.
  const [loadedPatient, setLoadedPatient] = useState<{
    id: string;
    patient_pid?: string | null;
    patient_name?: string | null;
  } | null>(null);
  const knownPatientLabel = resolveActivePatientLabel(
    activePatientId,
    patientOptions,
    patientPrivacyRequests,
  );
  const needsPatientLookup =
    Boolean(activePatientId) && patientOptionsLoaded && !patientLoading && !knownPatientLabel;
  useEffect(() => {
    if (!needsPatientLookup || loadedPatient?.id === activePatientId) return;
    let cancelled = false;
    void apiFetch<{ patient_id?: string | null; first_name?: string | null; last_name?: string | null }>(
      `/patients/${activePatientId}`,
    )
      .then((row) => {
        if (cancelled) return;
        setLoadedPatient({
          id: activePatientId,
          patient_pid: row?.patient_id,
          patient_name: [row?.first_name, row?.last_name].filter(Boolean).join(" "),
        });
      })
      .catch(() => {
        if (!cancelled) setLoadedPatient({ id: activePatientId });
      });
    return () => {
      cancelled = true;
    };
  }, [activePatientId, loadedPatient?.id, needsPatientLookup]);
  const activePatientLabel =
    knownPatientLabel ||
    resolveActivePatientLabel(
      activePatientId,
      [],
      [],
      loadedPatient?.id === activePatientId ? loadedPatient : null,
    ) ||
    "—";

  useEffect(() => {
    void loadPrivacyQueue();
  }, [loadPrivacyQueue]);

  useEffect(() => {
    if (!patientParam || requestedPatientRef.current === patientParam) {
      return;
    }

    setPatientInput(patientParam);
    setActivePatientId(patientParam);
    void loadPatientWorkspace(patientParam);
  }, [loadPatientWorkspace, patientParam]);

  const refreshWorkspace = useCallback(async () => {
    await Promise.all([
      loadPrivacyQueue(),
      activePatientId ? loadPatientWorkspace(activePatientId) : Promise.resolve(),
    ]);
  }, [activePatientId, loadPatientWorkspace, loadPrivacyQueue]);

  useRealtimeSubscription(COMPLIANCE_REALTIME_EVENTS, () => {
    clearApiCache("/admin/compliance/privacy-requests");
    if (activePatientId) {
      clearApiCache(`/admin/compliance/patient/${activePatientId}`);
    }
    void refreshWorkspace();
  });

  /**
   * One source of truth for the patient of the page: choosing a patient (in
   * the picker, or by loading a typed id) makes it the active patient and
   * loads its register at once; the previous patient's history is dropped
   * immediately (QA 2026-10-12 B3-02).
   */
  const selectPatient = (value: string) => {
    const targetPatientId = value.trim();
    setPatientInput(targetPatientId);
    setActionError("");

    if (!targetPatientId) {
      requestedPatientRef.current = "";
      setActivePatientId("");
      setPatientPrivacyRequests([]);
      setPatientError("");
      setPatientLoading(false);
      syncPatientQuery("");
      return;
    }

    setActivePatientId(targetPatientId);
    setPatientPrivacyRequests([]);
    syncPatientQuery(targetPatientId);
    void loadPatientWorkspace(targetPatientId);
  };

  const handleLoadPatientRegister = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    selectPatient(patientInput);
  };

  // The register acts only on the loaded patient the picker shows; while it
  // loads (or the typed id is not loaded yet) every action waits.
  const patientReady = registerPatientReady({
    activePatientId,
    pickedPatientId: patientInput,
    loading: patientLoading,
    error: patientError,
  });
  // The patient the open "new request" dialog names and files the request for.
  const [privacySheetPatient, setPrivacySheetPatient] = useState<{
    id: string;
    label: string;
  } | null>(null);

  const handleCreatePrivacyRequest = async () => {
    const target = privacySheetPatient;
    if (!target?.id) {
      setActionError(t.compliance_uuid_required);
      return;
    }

    // Type and source are chosen explicitly; nothing legal is pre-selected.
    if (!privacyRequestType || !privacyRequestSource) {
      return;
    }

    setPrivacyCreateBusy(true);
    setActionError("");

    try {
      // The request goes to the patient the dialog names, never to another
      // one picked or loaded meanwhile.
      await createPatientPrivacyRequest(target.id, {
        request_type: privacyRequestType,
        source: privacyRequestSource,
        reason: privacyReason.trim() || undefined,
      });

      setPrivacyReason("");
      setPrivacyRequestType("");
      setPrivacyRequestSource("");
      setPrivacySheetOpen(false);
      setPrivacySheetPatient(null);
      await Promise.all([
        loadPrivacyQueue(),
        requestedPatientRef.current === target.id
          ? loadPatientWorkspace(target.id)
          : Promise.resolve(),
      ]);
    } catch (error) {
      setActionError(privacyRequestErrorMessage(error, t));
    } finally {
      setPrivacyCreateBusy(false);
    }
  };

  const handleReviewPrivacyRequest = async (
    requestId: string,
    patientId: string,
    action: PrivacyReviewAction,
  ) => {
    const busyToken = `${requestId}:${action}`;
    setPrivacyActionBusy(busyToken);
    setActionError("");

    try {
      // The reason is what the data subject is told (Art. 12 Abs. 4 DSGVO);
      // the note stays internal.
      await reviewCompliancePrivacyRequest(requestId, {
        action,
        reason: action === "approve" ? undefined : decisionReason.trim() || undefined,
        note: reviewNote.trim() || undefined,
        restrict_processing: action === "hold" ? restrictDuringBusinessHold : undefined,
      });
      setDecisionReason("");
      setReviewNote("");
      setRestrictDuringBusinessHold(false);

      await Promise.all([
        loadPrivacyQueue(),
        activePatientId === patientId
          ? loadPatientWorkspace(patientId)
          : Promise.resolve(),
      ]);
      return true;
    } catch (error) {
      setActionError(privacyRequestErrorMessage(error, t));
      return false;
    } finally {
      setPrivacyActionBusy(null);
    }
  };

  const handleExecutePrivacyRequest = async (
    requestId: string,
    patientId: string,
    requestType: string,
  ) => {
    if (
      requestType === "erasure" &&
      !window.confirm(t.compliance_anonymize_confirm)
    ) {
      return false;
    }

    const busyToken = `${requestId}:execute`;
    setPrivacyActionBusy(busyToken);
    setActionError("");

    try {
      const payload = await executeCompliancePrivacyRequest<unknown>(requestId);
      setExportResult(privacyExecutionSummary(payload, t.uiText));

      await Promise.all([
        loadPrivacyQueue(),
        activePatientId === patientId
          ? loadPatientWorkspace(patientId)
          : Promise.resolve(),
      ]);
      return true;
    } catch (error) {
      setActionError(privacyRequestErrorMessage(error, t));
      return false;
    } finally {
      setPrivacyActionBusy(null);
    }
  };

  // Open requests are decided by the register roles; an approved one is
  // revised (hold / reject with a reason) only by CEO and IT admin.
  // The read-only register (CEO Assistant) decides nothing (QA B3-11).
  const canDecide = (record: PrivacyRequestRecord) =>
    !readOnly &&
    (record.status === "requested" ||
      record.status === "retention_hold" ||
      (record.status === "approved" &&
        (user?.role === "ceo" || user?.role === "it_admin")));
  const reasonGiven = decisionReason.trim().length >= 10;
  // The steps panel reloads the queue after recording the identity check.
  const latestReviewRecord = reviewSheetRecord
    ? (privacyQueue.find((record) => record.id === reviewSheetRecord.id) ??
      patientPrivacyRequests.find((record) => record.id === reviewSheetRecord.id) ??
      reviewSheetRecord)
    : null;
  const identityMissing = Boolean(
    latestReviewRecord?.identity_verification_required &&
      !latestReviewRecord.identity_verification,
  );
  // An erasure while the medical documentation must be kept (§ 630f BGB):
  // neither approved nor executed; restricted or rejected instead.
  const retentionBlocksErasure = Boolean(
    latestReviewRecord?.erasure_blocked_by_retention &&
      latestReviewRecord.patient_retention_until,
  );
  const retentionDate = compactDt(latestReviewRecord?.patient_retention_until);
  // The reason the patient reads is written in the patient's language.
  const patientReasonLanguage = patientTextLanguage(latestReviewRecord?.patient_languages);
  // Holding an erasure restricts processing until the retention ends.
  const holdLabel = retentionBlocksErasure
    ? uiText("privacy_hold_restrict", lang, { date: retentionDate })
    : t.compliance_hold;

  const reviewSheetImpactSummary = useMemo(() => {
    if (!latestReviewRecord) {
      return [];
    }
    return [
      `${t.compliance_col_due}: ${compactDt(latestReviewRecord.due_at)}`,
      `${t.compliance_col_retention_until}: ${compactDt(
        latestReviewRecord.patient_retention_until ?? latestReviewRecord.retention_until,
      )}`,
      `${uiText("privacy_source_label", lang)}: ${privacySourceLabel(
        latestReviewRecord.source,
        t,
        latestReviewRecord.created_via,
      )}`,
      `${t.compliance_col_linked_records}: ${recordSummaryLabel(
        latestReviewRecord.record_summary,
        t,
      )}`,
      `${t.compliance_col_notes}: ${privacyNotesLabel(latestReviewRecord, lang)}`,
    ];
  }, [latestReviewRecord, t]);

  const doExport = async () => {
    // The export is of the loaded patient the page names (QA B3-02).
    const targetPatientId = patientReady ? activePatientId.trim() : "";
    if (!targetPatientId) {
      setActionError(t.compliance_uuid_required);
      return;
    }

    setActionError("");
    setExportResult(null);

    try {
      const filename = await downloadPatientComplianceExport(targetPatientId);
      setExportResult(`${t.compliance_downloaded} ${filename}`);
    } catch (error) {
      // A refusal is explained in the UI language, never as the raw server
      // text "Insufficient permissions" (QA E2-08).
      const message =
        error instanceof ApiRequestError && error.status === 403
          ? t.uiText.compliance_export_forbidden
          : error instanceof Error
            ? error.message
            : String(error);
      setExportResult(`${t.admin_system_export_error_prefix}: ${message}`);
    }
  };

  const patientPrivacyColumns = useMemo<ColumnDef<PrivacyRequestRecord>[]>(() => [
    {
      id: "request",
      label: t.compliance_col_request,
      accessor: (record) => privacyRequestTypeLabel(record.request_type, t),
      required: true,
      pinned: "left",
      width: 240,
      render: (record) => (
        <div className="min-w-0">
          <div className="truncate text-foreground">
            {privacyRequestTypeLabel(record.request_type, t)}
          </div>
          <div className="truncate text-xs text-muted-foreground">
            {t.compliance_created_label} {compactDt(record.requested_at)}
          </div>
        </div>
      ),
    },
    {
      id: "status",
      label: t.compliance_col_status,
      accessor: (record) => privacyRecordStatusLabel(record, t, lang),
      width: 190,
      render: (record) => (
        <div className="flex min-w-0 items-center gap-1.5">
          <StatusChip tone={privacyStatusTone(record.status)}>
            {privacyRecordStatusLabel(record, t, lang)}
          </StatusChip>
          {record.manual_override ? (
            <span className="truncate text-xs text-muted-foreground">
              {t.compliance_manual_override}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: "requested_by",
      label: t.compliance_col_requested_by,
      accessor: (record) => record.requested_by_name,
      width: 170,
    },
    {
      id: "due_at",
      label: t.compliance_col_due,
      accessor: (record) => dateSortKey(record.due_at),
      width: 126,
      render: (record) => (
        <span className="font-mono text-xs text-muted-foreground">
          {compactDt(record.due_at)}
        </span>
      ),
    },
    {
      id: "retention_until",
      label: t.compliance_col_retention_until,
      accessor: (record) =>
        dateSortKey(record.patient_retention_until ?? record.retention_until),
      width: 150,
      render: (record) => (
        <span className="font-mono text-xs text-muted-foreground">
          {compactDt(record.patient_retention_until ?? record.retention_until)}
        </span>
      ),
    },
    {
      id: "linked_records",
      label: t.compliance_col_linked_records,
      accessor: (record) => recordSummaryLabel(record.record_summary, t),
      width: 142,
      render: (record) => (
        <span className="truncate text-xs text-muted-foreground">
          {recordSummaryLabel(record.record_summary, t)}
        </span>
      ),
    },
    {
      id: "notes",
      label: t.compliance_col_notes,
      accessor: (record) => privacyNotesLabel(record, lang),
      width: 240,
      render: (record) => (
        <span className="truncate text-xs text-muted-foreground">
          {privacyNotesLabel(record, lang)}
        </span>
      ),
    },
  ], [t]);

  const privacyQueueColumns = useMemo<ColumnDef<PrivacyRequestRecord>[]>(() => [
    {
      id: "patient",
      label: t.compliance_col_patient,
      accessor: (record) => patientLabel(record.patient_pid, record.patient_name),
      required: true,
      pinned: "left",
      width: 250,
      render: (record) => (
        <span className="truncate text-foreground">
          {patientLabel(record.patient_pid, record.patient_name)}
        </span>
      ),
    },
    {
      id: "request",
      label: t.compliance_col_request,
      accessor: (record) => privacyRequestTypeLabel(record.request_type, t),
      width: 220,
      render: (record) => (
        <div className="min-w-0">
          <div className="truncate text-foreground">
            {privacyRequestTypeLabel(record.request_type, t)}
          </div>
          <div className="truncate text-xs text-muted-foreground">
            {privacySourceLabel(record.source, t, record.created_via)}
          </div>
        </div>
      ),
    },
    {
      id: "status",
      label: t.compliance_col_status,
      accessor: (record) => privacyRecordStatusLabel(record, t, lang),
      width: 190,
      render: (record) => (
        <div className="flex min-w-0 items-center gap-1.5">
          <StatusChip tone={privacyStatusTone(record.status)}>
            {privacyRecordStatusLabel(record, t, lang)}
          </StatusChip>
          {record.is_overdue &&
          (record.status === "requested" || record.status === "approved") ? (
            <span className="truncate text-xs font-medium text-red-600">
              {t.compliance_stat_overdue}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: "due_at",
      label: t.compliance_col_due,
      accessor: (record) => dateSortKey(record.due_at),
      width: 126,
      render: (record) => (
        <span className="font-mono text-xs text-muted-foreground">
          {compactDt(record.due_at)}
        </span>
      ),
    },
    {
      id: "linked_records",
      label: t.compliance_col_linked_records,
      accessor: (record) => recordSummaryLabel(record.record_summary, t),
      width: 142,
      render: (record) => (
        <span className="truncate text-xs text-muted-foreground">
          {recordSummaryLabel(record.record_summary, t)}
        </span>
      ),
    },
    {
      id: "notes",
      label: t.compliance_col_notes,
      accessor: (record) => privacyNotesLabel(record, lang),
      width: 220,
      render: (record) => (
        <span className="truncate text-xs text-muted-foreground">
          {privacyNotesLabel(record, lang)}
        </span>
      ),
    },
    {
      id: "actions",
      label: t.compliance_col_actions,
      accessor: (record) => record.status,
      width: 160,
      render: (record) => {
        const isActionable =
          record.status === "requested" ||
          record.status === "retention_hold" ||
          (record.status === "approved" &&
            canExecutePrivacyRequest(user?.role, record.request_type));

        if (isActionable) {
          return (
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-8 rounded-lg"
              disabled={privacyActionBusy !== null}
              onClick={(event) => {
                event.stopPropagation();
                // A refusal of another request is not this request's error
                // (QA 2026-10-12 B2-13): each sheet opens without it.
                setActionError("");
                setDecisionReason("");
                setRestrictDuringBusinessHold(false);
                setReviewSheetRecord(record);
              }}
            >
              {t.activity_details}
            </Button>
          );
        }

        if (record.status === "completed" && record.executed_at) {
          return (
            <span className="truncate text-xs text-muted-foreground">
              {t.compliance_executed_label} {compactDt(record.executed_at)}
            </span>
          );
        }

        return <span className="text-xs text-muted-foreground">-</span>;
      },
    },
  ], [privacyActionBusy, t, user?.role]);

  const exportResultIsError =
    exportResult?.startsWith(`${t.admin_system_export_error_prefix}:`) ?? false;

  return (
    <div className="space-y-3">
      <PageHeader
        title={t.compliance_title}
        description={t.compliance_subtitle}
        actions={(
          <>
            <AdminGuideButton title={t.compliance_title} description={t.compliance_subtitle} />
            <Button
              type="button"
              variant="outline"
              className="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs"
              disabled={privacyQueueLoading}
              onClick={() => void refreshWorkspace()}
            >
              <RefreshCcw className="size-3.5" />
              {t.common_refresh}
            </Button>
          </>
        )}
      />

      <div className="min-w-0 space-y-3" data-testid="compliance-workspace">
      {readOnly ? <ReadOnlyBanner /> : null}

      {actionError ? <Banner tone="error">{actionError}</Banner> : null}

      <ComplianceSection
            icon={FileLock2}
            title={t.compliance_privacy_requests_title}
            accessory={(
              <div
                className="max-w-full break-words rounded-lg border border-border/60 bg-muted/25 px-2.5 py-1.5 text-xs font-medium text-foreground"
                data-testid="compliance-active-patient"
              >
                {activePatientLabel}
              </div>
            )}
          >
            {patientOptions.length > 0 ? (
              // Choosing a patient loads it at once: the picker never shows a
              // patient other than the one the page acts on (QA B3-02).
              <Field label={t.orders_patient} htmlFor="compliance-patient-id">
                <NativeComboboxSelect
                  id="compliance-patient-id"
                  data-readonly="exempt"
                  value={patientInput}
                  onChange={(event) => selectPatient(event.target.value)}
                  className="h-9 w-full rounded-lg bg-field text-[13px]"
                >
                  <option value="">{t.orders_patient}</option>
                  {patientOptions.map((option) => (
                    <option key={option.id} value={option.id}>
                      {option.label}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            ) : (
              <form
                className="grid gap-4 md:grid-cols-[minmax(0,1fr)_auto]"
                onSubmit={handleLoadPatientRegister}
              >
                <Field label={t.orders_patient} htmlFor="compliance-patient-id">
                  <Input
                    id="compliance-patient-id"
                    data-readonly="exempt"
                    placeholder={t.compliance_patient_uuid_placeholder}
                    value={patientInput}
                    onChange={(event) => setPatientInput(event.target.value)}
                    className="h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                  />
                </Field>
                <div className="flex items-end">
                  <Button type="submit" className="min-h-10 rounded-lg px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8">
                    {uiText("compliance_load_patient", lang)}
                  </Button>
                </div>
              </form>
            )}

            {patientError ? <Banner tone="error">{patientError}</Banner> : null}

            {readOnly ? null : (
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/70 bg-muted/20 p-3">
                <div className="space-y-1.5">
                  {activePatientId && !patientReady ? (
                    <p className="text-xs text-muted-foreground" data-testid="compliance-patient-not-ready">
                      {uiText("compliance_patient_not_loaded", lang)}
                    </p>
                  ) : null}
                </div>
                <Button
                  type="button"
                  className="min-h-10 rounded-lg px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                  data-testid="compliance-create-request"
                  disabled={privacyCreateBusy || !patientReady}
                  onClick={() => {
                    setActionError("");
                    setPrivacySheetPatient({ id: activePatientId, label: activePatientLabel });
                    setPrivacySheetOpen(true);
                  }}
                >
                  {t.compliance_create_request}
                </Button>
              </div>
            )}

            <AdminTableCard
              icon={History}
              title={
                activePatientId
                  ? uiText("privacy_history_of", lang, { patient: activePatientLabel })
                  : t.compliance_privacy_history
              }
              count={patientPrivacyRequests.length}
            >
              {patientLoading ? (
                <TabLoader />
              ) : patientPrivacyRequests.length === 0 ? (
                <div className="p-4">
                  <EmptyCell>
                    {activePatientId
                      ? t.compliance_no_privacy_requests
                      : t.compliance_load_patient_privacy_hint}
                  </EmptyCell>
                </div>
              ) : (
                <DataTableSurface
                  rows={patientPrivacyRequests}
                  columns={patientPrivacyColumns}
                  defaultDensity="compact"
                  defaultSort={[{ field: "due_at", dir: "asc" }]}
                  dictionary={t as unknown as Record<string, string>}
                  rowId={(record) => record.id}
                  tableClassName="min-h-[320px]"
                />
              )}
            </AdminTableCard>
          </ComplianceSection>

          <ComplianceSection icon={FileDown} title={t.compliance_export}>
            {canExportPatientData(user?.role) ? (
              // The export is of the patient loaded above, never of a second
              // picker that could name someone else (QA B3-02).
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/70 bg-muted/20 p-3">
                <div className="min-w-0 space-y-0.5">
                  <div className="text-xs text-muted-foreground">{t.orders_patient}</div>
                  <div className="text-sm font-medium text-foreground" data-testid="compliance-export-patient">
                    {activePatientLabel}
                  </div>
                </div>
                <Button
                  type="button"
                  className="min-h-10 rounded-lg px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                  disabled={!patientReady}
                  onClick={() => void doExport()}
                >
                  <Download className="mr-1 size-4" />
                  {t.compliance_export}
                </Button>
              </div>
            ) : (
              // QA E2-08: no button that only answers 403.
              <p
                className="rounded-xl border border-border/60 bg-card/60 px-3.5 py-3 text-sm text-muted-foreground"
                data-testid="compliance-export-not-available"
              >
                {t.uiText.compliance_export_ceo_pm_only}
              </p>
            )}
            {exportResult ? (
              exportResultIsError ? (
                <Banner tone="error">{exportResult}</Banner>
              ) : (
                <SuccessBanner>{exportResult}</SuccessBanner>
              )
            ) : null}
          </ComplianceSection>

          <ComplianceSection icon={ListChecks} title={t.compliance_privacy_review_queue} accessory={<StatusChip>{privacyQueue.length}</StatusChip>}>
            <div className="flex flex-wrap gap-2">
              <StatusChip tone={privacyCounters.requested ? "warning" : "neutral"}>{t.compliance_stat_requested}: {privacyCounters.requested}</StatusChip>
              <StatusChip tone={privacyCounters.retentionHold ? "warning" : "neutral"}>{t.compliance_stat_hold}: {privacyCounters.retentionHold}</StatusChip>
              <StatusChip tone={privacyCounters.approved ? "info" : "neutral"}>{t.compliance_stat_approved}: {privacyCounters.approved}</StatusChip>
              <StatusChip tone={privacyCounters.overdue ? "error" : "neutral"}>{t.compliance_stat_overdue}: {privacyCounters.overdue}</StatusChip>
            </div>
            <AdminTableCard
            >
              {privacyQueueLoading ? (
                <TabLoader />
              ) : privacyQueue.length === 0 ? (
                <div className="p-4">
                  <EmptyCell>{t.compliance_no_privacy_scope}</EmptyCell>
                </div>
              ) : (
                <DataTableSurface
                  rows={privacyQueue}
                  columns={privacyQueueColumns}
                  defaultDensity="compact"
                  defaultSort={[{ field: "due_at", dir: "asc" }]}
                  dictionary={t as unknown as Record<string, string>}
                  rowId={(record) => record.id}
                  tableClassName="min-h-[360px]"
                />
              )}
            </AdminTableCard>
          </ComplianceSection>

          <Dialog
            open={privacySheetOpen && privacySheetPatient !== null}
            onOpenChange={(open) => {
              setPrivacySheetOpen(open);
              if (!open) setPrivacySheetPatient(null);
            }}
          >
            <DialogContent
              overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
              className="flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] min-w-0 flex-col overflow-hidden p-0 pb-[var(--safe-area-bottom)] pl-[var(--safe-area-left)] pr-[var(--safe-area-right)] sm:w-[calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-[720px] sm:pb-0 sm:pl-0 sm:pr-0"
            >
              <AdminSheetScaffold
                icon={FilePlus2}
                headerClassName="border-b border-border bg-card py-3"
                bodyClassName="bg-muted/35 p-4 pb-[max(1rem,var(--safe-area-bottom))]"
                title={t.compliance_create_request}
                description={privacySheetPatient?.label ?? ""}
              >
                <section className="space-y-3 rounded-xl border border-border bg-card p-4">
                  <AdminSectionTitle icon={FileLock2}>{t.compliance_privacy_requests_title}</AdminSectionTitle>
                  {/* The dialog names the patient the request is filed for (QA B3-02). */}
                  <div
                    className="rounded-lg border border-border/60 bg-card px-3 py-2"
                    data-testid="privacy-request-dialog-patient"
                  >
                    <div className="text-xs text-muted-foreground">{t.orders_patient}</div>
                    <div className="text-sm font-semibold text-foreground">{privacySheetPatient?.label}</div>
                  </div>
                  {actionError ? <Banner tone="error">{actionError}</Banner> : null}
                  <Field label={t.compliance_request_type_label} required>
                    <NativeComboboxSelect
                      aria-label={t.compliance_request_type_label}
                      value={privacyRequestType}
                      onChange={(event) =>
                        setPrivacyRequestType((event.target.value ?? "") as PrivacyRequestType | "")
                      }
                      className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                    >
                      <option value="">{uiText("privacy_request_type_choose", lang)}</option>
                      {PRIVACY_REQUEST_TYPE_VALUES.map((value) => (
                        <option key={value} value={value}>
                          {privacyRequestTypeLabel(value, t)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={uiText("privacy_source_label", lang)} required>
                    <NativeComboboxSelect
                      aria-label={uiText("privacy_source_label", lang)}
                      value={privacyRequestSource}
                      onChange={(event) =>
                        setPrivacyRequestSource((event.target.value ?? "") as PrivacyRequestSource | "")
                      }
                      className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                    >
                      <option value="">{uiText("privacy_source_choose", lang)}</option>
                      <option value="patient_request">{uiText("privacy_source_option_patient", lang)}</option>
                      <option value="admin_intake">{uiText("privacy_source_option_agency", lang)}</option>
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={t.compliance_request_reason} htmlFor="privacy-request-reason">
                    <textarea
                      id="privacy-request-reason"
                      value={privacyReason}
                      onChange={(event) => setPrivacyReason(event.target.value)}
                      placeholder={t.compliance_request_reason_placeholder}
                      rows={3}
                      className={textareaClass}
                    />
                  </Field>
                  <Button
                    type="button"
                    className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                    disabled={privacyCreateBusy || !privacyRequestType || !privacyRequestSource}
                    onClick={() => void handleCreatePrivacyRequest()}
                  >
                    {privacyCreateBusy ? t.compliance_saving : t.compliance_create_request}
                  </Button>
                </section>
              </AdminSheetScaffold>
            </DialogContent>
          </Dialog>

          <Dialog
            open={Boolean(reviewSheetRecord)}
            onOpenChange={(open) => !open && setReviewSheetRecord(null)}
          >
            <DialogContent
              overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
              className="flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] min-w-0 flex-col overflow-hidden p-0 pb-[var(--safe-area-bottom)] pl-[var(--safe-area-left)] pr-[var(--safe-area-right)] sm:w-[calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-[720px] sm:pb-0 sm:pl-0 sm:pr-0"
            >
              {reviewSheetRecord ? (
                <AdminSheetScaffold
                icon={ClipboardCheck}
                headerClassName="border-b border-border bg-card py-3"
                bodyClassName="bg-muted/35 p-4 pb-[max(1rem,var(--safe-area-bottom))]"
                  title={t.compliance_privacy_review_queue}
                  description={patientLabel(
                    reviewSheetRecord.patient_pid,
                    reviewSheetRecord.patient_name,
                  )}
                >
                  <section className="space-y-3 rounded-xl border border-border bg-card p-4">
                    <AdminSectionTitle icon={ListChecks}>{t.compliance_privacy_review_queue}</AdminSectionTitle>
                    <div className="flex flex-wrap items-center gap-2">
                      <StatusChip tone={privacyStatusTone(reviewSheetRecord.status)}>
                        {privacyRecordStatusLabel(reviewSheetRecord, t, lang)}
                      </StatusChip>
                      <StatusChip>
                        {privacyRequestTypeLabel(reviewSheetRecord.request_type, t)}
                      </StatusChip>
                      {reviewSheetRecord.is_overdue ? (
                        <StatusChip tone="error">
                          {t.compliance_stat_overdue}
                        </StatusChip>
                      ) : null}
                    </div>

                    <div className="space-y-1.5 rounded-lg border border-border/60 bg-card p-3">
                      <p className="text-xs font-medium text-foreground">{t.compliance_impact_summary}</p>
                      {reviewSheetImpactSummary.map((line) => (
                        <p key={line} className="text-xs text-muted-foreground">
                          {line}
                        </p>
                      ))}
                    </div>

                    <PrivacyRequestSteps
                      key={reviewSheetRecord.id}
                      requestId={reviewSheetRecord.id}
                      status={reviewSheetRecord.status}
                      facts={reviewSheetRecord}
                      t={t}
                      readOnly={readOnly}
                      onRecorded={loadPrivacyQueue}
                    />

                    {actionError ? <Banner tone="error">{actionError}</Banner> : null}

                    {retentionBlocksErasure ? (
                      <Banner tone="warning" withIcon>
                        <div className="space-y-1" data-testid="privacy-retention-block">
                          <p>
                            {uiText("privacy_erasure_blocked_by_retention", lang, {
                              date: retentionDate,
                            })}
                          </p>
                          <p className="text-xs">{uiText("privacy_hold_restrict_hint", lang)}</p>
                        </div>
                      </Banner>
                    ) : reviewSheetRecord.request_type === "erasure" ? (
                      <Banner tone="warning" withIcon>
                        {t.compliance_anonymize_confirm}
                      </Banner>
                    ) : null}

                    {canDecide(reviewSheetRecord) ? (
                      <div className="space-y-2">
                        <Field
                          label={uiText("privacy_decision_reason", lang)}
                          htmlFor="privacy-decision-reason"
                        >
                          <textarea
                            id="privacy-decision-reason"
                            value={decisionReason}
                            onChange={(event) => setDecisionReason(event.target.value)}
                            rows={3}
                            maxLength={2000}
                            className={textareaClass}
                          />
                        </Field>
                        {retentionBlocksErasure ? (
                          <div className="flex flex-wrap items-center gap-2">
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 rounded-lg"
                              data-testid="privacy-insert-retention-reason"
                              onClick={() =>
                                setDecisionReason(
                                  retentionHoldReasonText(patientReasonLanguage, retentionDate),
                                )
                              }
                            >
                              {uiText("privacy_retention_reason_insert", lang)}
                            </Button>
                            <span className="text-xs text-muted-foreground">
                              {uiText("privacy_reason_patient_language", lang, {
                                language: patientTextLanguageName(patientReasonLanguage, lang),
                              })}
                            </span>
                          </div>
                        ) : offersOpenBusinessHold(latestReviewRecord ?? reviewSheetRecord) ? (
                          // Only while orders or invoices are open (QA B3-05).
                          <div className="space-y-2" data-testid="privacy-open-business-hold">
                            <div className="flex flex-wrap items-center gap-2">
                              <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="h-8 rounded-lg"
                                data-testid="privacy-insert-open-business-reason"
                                onClick={() =>
                                  setDecisionReason(openBusinessHoldReasonText(patientReasonLanguage))
                                }
                              >
                                {uiText("privacy_open_business_reason_insert", lang)}
                              </Button>
                              <span className="text-xs text-muted-foreground">
                                {uiText("privacy_reason_patient_language", lang, {
                                  language: patientTextLanguageName(patientReasonLanguage, lang),
                                })}
                              </span>
                            </div>
                            <label className="flex min-h-10 items-start gap-2.5 text-xs text-foreground pointer-coarse:min-h-11 lg:pointer-fine:min-h-0">
                              <input
                                type="checkbox"
                                className="mt-0.5 size-4 shrink-0 accent-primary"
                                checked={restrictDuringBusinessHold}
                                onChange={(event) => setRestrictDuringBusinessHold(event.target.checked)}
                              />
                              <span>{uiText("privacy_open_business_restrict", lang)}</span>
                            </label>
                          </div>
                        ) : null}
                        <Field label={uiText("privacy_internal_note", lang)} htmlFor="privacy-review-note">
                          <textarea
                            id="privacy-review-note"
                            value={reviewNote}
                            onChange={(event) => setReviewNote(event.target.value)}
                            rows={2}
                            maxLength={2000}
                            className={textareaClass}
                          />
                        </Field>
                      </div>
                    ) : null}

                    {reviewSheetRecord.status === "approved" && canDecide(reviewSheetRecord) ? (
                      <div className="flex flex-wrap gap-2">
                        {(["hold", "reject"] as const).map((action) => (
                          <Button
                            key={action}
                            type="button"
                            variant="outline"
                            className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                            disabled={privacyActionBusy !== null || !reasonGiven}
                            onClick={async () => {
                              const ok = await handleReviewPrivacyRequest(
                                reviewSheetRecord.id,
                                reviewSheetRecord.patient_id,
                                action,
                              );
                              if (ok) {
                                setReviewSheetRecord(null);
                              }
                            }}
                          >
                            {privacyActionBusy === `${reviewSheetRecord.id}:${action}`
                              ? t.compliance_saving
                              : action === "hold"
                                ? holdLabel
                                : t.compliance_reject}
                          </Button>
                        ))}
                      </div>
                    ) : null}

                    {/* Approving stays possible; what it will not yet allow is said before it (QA 2026-11-01). */}
                    {!readOnly && reviewSheetRecord.status !== "approved" && identityMissing ? (
                      <Banner tone="warning">{uiText("privacy_approve_identity_open", lang)}</Banner>
                    ) : null}
                    {/* Art. 18 runs without the check (it protects the person); staff still see it is open (X2 bug 9). */}
                    {!readOnly &&
                    reviewSheetRecord.status !== "approved" &&
                    latestReviewRecord?.request_type === "restriction" &&
                    latestReviewRecord.source === "patient_request" &&
                    !latestReviewRecord.identity_verification ? (
                      <Banner tone="warning">{uiText("privacy_approve_restriction_identity_open", lang)}</Banner>
                    ) : null}
                    {!readOnly &&
                    reviewSheetRecord.status === "requested" &&
                    reviewSheetRecord.request_type === "erasure" &&
                    latestReviewRecord?.patient_open_business ? (
                      <Banner tone="warning">{uiText("privacy_approve_business_open", lang)}</Banner>
                    ) : null}

                    {!readOnly &&
                    (reviewSheetRecord.status === "requested" ||
                      reviewSheetRecord.status === "retention_hold") ? (
                      <div className="flex flex-wrap gap-2">
                        <Button
                          type="button"
                          className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                          disabled={privacyActionBusy !== null || retentionBlocksErasure}
                          onClick={async () => {
                            const ok = await handleReviewPrivacyRequest(
                              reviewSheetRecord.id,
                              reviewSheetRecord.patient_id,
                              "approve",
                            );
                            if (ok) {
                              setReviewSheetRecord(null);
                            }
                          }}
                        >
                          {privacyActionBusy === `${reviewSheetRecord.id}:approve`
                            ? t.compliance_saving
                            : t.compliance_approve}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                          disabled={privacyActionBusy !== null}
                          onClick={async () => {
                            const ok = await handleReviewPrivacyRequest(
                              reviewSheetRecord.id,
                              reviewSheetRecord.patient_id,
                              "hold",
                            );
                            if (ok) {
                              setReviewSheetRecord(null);
                            }
                          }}
                        >
                          {privacyActionBusy === `${reviewSheetRecord.id}:hold`
                            ? t.compliance_saving
                            : holdLabel}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                          disabled={privacyActionBusy !== null || !reasonGiven}
                          onClick={async () => {
                            const ok = await handleReviewPrivacyRequest(
                              reviewSheetRecord.id,
                              reviewSheetRecord.patient_id,
                              "reject",
                            );
                            if (ok) {
                              setReviewSheetRecord(null);
                            }
                          }}
                        >
                          {privacyActionBusy === `${reviewSheetRecord.id}:reject`
                            ? t.compliance_saving
                            : t.compliance_reject}
                        </Button>
                      </div>
                    ) : null}

                    {reviewSheetRecord.status === "approved" && identityMissing ? (
                      <Banner tone="warning">{uiText("privacy_identity_required", lang)}</Banner>
                    ) : null}

                    {reviewSheetRecord.status === "approved" &&
                    canExecutePrivacyRequest(
                      user?.role,
                      reviewSheetRecord.request_type,
                    ) ? (
                      <Button
                        type="button"
                        variant={
                          reviewSheetRecord.request_type === "erasure"
                            ? "destructive"
                            : "outline"
                        }
                        className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                        disabled={
                          privacyActionBusy !== null || identityMissing || retentionBlocksErasure
                        }
                        onClick={async () => {
                          const ok = await handleExecutePrivacyRequest(
                            reviewSheetRecord.id,
                            reviewSheetRecord.patient_id,
                            reviewSheetRecord.request_type,
                          );
                          if (ok) {
                            setReviewSheetRecord(null);
                          }
                        }}
                      >
                        {reviewSheetRecord.request_type === "erasure" ? (
                          <ShieldAlert className="mr-1 size-4" />
                        ) : null}
                        {privacyActionBusy === `${reviewSheetRecord.id}:execute`
                          ? t.compliance_executing
                          : t.compliance_execute}
                      </Button>
                    ) : null}
                  </section>
                </AdminSheetScaffold>
              ) : null}
            </DialogContent>
          </Dialog>

      {/* Consents and recipients of the loaded patient; the revoke dialog
          names that patient (QA B3-02). The CEO Assistant reads them (B3-11). */}
      <PatientPrivacySections
        patientId={activePatientId}
        patientLabel={activePatientLabel}
        canManageConsents={user?.role === "ceo" || user?.role === "patient_manager"}
        canViewConsents={
          user?.role === "ceo" ||
          user?.role === "patient_manager" ||
          hasCapability(user, "compliance.view")
        }
        actionsDisabled={!patientReady}
      />

      <IncidentRegisterSection
        canManage={user?.role === "ceo" || user?.role === "it_admin"}
        canView={hasCapability(user, "compliance.view")}
      />
      </div>
    </div>
  );
}

export function AdminCompliancePage(...args: Parameters<typeof useAdminCompliancePageContent>) {
  return useAdminCompliancePageContent(...args);
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  privacySourceLabel,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
