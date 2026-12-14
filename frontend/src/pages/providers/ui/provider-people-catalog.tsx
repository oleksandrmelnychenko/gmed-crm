import { memo, useCallback, useMemo, useState } from "react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type {
  ProviderPeopleFilters,
  ProviderPeoplePatientOption,
  ProviderPeopleRow,
} from "../model/people-types";
import type {
  InsuranceProviderItem,
  ProviderStaffRoleItem,
  ProviderSummary,
  ProviderTaxonomyNode,
  SpecializationItem,
} from "../model/types";
import { MobilePeopleCards } from "./people-catalog/mobile-people-cards";
import { ErrorBanner, PeoplePager } from "./people-catalog/people-cells";
import {
  PeopleExpandedDoctorsContext,
  buildPeopleColumns,
} from "./people-catalog/people-columns";
import { FiltersBar } from "./people-catalog/people-filters-bar";
import {
  PROVIDER_PEOPLE_PAGE_SIZE,
  catalogRowIdentity,
  deriveProviderOptions,
  groupProviderPeopleRows,
  localizedFallback,
  providerCatalogLabel,
  providerOptionsFromProviders,
  providerPeopleShortCodes,
  uiLabel,
  type ProviderPeopleCatalogRow,
} from "./people-catalog/people-helpers";

export { groupProviderPeopleRows, providerPeopleShortCodes } from "./people-catalog/people-helpers";

type ProviderPeopleCatalogProps = {
  className?: string;
  error?: string | null;
  forceNonMedical?: boolean;
  filters: ProviderPeopleFilters;
  loading?: boolean;
  insuranceProviders?: readonly InsuranceProviderItem[];
  patients?: readonly ProviderPeoplePatientOption[];
  providers?: readonly ProviderSummary[];
  taxonomyNodes?: readonly ProviderTaxonomyNode[];
  rows: readonly ProviderPeopleRow[];
  specializations?: readonly SpecializationItem[];
  staffRoles?: readonly ProviderStaffRoleItem[];
  onFiltersChange: (filters: ProviderPeopleFilters) => void;
  onOpenPerson: (personId: string, row: ProviderPeopleRow) => void;
  onOpenProvider: (providerId: string, row: ProviderPeopleRow) => void;
  onResetFilters?: () => void;
  onRetry?: () => void;
};

const DEFAULT_HIDDEN_COLUMNS = ["gender", "contacts", "last_interaction_at"];
const DEFAULT_FROZEN_COLUMNS = ["person_code", "person"];
const EMPTY_PATIENT_OPTIONS: readonly ProviderPeoplePatientOption[] = [];
const EMPTY_PROVIDER_OPTIONS: readonly ProviderSummary[] = [];
const EMPTY_TAXONOMY_NODES: readonly ProviderTaxonomyNode[] = [];
const EMPTY_SPECIALIZATION_OPTIONS: readonly SpecializationItem[] = [];
const EMPTY_INSURANCE_PROVIDER_OPTIONS: readonly InsuranceProviderItem[] = [];
const EMPTY_STAFF_ROLE_OPTIONS: readonly ProviderStaffRoleItem[] = [];

const LANGUAGE_HELPERS = {
  buildPeopleColumns,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}

const peopleCatalogRowId = (row: ProviderPeopleCatalogRow) =>
  row.isProviderChild
    ? `child:${row.person_type}:${row.person_id}:${row.provider_id}`
    : `${row.person_type}:${row.shared_identity_id ?? row.person_id}`;

export const ProviderPeopleCatalog = memo(function ProviderPeopleCatalog(
  props: ProviderPeopleCatalogProps,
) {
  const {
    className,
    error,
    filters,
    rows,
    onFiltersChange,
    onOpenPerson,
    onOpenProvider,
    onResetFilters,
    onRetry,
  } = props;
  const forceNonMedical = props.forceNonMedical ?? false;
  const insuranceProviders = props.insuranceProviders ?? EMPTY_INSURANCE_PROVIDER_OPTIONS;
  const loading = props.loading ?? false;
  const patients = props.patients ?? EMPTY_PATIENT_OPTIONS;
  const providers = props.providers ?? EMPTY_PROVIDER_OPTIONS;
  const taxonomyNodes = props.taxonomyNodes ?? EMPTY_TAXONOMY_NODES;
  const specializations = props.specializations ?? EMPTY_SPECIALIZATION_OPTIONS;
  const staffRoles = props.staffRoles ?? EMPTY_STAFF_ROLE_OPTIONS;

  const { buildPeopleColumns: buildBoundPeopleColumns } = useLanguageHelpers();
  const { lang, t } = useLang();
  const labels = t as unknown as Record<string, string>;
  const uiText = t.uiText as Record<string, string>;
  const groupedRows = useMemo(
    () => groupProviderPeopleRows(rows, !filters.providerId),
    [filters.providerId, rows],
  );
  const providerOptions = useMemo(() => {
    const options = providerOptionsFromProviders(providers);
    return options.length > 0 ? options : deriveProviderOptions(rows);
  }, [providers, rows]);
  const [expandedDoctors, setExpandedDoctors] = useState<ReadonlySet<string>>(() => new Set());
  const paginationResetKey = JSON.stringify(filters);
  const [paginationState, setPaginationState] = useState(() => ({
    pageIndex: 0,
    resetKey: paginationResetKey,
  }));
  const pageIndex =
    paginationState.resetKey === paginationResetKey
      ? paginationState.pageIndex
      : 0;
  const totalPages = Math.max(1, Math.ceil(groupedRows.length / PROVIDER_PEOPLE_PAGE_SIZE));
  const safePageIndex = Math.min(pageIndex, totalPages - 1);
  const pageStart = safePageIndex * PROVIDER_PEOPLE_PAGE_SIZE;
  const pagedRows = useMemo(
    () => groupedRows.slice(pageStart, pageStart + PROVIDER_PEOPLE_PAGE_SIZE),
    [groupedRows, pageStart],
  );
  const handlePageChange = useCallback(
    (nextPageIndex: number) => {
      setPaginationState({ pageIndex: nextPageIndex, resetKey: paginationResetKey });
    },
    [paginationResetKey],
  );
  const toggleExpandedDoctor = useCallback((row: ProviderPeopleCatalogRow) => {
    const identity = catalogRowIdentity(row);
    setExpandedDoctors((current) => {
      const next = new Set(current);
      if (next.has(identity)) next.delete(identity);
      else next.add(identity);
      return next;
    });
  }, []);
  const expandRow = useCallback(
    (row: ProviderPeopleCatalogRow) => {
      if (
        row.isProviderChild ||
        row.providerRows.length <= 1 ||
        !expandedDoctors.has(catalogRowIdentity(row))
      ) {
        return null;
      }
      return row.providerRows.map((providerRow) => ({
        ...providerRow,
        providerRows: [providerRow],
        isProviderChild: true,
      }));
    },
    [expandedDoctors],
  );
  const personCodes = useMemo(
    () => providerPeopleShortCodes(rows.map((row) => row.person_id)),
    [rows],
  );
  const columns = useMemo(
    () =>
      buildBoundPeopleColumns(
        labels,
        uiText,
        lang,
        forceNonMedical,
        onOpenProvider,
        undefined,
        toggleExpandedDoctor,
        personCodes,
      ),
    [
      buildBoundPeopleColumns,
      forceNonMedical,
      labels,
      lang,
      onOpenProvider,
      personCodes,
      toggleExpandedDoctor,
      uiText,
    ],
  );
  const countLabelText = uiLabel(
    uiText,
    "providers_people_count",
    localizedFallback(lang, "Personen", "людей"),
  );
  const groupLabels = useMemo(
    () => ({
      activity: uiLabel(uiText, "providers_activity_items", localizedFallback(lang, "Aktivität", "Активность")),
      clinical: labels.providers_fachbereich ?? localizedFallback(lang, "Fachbereich", "Специализация"),
      contact: uiLabel(uiText, "providers_contacts", localizedFallback(lang, "Kontakte", "Контакты")),
      identity: uiLabel(uiText, "providers_people_person", localizedFallback(lang, "Person", "Человек")),
      provider: providerCatalogLabel(labels, lang, forceNonMedical),
    }),
    [forceNonMedical, labels, lang, uiText],
  );
  const handleRowClick = useCallback(
    (row: ProviderPeopleCatalogRow) => {
      if (row.isProviderChild) {
        onOpenProvider(row.provider_id, row);
        return;
      }
      const providerRow = row.providerRows[0] ?? row;
      onOpenPerson(providerRow.person_id, providerRow);
    },
    [onOpenPerson, onOpenProvider],
  );
  const renderFooter = useCallback(
    ({ visibleRows, totalCount }: { visibleRows: readonly ProviderPeopleCatalogRow[]; totalCount: number }) => (
      <span className="tabular-nums">
        {visibleRows.length === totalCount
          ? `${totalCount} ${countLabelText}`
          : `${visibleRows.length} / ${totalCount} ${countLabelText}`}
      </span>
    ),
    [countLabelText],
  );

  return (
    <section className={cn("space-y-3", className)}>
      <div className="md:hidden">
        <FiltersBar
          forceNonMedical={forceNonMedical}
          filters={filters}
          insuranceProviders={insuranceProviders}
          lang={lang}
          labels={labels}
          patients={patients}
          providerOptions={providerOptions}
          providers={providers}
          taxonomyNodes={taxonomyNodes}
          specializations={specializations}
          staffRoles={staffRoles}
          uiText={uiText}
          onFiltersChange={onFiltersChange}
          onResetFilters={onResetFilters}
        />
      </div>

      {error && !loading ? <ErrorBanner error={error} lang={lang} labels={labels} onRetry={onRetry} /> : null}

      {groupedRows.length > PROVIDER_PEOPLE_PAGE_SIZE ? (
        <div className="overflow-hidden rounded-lg md:hidden">
          <PeoplePager
            pageIndex={safePageIndex}
            totalPages={totalPages}
            totalRows={groupedRows.length}
            labels={labels}
            onPageChange={handlePageChange}
          />
        </div>
      ) : null}

      <div className="hidden overflow-hidden rounded-lg bg-card md:block">
        <PeopleExpandedDoctorsContext.Provider value={expandedDoctors}>
          <DataTableSurface
            rows={pagedRows}
            columns={columns}
            toolbarStart={
              <FiltersBar
                variant="toolbar"
                forceNonMedical={forceNonMedical}
                filters={filters}
                insuranceProviders={insuranceProviders}
                lang={lang}
                labels={labels}
                patients={patients}
                providerOptions={providerOptions}
                providers={providers}
                taxonomyNodes={taxonomyNodes}
                specializations={specializations}
                staffRoles={staffRoles}
                uiText={uiText}
                onFiltersChange={onFiltersChange}
                onResetFilters={onResetFilters}
              />
            }
            toolbarAfter={
              groupedRows.length > PROVIDER_PEOPLE_PAGE_SIZE ? (
                <PeoplePager
                  pageIndex={safePageIndex}
                  totalPages={totalPages}
                  totalRows={groupedRows.length}
                  labels={labels}
                  onPageChange={handlePageChange}
                />
              ) : null
            }
            defaultDensity="compact"
            defaultFrozenColumns={DEFAULT_FROZEN_COLUMNS}
            defaultHiddenColumns={DEFAULT_HIDDEN_COLUMNS}
            dictionary={labels}
            emptyState={labels.common_no_results ?? localizedFallback(lang, "Keine Ergebnisse", "Нет результатов")}
            footer={renderFooter}
            groupLabels={groupLabels}
            loading={loading}
            maxFrozenColumns={2}
            expandRow={expandRow}
            onRowClick={handleRowClick}
            rowId={peopleCatalogRowId}
            storageKey="provider-people-catalog"
            surfaceClassName="rounded-none border-0 shadow-none"
            tableClassName="min-h-[360px]"
          />
        </PeopleExpandedDoctorsContext.Provider>
      </div>

      <MobilePeopleCards
        forceNonMedical={forceNonMedical}
        labels={labels}
        lang={lang}
        loading={loading}
        rows={pagedRows}
        uiText={uiText}
        onOpenPerson={onOpenPerson}
        onOpenProvider={onOpenProvider}
      />
    </section>
  );
});
