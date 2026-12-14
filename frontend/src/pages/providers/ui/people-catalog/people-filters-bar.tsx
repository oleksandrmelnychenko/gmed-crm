import { useMemo, type ReactNode } from "react";
import { RotateCcw, Search } from "lucide-react";

import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { useLanguageBound, type Lang } from "@/lib/i18n";
import { useProviderListLabels } from "../../model/list-model";
import {
  DEFAULT_PROVIDER_PEOPLE_FILTERS,
  type ProviderPeopleFilters,
  type ProviderPeoplePatientOption,
} from "../../model/people-types";
import { specializationLabelForItem } from "../../model/specialization-labels";
import type {
  InsuranceProviderItem,
  ProviderStaffRoleItem,
  ProviderSummary,
  ProviderTaxonomyNode,
  SpecializationItem,
} from "../../model/types";
import { ProviderTaxonomyCascadeSelect } from "../provider-taxonomy-cascade-select";
import {
  buildRoleOptions,
  contactPersonLabel,
  localizedFallback,
  patientOptionLabel,
  personTypeLabel,
  providerCatalogLabel,
  providerMatchesTaxonomy,
  uiLabel,
  type ProviderOption,
} from "./people-helpers";

const FILTERS_LANGUAGE_HELPERS = {
  buildRoleOptions,
};

function FieldLabel({ children }: { children: ReactNode }) {
  return (
    <span className="mb-0.5 flex h-4 min-w-0 items-center truncate text-[10px] font-medium leading-none text-muted-foreground">
      {children}
    </span>
  );
}

function SelectField(props: {
  children: ReactNode;
  disabled?: boolean;
  toolbar?: boolean;
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  const { children, disabled, label, value, onChange } = props;
  const toolbar = props.toolbar ?? false;
  return (
    <label className={toolbar ? "w-full min-w-0" : "min-w-0"}>
      <FieldLabel>{label}</FieldLabel>
      <NativeComboboxSelect
        value={value}
        onChange={(event) => onChange(event.target.value)}
        disabled={disabled}
        title={label}
        aria-label={label}
        className="h-8 w-full min-w-0 rounded-md border border-input bg-field px-2 py-1 text-xs text-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/25"
      >
        {children}
      </NativeComboboxSelect>
    </label>
  );
}

function TextFilterField(props: {
  toolbar?: boolean;
  label: string;
  placeholder: string;
  value: string;
  onChange: (value: string) => void;
}) {
  const { label, placeholder, value, onChange } = props;
  const toolbar = props.toolbar ?? false;
  return (
    <label className={toolbar ? "w-full min-w-0" : "min-w-0"}>
      <FieldLabel>{label}</FieldLabel>
      <Input
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        aria-label={label}
        className="h-8 rounded-md bg-field text-base lg:text-xs pointer-coarse:text-base"
      />
    </label>
  );
}

export function FiltersBar(props: {
  forceNonMedical?: boolean;
  filters: ProviderPeopleFilters;
  lang: Lang;
  labels: Record<string, string>;
  patients: readonly ProviderPeoplePatientOption[];
  providerOptions: ProviderOption[];
  providers: readonly ProviderSummary[];
  insuranceProviders: readonly InsuranceProviderItem[];
  taxonomyNodes: readonly ProviderTaxonomyNode[];
  specializations: readonly SpecializationItem[];
  staffRoles: readonly ProviderStaffRoleItem[];
  uiText: Record<string, string>;
  variant?: "grid" | "toolbar";
  onFiltersChange: (filters: ProviderPeopleFilters) => void;
  onResetFilters?: () => void;
}) {
  const {
    filters,
    lang,
    labels,
    patients,
    providerOptions,
    providers,
    insuranceProviders,
    taxonomyNodes,
    specializations,
    staffRoles,
    uiText,
    onFiltersChange,
    onResetFilters,
  } = props;
  const forceNonMedical = props.forceNonMedical ?? false;
  const variant = props.variant ?? "grid";
  const { buildRoleOptions: buildBoundRoleOptions } = useLanguageBound(
    FILTERS_LANGUAGE_HELPERS,
  );
  const { providerTypeLabel } = useProviderListLabels();
  const allLabel = labels.providers_all ?? localizedFallback(lang, "Alle", "Все");
  const effectiveProviderType: ProviderPeopleFilters["providerType"] = forceNonMedical
    ? "non_medical"
    : filters.providerType;
  const providerLabel = providerCatalogLabel(labels, lang, forceNonMedical);
  const roleOptions = buildBoundRoleOptions(filters, labels, uiText, staffRoles, lang);
  const taxonomyNodeById = useMemo(
    () => new Map(taxonomyNodes.map((node) => [node.id, node])),
    [taxonomyNodes],
  );
  const providersById = useMemo(
    () => new Map(providers.map((provider) => [provider.id, provider])),
    [providers],
  );
  const selectedTaxonomyNode = taxonomyNodeById.get(filters.taxonomyNodeId);
  const showClinicalFilters =
    !forceNonMedical && effectiveProviderType !== "non_medical" && filters.personType !== "staff";
  const showPatientFilter = showClinicalFilters;
  const filteredProviderOptions = useMemo(() => {
    if ((!filters.taxonomyNodeId && !effectiveProviderType) || providers.length === 0) {
      return providerOptions;
    }
    const matchingProviderIds = new Set(
      providers
        .filter((provider) =>
          (!effectiveProviderType || provider.provider_type === effectiveProviderType) &&
          providerMatchesTaxonomy(provider, filters.taxonomyNodeId),
        )
        .map((provider) => provider.id),
    );
    return providerOptions.filter((option) => matchingProviderIds.has(option.value));
  }, [effectiveProviderType, filters.taxonomyNodeId, providerOptions, providers]);
  const activeSpecializationOptions = useMemo(
    () =>
      specializations.flatMap((item) => {
        if (!item.is_active) return [];
        return [{
          id: item.id,
          label: specializationLabelForItem(item, lang),
          value: item.code || item.name_en,
        }];
      }),
    [lang, specializations],
  );
  const activeInsuranceProviderOptions = useMemo(
    () =>
      insuranceProviders.flatMap((item) => {
        const label = item.name.trim();
        if (!label || item.is_active === false) return [];
        return [{ id: item.id || label, label, value: label }];
      }),
    [insuranceProviders],
  );
  const setFilter = <K extends keyof ProviderPeopleFilters>(
    key: K,
    value: ProviderPeopleFilters[K],
  ) => onFiltersChange({ ...filters, [key]: value });
  const selectedProviderMatches = (
    providerId: string,
    providerType: ProviderPeopleFilters["providerType"],
    taxonomyNodeId: string,
  ) => {
    if (!providerId || providers.length === 0) return true;
    const provider = providersById.get(providerId);
    if (!provider) return false;
    return (
      (!providerType || provider.provider_type === providerType) &&
      providerMatchesTaxonomy(provider, taxonomyNodeId)
    );
  };
  const setPersonType = (value: ProviderPeopleFilters["personType"]) => {
    const patch: Partial<ProviderPeopleFilters> = { personType: value, role: "" };
    if (value === "staff" || forceNonMedical) {
      patch.fachbereich = "";
      patch.specialization = "";
      patch.patientId = "";
      patch.insuranceProvider = "";
    }
    if (forceNonMedical) patch.providerType = "non_medical";
    onFiltersChange({ ...filters, ...patch });
  };
  const setProviderType = (value: ProviderPeopleFilters["providerType"]) => {
    if (forceNonMedical) {
      onFiltersChange({
        ...filters,
        providerType: "non_medical",
        fachbereich: "",
        specialization: "",
        patientId: "",
        insuranceProvider: "",
      });
      return;
    }
    const taxonomyMatchesType =
      !filters.taxonomyNodeId ||
      !value ||
      !selectedTaxonomyNode ||
      selectedTaxonomyNode.provider_kind === value;
    const nextTaxonomyNodeId = taxonomyMatchesType ? filters.taxonomyNodeId : "";
    const patch: Partial<ProviderPeopleFilters> = {
      providerType: value,
      taxonomyNodeId: nextTaxonomyNodeId,
    };

    if (!selectedProviderMatches(filters.providerId, value, nextTaxonomyNodeId)) {
      patch.providerId = "";
    }
    if (value === "non_medical") {
      patch.fachbereich = "";
      patch.specialization = "";
      patch.patientId = "";
      patch.insuranceProvider = "";
    }
    onFiltersChange({ ...filters, ...patch });
  };
  const setTaxonomyNode = (value: string) => {
    const selectedNode = taxonomyNodeById.get(value);
    const nextProviderType: ProviderPeopleFilters["providerType"] =
      forceNonMedical
        ? "non_medical"
        : selectedNode?.provider_kind === "medical" || selectedNode?.provider_kind === "non_medical"
          ? selectedNode.provider_kind
          : filters.providerType;
    const patch: Partial<ProviderPeopleFilters> = {
      providerType: nextProviderType,
      taxonomyNodeId: value,
    };
    if (!selectedProviderMatches(filters.providerId, nextProviderType, value)) {
      patch.providerId = "";
    }
    if (nextProviderType === "non_medical") {
      patch.fachbereich = "";
      patch.specialization = "";
      patch.patientId = "";
      patch.insuranceProvider = "";
    }
    onFiltersChange({ ...filters, ...patch });
  };
  const reset = () => {
    if (onResetFilters) {
      onResetFilters();
      return;
    }
    onFiltersChange({
      ...DEFAULT_PROVIDER_PEOPLE_FILTERS,
      providerType: forceNonMedical ? "non_medical" : "",
    });
  };

  const isToolbar = variant === "toolbar";
  return (
    <WritableScope>
      <div className={isToolbar ? "w-full min-w-0 flex-1" : undefined}>
        <div
          className={
            isToolbar
              ? "w-full min-w-0 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-[220px_repeat(5,minmax(150px,1fr))] items-end gap-2"
              : "grid gap-x-2 gap-y-1.5 sm:grid-cols-2 lg:grid-cols-4 2xl:grid-cols-6"
          }
        >
          <label className="min-w-0">
            <FieldLabel>{labels.common_search ?? localizedFallback(lang, "Suchen", "Поиск")}</FieldLabel>
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={filters.search}
                onChange={(event) => setFilter("search", event.target.value)}
                placeholder={
                  labels.common_search_placeholder ??
                  localizedFallback(lang, "Nach Name, Provider oder Funktion suchen", "Поиск по имени, провайдеру или должности")
                }
                className="h-8 rounded-md bg-background pl-8 text-base lg:text-xs pointer-coarse:text-base"
              />
            </div>
          </label>

          <SelectField
            toolbar={isToolbar}
            label={uiLabel(uiText, "providers_people_type", localizedFallback(lang, "Personentyp", "Тип человека"))}
            value={filters.personType}
            onChange={(value) => setPersonType(value as ProviderPeopleFilters["personType"])}
          >
            <option value="">{allLabel}</option>
            <option value="doctor">
              {effectiveProviderType === "non_medical"
                ? contactPersonLabel(lang)
                : personTypeLabel("doctor", labels, uiText, lang)}
            </option>
            <option value="staff">{personTypeLabel("staff", labels, uiText, lang)}</option>
          </SelectField>

          <label className="min-w-0">
            <FieldLabel>{labels.providers_category ?? allLabel}</FieldLabel>
            <ProviderTaxonomyCascadeSelect
              value={filters.taxonomyNodeId}
              nodes={taxonomyNodes}
              providerType={effectiveProviderType}
              mode="any"
              placeholder={labels.providers_category ?? allLabel}
              allLabel={allLabel}
              selectClassName="h-8 rounded-md bg-background text-xs"
              onChange={setTaxonomyNode}
            />
          </label>

          <SelectField
            toolbar={isToolbar}
            label={providerLabel}
            value={filters.providerId}
            onChange={(value) => setFilter("providerId", value)}
          >
            <option value="">{allLabel}</option>
            {filteredProviderOptions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </SelectField>

          <SelectField
            toolbar={isToolbar}
            label={labels.providers_type ?? localizedFallback(lang, "Providertyp", "Тип провайдера")}
            value={effectiveProviderType}
            disabled={forceNonMedical}
            onChange={(value) => setProviderType(value as ProviderPeopleFilters["providerType"])}
          >
            <option value="">{allLabel}</option>
            <option value="medical">{providerTypeLabel("medical", labels)}</option>
            <option value="non_medical">{providerTypeLabel("non_medical", labels)}</option>
          </SelectField>

          <SelectField
            toolbar={isToolbar}
            label={localizedFallback(lang, "Status", "Статус")}
            value={filters.activeOnly ? "true" : "false"}
            onChange={(value) => setFilter("activeOnly", value === "true")}
          >
            <option value="true">
              {localizedFallback(lang, "Nur aktive", "Только активные")}
            </option>
            <option value="false">
              {localizedFallback(lang, "Alle, einschließlich inaktive", "Все, включая неактивные")}
            </option>
          </SelectField>

          {showClinicalFilters ? (
            <>
              <TextFilterField
                toolbar={isToolbar}
                label={labels.providers_fachbereich ?? localizedFallback(lang, "Fachbereich", "Специализация")}
                placeholder={labels.providers_fachbereich ?? localizedFallback(lang, "Fachbereich", "Специализация")}
                value={filters.fachbereich}
                onChange={(value) => setFilter("fachbereich", value)}
              />
              <SelectField
                toolbar={isToolbar}
                label={uiLabel(uiText, "providers_doctor_specializations", localizedFallback(lang, "Spezialisierungen", "Специализации"))}
                value={filters.specialization}
                onChange={(value) => setFilter("specialization", value)}
              >
                <option value="">{allLabel}</option>
                {activeSpecializationOptions.map((option) => (
                  <option key={option.id} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </SelectField>
              <SelectField
                toolbar={isToolbar}
                label={localizedFallback(lang, "Versicherungen", "Страховые")}
                value={filters.insuranceProvider}
                onChange={(value) => setFilter("insuranceProvider", value)}
              >
                <option value="">{allLabel}</option>
                {activeInsuranceProviderOptions.map((option) => (
                  <option key={option.id} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </SelectField>
            </>
          ) : null}
          <SelectField
            toolbar={isToolbar}
            label={uiLabel(uiText, "providers_people_role", localizedFallback(lang, "Funktion", "Должность"))}
            value={filters.role}
            onChange={(value) => setFilter("role", value)}
          >
            <option value="">{allLabel}</option>
            {roleOptions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </SelectField>
          {showPatientFilter ? (
            <SelectField
              toolbar={isToolbar}
              label={labels.patients_title ?? localizedFallback(lang, "Patienten", "Пациенты")}
              value={filters.patientId}
              onChange={(value) => setFilter("patientId", value)}
            >
              <option value="">{allLabel}</option>
              {patients.map((patient) => (
                <option key={patient.id} value={patient.id}>
                  {patientOptionLabel(patient)}
                </option>
              ))}
            </SelectField>
          ) : null}
          <div className="min-w-0 self-end">
            {isToolbar ? null : (
              <FieldLabel>
                <span aria-hidden="true">&nbsp;</span>
              </FieldLabel>
            )}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 w-full justify-center rounded-md bg-background px-2 text-xs"
              onClick={reset}
            >
              <RotateCcw className="size-3.5" />
              {labels.common_reset ?? localizedFallback(lang, "Zurücksetzen", "Сбросить")}
            </Button>
          </div>
        </div>
      </div>
    </WritableScope>
  );
}
