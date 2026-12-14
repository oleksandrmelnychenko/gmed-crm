import {
  Suspense,
  lazy,
  startTransition,
  useDeferredValue,
  useEffect,
  useMemo,
  useState,
} from "react";
import { NotebookPen, RefreshCw, Search } from "lucide-react";
import { useSearchParams } from "react-router-dom";

import type { CaseRosterItem } from "@/components/cases-roster-section";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import {
  PageHeader,
  selectClass as selectClassName,
} from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useSecurePersistedState } from "@/lib/secure-persist";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import {
  daysInStatus,
  daysInStatusLabel,
} from "@/pages/leads/appearance/status-appearance";

import { statusBadgeClass } from "./appearance/status-appearance";
import { fetchCaseLookups, fetchCases } from "./data/case-api";
import {
  CASE_REALTIME_EVENTS,
  CASE_STATUSES,
  DEFAULT_CASE_FILTERS,
  bannerText,
  buildCasesPath,
  cardClass,
  casePermissions,
  caseStatusLabel,
  caseText,
  closeReasonLabel,
  formatCaseDateTime,
  patientLabel,
  type CaseFilters,
} from "./model/case-page-helpers";
import type { DoctorOption, PatientOption } from "./model/types";
import { Banner, EmptyPanel } from "./ui/case-page-primitives";

const LazyCaseCreateSheet = lazy(() => import("./ui/case-create-sheet"));
const LazyCaseSnippetLibrarySheet = lazy(
  () => import("./ui/case-snippet-library-sheet"),
);

type CaseListItem = CaseRosterItem & {
  closed_reason?: string | null;
  closed_at?: string | null;
  status_changed_at?: string | null;
};

type PersistedCaseFilters = Pick<CaseFilters, "status" | "patientId">;

type CaseListResult = {
  key: string;
  items: CaseListItem[];
  error: string;
};

const LANGUAGE_HELPERS = {
  closeReasonLabel,
  formatCaseDateTime,
  patientLabel,
};

export function CasesPage() {
  const {
    closeReasonLabel: formatCloseReasonLabel,
    formatCaseDateTime: formatDateTime,
    patientLabel: formatPatientLabel,
  } = useLanguageBound(LANGUAGE_HELPERS);
  const { t, lang } = useLang();
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const permissions = useMemo(() => casePermissions(user?.role), [user?.role]);

  const [persistedCaseFilters, setPersistedCaseFilters] =
    useSecurePersistedState<PersistedCaseFilters>(
      "cases.filters",
      {
        status: DEFAULT_CASE_FILTERS.status,
        patientId: DEFAULT_CASE_FILTERS.patientId,
      },
      {
        schemaVersion: 1,
        validate: (value): value is PersistedCaseFilters =>
          Boolean(value) &&
          typeof value === "object" &&
          typeof (value as Record<string, unknown>).status === "string" &&
          typeof (value as Record<string, unknown>).patientId === "string",
      },
    );

  const [filters, setFiltersState] = useState<CaseFilters>(() => ({
    ...DEFAULT_CASE_FILTERS,
    status: persistedCaseFilters.status,
    patientId: persistedCaseFilters.patientId,
  }));
  const [patients, setPatients] = useState<PatientOption[]>([]);
  const [doctors, setDoctors] = useState<DoctorOption[]>([]);
  const [listResult, setListResult] = useState<CaseListResult>({
    key: "",
    items: [],
    error: "",
  });
  const [listVersion, setListVersion] = useState(0);
  const [snippetDialogOpen, setSnippetDialogOpen] = useState(false);

  const routePatientParam = searchParams.get("patient");
  const routeCaseParam = searchParams.get("case") ?? "";
  const routeCreateParam = searchParams.get("create") ?? "";

  const effectivePatientId =
    routePatientParam !== null ? routePatientParam : filters.patientId;
  const deferredSearch = useDeferredValue(filters.search);
  const effectiveFilters = useMemo<CaseFilters>(
    () => ({
      search: deferredSearch,
      status: filters.status,
      patientId: effectivePatientId,
    }),
    [deferredSearch, effectivePatientId, filters.status],
  );
  const casesPath = useMemo(
    () => buildCasesPath(effectiveFilters),
    [effectiveFilters],
  );
  const listRequestKey = `${casesPath}\u0000${listVersion}`;
  const listBusy = permissions.canViewPage && listResult.key !== listRequestKey;
  const cases = listResult.items;
  const listError = listResult.key === listRequestKey ? listResult.error : "";

  const casesPagination = useDataTablePagination(
    cases,
    `${deferredSearch}\u0000${filters.status}\u0000${effectivePatientId}`,
  );

  const createSheetOpen = Boolean(routeCreateParam) && permissions.canCreate;
  const createInitialPatientId = routePatientParam ?? "";

  function applyFilters(next: CaseFilters) {
    setFiltersState(next);
    if (
      next.status !== persistedCaseFilters.status ||
      next.patientId !== persistedCaseFilters.patientId
    ) {
      setPersistedCaseFilters({
        status: next.status,
        patientId: next.patientId,
      });
    }
  }

  useDebouncedRealtimeSubscription(
    CASE_REALTIME_EVENTS,
    (_event, events) => {
      if (!permissions.canViewPage) return;
      clearApiCache("/cases");
      for (const event of events) {
        if (event.entity_type === "case") {
          clearApiCache(`/cases/${event.entity_id}`);
          clearApiCache(`/cases/${event.entity_id}/history`);
        }
      }
      startTransition(() => {
        setListVersion((current) => current + 1);
      });
    },
    250,
  );

  const caseTableColumns = useMemo<ColumnDef<CaseListItem>[]>(
    () => [
      {
        id: "case_id",
        label: t.cases_clinical_case_id,
        accessor: (row) => row.case_id,
        sortable: true,
        required: true,
        width: 170,
        render: (row) => (
          <span className="font-mono text-xs">{row.case_id}</span>
        ),
      },
      {
        id: "patient_name",
        label: t.orders_patient,
        accessor: (row) => row.patient_name,
        sortable: true,
        required: true,
        width: 260,
        render: (row) => (
          <span className="font-mono text-xs">{row.patient_name}</span>
        ),
      },
      {
        id: "reason",
        label: t.cases_reason,
        accessor: (row) => row.hauptanfragegrund ?? "",
        width: 280,
        render: (row) => (
          <span className="block max-w-[280px] truncate text-xs text-foreground">
            {row.hauptanfragegrund?.trim() || t.common_not_set}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 180,
        render: (row) => (
          <span className="inline-flex items-center gap-1.5">
            <Badge
              variant="outline"
              className={cn("rounded-full", statusBadgeClass(row.status))}
            >
              {caseStatusLabel(row.status, t)}
            </Badge>
            {row.status === "closed" && row.closed_reason ? (
              <span className="text-[11px] text-muted-foreground">
                {formatCloseReasonLabel(row.closed_reason)}
              </span>
            ) : null}
          </span>
        ),
      },
      {
        id: "days_in_status",
        label: lang === "de" ? "Tage im Status" : "Дней в статусе",
        accessor: (row) => daysInStatus(row.status_changed_at) ?? 0,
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
        id: "created",
        label: t.users_created,
        accessor: (row) => row.created_at,
        sortable: true,
        width: 180,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatDateTime(row.created_at)}
          </span>
        ),
      },
    ],
    [formatCloseReasonLabel, formatDateTime, lang, t],
  );

  useEffect(() => {
    if (!permissions.canViewPage) return;
    const controller = new AbortController();
    const { signal } = controller;

    void fetchCaseLookups({ signal })
      .then(({ patients: patientItems, doctors: doctorItems }) => {
        if (signal.aborted) return;
        startTransition(() => {
          setPatients(patientItems);
          setDoctors(doctorItems);
        });
      })
      .catch(() => {
        if (signal.aborted) return;
        startTransition(() => {
          setPatients([]);
          setDoctors([]);
        });
      });

    return () => {
      controller.abort();
    };
  }, [permissions.canViewPage]);

  useEffect(() => {
    if (!routeCaseParam) return;
    staffGo(`/cases/${routeCaseParam}`);
  }, [routeCaseParam, staffGo]);

  useEffect(() => {
    if (!permissions.canViewPage) return;
    const controller = new AbortController();
    const { signal } = controller;

    void fetchCases(casesPath, { signal })
      .then((items) => {
        if (signal.aborted) return;
        startTransition(() => {
          setListResult({
            key: listRequestKey,
            items: items as CaseListItem[],
            error: "",
          });
        });
      })
      .catch((error: unknown) => {
        if (signal.aborted) return;
        setListResult((current) => ({
          key: listRequestKey,
          items: current.items,
          error: bannerText(error, caseText("cases_failed_to_load_cases")),
        }));
      });

    return () => {
      controller.abort();
    };
  }, [casesPath, listRequestKey, permissions.canViewPage]);

  function refreshList() {
    setListVersion((current) => current + 1);
  }

  function updateQuery(next: Record<string, string | null>) {
    const params = new URLSearchParams(searchParams);
    Object.entries(next).forEach(([key, value]) => {
      if (value) {
        params.set(key, value);
      } else {
        params.delete(key);
      }
    });
    setSearchParams(params, { replace: true });
  }

  function openCase(caseId: string) {
    staffGo(`/cases/${caseId}`);
  }

  if (!permissions.canViewPage) {
    return (
      <div className="space-y-6">
        <section className={cardClass("p-8")}>
          <h1 className="text-2xl font-semibold tracking-tight text-foreground">
            {t.cases_clinical_no_access_title}
          </h1>
          <p className="mt-3 max-w-2xl text-sm leading-7 text-muted-foreground">
            {t.cases_clinical_no_access_description}
          </p>
        </section>
      </div>
    );
  }

  return (
    <>
      <div className="space-y-4">
        <PageHeader
          title={t.cases_title}
          description={t.cases_subtitle}
          actions={
            <>
              <Button
                type="button"
                variant="outline"
                className="h-9 rounded-lg gap-1.5 bg-card px-3.5"
                onClick={refreshList}
              >
                <RefreshCw className="size-3.5" />
                {t.common_refresh}
              </Button>
              {permissions.canEdit ? (
                <Button
                  type="button"
                  variant="outline"
                  className="h-9 rounded-lg gap-1.5 bg-card px-3.5"
                  onClick={() => setSnippetDialogOpen(true)}
                >
                  <NotebookPen className="size-3.5" />
                  {t.cases_snippets_title}
                </Button>
              ) : null}
            </>
          }
        />

        {listError ? (
          <div className="mb-3">
            <Banner tone="error">{listError}</Banner>
          </div>
        ) : null}
        <DataTableSurface
          rows={casesPagination.pagedRows}
          columns={caseTableColumns}
          rowId={(item) => item.id}
          defaultDensity="comfortable"
          dictionary={t as unknown as Record<string, string>}
          onRowClick={(item) => openCase(item.id)}
          loading={listBusy}
          tableClassName="min-h-[440px]"
          toolbarStart={
            <>
              <ToolbarField
                label={t.common_search}
                className="min-w-[220px] flex-1 sm:max-w-sm"
              >
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 size-3.5 text-muted-foreground" />
                  <Input
                    value={filters.search}
                    onChange={(event) =>
                      applyFilters({
                        ...filters,
                        patientId: effectivePatientId,
                        search: event.target.value,
                      })
                    }
                    placeholder={t.search_placeholder}
                    className="h-8 w-[260px] rounded-md bg-field pl-8 text-xs"
                  />
                </div>
              </ToolbarField>

              <ToolbarField label={t.users_status}>
                <NativeComboboxSelect
                  value={filters.status || "__all__"}
                  onChange={(event) =>
                    applyFilters({
                      ...filters,
                      patientId: effectivePatientId,
                      status:
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "",
                    })
                  }
                  className={cn(
                    selectClassName,
                    "h-8 rounded-md w-[220px] bg-field text-xs",
                  )}
                >
                  <option value="__all__">{t.providers_all}</option>
                  {CASE_STATUSES.map((status) => (
                    <option key={status} value={status}>
                      {caseStatusLabel(status, t)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={t.orders_patient}>
                <NativeComboboxSelect
                  value={effectivePatientId || "__all__"}
                  onChange={(event) => {
                    const patientId =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    applyFilters({ ...filters, patientId });
                    updateQuery({ patient: patientId || null });
                  }}
                  className={cn(
                    selectClassName,
                    "h-8 rounded-md w-[260px] bg-field text-xs",
                  )}
                >
                  <option value="__all__">{t.providers_all}</option>
                  {patients.map((patient) => (
                    <option key={patient.id} value={patient.id}>
                      {formatPatientLabel(patient)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              {filters.search.trim() || filters.status || effectivePatientId ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="h-8 rounded-lg gap-1 text-[12.5px] text-muted-foreground"
                  onClick={() => {
                    applyFilters(DEFAULT_CASE_FILTERS);
                    updateQuery({ patient: null, case: null });
                  }}
                >
                  {t.common_reset}
                </Button>
              ) : null}
            </>
          }
          toolbarAfter={
            <DataTablePager
              pageIndex={casesPagination.pageIndex}
              pageSize={casesPagination.pageSize}
              totalPages={casesPagination.totalPages}
              totalRows={casesPagination.totalRows}
              previousLabel={t.pagination_previous}
              nextLabel={t.pagination_next}
              onPageChange={casesPagination.onPageChange}
            />
          }
          emptyState={
            <EmptyPanel title={t.cases_no_match} text={t.cases_no_match} />
          }
        />
      </div>

      {createSheetOpen ? (
        <Suspense fallback={null}>
          <LazyCaseCreateSheet
            key={`${routeCreateParam}:${createInitialPatientId}`}
            open={createSheetOpen}
            initialPatientId={createInitialPatientId}
            patients={patients}
            doctors={doctors}
            onOpenChange={(open) => {
              if (!open) updateQuery({ create: null });
            }}
            onCreated={(createdId) => {
              refreshList();
              openCase(createdId);
            }}
          />
        </Suspense>
      ) : null}

      {snippetDialogOpen ? (
        <Suspense fallback={null}>
          <LazyCaseSnippetLibrarySheet
            open={snippetDialogOpen}
            onOpenChange={setSnippetDialogOpen}
          />
        </Suspense>
      ) : null}
    </>
  );
}
