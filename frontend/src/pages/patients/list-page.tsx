import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useMemo,
  useState,
} from "react";
import {
  ChevronLeft,
  ChevronRight,
  Plus,
} from "lucide-react";

import {
  DEFAULT_PATIENT_FROZEN_COLUMNS,
  DEFAULT_PATIENT_HIDDEN_COLUMNS,
  MAX_PATIENT_FROZEN_COLUMNS,
  PatientRowExpandedIdsContext,
  patientColumnGroupLabels,
} from "./ui/patients-columns";

import { Button } from "@/components/ui/button";
import { Banner, PageHeader, tokens } from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { PORTAL_REQUEST_CHANGED_EVENT } from "@/lib/portal-requests";
import { useSearchParams } from "react-router-dom";

import {
  PATIENT_INSURANCE_TYPE_OPTIONS,
  filterPatientsByInsuranceType,
  patientPermissions,
  type PatientSummary,
} from "./model/list-model";
import { usePatientsListData } from "./data/use-patients-list-data";
import { usePatientsListTableModel } from "./ui/hooks/use-patients-list-table-model";
import { usePatientsListViewState } from "./ui/hooks/use-patients-list-view-state";
import { PatientsBirthdayFilterBar, usePatientsBirthdayFilter } from "./ui/list/patients-birthday-filter";
import { PatientsListToolbar } from "./ui/list/patients-list-toolbar";
import { PatientsTableSurface } from "./ui/list/patients-table-surface";
import { PatientPortalAccessDetail } from "./ui/list/patient-portal-access";
import { canIssueLeadPortalPassword } from "@/pages/leads/model/lead-portal-access";
import { useProviderTaxonomyNodes } from "@/pages/providers/data/use-provider-taxonomy-nodes";

const loadCreatePatientSheet = () => import("./ui/sheets/create-patient-sheet");
const loadPatientsShortcutsDialog = () => import("./ui/list/patients-shortcuts-dialog");

const LazyCreatePatientSheet = lazy(async () => {
  const mod = await loadCreatePatientSheet();
  return { default: mod.MemoizedCreatePatientSheet };
});

const LazyPatientsShortcutsDialog = lazy(async () => {
  const mod = await loadPatientsShortcutsDialog();
  return { default: mod.PatientsShortcutsDialog };
});

const PATIENT_REALTIME_EVENTS = [
  "patient.created",
  "patient.updated",
  "patient.assigned",
  "patient.assignment_revoked",
  "patient.activated",
  "patient.deactivated",
  "patient.came_of_age",
  PORTAL_REQUEST_CHANGED_EVENT,
] as const;

const PATIENT_PAGE_SIZE = 50;
const EMPTY_EXPANDED_PATIENT_IDS: ReadonlySet<string> = new Set();

type PatientsPageHeaderProps = {
  canCreate: boolean;
  createLabel: string;
  title: string;
  onCreate: () => void;
};

const PatientsPageHeader = memo(function PatientsPageHeader({
  canCreate,
  createLabel,
  title,
  onCreate,
}: PatientsPageHeaderProps) {
  return (
    <PageHeader
      title={title}
      actions={
        canCreate ? (
          <Button type="button" size="sm" onClick={onCreate}>
            <Plus className="size-3.5" />
            {createLabel}
          </Button>
        ) : null
      }
    />
  );
});

const PatientsPager = memo(function PatientsPager({
  pageIndex,
  totalPages,
  totalRows,
  previousLabel,
  nextLabel,
  onPageChange,
}: {
  nextLabel: string;
  onPageChange: (pageIndex: number) => void;
  pageIndex: number;
  previousLabel: string;
  totalPages: number;
  totalRows: number;
}) {
  const pageStart = pageIndex * PATIENT_PAGE_SIZE;

  return (
    <div data-slot="data-table-pager" className="flex min-h-10 items-center justify-between gap-2 border-b border-border/60 bg-field px-3 py-1.5 sm:min-h-8 sm:px-4 sm:py-0.5">
      <span className="font-mono text-xs tabular-nums text-foreground">
        {totalRows === 0
          ? "0 / 0"
          : `${pageStart + 1}-${Math.min(pageStart + PATIENT_PAGE_SIZE, totalRows)} / ${totalRows}`}
      </span>
      <div className="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          disabled={pageIndex === 0}
          aria-label={previousLabel}
          title={previousLabel}
          onClick={() => onPageChange(Math.max(0, pageIndex - 1))}
        >
          <ChevronLeft className="size-3.5" />
        </Button>
        <span className="min-w-12 text-center font-mono text-xs font-medium tabular-nums text-foreground">
          {pageIndex + 1} / {totalPages}
        </span>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          disabled={pageIndex >= totalPages - 1}
          aria-label={nextLabel}
          title={nextLabel}
          onClick={() => onPageChange(Math.min(totalPages - 1, pageIndex + 1))}
        >
          <ChevronRight className="size-3.5" />
        </Button>
      </div>
    </div>
  );
});

type PatientsPageSheetsProps = {
  closeLabel: string;
  createOpen: boolean;
  dictionary: Record<string, string>;
  helpOpen: boolean;
  onCreateOpenChange: (open: boolean) => void;
  onHelpClose: () => void;
  onPatientCreated: (patientId: string) => void;
};

function PatientsPageSheets({
  closeLabel,
  createOpen,
  dictionary,
  helpOpen,
  onCreateOpenChange,
  onHelpClose,
  onPatientCreated,
}: PatientsPageSheetsProps) {
  return (
    <>
      {createOpen ? (
        <Suspense fallback={null}>
          <LazyCreatePatientSheet
            open={createOpen}
            dictionary={dictionary}
            onOpenChange={onCreateOpenChange}
            onCreated={onPatientCreated}
          />
        </Suspense>
      ) : null}

      {helpOpen ? (
        <Suspense fallback={null}>
          <LazyPatientsShortcutsDialog
            open={helpOpen}
            closeLabel={closeLabel}
            t={dictionary}
            onClose={onHelpClose}
          />
        </Suspense>
      ) : null}
    </>
  );
}

function PatientsPageContent() {
  const { user } = useAuth();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string> & { uiText?: Record<string, string> };
  const { staffGo } = useStaffNavigate();
  const permissions = useMemo(() => patientPermissions(user), [user]);
  const groupLabels = useMemo(() => patientColumnGroupLabels(tr), [tr]);
  const taxonomyNodes = useProviderTaxonomyNodes();
  const {
    accessTarget,
    clearAllFilters,
    createOpen,
    deferredSearch,
    density,
    detailOpen,
    detailVersion,
    filterPredicates,
    filters,
    frozenColumns,
    handleCreateOpenChange,
    handleDetailOpenChange,
    helpOpen,
    hiddenColumns,
    listVersion,
    refreshDetail,
    refreshList,
    searchInputRef,
    selectedId,
    setFilterPredicates,
    setFilters,
    setFrozenColumns,
    setHelpOpen,
    setHiddenColumns,
    setSortStack,
    sortStack,
    syncQuery,
    viewMode,
  } = usePatientsListViewState();

  const effectiveFilters = useMemo(
    () => ({
      activeOnly: filters.activeOnly,
      doctorId: filters.doctorId,
      insuranceProvider: filters.insuranceProvider,
      providerId: filters.providerId,
      search: deferredSearch,
    }),
    [
      deferredSearch,
      filters.activeOnly,
      filters.doctorId,
      filters.insuranceProvider,
      filters.providerId,
    ],
  );
  const [searchParams, setSearchParams] = useSearchParams();
  const openRequestsOnly = searchParams.get("requests") === "open";
  const clearOpenRequestsFilter = useCallback(() => {
    const next = new URLSearchParams(searchParams);
    next.delete("requests");
    setSearchParams(next, { replace: true });
  }, [searchParams, setSearchParams]);
  const { birthdayToday, clearBirthdayFilter } = usePatientsBirthdayFilter(refreshList);
  const commonFailedLoad = t.common_failed_load;
  const {
    doctors,
    listBusy,
    listError,
    patients,
    providers,
  } = usePatientsListData({
    canViewPage: permissions.canViewPage,
    commonFailedLoad,
    filters: effectiveFilters,
    listVersion,
    openRequestsOnly,
    birthdayToday,
  });
  const [expandedState, setExpandedState] = useState<{
    openRequestsOnly: boolean;
    accessSeq: number;
    ids: ReadonlySet<string>;
  }>(() => ({
    openRequestsOnly,
    accessSeq: accessTarget?.seq ?? 0,
    ids: EMPTY_EXPANDED_PATIENT_IDS,
  }));
  const currentAccessSeq = accessTarget?.seq ?? 0;
  const expandedPatientIds = useMemo(() => {
    const base =
      expandedState.openRequestsOnly !== openRequestsOnly && openRequestsOnly
        ? EMPTY_EXPANDED_PATIENT_IDS
        : expandedState.ids;
    if (
      accessTarget &&
      expandedState.accessSeq !== currentAccessSeq &&
      !base.has(accessTarget.id)
    ) {
      const next = new Set(base);
      next.add(accessTarget.id);
      return next;
    }
    return base;
  }, [accessTarget, currentAccessSeq, expandedState, openRequestsOnly]);
  const togglePatientExpanded = useCallback(
    (patientId: string) => {
      setExpandedState((current) => {
        const base =
          current.openRequestsOnly !== openRequestsOnly && openRequestsOnly
            ? EMPTY_EXPANDED_PATIENT_IDS
            : current.ids;
        const next = new Set(base);
        if (accessTarget && current.accessSeq !== currentAccessSeq) {
          next.add(accessTarget.id);
        }
        if (next.has(patientId)) next.delete(patientId);
        else next.add(patientId);
        return {
          openRequestsOnly,
          accessSeq: currentAccessSeq,
          ids: next,
        };
      });
    },
    [accessTarget, currentAccessSeq, openRequestsOnly],
  );
  const rowExpansion = useMemo(
    () => ({
      toggle: togglePatientExpanded,
      lang,
      role: user?.role,
    }),
    [lang, togglePatientExpanded, user?.role],
  );
  const canIssuePortalPassword = canIssueLeadPortalPassword(user?.role);
  const renderPatientRowDetail = useCallback(
    (row: PatientSummary) =>
      expandedPatientIds.has(row.id) && row.portal_account !== undefined ? (
        <PatientPortalAccessDetail
          patient={row}
          lang={lang}
          canIssue={canIssuePortalPassword}
          onChanged={refreshList}
        />
      ) : null,
    [canIssuePortalPassword, expandedPatientIds, lang, refreshList],
  );
  const { columns, sortedAndFilteredPatients } = usePatientsListTableModel({
    canViewFinancialBalance: permissions.canViewFinancialBalance,
    deferredSearch,
    expansion: rowExpansion,
    filterPredicates,
    frozenColumns,
    patients,
    sortStack,
    tr,
  });
  const insuranceOptions = PATIENT_INSURANCE_TYPE_OPTIONS;
  const displayedPatients = useMemo(
    () => filterPatientsByInsuranceType(sortedAndFilteredPatients, filters.insuranceProvider),
    [sortedAndFilteredPatients, filters.insuranceProvider],
  );
  const patientPaginationResetKey = useMemo(
    () =>
      JSON.stringify({
        filterPredicates,
        filters: effectiveFilters,
        sortStack,
      }),
    [effectiveFilters, filterPredicates, sortStack],
  );
  const [patientPaginationState, setPatientPaginationState] = useState(() => ({
    pageIndex: 0,
    resetKey: patientPaginationResetKey,
  }));
  const patientPageIndex = patientPaginationState.resetKey === patientPaginationResetKey
    ? patientPaginationState.pageIndex
    : 0;
  const patientTotalPages = Math.max(
    1,
    Math.ceil(displayedPatients.length / PATIENT_PAGE_SIZE),
  );
  const safePatientPageIndex = Math.min(patientPageIndex, patientTotalPages - 1);
  const pagedPatients = useMemo(() => {
    const start = safePatientPageIndex * PATIENT_PAGE_SIZE;
    return displayedPatients.slice(start, start + PATIENT_PAGE_SIZE);
  }, [displayedPatients, safePatientPageIndex]);

  const handlePatientPageChange = useCallback(
    (pageIndex: number) => {
      setPatientPaginationState({
        pageIndex,
        resetKey: patientPaginationResetKey,
      });
    },
    [patientPaginationResetKey],
  );

  const handlePatientCreated = useCallback(
    (patientId: string) => {
      staffGo(`/patients/${patientId}`);
    },
    [staffGo],
  );

  const handleDetailSaved = useCallback(() => {
    refreshList();
    refreshDetail();
  }, [refreshDetail, refreshList]);

  const handleCloseDetail = useCallback(() => {
    handleDetailOpenChange(false);
  }, [handleDetailOpenChange]);

  const openCreateSheet = useCallback(() => {
    void loadCreatePatientSheet();
    handleCreateOpenChange(true);
  }, [handleCreateOpenChange]);

  const handleOpenPatient = useCallback(
    (patientId: string) => {
      staffGo(`/patients/${patientId}`);
    },
    [staffGo],
  );

  const openShortcutsDialog = useCallback(() => {
    void loadPatientsShortcutsDialog();
    setHelpOpen(true);
  }, [setHelpOpen]);

  const handleHelpClose = useCallback(() => {
    setHelpOpen(false);
  }, [setHelpOpen]);

  const handleActiveFilterChange = useCallback(
    (value: string) => {
      setFilters((current) => ({ ...current, activeOnly: value }));
      syncQuery({ active: value === "true" ? null : value });
    },
    [setFilters, syncQuery],
  );

  const handleDoctorFilterChange = useCallback(
    (value: string) => {
      setFilters((current) => ({ ...current, doctorId: value }));
      syncQuery({ doctor: value || null });
    },
    [setFilters, syncQuery],
  );

  const handleInsuranceFilterChange = useCallback(
    (value: string) => {
      setFilters((current) => ({ ...current, insuranceProvider: value }));
    },
    [setFilters],
  );

  const handleProviderFilterChange = useCallback(
    (value: string) => {
      setFilters((current) => ({ ...current, providerId: value, doctorId: "" }));
      syncQuery({ provider: value || null, doctor: null });
    },
    [setFilters, syncQuery],
  );

  const handleSearchChange = useCallback(
    (value: string) => {
      setFilters((current) => ({ ...current, search: value }));
      syncQuery({ q: value.trim() ? value : null });
    },
    [setFilters, syncQuery],
  );

  const handleSearchEscape = useCallback(
    (input: HTMLInputElement) => {
      setFilters((current) => ({ ...current, search: "" }));
      syncQuery({ q: null });
      input.blur();
    },
    [setFilters, syncQuery],
  );

  const detailPaneConfig = useMemo(
    () => ({
      canCreateEdit: permissions.canCreateEdit,
      canManageAssignments: permissions.canManageAssignments,
      canViewAssignments: permissions.canViewAssignments,
      commonFailedLoad,
      detailVersion,
      dictionary: tr,
      failedAssignMessage: t.common_failed_assign,
      onDetailOpenChange: handleDetailOpenChange,
      onDetailSaved: handleDetailSaved,
      onRefreshDetail: refreshDetail,
      selectedId,
      staffGo,
      userRole: user?.role,
      viewMode,
    }),
    [
      commonFailedLoad,
      detailVersion,
      handleDetailOpenChange,
      handleDetailSaved,
      permissions.canCreateEdit,
      permissions.canManageAssignments,
      permissions.canViewAssignments,
      refreshDetail,
      selectedId,
      staffGo,
      t.common_failed_assign,
      tr,
      user?.role,
      viewMode,
    ],
  );

  useDebouncedRealtimeSubscription(PATIENT_REALTIME_EVENTS, (_event, events) => {
    clearApiCache("/patients");
    if (selectedId && events.some((event) => event.entity_id === selectedId)) {
      refreshDetail();
    }
    refreshList();
  }, 250);

  if (!permissions.canViewPage) {
    return (
      <div className="space-y-6">
        <section
          className={cn("rounded-xl p-8", tokens.surface.softCard)}
        >
          <h1 className="text-2xl font-semibold tracking-tight text-foreground">
            {t.patients_no_access_title}
          </h1>
          <p className="mt-3 max-w-2xl text-sm leading-7 text-muted-foreground">
            {t.patients_no_access_body}
          </p>
        </section>
      </div>
    );
  }

  const anyTopFilterActive =
    filters.search.trim() !== "" ||
    filters.activeOnly !== "true" ||
    filters.providerId !== "" ||
    filters.doctorId !== "" ||
    filters.insuranceProvider !== "" ||
    filterPredicates.length > 0;

  return (
    <>
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PatientsPageHeader
          canCreate={permissions.canCreateEdit}
          createLabel={t.patients_new}
          title={t.patients_title}
          onCreate={openCreateSheet}
        />

        <div className="overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm">
        <PatientsListToolbar
          anyTopFilterActive={anyTopFilterActive}
          canFilterLifecycle={permissions.canFilterLifecycle}
          columns={columns}
          defaultFrozenColumns={DEFAULT_PATIENT_FROZEN_COLUMNS}
          defaultHiddenColumns={DEFAULT_PATIENT_HIDDEN_COLUMNS}
          deferredSearchPlaceholder={t.common_search}
          doctors={doctors}
          filterPredicates={filterPredicates}
          filters={filters}
          frozenColumns={frozenColumns}
          groupLabels={groupLabels}
          hiddenColumns={hiddenColumns}
          insuranceOptions={insuranceOptions}
          maxFrozenColumns={MAX_PATIENT_FROZEN_COLUMNS}
          onActiveFilterChange={handleActiveFilterChange}
          onClearAll={clearAllFilters}
          onDoctorFilterChange={handleDoctorFilterChange}
          onFiltersChange={setFilterPredicates}
          onFrozenColumnsChange={setFrozenColumns}
          onHiddenColumnsChange={setHiddenColumns}
          onInsuranceFilterChange={handleInsuranceFilterChange}
          onProviderFilterChange={handleProviderFilterChange}
          onSearchChange={handleSearchChange}
          onSearchEscape={handleSearchEscape}
          onShortcutsOpen={openShortcutsDialog}
          onSortChange={setSortStack}
          providers={providers}
          rows={patients}
          searchInputRef={searchInputRef}
          sortStack={sortStack}
          taxonomyNodes={taxonomyNodes}
          t={tr}
        />

        <PatientsPager
          pageIndex={safePatientPageIndex}
          totalPages={patientTotalPages}
          totalRows={displayedPatients.length}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={handlePatientPageChange}
        />

        {openRequestsOnly ? (
          <div className="flex items-center gap-2 border-b border-border/60 px-3 py-2">
            <span
              data-testid="patients-open-requests-filter"
              className="inline-flex items-center gap-1 rounded-full border border-sky-500/25 bg-sky-500/10 px-2 py-0.5 text-[11px] font-semibold text-sky-700 dark:text-sky-300"
            >
              {lang === "de" ? "Nur mit neuen Anfragen" : "Только с новыми запросами"}
            </span>
            <Button type="button" variant="ghost" size="sm" onClick={clearOpenRequestsFilter}>
              {lang === "de" ? "Alle Patienten" : "Все пациенты"}
            </Button>
          </div>
        ) : null}

        {birthdayToday ? (
          <PatientsBirthdayFilterBar lang={lang} onClear={clearBirthdayFilter} />
        ) : null}

        {listError ? (
          <div className="border-b border-border/60 px-3 py-2">
            <Banner tone="error">{listError}</Banner>
          </div>
        ) : null}

        <PatientRowExpandedIdsContext.Provider value={expandedPatientIds}>
          <PatientsTableSurface
            columns={columns}
            renderRowDetail={renderPatientRowDetail}
            density={density}
            detailOpen={detailOpen}
            detailPaneConfig={detailPaneConfig}
            emptyLabel={t.patients_no_match}
            filteredCount={displayedPatients.length}
            frozenColumns={frozenColumns}
            hiddenColumns={hiddenColumns}
            lang={lang}
            loading={listBusy && patients.length === 0}
            maxFrozenColumns={MAX_PATIENT_FROZEN_COLUMNS}
            onCloseDetail={handleCloseDetail}
            onOpenPatient={handleOpenPatient}
            onFrozenColumnsChange={setFrozenColumns}
            onSortChange={setSortStack}
            rows={pagedPatients}
            selectedId={selectedId}
            sortStack={sortStack}
            t={tr}
            totalCount={patients.length}
            tr={tr}
            viewMode={viewMode}
          />
        </PatientRowExpandedIdsContext.Provider>
        </div>
      </div>

      <PatientsPageSheets
        closeLabel={t.common_close}
        createOpen={createOpen}
        dictionary={tr}
        helpOpen={helpOpen}
        onCreateOpenChange={handleCreateOpenChange}
        onHelpClose={handleHelpClose}
        onPatientCreated={handlePatientCreated}
      />
    </>
  );
}

export function PatientsPage() {
  const { user } = useAuth();
  return (
    <ReadOnlyScope active={!hasCapability(user, "patients.edit")}>
      <PatientsPageContent />
    </ReadOnlyScope>
  );
}
