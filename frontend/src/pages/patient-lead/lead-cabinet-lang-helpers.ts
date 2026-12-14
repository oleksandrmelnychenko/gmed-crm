import type { Lang } from "@/lib/i18n";

export type LeadCabinetLang = "de" | "en" | "uk" | "ru";

export const LEAD_CABINET_LANGS: readonly { value: LeadCabinetLang; label: string; name: string }[] = [
  { value: "de", label: "DE", name: "Deutsch" },
  { value: "en", label: "EN", name: "English" },
  { value: "ru", label: "RU", name: "Русский" },
];

export function asLeadCabinetLang(value: string | null | undefined): LeadCabinetLang | null {
  const code = (value ?? "").trim().toLowerCase().split(/[-_]/)[0];
  if (code === "ua") return "uk";
  return code === "de" || code === "en" || code === "uk" || code === "ru" ? code : null;
}

export function isRetiredLeadLang(value: string | null | undefined): boolean {
  return asLeadCabinetLang(value) === "uk";
}

export function offeredLeadCabinetLang(value: string | null | undefined): LeadCabinetLang | null {
  const lang = asLeadCabinetLang(value);
  return lang === "uk" ? null : lang;
}

export function resolveLeadCabinetLang(
  chosen: LeadCabinetLang | null,
  requestLang: LeadCabinetLang | null,
  portalLang: Lang,
): LeadCabinetLang {
  if (chosen === "en") return chosen;
  if (chosen && chosen !== "uk") return portalLang;
  return requestLang === "en" ? requestLang : portalLang;
}
