import { memo } from "react";
import { Check, TriangleAlert } from "lucide-react";

import { plannedDayLabel } from "../../model/order-planned-appointments";
import { draftDoctorsLabel, type DraftVisit } from "../../model/order-visit-planner";
import { draftWhenLabel, type ConflictDisplay } from "./types";

type PlannerDraftListProps = {
  lang: string;
  sortedDrafts: readonly DraftVisit[];
  hasOrderVisits: boolean;
  interpreterNameById: ReadonlyMap<string, string>;
  conflictByDraftKey: ReadonlyMap<string, ConflictDisplay>;
  onSelectDraft: (draft: DraftVisit) => void;
};

export const PlannerDraftList = memo(function PlannerDraftList({
  lang,
  sortedDrafts,
  hasOrderVisits,
  interpreterNameById,
  conflictByDraftKey,
  onSelectDraft,
}: PlannerDraftListProps) {
  if (sortedDrafts.length === 0 && hasOrderVisits) return null;
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <div data-testid="order-visit-planner-plan" className="overflow-hidden rounded-lg border border-border/70">
      {sortedDrafts.length === 0 ? (
        <p className="px-3 py-2.5 text-xs text-muted-foreground">
          {tx("План пуст", "Plan ist leer")}
        </p>
      ) : (
        <>
          <ul className="divide-y divide-border/60 md:hidden">
            {sortedDrafts.map((draft) => {
              const problem = conflictByDraftKey.get(draft.key) ?? null;
              const interpreterText = draft.interpreterNeeded
                ? (draft.interpreterId ? interpreterNameById.get(draft.interpreterId) : null) ||
                  tx("нужен", "benötigt")
                : "—";
              return (
                <li key={draft.key}>
                  <button
                    type="button"
                    data-testid="order-visit-planner-plan-card"
                    onClick={() => onSelectDraft(draft)}
                    className="flex min-h-11 w-full flex-col gap-1.5 px-3 py-2.5 text-left text-[13px] transition-colors hover:bg-muted/30"
                  >
                    <div className="flex flex-wrap items-baseline justify-between gap-2">
                      <span className="font-semibold text-foreground">{plannedDayLabel(draft.date, lang)}</span>
                      <span className="font-mono text-xs tabular-nums text-muted-foreground">{draftWhenLabel(draft, lang)}</span>
                    </div>
                    <div className="min-w-0 break-words font-medium text-foreground">
                      {draftDoctorsLabel(draft)}
                      {draft.title && draft.title !== draftDoctorsLabel(draft) ? (
                        <span className="font-normal text-muted-foreground"> · {draft.title}</span>
                      ) : null}
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <span className="text-muted-foreground">
                        {tx("Переводчик", "Dolmetscher")}: <span className="text-foreground">{interpreterText}</span>
                      </span>
                      <span title={problem?.title}>
                        {problem ? (
                          <span className="inline-flex items-center gap-1 text-rose-700 dark:text-rose-400">
                            <TriangleAlert className="size-3.5 shrink-0" />
                            <span className="break-words">{problem.text}</span>
                          </span>
                        ) : (
                          <Check className="size-4 text-emerald-600" aria-label={tx("без накладок", "keine Überschneidung")} />
                        )}
                      </span>
                    </div>
                  </button>
                </li>
              );
            })}
          </ul>
          <div className="hidden overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] md:block">
            <table className="w-full min-w-[40rem] text-[13px]">
              <thead className="bg-muted/40 text-left text-[11px] uppercase tracking-wide text-muted-foreground">
                <tr>
                  <th className="px-3 py-1.5 font-semibold">{tx("День", "Tag")}</th>
                  <th className="px-3 py-1.5 font-semibold">{tx("Время", "Zeit")}</th>
                  <th className="px-3 py-1.5 font-semibold">{tx("Врач", "Arzt")}</th>
                  <th className="px-3 py-1.5 font-semibold">{tx("Название", "Bezeichnung")}</th>
                  <th className="px-3 py-1.5 font-semibold">{tx("Переводчик", "Dolmetscher")}</th>
                  <th className="px-3 py-1.5 font-semibold" />
                </tr>
              </thead>
              <tbody>
                {sortedDrafts.map((draft) => {
                  const problem = conflictByDraftKey.get(draft.key) ?? null;
                  return (
                    <tr
                      key={draft.key}
                      data-testid="order-visit-planner-plan-row"
                      tabIndex={0}
                      onClick={() => onSelectDraft(draft)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          onSelectDraft(draft);
                        }
                      }}
                      className="cursor-pointer border-t border-border/60 hover:bg-muted/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                    >
                      <td className="px-3 py-1.5">{plannedDayLabel(draft.date, lang)}</td>
                      <td className="px-3 py-1.5 tabular-nums">{draftWhenLabel(draft, lang)}</td>
                      <td className="px-3 py-1.5">{draftDoctorsLabel(draft)}</td>
                      <td className="px-3 py-1.5">{draft.title || "—"}</td>
                      <td className="px-3 py-1.5">
                        {draft.interpreterNeeded
                          ? (draft.interpreterId ? interpreterNameById.get(draft.interpreterId) : null) ||
                            tx("нужен", "benötigt")
                          : "—"}
                      </td>
                      <td className="px-3 py-1.5 text-xs" title={problem?.title}>
                        {problem ? (
                          <span className="inline-flex items-center gap-1 text-rose-700 dark:text-rose-400">
                            <TriangleAlert className="size-3.5" />
                            {problem.text}
                          </span>
                        ) : (
                          <Check className="size-4 text-emerald-600" aria-label={tx("без накладок", "keine Überschneidung")} />
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </>
      )}
    </div>
  );
});
