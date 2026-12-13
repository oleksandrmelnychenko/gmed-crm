import type { CategoryOption } from "./types";

/**
 * Medical specialty is its own document field (owner 2026-12-13): a DERMA
 * prescription keeps «MED · Рецепт» as its category and DERMA as its
 * specialty. Specialties are the subcategories under `medical` in the
 * category dictionary.
 */
export const MEDICAL_CATEGORY_KEY = "medical";

export function isMedicalSpecialty(category: Pick<CategoryOption, "parent_key" | "level">) {
  return category.parent_key === MEDICAL_CATEGORY_KEY && category.level === "subcategory";
}

/**
 * The category picker without the specialties. A type filed under a
 * specialty (LAB results, CT, MRT, …) stays in the picker, shown under MED.
 */
export function categoriesWithoutSpecialties<T extends CategoryOption>(categories: readonly T[]): T[] {
  const specialtyKeys = new Set(categories.filter(isMedicalSpecialty).map((category) => category.key));
  return categories
    .filter((category) => !specialtyKeys.has(category.key))
    .map((category) =>
      category.parent_key && specialtyKeys.has(category.parent_key)
        ? { ...category, parent_key: MEDICAL_CATEGORY_KEY }
        : category,
    );
}

/** The specialties, in their dictionary order. */
export function medicalSpecialties<T extends CategoryOption>(categories: readonly T[]): T[] {
  return categories
    .filter(isMedicalSpecialty)
    .sort((left, right) => (left.sort_order ?? 999) - (right.sort_order ?? 999) || left.key.localeCompare(right.key));
}

/** The specialty a category names by its place in the tree (a LAB or RAD type), if any. */
export function specialtyOfCategory(categoryKey: string, categories: readonly CategoryOption[]): string | null {
  const category = categories.find((item) => item.key === categoryKey);
  if (!category) return null;
  if (isMedicalSpecialty(category)) return category.key;
  const parent = categories.find((item) => item.key === category.parent_key);
  return parent && isMedicalSpecialty(parent) ? parent.key : null;
}
