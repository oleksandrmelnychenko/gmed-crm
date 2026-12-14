import { useMemo } from "react";
import { Search, X } from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { StatusBadge } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { resolveInterpreterAssignmentEligibility } from "@/pages/interpreters.model";

import type { StaffPageCopy } from "../../model/copy";
import {
  assignmentEligibilityLabel,
  assignmentEligibilityTone,
  staffContractTypeLabel,
  staffEmploymentKindLabel,
  staffRoleBadgeClass,
  staffRoleLabel,
  staffStatusLabel,
  text,
} from "../../model/profile-mapper";
import type { InterpreterRecord } from "../../model/types";

export type InterpretersTableSectionProps = {
  items: InterpreterRecord[];
  loading: boolean;
  selectedId: string;
  onSelect: (id: string) => void;
  search: string;
  deferredSearch: string;
  onSearchChange: (value: string) => void;
  statusFilter: string;
  onStatusFilterChange: (value: string) => void;
  contractFilter: string;
  onContractFilterChange: (value: string) => void;
  copy: StaffPageCopy;
};

export function InterpretersTableSection({
  items,
  loading,
  selectedId,
  onSelect,
  search,
  deferredSearch,
  onSearchChange,
  statusFilter,
  onStatusFilterChange,
  contractFilter,
  onContractFilterChange,
  copy,
}: InterpretersTableSectionProps) {
  const { t } = useLang();

  const filtersActive =
    search.trim() !== "" || statusFilter !== "" || contractFilter !== "";

  const employeesPagination = useDataTablePagination(
    items,
    `${deferredSearch}\u0000${statusFilter}\u0000${contractFilter}`,
  );

  const employeeColumns = useMemo<ColumnDef<InterpreterRecord>[]>(
    () => [
      {
        id: "name",
        label: copy.name,
        accessor: (employee) => employee.name,
        sortable: true,
        width: 260,
        render: (employee) => (
          <span className="block truncate font-mono text-xs text-foreground">
            {employee.name}
          </span>
        ),
      },
      {
        id: "email",
        label: copy.email,
        accessor: (employee) => employee.email,
        sortable: true,
        width: 240,
        render: (employee) =>
          employee.email ? (
            <span className="inline-flex max-w-full truncate rounded-md border border-border/60 bg-muted/40 px-1.5 py-0.5 font-mono text-[11px] font-medium text-foreground">
              {employee.email}
            </span>
          ) : (
            <span className="truncate text-xs text-foreground">{copy.notSet}</span>
          ),
      },
      {
        id: "role",
        label: copy.role,
        accessor: (employee) => staffRoleLabel(employee.role, copy, t),
        sortable: true,
        width: 190,
        render: (employee) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px] font-medium",
              staffRoleBadgeClass(employee.role),
            )}
          >
            {staffRoleLabel(employee.role, copy, t)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: copy.status,
        accessor: (employee) => text(employee.profile.status),
        sortable: true,
        width: 150,
        render: (employee) => {
          const status = text(employee.profile.status);
          return (
            <Badge
              variant="outline"
              className={cn(
                "rounded-full font-mono text-[10px] font-medium",
                status === "active"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-border bg-muted/40 text-foreground",
              )}
            >
              {staffStatusLabel(status, copy)}
            </Badge>
          );
        },
      },
      {
        id: "assignment_eligibility",
        label: copy.assignmentEligibility,
        accessor: (employee) => {
          const eligibility = resolveInterpreterAssignmentEligibility(
            employee.profile,
            employee.profile_source,
          );
          return assignmentEligibilityLabel(eligibility.code, copy);
        },
        sortable: true,
        width: 210,
        render: (employee) => {
          const eligibility = resolveInterpreterAssignmentEligibility(
            employee.profile,
            employee.profile_source,
          );
          return (
            <div className="flex items-center gap-1">
              <StatusBadge tone={assignmentEligibilityTone(eligibility.code)}>
                {assignmentEligibilityLabel(eligibility.code, copy)}
              </StatusBadge>
              {eligibility.isStandalone && eligibility.code === "avv_missing" ? (
                <StatusBadge tone="neutral">
                  {copy.eligibility.standaloneOnly}
                </StatusBadge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "contract_type",
        label: copy.contractType,
        accessor: (employee) => text(employee.profile.contractType),
        sortable: true,
        width: 170,
        render: (employee) => (
          <span className="text-xs text-foreground">
            {staffContractTypeLabel(text(employee.profile.contractType), copy)}
          </span>
        ),
      },
      {
        id: "employment_kind",
        label: copy.employmentKind,
        accessor: (employee) => text(employee.profile.employmentKind),
        sortable: true,
        width: 180,
        render: (employee) => (
          <span className="text-xs text-foreground">
            {staffEmploymentKindLabel(text(employee.profile.employmentKind), copy)}
          </span>
        ),
      },
      {
        id: "account",
        label: copy.userAccount,
        accessor: (employee) => employee.profile_source ?? "user",
        sortable: true,
        width: 180,
        render: (employee) => (
          <span className="text-xs text-foreground">
            {employee.profile_source === "standalone"
              ? copy.noUserAccount
              : copy.existsInUsers}
          </span>
        ),
      },
    ],
    [copy, t],
  );

  return (
    <DataTableSurface
      rows={employeesPagination.pagedRows}
      columns={employeeColumns}
      rowId={(employee) => employee.id}
      defaultDensity="compact"
      dictionary={t as unknown as Record<string, string>}
      activeRowId={selectedId || undefined}
      onRowClick={(employee) => onSelect(employee.id)}
      loading={loading}
      tableClassName="min-h-[440px]"
      toolbarClassName="flex-wrap"
      toolbarStart={
        <>
          <ToolbarField
            label={copy.search}
            className="w-full min-w-[200px] flex-1 sm:max-w-sm"
          >
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                className="h-10 w-full rounded-md bg-field pl-8 text-base lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
                value={search}
                onChange={(event) => onSearchChange(event.target.value)}
                placeholder={copy.search}
              />
            </div>
          </ToolbarField>
          <ToolbarField label={copy.status} className="w-full sm:w-auto">
            <NativeComboboxSelect
              className="h-10 w-full rounded-md bg-field text-base sm:w-[220px] lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
              value={statusFilter || "__all__"}
              onChange={(event) =>
                onStatusFilterChange(
                  event.target.value === "__all__" ? "" : event.target.value,
                )
              }
            >
              <option value="__all__">{copy.allStatuses}</option>
              <option value="active">{copy.statuses.active}</option>
              <option value="vacation">{copy.statuses.vacation}</option>
              <option value="sick">{copy.statuses.sick}</option>
              <option value="training">{copy.statuses.training}</option>
              <option value="blocked">{copy.statuses.blocked}</option>
              <option value="terminated">{copy.statuses.terminated}</option>
            </NativeComboboxSelect>
          </ToolbarField>
          <ToolbarField label={copy.contractType} className="w-full sm:w-auto">
            <NativeComboboxSelect
              className="h-10 w-full rounded-md bg-field text-base sm:w-[220px] lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
              value={contractFilter || "__all__"}
              onChange={(event) =>
                onContractFilterChange(
                  event.target.value === "__all__" ? "" : event.target.value,
                )
              }
            >
              <option value="__all__">{copy.allContractTypes}</option>
              <option value="employee">{copy.contractTypes.employee}</option>
              <option value="freelancer">{copy.contractTypes.freelancer}</option>
              <option value="hourly">{copy.contractTypes.hourly}</option>
            </NativeComboboxSelect>
          </ToolbarField>
          {filtersActive ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="min-h-10 rounded-lg gap-1 text-[12.5px] text-muted-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={() => {
                onSearchChange("");
                onStatusFilterChange("");
                onContractFilterChange("");
              }}
            >
              <X className="size-3.5" />
              {copy.clearFilters}
            </Button>
          ) : null}
        </>
      }
      toolbarAfter={
        <DataTablePager
          pageIndex={employeesPagination.pageIndex}
          pageSize={employeesPagination.pageSize}
          totalPages={employeesPagination.totalPages}
          totalRows={employeesPagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={employeesPagination.onPageChange}
        />
      }
      emptyState={
        <div className="px-4 py-8 text-center text-sm text-muted-foreground">
          {copy.noEmployees}
        </div>
      }
    />
  );
}
