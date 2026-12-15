import { lazy, memo, Suspense, useCallback, useMemo, type ReactNode } from "react";

import { DataTable } from "@/components/data-table/data-table";
import { SplitView } from "@/components/data-table/split-view";
import type {
  ColumnDef,
  DensityLevel,
  SortStack,
  ViewMode,
} from "@/components/data-table/types";
import { formatPluralCount, type Lang } from "@/lib/i18n";

import { usePatientDetailSheetData } from "../../data/use-patient-detail-sheet-data";
import {
  canAssignTarget,
  type PatientSummary,
} from "../../model/list-model";
import { usePatientDetailSheetSession } from "../hooks/use-patient-detail-sheet-session";

const getPatientRowId = (patient: PatientSummary) => patient.id;

const loadPatientListDetailSheet = () => import("../sheets/patient-list-detail-sheet");

const LazyPatientDetailSheet = lazy(async () => {
  const mod = await loadPatientListDetailSheet();
  return { default: mod.MemoizedPatientDetailSheet };
});

export type PatientsDetailPaneConfig = {
  canCreateEdit: boolean;
  canManageAssignments: boolean;
  canViewAssignments: boolean;
  commonFailedLoad: string;
  detailVersion: number;
  dictionary: Record<string, string>;
  failedAssignMessage: string;
  onDetailOpenChange: (open: boolean) => void;
  onDetailSaved: () => void;
  onRefreshDetail: () => void;
  selectedId: string;
  staffGo: (to: string) => void;
  userRole: string | undefined;
  viewMode: ViewMode;
};

/**
 * Colocates patient detail sheet fetching and assignment session state so
 * opening/loading/editing the split detail pane never re-renders the patients
 * list page, toolbar, or data table.
 */
function PatientsDetailSheetPane({
  canCreateEdit,
  canManageAssignments,
  canViewAssignments,
  commonFailedLoad,
  detailVersion,
  dictionary,
  failedAssignMessage,
  onDetailOpenChange,
  onDetailSaved,
  onRefreshDetail,
  selectedId,
  staffGo,
  userRole,
  viewMode,
}: PatientsDetailPaneConfig) {
  const { assignments, detail, detailBusy, detailError, staff } =
    usePatientDetailSheetData({
      commonFailedLoad,
      detailOpen: true,
      detailVersion,
      permissions: {
        canManageAssignments,
        canViewAssignments,
      },
      selectedId,
    });
  const assignableStaff = useMemo(
    () => staff.filter((member) => canAssignTarget(userRole, member.role)),
    [staff, userRole],
  );
  const {
    assignmentBusy,
    assignmentError,
    handleAssignPatient,
    selectedAssignee,
    setSelectedAssignee,
  } = usePatientDetailSheetSession({
    detailId: detail?.id,
    detailOpen: true,
    failedAssignMessage,
    refreshDetail: onRefreshDetail,
  });

  const detailId = detail?.id;
  const handleOpenOrders = useCallback(
    () => (detailId ? staffGo(`/orders?patient=${detailId}`) : undefined),
    [detailId, staffGo],
  );
  const handleOpenAppointments = useCallback(
    () => (detailId ? staffGo(`/appointments?patient=${detailId}`) : undefined),
    [detailId, staffGo],
  );
  const handleOpenContracts = useCallback(
    () => (detailId ? staffGo(`/contracts?patient=${detailId}`) : undefined),
    [detailId, staffGo],
  );
  const handleOpenDocuments = useCallback(
    () => (detailId ? staffGo(`/documents?patient=${detailId}`) : undefined),
    [detailId, staffGo],
  );

  return (
    <div className="flex h-full flex-col">
      <Suspense
        fallback={
          <div className="flex h-full items-center justify-center text-sm text-muted-foreground">
            {dictionary.common_loading}
          </div>
        }
      >
        <LazyPatientDetailSheet
          open
          detail={detail}
          detailBusy={detailBusy}
          detailError={detailError}
          dictionary={dictionary}
          detailControls={{
            canCreateEdit,
            canViewAssignments,
            canManageAssignments,
            hideWorkspaceActions: viewMode === "split",
          }}
          assignments={assignments}
          assignableStaff={assignableStaff}
          selectedAssignee={selectedAssignee}
          assignmentBusy={assignmentBusy}
          assignmentError={assignmentError}
          onAssigneeChange={setSelectedAssignee}
          onAssign={handleAssignPatient}
          onOpenChange={onDetailOpenChange}
          onRefresh={onDetailSaved}
          onOpenOrders={handleOpenOrders}
          onOpenAppointments={handleOpenAppointments}
          onOpenContracts={handleOpenContracts}
          onOpenDocuments={handleOpenDocuments}
        />
      </Suspense>
    </div>
  );
}

type PatientsTableSurfaceProps = {
  columns: ColumnDef<PatientSummary>[];
  density: DensityLevel;
  detailPaneConfig: PatientsDetailPaneConfig;
  detailOpen: boolean;
  filteredCount: number;
  emptyLabel: string;
  frozenColumns: string[];
  hiddenColumns: string[];
  lang: Lang;
  loading: boolean;
  maxFrozenColumns: number;
  onCloseDetail: () => void;
  onFrozenColumnsChange: (value: string[]) => void;
  onOpenPatient: (patientId: string) => void;
  onSortChange: (value: SortStack) => void;
  rows: PatientSummary[];
  renderRowDetail?: (row: PatientSummary) => ReactNode | null;
  selectedId: string;
  sortStack: SortStack;
  t: Record<string, string>;
  totalCount: number;
  tr: Record<string, string>;
  viewMode: ViewMode;
};

export const PatientsTableSurface = memo(function PatientsTableSurface({
  columns,
  density,
  detailPaneConfig,
  detailOpen,
  filteredCount,
  emptyLabel,
  frozenColumns,
  hiddenColumns,
  lang,
  loading,
  maxFrozenColumns,
  onCloseDetail,
  onFrozenColumnsChange,
  onOpenPatient,
  onSortChange,
  rows,
  renderRowDetail,
  selectedId,
  sortStack,
  t,
  totalCount,
  tr,
  viewMode,
}: PatientsTableSurfaceProps) {
  const frozenColumnSet = useMemo(() => new Set(frozenColumns), [frozenColumns]);

  const handleColumnFreezeChange = useCallback(
    (columnId: string, frozen: boolean) => {
      if (frozen) {
        if (frozenColumnSet.has(columnId) || frozenColumns.length >= maxFrozenColumns) return;
        onFrozenColumnsChange([...frozenColumns, columnId]);
        return;
      }
      onFrozenColumnsChange(frozenColumns.filter((id) => id !== columnId));
    },
    [frozenColumnSet, frozenColumns, maxFrozenColumns, onFrozenColumnsChange],
  );

  const isColumnFreezeDisabled = useCallback(
    (column: ColumnDef<PatientSummary>, nextFrozen: boolean) =>
      nextFrozen &&
      !frozenColumnSet.has(column.id) &&
      frozenColumns.length >= maxFrozenColumns,
    [frozenColumnSet, frozenColumns.length, maxFrozenColumns],
  );

  const columnHeaderContextMenuLabels = useMemo(
    () => ({
      column: tr.table_columns,
      freeze: tr.table_columns_freeze,
      unfreeze: tr.table_columns_unfreeze,
      frozen: tr.table_columns_frozen,
      freezeLimitReached: tr.table_columns_freeze_limit,
    }),
    [
      tr.table_columns,
      tr.table_columns_freeze,
      tr.table_columns_freeze_limit,
      tr.table_columns_frozen,
      tr.table_columns_unfreeze,
    ],
  );

  const handleRowClick = useCallback(
    (patient: PatientSummary) => onOpenPatient(patient.id),
    [onOpenPatient],
  );

  const emptyStateNode = useMemo(
    () => <span className="text-sm text-muted-foreground">{emptyLabel}</span>,
    [emptyLabel],
  );

  const footerNode = useMemo(
    () => (
      <div className="flex items-center justify-between">
        <span className="tabular-nums">
          {formatPluralCount(
            lang,
            totalCount,
            {
              one: t.patients_list_count_one,
              few: t.patients_list_count_few,
              many: t.patients_list_count_many,
            },
            {
              count:
                filteredCount === totalCount
                  ? `${totalCount}`
                  : `${filteredCount} / ${totalCount}`,
            },
          )}
        </span>
      </div>
    ),
    [
      filteredCount,
      lang,
      t.patients_list_count_few,
      t.patients_list_count_many,
      t.patients_list_count_one,
      totalCount,
    ],
  );

  return (
    <SplitView
      active={detailOpen}
      viewMode={viewMode}
      onClose={onCloseDetail}
      pane={detailOpen ? <PatientsDetailSheetPane {...detailPaneConfig} /> : null}
    >
      <DataTable
        rows={rows}
        columns={columns}
        hiddenColumns={hiddenColumns}
        sort={sortStack}
        onSortChange={onSortChange}
        onColumnFreezeChange={handleColumnFreezeChange}
        isColumnFreezeDisabled={isColumnFreezeDisabled}
        columnHeaderContextMenuLabels={columnHeaderContextMenuLabels}
        density={density}
        rowId={getPatientRowId}
        renderRowDetail={renderRowDetail}
        activeRowId={selectedId}
        onRowClick={handleRowClick}
        loading={loading}
        emptyState={emptyStateNode}
        className={
          viewMode === "split" && detailOpen
            ? "min-h-[400px] rounded-none border-0 shadow-none"
            : "rounded-none border-0 shadow-none"
        }
        footer={footerNode}
      />
    </SplitView>
  );
});
