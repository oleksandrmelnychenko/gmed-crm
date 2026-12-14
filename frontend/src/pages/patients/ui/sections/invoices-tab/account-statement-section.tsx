import { useCallback, useMemo, useState } from "react";
import { ArrowLeftRight, Files, Plus } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, EmptyCell, inputClass, selectClass } from "@/components/ui-shell";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  accountMovementKindLabel,
  accountStatementKindLabel,
  accountStatementStateLabel,
  localizeFinancialDescription,
} from "../../../model/account-statement-labels";
import type {
  PatientAccountMovement,
  PatientAccountStatement,
  PatientAccountStatementItem,
  PatientBalanceAdjustment,
} from "../../../model/detail-tab-types";

import {
  accountBalanceLabel,
  accountMovementDirectionLabel,
  accountStatementPayerLabel,
  balanceAdjustmentCategoryLabel,
  moneyNumeric,
  type DateFormatter,
  type MoneyFormatter,
} from "./helpers";

export function AccountStatementSection({
  accountStatement,
  balanceAdjustments,
  canManageBalance,
  balanceAdjustmentBusy,
  balanceAdjustmentError,
  reversingBalanceAdjustmentId,
  balanceAdjustmentReversalReason,
  lang,
  t,
  formatDate,
  formatMoney,
  onOpenBalanceAdjustment,
  onStartReversal,
  onReversalReasonChange,
  onCancelReversal,
  onSubmitReversal,
}: {
  accountStatement: PatientAccountStatement;
  balanceAdjustments: PatientBalanceAdjustment[];
  canManageBalance: boolean;
  balanceAdjustmentBusy: boolean;
  balanceAdjustmentError: string;
  reversingBalanceAdjustmentId: string;
  balanceAdjustmentReversalReason: string;
  lang: string;
  t: ReturnType<typeof useLang>["t"];
  formatDate: DateFormatter;
  formatMoney: MoneyFormatter;
  onOpenBalanceAdjustment: () => void;
  onStartReversal: (adjustmentId: string) => void;
  onReversalReasonChange: (value: string) => void;
  onCancelReversal: () => void;
  onSubmitReversal: (adjustmentId: string) => void;
}) {
  const [movementDirectionFilter, setMovementDirectionFilter] = useState<
    "all" | PatientAccountMovement["direction"]
  >("all");
  const [movementKindFilter, setMovementKindFilter] = useState<
    "all" | PatientAccountMovement["kind"]
  >("all");

  const statementCurrency = accountStatement.currency;
  const accountMovements = accountStatement.movements.filter((movement) => {
    if (
      movementDirectionFilter !== "all" &&
      movement.direction !== movementDirectionFilter
    ) {
      return false;
    }
    return movementKindFilter === "all" || movement.kind === movementKindFilter;
  });

  const accountMovementColumns = useMemo<ColumnDef<PatientAccountMovement>[]>(
    () => [
      {
        id: "entry_date",
        label: lang === "de" ? "Datum" : "Дата",
        accessor: (movement) => movement.entry_date,
        sortable: true,
        filterType: "date",
        required: true,
        width: 120,
        render: (movement) => (
          <span className="font-mono text-xs tabular-nums">
            {formatDate(movement.entry_date)}
          </span>
        ),
      },
      {
        id: "direction",
        label: lang === "de" ? "Belastung / Zahlung" : "Начисление / оплата",
        accessor: (movement) => accountMovementDirectionLabel(movement.direction, lang),
        sortable: true,
        filterType: "enum",
        width: 135,
        render: (movement) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full text-[10px]",
              movement.direction === "debit"
                ? "border-amber-200 bg-amber-50 text-amber-700"
                : "border-emerald-200 bg-emerald-50 text-emerald-700",
            )}
          >
            {accountMovementDirectionLabel(movement.direction, lang)}
          </Badge>
        ),
      },
      {
        id: "kind",
        label: lang === "de" ? "Buchung" : "Операция",
        accessor: (movement) => accountMovementKindLabel(movement, lang),
        sortable: true,
        filterType: "enum",
        width: 185,
        render: (movement) => (
          <span className="text-xs font-medium text-foreground">
            {accountMovementKindLabel(movement, lang)}
          </span>
        ),
      },
      {
        id: "description",
        label: lang === "de" ? "Beschreibung / Beleg" : "Описание / документ",
        accessor: (movement) =>
          `${localizeFinancialDescription(movement.description, lang)} ${movement.document_number ?? ""} ${movement.order_number ?? ""}`,
        searchable: true,
        width: 280,
        render: (movement) => (
          <div className="min-w-0">
            <div
              className="truncate text-xs text-foreground"
              title={localizeFinancialDescription(movement.description, lang)}
            >
              {localizeFinancialDescription(movement.description, lang)}
            </div>
            <div className="truncate font-mono text-[10px] text-muted-foreground">
              {[movement.order_number, movement.document_number].filter(Boolean).join(" · ") || "—"}
            </div>
          </div>
        ),
      },
      {
        id: "debit",
        label: lang === "de" ? "Belastung" : "Начисление",
        accessor: (movement) => moneyNumeric(movement.debit),
        sortable: true,
        filterType: "number",
        width: 135,
        render: (movement) => (
          <span className="block text-right font-mono text-xs font-semibold tabular-nums text-amber-700">
            {moneyNumeric(movement.debit) > 0
              ? formatMoney(movement.debit, movement.currency)
              : "—"}
          </span>
        ),
      },
      {
        id: "credit",
        label: lang === "de" ? "Zahlung / Gutschrift" : "Оплата / уменьшение",
        accessor: (movement) => moneyNumeric(movement.credit),
        sortable: true,
        filterType: "number",
        width: 135,
        render: (movement) => (
          <span className="block text-right font-mono text-xs font-semibold tabular-nums text-emerald-700">
            {moneyNumeric(movement.credit) > 0
              ? formatMoney(movement.credit, movement.currency)
              : "—"}
          </span>
        ),
      },
      {
        id: "balance_after",
        label: lang === "de" ? "Saldo danach" : "Сальдо после",
        accessor: (movement) => moneyNumeric(movement.balance_after),
        sortable: true,
        filterType: "number",
        width: 170,
        render: (movement) => {
          const balance = moneyNumeric(movement.balance_after);
          return (
            <span
              className={cn(
                "block text-right font-mono text-xs font-semibold tabular-nums",
                balance > 0
                  ? "text-amber-700"
                  : balance < 0
                    ? "text-sky-700"
                    : "text-emerald-700",
              )}
            >
              {accountBalanceLabel(
                movement.balance_after,
                movement.currency,
                formatMoney,
                lang,
              )}
            </span>
          );
        },
      },
    ],
    [formatDate, formatMoney, lang],
  );

  const statementItemDescription = useCallback(
    (item: PatientAccountStatementItem) =>
      item.kind === "service"
        ? agencyServiceNameLabel(undefined, item.description, t)
        : localizeFinancialDescription(item.description, lang),
    [lang, t],
  );

  const accountStatementColumns: ColumnDef<PatientAccountStatementItem>[] = [
    {
      id: "entry_date",
      label: lang === "de" ? "Datum" : "Дата",
      accessor: (item) => item.entry_date,
      sortable: true,
      filterType: "date",
      required: true,
      width: 120,
      render: (item) => (
        <span className="font-mono text-xs tabular-nums">{formatDate(item.entry_date)}</span>
      ),
    },
    {
      id: "kind",
      label: lang === "de" ? "Position" : "Позиция",
      accessor: (item) => accountStatementKindLabel(item.kind, lang),
      sortable: true,
      filterType: "enum",
      width: 145,
      render: (item) => (
        <Badge variant="outline" className="rounded-full text-[10px]">
          {accountStatementKindLabel(item.kind, lang)}
        </Badge>
      ),
    },
    {
      id: "description",
      label: lang === "de" ? "Beschreibung / Beleg" : "Описание / документ",
      accessor: (item) =>
        `${statementItemDescription(item)} ${item.document_number ?? ""}`,
      searchable: true,
      width: 260,
      render: (item) => (
        <div className="min-w-0">
          <div
            className="truncate text-xs text-foreground"
            title={statementItemDescription(item)}
          >
            {statementItemDescription(item)}
          </div>
          <div className="truncate font-mono text-[10px] text-muted-foreground">
            {[item.order_number, item.document_number].filter(Boolean).join(" · ") || "—"}
          </div>
        </div>
      ),
    },
    {
      id: "payment_state",
      label: lang === "de" ? "Zahlungsstand" : "Состояние оплаты",
      accessor: (item) => accountStatementStateLabel(item.payment_state, lang),
      sortable: true,
      filterType: "enum",
      width: 230,
      render: (item) => {
        const due = moneyNumeric(item.amount_due);
        const settled = [
          "paid",
          "patient_paid",
          "invoiced",
          "reconciled_to_patient_invoice",
          "order_service_cost",
          "concierge_sale_cost",
        ].includes(item.payment_state);
        return (
          <span
            className={cn(
              "text-xs font-medium",
              due > 0
                ? "text-amber-700"
                : settled
                  ? "text-emerald-700"
                  : "text-foreground",
            )}
          >
            {accountStatementStateLabel(item.payment_state, lang)}
          </span>
        );
      },
    },
    {
      id: "paid_by",
      label: lang === "de" ? "Bezahlt durch" : "Кто оплатил",
      accessor: (item) => accountStatementPayerLabel(item.paid_by, lang),
      sortable: true,
      width: 130,
      render: (item) => (
        <span className="text-xs text-foreground">
          {accountStatementPayerLabel(item.paid_by, lang)}
        </span>
      ),
    },
    {
      id: "amount_gross",
      label: lang === "de" ? "Gesamt" : "Всего",
      accessor: (item) => moneyNumeric(item.amount_gross),
      sortable: true,
      filterType: "number",
      width: 125,
      render: (item) => (
        <span className="block text-right font-mono text-xs tabular-nums">
          {item.amounts_visible && item.amount_gross != null
            ? formatMoney(item.amount_gross, item.currency ?? statementCurrency)
            : "—"}
        </span>
      ),
    },
    {
      id: "settled",
      label: lang === "de" ? "Bezahlt / verrechnet" : "Оплачено / зачтено",
      accessor: (item) => moneyNumeric(item.cash_paid) + moneyNumeric(item.prepayment_applied),
      sortable: true,
      filterType: "number",
      width: 160,
      render: (item) => {
        const settled = moneyNumeric(item.cash_paid) + moneyNumeric(item.prepayment_applied);
        return (
          <span className="block text-right font-mono text-xs tabular-nums text-emerald-700">
            {item.kind === "invoice" || item.kind === "prepayment"
              ? formatMoney(String(settled), statementCurrency)
              : "—"}
          </span>
        );
      },
    },
    {
      id: "allocated_receivable",
      label: lang === "de" ? "Patientenrechnung zugeordnet" : "Распределено по счёту",
      accessor: (item) => moneyNumeric(item.allocated_receivable),
      sortable: true,
      filterType: "number",
      width: 175,
      render: (item) => (
        <span className="block text-right font-mono text-xs tabular-nums text-sky-700">
          {item.kind === "external_expense" && item.allocated_receivable != null
            ? formatMoney(item.allocated_receivable, item.currency ?? statementCurrency)
            : "—"}
        </span>
      ),
    },
    {
      id: "amount_due",
      label: lang === "de" ? "Offen" : "Открыто",
      accessor: (item) => moneyNumeric(item.invoice_balance_due ?? item.amount_due),
      sortable: true,
      filterType: "number",
      width: 175,
      render: (item) => {
        const open = item.invoice_balance_due ?? item.amount_due;
        const due = moneyNumeric(open);
        const credit = moneyNumeric(item.advance_credit) + moneyNumeric(item.credit_applied);
        const netted = credit > 0 && due - moneyNumeric(item.amount_due) > 0.004;
        const currency = item.currency ?? statementCurrency;
        return (
          <span
            className={cn(
              "block text-right font-mono text-xs font-semibold tabular-nums",
              due > 0 ? "text-amber-700" : "text-foreground",
            )}
          >
            {open != null ? formatMoney(open, currency) : "—"}
            {netted ? (
              <span className="block font-sans text-[11px] font-normal leading-4 text-muted-foreground">
                {lang === "de"
                  ? `nach Anzahlungen: ${formatMoney(item.amount_due, currency)}`
                  : `с учётом авансов: ${formatMoney(item.amount_due, currency)}`}
              </span>
            ) : null}
          </span>
        );
      },
    },
  ];

  return (
    <>
      <section className="overflow-hidden rounded-lg border border-border/70 bg-card">
        {[
          [
            lang === "de" ? "Anfangssaldo" : "Входящее сальдо",
            accountBalanceLabel(
              accountStatement.summary.opening_balance,
              accountStatement.currency,
              formatMoney,
              lang,
            ),
          ],
          [
            lang === "de" ? "Belastungen im Zeitraum" : "Начислено за период",
            formatMoney(accountStatement.summary.debit_total, accountStatement.currency),
          ],
          [
            lang === "de" ? "Zahlungen und Gutschriften im Zeitraum" : "Оплачено или уменьшено за период",
            formatMoney(accountStatement.summary.credit_total, accountStatement.currency),
          ],
          [
            lang === "de" ? "Berechneter Saldo" : "Расчётное сальдо",
            accountBalanceLabel(
              accountStatement.summary.calculated_balance,
              accountStatement.currency,
              formatMoney,
              lang,
            ),
          ],
          [
            lang === "de" ? "Noch abzustimmen" : "Требует распределения",
            formatMoney(
              accountStatement.summary.unreconciled_external_debit,
              accountStatement.currency,
            ),
          ],
          [
            lang === "de" ? "Bestätigter Saldo" : "Подтверждённое сальдо",
            accountBalanceLabel(
              accountStatement.summary.closing_balance,
              accountStatement.currency,
              formatMoney,
              lang,
              accountStatement.summary.provisional_balance,
            ),
          ],
        ].map(([label, value]) => (
          <div
            key={label}
            className="grid min-w-0 gap-1.5 border-b border-border/60 px-3.5 py-2.5 last:border-b-0 sm:grid-cols-[minmax(12rem,1fr)_auto] sm:items-center sm:gap-4"
          >
            <div className="text-xs font-medium text-muted-foreground sm:text-[13px]">
              {label}
            </div>
            <div className="font-mono text-sm font-semibold tabular-nums text-foreground sm:text-right">
              {value}
            </div>
          </div>
        ))}
      </section>
      <section className="overflow-hidden rounded-lg border border-border/70 bg-card">
        {[
          [lang === "de" ? "Offene Rechnungen" : "Открытые счета", accountStatement.summary.invoice_due],
          [lang === "de" ? "Zahlungen erhalten" : "Получено оплат", accountStatement.summary.cash_paid],
          [lang === "de" ? "Vorauszahlung verfügbar" : "Доступно предоплаты", accountStatement.summary.available_prepayment],
          [t.finance_statement_credit_balance, accountStatement.summary.credit_balance ?? null],
          [t.finance_statement_amount_to_pay, accountStatement.summary.amount_to_pay ?? null],
          [lang === "de" ? "Externe Restforderung" : "Остаток внешнего долга", accountStatement.summary.external_receivable],
        ].map(([label, value]) => (
          <div
            key={label}
            className="grid min-w-0 gap-1.5 border-b border-border/60 px-3.5 py-2.5 last:border-b-0 sm:grid-cols-[minmax(12rem,1fr)_auto] sm:items-center sm:gap-4"
          >
            <div className="text-xs font-medium text-muted-foreground sm:text-[13px]">
              {label}
            </div>
            <div className="font-mono text-sm font-semibold tabular-nums text-foreground sm:text-right">
              {value == null ? "—" : formatMoney(value, accountStatement.currency)}
            </div>
          </div>
        ))}
      </section>
      {accountStatement.summary.reconciliation_required ? (
        <Banner tone="warning" withIcon>
          {lang === "de"
            ? "Der berechnete Saldo enthält noch nicht vollständig zugeordnete externe Forderungen. Ordnen Sie diese einer Patientenrechnung zu oder bestätigen Sie sie als separate Forderung; erst danach wird der Saldo als bestätigt angezeigt."
            : "Расчётное сальдо содержит внешние требования, которые ещё не полностью распределены. Свяжите их со счётом пациента либо подтвердите как отдельный долг — после этого сальдо станет подтверждённым."}
        </Banner>
      ) : null}
      <section className="rounded-xl border border-border/70 bg-card p-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="text-sm font-semibold text-foreground">
            {lang === "de" ? "Manuelle Kontokorrekturen" : "Ручные корректировки баланса"}
          </div>
          {canManageBalance ? (
            <Button
              type="button"
              size="sm"
              className="h-8 gap-1.5 rounded-lg"
              onClick={onOpenBalanceAdjustment}
            >
              <Plus className="size-3.5" />
              {lang === "de" ? "Korrektur buchen" : "Добавить корректировку"}
            </Button>
          ) : null}
        </div>
        {balanceAdjustmentError ? (
          <div className="mt-3">
            <Banner tone="error">{balanceAdjustmentError}</Banner>
          </div>
        ) : null}
        {balanceAdjustments.length === 0 ? (
          <div className="mt-3 rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
            {lang === "de" ? "Keine manuellen Kontokorrekturen" : "Ручных корректировок пока нет"}
          </div>
        ) : (
          <div className="mt-3 space-y-2">
            {balanceAdjustments.map((adjustment) => (
              <div
                key={adjustment.id}
                className={cn(
                  "rounded-lg border border-border/70 bg-background/70 p-3",
                  adjustment.is_reversed && "opacity-70",
                )}
              >
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div>
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full text-[10px]",
                          adjustment.direction === "debit"
                            ? "border-rose-200 bg-rose-50 text-rose-700"
                            : "border-emerald-200 bg-emerald-50 text-emerald-700",
                        )}
                      >
                        {accountMovementDirectionLabel(adjustment.direction, lang)}
                      </Badge>
                      <span className="text-sm font-semibold text-foreground">
                        {adjustment.transaction_type === "reversal"
                          ? lang === "de" ? "Korrekturstorno" : "Сторно корректировки"
                          : balanceAdjustmentCategoryLabel(adjustment.category, lang)}
                      </span>
                      {adjustment.is_reversed ? (
                        <Badge variant="outline" className="rounded-full text-[10px]">
                          {lang === "de" ? "Storniert" : "Сторнировано"}
                        </Badge>
                      ) : null}
                    </div>
                    <div className="mt-1 text-xs text-muted-foreground">
                      {formatDate(adjustment.effective_on)} · {adjustment.reason}
                      {adjustment.order_number ? ` · ${adjustment.order_number}` : ""}
                    </div>
                    <div className="mt-1 text-xs text-muted-foreground">
                      {adjustment.created_by_name}
                      {adjustment.portal_visible
                        ? ` · ${lang === "de" ? "Begründung im Portal sichtbar" : "причина видна клиенту"}`
                        : ` · ${lang === "de" ? "Begründung intern" : "причина скрыта"}`}
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-sm font-semibold tabular-nums text-foreground">
                      {adjustment.direction === "debit" ? "+" : "−"}
                      {formatMoney(adjustment.amount, adjustment.currency)}
                    </span>
                    {canManageBalance &&
                    adjustment.transaction_type === "adjustment" &&
                    !adjustment.is_reversed ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="h-8 rounded-lg"
                        onClick={() => onStartReversal(adjustment.id)}
                      >
                        {lang === "de" ? "Stornieren" : "Сторнировать"}
                      </Button>
                    ) : null}
                  </div>
                </div>
                {reversingBalanceAdjustmentId === adjustment.id ? (
                  <div className="mt-3 flex flex-col gap-2 border-t border-border/70 pt-3 sm:flex-row">
                    <Input
                      value={balanceAdjustmentReversalReason}
                      onChange={(event) => onReversalReasonChange(event.target.value)}
                      placeholder={lang === "de" ? "Grund der Stornierung" : "Причина сторно"}
                      className={cn(inputClass, "h-8 flex-1")}
                    />
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-8 rounded-lg"
                      onClick={onCancelReversal}
                      disabled={balanceAdjustmentBusy}
                    >
                      {lang === "de" ? "Abbrechen" : "Отмена"}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      className="h-8 rounded-lg"
                      onClick={() => onSubmitReversal(adjustment.id)}
                      disabled={balanceAdjustmentBusy || !balanceAdjustmentReversalReason.trim()}
                    >
                      {lang === "de" ? "Storno buchen" : "Провести сторно"}
                    </Button>
                  </div>
                ) : null}
              </div>
            ))}
          </div>
        )}
      </section>
      <details className="overflow-hidden rounded-xl border border-border/70 bg-card">
        <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-xs font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
          <SectionHeading icon={ArrowLeftRight}>
            {lang === "de"
              ? `Kontobewegungen & Belege (${accountMovements.length})`
              : `Движения взаиморасчётов и документы (${accountMovements.length})`}
          </SectionHeading>
        </summary>
        <div className="space-y-3 border-t border-border/60 p-3">
          <DataTableSurface
            rows={accountMovements}
            columns={accountMovementColumns}
            rowId={(movement) => movement.id}
            dictionary={t as unknown as Record<string, string>}
            emptyState={
              <EmptyCell>
                {lang === "de" ? "Keine Kontobewegungen für diesen Filter" : "Нет движений по выбранному фильтру"}
              </EmptyCell>
            }
            toolbarStart={
              <>
                <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={ArrowLeftRight}>{lang === "de" ? "Kontobewegungen" : "Движения взаиморасчётов"}</SectionHeading>
                </span>
                <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
                <NativeComboboxSelect
                  aria-label={lang === "de" ? "Belastungen und Zahlungen filtern" : "Фильтр начислений и оплат"}
                  value={movementDirectionFilter}
                  onChange={(event) =>
                    setMovementDirectionFilter(
                      event.target.value as "all" | PatientAccountMovement["direction"],
                    )
                  }
                  className={cn(selectClass, "h-8 !w-56 max-w-full shrink-0")}
                >
                  <option value="all">{lang === "de" ? "Belastungen und Zahlungen" : "Начисления и оплаты"}</option>
                  <option value="debit">{lang === "de" ? "Nur Belastungen" : "Только начисления"}</option>
                  <option value="credit">{lang === "de" ? "Nur Zahlungen und Gutschriften" : "Только оплаты и уменьшения"}</option>
                </NativeComboboxSelect>
                <NativeComboboxSelect
                  aria-label={lang === "de" ? "Buchungsart filtern" : "Фильтр типа операции"}
                  value={movementKindFilter}
                  onChange={(event) =>
                    setMovementKindFilter(
                      event.target.value as "all" | PatientAccountMovement["kind"],
                    )
                  }
                  className={cn(selectClass, "h-8 !w-52 max-w-full shrink-0")}
                >
                  <option value="all">{lang === "de" ? "Alle Buchungen" : "Все операции"}</option>
                  <option value="invoice">{accountMovementKindLabel({ kind: "invoice", description: "" }, lang)}</option>
                  <option value="credit_note">{accountMovementKindLabel({ kind: "credit_note", description: "" }, lang)}</option>
                  <option value="credit_note_reversal">{accountMovementKindLabel({ kind: "credit_note_reversal", description: "" }, lang)}</option>
                  <option value="storno">{accountMovementKindLabel({ kind: "storno", description: "" }, lang)}</option>
                  <option value="payment">{accountMovementKindLabel({ kind: "payment", description: "" }, lang)}</option>
                  <option value="payment_reversal">{accountMovementKindLabel({ kind: "payment_reversal", description: "" }, lang)}</option>
                  <option value="refund">{accountMovementKindLabel({ kind: "refund", description: "" }, lang)}</option>
                  <option value="refund_reversal">{accountMovementKindLabel({ kind: "refund_reversal", description: "" }, lang)}</option>
                  <option value="credit_transfer_out">{accountMovementKindLabel({ kind: "credit_transfer_out", description: "" }, lang)}</option>
                  <option value="credit_transfer_in">{accountMovementKindLabel({ kind: "credit_transfer_in", description: "" }, lang)}</option>
                  <option value="credit_transfer_out_reversal">{accountMovementKindLabel({ kind: "credit_transfer_out_reversal", description: "" }, lang)}</option>
                  <option value="credit_transfer_in_reversal">{accountMovementKindLabel({ kind: "credit_transfer_in_reversal", description: "" }, lang)}</option>
                  <option value="balance_adjustment">{accountMovementKindLabel({ kind: "balance_adjustment", description: "" }, lang)}</option>
                  <option value="balance_adjustment_reversal">{accountMovementKindLabel({ kind: "balance_adjustment_reversal", description: "" }, lang)}</option>
                  <option value="external_receivable">{accountMovementKindLabel({ kind: "external_receivable", description: "" }, lang)}</option>
                  <option value="external_allocation">{accountMovementKindLabel({ kind: "external_allocation", description: "" }, lang)}</option>
                  <option value="external_allocation_reversal">{accountMovementKindLabel({ kind: "external_allocation_reversal", description: "" }, lang)}</option>
                  <option value="external_rebilling_waived">{accountMovementKindLabel({ kind: "external_rebilling_waived", description: "" }, lang)}</option>
                  <option value="external_rebilling_waiver_reversal">{accountMovementKindLabel({ kind: "external_rebilling_waiver_reversal", description: "" }, lang)}</option>
                  <option value="termination_uninvoiced">{accountMovementKindLabel({ kind: "termination_uninvoiced", description: "" }, lang)}</option>
                  <option value="termination_to_credit">{accountMovementKindLabel({ kind: "termination_to_credit", description: "" }, lang)}</option>
                </NativeComboboxSelect>
              </>
            }
            pagination={{
              resetKey: `${movementDirectionFilter}:${movementKindFilter}:${accountMovements.map((movement) => movement.id).join(":")}`,
            }}
          />
          <DataTableSurface
            rows={accountStatement.items}
            columns={accountStatementColumns}
            rowId={(item) => `${item.kind}:${item.id}`}
            dictionary={t as unknown as Record<string, string>}
            emptyState={
              <EmptyCell>
                {lang === "de" ? "Keine Kontobewegungen vorhanden" : "Нет данных по взаиморасчётам"}
              </EmptyCell>
            }
            toolbarStart={
              <>
                <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={Files}>{lang === "de" ? "Belege und Leistungen" : "Документы и услуги"}</SectionHeading>
                </span>
                <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
              </>
            }
            pagination={{
              resetKey: accountStatement.items.map((item) => `${item.kind}:${item.id}`).join(":"),
            }}
          />
        </div>
      </details>
    </>
  );
}
