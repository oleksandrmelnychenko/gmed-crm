import { Cake } from "lucide-react";
import { useCallback, useEffect, useRef } from "react";
import { useSearchParams } from "react-router-dom";

import { Button } from "@/components/ui/button";
import { useAppToday } from "@/lib/patient-birthdays";

/**
 * «День рождения» in the header opens `?birthday=today`: today's birthdays
 * of active patients (owner 2026-12-10). The list reloads when the Berlin day
 * turns over, so the filter and the row chips follow the new day.
 */
export function usePatientsBirthdayFilter(onDayChange: () => void) {
  const [searchParams, setSearchParams] = useSearchParams();
  const birthdayToday = searchParams.get("birthday") === "today";
  const clearBirthdayFilter = useCallback(() => {
    const next = new URLSearchParams(searchParams);
    next.delete("birthday");
    setSearchParams(next, { replace: true });
  }, [searchParams, setSearchParams]);

  const today = useAppToday();
  const shownDay = useRef(today);
  const onDayChangeRef = useRef(onDayChange);
  useEffect(() => {
    onDayChangeRef.current = onDayChange;
  }, [onDayChange]);
  useEffect(() => {
    if (shownDay.current === today) return;
    shownDay.current = today;
    onDayChangeRef.current();
  }, [today]);

  return { birthdayToday, clearBirthdayFilter };
}

export function PatientsBirthdayFilterBar({ lang, onClear }: { lang: string; onClear: () => void }) {
  const de = lang === "de";
  return (
    <div className="flex items-center gap-2 border-b border-border/60 px-3 py-2">
      <span
        data-testid="patients-birthday-filter"
        className="inline-flex items-center gap-1 rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[11px] font-semibold text-amber-800 dark:text-amber-300"
      >
        <Cake aria-hidden="true" className="size-3 shrink-0" />
        {de ? "Heute Geburtstag" : "День рождения сегодня"}
      </span>
      <Button type="button" variant="ghost" size="sm" onClick={onClear}>
        {de ? "Alle Patienten" : "Все пациенты"}
      </Button>
    </div>
  );
}
