import { useSyncExternalStore } from "react";

import type { SpecializationItem } from "@/pages/providers/model/types";

export type CaseSubjectKind = "patient" | "lead" | "unknown";

const subjects = new Map<string, CaseSubjectKind>();
const specializations = new Map<string, readonly SpecializationItem[]>();
const selectedSpecializations = new Map<string, string | null>();
const listeners = new Set<() => void>();

export function publishCaseSubject(caseId: string, kind: CaseSubjectKind) {
  if (subjects.get(caseId) === kind) return;
  subjects.set(caseId, kind);
  for (const listener of listeners) {
    listener();
  }
}

export function publishCaseSpecializations(
  caseId: string,
  items: readonly SpecializationItem[],
) {
  specializations.set(caseId, items);
  const selectedId = selectedSpecializations.get(caseId);
  if (selectedId && !items.some((item) => item.id === selectedId)) {
    selectedSpecializations.set(caseId, null);
  }
  for (const listener of listeners) {
    listener();
  }
}

export function selectCaseSpecialization(
  caseId: string,
  specializationId: string | null,
) {
  if ((selectedSpecializations.get(caseId) ?? null) === specializationId) return;
  selectedSpecializations.set(caseId, specializationId);
  for (const listener of listeners) {
    listener();
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useCaseSubjectKind(caseId: string | undefined): CaseSubjectKind {
  const getSnapshot = () =>
    caseId ? (subjects.get(caseId) ?? "unknown") : "unknown";
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

const EMPTY_SPECIALIZATIONS: readonly SpecializationItem[] = [];

export function useCaseSpecializations(
  caseId: string | undefined,
): readonly SpecializationItem[] {
  const getSnapshot = () =>
    caseId ? (specializations.get(caseId) ?? EMPTY_SPECIALIZATIONS) : EMPTY_SPECIALIZATIONS;
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

export function useSelectedCaseSpecialization(
  caseId: string | undefined,
): string | null {
  const getSnapshot = () =>
    caseId ? (selectedSpecializations.get(caseId) ?? null) : null;
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
