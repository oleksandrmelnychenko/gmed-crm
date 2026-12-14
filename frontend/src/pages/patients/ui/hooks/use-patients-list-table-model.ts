import { useMemo } from "react";

import { applyFilters } from "@/components/data-table/filter-logic";
import { buildSearchIndex, searchWithIndex } from "@/components/data-table/search";
import { applySort } from "@/components/data-table/sort-logic";
import type { ColumnDef, FilterPredicate, SortStack } from "@/components/data-table/types";
import { useLang } from "@/lib/i18n";

import {
  derivePatientDynamicOptions,
  getPatientColumnAccessors,
  type PatientRowExpansion,
  usePatientColumnLabels,
} from "../patients-columns";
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
  const { lang } = useLang();
  const { buildPatientColumns } = usePatientColumnLabels();

  const dynamicOptions = useMemo(
    () => derivePatientDynamicOptions(patients, lang),
    [lang, patients],
  );

  const baseColumns = useMemo(
    () =>
      buildPatientColumns(tr, patients, {
        showBalance: canViewFinancialBalance,
        expansion,
        dynamicOptions,
        lang,
      }),
    [buildPatientColumns, canViewFinancialBalance, dynamicOptions, expansion, lang, patients, tr],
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

  const { accessors, sortAccessors, searchAccessors } = useMemo(
    () => getPatientColumnAccessors(canViewFinancialBalance, lang),
    [canViewFinancialBalance, lang],
  );

  const filteredPatients = useMemo(
    () =>
      filterPredicates.length > 0
        ? applyFilters(patients, filterPredicates, { accessors })
        : patients,
    [accessors, filterPredicates, patients],
  );

  const trimmedSearch = deferredSearch.trim();
  const hasSearch = trimmedSearch.length > 0;

  const searchIndex = useMemo(
    () => (hasSearch ? buildSearchIndex(filteredPatients, { fields: searchAccessors }) : null),
    [filteredPatients, hasSearch, searchAccessors],
  );

  const searchedPatients = useMemo(
    () => (searchIndex ? searchWithIndex(searchIndex, trimmedSearch) : filteredPatients),
    [filteredPatients, searchIndex, trimmedSearch],
  );

  const sortedAndFilteredPatients = useMemo(
    () => applySort(searchedPatients, sortStack, { accessors: sortAccessors }),
    [searchedPatients, sortAccessors, sortStack],
  );

  return {
    columns,
    sortedAndFilteredPatients,
  };
}
