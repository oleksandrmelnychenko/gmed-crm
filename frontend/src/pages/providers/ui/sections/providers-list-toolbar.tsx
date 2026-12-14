import { memo } from "react";
import { Search, SlidersHorizontal } from "lucide-react";

import { ToolbarField } from "@/components/data-table/toolbar-field";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { selectClassName } from "../../appearance/providers-page-appearance";
import { useProvidersPageLanguageHelpers } from "../../model/providers-page-helpers";
import type {
  InsuranceProviderItem,
  ProviderFilters,
  ProviderPermissions,
  ProviderTaxonomyNode,
  SpecializationItem,
} from "../../model/types";
import { ProviderTaxonomyCascadeSelect } from "../provider-taxonomy-cascade-select";
import {
  InsuranceProviderMultiSelect,
  SpecializationMultiSelect,
} from "../shared/provider-filter-selects";

export const ProvidersListToolbar = memo(function ProvidersListToolbar({
  filters,
  permissions,
  taxonomyNodes,
  specializations,
  insuranceProviders,
  filterAttributeKeys,
  filterAttributeValueOptions,
  mobileFiltersOpen,
  onToggleMobileFilters,
  onSearchChange,
  onProviderTypeChange,
  onTaxonomyNodeChange,
  onTaxonomyAttributeKeyChange,
  onServerFilterChange,
}: {
  filters: ProviderFilters;
  permissions: ProviderPermissions;
  taxonomyNodes: ProviderTaxonomyNode[];
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  filterAttributeKeys: string[];
  filterAttributeValueOptions: string[];
  mobileFiltersOpen: boolean;
  onToggleMobileFilters: () => void;
  onSearchChange: (value: string) => void;
  onProviderTypeChange: (nextType: string) => void;
  onTaxonomyNodeChange: (nextValue: string) => void;
  onTaxonomyAttributeKeyChange: (nextKey: string) => void;
  onServerFilterChange: (key: keyof ProviderFilters, value: string, queryKey: string) => void;
}) {
  const { taxonomyAttributeLabel } = useProvidersPageLanguageHelpers();
  const { t, lang } = useLang();

  return (
    <div className="relative z-30 grid grid-cols-2 items-end gap-2 border-b border-border/70 bg-card p-2.5 sm:flex sm:flex-wrap sm:gap-1.5 sm:px-3 sm:py-2">
      <ToolbarField label={t.common_search} className="col-span-2 w-full sm:col-auto sm:w-[220px]">
        <div className="relative">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={filters.search}
            data-readonly="exempt"
            onChange={(event) => onSearchChange(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                onSearchChange("");
                (event.target as HTMLInputElement).blur();
              }
            }}
            placeholder={t.common_search}
            className="h-10 w-full rounded-md bg-field pl-8 text-base sm:h-8 lg:text-xs pointer-coarse:text-base"
          />
        </div>
      </ToolbarField>

      <ToolbarField label={t.providers_type} className="w-full sm:w-auto">
        <NativeComboboxSelect
          value={filters.providerType}
          data-readonly="exempt"
          onChange={(event) => onProviderTypeChange(event.target.value)}
          disabled={permissions.forceNonMedical}
          className={cn(selectClassName, "h-10 w-full rounded-md bg-field text-xs sm:h-8 sm:w-[170px]")}
        >
          <option value="">{t.providers_all}</option>
          <option value="medical">{t.providers_type_medical}</option>
          <option value="non_medical">{t.providers_type_non_medical}</option>
        </NativeComboboxSelect>
      </ToolbarField>

      <ToolbarField label={t.providers_category} className="w-full sm:w-[200px]">
        <div>
          <ProviderTaxonomyCascadeSelect
            value={filters.taxonomyNodeId}
            data-readonly="exempt"
            nodes={taxonomyNodes}
            providerType={
              permissions.forceNonMedical
                ? "non_medical"
                : filters.providerType === "medical" || filters.providerType === "non_medical"
                  ? filters.providerType
                  : ""
            }
            mode="any"
            placeholder={t.providers_category}
            allLabel={t.providers_all}
            containerClassName="w-full"
            selectClassName={cn(selectClassName, "h-10 w-full rounded-md bg-field text-xs sm:h-8")}
            onChange={onTaxonomyNodeChange}
          />
        </div>
      </ToolbarField>

      <Button
        type="button"
        variant={mobileFiltersOpen ? "secondary" : "outline"}
        className="col-span-2 h-10 w-full justify-center sm:hidden"
        aria-expanded={mobileFiltersOpen}
        onClick={onToggleMobileFilters}
      >
        <SlidersHorizontal className="size-4" />
        {t.table_filter}
      </Button>

      <div
        className={cn(
          "col-span-2 grid grid-cols-2 gap-2 max-sm:[&_input]:h-10 max-sm:[&_input]:w-full max-sm:[&_label]:w-full max-sm:[&_select]:h-10 max-sm:[&_select]:w-full sm:contents",
          !mobileFiltersOpen && "hidden sm:contents",
        )}
      >
        {filterAttributeKeys.length > 0 ? (
          <>
            <ToolbarField label={t.table_filter}>
              <NativeComboboxSelect
                value={filters.taxonomyAttributeKey}
                data-readonly="exempt"
                onChange={(event) => onTaxonomyAttributeKeyChange(event.target.value)}
                className={cn(selectClassName, "h-8 rounded-md w-[168px] bg-field text-xs")}
              >
                <option value="">{t.table_filter}</option>
                {filterAttributeKeys.map((key) => (
                  <option key={key} value={key}>
                    {taxonomyAttributeLabel(key, lang)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ToolbarField>
            {filterAttributeValueOptions.length > 0 ? (
              <ToolbarField label={t.common_value}>
                <NativeComboboxSelect
                  value={filters.taxonomyAttributeValue}
                  data-readonly="exempt"
                  onChange={(event) =>
                    onServerFilterChange("taxonomyAttributeValue", event.target.value, "attr_value")
                  }
                  disabled={!filters.taxonomyAttributeKey}
                  className={cn(selectClassName, "h-8 rounded-md w-[190px] bg-field text-xs")}
                >
                  <option value="">{t.providers_all}</option>
                  {filterAttributeValueOptions.map((value) => (
                    <option key={value} value={value}>
                      {value}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>
            ) : (
              <ToolbarField label={t.common_value}>
                <Input
                  value={filters.taxonomyAttributeValue}
                  data-readonly="exempt"
                  onChange={(event) =>
                    onServerFilterChange("taxonomyAttributeValue", event.target.value, "attr_value")
                  }
                  disabled={!filters.taxonomyAttributeKey}
                  placeholder={t.common_value}
                  className="h-8 w-full rounded-md bg-field text-base sm:w-[160px] lg:text-xs pointer-coarse:text-base"
                />
              </ToolbarField>
            )}
          </>
        ) : null}

        <ToolbarField label={t.users_status}>
          <NativeComboboxSelect
            value={filters.activeOnly}
            data-readonly="exempt"
            onChange={(event) => onServerFilterChange("activeOnly", event.target.value, "active")}
            className={cn(selectClassName, "h-8 rounded-md w-[140px] bg-field text-xs")}
          >
            <option value="">{t.providers_all}</option>
            <option value="true">{t.common_active}</option>
            <option value="false">{t.common_inactive}</option>
          </NativeComboboxSelect>
        </ToolbarField>

        <ToolbarField label={t.providers_contract}>
          <NativeComboboxSelect
            value={filters.hasContract}
            data-readonly="exempt"
            onChange={(event) => onServerFilterChange("hasContract", event.target.value, "contract")}
            className={cn(selectClassName, "h-8 rounded-md w-[160px] bg-field text-xs")}
          >
            <option value="">{t.providers_contract}</option>
            <option value="true">{t.providers_contract_with}</option>
            <option value="false">{t.providers_contract_without}</option>
          </NativeComboboxSelect>
        </ToolbarField>

        <ToolbarField label={t.providers_internal_rating}>
          <NativeComboboxSelect
            value={filters.internalRatingGte}
            data-readonly="exempt"
            onChange={(event) =>
              onServerFilterChange("internalRatingGte", event.target.value, "internal_rating")
            }
            className={cn(selectClassName, "h-8 rounded-md w-[148px] bg-field text-xs")}
          >
            <option value="">{t.providers_internal_rating}</option>
            <option value="5">5+</option>
            <option value="4">4+</option>
            <option value="3">3+</option>
            <option value="2">2+</option>
          </NativeComboboxSelect>
        </ToolbarField>

        {permissions.forceNonMedical || filters.providerType === "non_medical" ? null : (
          <>
            <ToolbarField label={t.providers_fachbereich} className="w-[180px]">
              <div>
                <SpecializationMultiSelect
                  value={filters.specializations}
                  data-readonly="exempt"
                  items={specializations}
                  placeholder={t.providers_fachbereich}
                  compact
                  onChange={(nextValue) =>
                    onServerFilterChange("specializations", nextValue, "specializations")
                  }
                />
              </div>
            </ToolbarField>
            <ToolbarField label={t.patients_insurance_type} className="w-[180px]">
              <div>
                <InsuranceProviderMultiSelect
                  value={filters.insuranceProvider}
                  data-readonly="exempt"
                  items={insuranceProviders}
                  compact
                  onChange={(nextValue) =>
                    onServerFilterChange("insuranceProvider", nextValue, "insurance")
                  }
                />
              </div>
            </ToolbarField>
          </>
        )}
      </div>
    </div>
  );
});
