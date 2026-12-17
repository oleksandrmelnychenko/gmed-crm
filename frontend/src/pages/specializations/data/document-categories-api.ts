import { apiFetch, clearApiCache } from "@/lib/api";

export type DirectoryCategory = {
  key: string;
  parent_key: string | null;
  name_de: string;
  name_ru: string;
  selectable: boolean;
  custom: boolean;
  document_count: number;
};

export type CategoryDraft = {
  parentKey: string;
  nameDe: string;
  nameRu: string;
  selectable: boolean;
};

const PATH = "/documents/category-directory";

export function fetchDirectoryCategories() {
  return apiFetch<DirectoryCategory[]>(PATH);
}

async function change(path: string, method: string, body?: unknown) {
  await apiFetch(path, {
    method,
    ...(body ? { body: JSON.stringify(body) } : {}),
  });
  clearApiCache("/documents");
  clearApiCache("/patients");
}

export function saveDirectoryCategory(item: DirectoryCategory | undefined, draft: CategoryDraft) {
  const names = { name_de: draft.nameDe, name_ru: draft.nameRu };
  return item
    ? change(`${PATH}/${item.key}`, "PUT", { ...names, selectable: draft.selectable })
    : change(PATH, "POST", { ...names, parent_key: draft.parentKey });
}

export function deleteDirectoryCategory(item: DirectoryCategory) {
  return change(`${PATH}/${item.key}`, "DELETE");
}
