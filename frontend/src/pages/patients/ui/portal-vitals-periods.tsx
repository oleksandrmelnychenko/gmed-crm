import { portalText, type PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";

import { VITAL_PERIODS, type VitalPeriod } from "./portal-vitals-model";

/** The stretch of time all charts show. */
export function VitalPeriods({ lang, value, onChange }: { lang: PortalLang; value: VitalPeriod; onChange: (period: VitalPeriod) => void }) {
  const labels = portalText<Record<VitalPeriod, string>>(lang, {
    de: { week: "7 Tage", month: "30 Tage", quarter: "3 Monate", year: "Jahr", all: "Alles" },
    ru: { week: "7 дней", month: "30 дней", quarter: "3 месяца", year: "Год", all: "Всё" },
    en: { week: "7 days", month: "30 days", quarter: "3 months", year: "Year", all: "All" },
    es: { week: "7 días", month: "30 días", quarter: "3 meses", year: "Año", all: "Todo" },
  });
  return (
    <div className="flex flex-wrap gap-0.5 rounded-md bg-muted/40 p-0.5" role="group">
      {VITAL_PERIODS.map((period) => (
        <button
          key={period}
          type="button"
          aria-pressed={value === period}
          className={cn(
            "min-h-9 rounded px-2.5 text-xs text-muted-foreground transition-colors hover:text-foreground sm:min-h-7 pointer-coarse:min-h-11",
            value === period && "bg-card font-medium text-foreground shadow-sm",
          )}
          onClick={() => onChange(period)}
        >
          {labels[period]}
        </button>
      ))}
    </div>
  );
}
