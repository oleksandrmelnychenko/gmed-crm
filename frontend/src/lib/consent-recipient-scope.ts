export const CONSENT_RECIPIENT_SCOPES = ["all", "medical", "organisational", "financial"] as const;
export type ConsentRecipientScope = (typeof CONSENT_RECIPIENT_SCOPES)[number];
export const PARTIAL_RECIPIENT_SCOPES = CONSENT_RECIPIENT_SCOPES.filter((code) => code !== "all");

type ScopeLabels = Record<ConsentRecipientScope, string>;

const CABINET_OPTIONS: Record<"de" | "en" | "uk" | "ru", ScopeLabels> = {
  de: {
    all: "Alle Informationen",
    medical: "Medizinische Informationen (Befunde, Behandlung)",
    organisational: "Organisatorische Informationen (Termine, Reise, Organisation)",
    financial: "Finanzielle Informationen (Kostenvoranschläge, Rechnungen, Zahlungen)",
  },
  en: {
    all: "All information",
    medical: "Medical information (findings, treatment)",
    organisational: "Organisational information (appointments, travel, organisation)",
    financial: "Financial information (cost estimates, invoices, payments)",
  },
  uk: {
    all: "Уся інформація",
    medical: "Медична інформація (висновки, лікування)",
    organisational: "Організаційна інформація (прийоми, поїздки, організація)",
    financial: "Фінансова інформація (кошториси, рахунки, платежі)",
  },
  ru: {
    all: "Вся информация",
    medical: "Медицинская информация (заключения, лечение)",
    organisational: "Организационная информация (приёмы, поездки, организация)",
    financial: "Финансовая информация (сметы, счета, платежи)",
  },
};

const CABINET_SHORT: Record<"de" | "en" | "uk" | "ru", ScopeLabels> = {
  de: { all: "Alle Informationen", medical: "Medizinische Informationen", organisational: "Organisatorische Informationen", financial: "Finanzielle Informationen" },
  en: { all: "All information", medical: "Medical information", organisational: "Organisational information", financial: "Financial information" },
  uk: { all: "Уся інформація", medical: "Медична інформація", organisational: "Організаційна інформація", financial: "Фінансова інформація" },
  ru: { all: "Вся информация", medical: "Медицинская информация", organisational: "Организационная информация", financial: "Финансовая информация" },
};

const STAFF_SHORT: Record<"de" | "ru", ScopeLabels> = {
  ru: { all: "вся информация", medical: "медицинская", organisational: "организационная", financial: "финансовая" },
  de: { all: "alle Informationen", medical: "medizinische", organisational: "organisatorische", financial: "finanzielle" },
};

const cabinetLang = (lang: string): "de" | "en" | "uk" | "ru" =>
  lang === "de" || lang === "en" || lang === "uk" ? lang : "ru";

export function normalizeScopeCodes(value: unknown): ConsentRecipientScope[] {
  if (!Array.isArray(value)) return [];
  const chosen = new Set(value.filter((code): code is string => typeof code === "string").map((code) => code.trim()));
  if (chosen.has("all")) return ["all"];
  return CONSENT_RECIPIENT_SCOPES.filter((code) => chosen.has(code));
}

export function checkedScopeCodes(codes: readonly ConsentRecipientScope[]): ConsentRecipientScope[] {
  return codes.includes("all") ? [...CONSENT_RECIPIENT_SCOPES] : normalizeScopeCodes(codes);
}

export function toggleScopeCode(codes: readonly ConsentRecipientScope[], code: ConsentRecipientScope): ConsentRecipientScope[] {
  const current = normalizeScopeCodes(codes);
  if (code === "all") return current.includes("all") ? [] : ["all"];
  if (current.includes("all")) return PARTIAL_RECIPIENT_SCOPES.filter((other) => other !== code);
  return current.includes(code) ? current.filter((other) => other !== code) : normalizeScopeCodes([...current, code]);
}

export function scopeOptionLabel(code: ConsentRecipientScope, lang: string): string {
  return CABINET_OPTIONS[cabinetLang(lang)][code];
}

export function cabinetScopeSummary(codes: readonly ConsentRecipientScope[], lang: string): string {
  const labels = CABINET_SHORT[cabinetLang(lang)];
  return normalizeScopeCodes(codes).map((code) => labels[code]).join(", ");
}

export function staffScopeSummary(codes: readonly ConsentRecipientScope[], lang: string): string {
  const labels = STAFF_SHORT[lang === "de" ? "de" : "ru"];
  return normalizeScopeCodes(codes).map((code) => labels[code]).join(", ");
}
