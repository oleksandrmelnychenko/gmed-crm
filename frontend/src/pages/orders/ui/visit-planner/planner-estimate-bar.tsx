import { memo } from "react";
import { Check, ClipboardList, X } from "lucide-react";

import { cn } from "@/lib/utils";
import { visitDurationLabel, type PlannerEstimateItem } from "../../model/order-visit-planner";

type PlannerEstimateBarProps = {
  lang: string;
  estimateItems: readonly PlannerEstimateItem[];
  selectedEstimateItem: PlannerEstimateItem | null;
  selectedEstimateKey: string | null;
  pendingEstimateCount: number;
  onSelectEstimateKey: (key: string | null) => void;
};

export const PlannerEstimateBar = memo(function PlannerEstimateBar({
  lang,
  estimateItems,
  selectedEstimateItem,
  selectedEstimateKey,
  pendingEstimateCount,
  onSelectEstimateKey,
}: PlannerEstimateBarProps) {
  if (estimateItems.length === 0) return null;
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <div
      data-testid="order-visit-planner-estimate"
      className="space-y-2 rounded-lg border border-border/70 bg-muted/20 px-3 py-2"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 font-semibold text-foreground">
            <ClipboardList aria-hidden="true" className="size-3.5 text-muted-foreground" />
            {tx("По смете", "Aus dem Kostenvoranschlag")}
          </span>
          {pendingEstimateCount > 0 ? (
            <span
              data-testid="order-visit-planner-estimate-summary"
              className="rounded-full border border-amber-200 bg-amber-50/90 px-2 py-0.5 text-[11px] font-medium text-amber-800 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
            >
              {tx(
                `осталось ${pendingEstimateCount} из ${estimateItems.length}`,
                `${pendingEstimateCount} von ${estimateItems.length} offen`,
              )}
            </span>
          ) : (
            <span
              data-testid="order-visit-planner-estimate-summary"
              className="inline-flex items-center gap-1 text-[11px] font-medium text-muted-foreground"
            >
              <Check aria-hidden="true" className="size-3.5 text-emerald-600 dark:text-emerald-400" />
              {tx(
                `все ${estimateItems.length} в плане`,
                `alle ${estimateItems.length} eingeplant`,
              )}
            </span>
          )}
        </div>
        {selectedEstimateItem ? (
          <div className="flex items-center gap-1.5 text-[11px] text-foreground">
            <span>
              {tx(
                `Выбрано: «${selectedEstimateItem.label}» — кликните время в сетке`,
                `Ausgewählt: «${selectedEstimateItem.label}» — Zeit im Raster anklicken`,
              )}
            </span>
            <button
              type="button"
              data-testid="order-visit-planner-estimate-clear"
              onClick={() => onSelectEstimateKey(null)}
              className="inline-flex items-center gap-0.5 rounded border border-border bg-background px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground hover:text-foreground"
            >
              <X aria-hidden="true" className="size-3" />
              {tx("Сбросить", "Aufheben")}
            </button>
          </div>
        ) : pendingEstimateCount > 0 ? (
          <span className="text-[11px] text-muted-foreground">
            {tx(
              "Выберите услугу сметы и кликните время в сетке (или сразу время для приёма вне сметы)",
              "Leistung wählen und Zeit im Raster anklicken (oder direkt Zeit für Termin außerhalb des KV)",
            )}
          </span>
        ) : null}
      </div>
      <div className="flex flex-wrap gap-1.5">
        {estimateItems.map((item) => {
          const selected = selectedEstimateKey === item.key;
          const isPending = item.state === "pending";
          const isDraft = item.state === "draft";
          return (
            <button
              key={item.key}
              type="button"
              data-testid="order-visit-planner-estimate-item"
              data-estimate-state={item.state}
              aria-pressed={selected}
              title={[
                item.subtitle,
                item.label,
                item.durationMinutes ? visitDurationLabel(item.durationMinutes, de) : null,
              ]
                .filter(Boolean)
                .join(" · ")}
              onClick={() => onSelectEstimateKey(selected ? null : item.key)}
              className={cn(
                "inline-flex max-w-[24rem] items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                selected
                  ? "border-foreground bg-foreground text-background shadow-xs"
                  : isPending
                    ? "border-border bg-card text-foreground hover:border-foreground/45 hover:bg-background"
                    : isDraft
                      ? "border-orange-300/80 bg-orange-50/60 text-foreground hover:border-orange-400 dark:border-orange-900 dark:bg-orange-950/30"
                      : "border-border/60 bg-muted/40 text-muted-foreground hover:border-border hover:text-foreground",
              )}
            >
              {isPending ? (
                <span
                  aria-hidden="true"
                  className={cn(
                    "size-1.5 shrink-0 rounded-full",
                    selected ? "bg-background" : "bg-amber-500",
                  )}
                />
              ) : isDraft ? (
                <span
                  aria-hidden="true"
                  className={cn(
                    "size-1.5 shrink-0 rounded-full",
                    selected ? "bg-background" : "bg-orange-500",
                  )}
                />
              ) : (
                <Check
                  aria-hidden="true"
                  className={cn(
                    "size-3 shrink-0",
                    selected ? "text-background" : "text-emerald-600/80 dark:text-emerald-400",
                  )}
                />
              )}
              <span className="truncate font-medium">{item.label}</span>
              {item.durationMinutes ? (
                <span
                  className={cn(
                    "shrink-0 tabular-nums text-[11px]",
                    selected ? "text-background/80" : "text-muted-foreground",
                  )}
                >
                  {visitDurationLabel(item.durationMinutes, de)}
                </span>
              ) : null}
              {item.plannedCount > 1 ? (
                <span
                  className={cn(
                    "shrink-0 tabular-nums text-[11px]",
                    selected ? "text-background/80" : "text-muted-foreground",
                  )}
                >
                  ×{item.plannedCount}
                </span>
              ) : null}
            </button>
          );
        })}
      </div>
    </div>
  );
});
