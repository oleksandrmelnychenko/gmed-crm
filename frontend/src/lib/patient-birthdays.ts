import { useEffect, useState } from "react";

import { addDaysToDateKey, appDateKey, appDayStart } from "@/lib/app-time-zone";

/**
 * Patients' birthdays for staff (owner request 2026-12-10): the header
 * «День рождения · N», the list filter `?birthday=today` and the chip of the
 * list row. The rule mirrors crates/server/src/services/patient_birthdays.rs:
 * same month and day on the Berlin calendar day, one year old at least; born
 * on 29 February, on 28 February in other years.
 */
export const PATIENT_BIRTHDAYS_TODAY_PATH = "/patients/birthdays/today";
export const PATIENTS_BIRTHDAY_TODAY_HREF = "/patients?birthday=today";
export const BIRTHDAY_NOTIFICATION_KIND = "patient_birthday";

const DATE_KEY = /^(\d{4})-(\d{2})-(\d{2})$/;

/** The age the patient turns on `todayKey`, or null when it is not the birthday. */
export function birthdayAgeOn(
  birthDate: string | null | undefined,
  todayKey: string,
): number | null {
  const birth = DATE_KEY.exec(birthDate?.trim() ?? "");
  const today = DATE_KEY.exec(todayKey);
  if (!birth || !today) return null;
  const age = Number(today[1]) - Number(birth[1]);
  if (age < 1) return null;
  const sameDay = birth[2] === today[2] && birth[3] === today[3];
  const leapDayMoved =
    birth[2] === "02"
    && birth[3] === "29"
    && today[2] === "02"
    && today[3] === "28"
    && addDaysToDateKey(todayKey, 1).slice(5) === "03-01";
  return sameDay || leapDayMoved ? age : null;
}

/** Delay until a few seconds after the next Berlin midnight. */
export function msUntilNextBerlinDay(now: Date = new Date()): number {
  const next = appDayStart(addDaysToDateKey(appDateKey(now), 1)).getTime() + 3_000;
  return Math.max(1_000, next - now.getTime());
}

/**
 * Today's Berlin date key; changes just after Berlin midnight, and on focus
 * or when the tab becomes visible again (timers of a hidden tab stall).
 */
export function useAppToday(): string {
  const [today, setToday] = useState(() => appDateKey());

  useEffect(() => {
    let timer = 0;
    const recheck = () => {
      setToday(appDateKey());
      window.clearTimeout(timer);
      timer = window.setTimeout(recheck, msUntilNextBerlinDay());
    };
    timer = window.setTimeout(recheck, msUntilNextBerlinDay());
    const onVisible = () => {
      if (document.visibilityState === "visible") recheck();
    };
    window.addEventListener("focus", recheck);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", recheck);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, []);

  return today;
}
