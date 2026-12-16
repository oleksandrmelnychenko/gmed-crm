import { memo } from "react";
import { CircleCheck, LoaderCircle, TriangleAlert } from "lucide-react";

import { plannedVisitsDeltaGross } from "@/components/order-budget/order-budget";
import { OrderBudgetLine, type useOrderBudget } from "@/components/order-budget/order-budget-indicator";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";

type PlannerFooterProps = {
  lang: string;
  draftMode: boolean;
  draftCount: number;
  conflictCount: number;
  missingTitle: boolean;
  checking: boolean;
  saving: boolean;
  draftDirty: boolean;
  blocked: boolean;
  budget: ReturnType<typeof useOrderBudget>;
  onClear: () => void;
  onSaveDraft: () => void;
  onCreateAll: () => void;
};

function PlannerConflictSummary({
  conflictCount,
  draftCount,
  checking,
  missingTitle,
  tx,
}: {
  conflictCount: number;
  draftCount: number;
  checking: boolean;
  missingTitle: boolean;
  tx: (ru: string, german: string) => string;
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5" data-testid="order-visit-planner-conflicts" aria-live="polite">
      {conflictCount > 0 ? (
        <StatusChip tone="error" className="whitespace-normal">
          <TriangleAlert aria-hidden="true" />
          {tx(
            `Накладки: ${conflictCount}. Перетащите блок или измените время.`,
            `Überschneidungen: ${conflictCount}. Block verschieben oder Zeit ändern.`,
          )}
        </StatusChip>
      ) : draftCount > 0 && !checking ? (
        <StatusChip tone="success">
          <CircleCheck aria-hidden="true" />
          {tx("Накладок нет", "Keine Überschneidungen")}
        </StatusChip>
      ) : null}
      {missingTitle ? (
        <StatusChip tone="error">
          <TriangleAlert aria-hidden="true" />
          {tx("У приёма нет названия", "Ein Termin hat keine Bezeichnung")}
        </StatusChip>
      ) : null}
    </div>
  );
}

export const PlannerFooter = memo(function PlannerFooter({
  lang,
  draftMode,
  draftCount,
  conflictCount,
  missingTitle,
  checking,
  saving,
  draftDirty,
  blocked,
  budget,
  onClear,
  onSaveDraft,
  onCreateAll,
}: PlannerFooterProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <div
      data-testid="order-visit-planner-footer"
      className="flex flex-wrap items-center justify-between gap-3"
    >
      <PlannerConflictSummary
        conflictCount={conflictCount}
        draftCount={draftCount}
        checking={checking}
        missingTitle={missingTitle}
        tx={tx}
      />
      {!draftMode && draftCount > 0 ? (
        <OrderBudgetLine
          budget={budget}
          lang={de ? "de" : "ru"}
          deltaGross={(loaded) => plannedVisitsDeltaGross(loaded, draftCount)}
          testId="order-visit-planner-budget"
        />
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        {draftCount > 0 ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-9"
            disabled={saving}
            onClick={onClear}
          >
            {tx("Очистить", "Leeren")}
          </Button>
        ) : null}
        {draftMode ? (
          <Button
            type="button"
            className="h-9 gap-1.5"
            data-testid="order-visit-planner-save-draft"
            disabled={!draftDirty || missingTitle || saving}
            onClick={onSaveDraft}
          >
            {saving ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {tx(`Сохранить черновик (${draftCount})`, `Entwurf speichern (${draftCount})`)}
          </Button>
        ) : (
          <Button
            type="button"
            className="h-9 gap-1.5"
            data-testid="order-visit-planner-create"
            disabled={blocked}
            onClick={onCreateAll}
          >
            {saving || checking ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {tx(`Создать все приёмы (${draftCount})`, `Alle Termine anlegen (${draftCount})`)}
          </Button>
        )}
      </div>
    </div>
  );
});
