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
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import { LoaderCircle, Plus } from "lucide-react";

import { ReadOnlyScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import {
  Banner as ShellBanner,
  PageHeader,
  SuccessBanner,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import type { CreateLeadBody, LeadDetail } from "@/lib/api/types";
import { useAuth } from "@/lib/auth";
import { formatUiText, useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useSecurePersistedState } from "@/lib/secure-persist";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { useLeadSanctionsFlags } from "@/pages/sanctions/components";
import { fetchLeads, type CreateLeadResponse } from "./data/leads-api";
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
  buildLeadAccessSearchParams,
  buildLeadsPath,
  filterLeadsByContact,
  filterLeadsByPeriod,
  leadErrorMessage,
  leadListPeriodFromSearchParams,
  leadListShowsConverted,
  leadPermissions,
  prioritizeLeadById,
  resolveInitialLeadFilters,
  type PersistedLeadFilters,
} from "./model/leads-model";
import {
  LEAD_REALTIME_EVENTS,
  PERSISTED_LEAD_FILTERS_DEFAULTS,
  createInitialLeadsListState,
  hasActiveLeadQuickFilter,
  isValidPersistedLeadFilters,
  leadsListReducer,
  resolveLeadsStateAction,
  shouldOpenWizardFromRow,
} from "./model/leads-page-helpers";
import type { LeadFilters, LeadListItem } from "./model/types";
import { PortalCredentialsDialog, type PortalCredentials } from "./ui/lead-portal-access";
import { LeadsTableSection } from "./ui/sections/leads-table-section";

let leadWizardModulePromise: Promise<typeof import("./ui/lead-wizard")> | null = null;

function loadLeadWizardModule() {
  if (!leadWizardModulePromise) {
    leadWizardModulePromise = import("./ui/lead-wizard");
  }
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
  const failedLoadMessage = t.common_failed_load;

  const [searchParams, setSearchParams] = useSearchParams();
  const permissions = useMemo(() => leadPermissions(user), [user]);
  const isConciergeReadOnly = permissions.canViewPage && !permissions.canEdit;
  const canViewPatients = hasCapability(user, "patients.view");
  const canOpenTaskManager = canStaffPath("/task-manager");
  const canIssuePortalPassword = canIssueLeadPortalPassword(user?.role);
  const canExpandLeadRows = permissions.canOpen;

  const listStaleWhileWizardRef = useRef(false);
  const [newLeadWizardOpen, setNewLeadWizardOpen] = useState(false);
  const [newLeadWizardSession, setNewLeadWizardSession] = useState(0);
  const [newLeadSourcePerson, setNewLeadSourcePerson] = useState<LeadSourcePerson | null>(null);
  const [pendingWizardLeadId, setPendingWizardLeadId] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [successMessage, setSuccessMessage] = useState("");
  const [pendingConvertLead, setPendingConvertLead] = useState<LeadListItem | null>(null);
  const [issuedPortalAccess, setIssuedPortalAccess] = useState<PortalCredentials | null>(null);

  useEffect(() => {
    if (!permissions.canConvert) return;
    preloadLeadWizard();
  }, [permissions.canConvert]);

  const [persistedLeadFilters, setPersistedLeadFilters] =
    useSecurePersistedState<PersistedLeadFilters>(
      "leads.filters",
      PERSISTED_LEAD_FILTERS_DEFAULTS,
      {
        schemaVersion: 2,
        keepOnSignOut: true,
        validate: isValidPersistedLeadFilters,
      },
    );

  const accessParam = searchParams.get("access");
  const sourcePersonFromParams = useMemo(
    () => leadSourcePersonFromSearchParams(searchParams),
    [searchParams],
  );
  const sourcePersonParamKey = sourcePersonFromParams
    ? JSON.stringify(sourcePersonFromParams)
    : null;

  const [accessTargetLeadId, setAccessTargetLeadId] = useState<string | null>(() => accessParam);
  const [filters, setFiltersState] = useState<LeadFilters>(() =>
    accessParam
      ? { ...DEFAULT_FILTERS, includeArchived: "true" }
      : resolveInitialLeadFilters(searchParams, persistedLeadFilters),
  );
  const [expandedLeadIds, setExpandedLeadIds] = useState<ReadonlySet<string>>(() =>
    accessParam ? new Set([accessParam]) : new Set(),
  );
  const [handledAccessParam, setHandledAccessParam] = useState<string | null>(() => accessParam);
  const [handledSourcePersonKey, setHandledSourcePersonKey] = useState<string | null>(null);

  if (accessParam && accessParam !== handledAccessParam) {
    setHandledAccessParam(accessParam);
    setFiltersState({ ...DEFAULT_FILTERS, includeArchived: "true" });
    setAccessTargetLeadId(accessParam);
    setExpandedLeadIds((current) => {
      if (current.has(accessParam)) return current;
      const next = new Set(current);
      next.add(accessParam);
      return next;
    });
  } else if (!accessParam && handledAccessParam !== null) {
    setHandledAccessParam(null);
  }

  if (sourcePersonFromParams && sourcePersonParamKey !== handledSourcePersonKey) {
    setHandledSourcePersonKey(sourcePersonParamKey);
    if (permissions.canCreate && permissions.canConvert) {
      setPendingWizardLeadId(null);
      setNewLeadSourcePerson(sourcePersonFromParams);
      setNewLeadWizardSession((session) => session + 1);
      setNewLeadWizardOpen(true);
    }
  } else if (!sourcePersonFromParams && handledSourcePersonKey !== null) {
    setHandledSourcePersonKey(null);
  }

  useEffect(() => {
    if (accessParam) {
      setSearchParams(buildLeadAccessSearchParams(searchParams), { replace: true });
      return;
    }
    if (sourcePersonFromParams) {
      const nextParams = withoutLeadSourcePersonParams(searchParams);
      if (permissions.canCreate && permissions.canConvert) {
        preloadLeadWizard();
        nextParams.delete("lead");
        nextParams.delete("view");
      }
      setSearchParams(nextParams, { replace: true });
      return;
    }
    if (!permissions.canOpen && (searchParams.has("lead") || searchParams.has("view"))) {
      const params = new URLSearchParams(searchParams);
      params.delete("lead");
      params.delete("view");
      setSearchParams(params, { replace: true });
    }
  }, [
    accessParam,
    permissions.canConvert,
    permissions.canCreate,
    permissions.canOpen,
    searchParams,
    setSearchParams,
    sourcePersonFromParams,
  ]);

  const leadParam = permissions.canOpen ? (searchParams.get("lead") ?? "") : "";
  const isWizardView =
    Boolean(leadParam) && searchParams.get("view") === "wizard" && permissions.canConvert;
  const urlWizardLeadId = isWizardView ? leadParam : null;
  if (pendingWizardLeadId && urlWizardLeadId === pendingWizardLeadId) {
    setPendingWizardLeadId(null);
  }
  const wizardLeadId = urlWizardLeadId ?? pendingWizardLeadId;
  const selectedLeadId = leadParam && !isWizardView ? leadParam : "";
  const detailOpen = Boolean(selectedLeadId);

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

  const effectiveFilters = useMemo(
    () => ({ ...filters, search: deferredSearch }),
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
  const leadPaginationResetKey = useMemo(
    () => JSON.stringify(effectiveFilters),
    [effectiveFilters],
  );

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

  const sanctionsFlags = useLeadSanctionsFlags(permissions.canViewPage, version);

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

  const syncLeadQuery = useCallback(
    (
      leadId?: string,
      options: { replace?: boolean; view?: "details" | "wizard" } = {},
    ) => {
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
    },
    [searchParams, setSearchParams],
  );

  const openLeadDetail = useCallback(
    (leadId: string) => {
      setPendingWizardLeadId(null);
      setNewLeadWizardOpen(false);
      syncLeadQuery(leadId, { replace: false });
    },
    [syncLeadQuery],
  );

  const openLeadWizard = useCallback(
    (leadId: string) => {
      preloadLeadWizard();
      setPendingWizardLeadId(null);
      setNewLeadWizardOpen(false);
      syncLeadQuery(leadId, { replace: false, view: "wizard" });
    },
    [syncLeadQuery],
  );

  const openLeadFromRow = useCallback(
    (lead: LeadListItem) => {
      if (!permissions.canOpen) return;
      if (shouldOpenWizardFromRow(lead, permissions.canConvert)) {
        openLeadWizard(lead.id);
        return;
      }
      openLeadDetail(lead.id);
    },
    [openLeadDetail, openLeadWizard, permissions.canConvert, permissions.canOpen],
  );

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

  const handleLeadCreated = useCallback(
    (created: CreateLeadResponse, payload: CreateLeadBody) => {
      setCreateOpen(false);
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
    },
    [lang, openLeadWizard, permissions.canConvert, reload, tx],
  );

  const handlePromotedToConsole = useCallback(
    (leadId: string) => {
      setError("");
      setSuccessMessage(t.lead_promote_to_console_success);
      reload();
      if (permissions.canConvert) {
        openLeadWizard(leadId);
      }
    },
    [openLeadWizard, permissions.canConvert, reload, setError, t.lead_promote_to_console_success],
  );

  const handleLeadConverted = useCallback(
    (result: { patient_id: string; patient_pid: string }) => {
      setPendingConvertLead(null);
      setError("");
      setSuccessMessage(
        formatUiText(t.lead_convert_success_opening, {
          patientPid: result.patient_pid,
        }),
      );
      reload();
      window.setTimeout(() => {
        staffGo(`/patients/${result.patient_id}`);
      }, 400);
    },
    [reload, setError, staffGo, t.lead_convert_success_opening],
  );

  const handleDetailOpenChange = useCallback(
    (nextOpen: boolean) => {
      if (!nextOpen) syncLeadQuery(undefined, { replace: false });
    },
    [syncLeadQuery],
  );

  const handleOpenPatient = useCallback(
    (patientId: string) => {
      staffGo(`/patients/${patientId}`);
    },
    [staffGo],
  );

  const handleRequestConvert = useCallback((lead: LeadDetail) => {
    setPendingConvertLead(lead);
  }, []);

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

  return (
    <>
      <div className="space-y-6">
        <PageHeader
          title={t.leads_title}
          description={t.leads_subtitle}
          actions={
            permissions.canCreate ? (
              <Button
                type="button"
                className="h-9 rounded-lg px-3.5"
                onClick={() => {
                  if (permissions.canConvert) {
                    preloadLeadWizard();
                    setNewLeadSourcePerson(null);
                    setNewLeadWizardSession((session) => session + 1);
                    setNewLeadWizardOpen(true);
                    syncLeadQuery(undefined, { replace: false });
                  } else {
                    setCreateOpen(true);
                  }
                }}
              >
                <Plus className="size-4" />
                {t.leads_new}
              </Button>
            ) : null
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
              leadId={selectedLeadId}
              refreshVersion={version}
              isConciergeReadOnly={isConciergeReadOnly}
              permissions={permissions}
              canViewPatients={canViewPatients}
              canOpenTaskManager={canOpenTaskManager}
              userRole={user?.role}
              lang={lang}
              locale={locale}
              t={t}
              tx={tx}
              localizeLeadError={localizeLeadError}
              onOpenChange={handleDetailOpenChange}
              onOpenPatient={handleOpenPatient}
              onOpenWizard={openLeadWizard}
              onPromotedToConsole={handlePromotedToConsole}
              onRequestConvert={handleRequestConvert}
              onReload={reload}
              onPageError={setError}
            />
          </Suspense>
        ) : null}
      </div>

      {createOpen ? (
        <Suspense fallback={null}>
          <LazyCreateLeadSheet
            open={createOpen}
            canCreate={permissions.canCreate}
            lang={lang}
            t={t}
            tx={tx}
            localizeLeadError={localizeLeadError}
            onOpenChange={setCreateOpen}
            onCreated={handleLeadCreated}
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
            leadId={newLeadWizardOpen ? null : wizardLeadId}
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
              setPendingWizardLeadId(leadId);
              setNewLeadWizardOpen(false);
              syncLeadQuery(leadId, { replace: true, view: "wizard" });
            }}
            onOpenChange={(open) => {
              if (open) return;
              setPendingWizardLeadId(null);
              setNewLeadWizardOpen(false);
              syncLeadQuery(undefined, { replace: false });
              reload();
            }}
            onArchived={() => {
              setPendingWizardLeadId(null);
              setNewLeadWizardOpen(false);
              syncLeadQuery(undefined, { replace: false });
              setSuccessMessage(lang === "de" ? "Lead archiviert." : "Лид архивирован.");
              reload();
            }}
            onShowDetails={openLeadDetail}
            onConverted={(patientId) => {
              if (wizardLeadId) {
                dispatchListState((current) => ({
                  leads: current.leads.filter((lead) => lead.id !== wizardLeadId),
                }));
                clearApiCache(`/leads/${wizardLeadId}`);
              }
              clearApiCache("/leads");
              clearApiCache("/patients");
              setPendingWizardLeadId(null);
              setNewLeadWizardOpen(false);
              staffGo(`/patients/${patientId}`);
            }}
            onOrderCreated={(orderId) => {
              setPendingWizardLeadId(null);
              setNewLeadWizardOpen(false);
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
            t={t}
            localizeLeadError={localizeLeadError}
            onClose={() => setPendingConvertLead(null)}
            onConverted={handleLeadConverted}
            onConvertError={setError}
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
