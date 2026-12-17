import type { Lang } from "@/lib/i18n";

import type { DirectoryCategory } from "../data/document-categories-api";
import { genericError, type Translate } from "./specializations-catalog";

export type CategoryGroup = {
  group: DirectoryCategory;
  items: DirectoryCategory[];
};

export function categoryName(item: DirectoryCategory, lang: Lang) {
  return lang === "de" ? item.name_de : item.name_ru;
}

/** Groups in directory order; a search keeps the matching entries and the groups they belong to. */
export function groupCategories(
  categories: readonly DirectoryCategory[],
  search: string,
): CategoryGroup[] {
  const query = search.trim().toLocaleLowerCase();
  const matches = (item: DirectoryCategory) =>
    !query ||
    [item.name_de, item.name_ru].some((name) => name.toLocaleLowerCase().includes(query));
  return categories
    .filter((item) => item.parent_key === null)
    .map((group) => {
      const items = categories.filter((item) => item.parent_key === group.key);
      return { group, items: matches(group) ? items : items.filter(matches) };
    })
    .filter(({ group, items }) => matches(group) || items.length > 0);
}

const SERVER_ERRORS: Record<string, [ru: string, de: string]> = {
  "Category already exists": [
    "Категория с таким названием уже есть.",
    "Eine Kategorie mit dieser Bezeichnung gibt es bereits.",
  ],
  "Category is used by documents": [
    "Категория используется в документах.",
    "Die Kategorie wird in Dokumenten verwendet.",
  ],
  "Category name is too long": [
    "Название длиннее 120 символов.",
    "Die Bezeichnung ist länger als 120 Zeichen.",
  ],
  "Category not found": ["Категория не найдена.", "Kategorie nicht gefunden."],
};

export function categoryError(error: unknown, tx: Translate) {
  const known = error instanceof Error ? SERVER_ERRORS[error.message] : undefined;
  return known ? tx(...known) : genericError(error, tx);
}
