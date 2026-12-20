import { useSyncExternalStore } from "react";

import type { AppointmentWorkspaceTab } from "./types";

// The card of an appointment and its side navigation live in different parts
// of the shell, so the card tells the navigation here that the open
// appointment is a restricted record (`is_blocked`: a medical visit read by
// the concierge). The server sends nothing for the tabs below in that case.
const RESTRICTED_HIDDEN_TABS: readonly AppointmentWorkspaceTab[] = [
  "coordination",
  "clinical",
  "notes",
];

let restrictedAppointmentId: string | null = null;
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function setRestrictedAppointmentWorkspace(
  appointmentId: string,
  restricted: boolean,
) {
  const next = restricted
    ? appointmentId
    : restrictedAppointmentId === appointmentId
      ? null
      : restrictedAppointmentId;
  if (next === restrictedAppointmentId) return;
  restrictedAppointmentId = next;
  listeners.forEach((listener) => listener());
}

export function isHiddenRestrictedWorkspaceTab(
  tab: string,
  restricted: boolean,
) {
  return (
    restricted &&
    RESTRICTED_HIDDEN_TABS.includes(tab as AppointmentWorkspaceTab)
  );
}

export function useRestrictedAppointmentWorkspace(
  appointmentId: string | null,
) {
  const restrictedId = useSyncExternalStore(
    subscribe,
    () => restrictedAppointmentId,
    () => null,
  );
  return appointmentId !== null && restrictedId === appointmentId;
}
