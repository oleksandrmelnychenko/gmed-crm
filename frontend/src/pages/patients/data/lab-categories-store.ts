import { useSyncExternalStore } from "react";

import { apiFetch, clearApiCache } from "@/lib/api";

import {
  labCategoryDecisions,
  type LabAnalyteKind,
  type LabCategoryDecision,
  type LabCategoryDecisions,
  type LabCategoryId,
} from "../model/lab-categories";

// The decisions hold for every patient, so the open screens share one copy: a
// change in one card is a change in the table, the import and the directory.
let current: LabCategoryDecisions = labCategoryDecisions([]);
const listeners = new Set<() => void>();

export function receiveLabCategories(list: readonly LabCategoryDecision[] | null | undefined) {
  if (!list) return;
  current = labCategoryDecisions(list);
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useLabCategories(): LabCategoryDecisions {
  return useSyncExternalStore(subscribe, () => current, () => current);
}

export async function saveLabCategory(analyteName: string, kind: LabAnalyteKind, category: LabCategoryId) {
  const { categories } = await apiFetch<{ categories: LabCategoryDecision[] }>("/lab-analytes", {
    method: "PUT",
    body: JSON.stringify({ analyte_name: analyteName, kind, category }),
  });
  clearApiCache("/patients");
  receiveLabCategories(categories);
}

export interface LabAnalyteUse {
  analyte_name: string;
  unit: string | null;
  panel: string | null;
  result_count: number;
}

export async function fetchLabAnalytes(): Promise<LabAnalyteUse[]> {
  const response = await apiFetch<{ items: LabAnalyteUse[]; categories: LabCategoryDecision[] }>("/lab-analytes", { forceFresh: true });
  receiveLabCategories(response.categories);
  return response.items;
}
