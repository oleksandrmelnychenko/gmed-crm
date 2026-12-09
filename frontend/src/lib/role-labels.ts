import {
  formatUnknownValue,
  t as translateCatalog,
  type Lang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";

/**
 * Canonical mapping from internal backend role slugs to the shared `role_*`
 * translation keys in `ru.ts` and `de.ts` (QA T2-26).
 */
export const CANONICAL_ROLE_LABEL_KEYS = {
  ceo: "role_ceo",
  ceo_assistant: "role_ceo_assistant",
  patient_manager: "role_patient_manager",
  teamlead_interpreter: "role_teamlead_interpreter",
  interpreter: "role_interpreter",
  concierge: "role_concierge",
  billing: "role_billing",
  sales: "role_sales",
  it_admin: "role_it_admin",
  patient: "role_patient",
} as const satisfies Record<string, TranslationKey>;

export type CanonicalRole = keyof typeof CANONICAL_ROLE_LABEL_KEYS;

const ROLE_ALIASES: Record<string, CanonicalRole> = {
  assistant: "ceo_assistant",
};

export function normalizeRoleCode(role: string | null | undefined): string {
  return typeof role === "string"
    ? role.trim().toLowerCase().replace(/[\s-]+/g, "_")
    : "";
}

function resolveTranslations(source: Lang | Translations): Translations {
  return typeof source === "string" ? translateCatalog(source) : source;
}

/**
 * Resolves a known role slug (including whitespace/hyphen variants) to its
 * canonical RU/DE label, or `undefined` when the value is not a known user role.
 */
export function knownRoleLabel(
  role: string | null | undefined,
  source: Lang | Translations,
): string | undefined {
  const normalized = normalizeRoleCode(role);
  if (!normalized) return undefined;
  const canonical =
    (normalized in CANONICAL_ROLE_LABEL_KEYS
      ? (normalized as CanonicalRole)
      : ROLE_ALIASES[normalized]) ?? null;
  if (!canonical) return undefined;
  const tr = resolveTranslations(source);
  return tr[CANONICAL_ROLE_LABEL_KEYS[canonical]];
}

/**
 * Formats any internal role slug to its canonical RU/DE label.
 * Never returns a raw internal slug: unknown non-empty values fall back to the
 * localized `common_unknown_value` label.
 */
export function formatRoleLabel(
  role: string | null | undefined,
  source: Lang | Translations,
  options?: { empty?: string },
): string {
  const trimmed = typeof role === "string" ? role.trim() : "";
  if (!trimmed) {
    return options?.empty ?? "";
  }
  const known = knownRoleLabel(trimmed, source);
  if (known) return known;
  return formatUnknownValue(trimmed, resolveTranslations(source));
}
