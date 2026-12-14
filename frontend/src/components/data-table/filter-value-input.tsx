import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Check, X } from "lucide-react";
import { memo, useMemo, useState, type ChangeEvent } from "react";

import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  operatorExpectsArray,
  operatorExpectsDateRange,
  operatorExpectsDays,
  operatorExpectsSingleDate,
  operatorTakesValue,
} from "./filter-operator-meta";
import { parseNumberOperand } from "./filter-logic";
import type {
  ColumnDef,
  FilterFieldType,
  FilterOperator,
  FilterOption,
  FilterValue,
} from "./types";

type Props<T> = {
  column: ColumnDef<T>;
  rows: readonly T[];
  operator: FilterOperator;
  value: FilterValue;
  onChange: (value: FilterValue) => void;
  resolvedOptions?: readonly FilterOption[];
  translations?: FilterValueInputTranslations;
};

type FilterValueInputTranslations = {
  clear?: string;
  no?: string;
  noMatch?: string;
  notSet?: string;
  searchPlaceholder?: string;
  unknownValue?: string;
  valuePlaceholder?: string;
  yes?: string;
};

const EMPTY_OPTIONS: readonly FilterOption[] = [];

function resolveOptions<T>(
  column: ColumnDef<T>,
  rows: readonly T[],
): readonly FilterOption[] {
  if (!column.filterOptions) return EMPTY_OPTIONS;
  if (typeof column.filterOptions === "function") return column.filterOptions(rows);
  return column.filterOptions;
}

function RangeFilterInput({
  kind,
  value,
  onChange,
}: {
  kind: "number" | "date";
  value: FilterValue;
  onChange: (value: FilterValue) => void;
}) {
  const range = (value ?? {}) as { from?: string; to?: string };
  const isNumber = kind === "number";
  const inputClass = isNumber
    ? "h-9 w-28 text-base lg:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base lg:pointer-fine:h-7 lg:pointer-fine:w-24"
    : "h-9 w-36 text-base lg:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base lg:pointer-fine:h-7 lg:pointer-fine:w-32";

  return (
    <div className="flex max-w-full flex-wrap items-center gap-1.5">
      <Input
        type={isNumber ? undefined : "date"}
        inputMode={isNumber ? "decimal" : undefined}
        value={range.from ?? ""}
        aria-invalid={
          isNumber && range.from && parseNumberOperand(range.from) == null ? true : undefined
        }
        onChange={(e) => onChange({ ...range, from: e.target.value || undefined })}
        className={inputClass}
      />
      <span className="text-xs text-muted-foreground">→</span>
      <Input
        type={isNumber ? undefined : "date"}
        inputMode={isNumber ? "decimal" : undefined}
        value={range.to ?? ""}
        aria-invalid={
          isNumber && range.to && parseNumberOperand(range.to) == null ? true : undefined
        }
        onChange={(e) => onChange({ ...range, to: e.target.value || undefined })}
        className={inputClass}
      />
    </div>
  );
}

function BooleanFilterInput({
  value,
  onChange,
  yesLabel,
  noLabel,
}: {
  value: FilterValue;
  onChange: (value: FilterValue) => void;
  yesLabel?: string;
  noLabel?: string;
}) {
  const current = value === true || value === "true";
  return (
    <div className="inline-flex rounded-md border border-input bg-field p-0.5">
      <button
        type="button"
        onClick={() => onChange(true)}
        className={cn(
          "min-h-9 rounded px-2.5 py-1 text-xs pointer-coarse:min-h-11 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2 lg:pointer-fine:py-0.5",
          current && "bg-muted text-foreground",
          !current && "text-muted-foreground",
        )}
      >
        {yesLabel}
      </button>
      <button
        type="button"
        onClick={() => onChange(false)}
        className={cn(
          "min-h-9 rounded px-2.5 py-1 text-xs pointer-coarse:min-h-11 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2 lg:pointer-fine:py-0.5",
          !current && "bg-muted text-foreground",
          current && "text-muted-foreground",
        )}
      >
        {noLabel}
      </button>
    </div>
  );
}

function EnumSelectFilterInput({
  options,
  value,
  notSetLabel,
  onChange,
}: {
  options: readonly FilterOption[];
  value: FilterValue;
  notSetLabel?: string;
  onChange: (value: FilterValue) => void;
}) {
  const selected = typeof value === "string" ? value : "";
  return (
    <NativeComboboxSelect
      value={selected}
      onChange={(e) => onChange(e.target.value)}
      className="h-9 min-h-9 max-w-full rounded-md border border-input bg-field px-2 text-sm outline-none focus:border-ring focus:ring-2 focus:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:text-xs"
    >
      <option value="">{notSetLabel}</option>
      {options.map((opt) => (
        <option key={opt.value} value={opt.value}>
          {opt.label}
        </option>
      ))}
    </NativeComboboxSelect>
  );
}

function TextOrNumberFilterInput({
  fieldType,
  value,
  placeholder,
  onChange,
}: {
  fieldType: FilterFieldType;
  value: FilterValue;
  placeholder?: string;
  onChange: (value: FilterValue) => void;
}) {
  const onTextChange = (e: ChangeEvent<HTMLInputElement>) => onChange(e.target.value);
  const numberInvalid =
    fieldType === "number" &&
    typeof value === "string" &&
    value.trim() !== "" &&
    parseNumberOperand(value) == null;
  return (
    <Input
      value={typeof value === "string" ? value : ""}
      inputMode={fieldType === "number" ? "decimal" : undefined}
      aria-invalid={numberInvalid ? true : undefined}
      onChange={onTextChange}
      className="h-9 w-44 max-w-full text-base lg:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base lg:pointer-fine:h-7"
      placeholder={placeholder}
    />
  );
}

function FilterValueInputInner<T>({
  column,
  rows,
  operator,
  value,
  onChange,
  resolvedOptions,
  translations,
}: Props<T>) {
  const { t } = useLang();
  const fieldType: FilterFieldType = column.filterType ?? "text";
  const needsOptions =
    operatorExpectsArray(operator) ||
    (fieldType === "enum" && (operator === "is" || operator === "is_not"));

  const options = useMemo(() => {
    if (!needsOptions) return EMPTY_OPTIONS;
    return resolvedOptions ?? resolveOptions(column, rows);
  }, [column, needsOptions, resolvedOptions, rows]);

  const resolvedTranslations = useMemo<FilterValueInputTranslations>(
    () => ({
      clear: t.common_clear,
      no: t.common_no,
      noMatch: t.common_no_results,
      notSet: t.common_not_set,
      searchPlaceholder: t.common_search_placeholder,
      unknownValue: t.common_unknown_value,
      valuePlaceholder: t.table_filter_value,
      yes: t.common_yes,
      ...translations,
    }),
    [t, translations],
  );

  if (!operatorTakesValue(operator)) return null;

  if (operatorExpectsDateRange(operator)) {
    return (
      <RangeFilterInput
        kind={fieldType === "number" ? "number" : "date"}
        value={value}
        onChange={onChange}
      />
    );
  }

  if (operatorExpectsDays(operator)) {
    const days =
      typeof value === "object" && value && "days" in value
        ? (value as { days: number }).days
        : 0;
    return (
      <Input
        type="number"
        min={1}
        value={days || ""}
        onChange={(e) => onChange({ days: Number(e.target.value) || 0 })}
        className="h-9 w-24 text-base lg:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base lg:pointer-fine:h-7 lg:pointer-fine:w-20"
      />
    );
  }

  if (operatorExpectsSingleDate(operator) && fieldType === "date") {
    return (
      <Input
        type="date"
        value={typeof value === "string" ? value : ""}
        onChange={(e) => onChange(e.target.value)}
        className="h-9 w-36 text-base lg:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base lg:pointer-fine:h-7 lg:pointer-fine:w-32"
      />
    );
  }

  if (operatorExpectsArray(operator)) {
    const selected = Array.isArray(value) ? value : [];
    return (
      <MultiSelect
        options={options}
        selected={selected}
        onChange={onChange}
        translations={resolvedTranslations}
      />
    );
  }

  if (fieldType === "enum" && (operator === "is" || operator === "is_not")) {
    return (
      <EnumSelectFilterInput
        options={options}
        value={value}
        notSetLabel={resolvedTranslations.notSet}
        onChange={onChange}
      />
    );
  }

  if (fieldType === "boolean") {
    return (
      <BooleanFilterInput
        value={value}
        onChange={onChange}
        yesLabel={resolvedTranslations.yes}
        noLabel={resolvedTranslations.no}
      />
    );
  }

  return (
    <TextOrNumberFilterInput
      fieldType={fieldType}
      value={value}
      placeholder={resolvedTranslations.valuePlaceholder}
      onChange={onChange}
    />
  );
}

export const FilterValueInput = memo(FilterValueInputInner) as typeof FilterValueInputInner;

type MultiSelectProps = {
  options: readonly FilterOption[];
  selected: readonly string[];
  onChange: (next: string[]) => void;
  translations?: FilterValueInputTranslations;
};

const MultiSelect = memo(function MultiSelect({
  options,
  selected,
  onChange,
  translations,
}: MultiSelectProps) {
  const [query, setQuery] = useState("");
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return options;
    return options.filter(
      (o) => o.label.toLowerCase().includes(q) || o.value.toLowerCase().includes(q),
    );
  }, [options, query]);

  const selectedSet = useMemo(() => new Set(selected), [selected]);
  const toggle = (v: string) => {
    if (selectedSet.has(v)) onChange(selected.filter((s) => s !== v));
    else onChange([...selected, v]);
  };

  return (
    <div className="flex max-w-full flex-col rounded-md border border-input bg-field">
      <div className="flex items-center gap-1 border-b border-border px-2 py-1">
        <Input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={translations?.searchPlaceholder ?? ""}
          className="h-9 border-0 px-0 text-base shadow-none focus-visible:ring-0 lg:text-xs pointer-coarse:h-10 pointer-coarse:text-base lg:pointer-fine:h-6"
        />
        {selected.length > 0 ? (
          <button
            type="button"
            onClick={() => onChange([])}
            className="inline-flex min-h-9 min-w-9 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-muted pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-6 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0"
            aria-label={translations?.clear}
            title={translations?.clear}
          >
            <X className="size-3.5 lg:pointer-fine:size-3" />
          </button>
        ) : null}
      </div>
      <div className="max-h-48 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-1">
        {filtered.length === 0 ? (
          <div className="px-2 py-1 text-xs text-muted-foreground">
            {translations?.noMatch}
          </div>
        ) : (
          filtered.map((opt) => {
            const isOn = selectedSet.has(opt.value);
            return (
              <button
                key={opt.value}
                type="button"
                onClick={() => toggle(opt.value)}
                className="flex min-h-9 w-full items-center gap-2 rounded px-2 py-1 text-left text-xs hover:bg-muted pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
              >
                <span
                  className={cn(
                    "flex size-4 items-center justify-center rounded border border-border",
                    isOn && "border-primary bg-primary text-primary-foreground",
                  )}
                >
                  {isOn ? <Check className="size-3" /> : null}
                </span>
                <span className="truncate">{opt.label}</span>
              </button>
            );
          })
        )}
      </div>
    </div>
  );
});
