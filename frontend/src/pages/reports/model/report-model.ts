import { countryNameForDisplay } from "@/components/ui/country-select";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cachedNumberFormat } from "@/lib/intl-cache";
import { formatMoneyAmount } from "@/lib/money";
import { hasCapability, type Actor } from "@/lib/permissions";

export function formatMoney(value?: string | null, _locale = "de-DE") {
  void _locale;
  return formatMoneyAmount(value);
}

export function formatMoneyMetric(value?: string | number | null, _locale = "de-DE") {
  void _locale;
  return formatMoneyAmount(value);
}

export function formatReportDate(
  value: string | null | undefined,
  _locale = "de-DE",
  emptyLabel = "-",
) {
  void _locale;
  if (!value) return emptyLabel;
  return formatAppDate(value) || emptyLabel;
}

const ONE_DECIMAL_OPTIONS: Intl.NumberFormatOptions = {
  minimumFractionDigits: 1,
  maximumFractionDigits: 1,
};

function oneDecimalFormatter(locale: "de-DE" | "ru-RU") {
  return cachedNumberFormat(locale, ONE_DECIMAL_OPTIONS);
}

export function formatRating(value?: number | null, emptyLabel = "-") {
  if (typeof value !== "number" || Number.isNaN(value)) return emptyLabel;
  return `${oneDecimalFormatter("de-DE").format(value)}/5`;
}

export function formatPercent(value?: number | null, emptyLabel = "-") {
  if (typeof value !== "number" || Number.isNaN(value)) return emptyLabel;
  return `${oneDecimalFormatter("de-DE").format(value)} %`;
}

function formatOneDecimal(value: number, lang: Lang) {
  return oneDecimalFormatter(lang === "de" ? "de-DE" : "ru-RU").format(value);
}

export function formatHours(value?: number | null, emptyLabel = "-", lang: Lang = "ru") {
  if (typeof value !== "number" || Number.isNaN(value)) return emptyLabel;
  return `${formatOneDecimal(value, lang)} ${lang === "de" ? "Std." : "ч"}`;
}

export function formatDays(value?: number | null, emptyLabel = "-", lang: Lang = "ru") {
  if (typeof value !== "number" || Number.isNaN(value)) return emptyLabel;
  return `${formatOneDecimal(Math.max(value, 0), lang)} ${lang === "de" ? "Tage" : "дн."}`;
}

export function formatChange(value?: number | null, emptyLabel = "-") {
  if (typeof value !== "number" || Number.isNaN(value)) return emptyLabel;
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${oneDecimalFormatter("de-DE").format(value)} %`;
}

export function serviceTypeLabel(value: string, labels: Record<string, string> | undefined, unknownLabel: string) {
  if (labels?.[value]) return labels[value];
  return unknownLabel;
}

export function roleCanOpenReports(actor?: Actor) {
  return hasCapability(actor, "reports.view");
}

export const BLOB_URL_REVOKE_DELAY_MS = 60_000;

export function triggerBlobDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  globalThis.setTimeout(() => URL.revokeObjectURL(url), BLOB_URL_REVOKE_DELAY_MS);
}

export const REPORTS_TABLE_MOBILE_DETAIL_COLUMNS = {
  forecastQuotePipeline: ["quotes", "expiring", "gross", "weighted"],
  forecastClinicCapacity: ["location", "doctors", "appointments", "followup", "patients", "orders"],
  clinics: [
    "gross",
    "patients",
    "appointments",
    "delivered",
    "feedback",
    "followup",
    "provider_type",
    "location",
    "taxonomy",
  ],
  serviceTypes: ["gross", "items", "orders", "patients"],
  medicalProviders: [
    "gross",
    "patients",
    "appointments",
    "active_orders",
    "delivered",
    "doctors",
    "last_activity",
    "location",
    "taxonomy",
  ],
  providerCosts: [
    "provider",
    "latest_value",
    "avg",
    "change",
    "samples",
    "first",
    "last",
    "location",
    "taxonomy",
  ],
  nonMedicalProviders: [
    "gross",
    "internal_rating",
    "services",
    "patients",
    "appointments",
    "requests",
    "open_requests",
    "delivered",
    "location",
    "taxonomy",
  ],
  countries: ["gross", "patients", "orders"],
  doctors: [
    "provider",
    "specialty",
    "gross",
    "patients",
    "appointments",
    "active_orders",
    "delivered",
    "treatment",
    "feedback_count",
    "response",
    "followup",
    "location",
    "taxonomy",
  ],
} as const;

export function leadCountryLabel(
  item: { country?: string | null; label?: string | null },
  lang: Lang,
  notSpecified: string,
): string {
  if (item.country) return countryNameForDisplay(item.country, lang) || item.country;
  const text = item.label?.trim();
  return text ? countryNameForDisplay(text, lang) || text : notSpecified;
}
