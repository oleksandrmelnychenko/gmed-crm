import type { PortalPatient } from "./portal-patient-context";

type PortalUser = { role: string; portal_mode?: "lead" | "patient" | null; patients?: PortalPatient[] };

export function hasPortalSubscription(user: PortalUser | null, patientId: string | null): boolean {
  if (user?.role !== "patient") return true;
  if (user.portal_mode === "lead") return false;
  const patients = user.patients ?? [];
  const selected = patientId ? patients.find((patient) => patient.id === patientId)
    : patients.length === 1 ? patients[0] : undefined;
  return selected?.has_active_subscription === true;
}

export function isPortalSubscriptionPaused(user: PortalUser | null, patientId: string | null): boolean {
  if (user?.role !== "patient" || user.portal_mode === "lead") return false;
  const patients = user.patients ?? [];
  const selected = patientId ? patients.find((patient) => patient.id === patientId)
    : patients.length === 1 ? patients[0] : undefined;
  return selected?.has_active_subscription !== true && selected?.subscription_paused === true;
}

export function isTariffPortalRoute(pathname: string): boolean {
  return ["/chat"].some((root) => pathname === root || pathname.startsWith(`${root}/`));
}

export function isPortalRouteLocked(user: PortalUser | null, patientId: string | null, pathname: string): boolean {
  if (user?.role !== "patient" || user.portal_mode === "lead") return false;
  if (!isTariffPortalRoute(pathname)) return false;
  return !hasPortalSubscription(user, patientId) && !isPortalSubscriptionPaused(user, patientId);
}

export function canRequestPortalService(user: PortalUser | null, patientId: string | null): boolean {
  return hasPortalSubscription(user, patientId);
}
