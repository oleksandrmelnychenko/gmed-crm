import { localizeDocumentCategory } from "@/lib/required-document-labels";
import { categoriesWithoutSpecialties } from "@/pages/documents/model/medical-specialty";
import type { CategoryOption } from "@/pages/documents/model/types";

import { orderCategoryTree } from "./document-category-tree";

/** What can be chosen now, plus the stored value even if the directory no longer offers it. */
export function mergeCategories(
  categories: CategoryOption[],
  currentCategory: string,
) {
  const merged = categories.filter(
    (category) => category.selectable !== false || category.key === currentCategory,
  );
  if (currentCategory && !categories.some((item) => item.key === currentCategory)) {
    merged.unshift({
      key: currentCategory,
      label: currentCategory,
      label_de: currentCategory,
      level: "type",
      sort_order: -1,
    });
  }
  return orderCategoryTree(merged);
}

export function documentCategoryChoices(
  categories: CategoryOption[],
  currentCategory: string,
) {
  return orderCategoryTree(
    categoriesWithoutSpecialties(mergeCategories(categories, currentCategory)),
  );
}

export function categoryChoiceLabel(
  category: CategoryOption & { depth: number },
  lang: "de" | "ru",
  l: (key: string) => string,
) {
  const label = localizeDocumentCategory(category, lang, l);
  const prefix = category.short_code ? `${category.short_code} · ` : "";
  const indent = category.depth > 0 ? `${"—".repeat(category.depth)} ` : "";
  return `${indent}${prefix}${label}`;
}
