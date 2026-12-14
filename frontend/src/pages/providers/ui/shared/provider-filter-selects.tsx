import { useMemo } from "react";
import { X } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { formSelectClassName } from "../../appearance/providers-page-appearance";
import {
  INSURANCE_TYPE_OPTION_VALUES,
  insuranceProviderFieldLabel,
  insuranceProviderPlaceholder,
  insuranceTypeLabel,
  joinInsuranceProviderValue,
  joinSpecializationValue,
  normalizeInsuranceProviderKey,
  normalizeSpecializationKey,
  specializationDisplayValue,
  specializationOptionLabel,
  specializationOptionValue,
  splitInsuranceProviderValue,
  splitSpecializationValue,
} from "../../model/providers-page-helpers";
import type { InsuranceProviderItem, SpecializationItem } from "../../model/types";

export function SpecializationMultiSelect(props: {
  value: string;
  items: SpecializationItem[];
  disabled?: boolean;
  placeholder?: string;
  compact?: boolean;
  onChange: (value: string) => void;
}) {
  const { value, items, disabled, placeholder, onChange } = props;
  const compact = props.compact ?? false;
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const selected = useMemo(() => splitSpecializationValue(value), [value]);
  const selectedKeys = useMemo(
    () => new Set(selected.map(normalizeSpecializationKey)),
    [selected],
  );
  const options = useMemo(() => {
    const seen = new Set<string>();
    return items.flatMap((item) => {
      const optionValue = specializationOptionValue(item).trim();
      const label = specializationOptionLabel(item, lang).trim();
      const key = normalizeSpecializationKey(optionValue);
      if (!optionValue || !label || seen.has(key)) return [];
      if (!item.is_active && !selectedKeys.has(key)) return [];
      seen.add(key);
      return [{ key: item.id || item.code || key, value: optionValue, label }];
    });
  }, [items, lang, selectedKeys]);
  const availableOptions = options.filter(
    (option) => !selectedKeys.has(normalizeSpecializationKey(option.value)),
  );
  const selectPlaceholder = placeholder ?? l("providers_specialization_select_placeholder");
  const removeLabel = l("providers_specialization_remove");
  const selectedLabels = useMemo(
    () => selected.map((item) => specializationDisplayValue(item, items, lang)),
    [items, lang, selected],
  );
  const selectedTitle = selectedLabels.join(", ");
  const compactPlaceholder =
    selected.length === 0
      ? selectPlaceholder
      : selected.length === 1
        ? selectedLabels[0] ?? selectPlaceholder
        : `${selectPlaceholder}: ${selected.length}`;
  const compactSelectedOptionValues = useMemo(() => {
    const values: string[] = [];
    for (const option of options) {
      if (selectedKeys.has(normalizeSpecializationKey(option.value))) {
        values.push(option.value);
      }
    }
    return values;
  }, [options, selectedKeys]);

  const commit = (next: string[]) => onChange(joinSpecializationValue(next));
  const addSpecialization = (nextValue: string) => {
    const trimmed = nextValue.trim();
    const key = normalizeSpecializationKey(trimmed);
    if (!trimmed || selectedKeys.has(key)) return;
    commit([...selected, trimmed]);
  };
  const removeSpecialization = (target: string) => {
    const targetKey = normalizeSpecializationKey(target);
    commit(selected.filter((item) => normalizeSpecializationKey(item) !== targetKey));
  };
  const toggleSpecialization = (nextValue: string) => {
    const trimmed = nextValue.trim();
    if (!trimmed) return;
    if (selectedKeys.has(normalizeSpecializationKey(trimmed))) {
      removeSpecialization(trimmed);
      return;
    }
    addSpecialization(trimmed);
  };

  if (compact) {
    return (
      <div className="flex h-8 min-w-0 items-center gap-1.5">
        <NativeComboboxSelect
          value=""
          onChange={(event) => toggleSpecialization(event.target.value)}
          className={cn(formSelectClassName, "h-8 min-w-0 flex-1 rounded-md bg-field text-xs")}
          disabled={disabled || options.length === 0}
          selectedValues={compactSelectedOptionValues}
          showValueIndicator={false}
          hidePlaceholderOption
          title={selectedTitle || selectPlaceholder}
        >
          <option value="">{compactPlaceholder}</option>
          {options.map((option) => (
            <option key={option.key} value={option.value}>
              {option.label}
            </option>
          ))}
        </NativeComboboxSelect>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className={cn(
            "h-8 w-8 shrink-0 !bg-card hover:!bg-card",
            selected.length === 0 && "invisible",
          )}
          disabled={disabled || selected.length === 0}
          title={t.common_clear}
          aria-label={t.common_clear}
          onClick={() => commit([])}
        >
          <X className="size-3.5" />
        </Button>
      </div>
    );
  }

  return (
    <div className="space-y-2">
      <NativeComboboxSelect
        value=""
        onChange={(event) => addSpecialization(event.target.value)}
        className={formSelectClassName}
        disabled={disabled || availableOptions.length === 0}
      >
        <option value="">{selectPlaceholder}</option>
        {availableOptions.map((option) => (
          <option key={option.key} value={option.value}>
            {option.label}
          </option>
        ))}
      </NativeComboboxSelect>
      {selected.length > 0 ? (
        <div className="flex min-h-8 flex-wrap gap-1.5 rounded-lg border border-border/70 bg-muted/20 p-1.5">
          {selected.map((item) => (
            <Badge
              key={item}
              variant="secondary"
              className="h-7 max-w-full gap-1.5 rounded-full px-2.5 text-[12px] font-medium"
            >
              <span className="min-w-0 truncate">
                {specializationDisplayValue(item, items, lang)}
              </span>
              {!disabled ? (
                <button
                  type="button"
                  onClick={() => removeSpecialization(item)}
                  className="inline-flex size-4 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-background hover:text-foreground"
                  aria-label={`${removeLabel}: ${item}`}
                  title={`${removeLabel}: ${item}`}
                >
                  <X className="size-3" />
                </button>
              ) : null}
            </Badge>
          ))}
        </div>
      ) : null}
    </div>
  );
}

export function InsuranceProviderMultiSelect(props: {
  value: string;
  items: InsuranceProviderItem[];
  disabled?: boolean;
  compact?: boolean;
  useInsuranceTypes?: boolean;
  onChange: (value: string) => void;
}) {
  const { value, items, disabled, onChange } = props;
  const compact = props.compact ?? false;
  const useInsuranceTypes = props.useInsuranceTypes ?? false;
  const { t, lang } = useLang();
  const selected = useMemo(() => splitInsuranceProviderValue(value), [value]);
  const selectedKeys = useMemo(
    () => new Set(selected.map(normalizeInsuranceProviderKey)),
    [selected],
  );
  const options = useMemo(() => {
    if (useInsuranceTypes) {
      return INSURANCE_TYPE_OPTION_VALUES.map((option) => ({
        key: option,
        value: option,
        label: insuranceTypeLabel(option, t),
      }));
    }
    const seen = new Set<string>();
    return items.flatMap((item) => {
      const label = item.name.trim();
      const key = normalizeInsuranceProviderKey(label);
      if (!label || seen.has(key)) return [];
      if (item.is_active === false && !selectedKeys.has(key)) return [];
      seen.add(key);
      return [{ key: item.id || key, value: label, label }];
    });
  }, [items, selectedKeys, t, useInsuranceTypes]);
  const availableOptions = options.filter(
    (option) => !selectedKeys.has(normalizeInsuranceProviderKey(option.value)),
  );
  const selectPlaceholder = useInsuranceTypes
    ? t.patients_insurance_type
    : insuranceProviderPlaceholder(lang);
  const selectedCountLabel = useInsuranceTypes
    ? t.patients_insurance_type
    : insuranceProviderFieldLabel(lang);
  const selectedLabels = useMemo(
    () => selected.map((item) => (useInsuranceTypes ? insuranceTypeLabel(item, t) : item)),
    [selected, t, useInsuranceTypes],
  );
  const selectedTitle = selectedLabels.join(", ");
  const compactPlaceholder =
    selected.length === 0
      ? selectPlaceholder
      : selected.length === 1
        ? selectedLabels[0] ?? selectPlaceholder
        : `${selectedCountLabel}: ${selected.length}`;
  const compactSelectedOptionValues = useMemo(
    () =>
      options
        .filter((option) => selectedKeys.has(normalizeInsuranceProviderKey(option.value)))
        .map((option) => option.value),
    [options, selectedKeys],
  );

  const commit = (next: string[]) => onChange(joinInsuranceProviderValue(next));
  const addInsuranceProvider = (nextValue: string) => {
    const trimmed = nextValue.trim();
    const key = normalizeInsuranceProviderKey(trimmed);
    if (!trimmed || selectedKeys.has(key)) return;
    commit([...selected, trimmed]);
  };
  const removeInsuranceProvider = (target: string) => {
    const targetKey = normalizeInsuranceProviderKey(target);
    commit(selected.filter((item) => normalizeInsuranceProviderKey(item) !== targetKey));
  };
  const toggleInsuranceProvider = (nextValue: string) => {
    const trimmed = nextValue.trim();
    if (!trimmed) return;
    if (selectedKeys.has(normalizeInsuranceProviderKey(trimmed))) {
      removeInsuranceProvider(trimmed);
      return;
    }
    addInsuranceProvider(trimmed);
  };

  if (compact) {
    return (
      <div className="flex h-8 min-w-0 items-center gap-1.5">
        <NativeComboboxSelect
          value=""
          onChange={(event) => toggleInsuranceProvider(event.target.value)}
          className={cn(formSelectClassName, "h-8 min-w-0 flex-1 rounded-md bg-field text-xs")}
          disabled={disabled || options.length === 0}
          selectedValues={compactSelectedOptionValues}
          showValueIndicator={false}
          hidePlaceholderOption
          title={selectedTitle || selectPlaceholder}
        >
          <option value="">{compactPlaceholder}</option>
          {options.map((option) => (
            <option key={option.key} value={option.value}>
              {option.label}
            </option>
          ))}
        </NativeComboboxSelect>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className={cn(
            "h-8 w-8 shrink-0 !bg-card hover:!bg-card",
            selected.length === 0 && "invisible",
          )}
          disabled={disabled || selected.length === 0}
          title={t.common_clear}
          aria-label={t.common_clear}
          onClick={() => commit([])}
        >
          <X className="size-3.5" />
        </Button>
      </div>
    );
  }

  return (
    <div className="space-y-2">
      <NativeComboboxSelect
        value=""
        onChange={(event) => addInsuranceProvider(event.target.value)}
        className={formSelectClassName}
        disabled={disabled || availableOptions.length === 0}
      >
        <option value="">{selectPlaceholder}</option>
        {availableOptions.map((option) => (
          <option key={option.key} value={option.value}>
            {option.label}
          </option>
        ))}
      </NativeComboboxSelect>
      {selected.length > 0 ? (
        <div className="flex min-h-8 flex-wrap gap-1.5 rounded-lg border border-border/70 bg-muted/20 p-1.5">
          {selected.map((item) => (
            <Badge
              key={item}
              variant="secondary"
              className="h-7 max-w-full gap-1.5 rounded-full px-2.5 text-[12px] font-medium"
            >
              <span className="min-w-0 truncate">
                {useInsuranceTypes ? insuranceTypeLabel(item, t) : item}
              </span>
              {!disabled ? (
                <button
                  type="button"
                  onClick={() => removeInsuranceProvider(item)}
                  className="inline-flex size-4 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-background hover:text-foreground"
                  aria-label={`${t.common_remove}: ${item}`}
                  title={`${t.common_remove}: ${item}`}
                >
                  <X className="size-3" />
                </button>
              ) : null}
            </Badge>
          ))}
        </div>
      ) : null}
    </div>
  );
}
