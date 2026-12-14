import type { Tx } from "./lead-payer";

export type RiskCountryLists = {
  highRisk: string[];
  blacklist: string[];
};

export const EMPTY_RISK_COUNTRY_LISTS: RiskCountryLists = { highRisk: [], blacklist: [] };

function countryCodes(value: unknown): string[] {
  const codes: string[] = [];
  const seen = new Set<string>();
  for (const item of Array.isArray(value) ? value : []) {
    if (typeof item !== "string") continue;
    const code = item.trim().toUpperCase();
    if (/^[A-Z]{2}$/.test(code) && !seen.has(code)) {
      seen.add(code);
      codes.push(code);
    }
  }
  return codes;
}

export function normalizeRiskCountryLists(value: unknown): RiskCountryLists | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const raw = value as Record<string, unknown>;
  if (!Array.isArray(raw.blacklist) || !Array.isArray(raw.high_risk)) return null;
  const blacklist = countryCodes(raw.blacklist);
  const blacklistSet = new Set(blacklist);
  return { blacklist, highRisk: countryCodes(raw.high_risk).filter((code) => !blacklistSet.has(code)) };
}

export const ENHANCED_CHECK_TRIGGER_REASONS = [
  "patient_residence_blacklist",
  "patient_citizenship_blacklist",
  "payer_residence_blacklist",
  "payer_citizenship_blacklist",
  "patient_sanctioned",
  "payer_sanctioned",
  "recipient_sanctioned",
] as const;

export const SANCTIONS_REVIEW_PENDING = "sanctions_review_pending";

export const RISK_ASSESSMENT_REASON = "risk_assessment";

export type LeadEnhancedCheck = {
  required: boolean;
  reasons: string[];
  countries: string[];
};

function stringList(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
}

export function normalizeLeadEnhancedCheck(value: unknown): LeadEnhancedCheck | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const raw = value as Record<string, unknown>;
  if (typeof raw.required !== "boolean") return null;
  return {
    required: raw.required,
    reasons: stringList(raw.reasons),
    countries: stringList(raw.countries).map((code) => code.toUpperCase()),
  };
}

export function isBlacklistCountry(code: string | null | undefined, lists: RiskCountryLists): boolean {
  return lists.blacklist.includes((code ?? "").trim().toUpperCase());
}

export function isRiskCountry(code: string | null | undefined, lists: RiskCountryLists): boolean {
  const normalized = (code ?? "").trim().toUpperCase();
  return lists.blacklist.includes(normalized) || lists.highRisk.includes(normalized);
}

export function blacklistCountries(
  codes: Iterable<string | null | undefined>,
  lists: RiskCountryLists,
): string[] {
  const blacklistSet = new Set(lists.blacklist);
  const found: string[] = [];
  const seen = new Set<string>();
  for (const code of codes) {
    const normalized = (code ?? "").trim().toUpperCase();
    if (blacklistSet.has(normalized) && !seen.has(normalized)) {
      seen.add(normalized);
      found.push(normalized);
    }
  }
  return found;
}

export function enhancedCheckTriggers(check: LeadEnhancedCheck | null | undefined): string[] {
  return (check?.reasons ?? []).filter((reason) => reason !== SANCTIONS_REVIEW_PENDING);
}

export function enhancedCheckRequired(
  check: LeadEnhancedCheck | null | undefined,
  unsavedBlacklistCountries: readonly string[] = [],
): boolean {
  return Boolean(check?.required) || unsavedBlacklistCountries.length > 0;
}

export function enhancedCheckReasonLabel(reason: string, tx: Tx): string {
  switch (reason) {
    case "patient_residence_blacklist":
      return tx("страна проживания пациента в чёрном списке", "Wohnsitzland des Patienten auf der Blacklist");
    case "patient_citizenship_blacklist":
      return tx("гражданство пациента в чёрном списке", "Staatsangehörigkeit des Patienten auf der Blacklist");
    case "payer_residence_blacklist":
      return tx("страна проживания плательщика в чёрном списке", "Wohnsitzland des Zahlers auf der Blacklist");
    case "payer_citizenship_blacklist":
      return tx("гражданство плательщика в чёрном списке", "Staatsangehörigkeit des Zahlers auf der Blacklist");
    case "patient_sanctioned":
      return tx(
        "пациент или его банк в санкционном списке (подтверждено)",
        "Patient oder seine Bank auf einer Sanktionsliste (bestätigt)",
      );
    case "payer_sanctioned":
      return tx(
        "плательщик или его банк в санкционном списке (подтверждено)",
        "Zahler oder seine Bank auf einer Sanktionsliste (bestätigt)",
      );
    case "recipient_sanctioned":
      return tx(
        "получатель счёта в санкционном списке (подтверждено)",
        "Rechnungsempfänger auf einer Sanktionsliste (bestätigt)",
      );
    case RISK_ASSESSMENT_REASON:
      return tx("по результатам оценки риска (см. «Оценка риска»)", "aufgrund der Risikobewertung (siehe „Risikobewertung“)");
    case SANCTIONS_REVIEW_PENDING:
      return tx(
        "возможное совпадение с санкционным списком ждёт решения",
        "möglicher Sanktionstreffer wartet auf die Entscheidung",
      );
    default:
      return reason;
  }
}

export function enhancedCheckReasonsText(reasons: readonly string[], tx: Tx): string {
  return reasons.map((reason) => enhancedCheckReasonLabel(reason, tx)).join(", ");
}

export function enhancedCheckTitle(tx: Tx): string {
  return tx("Усиленная AML-проверка (ориентир § 15 GwG)", "Verstärkte AML-Prüfung (Orientierung § 15 GwG)");
}

export function enhancedCheckRequirementLabel(required: boolean, tx: Tx): string {
  return required
    ? tx("Требуется по правилу GMED", "Nach GMED-Regel erforderlich")
    : tx("Добровольная проверка", "Freiwillige Prüfung");
}

export function pepEnhancedCheckHint(tx: Tx): string {
  return tx(
    "PEP: по правилу GMED (ориентир § 15 GwG) обычно требуется усиленная проверка — решение за сотрудником",
    "PEP: nach GMED-Regel (Orientierung § 15 GwG) ist in der Regel eine verstärkte Prüfung erforderlich – Entscheidung des Mitarbeiters",
  );
}

export function highRiskCountryHint(countries: string, tx: Tx, settled = true): string {
  if (!settled) {
    return tx(
      `Страна повышенного риска (${countries}): учитывается в оценке риска`,
      `Drittstaat mit erhöhtem Risiko (${countries}): fließt in die Risikobewertung ein`,
    );
  }
  return tx(
    `Страна повышенного риска (${countries}): учитывается в дополнительных вопросах анкеты. Необходимость усиленной проверки определяется отдельно по оценке риска`,
    `Drittstaat mit erhöhtem Risiko (${countries}): wird bei ergänzenden Fragen berücksichtigt. Ob eine verstärkte Prüfung erforderlich ist, ergibt sich gesondert aus der Risikobewertung`,
  );
}

export const AUTOMATIC_BLACKLIST_RISK_REASON = "Bezug zu einem Land der FATF-Liste der Hochrisiko-Jurisdiktionen";

export type AutomaticCountryFindings = {
  riskReason: string;
  internalRiskAnalysis: boolean;
  affectedThirdCountry: string;
  highRiskCountryResident: boolean;
  highRiskCountryTransaction: boolean;
};

export function withoutStaleCountryFindings<T extends AutomaticCountryFindings>(
  form: T,
  lists: RiskCountryLists,
  countryCode: (value: string) => string,
): T | null {
  const reason = form.riskReason.trim();
  if (reason !== "" && reason !== AUTOMATIC_BLACKLIST_RISK_REASON) return null;
  const named = form.affectedThirdCountry.split(",").map((part) => part.trim()).filter(Boolean);
  const automaticCountry = named.length > 0 && named.every((part) => isRiskCountry(countryCode(part), lists));
  if (!automaticCountry && reason === "") return null;
  return {
    ...form,
    ...(reason === AUTOMATIC_BLACKLIST_RISK_REASON ? { riskReason: "", internalRiskAnalysis: false } : {}),
    ...(automaticCountry
      ? { affectedThirdCountry: "", highRiskCountryResident: false, highRiskCountryTransaction: false }
      : {}),
  };
}

export type EnhancedCheckRiskTier = "blacklist" | "sanctions" | "high_risk" | "pep" | "individual";

export function enhancedCheckRiskTier(input: {
  check: LeadEnhancedCheck | null | undefined;
  blacklistHit: boolean;
  highRiskHint: boolean;
  pep: boolean;
}): EnhancedCheckRiskTier {
  const triggers = enhancedCheckTriggers(input.check);
  if (input.blacklistHit || triggers.some((reason) => reason.endsWith("_blacklist"))) return "blacklist";
  if (triggers.some((reason) => reason.endsWith("_sanctioned"))) return "sanctions";
  if (input.highRiskHint) return "high_risk";
  if (input.pep) return "pep";
  return "individual";
}
