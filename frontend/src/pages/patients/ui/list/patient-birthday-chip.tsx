import { Cake } from "lucide-react";
import type { ReactNode } from "react";

import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { birthdayAgeOn } from "@/lib/patient-birthdays";

/**
 * «День рождения · 46» in the collapsed list row when the patient has a
 * birthday today (Berlin), the birth date as the tooltip (owner 2026-12-10);
 * null on other days.
 */
export function patientBirthdayChip(
  birthDate: string | null | undefined,
  lang: "ru" | "de",
  todayKey: string = appDateKey(),
): ReactNode {
  const age = birthdayAgeOn(birthDate, todayKey);
  if (age === null || !birthDate) return null;
  const label = lang === "de" ? "Geburtstag" : "День рождения";
  return (
    <span
      data-testid="patient-birthday-chip"
      title={formatAppDate(`${birthDate.trim()}T12:00:00Z`)}
      className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[10px] font-semibold leading-4 text-amber-800 dark:border-amber-400/25 dark:bg-amber-400/10 dark:text-amber-300"
    >
      <Cake aria-hidden="true" className="size-3 shrink-0" />
      {label}
      <span className="tabular-nums">· {age}</span>
    </span>
  );
}
