import { X } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useComboboxText } from "@/components/ui/combobox-text";
import { COUNTRY_CODES, countryLabel, countrySearchText } from "@/components/ui/country-select";
import { useLang } from "@/lib/i18n";
import { citizenshipPlaceholder } from "@/lib/citizenship-field-label";
import { cn } from "@/lib/utils";

export function normalizeCitizenships(values: readonly string[]): string[] {
  const known = new Set(COUNTRY_CODES);
  const seen = new Set<string>();
  const result: string[] = [];
  for (const value of values) {
    const code = value.trim().toUpperCase();
    if (known.has(code) && !seen.has(code)) {
      seen.add(code);
      result.push(code);
    }
  }
  return result;
}

export { CITIZENSHIP_FIELD_LABELS, CITIZENSHIP_PLACEHOLDERS, citizenshipFieldLabel, citizenshipPlaceholder } from "@/lib/citizenship-field-label";

export function CitizenshipMultiSelect({
  value,
  onChange,
  placeholder: placeholderProp,
  disabled = false,
  className,
  id,
  invalid = false,
  lang: displayLang,
  maxItems,
}: {
  value: readonly string[];
  onChange: (next: string[]) => void;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  id?: string;
  invalid?: boolean;
  lang?: string;
  maxItems?: number;
}) {
  const { t, lang: uiLang } = useLang();
  const removeLabel = useComboboxText()?.remove ?? t.common_remove;
  const lang = displayLang ?? uiLang;
  const placeholder = placeholderProp ?? citizenshipPlaceholder(lang);
  const selected = normalizeCitizenships(value);
  const options = COUNTRY_CODES.map((code) => ({ value: code, label: `${countryLabel(code, lang)} (${code})` }))
    .sort((left, right) => left.label.localeCompare(right.label, lang));

  const toggle = (code: string) => {
    if (!code) return;
    if (!selected.includes(code) && maxItems !== undefined && selected.length >= maxItems) return;
    onChange(
      selected.includes(code)
        ? selected.filter((item) => item !== code)
        : [...selected, code],
    );
  };

  return (
    <div
      className={cn(
        "flex w-full min-w-0 flex-wrap items-center gap-1.5 rounded-lg border border-input bg-field text-sm transition focus-within:border-ring focus-within:ring-2 focus-within:ring-ring/30",
        className,
        "h-auto min-h-9 px-1 py-1",
        invalid && "border-destructive",
        disabled && "opacity-80",
      )}
    >
      {selected.map((code) => (
        <button
          key={code}
          type="button"
          onClick={() => toggle(code)}
          disabled={disabled}
          className={cn(
            "inline-flex min-h-10 max-w-full items-center gap-1.5 rounded-full border border-border bg-card px-3 text-[13px] font-medium text-foreground transition-colors hover:border-foreground/30 hover:bg-muted/40 sm:min-h-8 sm:px-2.5 sm:text-[12px] pointer-coarse:min-h-11 pointer-coarse:px-3 pointer-coarse:text-[13px] lg:pointer-fine:h-7 lg:pointer-fine:min-h-0",
            disabled && "cursor-default hover:border-border hover:bg-card",
          )}
          title={countryLabel(code, lang)}
          aria-label={`${removeLabel}: ${countryLabel(code, lang)}`}
        >
          <span className="font-mono text-[11px] text-muted-foreground">{code}</span>
          <span className="min-w-0 truncate">{countryLabel(code, lang)}</span>
          {!disabled ? <X className="size-3.5 shrink-0 sm:size-3 pointer-coarse:size-3.5" /> : null}
        </button>
      ))}
      <NativeComboboxSelect
        id={id}
        value=""
        onChange={(event) => toggle(event.target.value)}
        className="h-10 w-auto min-w-[min(10rem,100%)] flex-1 border-0 bg-transparent px-2 text-base shadow-none hover:bg-transparent focus-visible:ring-0 data-placeholder:text-[var(--control-placeholder,var(--muted-foreground))] md:h-7 md:text-sm pointer-coarse:h-auto pointer-coarse:min-h-11 pointer-coarse:text-base"
        aria-invalid={invalid || undefined}
        disabled={disabled || (maxItems !== undefined && selected.length >= maxItems)}
        selectedValues={selected}
        showValueIndicator={false}
        hidePlaceholderOption
        title={selected.map((code) => countryLabel(code, lang)).join(", ") || placeholder}
      >
        <option value="">{placeholder}</option>
        {options.map((option) => (
          <option key={option.value} value={option.value} data-search-text={countrySearchText(option.value, option.label)}>
            {option.label}
          </option>
        ))}
      </NativeComboboxSelect>
    </div>
  );
}
