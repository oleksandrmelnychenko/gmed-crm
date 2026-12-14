import { useSyncExternalStore } from "react";

export type PortalPatient = { id: string; name: string; patient_number: string; access_kind?: "self" | "guardian"; has_active_subscription?: boolean;  subscription_paused?: boolean };
type Selection = { userId: string; patientId: string };
const STORAGE_KEY = "gmed-portal-patient";
const listeners = new Set<() => void>();

function readSelection(): Selection | null {
  try {
    const value = JSON.parse(sessionStorage.getItem(STORAGE_KEY) ?? "null") as Selection | null;
    return value && typeof value.userId === "string" && typeof value.patientId === "string" ? value : null;
  } catch {
    return null;
  }
}

let selection = readSelection();

export function getPortalPatientId(userId: string | null | undefined): string | null {
  return userId && selection?.userId === userId ? selection.patientId : null;
}

export function selectPortalPatient(userId: string, patientId: string | null) {
  selection = patientId ? { userId, patientId } : null;
  try {
    if (selection) sessionStorage.setItem(STORAGE_KEY, JSON.stringify(selection));
    else sessionStorage.removeItem(STORAGE_KEY);
  } catch { void 0; }
  listeners.forEach((listener) => listener());
}

export function reconcilePortalPatientSelection(user: { id: string; role: string; patients?: PortalPatient[] }) {
  const patients = user.role === "patient" ? user.patients ?? [] : [];
  const own = patients.filter((patient) => patient.access_kind === "self");
  const previous = getPortalPatientId(user.id);
  const next = patients.some((patient) => patient.id === previous)
    ? previous : own.length === 1 ? own[0].id : patients.length === 1 ? patients[0].id : null;
  selectPortalPatient(user.id, next);
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function isPortalLegalRepresentative(
  user: { role: string; patients?: PortalPatient[] } | null | undefined,
  patientId: string | null | undefined,
): boolean {
  if (!user || user.role !== "patient") return false;
  const patients = user.patients ?? [];
  const selected = patientId ? patients.find((patient) => patient.id === patientId) : undefined;
  if (selected) return selected.access_kind === "guardian";
  return patients.length > 0 && patients.every((patient) => patient.access_kind === "guardian");
}

export function usePortalPatientId(userId: string | null | undefined) {
  return useSyncExternalStore(subscribe, () => getPortalPatientId(userId), () => null);
}
