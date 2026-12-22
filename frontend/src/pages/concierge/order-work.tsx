import { useState } from "react";
import { Plus, Wallet } from "lucide-react";

import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { useAuth } from "@/lib/auth";
import type { Lang } from "@/lib/i18n";

import { LinkedTasksSection } from "./linked-tasks-section";
import { MyExpensesPanel } from "./my-expenses-panel";
import { ConciergeOrderAppointments } from "./order-appointments";
import { QuickExpenseDialog } from "./quick-expense-dialog";

const copy = {
  de: {
    tasks: "Meine Aufgaben zum Auftrag",
    noTasks: "Keine Aufgaben",
    expenses: "Meine Auslagen zum Auftrag",
    quickExpense: "Schnelle Auslage",
  },
  ru: {
    tasks: "Мои задачи по заказу",
    noTasks: "Задач нет",
    expenses: "Мои расходы по заказу",
    quickExpense: "Быстрый расход",
  },
} as const satisfies Record<Lang, Record<string, string>>;

/** The concierge's own work on one order: his tasks and his receipts. */
export function ConciergeOrderWork({
  orderId,
  patientId,
  patientName,
  canAdd,
  lang,
}: {
  orderId: string;
  patientId: string;
  patientName: string;
  /** A cancelled order takes no new tasks or receipts. */
  canAdd: boolean;
  lang: Lang;
}) {
  const labels = copy[lang];
  const { user } = useAuth();
  const [quickOpen, setQuickOpen] = useState(false);
  const [savedCount, setSavedCount] = useState(0);
  // Apart from savedCount: that one is the list's key and would close the open card.
  const [taskChanges, setTaskChanges] = useState(0);
  const [openedTaskId, setOpenedTaskId] = useState<string | null>(null);

  // The order itself is read-only for him; his own tasks and receipts are not.
  return (
    <WritableScope>
      <ConciergeOrderAppointments orderId={orderId} lang={lang} />
      <LinkedTasksSection
        key={`tasks-${savedCount}`}
        className="rounded-xl border border-border/70"
        patientId={patientId}
        patientName={patientName}
        orderId={orderId}
        ownOnly
        readOnly={!canAdd}
        heading={labels.tasks}
        emptyText={labels.noTasks}
        openTaskId={openedTaskId}
        onOpenTaskHandled={() => setOpenedTaskId(null)}
        onTaskChanged={() => setTaskChanges((current) => current + 1)}
      />
      <section
        className="overflow-hidden rounded-xl border border-border/70 bg-card"
        data-testid="concierge-order-expenses"
      >
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-3 py-2">
          <h3 className="text-sm font-semibold tracking-tight text-foreground">
            <SectionHeading icon={Wallet}>{labels.expenses}</SectionHeading>
          </h3>
          {canAdd && user ? (
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-lg"
              data-testid="concierge-order-quick-expense"
              onClick={() => setQuickOpen(true)}
            >
              <Plus className="size-3.5" />
              {labels.quickExpense}
            </Button>
          ) : null}
        </div>
        <MyExpensesPanel orderId={orderId} patientId={patientId} reloadToken={savedCount + taskChanges} onOpenTask={setOpenedTaskId} />
      </section>
      {user ? (
        <QuickExpenseDialog
          open={quickOpen}
          onOpenChange={setQuickOpen}
          currentUserId={user.id}
          lang={lang}
          initialPatientId={patientId}
          initialPatientName={patientName}
          initialOrderId={orderId}
          onSaved={() => setSavedCount((current) => current + 1)}
          onDiscarded={() => setSavedCount((current) => current + 1)}
        />
      ) : null}
    </WritableScope>
  );
}
