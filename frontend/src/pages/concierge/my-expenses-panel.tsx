import { useCallback, useEffect, useState } from "react";
import { CreditCard, LoaderCircle, RefreshCw } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SelectField } from "@/components/ui/select-field";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang, type Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { localizeTaskTitle } from "@/lib/task-labels";
import { cn } from "@/lib/utils";
import { hasAdvanceFigures } from "@/pages/company-finance/concierge-advances-model";

import {
  filterMyExpenses,
  getMyExpenses,
  myExpenseMonths,
  myExpensesOfOrder,
  myExpenseChips,
  myExpensePayer,
  type MyAdvanceBalance,
  type MyAdvanceMove,
  type MyExpenseChip,
  type MyExpenseFilter,
  type MyExpenseItem,
  type MyExpenseTotals,
  type MyExpensesResponse,
  hasOwnMoneyReceipts,
} from "./my-expenses-api";
import { payerCopy } from "./payer-choice";

const copy = {
  de: {
    noOrder: "Auftrag nicht gewählt",
    spentOwn: "Selbst ausgelegt",
    reimbursedTotal: "Erstattet",
    outstanding: "Noch offen",
    refresh: "Aktualisieren",
    all: "Alle",
    outcome_open: "Kostenträger noch offen",
    outcome_patient: "Zulasten des Patienten",
    outcome_agency: "Zulasten der Agentur",
    declined: "Abgelehnt",
    state: "Status",
    month: "Monat",
    allMonths: "Alle Monate",
    found: "Gefunden",
    loading: "Wird geladen…",
    loadFailed: "Auslagen konnten nicht geladen werden",
    empty: "Keine Auslagen",
    noVendor: "Ohne Anbieter",
    paidBy: "Bezahlt von",
    self: "Selbst",
    advance: "GMED-Vorschuss",
    advanceHolds: "Vorschuss in der Hand",
    advanceOwed: "GMED schuldet Ihnen",
    advanceIssued: "Erhalten",
    advanceSpent: "Bestätigte Belege",
    advancePending: "Zur Prüfung",
    advanceReturned: "Zurückgegeben",
    advanceMoves: "Erhalten und zurückgegeben",
    patient: "Patient",
    agency: "GMED",
    unpaid: "Unbezahlt",
    reimbursed: "Erstattet",
    notReimbursed: "Nicht erstattet",
    pending_review: "Zur Prüfung",
    posted: "Bestätigt",
    rejected: "Abgelehnt",
    reversed: "Storniert",
  },
  ru: {
    noOrder: "Заказ не выбран",
    spentOwn: "Потрачено своих",
    reimbursedTotal: "Возмещено",
    outstanding: "Ещё не вернули",
    refresh: "Обновить",
    all: "Все",
    outcome_open: "Кто платит, ещё не решено",
    outcome_patient: "В счёт пациенту",
    outcome_agency: "За счёт агентства",
    declined: "Отклонено",
    state: "Статус",
    month: "Месяц",
    allMonths: "Все месяцы",
    found: "Найдено",
    loading: "Загрузка…",
    loadFailed: "Не удалось загрузить расходы",
    empty: "Расходов нет",
    noVendor: "Без поставщика",
    paidBy: "Кто оплатил",
    self: "Сам",
    advance: "Из выданных GMED",
    advanceHolds: "На руках от GMED",
    advanceOwed: "GMED должен вам",
    advanceIssued: "Получено",
    advanceSpent: "Подтверждённые чеки",
    advancePending: "На проверке",
    advanceReturned: "Возвращено",
    advanceMoves: "Получено и возвращено",
    patient: "Пациент",
    agency: "GMED",
    unpaid: "Не оплачено",
    reimbursed: "Возмещено",
    notReimbursed: "Не возмещено",
    pending_review: "На проверке",
    posted: "Подтверждено",
    rejected: "Отклонено",
    reversed: "Сторнировано",
  },
} satisfies Record<Lang, Record<string, string>>;

type Labels = (typeof copy)[Lang];

function money(value: string, currency: string) {
  const amount = Number(value);
  if (!Number.isFinite(amount)) return `${value} ${currency}`;
  return formatMoneyAmount(amount, currency || "EUR");
}

function chipClassName(chip: MyExpenseChip) {
  if (chip === "reimbursed" || chip === "posted") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (chip === "rejected") return "border-rose-200 bg-rose-50 text-rose-700";
  if (chip === "reversed") return "border-slate-200 bg-slate-50 text-slate-700";
  return "border-amber-200 bg-amber-50 text-amber-700";
}

function TotalsStrip({ totals, labels }: { totals: MyExpenseTotals[]; labels: Labels }) {
  const rows: MyExpenseTotals[] = totals.length > 0
    ? totals
    : [{ currency: "EUR", spent_own: "0", reimbursed: "0", outstanding: "0" }];
  const cells = [
    { key: "spent_own", label: labels.spentOwn, tone: "text-foreground" },
    { key: "reimbursed", label: labels.reimbursedTotal, tone: "text-emerald-700" },
    { key: "outstanding", label: labels.outstanding, tone: "text-amber-700" },
  ] as const;
  return (
    <dl className="grid grid-cols-1 divide-y divide-border/60 border-b border-border/60 sm:grid-cols-3 sm:divide-x sm:divide-y-0" data-testid="my-expenses-totals">
      {cells.map((cell) => (
        <div key={cell.key} className="flex min-w-0 items-baseline justify-between gap-3 px-3.5 py-2 sm:block sm:py-2.5">
          <dt className="text-xs text-muted-foreground">{cell.label}</dt>
          <dd className="min-w-0 text-right sm:mt-1 sm:text-left">
            {rows.map((row) => (
              <span
                key={row.currency}
                className={cn("block whitespace-nowrap font-mono text-sm font-semibold tabular-nums", cell.tone)}
                data-testid={`my-expenses-total-${cell.key}-${row.currency}`}
              >
                {money(row[cell.key], row.currency)}
              </span>
            ))}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function AdvanceStrip({ advances, moves, labels }: { advances: MyAdvanceBalance[]; moves: MyAdvanceMove[]; labels: Labels }) {
  return (
    <div className="border-b border-border/60" data-testid="my-advances">
      {advances.filter(hasAdvanceFigures).map((row) => {
        const balance = Number(row.balance);
        return (
          <div key={row.currency} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-3.5 py-2.5">
            <div>
              <p className="text-xs text-muted-foreground">{balance < 0 ? labels.advanceOwed : labels.advanceHolds}</p>
              <p className={cn("money text-lg font-semibold", balance < 0 && "text-amber-700")} data-testid={`my-advance-balance-${row.currency}`}>
                {formatMoneyAmount(Math.abs(balance), row.currency)}
              </p>
            </div>
            <dl className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
              {([
                [labels.advanceIssued, row.issued, true],
                [labels.advanceSpent, row.spent, true],
                [labels.advancePending, row.pending, Number(row.pending) !== 0],
                [labels.advanceReturned, row.returned, Number(row.returned) !== 0],
              ] as const).map(([label, value, shown]) => shown ? (
                <div key={label} className="flex gap-1.5">
                  <dt>{label}</dt>
                  <dd className="money text-foreground">{money(value, row.currency)}</dd>
                </div>
              ) : null)}
            </dl>
          </div>
        );
      })}
      {moves.length ? (
        <details className="border-t border-border/60 px-3.5 py-2 text-xs">
          <summary className="cursor-pointer text-muted-foreground">{labels.advanceMoves}</summary>
          <ul className="mt-1.5 space-y-1">
            {moves.map((move) => (
              <li key={move.id} className="flex justify-between gap-3">
                <span className="min-w-0 break-words">
                  {move.effective_on ? formatAppDate(move.effective_on) || move.effective_on : "—"} · {move.kind === "issue" ? labels.advanceIssued : labels.advanceReturned}
                  {move.note ? ` · ${move.note}` : ""}{move.reversed ? ` · ${labels.reversed}` : ""}
                </span>
                <span className={cn("money shrink-0", move.reversed && "line-through opacity-60")}>{money(move.amount, move.currency)}</span>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </div>
  );
}

function ExpenseRow({
  item,
  labels,
  lang,
  onOpenTask,
  noOrder = false,
}: {
  item: MyExpenseItem;
  labels: Labels;
  lang: Lang;
  onOpenTask?: (taskId: string) => void;
  /** Listed on an order page by its patient: the receipt has no order yet. */
  noOrder?: boolean;
}) {
  const taskId = item.task_id;
  const open = taskId && onOpenTask ? () => onOpenTask(taskId) : undefined;
  const taskTitle = item.task_title ? localizeTaskTitle(item.task_title, lang) : "";
  const context = [taskTitle, item.patient_name].filter(Boolean).join(" · ");
  const body = (
    <>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <strong className="min-w-0 break-words text-sm text-foreground">{item.vendor || labels.noVendor}</strong>
          {myExpenseChips(item).map((chip) => (
            <Badge key={chip} variant="outline" className={cn("rounded-full text-[10px]", chipClassName(chip))}>
              {labels[chip]}
            </Badge>
          ))}
          {noOrder ? (
            <Badge variant="outline" className="rounded-full text-[10px]" data-testid="my-expense-no-order">{labels.noOrder}</Badge>
          ) : null}
        </div>
        <p className="mt-1 break-words text-xs text-muted-foreground">
          {item.expense_date ? formatAppDate(item.expense_date) || item.expense_date : "—"}
          {context ? ` · ${context}` : ""}
          {item.billing_outcome ? <span className="font-medium text-foreground"> · {labels[`outcome_${item.billing_outcome}`]}</span> : null}
        </p>
      </div>
      <div className="flex shrink-0 items-baseline justify-between gap-3 sm:flex-col sm:items-end sm:gap-0.5">
        <span className="font-mono text-sm font-semibold tabular-nums text-foreground">
          {money(item.amount_gross, item.currency)}
        </span>
        <span className="text-xs text-muted-foreground">
          {labels.paidBy}: {item.paid_account_name ? `${payerCopy[lang].card}: ${item.paid_account_name}` : labels[myExpensePayer(item)]}
        </span>
      </div>
    </>
  );
  const className = "flex w-full flex-col gap-1.5 px-3.5 py-2.5 text-left sm:flex-row sm:items-center sm:justify-between sm:gap-4";
  return (
    <li data-testid={`my-expense-${item.id}`}>
      {open ? (
        <button
          type="button"
          className={cn(className, "transition-colors hover:bg-muted/40 focus-visible:bg-muted/40 focus-visible:outline-none")}
          onClick={open}
        >
          {body}
        </button>
      ) : (
        <div className={className}>{body}</div>
      )}
    </li>
  );
}

export function MyExpensesPanel({
  onOpenTask,
  orderId,
  patientId,
  reloadToken = 0,
}: {
  onOpenTask?: (taskId: string) => void;
  /** Only this order's receipts, without the overall totals. */
  orderId?: string;
  /** With an order: its patient, whose receipts without an order are listed too. */
  patientId?: string | null;
  reloadToken?: number;
}) {
  const { lang } = useLang();
  const labels = copy[lang];
  const [data, setData] = useState<MyExpensesResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setFailed(false);
    try {
      setData(await getMyExpenses());
    } catch {
      setFailed(true);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let active = true;
    getMyExpenses()
      .then((response) => {
        if (!active) return;
        setData(response);
        setFailed(false);
      })
      .catch(() => {
        if (active) setFailed(true);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [reloadToken]);

  const [filter, setFilter] = useState<MyExpenseFilter>("all");
  const [month, setMonth] = useState("");
  const allItems = data?.items ?? [];
  const ownMoney = hasOwnMoneyReceipts(allItems);
  const filtered = !orderId && (filter !== "all" || month !== "");
  const items = orderId ? myExpensesOfOrder(allItems, orderId, patientId) : filterMyExpenses(allItems, filter, month);
  const foundSums = new Map<string, number>();
  for (const item of items) foundSums.set(item.currency, (foundSums.get(item.currency) ?? 0) + Math.round(Number(item.amount_gross) * 100));

  return (
    <section
      className={cn("overflow-hidden bg-card", orderId ? "" : "rounded-lg border border-border/70")}
      data-testid="my-expenses-panel"
    >
      {!orderId && data?.advances?.length ? (
        <AdvanceStrip advances={data.advances} moves={data.advance_moves ?? []} labels={labels} />
      ) : null}
      {!orderId && data?.cards?.length ? (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-border/60 px-3.5 py-2.5 text-sm" data-testid="my-company-cards">
          <CreditCard aria-hidden="true" className="size-4 text-muted-foreground" />
          <span className="text-xs text-muted-foreground">{payerCopy[lang].card}</span>
          <span className="font-medium">{data.cards.map((card) => card.name).join(" · ")}</span>
        </div>
      ) : null}
      {!orderId && ownMoney ? <TotalsStrip totals={data?.totals ?? []} labels={labels} /> : null}
      {failed ? (
        <p role="alert" className="border-b border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-700">
          {labels.loadFailed}
        </p>
      ) : null}
      {!orderId ? (
        <div className="flex flex-wrap items-center gap-2 border-b border-border/60 px-2 py-1.5" data-testid="my-expenses-filters">
          <div role="group" aria-label={labels.state} className="flex flex-wrap gap-1">
            {(["all", "pending_review", ...(ownMoney ? ["notReimbursed", "reimbursed"] as const : ["posted"] as const), "declined"] as const).map((value) => (
              <Button key={value} type="button" size="sm" variant="ghost" className="h-8 rounded-md text-xs pointer-coarse:h-10" data-workspace-tab aria-pressed={filter === value} onClick={() => setFilter(value)}>{labels[value]}</Button>
            ))}
          </div>
          <SelectField
            className="ml-auto h-8 w-44"
            aria-label={labels.month}
            value={month || "all"}
            onValueChange={(value) => setMonth(value === "all" ? "" : value)}
            options={[{ value: "all", label: labels.allMonths }, ...myExpenseMonths(allItems).map((value) => ({ value, label: `${value.slice(5)}.${value.slice(0, 4)}` }))]}
          />
          <Button
            type="button"
            size="icon"
            variant="ghost"
            className="size-8 pointer-coarse:size-10"
            aria-label={labels.refresh}
            title={labels.refresh}
            disabled={loading}
            onClick={() => void load()}
          >
            {loading ? <LoaderCircle className="animate-spin" /> : <RefreshCw />}
          </Button>
          {filtered ? (
            <p className="w-full px-1 text-xs text-muted-foreground" data-testid="my-expenses-found">
              {labels.found}: {items.length}
              {[...foundSums].map(([currency, minor]) => <span key={currency}> · <span className="money text-foreground">{formatMoneyAmount(minor / 100, currency)}</span></span>)}
            </p>
          ) : null}
        </div>
      ) : null}
      {loading && !data ? (
        <div className="flex items-center justify-center gap-2 px-3.5 py-6 text-xs text-muted-foreground">
          <LoaderCircle className="size-4 animate-spin" />
          {labels.loading}
        </div>
      ) : items.length === 0 ? (
        failed ? null : <p className="px-3 py-4 text-center text-xs text-muted-foreground">{labels.empty}</p>
      ) : (
        <ul className="divide-y divide-border/60">
          {items.map((item) => (
            <ExpenseRow key={item.id} item={item} labels={labels} lang={lang} onOpenTask={onOpenTask} noOrder={Boolean(orderId) && !item.order_id} />
          ))}
        </ul>
      )}
    </section>
  );
}
