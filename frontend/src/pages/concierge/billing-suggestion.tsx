import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

/** What the author of a receipt proposes; Billing decides. */
export type BillingSuggestion = "patient" | "agency";

export const billingSuggestionCopy = {
  de: { label: "Vorschlag für die Abrechnung", patient: "Zulasten des Patienten", agency: "Kosten der Agentur", none: "Kein Vorschlag" },
  ru: { label: "Предложение для Billing", patient: "В счёт пациенту", agency: "Расход агентства", none: "Не указано" },
} as const;

/** Optional: a second press takes the proposal back. */
export function BillingSuggestionChoice({ value, lang, disabled, className, onChange }: {
  value: BillingSuggestion | null;
  lang: Lang;
  disabled: boolean;
  className?: string;
  onChange: (value: BillingSuggestion | null) => void;
}) {
  const labels = billingSuggestionCopy[lang];
  return (
    <div className={cn("grid gap-1 text-xs text-muted-foreground", className)} role="group" aria-label={labels.label} data-testid="billing-suggestion">
      <span className="font-mono font-medium">{labels.label}</span>
      <div className="grid grid-cols-2 gap-2">
        {(["patient", "agency"] as const).map((option) => (
          <button
            key={option}
            type="button"
            aria-pressed={value === option}
            disabled={disabled}
            className={cn(
              "flex min-h-10 w-full items-center justify-center rounded-md border border-input bg-field px-2 py-2 text-center text-sm leading-tight text-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30 disabled:opacity-60 pointer-coarse:min-h-12",
              value === option && "border-primary bg-primary/10 font-medium",
            )}
            onClick={() => onChange(value === option ? null : option)}
          >
            {labels[option]}
          </button>
        ))}
      </div>
    </div>
  );
}
