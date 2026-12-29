import { useEffect, useSyncExternalStore } from "react";

import { apiFetch, clearApiCache } from "@/lib/api";

export interface ExaminationTypeItem {
  id: string;
  name_de: string;
  name_ru: string;
  /** Parts of a title that tell the type where nobody chose one. */
  words: string[];
  selectable: boolean;
  custom: boolean;
  examination_count: number;
}

export interface ExaminationTypeDraft {
  name_de: string;
  name_ru: string;
  words: string[];
  selectable: boolean;
}

// One directory for all open screens: a type added there is in every form at once.
let current: readonly ExaminationTypeItem[] = [];
let loading: Promise<readonly ExaminationTypeItem[]> | null = null;
const listeners = new Set<() => void>();

export function loadExaminationTypes(fresh = false): Promise<readonly ExaminationTypeItem[]> {
  if (loading && !fresh) return loading;
  const request = apiFetch<{ items: ExaminationTypeItem[] }>("/examination-types", { forceFresh: true })
    .then(({ items }) => {
      current = items;
      for (const listener of listeners) listener();
      return current;
    })
    .catch((error: unknown) => {
      loading = null;
      throw error;
    });
  loading = request;
  return request;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useExaminationTypes(): readonly ExaminationTypeItem[] {
  useEffect(() => {
    void loadExaminationTypes().catch(() => undefined);
  }, []);
  return useSyncExternalStore(subscribe, () => current, () => current);
}

async function change(path: string, method: string, body?: ExaminationTypeDraft) {
  await apiFetch(path, { method, ...(body ? { body: JSON.stringify(body) } : {}) });
  clearApiCache("/patients");
  await loadExaminationTypes(true);
}

export const saveExaminationType = (id: string | undefined, draft: ExaminationTypeDraft) =>
  id ? change(`/examination-types/${encodeURIComponent(id)}`, "PUT", draft) : change("/examination-types", "POST", draft);

export const deleteExaminationType = (id: string) =>
  change(`/examination-types/${encodeURIComponent(id)}`, "DELETE");

/** What a form offers: the types in use now and the one already chosen. */
export function examinationTypeOptions(types: readonly ExaminationTypeItem[], chosen: string | null | undefined, lang: "ru" | "de") {
  return types
    .filter((type) => type.selectable || type.id === chosen)
    .map((type) => ({ value: type.id, label: lang === "de" ? type.name_de : type.name_ru }));
}
