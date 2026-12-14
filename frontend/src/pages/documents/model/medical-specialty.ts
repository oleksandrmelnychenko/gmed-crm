import type { CategoryOption } from "./types";

export const MEDICAL_CATEGORY_KEY = "medical";

export function isMedicalSpecialty(category: Pick<CategoryOption, "parent_key" | "level">) {
  return category.parent_key === MEDICAL_CATEGORY_KEY && category.level === "subcategory";
}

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

export function medicalSpecialties<T extends CategoryOption>(categories: readonly T[]): T[] {
  return categories
    .filter(isMedicalSpecialty)
    .sort((left, right) => (left.sort_order ?? 999) - (right.sort_order ?? 999) || left.key.localeCompare(right.key));
}

export function specialtyOfCategory(categoryKey: string, categories: readonly CategoryOption[]): string | null {
  const category = categories.find((item) => item.key === categoryKey);
  if (!category) return null;
  if (isMedicalSpecialty(category)) return category.key;
  const parent = categories.find((item) => item.key === category.parent_key);
  return parent && isMedicalSpecialty(parent) ? parent.key : null;
}
