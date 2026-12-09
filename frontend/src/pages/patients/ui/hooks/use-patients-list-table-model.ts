import { useMemo } from "react";

import { applyFilters } from "@/components/data-table/filter-logic";
import { buildSearchIndex, searchWithIndex } from "@/components/data-table/search";
import { applySort } from "@/components/data-table/sort-logic";
import type { ColumnDef, FilterPredicate, SortStack } from "@/components/data-table/types";

import { type PatientRowExpansion, usePatientColumnLabels } from "../patients-columns";
import type { PatientSummary } from "../../model/list-model";

type UsePatientsListTableModelArgs = {
  canViewFinancialBalance: boolean;
  deferredSearch: string;
  expansion?: PatientRowExpansion;
  filterPredicates: FilterPredicate[];
  frozenColumns: string[];
  patients: PatientSummary[];
  sortStack: SortStack;
  tr: Record<string, string>;
};

type PatientsMetrics = {
  active: number;
  privateCount: number;
  selfPay: number;
  total: number;
};

export function usePatientsListTableModel({
  canViewFinancialBalance,
  deferredSearch,
  expansion,
  filterPredicates,
  frozenColumns,
  patients,
  sortStack,
  tr,
}: UsePatientsListTableModelArgs) {
  const { buildPatientColumns } = usePatientColumnLabels();
  const metrics = useMemo<PatientsMetrics>(() => {
    return patients.reduce(
      (acc, patient) => {
        acc.total += 1;
        if (patient.is_active) acc.active += 1;
        if (patient.insurance_type === "private") acc.privateCount += 1;
        if (patient.insurance_type === "self_pay") acc.selfPay += 1;
        return acc;
      },
      { total: 0, active: 0, privateCount: 0, selfPay: 0 },
    );
  }, [patients]);

  const baseColumns = useMemo(
    () => buildPatientColumns(tr, patients, { showBalance: canViewFinancialBalance, expansion }),
    [canViewFinancialBalance, expansion, tr, patients],
  );

  const columns = useMemo(() => {
    const frozenSet = new Set(frozenColumns);
    return baseColumns.map((column) => {
      const nextPinned: ColumnDef<PatientSummary>["pinned"] = frozenSet.has(column.id)
        ? "left"
        : column.pinned === "right"
          ? "right"
          : undefined;
      if (column.pinned === nextPinned) return column;
      return { ...column, pinned: nextPinned };
    });
  }, [baseColumns, frozenColumns]);

  const accessors = useMemo(() => {
    const map: Record<string, ColumnDef<PatientSummary>["accessor"]> = {};
    for (const column of columns) {
      map[column.id] = column.accessor;
    }
    return map;
  }, [columns]);

  // A column may sort by another value than it filters by (the patient by name, without the title).
  const sortAccessors = useMemo(() => {
    const map: Record<string, ColumnDef<PatientSummary>["accessor"]> = {};
    for (const column of columns) {
      map[column.id] = column.sortAccessor ?? column.accessor;
    }
    return map;
  }, [columns]);

  const searchAccessors = useMemo(() => {
    const searchableAccessors: Array<ColumnDef<PatientSummary>["accessor"]> = [];
    for (const column of columns) {
      if (column.searchable) {
        searchableAccessors.push(column.accessor);
      }
    }
    return searchableAccessors;
  }, [columns]);

  const sortedAndFilteredPatients = useMemo(() => {
    const filtered = applyFilters(patients, filterPredicates, { accessors });
    const searched = deferredSearch.trim()
      ? searchWithIndex(buildSearchIndex(filtered, { fields: searchAccessors }), deferredSearch)
      : filtered;

    return applySort(searched, sortStack, { accessors: sortAccessors });
  }, [accessors, deferredSearch, filterPredicates, patients, searchAccessors, sortAccessors, sortStack]);

  return {
    columns,
    metrics,
    sortedAndFilteredPatients,
  };
}
