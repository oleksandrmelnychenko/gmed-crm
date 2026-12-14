import { useMemo } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { cachedRegionDisplayNames } from "@/lib/intl-cache";

export const COUNTRY_CODES: readonly string[] = [
  "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR",
  "AS", "AT", "AU", "AW", "AX", "AZ", "BA", "BB", "BD", "BE",
  "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ",
  "BR", "BS", "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD",
  "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN", "CO", "CR",
  "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM",
  "DO", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI",
  "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
  "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS",
  "GT", "GU", "GW", "GY", "HK", "HM", "HN", "HR", "HT", "HU",
  "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT",
  "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN",
  "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK",
  "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME",
  "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ",
  "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
  "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU",
  "NZ", "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM",
  "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS",
  "RU", "RW", "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI",
  "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS", "ST", "SV",
  "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK",
  "TL", "TM", "TN", "TO", "TR", "TT", "TV", "TW", "TZ", "UA",
  "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
  "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

const COUNTRY_CODE_SET = new Set(COUNTRY_CODES);
let countryCodeByLocalizedName: Map<string, string> | null = null;

function countryNameKey(value: string) {
  return value.trim().toLocaleLowerCase();
}

export function countryCodeFromStoredValue(value: string | null | undefined) {
  const trimmed = value?.trim();
  if (!trimmed) return "";

  const upper = trimmed.toUpperCase();
  if (COUNTRY_CODE_SET.has(upper)) return upper;

  const legacyCode = ({
    "cape verde": "CV",
    "czech republic": "CZ",
    "east timor": "TL",
    "ivory coast": "CI",
    swaziland: "SZ",
    turkey: "TR",
    "vatican city": "VA",
  } as Record<string, string>)[countryNameKey(trimmed)];
  if (legacyCode) return legacyCode;

  if (!countryCodeByLocalizedName) {
    countryCodeByLocalizedName = new Map<string, string>();
    for (const locale of ["de", "en", "ru"]) {
      const display = cachedRegionDisplayNames(locale);
      if (!display) continue;
      try {
        for (const code of COUNTRY_CODES) {
          const label = display.of(code);
          if (label) countryCodeByLocalizedName.set(countryNameKey(label), code);
        }
      } catch {
        void 0;
      }
    }
  }

  return countryCodeByLocalizedName.get(countryNameKey(trimmed)) ?? trimmed;
}

export function countryNameForGermanDocument(value: string | null | undefined) {
  const normalized = countryCodeFromStoredValue(value);
  if (!normalized) return "";

  const code = normalized.toUpperCase();
  return COUNTRY_CODE_SET.has(code) ? countryLabel(code, "de") : normalized;
}

const COUNTRY_SEARCH_ALIASES: Partial<Record<string, string>> = {
  KP: "Северная Корея Корейская Народно-Демократическая Республика Nordkorea North Korea Північна Корея",
  KR: "Южная Корея Республика Корея Südkorea South Korea Південна Корея",
  US: "США Америка USA America",
  GB: "Великобритания Англия UK England Großbritannien",
  AE: "ОАЭ Эмираты UAE Emirate",
};

export function countrySearchText(code: string, label: string): string {
  const names = [code, label, countryLabel(code, "de"), countryLabel(code, "ru"), COUNTRY_SEARCH_ALIASES[code] ?? ""];
  const englishDisplay = cachedRegionDisplayNames("en");
  if (englishDisplay) {
    try {
      const english = englishDisplay.of(code.toUpperCase());
      if (english) names.push(english);
    } catch {
      void 0;
    }
  }
  return Array.from(new Set(names)).join(" ");
}

export function countryNameForDisplay(
  value: string | null | undefined,
  lang: string,
) {
  const normalized = countryCodeFromStoredValue(value);
  if (!normalized) return "";

  const code = normalized.toUpperCase();
  return COUNTRY_CODE_SET.has(code) ? countryLabel(code, lang) : normalized;
}

export function countryCodeForDisplay(value: string | null | undefined) {
  const normalized = countryCodeFromStoredValue(value);
  if (!normalized) return "";

  const code = normalized.toUpperCase();
  return COUNTRY_CODE_SET.has(code) ? code : "";
}

export function countryNameLocale(lang: string): string {
  return lang === "de" || lang === "en" || lang === "uk" ? lang : "ru";
}

export function countryLabel(code: string | null | undefined, lang: string): string {
  if (!code) {
    return "";
  }
  if (code.trim().length > 2) {
    const known = countryCodeFromStoredValue(code);
    if (!COUNTRY_CODE_SET.has(known.toUpperCase())) return known;
    code = known;
  }
  const upper = code.toUpperCase();
  const display = cachedRegionDisplayNames(countryNameLocale(lang));
  if (!display) return upper;
  try {
    return display.of(upper) ?? upper;
  } catch {
    return upper;
  }
}

export function CountrySelect({
  value,
  onChange,
  lang,
  className,
  "aria-label": ariaLabel,
  includeEmpty = true,
  emptyLabel = "—",
  required = false,
  disabled = false,
  id,
}: {
  value: string | null;
  onChange: (code: string | null) => void;
  lang: string;
  className?: string;
  "aria-label"?: string;
  includeEmpty?: boolean;
  emptyLabel?: string;
  required?: boolean;
  disabled?: boolean;
  id?: string;
}) {
  const selectedValue = countryCodeFromStoredValue(value);
  const options = useMemo(() => {
    const collator = new Intl.Collator(countryNameLocale(lang));
    const knownOptions = COUNTRY_CODES.map((code) => ({ code, label: countryLabel(code, lang) })).sort(
      (a, b) => collator.compare(a.label, b.label),
    );
    const currentValue = selectedValue.trim();
    if (currentValue && !COUNTRY_CODE_SET.has(currentValue.toUpperCase())) {
      return [{ code: currentValue, label: currentValue }, ...knownOptions];
    }
    return knownOptions;
  }, [lang, selectedValue]);

  return (
    <NativeComboboxSelect
      id={id}
      value={selectedValue}
      aria-label={ariaLabel}
      className={className}
      required={required}
      disabled={disabled}
      onChange={(event) => onChange(event.target.value || null)}
    >
      {includeEmpty ? <option value="">{emptyLabel}</option> : null}
      {options.map((option) => (
        <option key={option.code} value={option.code} data-search-text={countrySearchText(option.code, option.label)}>
          {option.label}
        </option>
      ))}
    </NativeComboboxSelect>
  );
}
