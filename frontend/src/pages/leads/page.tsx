import { portalFilterClass } from "@/components/ui/portal-tab-style";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { existingParentPatientFromError } from "./model/parent-profile-reuse";
import {
  leadSourcePersonFromSearchParams,
  newRequestForPersonHref,
  withoutLeadSourcePersonParams,
  type LeadSourcePerson,
} from "./model/lead-source-person";
import { toast } from "@/components/ui/toast";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { EmailDomainWarning, knownNoMailEmailError } from "@/components/email-domain-warning";
import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import {
  ArrowRight,
  ClipboardCheck,
  ScanText,
  LoaderCircle,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  UserPlus,
  X,
  LayoutDashboard,
  Route,
  type LucideIcon,
  FileCheck2,
  ShieldQuestionMark,
  BookUser,
} from "lucide-react";

import {
  AdminSheetScaffold,
  AdminTableCard,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { RowExpandButton } from "@/components/data-table/row-expand-button";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  countryCodeForDisplay,
  countryNameForDisplay,
} from "@/components/ui/country-select";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import {
  Sheet,
  SheetContent,
} from "@/components/ui/sheet";
import {
  Banner as ShellBanner,
  PageHeader,
  StatusBadge,
  SuccessBanner,
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useSecurePersistedState } from "@/lib/secure-persist";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { formatUiText, uiText, useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { PORTAL_REQUEST_CHANGED_EVENT } from "@/lib/portal-requests";
import { PortalRequestPill } from "@/components/portal-request-pill";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { LinkedTasksSection } from "@/pages/concierge/linked-tasks-section";
import type { CreateLeadBody, LeadDetail, LeadsStats } from "@/lib/api/types";
import { cn } from "@/lib/utils";
import {
  complianceTone,
  daysInStatus,
  daysInStatusLabel,
  daysUntilRetentionDeadline,
  failedOutcomeTone,
  leadRowAccent,
  leadSourceTone,
  leadStatusTone,
  retentionCountdownHint,
  retentionCountdownLabel,
  retentionDeadlineNotice,
} from "./appearance/status-appearance";
import {
  convertLead,
  createLead,
  downloadLeadAttachment,
  fetchLeadDetail,
  fetchLeads,
  promoteLeadToConsole,
  resolveFailedLead,
  updateLeadGate,
  updateLeadStatus,
} from "./data/leads-api";
import { attachmentImportRefusalLabel } from "./model/lead-attachment-import";
import {
  COMPLIANCE_OPTIONS,
  DEFAULT_FILTERS,
  LEGAL_SEX_OPTIONS,
  LEAD_SOURCE_SELECT_OPTIONS,
  LEAD_TYPE_OPTIONS,
  STATUS_OPTIONS,
  blankFailedLeadResolutionForm,
  blankLeadForm,
  buildLeadAccessSearchParams,
  buildLeadsPath,
  complianceOptionSelectable,
  complianceSignedWithoutDocument,
  filterLeadsByContact,
  filterLeadsByPeriod,
  leadListPeriodFromSearchParams,
  formatSize,
  leadErrorMessage,
  leadListShowsConverted,
  leadTypeFromLead,
  leadPermissions,
  prioritizeLeadById,
  resolveInitialLeadFilters,
  sanctionsConfirmedReasonText,
  leadServerFieldError,
  leadToGateForm,
  nonempty,
  useLeadLabels,
  type PersistedLeadFilters,
} from "./model/leads-model";
import {
  EARLIEST_GATE_BIRTH_DATE,
  GATE_SERVER_FIELDS,
  formAfterBackgroundReload,
  leadGateFormErrors,
  type LeadGateErrors,
  type LeadGateField,
} from "./model/lead-gate-form";
import { isMinor, preferredLanguageOptions } from "./model/lead-wizard.model";
import { trustedContactRelationLabel } from "./model/lead-trusted-contacts";
import { LANGUAGE_OPTIONS, englishLanguageName, languageLabel } from "@/components/ui/language-multi-select";
import { CountrySelect } from "@/components/ui/country-select";

/** Ids of the controls of «Данные для квалификации» (labels, errors, focus). */
const GATE_FIELD_IDS: Record<LeadGateField, string> = {
  email: "lead-gate-email",
  phone: "lead-gate-phone",
  dateOfBirth: "lead-gate-date-of-birth",
  legalSex: "lead-gate-legal-sex",
};
import type {
  FailedLeadResolutionForm,
  LeadFilters,
  LeadForm,
  LeadGateForm,
  LeadListItem,
} from "./model/types";
import {
  canIssueLeadPortalPassword,
  leadPortalStatus,
  leadPortalStatusLabel,
  type LeadPortalStatus,
} from "./model/lead-portal-access";
import { LeadPortalAccessDetail, PortalCredentialsDialog, type PortalCredentials } from "./ui/lead-portal-access";
import { LeadConfirmDialog } from "./ui/lead-confirm-dialog";
import { OverlayDirtyBaseline } from "./ui/overlay-dirty-baseline";
import { LeadUncountedParentsNotice } from "./ui/lead-uncounted-parents-notice";
import { ServicesInternalNoteField } from "./ui/lead-wizard-visibility";
import { LeadIdentityDocumentsBlock } from "./ui/lead-identity-documents-block";
import { CustomFieldsSection } from "@/components/custom-fields/custom-fields-section";
import {
  LEAD_PURGED_EVENT,
  LEAD_TIME_REFRESH_EVENTS,
  leadPurgedTitle,
  purgedLeadIds,
} from "./model/lead-time-events";
import { deletedLeadLabel, isAnonymizedLead, leadDisplayName, leadListName, leadSortName } from "./model/lead-display-name";
import {
  LEAD_FAILURE_REASONS,
  LEAD_FAILURE_REASON_MAX_LENGTH,
  LEAD_FAILURE_REASON_OTHER,
  leadFailureReasonDraft,
  leadFailureReasonError,
  leadFailureReasonLabel,
  leadFailureReasonOtherLabel,
  leadFailureReasonValue,
  leadLifecycleNoteLabel,
  type LeadFailureReasonDraft,
} from "./model/lead-failure-reasons";
import { LeadSanctionsBadge, useLeadSanctionsFlags } from "@/pages/sanctions/components";
const PORTAL_STATUS_DOT: Record<LeadPortalStatus, string> = {
  none: "bg-transparent",
  disabled: "bg-rose-500",
  never_logged_in: "bg-amber-400",
  password_pending: "bg-amber-400",
  active: "bg-emerald-500",
};
const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;
const LEAD_DEFAULT_FROZEN_COLUMNS = ["lead"];
const LEAD_MAX_FROZEN_COLUMNS = 2;
const LEAD_PAGE_SIZE = 50;
const FAILED_OUTCOME_OPTIONS = ["archived", "delete_anonymized"] as const;
const ACTIVE_WIZARD_LEAD_STATUSES = new Set(["new", "in_progress", "qualified"]);
let leadWizardModulePromise: Promise<typeof import("./ui/lead-wizard")> | null = null;

function loadLeadWizardModule() {
  leadWizardModulePromise ??= import("./ui/lead-wizard");
  return leadWizardModulePromise;
}

function preloadLeadWizard() {
  void loadLeadWizardModule();
}

const LeadWizard = lazy(() =>
  loadLeadWizardModule().then((module) => ({ default: module.LeadWizard })),
);

type LeadPaneTab = "overview" | "process" | "qualification" | "details";
type LeadTypeTone = "warning" | "brand" | "info" | "neutral";
const LEAD_REALTIME_EVENTS = [
  "lead.created",
  "lead.updated",
  "lead.status_changed",
  "lead.payment_status_changed",
  "lead.promoted_to_console",
  "lead.converted",
  "lead.failed_resolved",
  // The client's cabinet (sent request, uploads): the row's portal summary follows (QA 2026-10-30).
  "lead.portal_updated",
  // An open request from the lead cabinet appeared or closed (owner 2026-12-10).
  PORTAL_REQUEST_CHANGED_EVENT,
  // Timed events of the background jobs (owner request 2026-10-26): the
  // deletion warning, the 18th birthday — and the automatic deletion.
  ...LEAD_TIME_REFRESH_EVENTS,
  LEAD_PURGED_EVENT,
] as const;

/**
 * A consent given in the client's form never sets the lead's own flag; the server's
 * readiness counts both (QA 2026-10-31: «Нет» on the sheet though it was given).
 */
function leadConsentGiven(lead: LeadDetail, key: "healthcare_consent" | "privacy_consent") {
  return lead.readiness.checks.some((check) => check.key === key && check.passed);
}

function shouldOpenWizardFromRow(lead: LeadListItem, canConvert: boolean) {
  return canConvert &&
    ACTIVE_WIZARD_LEAD_STATUSES.has(lead.qualification_status) &&
    (!lead.failed_outcome || lead.failed_outcome.status === "none");
}

function leadTypeTone(type: string): LeadTypeTone {
  if (type === "form") return "warning";
  if (type === "questionnaire") return "brand";
  if (type === "console") return "info";
  return "neutral";
}

function omitZeroPlaceholder(value: string | null | undefined) {
  const trimmed = value?.trim();
  return trimmed && /^0+$/.test(trimmed) ? null : value;
}

function rawLeadPayloadText(detail: LeadDetail, key: string) {
  const rawPayload = detail.raw_payload;
  if (!rawPayload || typeof rawPayload !== "object" || !("payload" in rawPayload)) {
    return null;
  }
  const payload = (rawPayload as { payload?: unknown }).payload;
  if (!payload || typeof payload !== "object" || !(key in payload)) {
    return null;
  }
  const value = (payload as Record<string, unknown>)[key];
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function normalizeDisplayDate(value: string | null | undefined) {
  const trimmed = value?.trim();
  if (!trimmed) return null;
  const dmy = /^(\d{2})[./](\d{2})[./](\d{4})$/.exec(trimmed);
  if (dmy) {
    return `${dmy[3]}-${dmy[2]}-${dmy[1]}`;
  }
  return trimmed;
}

function leadDetailDateOfBirth(detail: LeadDetail) {
  return detail.date_of_birth ?? normalizeDisplayDate(rawLeadPayloadText(detail, "dateOfBirth"));
}

function cardClass(extra?: string) {
  return cn(extra);
}

function Banner({
  tone,
  children,
}: {
  tone: "error" | "warning" | "success";
  children: ReactNode;
}) {
  if (tone === "success") {
    return <SuccessBanner>{children}</SuccessBanner>;
  }
  return <ShellBanner tone={tone}>{children}</ShellBanner>;
}

type LeadsListState = {
  version: number;
  leads: LeadListItem[];
  loading: boolean;
  error: string;
  stats: LeadsStats | null;
};

type LeadsDetailState = {
  detailOpen: boolean;
  selectedLeadId: string;
  detail: LeadDetail | null;
  detailLoading: boolean;
  detailError: string;
};

type LeadsListPatch =
  | Partial<LeadsListState>
  | ((current: LeadsListState) => Partial<LeadsListState>);

type LeadsDetailPatch =
  | Partial<LeadsDetailState>
  | ((current: LeadsDetailState) => Partial<LeadsDetailState>);

/**
 * The failed-flow form: `reason` holds the chosen entry of
 * `LEAD_FAILURE_REASONS` ("" while none, "other" for «Другое») and
 * `reasonText` the text of «Другое» (QA 2026-10-11, A-39a).
 */
type FailedLeadForm = FailedLeadResolutionForm & { reasonText: string };
/** The fields of the failed-flow form that come from the lead. */
type LoadedFailedLeadFields = { reason: string; reasonText: string; note: string };

function blankFailedLeadForm(): FailedLeadForm {
  return { ...blankFailedLeadResolutionForm(), reasonText: "" };
}

type LeadsUiState = {
  successMessage: string;
  pendingConvertLead: LeadListItem | null;
  createOpen: boolean;
  createBusy: boolean;
  createError: string;
  createForm: LeadForm;
  paneTab: LeadPaneTab;
  gateForm: LeadGateForm | null;
  gateBusy: boolean;
  failedLeadForm: FailedLeadForm;
  failedLeadBusy: boolean;
  actionBusy: string | null;
};

type LeadsUiPatch =
  | Partial<LeadsUiState>
  | ((current: LeadsUiState) => Partial<LeadsUiState>);

function leadsListReducer(
  state: LeadsListState,
  patch: LeadsListPatch,
): LeadsListState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function leadsDetailReducer(
  state: LeadsDetailState,
  patch: LeadsDetailPatch,
): LeadsDetailState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function leadsUiReducer(
  state: LeadsUiState,
  patch: LeadsUiPatch,
): LeadsUiState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function createLeadsUiFieldPatch<K extends keyof LeadsUiState>(
  field: K,
  value: SetStateAction<LeadsUiState[K]>,
): LeadsUiPatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: LeadsUiState[K]) => LeadsUiState[K])(current[field])
        : value;
    return { [field]: nextValue } as Partial<LeadsUiState>;
  };
}

function useLeadsPageContent() {
  const {
    complianceStatusLabel,
    computeLeadConversionGate,
    dashOrValue,
    failedOutcomeLabel,
    formatDate,
    formatDateTime,
    leadInsuranceCoverageLabel,
    leadLanguageLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadMedicalRecordsLabel,
    leadPreferredLocationLabel,
    leadProgramServiceLabel,
    leadReadinessCheckLabel,
    leadReadinessReasonLabel,
    leadSourceLabel,
    leadStageLabel,
    leadTransitionKindLabel,
    leadTypeLabel,
    leadVisitTimingLabel,
    legalSexLabel,
    statusLabel,
    yesNo,
  } = useLeadLabels();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const tx = useCallback((ru: string, de: string) => (lang === "de" ? de : ru), [lang]);
  const localizeLeadError = useCallback(
    (error: unknown, fallback = "") => leadErrorMessage(
      error,
      (ru, de) => (lang === "de" ? de : ru),
      fallback,
    ),
    [lang],
  );
  const leadColumnGroupLabels = useMemo(
    () => ({
      identity: t.lead_column_group_identity,
      qualification: t.lead_column_group_qualification,
      contact: t.lead_column_group_contact,
      origin: t.lead_column_group_origin,
      lifecycle: t.lead_column_group_lifecycle,
    }),
    [t],
  );
  // The columns carry the translated group name (see `leadColumns`); the columns menu looks it up by that name.
  const leadColumnGroupLabelsByName = useMemo(
    () => Object.fromEntries(Object.values(leadColumnGroupLabels).map((label) => [label, label])),
    [leadColumnGroupLabels],
  );
  const { staffGo, canStaffPath } = useStaffNavigate();
  const [existingParentPatientId, setExistingParentPatientId] = useState<string | null>(null);
  const [wizardLeadId, setWizardLeadId] = useState<string | null>(null);
  // A change the list skipped while the wizard was open (the wizard reloads only its own lead).
  const listStaleWhileWizardRef = useRef(false);
  // «Данные для квалификации»: what the form or the server refused, at the field.
  const [gateErrors, setGateErrors] = useState<LeadGateErrors>({});
  // Why the birth-date field did not take what was typed (DD.MM.YYYY).
  const [gateBirthDateEntryError, setGateBirthDateEntryError] = useState<string | null>(null);
  // A save of the form that failed for another reason, shown above the form.
  const [gateSaveError, setGateSaveError] = useState("");
  // What the forms of the open lead were last filled from, and whether the next load
  // replaces them (after an own save): see the effect on `detail` (QA 2026-11-10, C-F2).
  const loadedLeadFormsRef = useRef<{ leadId: string; gate: LeadGateForm; failed: LoadedFailedLeadFields } | null>(null);
  const takeStoredLeadFormsRef = useRef(false);
  // Bumped when the forms are filled from the server (another lead, or the load after
  // an own save): the card counts as unchanged from there (QA F-C1).
  const [leadFormsBaselineVersion, bumpLeadFormsBaseline] = useReducer(
    (version: number) => version + 1,
    0,
  );
  const [newLeadWizardOpen, setNewLeadWizardOpen] = useState(false);
  // A fresh wizard per "Новый лид": an open lead's wizard state must never carry
  // over into the new person (QA 2026-10-10, the new data overwrote the open lead).
  const [newLeadWizardSession, setNewLeadWizardSession] = useState(0);
  // «Новая заявка для этого человека»: the relation / contact the new lead is
  // prefilled from, taken from the query the patient card or a wizard opened.
  const [newLeadSourcePerson, setNewLeadSourcePerson] = useState<LeadSourcePerson | null>(null);
  const failedLoadMessage = t.common_failed_load;
  const [searchParams, setSearchParams] = useSearchParams();
  const permissions = useMemo(() => leadPermissions(user), [user]);
  // `leads.view` without `leads.edit`: nothing is changed. The concierge has the service
  // grid only; the CEO Assistant also opens the lead card, read-only (`permissions.canOpen`).
  const isConciergeReadOnly = permissions.canViewPage && !permissions.canEdit;
  const conciergeTabsRef = useRef<HTMLDivElement | null>(null);
  const conciergeTabPillRef = useRef<HTMLSpanElement | null>(null);
  const conciergeTabPillReadyRef = useRef(false);
  useEffect(() => {
    if (!permissions.canConvert) return;
    preloadLeadWizard();
  }, [permissions.canConvert]);
  const [persistedLeadFilters, setPersistedLeadFilters] = useSecurePersistedState<PersistedLeadFilters>(
    "leads.filters",
    {
      status: DEFAULT_FILTERS.status,
      leadType: DEFAULT_FILTERS.leadType,
      source: DEFAULT_FILTERS.source,
      country: DEFAULT_FILTERS.country,
      includeArchived: DEFAULT_FILTERS.includeArchived,
    },
    {
      schemaVersion: 2,
      keepOnSignOut: true,
      validate: (value): value is PersistedLeadFilters =>
        Boolean(value) &&
        typeof value === "object" &&
        typeof (value as Record<string, unknown>).status === "string" &&
        typeof (value as Record<string, unknown>).leadType === "string" &&
        typeof (value as Record<string, unknown>).source === "string" &&
        typeof (value as Record<string, unknown>).country === "string" &&
        typeof (value as Record<string, unknown>).includeArchived === "string",
    },
  );
  // A «Passwort vergessen?» deep-link (`?access=<id>`) clears remembered filters
  // and pins the target lead to row #1 until collapsed or filtered away.
  const [accessTargetLeadId, setAccessTargetLeadId] = useState<string | null>(() => searchParams.get("access"));
  const [filters, setFiltersState] = useState<LeadFilters>(() =>
    resolveInitialLeadFilters(searchParams, persistedLeadFilters),
  );
  const setFilters: typeof setFiltersState = useCallback(
    (value: LeadFilters | ((prev: LeadFilters) => LeadFilters)) => {
      setAccessTargetLeadId(null);
      setFiltersState((prev) => {
        const next = typeof value === "function" ? (value as (p: LeadFilters) => LeadFilters)(prev) : value;
        setPersistedLeadFilters({
          status: next.status,
          leadType: next.leadType,
          source: next.source,
          country: next.country,
          includeArchived: next.includeArchived,
        });
        return next;
      });
    },
    [setPersistedLeadFilters],
  );
  const deferredSearch = useDeferredValue(filters.search);
  const [listState, dispatchListState] = useReducer(
    leadsListReducer,
    undefined,
    () => ({
      version: 0,
      leads: [],
      loading: true,
      error: "",
      stats: null,
    }),
  );
  const {
    version,
    leads,
    loading,
    error,
  } = listState;
  const setVersion = (nextValue: SetStateAction<number>) => {
    dispatchListState((current) => ({
      version:
        typeof nextValue === "function"
          ? nextValue(current.version)
          : nextValue,
    }));
  };
  // The list skipped changes while the wizard was open: reloaded once it closes, whichever way.
  useEffect(() => {
    if (wizardLeadId || !listStaleWhileWizardRef.current) return;
    listStaleWhileWizardRef.current = false;
    clearApiCache("/leads");
    setVersion((current) => current + 1);
  }, [wizardLeadId]);

  const setError = (nextValue: SetStateAction<string>) => {
    dispatchListState((current) => ({
      error:
        typeof nextValue === "function"
          ? nextValue(current.error)
          : nextValue,
    }));
  };
  const [uiState, dispatchUiState] = useReducer(
    leadsUiReducer,
    undefined,
    (): LeadsUiState => ({
      successMessage: "",
      pendingConvertLead: null,
      createOpen: false,
      createBusy: false,
      createError: "",
      createForm: blankLeadForm(),
      paneTab: "overview",
      gateForm: null,
      gateBusy: false,
      failedLeadForm: blankFailedLeadForm(),
      failedLeadBusy: false,
      actionBusy: null,
    }),
  );
  const {
    successMessage,
    pendingConvertLead,
    createOpen,
    createBusy,
    createError,
    createForm,
    paneTab,
    gateForm,
    gateBusy,
    failedLeadForm,
    failedLeadBusy,
    actionBusy,
  } = uiState;
  const setLeadUiField = <K extends keyof LeadsUiState>(
    field: K,
    value: SetStateAction<LeadsUiState[K]>,
  ) => dispatchUiState(createLeadsUiFieldPatch(field, value));
  const setSuccessMessage = (value: SetStateAction<string>) =>
    setLeadUiField("successMessage", value);
  const [convertError, setConvertError] = useState("");
  const convertInFlightRef = useRef(false);
  const setPendingConvertLead = (value: SetStateAction<LeadListItem | null>) => {
    setConvertError("");
    setLeadUiField("pendingConvertLead", value);
  };
  const setCreateOpen = (value: SetStateAction<boolean>) =>
    setLeadUiField("createOpen", value);
  const setCreateBusy = (value: SetStateAction<boolean>) =>
    setLeadUiField("createBusy", value);
  const setCreateError = (value: SetStateAction<string>) =>
    setLeadUiField("createError", value);
  const setCreateForm = (value: SetStateAction<LeadForm>) =>
    setLeadUiField("createForm", value);

  const [detailState, dispatchDetailState] = useReducer(
    leadsDetailReducer,
    undefined,
    () => ({
      detailOpen: false,
      selectedLeadId: "",
      detail: null,
      detailLoading: false,
      detailError: "",
    }),
  );
  const {
    detailOpen,
    selectedLeadId,
    detail,
    detailLoading,
    detailError,
  } = detailState;
  const setDetailOpen = (nextValue: SetStateAction<boolean>) => {
    dispatchDetailState((current) => ({
      detailOpen:
        typeof nextValue === "function"
          ? nextValue(current.detailOpen)
          : nextValue,
    }));
  };
  const setSelectedLeadId = (nextValue: SetStateAction<string>) => {
    dispatchDetailState((current) => ({
      selectedLeadId:
        typeof nextValue === "function"
          ? nextValue(current.selectedLeadId)
          : nextValue,
    }));
  };
  const setDetailError = (nextValue: SetStateAction<string>) => {
    dispatchDetailState((current) => ({
      detailError:
        typeof nextValue === "function"
          ? nextValue(current.detailError)
          : nextValue,
    }));
  };
  const setPaneTab = (value: SetStateAction<LeadPaneTab>) =>
    setLeadUiField("paneTab", value);
  const setGateForm = (value: SetStateAction<LeadGateForm | null>) =>
    setLeadUiField("gateForm", value);
  const setGateBusy = (value: SetStateAction<boolean>) =>
    setLeadUiField("gateBusy", value);
  const setFailedLeadForm = (value: SetStateAction<FailedLeadForm>) =>
    setLeadUiField("failedLeadForm", value);
  const setFailedLeadBusy = (value: SetStateAction<boolean>) =>
    setLeadUiField("failedLeadBusy", value);
  const setActionBusy = (value: SetStateAction<string | null>) =>
    setLeadUiField("actionBusy", value);

  useEffect(() => {
    if (!isConciergeReadOnly || !detailOpen) {
      conciergeTabPillReadyRef.current = false;
      return;
    }
    const tabs = conciergeTabsRef.current;
    const pill = conciergeTabPillRef.current;
    if (!tabs || !pill) return;

    const activeTab = () => tabs.querySelector<HTMLElement>(`[data-pane-tab="${paneTab}"]`);
    const movePill = (animate: boolean) => {
      const active = activeTab();
      if (!active) return;
      if (!animate) {
        const previousTransition = pill.style.transition;
        pill.style.transition = "none";
        pill.style.transform = `translateX(${active.offsetLeft}px)`;
        pill.style.width = `${active.offsetWidth}px`;
        void pill.offsetWidth;
        pill.style.transition = previousTransition;
        return;
      }
      pill.style.transform = `translateX(${active.offsetLeft}px)`;
      pill.style.width = `${active.offsetWidth}px`;
    };

    const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const animationFrame = window.requestAnimationFrame(() => {
      movePill(conciergeTabPillReadyRef.current && !reduceMotion);
      conciergeTabPillReadyRef.current = true;
      // The placed pill alone marks the active tab (see index.css).
      tabs.dataset.pillReady = "true";
    });
    const handleResize = () => movePill(false);
    window.addEventListener("resize", handleResize);
    return () => {
      window.cancelAnimationFrame(animationFrame);
      window.removeEventListener("resize", handleResize);
    };
  }, [detailOpen, isConciergeReadOnly, paneTab]);

  const effectiveFilters = useMemo(
    () => ({ ...filters, search: deferredSearch || filters.search }),
    [deferredSearch, filters]
  );
  const leadsPath = useMemo(() => buildLeadsPath(effectiveFilters), [effectiveFilters]);
  const listPeriod = useMemo(() => leadListPeriodFromSearchParams(searchParams), [searchParams]);
  // «Запросы лидов» in the header opens `?requests=open`: only leads with an
  // open request from the cabinet (owner 2026-12-10).
  const openRequestsOnly = searchParams.get("requests") === "open";
  const clearOpenRequestsFilter = useCallback(() => {
    const params = new URLSearchParams(searchParams);
    params.delete("requests");
    setSearchParams(params, { replace: true });
  }, [searchParams, setSearchParams]);
  const filteredLeads = useMemo(
    () =>
      prioritizeLeadById(
        filterLeadsByPeriod(
          filterLeadsByContact(
            openRequestsOnly
              ? leads.filter((lead) => (lead.open_portal_requests?.length ?? 0) > 0)
              : leads,
            { email: filters.email, phone: filters.phone },
          ),
          listPeriod,
        ),
        accessTargetLeadId,
      ),
    [accessTargetLeadId, filters.email, filters.phone, leads, listPeriod, openRequestsOnly],
  );
  const clearListPeriod = useCallback(() => {
    const params = new URLSearchParams(searchParams);
    params.delete("created_within_days");
    params.delete("status_within_days");
    params.delete("archived");
    params.delete("status");
    setSearchParams(params, { replace: true });
  }, [searchParams, setSearchParams]);
  const leadPaginationResetKey = JSON.stringify(filters);
  // One-time password of a login created from the "new lead" sheet.
  const [issuedPortalAccess, setIssuedPortalAccess] = useState<PortalCredentials | null>(null);
  // The failed-flow form: why the chosen reason cannot be saved, and the delete confirmation.
  const [failedReasonError, setFailedReasonError] = useState("");
  const [failedDeleteConfirmOpen, setFailedDeleteConfirmOpen] = useState(false);
  // Rows opened with the chevron before the name show the patient login.
  const [expandedLeadIds, setExpandedLeadIds] = useState<ReadonlySet<string>>(() => new Set());
  const toggleLeadExpanded = useCallback((leadId: string) => {
    setExpandedLeadIds((current) => {
      const next = new Set(current);
      if (next.has(leadId)) {
        next.delete(leadId);
        setAccessTargetLeadId((target) => (target === leadId ? null : target));
      } else {
        next.add(leadId);
      }
      return next;
    });
  }, []);
  // A «Passwort vergessen?» notice opens the lead's login row (`?access=`),
  // clearing conflicting filters and surfacing archived/converted leads too.
  const accessParam = searchParams.get("access");
  useEffect(() => {
    if (!accessParam) return;
    setFiltersState({ ...DEFAULT_FILTERS, includeArchived: "true" });
    setAccessTargetLeadId(accessParam);
    setExpandedLeadIds((current) => new Set(current).add(accessParam));
    setSearchParams(buildLeadAccessSearchParams(searchParams), { replace: true });
  }, [accessParam, searchParams, setSearchParams]);
  const canIssuePortalPassword = canIssueLeadPortalPassword(user?.role);
  // Sanctions / blocked-country badge next to the name.
  const sanctionsFlags = useLeadSanctionsFlags(permissions.canViewPage, version);
  // The service grid (the concierge) carries no login data: the row said «Нет доступа» /
  // „Kein Zugang“ as if the lead had none (QA 2026-11-10). Only who gets the whole row expands it.
  const canExpandLeadRows = permissions.canOpen;
  const renderLeadRowDetail = useCallback(
    (row: LeadListItem) =>
      canExpandLeadRows && expandedLeadIds.has(row.id) ? (
        <LeadPortalAccessDetail
          lead={row}
          lang={lang}
          canIssue={canIssuePortalPassword}
          refreshVersion={version}
          onChanged={() => setVersion((current) => current + 1)}
        />
      ) : null,
    [canExpandLeadRows, canIssuePortalPassword, expandedLeadIds, lang, version],
  );
  const leadColumns = useMemo<ColumnDef<LeadListItem>[]>(
    () => {
      const keyedColumns: ColumnDef<LeadListItem>[] = [
      {
        id: "lead",
        label: t.leads_title,
        // Last name first, as the column sorts (owner 2026-11-10).
        accessor: (row) => leadListName(row, tx),
        // Last name, then first name (QA 2026-10-25, N-4).
        sortAccessor: (row) => leadSortName(row, tx),
        filterType: "text",
        group: "identity",
        sortable: true,
        width: 260,
        pinned: "left",
        render: (row) => {
          const expanded = expandedLeadIds.has(row.id);
          return (
            <span className="flex min-w-0 items-center gap-2">
              {canExpandLeadRows ? (
                <RowExpandButton
                  expanded={expanded}
                  label={
                    lang === "de"
                      ? expanded ? "Portalzugang ausblenden" : "Portalzugang anzeigen"
                      : expanded ? "Скрыть доступ пациента" : "Показать доступ пациента"
                  }
                  testId={`lead-expand-${row.id}`}
                  onToggle={() => toggleLeadExpanded(row.id)}
                />
              ) : null}
              <span className="truncate text-[13px] font-medium text-foreground">
                {leadListName(row, tx)}
              </span>
              {row.portal_account ? (
                <span
                  aria-hidden="true"
                  title={leadPortalStatusLabel(leadPortalStatus(row.portal_account), lang)}
                  className={cn(
                    "size-1.5 shrink-0 rounded-full",
                    PORTAL_STATUS_DOT[leadPortalStatus(row.portal_account)],
                  )}
                />
              ) : null}
              <LeadSanctionsBadge flag={sanctionsFlags.get(row.id)} />
              <PortalRequestPill
                requests={row.open_portal_requests}
                subject={{ kind: "lead", id: row.id }}
                role={user?.role}
                lang={lang === "de" ? "de" : "ru"}
              />
              {row.identity_data_missing ? (
                <span
                  role="img"
                  aria-label={lang === "de" ? "Ausweis-Scan da, Daten fehlen" : "Скан документа есть, данные не внесены"}
                  title={
                    lang === "de"
                      ? "Ausweis-Scan da, Nummer oder Gültigkeit fehlen: Daten aus dem Scan eintragen"
                      : "Скан документа есть, номер или срок действия не внесены: заполните по скану"
                  }
                  className="inline-flex size-5 shrink-0 items-center justify-center rounded-md bg-amber-50 text-amber-700 dark:bg-amber-950/50 dark:text-amber-300"
                  data-testid={`lead-identity-data-missing-${row.id}`}
                >
                  <ScanText aria-hidden="true" className="size-4" />
                </span>
              ) : null}
            </span>
          );
        },
      },
      {
        id: "lead_type",
        label: t.lead_type,
        accessor: (row) => leadTypeFromLead(row),
        filterType: "enum",
        filterOptions: LEAD_TYPE_OPTIONS.map((type) => ({
          value: type,
          label: leadTypeLabel(type, t),
        })),
        group: "origin",
        sortable: true,
        width: 170,
        render: (row) => {
          const type = leadTypeFromLead(row);
          return <StatusBadge tone={leadTypeTone(type)}>{leadTypeLabel(type, t)}</StatusBadge>;
        },
      },
      {
        // Own column: a second badge inside the type cell overflowed the row.
        id: "repeat_intake",
        label: uiText("patients_repeat_intake", lang),
        accessor: (row) => (row.repeat_patient_id ? "repeat" : "first"),
        filterType: "enum",
        filterOptions: [
          { value: "repeat", label: uiText("patients_repeat_intake", lang) },
          { value: "first", label: uiText("patients_first_intake", lang) },
        ],
        group: "origin",
        sortable: true,
        width: 170,
        render: (row) =>
          row.repeat_patient_id ? (
            <StatusBadge tone="success">{uiText("patients_repeat_intake", lang)}</StatusBadge>
          ) : (
            <span className="text-xs text-muted-foreground">{uiText("patients_first_intake", lang)}</span>
          ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.qualification_status,
        filterType: "enum",
        filterOptions: STATUS_OPTIONS.map((status) => ({
          value: status,
          label: statusLabel(status, t),
        })),
        group: "qualification",
        sortable: true,
        width: 170,
        render: (row) => (
          <StatusBadge tone={leadStatusTone(row.qualification_status)}>
            {statusLabel(row.qualification_status, t)}
          </StatusBadge>
        ),
      },
      {
        id: "days_in_status",
        label: lang === "de" ? "Tage im Status" : "Дней в статусе",
        accessor: (row) => daysInStatus(row.status_changed_at) ?? 0,
        filterType: "number",
        group: "qualification",
        sortable: true,
        width: 130,
        render: (row) => {
          const days = daysInStatus(row.status_changed_at);
          return days != null ? (
            <span className="whitespace-nowrap font-mono text-xs tabular-nums text-foreground">
              {daysInStatusLabel(days, lang)}
            </span>
          ) : (
            <span className="text-xs text-foreground">—</span>
          );
        },
      },
      {
        id: "retention_deadline",
        label: lang === "de" ? "Automatische Löschung" : "Автоудаление",
        // Filtered by date, with the date picker of «Поступил»; a lead without a deadline
        // has no date and still sorts last (QA 2026-10-31).
        accessor: (row) => row.retention_deadline_at,
        sortAccessor: (row) =>
          daysUntilRetentionDeadline(row.retention_deadline_at) ?? Number.MAX_SAFE_INTEGER,
        filterType: "date",
        group: "qualification",
        sortable: true,
        width: 190,
        render: (row) => {
          const days = daysUntilRetentionDeadline(row.retention_deadline_at);
          return days != null && row.retention_deadline_at ? (
            <span
              data-lead-retention-countdown
              title={`${retentionDeadlineNotice(row.retention_deadline_at, days, lang)}. ${retentionCountdownHint(lang)}`}
              className={cn(
                // Proportional digits: tabular ones of the interface font
                // read as spaced out («12.12.2026», owner 2026-11-29).
                "whitespace-nowrap text-xs font-medium",
                days <= 3 ? "text-destructive" : "text-amber-700",
              )}
            >
              {formatAppDate(row.retention_deadline_at)} · {retentionCountdownLabel(days, lang)}
            </span>
          ) : (
            <span className="text-xs text-foreground">—</span>
          );
        },
      },
      {
        id: "received_at",
        label: t.lead_received_at,
        accessor: (row) => row.created_at,
        filterType: "date",
        group: "lifecycle",
        sortable: true,
        width: 170,
        render: (row) => (
          <time
            dateTime={row.created_at}
            className="whitespace-nowrap text-xs tabular-nums text-foreground"
          >
            {formatDateTime(row.created_at, locale, t.common_not_set)}
          </time>
        ),
      },
      {
        id: "compliance",
        label: t.lead_compliance_status,
        accessor: (row) => row.compliance_status ?? "",
        filterType: "enum",
        filterOptions: COMPLIANCE_OPTIONS.map((status) => ({
          value: status,
          label: complianceStatusLabel(status, t),
        })),
        group: "qualification",
        width: 170,
        render: (row) => (
          <StatusBadge tone={complianceTone(row.compliance_status)}>
            {complianceStatusLabel(row.compliance_status, t)}
          </StatusBadge>
        ),
      },
      {
        id: "email",
        label: t.patients_email,
        accessor: (row) => row.email ?? "",
        filterType: "text",
        group: "contact",
        width: 240,
        render: (row) => <span className="text-xs text-foreground">{row.email || t.common_not_set}</span>,
      },
      {
        id: "phone",
        label: t.field_phone,
        accessor: (row) => row.phone ?? "",
        filterType: "text",
        group: "contact",
        width: 180,
        render: (row) => <span className="text-xs text-foreground">{row.phone || t.common_not_set}</span>,
      },
      {
        id: "source",
        label: t.leads_source,
        accessor: (row) => row.source ?? "",
        filterType: "text",
        group: "origin",
        width: 180,
        render: (row) => (
          <StatusBadge tone={leadSourceTone(row.source)}>
            {leadSourceLabel(row.source, t)}
          </StatusBadge>
        ),
      },
      {
        id: "country",
        label: t.providers_country,
        accessor: (row) => countryNameForDisplay(row.country, lang),
        filterType: "text",
        group: "origin",
        width: 180,
        render: (row) => (
          <span className="text-xs text-foreground">
            {countryNameForDisplay(row.country, lang) || t.common_not_set}
          </span>
        ),
      },
      {
        id: "country_code",
        label: lang === "de" ? "Ländercode" : "Код страны",
        accessor: (row) => countryCodeForDisplay(row.country),
        filterType: "text",
        group: "origin",
        width: 120,
        render: (row) => (
          <span className="font-mono text-xs text-foreground">
            {countryCodeForDisplay(row.country) || t.common_not_set}
          </span>
        ),
      },
      {
        id: "failed",
        label: t.lead_failed_outcome,
        accessor: (row) => row.failed_outcome?.status ?? "",
        filterType: "enum",
        filterOptions: FAILED_OUTCOME_OPTIONS.map((status) => ({
          value: status,
          label: failedOutcomeLabel(status, t),
        })),
        // The column reads the stored reason («Пациент отказался»), the
        // outcome (archived/deleted) stays the filter and the tooltip
        // (QA 2026-10-25, N-5).
        sortAccessor: (row) =>
          leadFailureReasonLabel(row.failed_outcome?.reason, tx)
          ?? (row.failed_outcome?.status && row.failed_outcome.status !== "none"
            ? failedOutcomeLabel(row.failed_outcome.status, t)
            : ""),
        group: "lifecycle",
        width: 170,
        render: (row) => {
          const status = row.failed_outcome?.status;
          const outcome = status && status !== "none" ? failedOutcomeLabel(status, t) : null;
          const reason = leadFailureReasonLabel(row.failed_outcome?.reason, tx);
          if (reason) {
            return (
              <span
                className="block truncate text-xs text-foreground"
                title={outcome ? `${outcome} · ${reason}` : reason}
              >
                {reason}
              </span>
            );
          }
          return outcome && status ? (
            <StatusBadge tone={failedOutcomeTone(status)}>{outcome}</StatusBadge>
          ) : (
            <span className="text-xs text-foreground">{t.common_not_set}</span>
          );
        },
      },
      ];
      // The shared filter picker prints a column's group as it is, so the
      // group is its name in the UI language, not the key (QA 2026-10-11, N-17).
      const columns = keyedColumns.map((column) => ({
        ...column,
        group: column.group
          ? leadColumnGroupLabels[column.group as keyof typeof leadColumnGroupLabels] ?? column.group
          : column.group,
      }));
      if (permissions.canOpen) return columns;
      const conciergeColumns = new Set([
        "lead",
        "lead_type",
        "repeat_intake",
        "status",
        "days_in_status",
        "received_at",
        "email",
        "phone",
        "source",
        "country",
        "country_code",
      ]);
      return columns.filter((column) => conciergeColumns.has(column.id));
    },
    [
      canExpandLeadRows,
      expandedLeadIds,
      lang,
      leadColumnGroupLabels,
      locale,
      permissions.canOpen,
      sanctionsFlags,
      t,
      toggleLeadExpanded,
      tx,
      user?.role,
    ]
  );

  // `/leads?new=person&source_…`: open a fresh create-mode wizard prefilled
  // from that person; the parameters are consumed once (replaced in history).
  useEffect(() => {
    const source = leadSourcePersonFromSearchParams(searchParams);
    if (!source) return;
    if (permissions.canCreate && permissions.canConvert) {
      preloadLeadWizard();
      setDetailOpen(false);
      setWizardLeadId(null);
      setNewLeadSourcePerson(source);
      setNewLeadWizardSession((session) => session + 1);
      setNewLeadWizardOpen(true);
    }
    setSearchParams(withoutLeadSourcePersonParams(searchParams), { replace: true });
  }, [permissions.canConvert, permissions.canCreate, searchParams, setSearchParams]);

  useEffect(() => {
    if (!permissions.canOpen) {
      if (searchParams.has("lead") || searchParams.has("view")) {
        const params = new URLSearchParams(searchParams);
        params.delete("lead");
        params.delete("view");
        setSearchParams(params, { replace: true });
      }
      setWizardLeadId(null);
      dispatchDetailState({
        selectedLeadId: "",
        detailOpen: false,
        detail: null,
        detailError: "",
      });
      return;
    }
    const leadParam = searchParams.get("lead") ?? "";
    const leadView = searchParams.get("view") === "wizard" && permissions.canConvert
      ? "wizard"
      : "details";
    if (leadParam && leadView === "wizard") {
      setWizardLeadId(leadParam);
      dispatchDetailState({
        selectedLeadId: "",
        detailOpen: false,
        detail: null,
        detailError: "",
      });
      return;
    }

    setWizardLeadId(null);
    dispatchDetailState((current) => {
      if (!leadParam) {
        if (!current.detailOpen && !current.selectedLeadId) {
          return {};
        }
        return {
          selectedLeadId: "",
          detailOpen: false,
          detail: null,
          detailError: "",
        };
      }
      if (current.detailOpen && current.selectedLeadId === leadParam) {
        return {};
      }
      return {
        selectedLeadId: leadParam,
        detailOpen: true,
      };
    });
  }, [permissions.canConvert, permissions.canOpen, searchParams, setSearchParams]);

  useEffect(() => {
    if (!permissions.canViewPage) return;

    let cancelled = false;
    dispatchListState((current) => ({
      loading: current.leads.length === 0,
      error: "",
    }));

    void fetchLeads(leadsPath)
      .then((items) => {
        if (!cancelled) {
          startTransition(() =>
            dispatchListState({
              leads: items,
              loading: false,
            }),
          );
        }
      })
      .catch((fetchError: unknown) => {
        if (!cancelled) {
          dispatchListState({
            error: localizeLeadError(fetchError, failedLoadMessage),
            loading: false,
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [failedLoadMessage, leadsPath, localizeLeadError, permissions.canViewPage, version]);

  useEffect(() => {
    if (!permissions.canOpen || !detailOpen || !selectedLeadId) return;

    let cancelled = false;
    // A background refresh of the lead already on screen keeps the pane mounted: the
    // spinner replaced the form and, with it, what was typed (QA 2026-11-10, C-F2).
    dispatchDetailState((current) => ({
      detailLoading: current.detail?.id !== selectedLeadId,
      detailError: "",
    }));

    void fetchLeadDetail(selectedLeadId)
      .then((item) => {
        if (!cancelled) {
          startTransition(() =>
            dispatchDetailState({
              detail: item,
              detailLoading: false,
            }),
          );
        }
      })
      .catch((fetchError: unknown) => {
        if (!cancelled) {
          dispatchDetailState({
            detailError: localizeLeadError(fetchError, failedLoadMessage),
            detailLoading: false,
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [detailOpen, failedLoadMessage, localizeLeadError, permissions.canOpen, selectedLeadId, version]);

  useEffect(() => {
    if (!detail) {
      loadedLeadFormsRef.current = null;
      dispatchUiState({
        gateForm: null,
        failedLeadForm: blankFailedLeadForm(),
      });
      return;
    }
    // The reason chosen with «Не подходит» comes back while the outcome is still "none".
    const storedReason = leadFailureReasonDraft(detail.failed_outcome?.reason);
    const storedGate = leadToGateForm(detail);
    const storedFailed: LoadedFailedLeadFields = {
      reason: storedReason.choice,
      reasonText: storedReason.text,
      note: detail.failed_outcome?.note ?? "",
    };
    // The same lead loaded again in the background (any lead event reloads the list and
    // the open lead): what was typed and not saved stays (QA 2026-11-10, C-F2). Another
    // lead, or the load after an own save, fills the forms from the server.
    const loaded = loadedLeadFormsRef.current;
    const refreshed = loaded && loaded.leadId === detail.id && !takeStoredLeadFormsRef.current ? loaded : null;
    loadedLeadFormsRef.current = { leadId: detail.id, gate: storedGate, failed: storedFailed };
    takeStoredLeadFormsRef.current = false;
    if (!refreshed) {
      bumpLeadFormsBaseline();
      setFailedReasonError("");
      setGateErrors({});
      setGateBirthDateEntryError(null);
      setGateSaveError("");
    }
    dispatchUiState((current) => ({
      gateForm: refreshed && current.gateForm
        ? formAfterBackgroundReload(current.gateForm, refreshed.gate, storedGate)
        : storedGate,
      failedLeadForm: {
        resolution:
          current.failedLeadForm.resolution === "delete" &&
          user?.role !== "patient_manager" &&
          user?.role !== "ceo"
            ? "archive"
            : current.failedLeadForm.resolution,
        ...(refreshed
          ? formAfterBackgroundReload<LoadedFailedLeadFields>(
              {
                reason: current.failedLeadForm.reason,
                reasonText: current.failedLeadForm.reasonText,
                note: current.failedLeadForm.note,
              },
              refreshed.failed,
              storedFailed,
            )
          : storedFailed),
      },
    }));
  }, [detail, user?.role]);

  function syncLeadQuery(
    leadId?: string,
    options: { replace?: boolean; view?: "details" | "wizard" } = {},
  ) {
    const params = new URLSearchParams(searchParams);
    if (leadId) {
      params.set("lead", leadId);
      if (options.view === "wizard") params.set("view", "wizard");
      else params.delete("view");
    } else {
      params.delete("lead");
      params.delete("view");
    }
    setSearchParams(params, { replace: options.replace ?? true });
  }

  function openLeadDetail(leadId: string) {
    setNewLeadWizardOpen(false);
    setWizardLeadId(null);
    if (leadId !== selectedLeadId) {
      setPaneTab("overview");
    }
    setSelectedLeadId(leadId);
    setDetailOpen(true);
    syncLeadQuery(leadId, { replace: false });
  }

  function openLeadWizard(leadId: string) {
    preloadLeadWizard();
    setDetailOpen(false);
    setNewLeadWizardOpen(false);
    setWizardLeadId(leadId);
    syncLeadQuery(leadId, { replace: false, view: "wizard" });
  }

  function openLeadFromRow(lead: LeadListItem) {
    if (!permissions.canOpen) return;
    if (shouldOpenWizardFromRow(lead, permissions.canConvert)) {
      openLeadWizard(lead.id);
      return;
    }
    openLeadDetail(lead.id);
  }

  function reload() {
    setVersion((current) => current + 1);
  }

  useDebouncedRealtimeSubscription(LEAD_REALTIME_EVENTS, (_event, events) => {
    if (!permissions.canViewPage) return;
    const convertedLeadIds = new Set(
      events
        .filter((event) => event.type === "lead.converted" && event.entity_type === "lead")
        .map((event) => event.entity_id),
    );
    // A converted lead leaves the active list; a list that shows converted
    // leads (the filter, «С архивом», a search) keeps the row and reloads it.
    if (convertedLeadIds.size > 0 && !leadListShowsConverted(filters)) {
      dispatchListState((current) => ({
        leads: current.leads.filter((lead) => !convertedLeadIds.has(lead.id)),
      }));
    }
    // A lead the retention sweep deleted leaves the list at once; an open
    // detail of it closes with a notice (the open wizard says so itself).
    const purgedIds = purgedLeadIds(events);
    if (purgedIds.size > 0) {
      dispatchListState((current) => ({
        leads: current.leads.filter((lead) => !purgedIds.has(lead.id)),
      }));
      if (detailOpen && selectedLeadId && purgedIds.has(selectedLeadId) && !wizardLeadId) {
        setDetailOpen(false);
        syncLeadQuery(undefined, { replace: true });
        toast.info(leadPurgedTitle(lang === "de" ? "de" : "ru"));
      }
    }
    clearApiCache("/leads");
    clearApiCache("/stats/leads");
    for (const event of events) {
      if (event.entity_type === "lead" && event.entity_id) {
        clearApiCache(`/leads/${event.entity_id}`);
      }
    }
    if (selectedLeadId) {
      clearApiCache(`/leads/${selectedLeadId}`);
    }
    if (wizardLeadId) {
      clearApiCache(`/leads/${wizardLeadId}`);
      // Reloaded once the wizard closes, whichever way it closes (QA 2026-10-30).
      listStaleWhileWizardRef.current = true;
      return;
    }
    startTransition(() => {
      setVersion((current) => current + 1);
    });
  }, 250);

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!permissions.canCreate) return;
    if (!isValidEmailAddress(createForm.email)) {
      setExistingParentPatientId(null);
      setCreateError(t.login_error_email_invalid);
      return;
    }
    const createEmailNoMail = knownNoMailEmailError(createForm.email, lang);
    if (createEmailNoMail) {
      setExistingParentPatientId(null);
      setCreateError(createEmailNoMail);
      return;
    }
    setCreateBusy(true);
    setCreateError("");
    setExistingParentPatientId(null);

    const payload: CreateLeadBody = {
      first_name: createForm.firstName.trim(),
      last_name: createForm.lastName.trim(),
      email: nonempty(createForm.email),
      phone: nonempty(createForm.phone),
      source: nonempty(createForm.source),
      country: nonempty(createForm.country),
      // Staff's own remark: the staff-only comment, never the client's field (QA 2026-11-10, C-F1).
      internal_note: nonempty(createForm.notes),
    };

    try {
      const created = await createLead(payload);
      setCreateOpen(false);
      setCreateForm(blankLeadForm());
      // The sheet just closed without a word (QA 2026-11-10).
      toast.success(tx(
        `Лид создан: ${payload.first_name} ${payload.last_name}`,
        `Lead angelegt: ${payload.first_name} ${payload.last_name}`,
      ));
      const portalPassword = created.portal_account?.one_time_password;
          if (created.portal_account?.reused) {
            toast.success(lang === "de" ? "Bestehender Elternzugang verknüpft. Passwort und Zugang zu den Kindern bleiben erhalten." : "Подключён существующий аккаунт родителя. Пароль и доступ к детям сохранены.");
          }
      if (created.portal_account && portalPassword) {
        setIssuedPortalAccess({
          email: created.portal_account.email,
          password: portalPassword,
          firstName: payload.first_name,
          leadId: created.id,
          userId: created.portal_account.user_id,
        });
      }
      if (permissions.canConvert) openLeadWizard(created.id);
      else reload();
    } catch (createFetchError) {
      setExistingParentPatientId(existingParentPatientFromError(createFetchError)?.patientId ?? null);
      setCreateError(localizeLeadError(createFetchError, t.common_failed_create));
    } finally {
      setCreateBusy(false);
    }
  }

  async function updateStatus(leadId: string, status: string) {
    if (!permissions.canEdit) return;
    setActionBusy(`status:${leadId}:${status}`);
    try {
      await updateLeadStatus(leadId, status);
      reload();
    } catch (actionError) {
      const message = localizeLeadError(actionError, t.common_failed_update);
      setError(message);
      setDetailError(message);
    } finally {
      setActionBusy(null);
    }
  }

  async function promoteToConsole(leadId: string) {
    if (!permissions.canEdit) return;
    setActionBusy(`promote-console:${leadId}`);
    setError("");
    setDetailError("");
    setSuccessMessage("");
    try {
      await promoteLeadToConsole(leadId);
      clearApiCache("/leads");
      clearApiCache(`/leads/${leadId}`);
      setPaneTab("overview");
      setSuccessMessage(t.lead_promote_to_console_success);
      reload();
      if (permissions.canConvert) {
        openLeadWizard(leadId);
      }
    } catch (actionError) {
      const message = localizeLeadError(actionError, t.common_failed_update);
      setError(message);
      setDetailError(message);
    } finally {
      setActionBusy(null);
    }
  }

  async function confirmConvertLead(leadId: string) {
    if (convertInFlightRef.current || Boolean(actionBusy)) return;
    convertInFlightRef.current = true;
    setActionBusy(`convert:${leadId}`);
    setError("");
    setConvertError("");
    setSuccessMessage("");
    try {
      const result = await convertLead(leadId);
      // Close the dialog first so the success banner and the navigation
      // are not visually occluded by the modal overlay.
      setPendingConvertLead(null);
      setSuccessMessage(
        formatUiText(t.lead_convert_success_opening, {
          patientPid: result.patient_pid,
        }),
      );
      reload();
      // Give the banner a beat to register before routing away.
      window.setTimeout(() => {
        staffGo(`/patients/${result.patient_id}`);
      }, 400);
    } catch (actionError) {
      const message = localizeLeadError(actionError, t.common_failed_update);
      setConvertError(message);
      setError(message);
      setDetailError(message);
    } finally {
      convertInFlightRef.current = false;
      setActionBusy(null);
    }
  }

  async function handleSaveGateForm(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!permissions.canEdit || !selectedLeadId || !gateForm || !detail) return;
    // Errors go to their field: a detail-level error would replace the whole panel.
    const errors = leadGateFormErrors(gateForm, leadToGateForm(detail), appDateKey(), tx);
    const gateEmailNoMail = knownNoMailEmailError(gateForm.email, lang);
    if (gateEmailNoMail && !errors.email) errors.email = gateEmailNoMail;
    if (gateBirthDateEntryError && !errors.dateOfBirth) errors.dateOfBirth = gateBirthDateEntryError;
    setGateErrors(errors);
    setGateSaveError("");
    const firstInvalid = (["email", "phone", "dateOfBirth"] as const).find((field) => errors[field]);
    if (firstInvalid) {
      document.getElementById(GATE_FIELD_IDS[firstInvalid])?.focus();
      return;
    }

    setGateBusy(true);
    try {
      await updateLeadGate(selectedLeadId, {
        email: nonempty(gateForm.email),
        phone: nonempty(gateForm.phone),
        country: nonempty(gateForm.country),
        primary_language: nonempty(gateForm.primaryLanguage),
        date_of_birth: nonempty(gateForm.dateOfBirth),
        legal_sex: nonempty(gateForm.legalSex),
        compliance_status: nonempty(gateForm.complianceStatus),
        consent_healthcare: gateForm.consentHealthcare,
        consent_privacy_practices: gateForm.consentPrivacyPractices,
        // Staff's own comment, sent only when it changed ("" clears it). The client's
        // `notes` are never written from here (QA 2026-11-10, C-F1).
        ...(gateForm.internalNote.trim() !== (detail.services_internal_note ?? "").trim()
          ? { services_internal_note: gateForm.internalNote.trim() }
          : {}),
      });
      // The form shows what the server stored from here on.
      takeStoredLeadFormsRef.current = true;
      toast.success(tx("Данные сохранены", "Daten gespeichert"));
      reload();
    } catch (saveError) {
      const message = localizeLeadError(saveError, t.common_failed_update);
      const field = GATE_SERVER_FIELDS[leadServerFieldError(saveError) ?? ""];
      if (field) {
        setGateErrors({ [field]: message });
        document.getElementById(GATE_FIELD_IDS[field])?.focus();
      } else {
        setGateSaveError(message);
      }
    } finally {
      setGateBusy(false);
    }
  }

  function failedLeadReasonDraft(): LeadFailureReasonDraft {
    return {
      choice: failedLeadForm.reason as LeadFailureReasonDraft["choice"],
      text: failedLeadForm.reasonText,
    };
  }

  function handleResolveFailedLead(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!permissions.canEdit || !selectedLeadId) return;
    const reasonError = leadFailureReasonError(failedLeadReasonDraft(), tx);
    setFailedReasonError(reasonError ?? "");
    if (reasonError) return;
    // Deleting removes personal data and attachments for good: it is confirmed first (QA 2026-10-11, A-41).
    if (failedLeadForm.resolution === "delete") {
      setFailedDeleteConfirmOpen(true);
      return;
    }
    void submitFailedLeadResolution();
  }

  async function submitFailedLeadResolution() {
    if (!permissions.canEdit || !selectedLeadId) return;
    const reason = leadFailureReasonValue(failedLeadReasonDraft());
    if (!reason) return;

    setFailedLeadBusy(true);
    setDetailError("");

    try {
      await resolveFailedLead(selectedLeadId, {
        resolution: failedLeadForm.resolution,
        reason,
        note: nonempty(failedLeadForm.note),
      });
      setFailedDeleteConfirmOpen(false);
      takeStoredLeadFormsRef.current = true;
      reload();
    } catch (resolveError) {
      setFailedDeleteConfirmOpen(false);
      setDetailError(localizeLeadError(resolveError, t.common_failed_update));
    } finally {
      setFailedLeadBusy(false);
    }
  }

  if (!permissions.canViewPage) {
    return (
      <div className="rounded-xl">
        <ShellBanner tone="warning" withIcon>
          {t.lead_access_restricted}
        </ShellBanner>
      </div>
    );
  }

  const anyQuickFilterActive =
    listPeriod !== null ||
    filters.search.trim() !== "" ||
    filters.status !== "" ||
    filters.leadType !== "" ||
    filters.includeArchived !== "false";
  const detailLeadType = detail ? leadTypeFromLead(detail) : "console";
  // Sales works leads without their medical content (server projection).
  const detailMedicalHidden = detail?.medical_fields_hidden === true;
  const detailIsConsoleLead = detailLeadType === "console";
  const detailIsIntakeLead = Boolean(detail) && !detailIsConsoleLead;
  const detailCanPromoteToConsole =
    Boolean(detail) &&
    detailIsIntakeLead &&
    detail?.failed_outcome.status !== "delete_anonymized" &&
    !detail?.converted_patient_id;
  const detailWizardIncomplete =
    Boolean(detail) &&
    (!detail?.converted_patient_id || detail.wizard_state?.["phase"] !== "completed");

  const paneTabs: Array<{
    key: LeadPaneTab;
    label: string;
    icon: LucideIcon;
  }> = [
    { key: "overview", label: t.lead_tab_overview, icon: LayoutDashboard },
    { key: "process", label: t.lead_tab_process, icon: Route },
    { key: "qualification", label: t.lead_tab_qualification, icon: ShieldQuestionMark },
    { key: "details", label: t.lead_tab_details, icon: BookUser },
  ];

  const leadWorkflow = detail && detailIsConsoleLead
    ? (() => {
        const qualificationChecks = detail.readiness.checks.filter(
          (check) => check.blocking_for === "qualification",
        );
        const readyQualificationChecks = qualificationChecks.filter(
          (check) => check.passed,
        ).length;
        const leadQualified =
          detail.qualification_status === "qualified" ||
          detail.qualification_status === "converted";
        const leadConverted =
          Boolean(detail.converted_patient_id) ||
          detail.qualification_status === "converted";
        const failedResolved = detail.failed_outcome.status !== "none";
        const completedCount = [
          detail.readiness.qualification_ready,
          leadQualified,
          leadConverted,
        ].filter(Boolean).length;

        return {
          completedCount,
          totalCount: 3,
          readyQualificationChecks,
          qualificationChecksTotal: qualificationChecks.length,
          leadQualified,
          leadConverted,
          failedResolved,
        };
      })()
    : null;
  const detailConversionGate = detail && detailIsConsoleLead
    ? computeLeadConversionGate(
        {
          qualification_status: detail.qualification_status,
          conversion_ready: detail.readiness.conversion_ready,
        },
        { canConvert: permissions.canConvert },
      )
    : null;
  const detailConvertDisabledReason =
    detail && detail.failed_outcome.status !== "none"
      ? t.lead_workflow_locked
      : detailConversionGate && !detailConversionGate.canConvert
        ? detailConversionGate.disabledReason ??
          t.lead_workflow_complete_required_fields
        : undefined;
  // Out of the active work: closed as not suitable, archived, deleted. Its
  // data are read, not edited, and nothing leads on from it but the list.
  const detailOutOfWork = Boolean(detail) && (
    detail?.failed_outcome.status !== "none"
    || detail?.qualification_status === "archived"
    || detail?.qualification_status === "deleted"
  );
  const detailIsConverted = Boolean(detail?.converted_patient_id) || detail?.qualification_status === "converted";
  // One primary action in the header (QA 2026-10-22): the patient card of a
  // converted lead, the conversion once it is possible, otherwise the wizard.
  const detailCanOpenWizard = Boolean(detail) && permissions.canConvert && detailWizardIncomplete && !detailOutOfWork;
  // Those who work a lead in the wizard, where the same button stands.
  const detailCanReopen = Boolean(detail) && permissions.canEdit && permissions.canConvert
    && !detailIsConverted
    && detail?.failed_outcome.status !== "delete_anonymized"
    && ["not_qualified", "archived"].includes(detail?.qualification_status ?? "");
  const detailCanConvertNow = Boolean(detail) && detailIsConsoleLead && permissions.canConvert
    && !detailIsConverted && !detailOutOfWork && Boolean(detailConversionGate?.canConvert);
  // The form «Данные для квалификации» edits an open lead only: a patient's
  // data live in the patient card.
  const gateEditable = permissions.canEdit && !detailOutOfWork && !detailIsConverted;
  // The languages GMED serves (owner 2026-10-29).
  const gateLanguageOptions = preferredLanguageOptions(LANGUAGE_OPTIONS);
  const detailIsMinor = Boolean(detail?.date_of_birth) && isMinor(detail?.date_of_birth ?? "", new Date());
  // The server's readiness check of a confirmed sanctions match (`sanctions_clear`).
  const detailSanctionsConfirmed = Boolean(
    detail?.readiness.checks.some((check) => check.key === "sanctions_clear" && !check.passed),
  );

  const detailPaneNode: ReactNode = (
    <div className="flex h-full flex-col">
      <div className="shrink-0 border-b border-border px-4 pt-3 pb-2 pr-12">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <h2 className="min-w-0 text-base font-medium text-foreground">
            {detail ? leadDisplayName(detail, tx) : t.leads_title}
          </h2>
          <div className="flex shrink-0 items-center gap-2">
            {isConciergeReadOnly ? (
              <StatusBadge tone="neutral">
                {lang === "de" ? "Nur ansehen" : "Только просмотр"}
              </StatusBadge>
            ) : null}
            {/* Sales works leads, never patient records: the button led nowhere (QA 2026-10-31). */}
            {detail && detailIsConverted && detail.converted_patient_id && hasCapability(user, "patients.view") ? (
              <Button
                type="button"
                size="sm"
                data-testid="lead-open-patient"
                onClick={() => staffGo(`/patients/${detail.converted_patient_id}`)}
              >
                <UserPlus className="size-3.5" />
                {tx("Открыть карточку пациента", "Patientenakte öffnen")}
              </Button>
            ) : null}
            {detail && detailCanOpenWizard ? (
              <Button
                type="button"
                variant={detailIsConverted || detailCanConvertNow || detailCanPromoteToConsole ? "outline" : "default"}
                size="sm"
                data-testid="lead-open-wizard"
                onClick={() => openLeadWizard(detail.id)}
              >
                <ClipboardCheck className="size-3.5" />
                {lang === "de" ? "Bearbeiten" : "Обработать"}
              </Button>
            ) : null}
            {detail && detailCanReopen ? (
              // The sheet is all an archived lead opens: without this the way back
              // needed the wizard's address typed by hand (QA 2026-10-31, D-03).
              <Button
                type="button"
                size="sm"
                data-testid="lead-reopen"
                disabled={Boolean(actionBusy)}
                onClick={() => void updateStatus(detail.id, "in_progress")}
              >
                {actionBusy === `status:${detail.id}:in_progress` ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                {tx("Вернуть в работу", "Zurück in Bearbeitung")}
              </Button>
            ) : null}
            {detail && permissions.canEdit && detailCanPromoteToConsole ? (
              <Button
                type="button"
                size="sm"
                className="shrink-0"
                disabled={Boolean(actionBusy)}
                title={t.lead_promote_to_console_description}
                onClick={() => void promoteToConsole(detail.id)}
              >
                {actionBusy === `promote-console:${detail.id}` ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <ArrowRight className="size-4" />
                )}
                {actionBusy === `promote-console:${detail.id}`
                  ? t.lead_promoting_to_console
                  : t.lead_promote_to_console}
              </Button>
            ) : detail && detailCanConvertNow ? (
              // Shown once the conversion is possible; until then the process
              // tab says what is missing and "Обработать" leads there.
              <Button
                type="button"
                size="sm"
                className="shrink-0"
                disabled={Boolean(actionBusy)}
                title={detailConvertDisabledReason}
                onClick={() => setPendingConvertLead(detail)}
              >
                {actionBusy === `convert:${detail.id}` ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <UserPlus className="size-4" />
                )}
                {t.lead_convert_action}
              </Button>
            ) : null}
          </div>
        </div>
        {detailIsConsoleLead ? (
          isConciergeReadOnly ? (
            <nav
              className="mt-3 overflow-x-auto overscroll-x-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
              aria-label={lang === "de" ? "Lead-Bereiche" : "Разделы лида"}
            >
              <div className="flex w-max min-w-full justify-center py-1">
                <div ref={conciergeTabsRef} className="t-tabs lead-wizard-step-tabs" role="tablist">
                  <span
                    ref={conciergeTabPillRef}
                    className="t-tabs-pill lead-wizard-step-pill"
                    aria-hidden="true"
                  />
                  {paneTabs.map((tab) => {
                    const isActive = paneTab === tab.key;
                    const TabIcon = tab.icon;
                    return (
                      <button
                        key={tab.key}
                        type="button"
                        role="tab"
                        data-pane-tab={tab.key}
                        aria-selected={isActive}
                        onClick={() => setPaneTab(tab.key)}
                        className="t-tab lead-wizard-step-tab focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <TabIcon aria-hidden="true" className="size-4 shrink-0" />
                        <span className="whitespace-nowrap">{tab.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </nav>
          ) : (
            <div role="group" aria-label={lang === "de" ? "Lead-Bereiche" : "Разделы лида"} className="mt-2 flex flex-wrap gap-1">
              {paneTabs.map((tab) => {
                const isActive = paneTab === tab.key;
                const TabIcon = tab.icon;
                return (
                  <button
                    key={tab.key}
                    type="button"
                    onClick={() => setPaneTab(tab.key)}
                    className={portalFilterClass(isActive)}
                    aria-pressed={isActive}
                  >
                    <TabIcon aria-hidden="true" className="size-4 shrink-0 text-foreground" />
                    {tab.label}
                  </button>
                );
              })}
            </div>
          )
        ) : null}
      </div>
      <div className="flex-1 overflow-y-auto space-y-4 px-5 py-4">
        <div className={cn("space-y-4 rounded-xl", isConciergeReadOnly && "mx-auto w-full max-w-6xl")}>
          {detailLoading ? (
            <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {t.lead_loading_detail}
            </div>
          ) : detailError && !detail ? (
            <div className="pt-1">
              <Banner tone="error">{detailError}</Banner>
            </div>
          ) : detail ? (
            <>
            {/* An action that failed on a loaded lead (download, status) keeps the lead in view. */}
            {detailError ? <Banner tone="error">{detailError}</Banner> : null}
            {detailIsIntakeLead ? (
              <div className="space-y-4">
                <section className={cardClass("p-4")}>
                  <div className="flex flex-wrap items-center gap-2">
                    <StatusBadge tone={leadTypeTone(detailLeadType)}>
                      {leadTypeLabel(detail, t)}
                    </StatusBadge>
                    <StatusBadge tone={leadStatusTone(detail.qualification_status)}>
                      {statusLabel(detail.qualification_status, t)}
                    </StatusBadge>
                    {daysInStatus(detail.status_changed_at) != null ? (
                      <span className="text-[11px] tabular-nums text-muted-foreground">
                        · {daysInStatusLabel(daysInStatus(detail.status_changed_at)!, lang)}
                      </span>
                    ) : null}
                    {detail.retention_deadline_at && daysUntilRetentionDeadline(detail.retention_deadline_at) != null ? (
                      <StatusBadge
                        tone={daysUntilRetentionDeadline(detail.retention_deadline_at)! <= 3 ? "error" : "warning"}
                      >
                        <span data-lead-retention-countdown title={retentionCountdownHint(lang)}>
                          {retentionDeadlineNotice(detail.retention_deadline_at, daysUntilRetentionDeadline(detail.retention_deadline_at)!, lang)}
                        </span>
                      </StatusBadge>
                    ) : null}
                    {detail.submitted_at ? (
                      <Badge variant="outline" className="rounded-full">
                        {t.lead_submitted_at} {formatDate(detail.submitted_at, locale, t.common_not_set)}
                      </Badge>
                    ) : null}
                  </div>
                  <h2 className="mt-4 text-2xl font-semibold text-foreground">
                    {leadDisplayName(detail, tx)}
                  </h2>
                </section>

                <section className={cardClass("p-4")}>
                  <SectionTitle>{t.lead_intake_sheet_title}</SectionTitle>
                  <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                    <DetailCard
                      label={t.lead_full_name}
                      value={isAnonymizedLead(detail) ? deletedLeadLabel(tx) : dashOrValue(
                        [
                          detail.first_name,
                          detail.middle_name,
                          detail.last_name,
                          detail.suffix,
                        ]
                          .filter(Boolean)
                          .join(" "),
                        t,
                      )}
                    />
                    <DetailCard label={t.patients_email} value={detail.email || t.common_not_set} />
                    <DetailCard label={t.field_phone} value={detail.phone || t.common_not_set} />
                    <DetailCard label={t.leads_source} value={leadSourceLabel(detail.source, t)} />
                    {detailLeadType === "questionnaire" && detail.whatsapp_number ? (
                      <DetailCard label="WhatsApp" value={dashOrValue(detail.whatsapp_number, t)} />
                    ) : null}
                    {detailLeadType === "questionnaire" ? (
                      <DetailCard label={t.providers_country} value={dashOrValue(countryNameForDisplay(detail.country, lang), t)} />
                    ) : null}
                    {detailLeadType === "questionnaire" ? (
                      <DetailCard label={t.field_birth_date} value={formatDate(leadDetailDateOfBirth(detail), locale, t.common_not_set)} />
                    ) : null}
                    {detailLeadType === "questionnaire" ? (
                      <DetailCard label={t.lead_legal_sex} value={legalSexLabel(detail.legal_sex, t)} />
                    ) : null}
                    {detailLeadType === "questionnaire" && detail.locale ? (
                      <DetailCard label={t.lead_locale} value={detail.locale} />
                    ) : null}
                    {detailLeadType === "questionnaire" && detail.flow ? (
                      <DetailCard label={t.lead_flow} value={detail.flow} />
                    ) : null}
                  </div>
                  {permissions.canEdit ? (
                  <div className="mt-4 flex justify-end">
                    <Button
                      type="button"
                      disabled={Boolean(actionBusy)}
                      onClick={() => void promoteToConsole(detail.id)}
                    >
                      {actionBusy === `promote-console:${detail.id}` ? (
                        <LoaderCircle className="size-4 animate-spin" />
                      ) : (
                        <ArrowRight className="size-4" />
                      )}
                      {actionBusy === `promote-console:${detail.id}`
                        ? t.lead_promoting_to_console
                        : t.lead_promote_to_console}
                    </Button>
                  </div>
                  ) : null}
                </section>

                {detailLeadType === "form" && !detailMedicalHidden ? (
                  <section className={cardClass("p-4")}>
                    {detail.message ? (
                      <div className="rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                        {detail.message}
                      </div>
                    ) : (
                      <p className="mt-3 text-sm text-muted-foreground">{t.common_not_set}</p>
                    )}
                  </section>
                ) : null}

                {detailLeadType === "questionnaire" ? (
                  <>
                    {(detail.address_supplement || detail.street_address || detail.city || omitZeroPlaceholder(detail.state) || omitZeroPlaceholder(detail.zip_code)) ? (
                      <section className={cardClass("p-4")}>
                        <SectionTitle>{t.lead_section_address}</SectionTitle>
                        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                          {detail.address_supplement?.trim() ? (
                            <DetailCard label={t.providers_address_supplement} value={detail.address_supplement} />
                          ) : null}
                          <DetailCard label={t.providers_street} value={dashOrValue(detail.street_address, t)} />
                          <DetailCard label={t.providers_city} value={dashOrValue(detail.city, t)} />
                          <DetailCard label={t.lead_state_region} value={dashOrValue(omitZeroPlaceholder(detail.state), t)} />
                          <DetailCard label={t.lead_zip_code} value={dashOrValue(omitZeroPlaceholder(detail.zip_code), t)} />
                        </div>
                      </section>
                    ) : null}

                    <section className={cardClass("p-4")}>
                      <SectionTitle>{t.lead_questionnaire_snapshot}</SectionTitle>
                      <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                        <DetailCard label={t.lead_primary_language} value={leadLanguageLabel(detail.primary_language, t)} />
                        <DetailCard label={t.lead_needs_interpreter} value={yesNo(detail.needs_interpreter, t)} />
                        <DetailCard label={t.lead_location} value={leadLocationLabel(detail.location, t)} />
                        <DetailCard label={t.lead_location_detailed} value={leadLocationDetailedLabel(detail.location_detailed, t)} />
                        <DetailCard label={t.lead_wants_membership} value={yesNo(detail.wants_membership, t)} />
                        {detailMedicalHidden ? null : (
                          <DetailCard label={t.lead_selected_program} value={leadProgramServiceLabel(detail.selected_program, t)} />
                        )}
                        <DetailCard label={t.lead_can_travel} value={yesNo(detail.can_travel, t)} />
                        {detailMedicalHidden ? null : (
                          <>
                            <DetailCard label={t.lead_has_medical_records} value={leadMedicalRecordsLabel(detail.has_medical_records, t)} />
                            <DetailCard label={t.lead_records_in_accepted_language} value={yesNo(detail.records_in_accepted_language, t)} />
                          </>
                        )}
                        <DetailCard label={t.lead_has_travel_documents} value={yesNo(detail.has_travel_documents, t)} />
                        {detailMedicalHidden ? null : (
                          <>
                            <DetailCard label={t.lead_currently_in_treatment} value={yesNo(detail.currently_in_treatment, t)} />
                            <DetailCard label={t.lead_health_risk_for_travel} value={yesNo(detail.has_health_risk_for_travel, t)} />
                          </>
                        )}
                        <DetailCard
                          label={t.lead_services}
                          value={
                            detail.services && detail.services.length > 0
                              ? detail.services.map((service) => leadProgramServiceLabel(service, t)).join(", ")
                              : t.common_not_set
                          }
                        />
                        {detailMedicalHidden ? null : (
                          <>
                            <DetailCard label={t.lead_has_insurance} value={yesNo(detail.has_insurance, t)} />
                            <DetailCard label={t.lead_insurance_covers_germany} value={leadInsuranceCoverageLabel(detail.insurance_covers_germany, t)} />
                          </>
                        )}
                        <DetailCard label={t.lead_preferred_location} value={leadPreferredLocationLabel(detail.preferred_location, t)} />
                        <DetailCard label={t.lead_visit_timing} value={leadVisitTimingLabel(detail.visit_timing, t)} />
                        <DetailCard label={t.lead_email_consent} value={yesNo(detail.email_consent, t)} />
                        <DetailCard label={t.lead_whatsapp_consent} value={yesNo(detail.whatsapp_consent, t)} />
                        <DetailCard label={t.lead_consent_automated_contact} value={yesNo(detail.consent_automated_contact, t)} />
                        <DetailCard label={t.lead_consent_healthcare} value={yesNo(detail.consent_healthcare || leadConsentGiven(detail, "healthcare_consent"), t)} />
                        <DetailCard label={t.lead_consent_opt_out} value={yesNo(detail.consent_opt_out, t)} />
                        <DetailCard label={t.lead_consent_privacy_practices} value={yesNo(detail.consent_privacy_practices || leadConsentGiven(detail, "privacy_consent"), t)} />
                      </div>
                    </section>

                    {(detail.primary_concern_text || detail.additional_concerns || detail.message) ? (
                      <section className={cardClass("p-4")}>
                        <SectionTitle>{t.lead_section_health_concern}</SectionTitle>
                        {detail.primary_concern_text ? (
                          <div className="mt-4 rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                            {detail.primary_concern_text}
                          </div>
                        ) : null}
                        {detail.additional_concerns ? (
                          <div className="mt-3 rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                            {detail.additional_concerns}
                          </div>
                        ) : null}
                        {detail.message ? (
                          <div className="mt-3 rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                            {detail.message}
                          </div>
                        ) : null}
                      </section>
                    ) : null}
                  </>
                ) : null}

                {detail.attachments && detail.attachments.length > 0 ? (
                  <section className={cardClass("p-4")}>
                    <SectionTitle>
                      {`${t.lead_attachments} (${detail.attachments.length})`}
                    </SectionTitle>
                    <ul className="mt-4 space-y-1.5">
                      {detail.attachments.map((file) => (
                        <li
                          key={file.id}
                          className="flex items-center justify-between rounded-xl border border-border bg-muted px-3 py-2 text-sm"
                        >
                          <div>
                            <div className="font-medium text-foreground">{file.file_name}</div>
                            <div className="text-xs text-muted-foreground">
                              {dashOrValue(file.content_type, t)} - {formatSize(file.size_bytes, lang)}
                            </div>
                            {attachmentImportRefusalLabel(file, tx) ? (
                              <div className="text-xs text-amber-700" data-attachment-refused={file.id}>{attachmentImportRefusalLabel(file, tx)}</div>
                            ) : null}
                          </div>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={async () => {
                              try {
                                const blob = await downloadLeadAttachment(detail.id, file.id);
                                const url = URL.createObjectURL(blob);
                                const a = document.createElement("a");
                                a.href = url;
                                a.download = file.file_name;
                                document.body.appendChild(a);
                                a.click();
                                a.remove();
                                URL.revokeObjectURL(url);
                              } catch (downloadErr) {
                                setDetailError(localizeLeadError(
                                  downloadErr,
                                  t.lead_download_attachment_failed,
                                ));
                              }
                            }}
                          >
                            {t.lead_download_attachment}
                          </Button>
                        </li>
                      ))}
                    </ul>
                  </section>
                ) : null}
              </div>
            ) : (
            <div className="space-y-5">
            {paneTab === "overview" ? (
              <>
                <section className={cardClass("p-4")}>
                  <div className="flex flex-wrap items-center gap-2">
                    <StatusBadge tone={leadStatusTone(detail.qualification_status)}>
                      {statusLabel(detail.qualification_status, t)}
                    </StatusBadge>
                    <StatusBadge tone={complianceTone(detail.compliance_status)}>
                      {`${t.lead_compliance_status}: ${complianceStatusLabel(detail.compliance_status, t)}`}
                    </StatusBadge>
                    {complianceSignedWithoutDocument(detail) ? (
                      <StatusBadge tone="warning">
                        {t.lead_compliance_signed_without_document}
                      </StatusBadge>
                    ) : null}
                    {detailIsMinor ? (
                      <StatusBadge tone="info">{tx("Несовершеннолетний", "Minderjährig")}</StatusBadge>
                    ) : null}
                    {detailSanctionsConfirmed ? (
                      <StatusBadge tone="error">{tx("Санкции: подтверждённое совпадение", "Sanktionen: bestätigter Treffer")}</StatusBadge>
                    ) : null}
                    {detail.failed_outcome.status !== "none" ? (
                      <StatusBadge tone={failedOutcomeTone(detail.failed_outcome.status)}>
                        {failedOutcomeLabel(detail.failed_outcome.status, t)}
                      </StatusBadge>
                    ) : null}
                    {detail.converted_patient_id && detail.qualification_status !== "converted" ? (
                      <StatusBadge tone="success">{statusLabel("converted", t)}</StatusBadge>
                    ) : null}
                  </div>
                  <h2 className="mt-4 text-2xl font-semibold text-foreground">
                    {leadDisplayName(detail, tx)}
                  </h2>
                  <p className="mt-2 text-sm text-muted-foreground">
                    {t.users_created} {formatDate(detail.created_at, locale, t.common_not_set)}
                  </p>
                  {/* The card listed every other blocker but the one nobody can lift (QA 2026-11-10, E F-5). */}
                  {detailSanctionsConfirmed ? (
                    <div className="mt-3" data-testid="lead-detail-sanctions-confirmed">
                      <Banner tone="error">{sanctionsConfirmedReasonText(tx)}</Banner>
                    </div>
                  ) : null}
                </section>

                <section className={cardClass("p-4")}>
                  <SectionTitle>{t.lead_section_contact_origin}</SectionTitle>
                  <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                    <DetailCard label={t.patients_email} value={detail.email || t.common_not_set} />
                    <DetailCard label={t.field_phone} value={detail.phone || t.common_not_set} />
                    <DetailCard label={t.lead_type} value={leadTypeLabel(detail, t)} />
                    <DetailCard label={t.leads_source} value={leadSourceLabel(detail.source, t)} />
                    <DetailCard label={t.providers_country} value={countryNameForDisplay(detail.country, lang) || t.common_not_set} />
                    {detail.console_promoted_at ? (
                      <DetailCard
                        label={t.lead_console_promoted_at}
                        value={formatDate(detail.console_promoted_at, locale, t.common_not_set)}
                      />
                    ) : null}
                  </div>
                </section>

                {canStaffPath("/task-manager") ? (
                  <LinkedTasksSection
                    leadId={detail.id}
                    patientId={detail.converted_patient_id ?? undefined}
                    readOnly={!permissions.canEdit}
                    className="border border-border/70"
                  />
                ) : null}

                {detail.intake_source === "visitor_facade" || detail.intake_source === "website_contact" ? (
                  <section className={cardClass("p-4")}>
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full",
                          detail.intake_source === "website_contact"
                            ? "border-amber-200 bg-amber-50 text-amber-700"
                            : "border-sky-200 bg-sky-50 text-sky-700",
                        )}
                      >
                        {detail.intake_source === "website_contact"
                          ? t.lead_from_website_contact_form
                          : t.lead_from_website_wizard}
                      </Badge>
                      {detail.flow ? (
                        <Badge variant="outline" className="rounded-full">
                          {t.lead_flow}: {detail.flow}
                        </Badge>
                      ) : null}
                      {detail.locale ? (
                        <Badge variant="outline" className="rounded-full">
                          {t.lead_locale}: {detail.locale}
                        </Badge>
                      ) : null}
                      {detail.submitted_at ? (
                        <span className="text-xs text-muted-foreground">
                          {t.lead_submitted_at} {formatDate(detail.submitted_at, locale, t.common_not_set)}
                        </span>
                      ) : null}
                    </div>
                  </section>
                ) : null}

                <section className={cardClass("p-4")}>
                  <SectionTitle>{t.lead_section_identity}</SectionTitle>
                  <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                    <DetailCard
                      label={t.lead_full_name}
                      value={isAnonymizedLead(detail) ? deletedLeadLabel(tx) : dashOrValue(
                        [
                          detail.first_name,
                          detail.middle_name,
                          detail.last_name,
                          detail.suffix,
                        ]
                          .filter(Boolean)
                          .join(" ")
                      )}
                    />
                    <DetailCard label={t.field_birth_date} value={formatDate(leadDetailDateOfBirth(detail), locale, t.common_not_set)} />
                    <DetailCard label={t.lead_legal_sex} value={legalSexLabel(detail.legal_sex, t)} />
                    <DetailCard label={t.lead_primary_language} value={leadLanguageLabel(detail.primary_language, t)} />
                    <DetailCard label={t.lead_needs_interpreter} value={yesNo(detail.needs_interpreter, t)} />
                  </div>
                </section>

                <section className={cardClass("p-4")}>
                  <SectionTitle>{t.lead_section_address}</SectionTitle>
                  <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                    <DetailCard label={t.providers_country} value={dashOrValue(countryNameForDisplay(detail.country, lang), t)} />
                    <DetailCard label={t.providers_city} value={dashOrValue(detail.city, t)} />
                    <DetailCard label={t.lead_state_region} value={dashOrValue(omitZeroPlaceholder(detail.state), t)} />
                    <DetailCard label={t.lead_zip_code} value={dashOrValue(omitZeroPlaceholder(detail.zip_code), t)} />
                    {detail.address_supplement?.trim() ? (
                      <DetailCard label={t.providers_address_supplement} value={detail.address_supplement} />
                    ) : null}
                    <DetailCard label={t.providers_street} value={dashOrValue(detail.street_address, t)} />
                  </div>
                </section>

                {/* A minor is reached through the parents; their names and roles as in the wizard (QA 2026-10-22). */}
                {(detail.trusted_contacts ?? []).length > 0 || detailIsMinor ? (
                  <section className={cardClass("p-4")} data-testid="lead-detail-contacts">
                    <SectionTitle>
                      {detailIsMinor
                        ? tx("Родители и законные представители", "Eltern und gesetzliche Vertreter")
                        : tx("Контакты и представители", "Kontakte und Vertretung")}
                    </SectionTitle>
                    {(detail.trusted_contacts ?? []).length === 0 ? (
                      <p className="mt-3 text-sm text-muted-foreground">
                        {tx("Представитель не указан — добавьте его в мастере лида", "Kein Vertreter angegeben – im Lead-Assistenten ergänzen")}
                      </p>
                    ) : (
                      <ul className="mt-3 divide-y divide-border/70">
                        {(detail.trusted_contacts ?? []).map((contact) => (
                          <li key={contact.id} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                            <span className="font-medium text-foreground">{contact.name}</span>
                            {contact.relation ? (
                              <span className="text-xs text-muted-foreground">{trustedContactRelationLabel(contact.relation, tx)}</span>
                            ) : null}
                            <span className="min-w-0 break-all text-xs text-muted-foreground">
                              {[contact.email, contact.phone].filter(Boolean).join(" · ")}
                            </span>
                          </li>
                        ))}
                      </ul>
                    )}
                    {detailIsMinor && !detailIsConverted ? (
                      <LeadUncountedParentsNotice leadId={detail.id} tx={tx} lang={lang} onAcknowledged={reload} />
                    ) : null}
                  </section>
                ) : null}
              </>
            ) : null}

            {paneTab === "process" ? (
              <>
                {leadWorkflow ? (
                  <section className={cardClass("p-4")}>
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <SectionTitle>{t.lead_workflow_title}</SectionTitle>
                      <div className="flex flex-wrap gap-2">
                        <Badge variant="outline" className="rounded-full">
                          {formatUiText(t.lead_workflow_progress, {
                            completed: String(leadWorkflow.completedCount),
                            total: String(leadWorkflow.totalCount),
                          })}
                        </Badge>
                      </div>
                    </div>

                    <div className="mt-4 grid gap-2.5 xl:grid-cols-2">
                      <WorkflowActionCard
                        icon={<ClipboardCheck className="size-4" />}
                        title={t.lead_workflow_complete_gate_title}
                        status={
                          detail.readiness.qualification_ready
                            ? t.lead_workflow_done
                            : formatUiText(t.lead_workflow_progress, {
                                completed: String(
                                  leadWorkflow.readyQualificationChecks,
                                ),
                                total: String(
                                  leadWorkflow.qualificationChecksTotal,
                                ),
                              })
                        }
                        tone={
                          detail.readiness.qualification_ready
                            ? "success"
                            : "warning"
                        }
                        action={
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            onClick={() => setPaneTab("qualification")}
                          >
                            {t.lead_workflow_open_gate}
                            <ArrowRight className="size-3.5" />
                          </Button>
                        }
                      />

                      <WorkflowActionCard
                        icon={<ShieldCheck className="size-4" />}
                        title={t.lead_workflow_qualify_title}
                        status={
                          leadWorkflow.leadQualified
                            ? t.lead_workflow_done
                            : detail.readiness.qualification_ready && !permissions.canEdit
                              ? t.read_only_scope_title
                            : detail.readiness.qualification_ready
                              ? t.lead_workflow_available
                              : t.lead_workflow_blocked
                        }
                        tone={
                          leadWorkflow.leadQualified
                            ? "success"
                            : detail.readiness.qualification_ready
                              ? "info"
                              : "muted"
                        }
                        action={
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={
                              Boolean(actionBusy) ||
                              !permissions.canEdit ||
                              leadWorkflow.leadQualified ||
                              !detail.readiness.qualification_ready ||
                              detail.failed_outcome.status !== "none"
                            }
                            onClick={() => void updateStatus(detail.id, "qualified")}
                          >
                            {actionBusy === `status:${detail.id}:qualified` ? (
                              <LoaderCircle className="size-3.5 animate-spin" />
                            ) : null}
                            {t.lead_workflow_mark_qualified}
                          </Button>
                        }
                      />

                      <WorkflowActionCard
                        icon={<UserPlus className="size-4" />}
                        title={t.lead_workflow_convert_title}
                        status={
                          leadWorkflow.leadConverted
                            ? t.lead_workflow_done
                            : detail.readiness.conversion_ready && !permissions.canConvert
                              ? t.read_only_scope_title
                            : detail.readiness.conversion_ready
                              ? t.lead_workflow_available
                              : t.lead_workflow_blocked
                        }
                        tone={
                          leadWorkflow.leadConverted
                            ? "success"
                            : detail.readiness.conversion_ready
                              ? "info"
                              : "muted"
                        }
                        action={
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={
                              Boolean(actionBusy) ||
                              !permissions.canConvert ||
                              leadWorkflow.leadConverted ||
                              !detail.readiness.conversion_ready ||
                              detail.failed_outcome.status !== "none"
                            }
                            onClick={() => setPendingConvertLead(detail)}
                          >
                            {t.lead_convert_action}
                            <ArrowRight className="size-3.5" />
                          </Button>
                        }
                      />

                      <WorkflowActionCard
                        icon={<FileCheck2 className="size-4" />}
                        title={t.lead_workflow_failed_title}
                        status={
                          leadWorkflow.failedResolved
                            ? t.lead_workflow_done
                            : leadWorkflow.leadConverted
                              ? t.lead_workflow_locked
                              // A read-only role (CEO assistant) cannot close
                              // the lead: no «Можно выполнить» (QA E F-9).
                              : !permissions.canEdit
                                ? t.read_only_scope_title
                                : t.lead_workflow_available
                        }
                        tone={
                          leadWorkflow.failedResolved
                            ? "success"
                            : leadWorkflow.leadConverted || !permissions.canEdit
                              ? "muted"
                              : "warning"
                        }
                        action={
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={
                              // A read-only role has no form behind it.
                              !permissions.canEdit ||
                              leadWorkflow.failedResolved ||
                              leadWorkflow.leadConverted
                            }
                            onClick={() => setPaneTab("qualification")}
                          >
                            {t.lead_workflow_open_failed}
                            <ArrowRight className="size-3.5" />
                          </Button>
                        }
                      />
                    </div>
                  </section>
                ) : null}

                {/* The patient exists: the list of what a lead still lacks read «Не хватает»
                    next to «Пациент создан» (QA 2026-10-31). */}
                {detailIsConverted ? null : (
                <section className={cardClass("p-4")}>
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <SectionTitle>{t.lead_section_process_readiness}</SectionTitle>
                    <div className="flex flex-wrap gap-2">
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full",
                          detail.readiness.qualification_ready
                            ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                            : "border-amber-200 bg-amber-50 text-amber-700"
                        )}
                      >
                        {detail.readiness.qualification_ready
                          ? t.lead_qualification_ready
                          : t.lead_qualification_blocked}
                      </Badge>
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full",
                          detail.readiness.conversion_ready
                            ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                            : "border-rose-200 bg-rose-50 text-rose-700"
                        )}
                      >
                        {detail.readiness.conversion_ready
                          ? t.lead_conversion_ready
                          : t.lead_conversion_blocked}
                      </Badge>
                    </div>
                  </div>

                  <div className="mt-4 space-y-1.5">
                    {detail.readiness.checks.map((check) => (
                      <div
                        key={check.key}
                        className="flex min-w-0 items-center gap-3 rounded-lg px-2 py-1.5"
                      >
                        <div className="min-w-0">
                          <p className="break-words text-sm font-medium text-foreground">
                            {leadReadinessCheckLabel(check, t)}
                          </p>
                          {check.blocking_for ? (
                            <p className="mt-0.5 text-xs text-muted-foreground">
                              {t.lead_blocks} {leadStageLabel(check.blocking_for, t)}
                            </p>
                          ) : null}
                        </div>
                        <span className="h-px min-w-6 flex-1 bg-border/70" />
                        <Badge
                          variant="outline"
                          className={cn(
                            "shrink-0 rounded-full",
                            check.passed
                              ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                              : "border-rose-200 bg-rose-50 text-rose-700",
                          )}
                        >
                          {check.passed ? t.lead_ok : t.lead_missing}
                        </Badge>
                      </div>
                    ))}
                  </div>

                  {detail.readiness.blocking_reasons.length > 0 ? (
                    <div className="mt-4 rounded-2xl border border-rose-200 bg-rose-50 px-4 py-3">
                      <p className="text-sm font-semibold text-rose-700">
                        {t.lead_blocking_reasons}
                      </p>
                      <ul className="mt-2 space-y-1 text-sm text-rose-700">
                        {detail.readiness.blocking_reasons.map((reason) => (
                          <li key={reason}>- {leadReadinessReasonLabel(reason, t)}</li>
                        ))}
                      </ul>
                    </div>
                  ) : null}
                </section>
                )}

                <section className={cardClass("p-4")}>
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <SectionTitle>{t.lead_section_lifecycle}</SectionTitle>
                    <StatusBadge tone="neutral">
                      {`${t.lead_current_stage}: ${leadStageLabel(detail.lifecycle.current_stage, t)}`}
                    </StatusBadge>
                  </div>

                  <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                    <DetailCard
                      label={t.lead_current_stage}
                      value={leadStageLabel(detail.lifecycle.current_stage, t)}
                    />
                    <DetailCard
                      label={t.lead_entered_at}
                      value={formatDate(detail.lifecycle.stage_entered_at, locale, t.common_not_set)}
                    />
                  </div>

                  <div className="mt-4 space-y-2.5">
                    {detail.lifecycle.history.map((event) => (
                      <div
                        key={[
                          event.created_at,
                          event.from_stage ?? "",
                          event.to_stage,
                          event.transition_kind,
                          event.note ?? "",
                        ].join("|")}
                        className="rounded-2xl border border-border bg-muted px-4 py-2.5"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-3">
                          <div>
                            <p className="text-sm font-medium text-foreground">
                              {event.from_stage
                                ? `${leadStageLabel(event.from_stage, t)} -> ${leadStageLabel(event.to_stage, t)}`
                                : leadStageLabel(event.to_stage, t)}
                            </p>
                            <p className="mt-1 text-xs text-muted-foreground">
                              {leadTransitionKindLabel(event.transition_kind, t)}
                            </p>
                          </div>
                          <span className="text-xs text-muted-foreground">
                            {formatDate(event.created_at, locale, t.common_not_set)}
                          </span>
                        </div>
                        {leadLifecycleNoteLabel(event.transition_kind, event.note, tx) ? (
                          <p className="mt-2 text-sm text-muted-foreground">
                            {leadLifecycleNoteLabel(event.transition_kind, event.note, tx)}
                          </p>
                        ) : null}
                      </div>
                    ))}
                  </div>
                </section>
              </>
            ) : null}

            {paneTab === "qualification" ? (
              <>
                {gateForm && detail.failed_outcome.status === "none" ? (
                  <section className={cardClass("p-4")}>
                    <div className="flex items-center justify-between gap-3">
                      <SectionTitle>{t.lead_qualification_gate_data}</SectionTitle>
                    </div>

                    {gateEditable ? (
                    <form className="mt-4 space-y-4" onSubmit={handleSaveGateForm} noValidate>
                      <fieldset disabled={!permissions.canEdit} className="contents">
                      {gateSaveError ? <Banner tone="error">{gateSaveError}</Banner> : null}
                      <div className="grid gap-4 md:grid-cols-2">
                        <LeadField label={t.patients_email} htmlFor={GATE_FIELD_IDS.email} error={gateErrors.email}>
                          <Input
                            id={GATE_FIELD_IDS.email}
                            type="email"
                            autoComplete="off"
                            aria-invalid={Boolean(gateErrors.email)}
                            aria-describedby={gateErrors.email ? `${GATE_FIELD_IDS.email}-error` : undefined}
                            className={cn(shellInputClassName, gateErrors.email && "border-destructive")}
                            value={gateForm.email}
                            onChange={(event) => {
                              setGateErrors((current) => ({ ...current, email: undefined }));
                              setGateForm((current) =>
                                current
                                  ? { ...current, email: event.target.value }
                                  : current
                              );
                            }}
                          />
                          <EmailDomainWarning email={gateForm.email} lang={lang} />
                        </LeadField>
                        <LeadField label={t.field_phone} htmlFor={GATE_FIELD_IDS.phone} error={gateErrors.phone}>
                          <Input
                            id={GATE_FIELD_IDS.phone}
                            type="tel"
                            autoComplete="off"
                            aria-invalid={Boolean(gateErrors.phone)}
                            aria-describedby={gateErrors.phone ? `${GATE_FIELD_IDS.phone}-error` : undefined}
                            className={cn(shellInputClassName, gateErrors.phone && "border-destructive")}
                            value={gateForm.phone}
                            onChange={(event) => {
                              setGateErrors((current) => ({ ...current, phone: undefined }));
                              setGateForm((current) =>
                                current
                                  ? { ...current, phone: event.target.value }
                                  : current
                              );
                            }}
                          />
                        </LeadField>
                        {/* The same pickers as the wizard: a stored code reads as its name (QA 2026-10-22). */}
                        <LeadField label={tx("Страна проживания", "Wohnsitzland")}>
                          <CountrySelect
                            value={gateForm.country}
                            lang={lang}
                            className={selectClassName}
                            aria-label={tx("Страна проживания", "Wohnsitzland")}
                            onChange={(value) =>
                              setGateForm((current) =>
                                current
                                  ? { ...current, country: value ?? "" }
                                  : current
                              )
                            }
                          />
                        </LeadField>
                        <LeadField
                          label={t.lead_primary_language}
                          htmlFor="lead-gate-primary-language"
                        >
                          <NativeComboboxSelect
                            id="lead-gate-primary-language"
                            value={gateForm.primaryLanguage}
                            className={selectClassName}
                            onChange={(event) =>
                              setGateForm((current) =>
                                current
                                  ? { ...current, primaryLanguage: event.target.value }
                                  : current
                              )
                            }
                          >
                            <option value="">{tx("Выберите", "Auswählen")}</option>
                            {gateForm.primaryLanguage && !gateLanguageOptions.some((item) => item.value === gateForm.primaryLanguage) ? (
                              <option value={gateForm.primaryLanguage}>{gateForm.primaryLanguage}</option>
                            ) : null}
                            {gateLanguageOptions.map((item) => (
                              <option
                                key={item.value}
                                value={item.value}
                                data-search-text={`${item.value} ${languageLabel(item.value, "ru")} ${languageLabel(item.value, "de")} ${englishLanguageName(item.value)}`}
                              >
                                {languageLabel(item.value, lang)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </LeadField>
                        <LeadField
                          label={t.field_birth_date}
                          htmlFor={GATE_FIELD_IDS.dateOfBirth}
                          error={gateErrors.dateOfBirth ?? gateBirthDateEntryError}
                        >
                          <Input
                            id={GATE_FIELD_IDS.dateOfBirth}
                            type="date"
                            min={EARLIEST_GATE_BIRTH_DATE}
                            max={appDateKey()}
                            onPickerValidation={setGateBirthDateEntryError}
                            aria-invalid={Boolean(gateErrors.dateOfBirth ?? gateBirthDateEntryError)}
                            aria-describedby={gateErrors.dateOfBirth ?? gateBirthDateEntryError ? `${GATE_FIELD_IDS.dateOfBirth}-error` : undefined}
                            className={cn(shellInputClassName, (gateErrors.dateOfBirth ?? gateBirthDateEntryError) && "border-destructive")}
                            value={gateForm.dateOfBirth}
                            onChange={(event) => {
                              setGateErrors((current) => ({ ...current, dateOfBirth: undefined }));
                              setGateForm((current) =>
                                current
                                  ? { ...current, dateOfBirth: event.target.value }
                                  : current
                              );
                            }}
                          />
                        </LeadField>
                        <LeadField label={t.lead_legal_sex} htmlFor={GATE_FIELD_IDS.legalSex} error={gateErrors.legalSex}>
                          <NativeComboboxSelect
                            id={GATE_FIELD_IDS.legalSex}
                            value={gateForm.legalSex || "__unset__"}
                            aria-invalid={Boolean(gateErrors.legalSex)}
                            onChange={(event) => {
                              setGateErrors((current) => ({ ...current, legalSex: undefined }));
                              setGateForm((current) =>
                                current
                                  ? {
                                      ...current,
                                      legalSex:
                                        event.target.value && event.target.value !== "__unset__"
                                          ? event.target.value
                                          : "",
                                    }
                                  : current
                              );
                            }}
                            className={selectClassName}
                          >
                            <option value="__unset__">{t.common_not_set}</option>
                            {LEGAL_SEX_OPTIONS.map((option) => (
                              <option key={option} value={option}>
                                {legalSexLabel(option, t)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </LeadField>
                        <LeadField
                          label={t.lead_compliance_status}
                          htmlFor="lead-gate-compliance-status"
                        >
                          <NativeComboboxSelect
                            id="lead-gate-compliance-status"
                            value={gateForm.complianceStatus}
                            onChange={(event) =>
                              setGateForm((current) =>
                                current
                                  ? { ...current, complianceStatus: event.target.value }
                                  : current
                              )
                            }
                            className={selectClassName}
                          >
                            {COMPLIANCE_OPTIONS.map((option) => (
                              <option
                                key={option}
                                value={option}
                                disabled={!complianceOptionSelectable(option, detail.compliance_status)}
                              >
                                {complianceStatusLabel(option, t)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                          {complianceSignedWithoutDocument(detail) ? (
                            <p className="mt-1 text-xs text-amber-700">
                              {t.lead_compliance_signed_without_document}
                            </p>
                          ) : null}
                        </LeadField>
                        {/* Staff's own comment, the one typed with a new lead: the client never
                            reads it. The field used to edit the client's «Индивидуальные пожелания»
                            under the label «Заметки» (QA 2026-11-10, C-F1). */}
                        <div className="md:col-span-2">
                          <ServicesInternalNoteField
                            id="lead-gate-internal-note"
                            value={gateForm.internalNote}
                            onChange={(value) =>
                              setGateForm((current) =>
                                current
                                  ? { ...current, internalNote: value }
                                  : current
                              )
                            }
                            tx={tx}
                            labelClassName={tokens.text.label}
                            textareaClassName={cn(textareaClassName, "min-h-[72px]")}
                          />
                        </div>
                      </div>

                      <div className="grid gap-3 md:grid-cols-2">
                        <label className={cn("flex items-start gap-3 rounded-lg px-4 py-3 text-sm text-foreground", tokens.surface.mutedCard)}>
                          <input
                            type="checkbox"
                            className={checkboxClass}
                            checked={gateForm.consentHealthcare}
                            // Sales cannot change the Art. 9 consent (server 403).
                            disabled={detailMedicalHidden}
                            onChange={(event) =>
                              setGateForm((current) =>
                                current
                                  ? {
                                      ...current,
                                      consentHealthcare: event.target.checked,
                                    }
                                  : current
                              )
                            }
                          />
                          <span>{t.lead_healthcare_consent_available}</span>
                        </label>
                        <label className={cn("flex items-start gap-3 rounded-lg px-4 py-3 text-sm text-foreground", tokens.surface.mutedCard)}>
                          <input
                            type="checkbox"
                            className={checkboxClass}
                            checked={gateForm.consentPrivacyPractices}
                            onChange={(event) =>
                              setGateForm((current) =>
                                current
                                  ? {
                                      ...current,
                                      consentPrivacyPractices: event.target.checked,
                                    }
                                  : current
                              )
                            }
                          />
                          <span>{t.lead_privacy_practices_accepted}</span>
                        </label>
                      </div>

                      <div className="flex justify-end">
                        <Button type="submit" disabled={gateBusy} data-testid="lead-gate-save">
                          {gateBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                          {t.lead_save_gate_data}
                        </Button>
                      </div>
                      </fieldset>
                    </form>
                    ) : (
                      <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                        <DetailCard label={t.patients_email} value={gateForm.email || t.common_not_set} />
                        <DetailCard label={t.field_phone} value={gateForm.phone || t.common_not_set} />
                        <DetailCard
                          label={tx("Страна проживания", "Wohnsitzland")}
                          value={countryNameForDisplay(gateForm.country, lang) || t.common_not_set}
                        />
                        <DetailCard
                          label={t.lead_primary_language}
                          value={leadLanguageLabel(gateForm.primaryLanguage, t)}
                        />
                        <DetailCard
                          label={t.field_birth_date}
                          value={formatDate(gateForm.dateOfBirth, locale, t.common_not_set)}
                        />
                        <DetailCard
                          label={t.lead_legal_sex}
                          value={legalSexLabel(gateForm.legalSex, t)}
                        />
                        <DetailCard
                          label={t.lead_compliance_status}
                          value={complianceStatusLabel(gateForm.complianceStatus, t)}
                        />
                        <DetailCard
                          label={tx("Внутренний комментарий (клиент не видит)", "Interner Kommentar (für den Kunden nicht sichtbar)")}
                          value={gateForm.internalNote || t.common_not_set}
                        />
                        <DetailCard
                          label={t.lead_healthcare_consent_available}
                          value={yesNo(gateForm.consentHealthcare || leadConsentGiven(detail, "healthcare_consent"), t)}
                        />
                        <DetailCard
                          label={t.lead_privacy_practices_accepted}
                          value={yesNo(gateForm.consentPrivacyPractices || leadConsentGiven(detail, "privacy_consent"), t)}
                        />
                      </div>
                    )}
                  </section>
                ) : null}

                {detail.converted_patient_id ? null : (
                  <section className={cardClass("p-4")}>
                    <div className="flex flex-wrap items-center justify-between gap-3">
                      <div>
                        {/* A closed lead reads what was decided, not the instruction to close it. */}
                        <SectionTitle>
                          {detail.failed_outcome.status !== "none"
                            ? tx("Лид закрыт", "Lead geschlossen")
                            : t.lead_failed_resolution_title}
                        </SectionTitle>
                      </div>
                      {detail.failed_outcome.status !== "none" ? (
                        <Badge
                          variant="outline"
                          className={cn(
                            "rounded-full",
                            detail.failed_outcome.status === "delete_anonymized"
                              ? "border-rose-200 bg-rose-50 text-rose-700"
                              : "border-slate-200 bg-slate-100 text-slate-700"
                          )}
                        >
                          {failedOutcomeLabel(detail.failed_outcome.status, t)}
                        </Badge>
                      ) : null}
                    </div>

                    {detail.failed_outcome.status !== "none" ? (
                      <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                        <DetailCard
                          label={t.lead_resolution}
                          value={failedOutcomeLabel(detail.failed_outcome.status, t)}
                        />
                        <DetailCard
                          label={t.lead_processed_at}
                          value={
                            formatDate(detail.failed_outcome.processed_at, locale, t.common_not_set)
                          }
                        />
                        <DetailCard
                          label={t.lead_failed_from}
                          value={leadStageLabel(detail.failed_outcome.from_status, t)}
                        />
                        <DetailCard
                          label={t.lead_failure_reason}
                          value={leadFailureReasonLabel(detail.failed_outcome.reason, tx) ?? t.common_not_set}
                        />
                      </div>
                    ) : null}

                    {/* «Не подходит» stores its reason before the outcome; who cannot edit still reads it. */}
                    {detail.failed_outcome.status === "none"
                      && !permissions.canEdit
                      && leadFailureReasonLabel(detail.failed_outcome.reason, tx) ? (
                      <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                        <DetailCard
                          label={t.lead_failure_reason}
                          value={leadFailureReasonLabel(detail.failed_outcome.reason, tx) ?? t.common_not_set}
                        />
                      </div>
                    ) : null}

                    {detail.failed_outcome.status === "none" && permissions.canEdit ? (
                      <form className="mt-4 space-y-4" onSubmit={handleResolveFailedLead} noValidate>
                        <div className="grid gap-4 md:grid-cols-2">
                          <LeadField label={t.lead_resolution} htmlFor="lead-failed-resolution">
                            <NativeComboboxSelect
                              id="lead-failed-resolution"
                              value={failedLeadForm.resolution}
                              onChange={(event) =>
                                setFailedLeadForm((current) => ({
                                  ...current,
                                  resolution: event.target.value === "delete" ? "delete" : "archive",
                                }))
                              }
                            className={selectClassName}
                          >
                            <option value="archive">{t.lead_archive}</option>
                            {user?.role === "patient_manager" || user?.role === "ceo" ? (
                              <option value="delete">{t.lead_delete_and_anonymize}</option>
                            ) : null}
                          </NativeComboboxSelect>
                          </LeadField>
                          {/* A reason from the list, or «Другое» with an own text (QA 2026-10-11, A-39a). */}
                          <LeadField label={t.lead_failure_reason} htmlFor="lead-failed-reason">
                            <NativeComboboxSelect
                              id="lead-failed-reason"
                              value={failedLeadForm.reason}
                              required
                              aria-invalid={Boolean(failedReasonError) && !failedLeadForm.reason}
                              onChange={(event) => {
                                const reason = event.target.value;
                                setFailedReasonError("");
                                setFailedLeadForm((current) => ({ ...current, reason }));
                              }}
                              className={selectClassName}
                            >
                              <option value="">{tx("Выберите причину", "Grund auswählen")}</option>
                              {LEAD_FAILURE_REASONS.map((reason) => (
                                <option key={reason.code} value={reason.code}>{tx(reason.ru, reason.de)}</option>
                              ))}
                              <option value={LEAD_FAILURE_REASON_OTHER}>{leadFailureReasonOtherLabel(tx)}</option>
                            </NativeComboboxSelect>
                          </LeadField>
                        </div>

                        {failedLeadForm.reason === LEAD_FAILURE_REASON_OTHER ? (
                          <LeadField label={tx("Опишите причину", "Grund beschreiben")} htmlFor="lead-failed-reason-text">
                            <Input
                              id="lead-failed-reason-text"
                              className={shellInputClassName}
                              value={failedLeadForm.reasonText}
                              maxLength={LEAD_FAILURE_REASON_MAX_LENGTH}
                              required
                              aria-invalid={Boolean(failedReasonError)}
                              onChange={(event) => {
                                const reasonText = event.target.value;
                                setFailedReasonError("");
                                setFailedLeadForm((current) => ({ ...current, reasonText }));
                              }}
                            />
                          </LeadField>
                        ) : null}
                        {failedReasonError ? (
                          <p role="alert" className="text-xs text-destructive" data-testid="lead-failed-reason-error">
                            {failedReasonError}
                          </p>
                        ) : null}

                        <LeadField label={t.lead_internal_note} htmlFor="lead-failed-note">
                          <textarea
                            id="lead-failed-note"
                            value={failedLeadForm.note}
                            onChange={(event) =>
                              setFailedLeadForm((current) => ({
                                ...current,
                                note: event.target.value,
                              }))
                            }
                            className={cn(textareaClassName, "min-h-[96px]")}
                            rows={4}
                          />
                        </LeadField>

                        {failedLeadForm.resolution === "delete" ? (
                          <Banner tone="warning">
                            {t.lead_delete_warning}
                          </Banner>
                        ) : null}

                        <div className="flex justify-end">
                          <Button type="submit" variant="outline" disabled={failedLeadBusy}>
                            {failedLeadBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                            {t.lead_save_failed_resolution}
                          </Button>
                        </div>
                      </form>
                    ) : null}
                    <LeadConfirmDialog
                      open={failedDeleteConfirmOpen}
                      testId="lead-delete-anonymize-dialog"
                      title={tx("Удалить и анонимизировать лид?", "Lead löschen und anonymisieren?")}
                      description={tx(
                        "Данные лида и вложения будут удалены безвозвратно.",
                        "Die Daten des Leads und die Anhänge werden endgültig gelöscht.",
                      )}
                      confirmLabel={tx("Удалить безвозвратно", "Endgültig löschen")}
                      cancelLabel={tx("Отмена", "Abbrechen")}
                      destructive
                      busy={failedLeadBusy}
                      onConfirm={() => void submitFailedLeadResolution()}
                      onCancel={() => setFailedDeleteConfirmOpen(false)}
                    />
                  </section>
                )}
              </>
            ) : null}

            {paneTab === "details" ? (
              <>
                {(detail.location ||
                  detail.location_detailed ||
                  detail.wants_membership !== null ||
                  detail.can_travel !== null ||
                  detail.has_medical_records ||
                  detail.has_travel_documents !== null) ? (
                  <section className={cardClass("p-4")}>
                    <SectionTitle>{t.lead_section_eligibility_path}</SectionTitle>
                    <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <DetailCard label={t.lead_location} value={leadLocationLabel(detail.location, t)} />
                      <DetailCard label={t.lead_location_detailed} value={leadLocationDetailedLabel(detail.location_detailed, t)} />
                      <DetailCard label={t.lead_wants_membership} value={yesNo(detail.wants_membership, t)} />
                      {detailMedicalHidden ? null : (
                        <DetailCard
                          label={t.lead_selected_program}
                          value={leadProgramServiceLabel(detail.selected_program, t)}
                        />
                      )}
                      <DetailCard label={t.lead_can_travel} value={yesNo(detail.can_travel, t)} />
                      {detailMedicalHidden ? null : (
                        <>
                          <DetailCard label={t.lead_has_medical_records} value={leadMedicalRecordsLabel(detail.has_medical_records, t)} />
                          <DetailCard label={t.lead_records_in_accepted_language} value={yesNo(detail.records_in_accepted_language, t)} />
                        </>
                      )}
                      <DetailCard label={t.lead_has_travel_documents} value={yesNo(detail.has_travel_documents, t)} />
                    </div>
                  </section>
                ) : null}

                {!detailMedicalHidden && (detail.currently_in_treatment !== null ||
                  detail.has_health_risk_for_travel !== null ||
                  detail.primary_concern_text ||
                  detail.additional_concerns) ? (
                  <section className={cardClass("p-4")}>
                    <SectionTitle>{t.lead_section_health_concern}</SectionTitle>
                    <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <DetailCard label={t.lead_currently_in_treatment} value={yesNo(detail.currently_in_treatment, t)} />
                      <DetailCard label={t.lead_health_risk_for_travel} value={yesNo(detail.has_health_risk_for_travel, t)} />
                    </div>
                    {detail.primary_concern_text ? (
                      <div className="mt-4 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                        {detail.primary_concern_text}
                      </div>
                    ) : null}
                    {detail.additional_concerns ? (
                      <div className="mt-3 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                        {detail.additional_concerns}
                      </div>
                    ) : null}
                  </section>
                ) : null}

                {(detail.services?.length ||
                  detail.has_insurance !== null ||
                  detail.insurance_covers_germany) ? (
                  <section className={cardClass("p-4")}>
                    <SectionTitle>{t.lead_section_services_insurance}</SectionTitle>
                    <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <DetailCard
                        label={t.lead_services}
                        value={
                          detail.services && detail.services.length > 0
                            ? detail.services
                                .map((service) => leadProgramServiceLabel(service, t))
                                .join(", ")
                            : t.common_not_set
                        }
                      />
                      {detailMedicalHidden ? null : (
                        <>
                          <DetailCard label={t.lead_has_insurance} value={yesNo(detail.has_insurance, t)} />
                          <DetailCard label={t.lead_insurance_covers_germany} value={leadInsuranceCoverageLabel(detail.insurance_covers_germany, t)} />
                        </>
                      )}
                    </div>
                  </section>
                ) : null}

                {(detail.preferred_location ||
                  detail.visit_timing ||
                  detail.message) ? (
                  <section className={cardClass("p-4")}>
                    <SectionTitle>{t.lead_section_wrap_up}</SectionTitle>
                    <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <DetailCard label={t.lead_preferred_location} value={leadPreferredLocationLabel(detail.preferred_location, t)} />
                      <DetailCard label={t.lead_visit_timing} value={leadVisitTimingLabel(detail.visit_timing, t)} />
                    </div>
                    {detail.message ? (
                      <div className="mt-4 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground whitespace-pre-wrap">
                        {detail.message}
                      </div>
                    ) : null}
                  </section>
                ) : null}

                {detail.intake_source === "visitor_facade" ? (
                  <section className={cardClass("p-4")}>
                    <SectionTitle>{t.lead_section_consents}</SectionTitle>
                    <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <DetailCard label={t.lead_consent_automated_contact} value={yesNo(detail.consent_automated_contact, t)} />
                      <DetailCard label={t.lead_consent_healthcare} value={yesNo(detail.consent_healthcare || leadConsentGiven(detail, "healthcare_consent"), t)} />
                      <DetailCard label={t.lead_consent_opt_out} value={yesNo(detail.consent_opt_out, t)} />
                      <DetailCard label={t.lead_consent_privacy_practices} value={yesNo(detail.consent_privacy_practices || leadConsentGiven(detail, "privacy_consent"), t)} />
                      <DetailCard label={t.lead_email_consent} value={yesNo(detail.email_consent, t)} />
                      <DetailCard label={t.lead_whatsapp_consent} value={yesNo(detail.whatsapp_consent, t)} />
                    </div>
                  </section>
                ) : null}

                {isAnonymizedLead(detail) ? null : (
                  // The identity copies of the lead, its representatives and the
                  // payer, for every role the server sends them to (owner decision
                  // 2026-10-24: Sales opens the identity scans it uploads). A role
                  // with leads.edit and no wizard enters the document data here.
                  <section className={cardClass("p-4")} data-testid="lead-detail-identity-documents">
                    <LeadIdentityDocumentsBlock
                      key={detail.id}
                      leadId={detail.id}
                      showDataForm={permissions.canEdit && !permissions.canConvert && !detailOutOfWork && !detailIsConverted}
                      tx={tx}
                      lang={lang}
                      title={(count) => <SectionTitle>{`${t.lead_identity_documents} (${count})`}</SectionTitle>}
                    />
                  </section>
                )}

                {isAnonymizedLead(detail) ? null : (
                  // Fields from /admin/custom-fields (owner decision 2026-11-12):
                  // not medical, so every role that opens the lead card sees them.
                  <CustomFieldsSection
                    key={`custom-fields-${detail.id}`}
                    entityId={detail.id}
                    locked={detailOutOfWork || detailIsConverted}
                    className={cardClass("p-4")}
                    renderTitle={(title) => <SectionTitle>{title}</SectionTitle>}
                  />
                )}

                <section className={cardClass("p-4")}>
                  <SectionTitle>
                    {`${t.lead_attachments} (${detailMedicalHidden ? detail.attachment_count ?? 0 : detail.attachments?.length ?? 0})`}
                  </SectionTitle>
                  {detailMedicalHidden ? (
                    <p className="mt-3 text-sm text-muted-foreground">{t.lead_attachments_medical_only}</p>
                  ) : detail.attachments && detail.attachments.length > 0 ? (
                    <ul className="mt-4 space-y-1.5">
                      {detail.attachments.map((file) => (
                        <li
                          key={file.id}
                          className="flex items-center justify-between rounded-xl border border-border bg-muted px-3 py-2 text-sm"
                        >
                          <div>
                            <div className="font-medium text-foreground">{file.file_name}</div>
                            <div className="text-xs text-muted-foreground">
                              {dashOrValue(file.content_type, t)} - {formatSize(file.size_bytes, lang)}
                            </div>
                            {attachmentImportRefusalLabel(file, tx) ? (
                              <div className="text-xs text-amber-700" data-attachment-refused={file.id}>{attachmentImportRefusalLabel(file, tx)}</div>
                            ) : null}
                          </div>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={async () => {
                              if (!detail) return;
                              try {
                                const blob = await downloadLeadAttachment(detail.id, file.id);
                                const url = URL.createObjectURL(blob);
                                const a = document.createElement("a");
                                a.href = url;
                                a.download = file.file_name;
                                document.body.appendChild(a);
                                a.click();
                                a.remove();
                                URL.revokeObjectURL(url);
                              } catch (downloadErr) {
                                setDetailError(localizeLeadError(
                                  downloadErr,
                                  t.lead_download_attachment_failed,
                                ));
                              }
                            }}
                          >
                            {t.lead_download_attachment}
                          </Button>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="mt-3 text-sm text-muted-foreground">{t.lead_no_files_uploaded}</p>
                  )}
                  {/* `notes` is the client's own text of the cabinet, not an internal note
                      (QA 2026-11-10, C-F1); staff's comment is `services_internal_note`. */}
                  {detail.notes ? (
                    <div className="mt-4 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground" data-testid="lead-detail-client-wishes">
                      <div className="mb-1 text-xs text-muted-foreground">
                        {tx(
                          "Индивидуальные пожелания клиента (видно клиенту в кабинете)",
                          "Individuelle Wünsche des Kunden (für den Kunden im Portal sichtbar)",
                        )}
                      </div>
                      <span className="whitespace-pre-wrap">{detail.notes}</span>
                    </div>
                  ) : null}
                  {detail.services_internal_note ? (
                    <div className="mt-4 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground" data-testid="lead-detail-internal-note">
                      <div className="mb-1 text-xs text-muted-foreground">
                        {tx("Внутренний комментарий (клиент не видит)", "Interner Kommentar (für den Kunden nicht sichtbar)")}
                      </div>
                      <span className="whitespace-pre-wrap">{detail.services_internal_note}</span>
                    </div>
                  ) : null}
                </section>
              </>
            ) : null}
            </div>
            )}
            </>
          ) : (
            <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
              {t.lead_select_from_queue}
            </div>
          )}
        </div>
      </div>
    </div>
  );

  return (
    <>
      <div className="space-y-6">
        <PageHeader
          title={t.leads_title}
          description={t.leads_subtitle}
          actions={
            <>
              {permissions.canCreate ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5"
                  onClick={() => {
                    if (permissions.canConvert) {
                      preloadLeadWizard();
                      setDetailOpen(false);
                      setWizardLeadId(null);
                      setNewLeadSourcePerson(null);
                      setNewLeadWizardSession((session) => session + 1);
                      setNewLeadWizardOpen(true);
                      syncLeadQuery(undefined, { replace: false });
                    } else {
                      setCreateError("");
                      setCreateForm(blankLeadForm());
                      setCreateOpen(true);
                    }
                  }}
                >
                  <Plus className="size-4" />
                  {t.leads_new}
                </Button>
              ) : null}
            </>
          }
        />

        {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
        {successMessage ? <SuccessBanner>{successMessage}</SuccessBanner> : null}

        <AdminTableCard>
          <DataTableSurface
            // The table pages after its column filters and sorting: a filter such as
            // «Автоудаление ≤ 3» sees every lead, not only the 50 on the page (QA 2026-10-30).
            rows={filteredLeads}
            pagination={{
              pageSize: LEAD_PAGE_SIZE,
              resetKey: leadPaginationResetKey,
              className: "border-b border-border/60 bg-field px-4 py-0.5",
            }}
            columns={leadColumns}
            renderRowDetail={renderLeadRowDetail}
            rowId={(row) => row.id}
            defaultDensity="compact"
            defaultFrozenColumns={LEAD_DEFAULT_FROZEN_COLUMNS}
            dictionary={t as unknown as Record<string, string>}
            groupLabels={leadColumnGroupLabelsByName}
            loading={loading}
            maxFrozenColumns={LEAD_MAX_FROZEN_COLUMNS}
            toolbarStart={
              <>
            <ToolbarField label={t.common_search} className="w-full min-w-0 sm:min-w-[220px] sm:flex-1 sm:max-w-sm">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                className={cn(shellInputClassName, "h-8 rounded-md bg-field pl-8 text-base lg:text-xs pointer-coarse:text-base")}
                placeholder={t.common_search}
                value={filters.search}
                data-readonly="exempt"
                onChange={(event) =>
                  setFilters((current) => ({ ...current, search: event.target.value }))
                }
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    setFilters((current) => ({ ...current, search: "" }));
                    (event.target as HTMLInputElement).blur();
                  }
                }}
              />
            </div>
            </ToolbarField>

            <ToolbarField label={t.users_status} className="w-full sm:w-auto">
            <NativeComboboxSelect
              aria-label={t.users_status}
              value={filters.status || "__all__"}
              onChange={(event) => {
                const status = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({
                  ...current,
                  status,
                  includeArchived: status === "archived" || status === "deleted" ? "true" : current.includeArchived,
                }));
              }}
              className={cn(selectClassName, "h-8 w-full rounded-md bg-field text-base sm:w-[190px] lg:text-xs pointer-coarse:text-base")}
            >
              <option value="__all__">{t.users_status}</option>
              {STATUS_OPTIONS.map((status) => (
                <option key={status} value={status}>
                  {statusLabel(status, t)}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={t.lead_type} className="w-full sm:w-auto">
            <NativeComboboxSelect
              aria-label={t.lead_type}
              value={filters.leadType || "__all__"}
              onChange={(event) => {
                const leadType = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                setFilters((current) => ({ ...current, leadType }));
              }}
              className={cn(selectClassName, "h-8 w-full rounded-md bg-field text-base sm:w-[170px] lg:text-xs pointer-coarse:text-base")}
            >
              <option value="__all__">{t.lead_type}</option>
              {LEAD_TYPE_OPTIONS.map((type) => (
                <option key={type} value={type}>
                  {leadTypeLabel(type, t)}
                </option>
              ))}
            </NativeComboboxSelect>
            </ToolbarField>

            <ToolbarField label={tx("Архив", "Archiv")} className="w-full sm:w-auto">
            <NativeComboboxSelect
              aria-label={tx("Архив", "Archiv")}
              value={filters.includeArchived || "false"}
              onChange={(event) => {
                const includeArchived = event.target.value === "true" ? "true" : "false";
                setFilters((current) => ({
                  ...current,
                  includeArchived,
                  status:
                    includeArchived === "false" && current.status === "archived"
                      ? ""
                      : current.status,
                }));
              }}
              className={cn(selectClassName, "h-8 w-full rounded-md bg-field text-base sm:w-[170px] lg:text-xs pointer-coarse:text-base")}
            >
              <option value="false">
                {t.lead_filter_active_leads}
              </option>
              <option value="true">
                {t.lead_filter_with_archive}
              </option>
            </NativeComboboxSelect>
            </ToolbarField>

            <div className="ml-auto flex items-center gap-1">
              <Button
                type="button"
                variant="outline"
                size="icon-sm"
                title={t.common_refresh}
                aria-label={t.common_refresh}
                onClick={reload}
              >
                <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
              </Button>
              {openRequestsOnly ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid="leads-open-requests-filter"
                  title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                  onClick={clearOpenRequestsFilter}
                >
                  {lang === "de" ? "Nur mit neuen Anfragen" : "Только с новыми запросами"}
                  <X className="size-3.5" />
                </Button>
              ) : null}
              {listPeriod ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid="leads-period-filter"
                  title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                  onClick={clearListPeriod}
                >
                  {listPeriod.field === "created"
                    ? lang === "de" ? `Erstellt in ${listPeriod.days} Tagen` : `Созданы за ${listPeriod.days} дн.`
                    : lang === "de" ? `Status in ${listPeriod.days} Tagen erreicht` : `Статус получен за ${listPeriod.days} дн.`}
                  <X className="size-3.5" />
                </Button>
              ) : null}
              {anyQuickFilterActive ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setFilters(DEFAULT_FILTERS);
                    if (listPeriod) clearListPeriod();
                  }}
                >
                  <X className="size-3.5" />
                  {t.common_reset}
                </Button>
              ) : null}
            </div>
              </>
            }
            activeRowId={permissions.canOpen ? wizardLeadId || selectedLeadId || null : null}
            onRowClick={permissions.canOpen ? openLeadFromRow : undefined}
            rowAccent={(row) => leadRowAccent(row.qualification_status)}
            emptyState={
              <div className={cn("rounded-xl px-6 py-10 text-center", tokens.surface.dashed)}>
                <div className="text-sm font-medium text-foreground">{t.lead_empty_title}</div>
                <p className="mt-2 text-xs text-muted-foreground">
                  {t.lead_empty_description}
                </p>
              </div>
            }
          />
        </AdminTableCard>

        {isConciergeReadOnly ? (
          <Dialog
            open={detailOpen}
            onOpenChange={(open) => {
              setDetailOpen(open);
              if (!open) syncLeadQuery(undefined, { replace: false });
            }}
          >
            <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[91vw] sm:max-w-[91vw]">
              <DialogTitle className="sr-only">
                {detail
                  ? leadDisplayName(detail, tx)
                  : t.leads_title}
              </DialogTitle>
              <OverlayDirtyBaseline version={leadFormsBaselineVersion} />
              {detailPaneNode}
            </DialogContent>
          </Dialog>
        ) : (
          <Sheet
            open={detailOpen}
            onOpenChange={(open) => {
              setDetailOpen(open);
              if (!open) syncLeadQuery(undefined, { replace: false });
            }}
          >
            <SheetContent
              side="right"
              className="w-full max-w-none gap-0 border-l border-border p-0 sm:max-w-3xl xl:max-w-4xl"
            >
              <OverlayDirtyBaseline version={leadFormsBaselineVersion} />
              {detailPaneNode}
            </SheetContent>
          </Sheet>
        )}
      </div>

      <Sheet open={createOpen} onOpenChange={setCreateOpen}>
        <SheetContent side="right" className="w-full gap-0 border-l border-border p-0 sm:max-w-2xl">
          <form onSubmit={handleCreate} className="flex h-full flex-col">
            <AdminSheetScaffold
              title={t.leads_new}
              description={t.lead_create_description}
              footer={(
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.common_save}
                  submittingLabel={t.patients_creating}
                  submitting={createBusy}
                  onCancel={() => setCreateOpen(false)}
                />
              )}
            >
              <div className="space-y-4 rounded-xl">
                {createError ? <ShellBanner tone="error"><p>{createError}</p>{existingParentPatientId ? <Button type="button" variant="outline" size="sm" className="mt-2" onClick={() => { setCreateOpen(false); staffGo(`/patients/${encodeURIComponent(existingParentPatientId)}`); }}>{tx("Открыть пациента", "Patientenakte öffnen")}</Button> : null}</ShellBanner> : null}

                <section className={cardClass("p-4")}>
                  <SectionTitle>{t.lead_section_identity}</SectionTitle>
                  <div className="mt-5 grid gap-4 md:grid-cols-2">
                    <LeadField label={`${t.patients_first_name} *`} htmlFor="lead-create-first-name">
                      <Input
                        id="lead-create-first-name"
                        autoComplete="off"
                        className={shellInputClassName}
                        value={createForm.firstName}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, firstName: event.target.value }))
                        }
                        required
                      />
                    </LeadField>
                    <LeadField label={`${t.patients_last_name} *`} htmlFor="lead-create-last-name">
                      <Input
                        id="lead-create-last-name"
                        autoComplete="off"
                        className={shellInputClassName}
                        value={createForm.lastName}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, lastName: event.target.value }))
                        }
                        required
                      />
                    </LeadField>
                  </div>
                </section>

                <section className={cardClass("p-4")}>
                  <SectionTitle>{t.lead_section_contact_origin}</SectionTitle>
                  <div className="mt-5 grid gap-4 md:grid-cols-2">
                    <LeadField label={t.field_phone} htmlFor="lead-create-phone">
                      <Input
                        id="lead-create-phone"
                        className={shellInputClassName}
                        value={createForm.phone}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, phone: event.target.value }))
                        }
                      />
                    </LeadField>
                    <LeadField label={`${t.patients_email} *`} htmlFor="lead-create-email">
                      <Input
                        id="lead-create-email"
                        type="email"
                        required
                        autoComplete="email"
                        className={shellInputClassName}
                        value={createForm.email}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, email: event.target.value }))
                        }
                      />
                      <EmailDomainWarning email={createForm.email} lang={lang} />
                    </LeadField>
                    <LeadField label={t.leads_source} htmlFor="lead-create-source">
                      {/* Only the sources the server knows (422 for any other). */}
                      <NativeComboboxSelect
                        id="lead-create-source"
                        className={shellInputClassName}
                        value={createForm.source}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, source: event.target.value }))
                        }
                      >
                        <option value="">{tx("Не указан", "Nicht angegeben")}</option>
                        {LEAD_SOURCE_SELECT_OPTIONS.map((value) => (
                          <option key={value} value={value}>
                            {leadSourceLabel(value, t)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </LeadField>
                    <LeadField label={t.providers_country} htmlFor="lead-create-country">
                      <Input
                        id="lead-create-country"
                        className={shellInputClassName}
                        value={createForm.country}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, country: event.target.value }))
                        }
                      />
                    </LeadField>
                  </div>
                </section>

                {/* Staff's own remark (`leads.services_internal_note`): the client never reads it.
                    It used to land in the client's «Индивидуальные пожелания» (QA 2026-11-10, C-F1). */}
                <section className={cardClass("p-4")}>
                  <ServicesInternalNoteField
                    id="lead-create-internal-note"
                    value={createForm.notes}
                    onChange={(value) => setCreateForm((current) => ({ ...current, notes: value }))}
                    tx={tx}
                    labelClassName={tokens.text.label}
                    textareaClassName={cn(textareaClassName, "min-h-[104px]")}
                  />
                </section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      {wizardLeadId !== null || newLeadWizardOpen ? (
        <Suspense
          fallback={(
            <div className="fixed inset-0 z-50 flex items-center justify-center bg-[color-mix(in_srgb,var(--overlay,#000)_35%,transparent)] pt-[max(0.5rem,var(--safe-area-top))] pr-[max(0.5rem,var(--safe-area-right))] pb-[max(0.5rem,var(--safe-area-bottom))] pl-[max(0.5rem,var(--safe-area-left))]">
              <div className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-full items-center justify-center rounded-lg border border-border bg-background shadow-xl sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[min(calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)),84rem)]">
                <div
                  role="status"
                  aria-label={lang === "de" ? "Lead-Aufnahme" : "Оформление обращения"}
                  className="flex items-center gap-2 text-sm text-muted-foreground"
                >
                  <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                  {lang === "de" ? "Lead wird geladen…" : "Загрузка обращения…"}
                </div>
              </div>
            </div>
          )}
        >
          <LeadWizard
            key={`lead-wizard-${newLeadWizardSession}`}
            entryPoint="lead"
            leadId={wizardLeadId}
            open
            createMode={newLeadWizardOpen}
            sourcePerson={newLeadWizardOpen ? newLeadSourcePerson : null}
            onNewRequestForPerson={permissions.canCreate
              ? (source) => staffGo(newRequestForPersonHref(source))
              : undefined}
            onContactsSaved={reload}
            onCreated={(leadId) => {
              setNewLeadWizardOpen(false);
              setWizardLeadId(leadId);
              syncLeadQuery(leadId, { replace: true, view: "wizard" });
            }}
            onOpenChange={(open) => {
              if (open) return;
              setNewLeadWizardOpen(false);
              setWizardLeadId(null);
              syncLeadQuery(undefined, { replace: false });
              reload();
            }}
            onArchived={() => {
              setNewLeadWizardOpen(false);
              setWizardLeadId(null);
              syncLeadQuery(undefined, { replace: false });
              setSuccessMessage(lang === "de" ? "Lead archiviert." : "Лид архивирован.");
              reload();
            }}
            onShowDetails={(leadId) => openLeadDetail(leadId)}
            onConverted={(patientId) => {
              if (wizardLeadId) {
                dispatchListState((current) => ({
                  leads: current.leads.filter((lead) => lead.id !== wizardLeadId),
                }));
                clearApiCache(`/leads/${wizardLeadId}`);
              }
              clearApiCache("/leads");
              clearApiCache("/patients");
              setNewLeadWizardOpen(false);
              setWizardLeadId(null);
              staffGo(`/patients/${patientId}`);
            }}
            onOrderCreated={(orderId) => {
              setNewLeadWizardOpen(false);
              setWizardLeadId(null);
              staffGo(`/orders/${orderId}`);
            }}
          />
        </Suspense>
      ) : null}

      <PortalCredentialsDialog
        credentials={issuedPortalAccess}
        created
        lang={lang}
        onClose={() => setIssuedPortalAccess(null)}
      />
      <Dialog
        open={pendingConvertLead !== null}
        onOpenChange={(open) => {
          if (!open) setPendingConvertLead(null);
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{t.lead_convert_dialog_title}</DialogTitle>
            <DialogDescription>
              {pendingConvertLead ? (
                <>
                  {t.lead_convert_dialog_start}{" "}
                  <span className="font-medium text-foreground">
                    {pendingConvertLead.first_name} {pendingConvertLead.last_name}
                  </span>{" "}
                  {t.lead_convert_dialog_end}{" "}
                  <span className="font-mono text-xs">{statusLabel("converted", t)}</span>.
                </>
              ) : null}
            </DialogDescription>
          </DialogHeader>
          {convertError ? (
            <div data-testid="lead-convert-dialog-error">
              <Banner tone="error">{convertError}</Banner>
            </div>
          ) : null}
          <DialogFooter>
            <DialogClose
              render={
                <Button type="button" variant="outline" disabled={Boolean(actionBusy)}>
                  {t.common_cancel}
                </Button>
              }
            />
            <Button
              type="button"
              disabled={Boolean(actionBusy) || pendingConvertLead === null}
              onClick={() => {
                if (pendingConvertLead) {
                  void confirmConvertLead(pendingConvertLead.id);
                }
              }}
            >
              {pendingConvertLead && actionBusy === `convert:${pendingConvertLead.id}` ? (
                <LoaderCircle className="mr-2 size-4 animate-spin" />
              ) : null}
              {t.lead_create_patient}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

export function LeadsPage(...args: Parameters<typeof useLeadsPageContent>) {
  const { user } = useAuth();
  const content = useLeadsPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "leads.edit")}>{content}</ReadOnlyScope>;
}

function LeadField({
  label,
  htmlFor,
  error,
  children,
}: {
  label: ReactNode;
  htmlFor?: string;
  /** Shown under the control (id `${htmlFor}-error`, for its aria-describedby). */
  error?: string | null;
  children: ReactNode;
}) {
  return (
    <div className="space-y-1.5">
      <label htmlFor={htmlFor} className={tokens.text.label}>
        {label}
      </label>
      {children}
      {error ? (
        <p id={htmlFor ? `${htmlFor}-error` : undefined} role="alert" className="text-xs font-medium text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  );
}

function SectionTitle({ children }: { children: ReactNode }) {
  return (
    <h3 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
      <span aria-hidden className="size-1.5 rounded-full bg-[var(--dot,var(--brand))]" />
      <span>{children}</span>
    </h3>
  );
}

function DetailCard({ label, value }: { label: ReactNode; value: ReactNode }) {
  // The label wraps before the value does: a long caption beside a short
  // value broke the value inside a word («Не указан|о», QA 2026-10-22).
  return (
    <div className="flex min-w-0 items-center gap-3 rounded-lg py-2">
      <span className="min-w-0 break-words text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 self-center bg-border/70" />
      <span className="max-w-[48%] shrink-0 break-words text-right text-sm font-semibold leading-snug text-foreground">
        {value}
      </span>
    </div>
  );
}

function WorkflowActionCard({
  icon,
  title,
  status,
  tone,
  action,
}: {
  icon: ReactNode;
  title: string;
  status: string;
  tone: "success" | "warning" | "info" | "muted";
  action: ReactNode;
}) {
  const toneClass = {
    success: "border-emerald-200 bg-emerald-50 text-emerald-700",
    warning: "border-amber-200 bg-amber-50 text-amber-700",
    info: "border-sky-200 bg-sky-50 text-sky-700",
    muted: "border-slate-200 bg-slate-50 text-slate-600",
  }[tone];

  return (
    <div className="rounded-xl border border-border bg-muted px-4 py-2.5">
      <div className="flex items-start gap-3">
        <div className="mt-0.5 flex size-6 shrink-0 items-center justify-center text-muted-foreground">
          {icon}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <p className="text-sm font-medium text-foreground">{title}</p>
            </div>
            <Badge variant="outline" className={cn("rounded-full", toneClass)}>
              {status}
            </Badge>
          </div>
          <div className="mt-3 flex justify-end">{action}</div>
        </div>
      </div>
    </div>
  );
}
