import { useMemo, type SetStateAction } from "react";
import { Files, Plus, Search, X } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Banner as ShellBanner } from "@/components/record-workspace/recipes";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { inputClass as shellInputClassName } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { contractStatusClassName } from "../../appearance/status-appearance";
import {
  CONTRACT_STATUSES,
  DEFAULT_CONTRACT_FILTERS,
  formatDate,
  formatDateTime,
  patientOptionLabel,
} from "../../model/contracts-model";
import {
  selectClassName,
  useContractTablePagination,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type { ContractFilters, ContractItem, PatientOption } from "../../model/types";
import { ContractsPager, EmptyState } from "../shared/contracts-primitives";

export function ContractsListSection({
  contracts,
  contractFilters,
  contractsLoading,
  contractsError,
  selectedContractId,
  patients,
  canCreateContract,
  urlPatientId,
  lang,
  locale,
  t,
  text,
  contractStatusLabel,
  onFiltersChange,
  onSyncPatientQuery,
  onOpenContract,
  onOpenCreateContract,
}: {
  contracts: ContractItem[];
  contractFilters: ContractFilters;
  contractsLoading: boolean;
  contractsError: string | null;
  selectedContractId: string;
  patients: PatientOption[];
  canCreateContract: boolean;
  urlPatientId: string;
  lang: "de" | "ru";
  locale: string;
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  contractStatusLabel: (status: string) => string;
  onFiltersChange: (nextValue: SetStateAction<ContractFilters>) => void;
  onSyncPatientQuery: (patientId: string) => void;
  onOpenContract: (contractId: string) => void;
  onOpenCreateContract: () => void;
}) {
  const pagination = useContractTablePagination(
    contracts,
    JSON.stringify(contractFilters),
  );

  const columns = useMemo<ColumnDef<ContractItem>[]>(
    () => [
      {
        id: "contract_number",
        label: t.contracts_framework,
        accessor: (row) => row.contract_number,
        sortable: true,
        required: true,
        width: 220,
        render: (row) => <span className="font-mono text-xs">{row.contract_number}</span>,
      },
      {
        id: "patient_name",
        label: t.contracts_patient,
        accessor: (row) => row.patient_name,
        sortable: true,
        required: true,
        width: 300,
        render: (row) => <span className="font-mono text-xs">{row.patient_name}</span>,
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 150,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", contractStatusClassName(row.status))}>
            {contractStatusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "signed_at",
        label: t.contracts_signed_at,
        accessor: (row) => row.signed_at ?? "",
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.signed_at, locale, t.common_not_set),
      },
      {
        id: "terminated_at",
        label: lang === "de" ? "Gekündigt am" : "Расторгнут",
        accessor: (row) => row.terminated_at ?? "",
        sortable: true,
        width: 180,
        render: (row) =>
          row.terminated_at ? (
            <span title={row.termination_reason ?? undefined}>
              {formatDate(row.terminated_at, locale, t.common_not_set)}
            </span>
          ) : (
            <span className="text-muted-foreground">—</span>
          ),
      },
      {
        id: "updated_at",
        label: text.updatedAt,
        accessor: (row) => row.updated_at,
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.updated_at, locale, t.common_not_set),
      },
    ],
    [
      contractStatusLabel,
      lang,
      locale,
      t.common_not_set,
      t.contracts_framework,
      t.contracts_patient,
      t.contracts_signed_at,
      t.users_status,
      text.updatedAt,
    ],
  );

  return (
    <section>
      {contractsError ? (
        <div className="mb-3">
          <ShellBanner tone="error">{contractsError}</ShellBanner>
        </div>
      ) : null}

      <DataTableSurface
        rows={pagination.pagedRows}
        columns={columns}
        rowId={(row) => row.id}
        defaultDensity="compact"
        mobilePrimaryColumnId="contract_number"
        mobileDetailColumnIds={["patient_name", "status", "signed_at", "terminated_at", "updated_at"]}
        dictionary={t as unknown as Record<string, string>}
        loading={contractsLoading}
        activeRowId={selectedContractId || null}
        onRowClick={(row) => onOpenContract(row.id)}
        toolbarStart={
          <>
            <h2 className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={Files}>{text.contractsTab}</SectionHeading>
            </h2>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[220px] sm:max-w-sm">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  type="search"
                  aria-label={`${text.contractsTab} ${t.common_search}`}
                  value={contractFilters.search}
                  data-readonly="exempt"
                  onChange={(event) =>
                    onFiltersChange((current) => ({ ...current, search: event.target.value }))
                  }
                  className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                  placeholder={t.common_search}
                />
              </div>
            </ToolbarField>
            <ToolbarField label={t.contracts_patient} className="w-full sm:w-auto">
              <NativeComboboxSelect
                value={contractFilters.patientId || "__all__"}
                onChange={(event) => {
                  const patientId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                  onFiltersChange((current) => ({ ...current, patientId }));
                  onSyncPatientQuery(patientId);
                }}
                className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[240px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
              >
                <option value="__all__">
                  {t.revenue_filter_all_patients}
                </option>
                {patients.map((patient) => (
                  <option key={patient.id} value={patient.id}>
                    {patientOptionLabel(patient)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ToolbarField>
            <ToolbarField label={t.users_status} className="w-full sm:w-auto">
              <NativeComboboxSelect
                value={contractFilters.status || "__all__"}
                onChange={(event) =>
                  onFiltersChange((current) => ({
                    ...current,
                    status:
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "",
                  }))
                }
                className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[170px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
              >
                <option value="__all__">{t.providers_all}</option>
                {CONTRACT_STATUSES.map((status) => (
                  <option key={status} value={status}>
                    {contractStatusLabel(status)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ToolbarField>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={() => {
                onFiltersChange({
                  ...DEFAULT_CONTRACT_FILTERS,
                  patientId: urlPatientId,
                });
              }}
            >
              <X className="size-3.5" />
              {t.access_reset}
            </Button>
          </>
        }
        toolbarAfter={
          <ContractsPager
            pageIndex={pagination.pageIndex}
            totalPages={pagination.totalPages}
            totalRows={pagination.totalRows}
            onPageChange={pagination.onPageChange}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
          />
        }
        emptyState={
          <EmptyState
            title={t.common_not_set}
            description={t.contracts_subtitle}
            action={
              canCreateContract ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5"
                  onClick={onOpenCreateContract}
                >
                  <Plus className="size-4" />
                  {text.createContract}
                </Button>
              ) : null
            }
          />
        }
      />
    </section>
  );
}
