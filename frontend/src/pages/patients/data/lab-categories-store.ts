import { useSyncExternalStore } from "react";

import { apiFetch, clearApiCache } from "@/lib/api";

import {
  labCategoryDecisions,
  type LabAnalyteKind,
  type LabCategoryDecision,
  type LabCategoryDecisions,
  type LabCategoryId,
} from "../model/lab-categories";
import { labUnits, type LabUnits } from "../model/lab-units";
import { labAliases, type LabAlias, type LabAliases } from "../model/lab-names";

// The decisions hold for every patient, so the open screens share one copy: a
// change in one card is a change in the table, the import and the directory.
let current: LabCategoryDecisions = labCategoryDecisions([]);
let currentAliases: LabAliases = labAliases([]);
let currentUnits: LabUnits = labUnits([]);
const listeners = new Set<() => void>();

export interface LabDirectory {
  categories?: LabCategoryDecision[] | null;
  aliases?: LabAlias[] | null;
  units?: { analyte_key: string; unit: string }[] | null;
}

export function receiveLabDirectory(directory: LabDirectory) {
  if (directory.categories) current = labCategoryDecisions(directory.categories);
  if (directory.aliases) currentAliases = labAliases(directory.aliases);
  if (directory.units) currentUnits = labUnits(directory.units);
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

export function useLabAliases(): LabAliases {
  return useSyncExternalStore(subscribe, () => currentAliases, () => currentAliases);
}

export function useLabUnits(): LabUnits {
  return useSyncExternalStore(subscribe, () => currentUnits, () => currentUnits);
}

/** The unit an analyte is shown in from now on, in every card. `null`: as the documents print it. */
export async function saveLabUnit(analyteName: string, unit: string | null) {
  const directory = await apiFetch<LabDirectory>("/lab-analytes/unit", {
    method: "PUT",
    body: JSON.stringify({ analyte_name: analyteName, unit }),
  });
  clearApiCache("/patients");
  receiveLabDirectory(directory);
}

async function changeLabNames(method: "POST" | "DELETE", body: object) {
  const directory = await apiFetch<LabDirectory>("/lab-analytes/names", { method, body: JSON.stringify(body) });
  clearApiCache("/patients");
  receiveLabDirectory(directory);
}

/** Several names are one analyte from now on, in every card and every document to come. */
export const joinLabAnalytes = (names: readonly string[], target: string) =>
  changeLabNames("POST", { analyte_names: names, target_name: target });

export const splitLabAnalyte = (aliasName: string) => changeLabNames("DELETE", { alias_name: aliasName });

export async function saveLabCategory(analyteName: string, kind: LabAnalyteKind, category: LabCategoryId) {
  const directory = await apiFetch<LabDirectory>("/lab-analytes", {
    method: "PUT",
    body: JSON.stringify({ analyte_name: analyteName, kind, category }),
  });
  clearApiCache("/patients");
  receiveLabDirectory(directory);
}

export interface LabAnalyteUse {
  analyte_name: string;
  /** What the documents call it. */
  document_analyte_name?: string;
  unit: string | null;
  panel: string | null;
  result_count: number;
}

export async function fetchLabAnalytes(): Promise<LabAnalyteUse[]> {
  const response = await apiFetch<LabDirectory & { items: LabAnalyteUse[] }>("/lab-analytes", { forceFresh: true });
  receiveLabDirectory(response);
  return response.items;
}
