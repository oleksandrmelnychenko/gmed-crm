import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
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
  canAssignTarget,
  PATIENT_INSURANCE_TYPE_OPTIONS,
  filterPatientsByInsuranceType,
  patientPermissions,
  type PatientSummary,
} from "./model/list-model";
import { usePatientDetailSheetData } from "./data/use-patient-detail-sheet-data";
import { usePatientsListData } from "./data/use-patients-list-data";
import { usePatientDetailSheetSession } from "./ui/hooks/use-patient-detail-sheet-session";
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
  // The 18th birthday ended the parents' access (owner request 2026-10-26).
  "patient.came_of_age",
  // An open portal request appeared or closed: the «Новый запрос» chip.
  PORTAL_REQUEST_CHANGED_EVENT,
] as const;

const PATIENT_PAGE_SIZE = 50;

type PatientsPageHeaderProps = {
  canCreate: boolean;
  createLabel: string;
  title: string;
  onCreate: () => void;
};

function PatientsPageHeader({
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
}

function PatientsPager({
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
}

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
    () => ({ ...filters, search: deferredSearch || filters.search }),
    [deferredSearch, filters]
  );
  // «Запросы пациентов» in the header opens `?requests=open`: only patients
  // with an open portal request (owner 2026-12-10).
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
  const {
    assignments,
    detail,
    detailBusy,
    detailError,
    staff,
  } = usePatientDetailSheetData({
    commonFailedLoad,
    detailOpen,
    detailVersion,
    permissions: {
      canManageAssignments: permissions.canManageAssignments,
      canViewAssignments: permissions.canViewAssignments,
    },
    selectedId,
  });
  const assignableStaff = useMemo(
    () => staff.filter((member) => canAssignTarget(user?.role, member.role)),
    [staff, user?.role]
  );
  // Rows opened with the chevron before the name show the patient's login
  // and account type (owner request 2026-10-05).
  const [expandedPatientIds, setExpandedPatientIds] = useState<ReadonlySet<string>>(() => new Set());
  const togglePatientExpanded = useCallback((patientId: string) => {
    setExpandedPatientIds((current) => {
      const next = new Set(current);
      if (next.has(patientId)) next.delete(patientId);
      else next.add(patientId);
      return next;
    });
  }, []);
  // A «Passwort vergessen?» notice opens the patient's login row
  // (`?access=<id>&q=<patient number>`), not the card. URL normalization and
  // filter clearing live in `usePatientsListViewState` so mount writes never race.
  useEffect(() => {
    if (!accessTarget) return;
    setExpandedPatientIds((current) => new Set(current).add(accessTarget.id));
  }, [accessTarget]);
  // «Запросы пациентов» opens a fresh list: rows opened before stay closed
  // (owner 2026-12-13: the request list came up with every login row open).
  useEffect(() => {
    if (openRequestsOnly) setExpandedPatientIds(new Set());
  }, [openRequestsOnly]);
  const rowExpansion = useMemo(
    () => ({
      isExpanded: (patientId: string) => expandedPatientIds.has(patientId),
      toggle: togglePatientExpanded,
      lang,
      role: user?.role,
    }),
    [expandedPatientIds, lang, togglePatientExpanded, user?.role],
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
  const patientPaginationResetKey = JSON.stringify({
    filterPredicates,
    filters,
    sortStack,
  });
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

  function handlePatientPageChange(pageIndex: number) {
    setPatientPaginationState({
      pageIndex,
      resetKey: patientPaginationResetKey,
    });
  }
  const {
    assignmentBusy,
    assignmentError,
    handleAssignPatient,
    selectedAssignee,
    setSelectedAssignee,
  } = usePatientDetailSheetSession({
    detailId: detail?.id,
    detailOpen,
    failedAssignMessage: t.common_failed_assign,
    refreshDetail,
  });

  function handlePatientCreated(patientId: string) {
    staffGo(`/patients/${patientId}`);
  }

  function handleDetailSaved() {
    refreshList();
    refreshDetail();
  }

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

  function openCreateSheet() {
    void loadCreatePatientSheet();
    handleCreateOpenChange(true);
  }

  function handleOpenPatient(patientId: string) {
    staffGo(`/patients/${patientId}`);
  }

  function openShortcutsDialog() {
    void loadPatientsShortcutsDialog();
    setHelpOpen(true);
  }

  return (
    <>
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        {/* Title + inline tally + primary CTA */}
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
          onActiveFilterChange={(value) => {
            setFilters((current) => ({ ...current, activeOnly: value }));
            syncQuery({ active: value === "true" ? null : value });
          }}
          onClearAll={clearAllFilters}
          onDoctorFilterChange={(value) => {
            setFilters((current) => ({ ...current, doctorId: value }));
            syncQuery({ doctor: value || null });
          }}
          onFiltersChange={setFilterPredicates}
          onFrozenColumnsChange={setFrozenColumns}
          onHiddenColumnsChange={setHiddenColumns}
          onInsuranceFilterChange={(value) => {
            setFilters((current) => ({ ...current, insuranceProvider: value }));
          }}
          onProviderFilterChange={(value) => {
            setFilters((current) => ({ ...current, providerId: value, doctorId: "" }));
            syncQuery({ provider: value || null, doctor: null });
          }}
          onSearchChange={(value) => {
            setFilters((current) => ({ ...current, search: value }));
            syncQuery({ q: value.trim() ? value : null });
          }}
          onSearchEscape={(input) => {
            setFilters((current) => ({ ...current, search: "" }));
            syncQuery({ q: null });
            input.blur();
          }}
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

        <PatientsTableSurface
          columns={columns}
          renderRowDetail={renderPatientRowDetail}
          density={density}
          detailOpen={detailOpen}
          detailPaneProps={{
            open: detailOpen,
            detail,
            detailBusy,
            detailError,
            dictionary: tr,
            detailControls: {
              canCreateEdit: permissions.canCreateEdit,
              canViewAssignments: permissions.canViewAssignments,
              canManageAssignments: permissions.canManageAssignments,
              hideWorkspaceActions: viewMode === "split",
            },
            assignments,
            assignableStaff,
            selectedAssignee,
            assignmentBusy,
            assignmentError,
            onAssigneeChange: setSelectedAssignee,
            onAssign: handleAssignPatient,
            onOpenChange: handleDetailOpenChange,
            onRefresh: handleDetailSaved,
            onOpenOrders: () => detail ? staffGo(`/orders?patient=${detail.id}`) : undefined,
            onOpenAppointments: () => detail ? staffGo(`/appointments?patient=${detail.id}`) : undefined,
            onOpenContracts: () => detail ? staffGo(`/contracts?patient=${detail.id}`) : undefined,
            onOpenDocuments: () => detail ? staffGo(`/documents?patient=${detail.id}`) : undefined,
          }}
          emptyLabel={t.patients_no_match}
          filteredCount={displayedPatients.length}
          frozenColumns={frozenColumns}
          hiddenColumns={hiddenColumns}
          lang={lang}
          loading={listBusy && patients.length === 0}
          maxFrozenColumns={MAX_PATIENT_FROZEN_COLUMNS}
          onCloseDetail={() => handleDetailOpenChange(false)}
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
        </div>
      </div>

      <PatientsPageSheets
        closeLabel={t.common_close}
        createOpen={createOpen}
        dictionary={tr}
        helpOpen={helpOpen}
        onCreateOpenChange={handleCreateOpenChange}
        onHelpClose={() => setHelpOpen(false)}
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
