import { ListTodo, Route } from "lucide-react";

import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { OrderFollowupSubTab } from "../sections";

export function OrderFollowupSubNav({
  activeSubTab,
  openTasksCount,
  lang,
  onSelect,
}: {
  activeSubTab: OrderFollowupSubTab;
  openTasksCount: number;
  lang: Lang;
  onSelect: (sub: OrderFollowupSubTab) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const tabs: Array<{
    key: OrderFollowupSubTab;
    label: string;
    count?: number;
    icon: typeof Route;
  }> = [
    {
      key: "milestones",
      label: tx("Наблюдение и результаты", "Nachsorge & Ergebnisse"),
      icon: Route,
    },
    {
      key: "tasks",
      label: tx("Чеклист и задачи", "Checkliste & Aufgaben"),
      count: openTasksCount,
      icon: ListTodo,
    },
  ];

  return (
    <nav
      role="tablist"
      aria-label={tx("Разделы наблюдения и задач", "Nachsorge und Aufgaben")}
      data-testid="order-followup-subnav"
      className="flex flex-wrap gap-1.5 rounded-xl border border-border/70 bg-card p-1.5"
    >
      {tabs.map((tab) => {
        const isActive = activeSubTab === tab.key;
        const Icon = tab.icon;
        return (
          <button
            key={tab.key}
            type="button"
            role="tab"
            aria-selected={isActive}
            data-testid={`order-followup-subtab-${tab.key}`}
            onClick={() => onSelect(tab.key)}
            className={cn(
              "inline-flex min-h-9 items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              isActive
                ? "bg-primary text-primary-foreground shadow-xs"
                : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
            )}
          >
            <Icon className="size-3.5 shrink-0" />
            <span>{tab.label}</span>
            {typeof tab.count === "number" && tab.count > 0 ? (
              <span
                className={cn(
                  "rounded-full px-1.5 py-0.5 text-[10px] font-semibold tabular-nums",
                  isActive
                    ? "bg-primary-foreground/20 text-primary-foreground"
                    : "bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300",
                )}
              >
                {tab.count}
              </span>
            ) : null}
          </button>
        );
      })}
    </nav>
  );
}
