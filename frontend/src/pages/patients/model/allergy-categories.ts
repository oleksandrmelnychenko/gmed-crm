/**
 * Medical classification for patient allergies:
 * - Medically critical categories (`medication`, `plaster`, `contrast_media`,
 *   `iodine`, `latex`) always sort first and are highlighted prominently so
 *   life-critical clinical allergies are never buried under general allergies.
 * - General allergies (`other`) and legacy uncategorized entries (`null`) stay
 *   in a calm neutral block below.
 */

import type { ClinicalWarning } from "@/pages/patients/data/patient-clinical";

export const CRITICAL_ALLERGY_CATEGORIES = [
  "medication",
  "plaster",
  "contrast_media",
  "iodine",
  "latex",
] as const;

export const ALLERGY_CATEGORIES = [
  ...CRITICAL_ALLERGY_CATEGORIES,
  "other",
] as const;

export type CriticalAllergyCategory = (typeof CRITICAL_ALLERGY_CATEGORIES)[number];
export type AllergyCategory = (typeof ALLERGY_CATEGORIES)[number];
export type AllergyLang = "ru" | "de";
export type AllergyDisplayLang = AllergyLang | "en" | "es";

export type AllergyCategoryMeta = {
  code: AllergyCategory;
  critical: boolean;
  detailRequired: boolean;
  label: Record<AllergyDisplayLang, string>;
  defaultLabel: Record<AllergyDisplayLang, string> | null;
  detailLabel: Record<AllergyDisplayLang, string>;
  placeholder: Record<AllergyDisplayLang, string>;
};

export const ALLERGY_CATEGORY_META: Record<AllergyCategory, AllergyCategoryMeta> = {
  medication: {
    code: "medication",
    critical: true,
    detailRequired: true,
    label: { ru: "Медикаменты", de: "Medikamente", en: "Medications", es: "Medicamentos" },
    defaultLabel: null,
    detailLabel: {
      ru: "Какие препараты",
      de: "Welche Medikamente",
      en: "Which medications",
      es: "Qué medicamentos",
    },
    placeholder: {
      ru: "Напр.: Пенициллин, Аспирин",
      de: "z. B. Penicillin, Aspirin",
      en: "e.g. Penicillin, Aspirin",
      es: "p. ej. Penicilina, Aspirina",
    },
  },
  plaster: {
    code: "plaster",
    critical: true,
    detailRequired: false,
    label: {
      ru: "Пластырь",
      de: "Pflaster",
      en: "Adhesive plaster",
      es: "Esparadrapo / Apósitos",
    },
    defaultLabel: {
      ru: "Пластырь",
      de: "Pflaster",
      en: "Adhesive plaster",
      es: "Esparadrapo / Apósitos",
    },
    detailLabel: {
      ru: "Какой пластырь (необязательно)",
      de: "Welches Pflaster (optional)",
      en: "Which plaster (optional)",
      es: "Qué tipo de esparadrapo (opcional)",
    },
    placeholder: {
      ru: "Уточните вид или оставьте пустым",
      de: "Art präzisieren oder leer lassen",
      en: "Specify type or leave blank",
      es: "Especifique el tipo o déjelo en blanco",
    },
  },
  contrast_media: {
    code: "contrast_media",
    critical: true,
    detailRequired: false,
    label: {
      ru: "Контрастное вещество",
      de: "Kontrastmittel",
      en: "Contrast media",
      es: "Medio de contraste",
    },
    defaultLabel: {
      ru: "Контрастное вещество",
      de: "Kontrastmittel",
      en: "Contrast media",
      es: "Medio de contraste",
    },
    detailLabel: {
      ru: "Уточнение (необязательно)",
      de: "Präzisierung (optional)",
      en: "Details (optional)",
      es: "Detalles (opcional)",
    },
    placeholder: {
      ru: "Напр.: Йодсодержащее КВ, гадолиний",
      de: "z. B. Jodhaltiges KM, Gadolinium",
      en: "e.g. Iodinated contrast, gadolinium",
      es: "p. ej. Contraste yodado, gadolinio",
    },
  },
  iodine: {
    code: "iodine",
    critical: true,
    detailRequired: false,
    label: { ru: "Йод", de: "Jod", en: "Iodine", es: "Yodo" },
    defaultLabel: { ru: "Йод", de: "Jod", en: "Iodine", es: "Yodo" },
    detailLabel: {
      ru: "Уточнение (необязательно)",
      de: "Präzisierung (optional)",
      en: "Details (optional)",
      es: "Detalles (opcional)",
    },
    placeholder: {
      ru: "Дополнительные детали (необязательно)",
      de: "Weitere Angaben (optional)",
      en: "Additional details (optional)",
      es: "Detalles adicionales (opcional)",
    },
  },
  latex: {
    code: "latex",
    critical: true,
    detailRequired: false,
    label: { ru: "Латекс", de: "Latex", en: "Latex", es: "Látex" },
    defaultLabel: { ru: "Латекс", de: "Latex", en: "Latex", es: "Látex" },
    detailLabel: {
      ru: "Уточнение (необязательно)",
      de: "Präzisierung (optional)",
      en: "Details (optional)",
      es: "Detalles (opcional)",
    },
    placeholder: {
      ru: "Дополнительные детали (необязательно)",
      de: "Weitere Angaben (optional)",
      en: "Additional details (optional)",
      es: "Detalles adicionales (opcional)",
    },
  },
  other: {
    code: "other",
    critical: false,
    detailRequired: true,
    label: { ru: "Другие", de: "Sonstige", en: "Other", es: "Otras" },
    defaultLabel: null,
    detailLabel: { ru: "Аллерген", de: "Allergen", en: "Allergen", es: "Alérgeno" },
    placeholder: {
      ru: "Растения, пыльца, продукты и др.",
      de: "Pflanzen, Pollen, Lebensmittel usw.",
      en: "Plants, pollen, food, etc.",
      es: "Plantas, polen, alimentos, etc.",
    },
  },
};

const CATEGORY_RANK: Record<AllergyCategory, number> = {
  medication: 0,
  plaster: 1,
  contrast_media: 2,
  iodine: 3,
  latex: 4,
  other: 5,
};

/** The documented answer «no known allergies» (client list 2026-12-10). */
export const NO_KNOWN_ALLERGIES = "none" as const;

export const NO_KNOWN_ALLERGIES_TEXT: Record<AllergyDisplayLang, string> = {
  ru: "Аллергий нет",
  de: "Keine bekannten Allergien",
  en: "No known allergies",
  es: "Sin alergias conocidas",
};

export function isNoKnownAllergies(item: { allergy_category?: string | null }): boolean {
  return item.allergy_category?.trim().toLowerCase() === NO_KNOWN_ALLERGIES;
}

/** The allergies themselves, without a «no known allergies» entry. */
export function withoutNoKnownAllergies<T extends { allergy_category?: string | null }>(
  items: readonly T[],
): T[] {
  return items.filter((item) => !isNoKnownAllergies(item));
}

const CRITICAL_SET = new Set<string>(CRITICAL_ALLERGY_CATEGORIES);
const CATEGORY_SET = new Set<string>(ALLERGY_CATEGORIES);

export function normalizeAllergyCategory(raw: string | null | undefined): AllergyCategory | null {
  const normalized = raw?.trim().toLowerCase();
  if (!normalized || !CATEGORY_SET.has(normalized)) return null;
  return normalized as AllergyCategory;
}

export function isCriticalAllergyCategory(category: string | null | undefined): boolean {
  const normalized = normalizeAllergyCategory(category);
  return normalized !== null && CRITICAL_SET.has(normalized);
}

export function allergyCategoryMeta(
  category: string | null | undefined,
): AllergyCategoryMeta | null {
  const normalized = normalizeAllergyCategory(category);
  return normalized ? ALLERGY_CATEGORY_META[normalized] : null;
}

export function allergyCategoryLabel(
  category: string | null | undefined,
  lang: AllergyDisplayLang,
): string | null {
  const normalized = normalizeAllergyCategory(category);
  return normalized ? ALLERGY_CATEGORY_META[normalized].label[lang] : null;
}

export function allergyCategoryRank(category: string | null | undefined): number {
  const normalized = normalizeAllergyCategory(category);
  return normalized ? CATEGORY_RANK[normalized] : 6;
}

export function defaultAllergyLabelForCategory(
  category: AllergyCategory,
  lang: AllergyDisplayLang,
): string | null {
  return ALLERGY_CATEGORY_META[category].defaultLabel?.[lang] ?? null;
}

export const allergyCategoryDefaultLabel = defaultAllergyLabelForCategory;

export function resolveAllergyChecklistLabel(
  category: AllergyCategory,
  detail: string,
  lang: AllergyDisplayLang,
): string | null {
  const trimmed = detail.trim();
  if (trimmed !== "") return trimmed;
  return defaultAllergyLabelForCategory(category, lang);
}

/** Stably sorts allergies with medically critical categories first. */
export function sortAllergiesCriticalFirst<T extends { allergy_category?: string | null }>(
  items: readonly T[],
): T[] {
  return items
    .map((item, index) => ({ item, index }))
    .sort((left, right) => {
      const rankDiff =
        allergyCategoryRank(left.item.allergy_category) -
        allergyCategoryRank(right.item.allergy_category);
      return rankDiff !== 0 ? rankDiff : left.index - right.index;
    })
    .map(({ item }) => item);
}

/** Splits allergies into medically critical (sorted) and other/legacy (sorted). */
export function splitAllergiesByPriority<T extends { allergy_category?: string | null }>(
  items: readonly T[],
): { critical: T[]; other: T[] } {
  const sorted = sortAllergiesCriticalFirst(withoutNoKnownAllergies(items));
  const critical: T[] = [];
  const other: T[] = [];
  for (const item of sorted) {
    if (isCriticalAllergyCategory(item.allergy_category)) {
      critical.push(item);
    } else {
      other.push(item);
    }
  }
  return { critical, other };
}

export type AllergyChecklistEntry = {
  checked: boolean;
  detail: string;
  reaction: string;
  severity: string | null;
  note: string;
};

export type AllergyChecklistDraft = Record<AllergyCategory, AllergyChecklistEntry>;

function emptyChecklistEntry(): AllergyChecklistEntry {
  return {
    checked: false,
    detail: "",
    reaction: "",
    severity: null,
    note: "",
  };
}

export function createEmptyAllergyChecklistDraft(): AllergyChecklistDraft {
  return {
    medication: emptyChecklistEntry(),
    plaster: emptyChecklistEntry(),
    contrast_media: emptyChecklistEntry(),
    iodine: emptyChecklistEntry(),
    latex: emptyChecklistEntry(),
    other: emptyChecklistEntry(),
  };
}

export function checkedAllergyCategories(draft: AllergyChecklistDraft): AllergyCategory[] {
  return ALLERGY_CATEGORIES.filter((category) => draft[category].checked);
}

export function isAllergyChecklistDraftValid(
  draft: AllergyChecklistDraft,
  lang: AllergyDisplayLang,
): boolean {
  const selected = checkedAllergyCategories(draft);
  if (selected.length === 0) return false;
  return selected.every(
    (category) => resolveAllergyChecklistLabel(category, draft[category].detail, lang) !== null,
  );
}

export function buildAllergyWarningsFromChecklist(
  draft: AllergyChecklistDraft,
  lang: AllergyDisplayLang,
): ClinicalWarning[] {
  const result: ClinicalWarning[] = [];
  for (const category of ALLERGY_CATEGORIES) {
    const entry = draft[category];
    if (!entry.checked) continue;
    const label = resolveAllergyChecklistLabel(category, entry.detail, lang);
    if (!label) continue;
    const reaction = entry.reaction.trim();
    const note = entry.note.trim();
    result.push({
      kind: "allergie",
      allergy_category: category,
      label,
      reaction: reaction === "" ? null : reaction,
      severity: entry.severity?.trim() ? entry.severity.trim() : null,
      note: note === "" ? null : note,
    });
  }
  return result;
}
