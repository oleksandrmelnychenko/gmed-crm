import { Cake } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { apiFetch } from "@/lib/api";
import {
  BIRTHDAY_NOTIFICATION_KIND,
  PATIENT_BIRTHDAYS_TODAY_PATH,
  PATIENTS_BIRTHDAY_TODAY_HREF,
  useAppToday,
} from "@/lib/patient-birthdays";
import { hasCapability, type Actor } from "@/lib/permissions";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

const REALTIME_EVENTS = [
  // The day's bell notices arrive at Berlin midnight.
  "notification.created",
  "patient.created",
  "patient.updated",
  "patient.deleted",
  "patient.deactivated",
  "patient.activated",
  "realtime.resync_required",
] as const;

/**
 * «День рождения · N» in the staff header (owner 2026-12-10): today's
 * birthdays of the patients the user sees, hidden at zero; opens the
 * patients list filtered to them. Turns over at Berlin midnight.
 */
export function BirthdaysHeaderPill({ user, lang }: { user: Actor; lang: string }) {
  const enabled = hasCapability(user, "patients.view");
  const today = useAppToday();
  const [count, setCount] = useState(0);
  const requestId = useRef(0);
  const { staffGo } = useStaffNavigate();

  const load = useCallback(() => {
    if (!enabled) return;
    const id = ++requestId.current;
    void apiFetch<{ count: number }>(PATIENT_BIRTHDAYS_TODAY_PATH, { forceFresh: true })
      .then((payload) => {
        if (id === requestId.current) setCount(payload?.count ?? 0);
      })
      .catch(() => undefined);
  }, [enabled]);

  useEffect(() => {
    if (!enabled) {
      setCount(0);
      return;
    }
    load();
  }, [enabled, load, today]);

  useDebouncedRealtimeSubscription(REALTIME_EVENTS, (_event, events) => {
    const relevant = events.some(
      (event) =>
        event.type !== "notification.created"
        || event.payload?.kind === BIRTHDAY_NOTIFICATION_KIND,
    );
    if (relevant) load();
  }, 500);

  if (!enabled || count <= 0) return null;
  const label = lang === "de" ? "Geburtstag" : "День рождения";

  return (
    <button
      type="button"
      data-testid="birthdays-header-pill"
      onClick={() => staffGo(PATIENTS_BIRTHDAY_TODAY_HREF)}
      className="hidden h-7 items-center gap-1.5 whitespace-nowrap rounded-full border border-amber-500/30 bg-amber-500/10 px-2.5 text-[11px] font-semibold text-amber-800 hover:bg-amber-500/15 sm:inline-flex dark:border-amber-400/25 dark:bg-amber-400/10 dark:text-amber-300"
    >
      <Cake aria-hidden="true" className="size-3.5 shrink-0" />
      {label}
      <span className="tabular-nums">· {count}</span>
    </button>
  );
}
