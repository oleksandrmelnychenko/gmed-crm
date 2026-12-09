"use client";

import { X } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useLang } from "@/lib/i18n";
import { cachedLanguageDisplayNames } from "@/lib/intl-cache";
import { cn } from "@/lib/utils";

type LanguageOption = {
  value: string;
  labelDe: string;
  labelRu: string;
};

function displayLanguageName(value: string, lang: "de" | "ru" | "en"): string | null {
  const display = cachedLanguageDisplayNames(lang);
  if (!display) return null;
  try {
    const label = display.of(value);
    // Without a name the runtime echoes the code back («aa»): that is no name.
    if (!label || label.toLowerCase() === value.toLowerCase()) return null;
    return label.charAt(0).toLocaleUpperCase(lang) + label.slice(1);
  } catch {
    return null;
  }
}

/** The language's name in the UI language, else in English, else its code in capitals (QA T3-19: «Aa (aa)»). */
function displayLanguageLabel(value: string, lang: "de" | "ru") {
  return displayLanguageName(value, lang) ?? displayLanguageName(value, "en") ?? value.toUpperCase();
}

/** Comprehensive ISO 639-1 language codes. */
export const LANGUAGE_CODES: readonly string[] = [
  "aa", "ab", "ae", "af", "ak", "am", "an", "ar", "as", "av", "ay", "az",
  "ba", "be", "bg", "bh", "bi", "bm", "bn", "bo", "br", "bs", "ca", "ce",
  "ch", "co", "cr", "cs", "cu", "cv", "cy", "da", "de", "dv", "dz", "ee",
  "el", "en", "eo", "es", "et", "eu", "fa", "ff", "fi", "fj", "fo", "fr",
  "fy", "ga", "gd", "gl", "gn", "gu", "gv", "ha", "he", "hi", "ho", "hr",
  "ht", "hu", "hy", "hz", "ia", "id", "ie", "ig", "ii", "ik", "io", "is",
  "it", "iu", "ja", "jv", "ka", "kg", "ki", "kj", "kk", "kl", "km", "kn",
  "ko", "kr", "ks", "ku", "kv", "kw", "ky", "la", "lb", "lg", "li", "ln",
  "lo", "lt", "lu", "lv", "mg", "mh", "mi", "mk", "ml", "mn", "mr", "ms",
  "mt", "my", "na", "nb", "nd", "ne", "ng", "nl", "nn", "no", "nr", "nv",
  "ny", "oc", "oj", "om", "or", "os", "pa", "pi", "pl", "ps", "pt", "qu",
  "rm", "rn", "ro", "ru", "rw", "sa", "sc", "sd", "se", "sg", "si", "sk",
  "sl", "sm", "sn", "so", "sq", "sr", "ss", "st", "su", "sv", "sw", "ta",
  "te", "tg", "th", "ti", "tk", "tl", "tn", "to", "tr", "ts", "tt", "tw",
  "ty", "ug", "uk", "ur", "uz", "ve", "vi", "vo", "wa", "wo", "xh", "yi",
  "yo", "za", "zh", "zu",
];

export const LANGUAGE_OPTIONS: LanguageOption[] = LANGUAGE_CODES.map((value) => ({
  value,
  labelDe: displayLanguageLabel(value, "de"),
  labelRu: displayLanguageLabel(value, "ru"),
}));

function normalizeLanguageKey(value: string) {
  return value.trim().toLowerCase();
}

function splitLanguageValue(value: string) {
  const seen = new Set<string>();

  return value.split(",").flatMap((item) => {
    const normalized = item.trim();
    const key = normalizeLanguageKey(normalized);
    if (!normalized || seen.has(key)) return [];
    seen.add(key);
    return [normalized];
  });
}

function languageOptionLabel(option: LanguageOption, lang: "de" | "ru") {
  return lang === "de" ? option.labelDe : option.labelRu;
}

function hasBaseLanguageOption(value: string) {
  const key = normalizeLanguageKey(value);
  for (const option of LANGUAGE_OPTIONS) {
    if (normalizeLanguageKey(option.value) === key) return true;
  }

  return false;
}

function selectedOptionValues(
  options: Array<{ value: string; label: string }>,
  selectedKeys: Set<string>,
) {
  const values: string[] = [];
  for (const option of options) {
    if (selectedKeys.has(normalizeLanguageKey(option.value))) {
      values.push(option.value);
    }
  }

  return values;
}

/** A stored language code as its name in the UI language ("de" → "Немецкий"); unknown text stays. */
export function languageName(value: string, lang: "de" | "ru") {
  const key = normalizeLanguageKey(value);
  const option = LANGUAGE_OPTIONS.find((item) => normalizeLanguageKey(item.value) === key);
  return option ? languageOptionLabel(option, lang) : value;
}

export function languageLabel(value: string, lang: "de" | "ru") {
  const key = normalizeLanguageKey(value);
  const option = LANGUAGE_OPTIONS.find((item) => normalizeLanguageKey(item.value) === key);
  if (!option) return value;
  const label = languageOptionLabel(option, lang);
  return label.toLowerCase() === option.value.toLowerCase() ? label : `${label} (${option.value})`;
}

export function LanguageMultiSelect({
  value,
  onChange,
  placeholder,
  disabled = false,
  className,
  chipClassName,
}: {
  value: string;
  onChange: (next: string) => void;
  placeholder: string;
  disabled?: boolean;
  className?: string;
  chipClassName?: string;
}) {
  const { t, lang } = useLang();
  const selected = splitLanguageValue(value);
  const selectedKeys = new Set(selected.map(normalizeLanguageKey));
  const customOptions: Array<{ value: string; label: string }> = [];
  for (const item of selected) {
    if (!hasBaseLanguageOption(item)) {
      customOptions.push({ value: item, label: item });
    }
  }
  const options = [
    ...customOptions,
    ...LANGUAGE_OPTIONS.map((option) => ({
      value: option.value,
      label: languageLabel(option.value, lang),
    })),
  ];
  const triggerLabel =
    selected.length === 0
      ? placeholder
      : selected.length === 1
        ? languageLabel(selected[0] ?? "", lang)
        : `${placeholder}: ${selected.length}`;

  const commit = (next: string[]) => onChange(next.join(", "));
  const toggleLanguage = (nextValue: string) => {
    const normalized = nextValue.trim();
    if (!normalized) return;

    const key = normalizeLanguageKey(normalized);
    if (selectedKeys.has(key)) {
      commit(selected.filter((item) => normalizeLanguageKey(item) !== key));
      return;
    }

    commit([...selected, normalized]);
  };
  const removeLanguage = (target: string) => {
    const targetKey = normalizeLanguageKey(target);
    commit(selected.filter((item) => normalizeLanguageKey(item) !== targetKey));
  };

  return (
    <div className="space-y-2">
      <NativeComboboxSelect
        value=""
        onChange={(event) => toggleLanguage(event.target.value)}
        className={className}
        disabled={disabled || options.length === 0}
        selectedValues={selectedOptionValues(options, selectedKeys)}
        showValueIndicator={false}
        hidePlaceholderOption
        title={selected.map((item) => languageLabel(item, lang)).join(", ") || placeholder}
      >
        <option value="">{triggerLabel}</option>
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </NativeComboboxSelect>
      {selected.length > 0 ? (
        <div className="flex min-h-8 flex-wrap gap-1.5 rounded-lg border border-border/70 bg-muted/20 p-1.5">
          {selected.map((item) => (
            <button
              key={item}
              type="button"
              onClick={() => removeLanguage(item)}
              disabled={disabled}
              className={cn(
                "inline-flex min-h-10 max-w-full items-center gap-1.5 rounded-full border border-border bg-card px-3 text-[13px] font-medium text-foreground transition-colors hover:border-foreground/30 hover:bg-muted/40 sm:min-h-8 sm:px-2.5 sm:text-[12px] pointer-coarse:min-h-11 pointer-coarse:px-3 pointer-coarse:text-[13px] lg:pointer-fine:h-7 lg:pointer-fine:min-h-0",
                chipClassName,
                disabled && "cursor-default opacity-80 hover:border-border hover:bg-card",
              )}
              title={languageLabel(item, lang)}
              aria-label={`${t.common_remove}: ${languageLabel(item, lang)}`}
            >
              <span className="min-w-0 truncate">{languageLabel(item, lang)}</span>
              {!disabled ? <X className="size-3.5 shrink-0 sm:size-3 pointer-coarse:size-3.5" /> : null}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/** English language name for search text, so "Russian" finds "Русский (ru)". */
export function englishLanguageName(code: string): string {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}
