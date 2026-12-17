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

/** The directory entries a document can be filed under; a switched-off one stays only where it is already chosen. */
export function medicalSpecialtyOptions(
  categories: readonly CategoryOption[],
  current: string,
  lang: "de" | "ru",
): Array<{ value: string; label: string }> {
  const options = categories
    .filter(
      (category) =>
        isMedicalSpecialty(category) && (category.selectable !== false || category.key === current),
    )
    .map((category) => ({
      value: category.key,
      label: (lang === "de" ? category.label_de : category.label_ru) || category.label,
    }))
    .sort((left, right) => left.label.localeCompare(right.label, lang));
  return current && !options.some((option) => option.value === current)
    ? [{ value: current, label: current }, ...options]
    : options;
}

/** A document's specialty as the directory names it. */
export function documentSpecialtyLabel(
  document: {
    medical_specialty?: string | null;
    medical_specialty_name_de?: string | null;
    medical_specialty_name_ru?: string | null;
  },
  lang: string,
  localizeCode: (code: string) => string,
): string {
  if (!document.medical_specialty) return "";
  return (
    (lang === "de" ? document.medical_specialty_name_de : document.medical_specialty_name_ru) ||
    localizeCode(document.medical_specialty)
  );
}

export function specialtyOfCategory(categoryKey: string, categories: readonly CategoryOption[]): string | null {
  const category = categories.find((item) => item.key === categoryKey);
  if (!category) return null;
  if (isMedicalSpecialty(category)) return category.key;
  const parent = categories.find((item) => item.key === category.parent_key);
  return parent && isMedicalSpecialty(parent) ? parent.key : null;
}
