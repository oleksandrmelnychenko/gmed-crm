import { memo } from "react";
import { Check, ChevronLeft, ChevronRight, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { gridRangeLabel } from "../../model/order-visit-planner";

type PlannerHeaderProps = {
  lang: string;
  draftMode: boolean;
  draftCount: number;
  step: number;
  blocked: boolean;
  saving: boolean;
  checking: boolean;
  days: readonly string[];
  onCreateAll: () => void;
  onPrevWeek: () => void;
  onNextWeek: () => void;
};

export const PlannerHeader = memo(function PlannerHeader({
  lang,
  draftMode,
  draftCount,
  step,
  blocked,
  saving,
  checking,
  days,
  onCreateAll,
  onPrevWeek,
  onNextWeek,
}: PlannerHeaderProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const steps = [
    tx("Кликните время в сетке", "Uhrzeit im Raster anklicken"),
    tx("Выберите врача", "Arzt wählen"),
    draftMode
      ? tx("Сохраните черновик", "Entwurf speichern")
      : tx("Создайте все приёмы", "Alle Termine anlegen"),
  ];

  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <ol className="flex flex-wrap gap-1.5" data-testid="order-visit-planner-steps">
        {steps.map((label, index) => {
          const number = index + 1;
          const done = number < step;
          const current = number === step;
          if (number === 3 && current && !draftMode) {
            return (
              <li key={label} aria-current="step">
                <Button
                  type="button"
                  size="sm"
                  className="h-7 gap-1.5 rounded-full bg-orange-500 px-2.5 text-xs text-white hover:bg-orange-600"
                  data-testid="order-visit-planner-create-step"
                  disabled={blocked}
                  onClick={onCreateAll}
                >
                  {saving || checking ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : (
                    <span className="grid size-5 place-items-center rounded-full bg-white/25 text-[11px] font-semibold">3</span>
                  )}
                  {tx(`Создать все приёмы (${draftCount})`, `Alle Termine anlegen (${draftCount})`)}
                </Button>
              </li>
            );
          }
          return (
            <li
              key={label}
              aria-current={current ? "step" : undefined}
              className={cn(
                "flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs",
                current ? "border-orange-500 text-foreground" : "border-border/70 text-muted-foreground",
              )}
            >
              <span
                className={cn(
                  "grid size-5 place-items-center rounded-full text-[11px] font-semibold",
                  done ? "bg-emerald-600 text-white" : current ? "bg-orange-500 text-white" : "bg-muted",
                )}
              >
                {done ? <Check className="size-3" /> : number}
              </span>
              {label}
            </li>
          );
        })}
      </ol>
      <span
        data-testid="order-visit-planner-legend"
        className="inline-flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground"
      >
        <span className="inline-flex items-center gap-1.5">
          <span aria-hidden="true" className="inline-block h-3 w-4 rounded-sm border border-slate-300 bg-white shadow-sm dark:border-slate-700 dark:bg-slate-900" />
          {tx("приём пациента", "Termin des Patienten")}
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span aria-hidden="true" className="inline-block h-3 w-4 rounded-sm border border-teal-300 bg-teal-50 shadow-sm dark:border-teal-800 dark:bg-teal-950/40" />
          {tx("немедицинский приём", "nicht-medizinischer Termin")}
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span
            aria-hidden="true"
            className="inline-block h-3 w-4 rounded-sm border border-border bg-card bg-[repeating-linear-gradient(135deg,var(--color-muted)_0_3px,transparent_3px_6px)]"
          />
          {tx("занято у врача или переводчика", "Arzt oder Dolmetscher belegt")}
        </span>
      </span>
      <div className="flex items-center gap-1">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          aria-label={tx("Предыдущая неделя", "Vorherige Woche")}
          onClick={onPrevWeek}
        >
          <ChevronLeft className="size-4" />
        </Button>
        <span className="px-1 text-center text-xs font-medium tabular-nums whitespace-nowrap" data-testid="order-visit-planner-range">
          {gridRangeLabel(days)}
        </span>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          aria-label={tx("Следующая неделя", "Nächste Woche")}
          onClick={onNextWeek}
        >
          <ChevronRight className="size-4" />
        </Button>
      </div>
    </div>
  );
});
