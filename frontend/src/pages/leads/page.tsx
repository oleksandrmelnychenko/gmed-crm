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
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import { LoaderCircle, Plus } from "lucide-react";

import { knownNoMailEmailError } from "@/components/email-domain-warning";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import {
  Banner as ShellBanner,
  PageHeader,
  SuccessBanner,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { formatUiText, useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useSecurePersistedState } from "@/lib/secure-persist";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { useLeadSanctionsFlags } from "@/pages/sanctions/components";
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
import {
  leadFailureReasonDraft,
  leadFailureReasonError,
  leadFailureReasonValue,
} from "./model/lead-failure-reasons";
import {
  GATE_SERVER_FIELDS,
  formAfterBackgroundReload,
  leadGateFormErrors,
  type LeadGateErrors,
} from "./model/lead-gate-form";
import { canIssueLeadPortalPassword } from "./model/lead-portal-access";
import {
  leadSourcePersonFromSearchParams,
  newRequestForPersonHref,
  withoutLeadSourcePersonParams,
  type LeadSourcePerson,
} from "./model/lead-source-person";
import { leadPurgedTitle, purgedLeadIds } from "./model/lead-time-events";
import {
  DEFAULT_FILTERS,
  blankLeadForm,
  buildLeadAccessSearchParams,
  buildLeadsPath,
  filterLeadsByContact,
  filterLeadsByPeriod,
  leadErrorMessage,
  leadListPeriodFromSearchParams,
  leadListShowsConverted,
  leadPermissions,
  leadServerFieldError,
  leadToGateForm,
  leadTypeFromLead,
  nonempty,
  prioritizeLeadById,
  resolveInitialLeadFilters,
  useLeadLabels,
  type PersistedLeadFilters,
} from "./model/leads-model";
import {
  GATE_FIELD_IDS,
  LEAD_REALTIME_EVENTS,
  PERSISTED_LEAD_FILTERS_DEFAULTS,
  blankFailedLeadForm,
  buildCreateLeadPayload,
  buildLeadGateUpdatePayload,
  computeLeadDetailDerivedState,
  createInitialLeadsDetailState,
  createInitialLeadsListState,
  createInitialLeadsUiState,
  createLeadsUiFieldPatch,
  hasActiveLeadQuickFilter,
  isValidPersistedLeadFilters,
  leadsDetailReducer,
  leadsListReducer,
  leadsUiReducer,
  resolveLeadsStateAction,
  shouldOpenWizardFromRow,
  toLeadFailureReasonDraft,
  type FailedLeadForm,
  type LeadAttachmentItem,
  type LeadPaneTab,
  type LeadsUiState,
  type LoadedFailedLeadFields,
} from "./model/leads-page-helpers";
import { existingParentPatientFromError } from "./model/parent-profile-reuse";
import type { LeadFilters, LeadForm, LeadGateForm, LeadListItem } from "./model/types";
import { PortalCredentialsDialog, type PortalCredentials } from "./ui/lead-portal-access";
import { LeadsTableSection } from "./ui/sections/leads-table-section";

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

const LazyLeadDetailSheet = lazy(async () => {
  const mod = await import("./ui/sheets/lead-detail-sheet");
  return { default: mod.LeadDetailSheet };
});

const LazyCreateLeadSheet = lazy(async () => {
  const mod = await import("./ui/sheets/create-lead-sheet");
  return { default: mod.CreateLeadSheet };
});

const LazyConvertLeadDialog = lazy(async () => {
  const mod = await import("./ui/sheets/convert-lead-dialog");
  return { default: mod.ConvertLeadDialog };
});

function useLeadsPageContent() {
  const { computeLeadConversionGate } = useLeadLabels();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const tx = useCallback((ru: string, de: string) => (lang === "de" ? de : ru), [lang]);
  const localizeLeadError = useCallback(
    (error: unknown, fallback = "") =>
      leadErrorMessage(error, (ru, de) => (lang === "de" ? de : ru), fallback),
    [lang],
  );
  const { staffGo, canStaffPath } = useStaffNavigate();

  const [existingParentPatientId, setExistingParentPatientId] = useState<string | null>(null);
  const [wizardLeadId, setWizardLeadId] = useState<string | null>(null);
  const listStaleWhileWizardRef = useRef(false);
  const [gateErrors, setGateErrors] = useState<LeadGateErrors>({});
  const [gateBirthDateEntryError, setGateBirthDateEntryError] = useState<string | null>(null);
  const [gateSaveError, setGateSaveError] = useState("");
  const loadedLeadFormsRef = useRef<{
    leadId: string;
    gate: LeadGateForm;
    failed: LoadedFailedLeadFields;
  } | null>(null);
  const takeStoredLeadFormsRef = useRef(false);
  const [leadFormsBaselineVersion, bumpLeadFormsBaseline] = useReducer(
    (version: number) => version + 1,
    0,
  );
  const [newLeadWizardOpen, setNewLeadWizardOpen] = useState(false);
  const [newLeadWizardSession, setNewLeadWizardSession] = useState(0);
  const [newLeadSourcePerson, setNewLeadSourcePerson] = useState<LeadSourcePerson | null>(null);

  const failedLoadMessage = t.common_failed_load;
  const [searchParams, setSearchParams] = useSearchParams();
  const permissions = useMemo(() => leadPermissions(user), [user]);
  const isConciergeReadOnly = permissions.canViewPage && !permissions.canEdit;

  useEffect(() => {
    if (!permissions.canConvert) return;
    preloadLeadWizard();
  }, [permissions.canConvert]);

  const [persistedLeadFilters, setPersistedLeadFilters] = useSecurePersistedState<PersistedLeadFilters>(
    "leads.filters",
    PERSISTED_LEAD_FILTERS_DEFAULTS,
    {
      schemaVersion: 2,
      keepOnSignOut: true,
      validate: isValidPersistedLeadFilters,
    },
  );
  const [accessTargetLeadId, setAccessTargetLeadId] = useState<string | null>(() =>
    searchParams.get("access"),
  );
  const [filters, setFiltersState] = useState<LeadFilters>(() =>
    resolveInitialLeadFilters(searchParams, persistedLeadFilters),
  );
  const setFilters: typeof setFiltersState = useCallback(
    (value: LeadFilters | ((prev: LeadFilters) => LeadFilters)) => {
      setAccessTargetLeadId(null);
      setFiltersState((prev) => {
        const next = resolveLeadsStateAction(prev, value);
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
    createInitialLeadsListState,
  );
  const { version, leads, loading, error } = listState;
  const setVersion = useCallback((nextValue: SetStateAction<number>) => {
    dispatchListState((current) => ({
      version: resolveLeadsStateAction(current.version, nextValue),
    }));
  }, []);
  const setError = useCallback((nextValue: SetStateAction<string>) => {
    dispatchListState((current) => ({
      error: resolveLeadsStateAction(current.error, nextValue),
    }));
  }, []);

  useEffect(() => {
    if (wizardLeadId || !listStaleWhileWizardRef.current) return;
    listStaleWhileWizardRef.current = false;
    clearApiCache("/leads");
    setVersion((current) => current + 1);
  }, [setVersion, wizardLeadId]);

  const [uiState, dispatchUiState] = useReducer(
    leadsUiReducer,
    undefined,
    createInitialLeadsUiState,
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

  const setLeadUiField = useCallback(
    <K extends keyof LeadsUiState>(field: K, value: SetStateAction<LeadsUiState[K]>) =>
      dispatchUiState(createLeadsUiFieldPatch(field, value)),
    [],
  );
  const setSuccessMessage = (value: SetStateAction<string>) =>
    setLeadUiField("successMessage", value);
  const [convertError, setConvertError] = useState("");
  const convertInFlightRef = useRef(false);
  const setPendingConvertLead = (value: SetStateAction<LeadListItem | null>) => {
    setConvertError("");
    setLeadUiField("pendingConvertLead", value);
  };
  const setCreateOpen = (value: SetStateAction<boolean>) => setLeadUiField("createOpen", value);
  const setCreateBusy = (value: SetStateAction<boolean>) => setLeadUiField("createBusy", value);
  const setCreateError = (value: SetStateAction<string>) => setLeadUiField("createError", value);
  const setCreateForm = (value: SetStateAction<LeadForm>) => setLeadUiField("createForm", value);

  const [detailState, dispatchDetailState] = useReducer(
    leadsDetailReducer,
    undefined,
    createInitialLeadsDetailState,
  );
  const { detailOpen, selectedLeadId, detail, detailLoading, detailError } = detailState;
  const setDetailOpen = (nextValue: SetStateAction<boolean>) => {
    dispatchDetailState((current) => ({
      detailOpen: resolveLeadsStateAction(current.detailOpen, nextValue),
    }));
  };
  const setSelectedLeadId = (nextValue: SetStateAction<string>) => {
    dispatchDetailState((current) => ({
      selectedLeadId: resolveLeadsStateAction(current.selectedLeadId, nextValue),
    }));
  };
  const setDetailError = (nextValue: SetStateAction<string>) => {
    dispatchDetailState((current) => ({
      detailError: resolveLeadsStateAction(current.detailError, nextValue),
    }));
  };
  const setPaneTab = (value: SetStateAction<LeadPaneTab>) => setLeadUiField("paneTab", value);
  const setGateForm = (value: SetStateAction<LeadGateForm | null>) =>
    setLeadUiField("gateForm", value);
  const setGateBusy = (value: SetStateAction<boolean>) => setLeadUiField("gateBusy", value);
  const setFailedLeadForm = (value: SetStateAction<FailedLeadForm>) =>
    setLeadUiField("failedLeadForm", value);
  const setFailedLeadBusy = (value: SetStateAction<boolean>) =>
    setLeadUiField("failedLeadBusy", value);
  const setActionBusy = (value: SetStateAction<string | null>) =>
    setLeadUiField("actionBusy", value);

  const effectiveFilters = useMemo(
    () => ({ ...filters, search: deferredSearch || filters.search }),
    [deferredSearch, filters],
  );
  const leadsPath = useMemo(() => buildLeadsPath(effectiveFilters), [effectiveFilters]);
  const listPeriod = useMemo(() => leadListPeriodFromSearchParams(searchParams), [searchParams]);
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

  const [issuedPortalAccess, setIssuedPortalAccess] = useState<PortalCredentials | null>(null);
  const [failedReasonError, setFailedReasonError] = useState("");
  const [failedDeleteConfirmOpen, setFailedDeleteConfirmOpen] = useState(false);
  const [expandedLeadIds, setExpandedLeadIds] = useState<ReadonlySet<string>>(() => new Set());
  const toggleLeadExpanded = useCallback((leadId: string) => {
    setExpandedLeadIds((current) => {
      const next = new Set(current);
      if (next.has(leadId)) {
        next.delete(leadId);
      } else {
        next.add(leadId);
      }
      return next;
    });
    setAccessTargetLeadId((target) => (target === leadId ? null : target));
  }, []);

  const accessParam = searchParams.get("access");
  useEffect(() => {
    if (!accessParam) return;
    setFiltersState({ ...DEFAULT_FILTERS, includeArchived: "true" });
    setAccessTargetLeadId(accessParam);
    setExpandedLeadIds((current) => new Set(current).add(accessParam));
    setSearchParams(buildLeadAccessSearchParams(searchParams), { replace: true });
  }, [accessParam, searchParams, setSearchParams]);

  const canIssuePortalPassword = canIssueLeadPortalPassword(user?.role);
  const sanctionsFlags = useLeadSanctionsFlags(permissions.canViewPage, version);
  const canExpandLeadRows = permissions.canOpen;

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
    const leadView =
      searchParams.get("view") === "wizard" && permissions.canConvert ? "wizard" : "details";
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
    const storedReason = leadFailureReasonDraft(detail.failed_outcome?.reason);
    const storedGate = leadToGateForm(detail);
    const storedFailed: LoadedFailedLeadFields = {
      reason: storedReason.choice,
      reasonText: storedReason.text,
      note: detail.failed_outcome?.note ?? "",
    };
    const loaded = loadedLeadFormsRef.current;
    const refreshed =
      loaded && loaded.leadId === detail.id && !takeStoredLeadFormsRef.current ? loaded : null;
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
      gateForm:
        refreshed && current.gateForm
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

  const reload = useCallback(() => {
    setVersion((current) => current + 1);
  }, [setVersion]);

  useDebouncedRealtimeSubscription(LEAD_REALTIME_EVENTS, (_event, events) => {
    if (!permissions.canViewPage) return;
    const convertedLeadIds = new Set(
      events
        .filter((event) => event.type === "lead.converted" && event.entity_type === "lead")
        .map((event) => event.entity_id),
    );
    if (convertedLeadIds.size > 0 && !leadListShowsConverted(filters)) {
      dispatchListState((current) => ({
        leads: current.leads.filter((lead) => !convertedLeadIds.has(lead.id)),
      }));
    }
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

    const payload = buildCreateLeadPayload(createForm);

    try {
      const created = await createLead(payload);
      setCreateOpen(false);
      setCreateForm(blankLeadForm());
      toast.success(
        tx(
          `Лид создан: ${payload.first_name} ${payload.last_name}`,
          `Lead angelegt: ${payload.first_name} ${payload.last_name}`,
        ),
      );
      const portalPassword = created.portal_account?.one_time_password;
      if (created.portal_account?.reused) {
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
      setPendingConvertLead(null);
      setSuccessMessage(
        formatUiText(t.lead_convert_success_opening, {
          patientPid: result.patient_pid,
        }),
      );
      reload();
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
      await updateLeadGate(selectedLeadId, buildLeadGateUpdatePayload(gateForm, detail));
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

  function handleResolveFailedLead(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!permissions.canEdit || !selectedLeadId) return;
    const reasonError = leadFailureReasonError(toLeadFailureReasonDraft(failedLeadForm), tx);
    setFailedReasonError(reasonError ?? "");
    if (reasonError) return;
    if (failedLeadForm.resolution === "delete") {
      setFailedDeleteConfirmOpen(true);
      return;
    }
    void submitFailedLeadResolution();
  }

  async function submitFailedLeadResolution() {
    if (!permissions.canEdit || !selectedLeadId) return;
    const reason = leadFailureReasonValue(toLeadFailureReasonDraft(failedLeadForm));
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

  async function handleDownloadAttachment(file: LeadAttachmentItem) {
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
      setDetailError(localizeLeadError(downloadErr, t.lead_download_attachment_failed));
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

  const anyQuickFilterActive = hasActiveLeadQuickFilter(filters, listPeriod);
  const detailConversionGate =
    detail && leadTypeFromLead(detail) === "console"
      ? computeLeadConversionGate(
          {
            qualification_status: detail.qualification_status,
            conversion_ready: detail.readiness.conversion_ready,
          },
          { canConvert: permissions.canConvert },
        )
      : null;
  const derivedDetailState = computeLeadDetailDerivedState({
    detail,
    permissions,
    conversionGate: detailConversionGate,
    t,
    now: new Date(),
  });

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

        <LeadsTableSection
          leads={filteredLeads}
          loading={loading}
          filters={filters}
          listPeriod={listPeriod}
          openRequestsOnly={openRequestsOnly}
          anyQuickFilterActive={anyQuickFilterActive}
          paginationResetKey={leadPaginationResetKey}
          permissions={permissions}
          canExpandLeadRows={canExpandLeadRows}
          canIssuePortalPassword={canIssuePortalPassword}
          expandedLeadIds={expandedLeadIds}
          sanctionsFlags={sanctionsFlags}
          activeRowId={permissions.canOpen ? wizardLeadId || selectedLeadId || null : null}
          refreshVersion={version}
          userRole={user?.role}
          lang={lang}
          locale={locale}
          t={t}
          tx={tx}
          onSetFilters={setFilters}
          onToggleLeadExpanded={toggleLeadExpanded}
          onReload={reload}
          onClearOpenRequestsFilter={clearOpenRequestsFilter}
          onClearListPeriod={clearListPeriod}
          onRowClick={permissions.canOpen ? openLeadFromRow : undefined}
        />

        {detailOpen ? (
          <Suspense fallback={null}>
            <LazyLeadDetailSheet
              open={detailOpen}
              isConciergeReadOnly={isConciergeReadOnly}
              leadFormsBaselineVersion={leadFormsBaselineVersion}
              detail={detail}
              detailLoading={detailLoading}
              detailError={detailError}
              paneTab={paneTab}
              derived={derivedDetailState}
              permissions={permissions}
              canViewPatients={hasCapability(user, "patients.view")}
              canOpenTaskManager={canStaffPath("/task-manager")}
              userRole={user?.role}
              actionBusy={actionBusy}
              gateForm={gateForm}
              gateBusy={gateBusy}
              gateErrors={gateErrors}
              gateBirthDateEntryError={gateBirthDateEntryError}
              gateSaveError={gateSaveError}
              failedLeadForm={failedLeadForm}
              failedLeadBusy={failedLeadBusy}
              failedReasonError={failedReasonError}
              failedDeleteConfirmOpen={failedDeleteConfirmOpen}
              lang={lang}
              locale={locale}
              t={t}
              tx={tx}
              onOpenChange={(open) => {
                setDetailOpen(open);
                if (!open) syncLeadQuery(undefined, { replace: false });
              }}
              onSetPaneTab={setPaneTab}
              onOpenPatient={(patientId) => staffGo(`/patients/${patientId}`)}
              onOpenWizard={openLeadWizard}
              onUpdateStatus={(leadId, status) => void updateStatus(leadId, status)}
              onPromoteToConsole={(leadId) => void promoteToConsole(leadId)}
              onRequestConvert={(lead: LeadDetail) => setPendingConvertLead(lead)}
              onReload={reload}
              onDownloadAttachment={(file) => void handleDownloadAttachment(file)}
              onSetGateForm={setGateForm}
              onSetGateErrors={setGateErrors}
              onSetGateBirthDateEntryError={setGateBirthDateEntryError}
              onSaveGateForm={(event) => void handleSaveGateForm(event)}
              onSetFailedLeadForm={setFailedLeadForm}
              onSetFailedReasonError={setFailedReasonError}
              onResolveFailedLead={handleResolveFailedLead}
              onSubmitFailedLeadResolution={() => void submitFailedLeadResolution()}
              onSetFailedDeleteConfirmOpen={setFailedDeleteConfirmOpen}
            />
          </Suspense>
        ) : null}
      </div>

      {createOpen ? (
        <Suspense fallback={null}>
          <LazyCreateLeadSheet
            open={createOpen}
            createBusy={createBusy}
            createError={createError}
            existingParentPatientId={existingParentPatientId}
            createForm={createForm}
            lang={lang}
            t={t}
            tx={tx}
            onOpenChange={setCreateOpen}
            onSetCreateForm={setCreateForm}
            onSubmit={(event) => void handleCreate(event)}
            onOpenExistingParentPatient={(patientId) => {
              setCreateOpen(false);
              staffGo(`/patients/${encodeURIComponent(patientId)}`);
            }}
          />
        </Suspense>
      ) : null}

      {wizardLeadId !== null || newLeadWizardOpen ? (
        <Suspense
          fallback={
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
          }
        >
          <LeadWizard
            key={`lead-wizard-${newLeadWizardSession}`}
            entryPoint="lead"
            leadId={wizardLeadId}
            open
            createMode={newLeadWizardOpen}
            sourcePerson={newLeadWizardOpen ? newLeadSourcePerson : null}
            onNewRequestForPerson={
              permissions.canCreate
                ? (source) => staffGo(newRequestForPersonHref(source))
                : undefined
            }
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

      {pendingConvertLead !== null ? (
        <Suspense fallback={null}>
          <LazyConvertLeadDialog
            pendingConvertLead={pendingConvertLead}
            convertError={convertError}
            actionBusy={actionBusy}
            t={t}
            onClose={() => setPendingConvertLead(null)}
            onConfirm={(leadId) => void confirmConvertLead(leadId)}
          />
        </Suspense>
      ) : null}
    </>
  );
}

export function LeadsPage(...args: Parameters<typeof useLeadsPageContent>) {
  const { user } = useAuth();
  const content = useLeadsPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "leads.edit")}>{content}</ReadOnlyScope>;
}
