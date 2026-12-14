import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, ArrowLeftRight, ArrowRight, CalendarDays, LoaderCircle, WalletCards } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { WritableScope } from "@/components/read-only-scope";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select-field";
import { Banner, Field } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { appDateTimeFormat, formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import { useFinanceAutoRefresh } from "@/pages/company-finance/use-finance-auto-refresh";
import { localizeFinancialDescription } from "../../model/account-statement-labels";
import type { PatientAccountMovement, PatientAccountStatement } from "../../model/detail-tab-types";
import { buildPatientFinancePeriods, financeAmount, financeCents, isFinanceDate, patientFinanceDateRange, type FinancePeriodPreset, type PatientFinancePeriod } from "../../model/finance-periods";

const ZERO_CENTS = BigInt(0);

const copy = {
  ru: {
    title: "Финансы по периодам", from: "Период с", to: "По", currency: "Валюта",
    month: "Этот месяц", previous_month: "Прошлый месяц", quarter: "Этот квартал", year: "Этот год", all: "За всё время", custom: "Свои даты",
    opening: "На начало периода", invoices: "Счета и кредит-ноты", payments: "Получено оплат", refunds: "Возвращено пациенту", adjustments: "Прочие начисления / корректировки", closing: "На конец периода",
    monthly: "По месяцам", monthColumn: "Месяц", openingColumn: "Входящий остаток", closingColumn: "Расчётный остаток", status: "Состояние", debt: "Долг", credit: "Переплата", settled: "Без долга",
    movements: "Операции за период", date: "Дата", document: "Документ", kind: "Операция", description: "Описание / причина", debit: "Начислено", creditAmount: "Уменьшено", balance: "Остаток", order: "Заказ", count: "Операций",
    empty: "За выбранный период операций нет. Остаток перенесён с начала периода.", noMovements: "За выбранный месяц операций нет.", back: "Все месяцы", invoicesLink: "Открыть счета",
    loading: "Загрузка финансов", updating: "Обновление…", failed: "Не удалось загрузить финансы пациента.", retry: "Повторить",
    datesError: "Укажите корректные даты: начало периода не должно быть позже окончания.", dataError: "Не удалось сверить движения с остатком. Суммы не показаны — повторите загрузку.",
    reconciliation: "Остаток расчётный: есть суммы, требующие сверки. Они учитываются в таблице, но пока не подтверждены.",
    invoice: "Выставлен счёт", credit_note: "Кредит-нота", credit_note_reversal: "Сторно кредит-ноты", storno: "Документ сторно (отмена счёта)", payment: "Оплата", payment_reversal: "Сторно оплаты", refund: "Возврат", refund_reversal: "Сторно возврата", credit_transfer_out: "Зачёт переплаты в другой счёт", credit_transfer_in: "Зачёт переплаты из другого счёта", credit_transfer_out_reversal: "Сторно зачёта переплаты", credit_transfer_in_reversal: "Сторно зачёта переплаты", balance_adjustment: "Корректировка", balance_adjustment_reversal: "Сторно корректировки", external_receivable: "Внешнее требование", external_allocation: "Распределение внешнего требования", external_allocation_reversal: "Сторно распределения", external_rebilling_waived: "Расход за счёт GMED", external_rebilling_waiver_reversal: "Отмена расхода за счёт GMED", termination_uninvoiced: "Расторжение: набежало, ещё не выставлено", termination_to_credit: "Расторжение: выставлено авансом, не оказано", imported: "Перенесённая оплата", unknown: "Прочая операция",
  },
  de: {
    title: "Finanzen nach Zeitraum", from: "Zeitraum von", to: "Bis", currency: "Währung",
    month: "Dieser Monat", previous_month: "Letzter Monat", quarter: "Dieses Quartal", year: "Dieses Jahr", all: "Gesamter Zeitraum", custom: "Eigene Daten",
    opening: "Saldo zu Beginn", invoices: "Rechnungen und Gutschriften", payments: "Zahlungseingänge", refunds: "An Patienten erstattet", adjustments: "Sonstige Belastungen / Korrekturen", closing: "Saldo am Ende",
    monthly: "Nach Monaten", monthColumn: "Monat", openingColumn: "Anfangssaldo", closingColumn: "Berechneter Saldo", status: "Kontostand", debt: "Offener Betrag", credit: "Guthaben", settled: "Ausgeglichen",
    movements: "Buchungen im Zeitraum", date: "Datum", document: "Beleg", kind: "Buchung", description: "Beschreibung / Grund", debit: "Belastung", creditAmount: "Minderung", balance: "Saldo", order: "Auftrag", count: "Buchungen",
    empty: "Keine Buchungen im gewählten Zeitraum. Der Anfangssaldo wird fortgeführt.", noMovements: "Keine Buchungen in diesem Monat.", back: "Alle Monate", invoicesLink: "Rechnungen öffnen",
    loading: "Finanzen werden geladen", updating: "Aktualisierung…", failed: "Die Patientenfinanzen konnten nicht geladen werden.", retry: "Erneut versuchen",
    datesError: "Gültige Daten eingeben: Der Beginn darf nicht nach dem Ende liegen.", dataError: "Buchungen und Saldo konnten nicht abgestimmt werden. Beträge werden nicht angezeigt. Bitte erneut laden.",
    reconciliation: "Der Saldo ist vorläufig: Einige Beträge müssen noch abgestimmt werden. Sie sind in der Tabelle berücksichtigt, aber noch nicht bestätigt.",
    invoice: "Rechnung", credit_note: "Gutschrift", credit_note_reversal: "Gutschriftstorno", storno: "Stornorechnung", payment: "Zahlung", payment_reversal: "Zahlungsstorno", refund: "Erstattung", refund_reversal: "Erstattungsstorno", credit_transfer_out: "Guthabenumbuchung auf andere Rechnung", credit_transfer_in: "Guthabenumbuchung aus anderer Rechnung", credit_transfer_out_reversal: "Storno der Guthabenumbuchung", credit_transfer_in_reversal: "Storno der Guthabenumbuchung", balance_adjustment: "Kontokorrektur", balance_adjustment_reversal: "Korrekturstorno", external_receivable: "Externe Forderung", external_allocation: "Forderungszuordnung", external_allocation_reversal: "Zuordnungsstorno", external_rebilling_waived: "Kosten trägt GMED", external_rebilling_waiver_reversal: "Storno der Kostenübernahme durch GMED", termination_uninvoiced: "Kündigung: angefallen, noch nicht berechnet", termination_to_credit: "Kündigung: vorab berechnet, nicht erbracht", imported: "Übernommene Zahlung", unknown: "Sonstige Buchung",
  },
} as const;

const TABLE_LABELS = {
  de: {
    opening: "Anfangssaldo",
    invoices: "Rechnungen",
    payments: "Zahlungen",
    refunds: "Erstattungen",
    adjustments: "Sonstiges",
    closing: "Endsaldo",
  },
  ru: {
    opening: "На начало",
    invoices: "Счета",
    payments: "Оплаты",
    refunds: "Возвраты",
    adjustments: "Прочее",
    closing: "На конец",
  },
} as const;

const PERIOD_NUMERIC_FIELDS = [
  "opening",
  "invoices",
  "payments",
  "refunds",
  "adjustments",
  "closing",
] as const;

const MOVEMENT_NUMERIC_FIELDS = ["debit", "credit", "balance_after"] as const;

const CAPITALIZE_FIRST_RE = /^\p{Ll}/u;

function balanceTone(value: bigint) {
  return value > ZERO_CENTS ? "text-rose-600 dark:text-rose-400" : value < ZERO_CENTS ? "text-sky-700 dark:text-sky-400" : "text-foreground";
}

function isPositiveCents(value: bigint) {
  return value > ZERO_CENTS;
}

function isNegativeCents(value: bigint) {
  return value < ZERO_CENTS;
}

function absCents(value: bigint) {
  return value < ZERO_CENTS ? -value : value;
}

function computeFinanceReport(
  data: PatientAccountStatement | null,
  range: { from: string; to: string },
  patientId: string,
  currency: string,
): { periods: PatientFinancePeriod[]; invalid: boolean } {
  if (!data) return { periods: [], invalid: false };
  if (data.patient_id !== patientId || (currency && data.currency !== currency) || !data.amounts_complete) {
    return { periods: [], invalid: true };
  }
  try {
    return { periods: buildPatientFinancePeriods(data, range), invalid: false };
  } catch {
    return { periods: [], invalid: true };
  }
}

function sumFinancePeriodTotals(periods: readonly PatientFinancePeriod[]) {
  let invoices = ZERO_CENTS;
  let payments = ZERO_CENTS;
  let refunds = ZERO_CENTS;
  let adjustments = ZERO_CENTS;
  for (const period of periods) {
    invoices += period.invoices;
    payments += period.payments;
    refunds += period.refunds;
    adjustments += period.adjustments;
  }
  return { invoices, payments, refunds, adjustments };
}

export function PatientFinanceTab({ patientId, onOpenInvoices }: { patientId: string; onOpenInvoices: () => void }) {
  const { lang, t } = useLang();
  const l = copy[lang];
  const [preset, setPreset] = useState<FinancePeriodPreset>("year");
  const [range, setRange] = useState(() => patientFinanceDateRange("year"));
  const [currency, setCurrency] = useState("");
  const [selectedMonth, setSelectedMonth] = useState("");
  const [revision, setRevision] = useState(0);
  const movementSection = useRef<HTMLDivElement>(null);
  const [result, setResult] = useState<{
    path: string;
    settledKey: string;
    data: PatientAccountStatement | null;
    error: boolean;
  }>({ path: "", settledKey: "", data: null, error: false });
  const validRange = (!range.from || isFinanceDate(range.from)) && isFinanceDate(range.to) && (!range.from || range.from <= range.to) && (preset !== "custom" || Boolean(range.from));
  const query = new URLSearchParams({ to: range.to });
  if (range.from) query.set("from", range.from);
  if (currency) query.set("currency", currency);
  const requestPath = `/patients/${patientId}/account-statement?${query.toString()}`;
  const requestKey = `${requestPath}#${revision}`;
  const data = result.path === requestPath && validRange ? result.data : null;
  const busy = validRange && result.settledKey !== requestKey;
  const refresh = useCallback(() => setRevision((value) => value + 1), []);
  useFinanceAutoRefresh(refresh, busy, validRange);

  useEffect(() => {
    if (!validRange) return;
    const controller = new AbortController();
    void apiFetch<PatientAccountStatement>(requestPath, { signal: controller.signal, forceFresh: true })
      .then((payload) => {
        if (!controller.signal.aborted) {
          setResult({ path: requestPath, settledKey: requestKey, data: payload, error: false });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setResult((current) => ({
            path: requestPath,
            settledKey: requestKey,
            data: current.path === requestPath ? current.data : null,
            error: true,
          }));
        }
      });
    return () => controller.abort();
  }, [requestKey, requestPath, validRange]);

  const report = useMemo(
    () => computeFinanceReport(data, range, patientId, currency),
    [data, range, patientId, currency],
  );
  const effectiveCurrency = data?.currency ?? currency ?? "EUR";
  const amount = useCallback((value: bigint) => formatMoneyAmount(financeAmount(value), effectiveCurrency || "EUR"), [effectiveCurrency]);
  const monthFormatter = useMemo(
    () => appDateTimeFormat(lang === "de" ? "de-DE" : "ru-RU", { month: "long", year: "numeric", timeZone: "UTC" }),
    [lang],
  );
  const monthLabel = useCallback(
    (value: string) =>
      monthFormatter
        .format(new Date(`${value}-01T12:00:00Z`))
        .replace(CAPITALIZE_FIRST_RE, (letter) => letter.toLocaleUpperCase()),
    [monthFormatter],
  );
  const balanceLabel = (value: bigint) => (isPositiveCents(value) ? l.debt : isNegativeCents(value) ? l.credit : l.settled);
  const periods = report.periods;
  const totals = useMemo(() => sumFinancePeriodTotals(periods), [periods]);
  const selectedPeriod = useMemo(
    () => periods.find((period) => period.month === selectedMonth),
    [periods, selectedMonth],
  );
  const movements = useMemo(
    () => data?.movements.filter((movement) => !selectedPeriod || movement.entry_date.startsWith(selectedMonth)) ?? [],
    [data?.movements, selectedMonth, selectedPeriod],
  );
  const currencyOptions = useMemo(
    () => [...new Set([...(data?.available_currencies ?? []), effectiveCurrency || "EUR"])].map((value) => ({ value, label: value })),
    [data?.available_currencies, effectiveCurrency],
  );
  const changePreset = (next: FinancePeriodPreset) => {
    setPreset(next);
    setSelectedMonth("");
    if (next !== "custom") setRange(patientFinanceDateRange(next));
  };
  const tableLabels = lang === "de" ? TABLE_LABELS.de : TABLE_LABELS.ru;
  const periodColumns = useMemo<ColumnDef<PatientFinancePeriod>[]>(
    () => [
      {
        id: "month",
        label: l.monthColumn,
        accessor: (row) => row.month,
        width: 165,
        minWidth: 150,
        sortable: true,
        render: (row) => (
          <button
            type="button"
            className="text-left font-medium text-primary hover:underline"
            onClick={() => {
              setSelectedMonth(row.month);
              movementSection.current?.scrollIntoView({ block: "start" });
            }}
          >
            {monthLabel(row.month)}
          </button>
        ),
      },
      ...PERIOD_NUMERIC_FIELDS.map((id) => ({
        id,
        label: tableLabels[id],
        accessor: (row: PatientFinancePeriod) => Number(financeAmount(row[id])),
        width: 115,
        minWidth: 100,
        filterType: "number" as const,
        sortable: true,
        render: (row: PatientFinancePeriod) => (
          <span
            className={cn(
              "block whitespace-nowrap text-right font-mono tabular-nums",
              (id === "closing" || id === "opening") && balanceTone(row[id]),
              id === "payments" && isPositiveCents(row[id]) && "text-emerald-700",
              id === "refunds" && isPositiveCents(row[id]) && "text-rose-600",
            )}
          >
            {amount(row[id])}
          </span>
        ),
      })),
    ],
    [amount, l.monthColumn, monthLabel, tableLabels],
  );
  const movementColumns = useMemo<ColumnDef<PatientAccountMovement>[]>(
    () => [
      { id: "date", label: l.date, accessor: (row) => row.entry_date, filterType: "date", width: 130, sortable: true, render: (row) => <span className="whitespace-nowrap">{formatAppDate(row.entry_date)}</span> },
      { id: "kind", label: l.kind, accessor: (row) => (row.id.startsWith("payment-balance:") ? l.imported : (l[row.kind as keyof typeof l] ?? l.unknown)), width: 235 },
      { id: "document", label: l.document, accessor: (row) => row.document_number ?? "", width: 190, render: (row) => <span className="font-mono text-xs">{row.document_number || "—"}</span> },
      { id: "description", label: l.description, accessor: (row) => localizeFinancialDescription(row.description ?? "", lang), width: 280, searchable: true, render: (row) => { const value = localizeFinancialDescription(row.description ?? "", lang); return <span className="block truncate text-xs" title={value || undefined}>{value || "—"}</span>; } },
      { id: "order", label: l.order, accessor: (row) => row.order_number ?? "", width: 180, render: (row) => <span className="font-mono text-xs">{row.order_number || "—"}</span> },
      ...MOVEMENT_NUMERIC_FIELDS.map((id) => ({
        id,
        label: id === "debit" ? l.debit : id === "credit" ? l.creditAmount : l.balance,
        accessor: (row: PatientAccountMovement) => Number(row[id]),
        width: 170,
        filterType: "number" as const,
        render: (row: PatientAccountMovement) => (
          <span className={cn("block whitespace-nowrap text-right font-mono tabular-nums", id === "balance_after" && balanceTone(financeCents(row[id])))}>
            {formatMoneyAmount(row[id], row.currency)}
          </span>
        ),
      })),
    ],
    [l, lang],
  );

  return (
    <div className="mt-3 min-w-0 space-y-3" data-testid="patient-finance">
      <section className="overflow-hidden rounded-lg bg-card">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
          <h2 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={WalletCards}>{l.title}</SectionHeading><span role="status">{busy ? <><LoaderCircle className="size-3 animate-spin text-muted-foreground" /><span className="sr-only">{data ? l.updating : l.loading}</span></> : null}</span></h2>
          <Button type="button" size="sm" variant="outline" onClick={onOpenInvoices}>{l.invoicesLink}<ArrowRight /></Button>
        </div>
        <WritableScope>
        <div className="space-y-2 p-3">
          <div className="flex flex-wrap gap-1.5">
            {(["month", "previous_month", "quarter", "year", "all", "custom"] as const).map((value) => <Button key={value} type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={preset === value} onClick={() => changePreset(value)}>{l[value]}</Button>)}
          </div>
          <div className="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_10rem] lg:max-w-3xl">
            <Field label={l.from} htmlFor="patient-finance-from"><Input id="patient-finance-from" type="date" value={range.from} onChange={(event) => { setPreset("custom"); setSelectedMonth(""); setRange((current) => ({ ...current, from: event.target.value })); }} /></Field>
            <Field label={l.to} htmlFor="patient-finance-to"><Input id="patient-finance-to" type="date" value={range.to} onChange={(event) => { setPreset("custom"); setSelectedMonth(""); setRange((current) => ({ ...current, to: event.target.value })); }} /></Field>
            <Field label={l.currency}><SelectField aria-label={l.currency} value={effectiveCurrency || "EUR"} options={currencyOptions} onValueChange={(value) => { setCurrency(value); setSelectedMonth(""); }} /></Field>
          </div>
        </div>
        </WritableScope>
      </section>
      {!validRange ? <Banner tone="error">{l.datesError}</Banner> : null}
      {(result.settledKey === requestKey && result.error) || report.invalid ? <Banner tone="error"><div className="flex flex-wrap items-center justify-between gap-3"><span>{report.invalid ? l.dataError : l.failed}</span><Button type="button" size="sm" variant="outline" onClick={refresh} disabled={busy}>{l.retry}</Button></div></Banner> : null}
      {data && !report.invalid && periods.length > 0 ? (
        <>
          {data.summary.reconciliation_required || data.summary.closing_balance == null ? <Banner tone="warning">{l.reconciliation}</Banner> : null}
          <div className="grid min-w-0 grid-cols-2 gap-x-4 gap-y-3 rounded-lg bg-card p-3 sm:grid-cols-3 xl:grid-cols-6">
            {([
              ["opening", periods[0].opening], ["invoices", totals.invoices], ["payments", totals.payments], ["refunds", totals.refunds], ["adjustments", totals.adjustments], ["closing", periods[periods.length - 1].closing],
            ] as const).map(([key, value]) => {
              const isBalance = key === "opening" || key === "closing";
              const provisional = key === "closing" && data.summary.closing_balance == null;
              return <div key={key} data-testid={`finance-${key}`} className="min-w-0">
                <p className="text-xs text-muted-foreground">{l[key]}</p>
                <p className={cn("mt-1 break-words font-mono text-base font-semibold tabular-nums", provisional ? "text-amber-700" : isBalance ? balanceTone(value) : key === "payments" && isPositiveCents(value) ? "text-emerald-700" : "text-foreground")}>{amount(isBalance ? absCents(value) : value)}</p>
                {isBalance ? <p className="mt-1 text-xs text-muted-foreground">{provisional ? l.closingColumn : balanceLabel(value)}</p> : null}
              </div>;
            })}
          </div>
          {!data.movements.length ? <p className="px-3 py-2 text-sm text-muted-foreground">{l.empty}</p> : null}
          <DataTableSurface rows={periods} columns={periodColumns} rowId={(row) => row.month} dictionary={t as unknown as Record<string, string>} defaultFrozenColumns={["month"]} mobilePrimaryColumnId="month" mobileDetailColumnIds={["opening", "invoices", "payments", "refunds", "adjustments", "closing"]} rowHeightOverrides={{ comfortable: 44, compact: 40, condensed: 36 }} pagination={{ pageSize: 12, resetKey: requestPath }} toolbarStart={<h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={CalendarDays}>{l.monthly}</SectionHeading></h3>} />
          <div ref={movementSection} className="scroll-mt-4">
          <DataTableSurface rows={movements} columns={movementColumns} rowId={(row) => row.id} dictionary={t as unknown as Record<string, string>} mobilePrimaryColumnId="kind" mobileDetailColumnIds={["date", "document", "debit", "credit", "balance_after"]} rowHeightOverrides={{ comfortable: 44, compact: 40, condensed: 36 }} pagination={{ pageSize: 20, resetKey: `${requestPath}:${selectedMonth}` }} emptyState={<p className="px-4 py-8 text-center text-sm text-muted-foreground">{l.noMovements}</p>} toolbarStart={<div className="flex flex-wrap items-center gap-3"><h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={ArrowLeftRight}>{selectedPeriod ? monthLabel(selectedMonth) : l.movements}</SectionHeading></h3>{selectedPeriod ? <Button type="button" size="sm" variant="outline" onClick={() => setSelectedMonth("")}><ArrowLeft />{l.back}</Button> : null}</div>} />
          </div>
        </>
      ) : null}
    </div>
  );
}
