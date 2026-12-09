import { useEffect, useId, useMemo, useRef, useState } from "react";
import { CheckCircle2, LoaderCircle, Plus, Trash2 } from "lucide-react";

import { notifyOrderBudgetChanged } from "@/components/order-budget/order-budget";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, Field } from "@/components/ui-shell";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyLabel } from "@/lib/money";
import { cn } from "@/lib/utils";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";

import { deliverOrderLeistung, setOrderLeistungServiceDate } from "../data/order-api";
import {
  buildDeliverLeistungPayload,
  deliveryQuantityProblemMessage,
  evaluateDeliveryPlan,
  excessOwnServicesGross,
  formatDeliveryQuantityDisplay,
  initialDeliveryRows,
  MAX_DELIVERY_ROWS,
  nextDeliveryRowQuantity,
  parseOptionalUnitPrice,
  parseStoredQuantity,
  type DeliveryRowDraft,
} from "../model/deliver-leistung";
import { serviceBillingUnitCountLabel } from "../model/order-service-presentation";

export type DeliverLeistungTarget = {
  id: string;
  /** Display name of the service line. */
  name: string;
  /**
   * Set for a service already marked delivered: the dialog corrects its day
   * (`YYYY-MM-DD`, empty when none was stated) instead of marking it.
   */
  correctDate?: string;
  /** Planned quantity of the service line (e.g. `"9.00"` or `9`). */
  plannedQuantity?: unknown;
  /** Catalogue unit label (e.g. `"hour"`, `"unit"`, `"ride"`). */
  unitLabel?: string | null;
  /** Net unit price, omitted/null for price-restricted roles such as concierge. */
  unitPrice?: unknown;
  /** Currency ISO code (e.g. `"EUR"`). */
  currency?: string | null;
  /** VAT rate of the line (`"19.00"`): an over-delivery shows its effect on the contract budget (QA T3-13). */
  vatRate?: unknown;
  /** Discount of the line in percent. */
  discountPercent?: unknown;
  /** A pass-through line never counts against the contract budget. */
  isCostPassthrough?: boolean;
  /**
   * True when partial, excess, and multi-date split delivery are permitted
   * (`status === "planned"`, unbilled, not part of a service group).
   */
  allowSplit?: boolean;
};

function ruDateCountLabel(count: number): string {
  const mod100 = count % 100;
  const mod10 = count % 10;
  if (mod100 >= 11 && mod100 <= 14) return `${count} дат`;
  if (mod10 === 1) return `${count} дату`;
  if (mod10 >= 2 && mod10 <= 4) return `${count} даты`;
  return `${count} дат`;
}

/**
 * «Отметить как оказанную» asks for the day (and, on unbilled planned lines,
 * the delivered quantity and optional split across multiple dates) the service
 * was rendered:
 * - Standard 1-click full delivery stays pre-filled with `(today, plannedQty)`.
 * - Supports multi-date splits, partial delivery (keep remainder in plan or
 *   close remainder), and over-delivery (> planned qty).
 * - When `correctDate` is set, corrects only the service date of an already
 *   delivered line.
 */
export function DeliverLeistungDialog({
  orderId,
  leistung,
  lang,
  unsignedOrder = false,
  onClose,
  onDelivered,
}: {
  orderId: string | null;
  /** The service line to mark; `null` closes the dialog. */
  leistung: DeliverLeistungTarget | null;
  lang: Lang;
  /**
   * The order is still being agreed and not signed by the client and GMED:
   * marking a service delivered is warned about, not refused (QA T2-04).
   */
  unsignedOrder?: boolean;
  onClose: () => void;
  onDelivered: () => void;
}) {
  const de = lang === "de";
  const fieldId = useId();
  const today = appDateKey(new Date());
  const nextRowIdRef = useRef(2);

  const correcting = leistung?.correctDate !== undefined;
  const initialDate = leistung?.correctDate || "";
  const plannedQuantity = parseStoredQuantity(leistung?.plannedQuantity);
  const canSplit = !correcting && Boolean(leistung?.allowSplit) && plannedQuantity !== null;
  const unitPrice = parseOptionalUnitPrice(leistung?.unitPrice);
  const unitLabel = leistung?.unitLabel ?? null;

  const [serviceDate, setServiceDate] = useState(initialDate || today);
  const [rows, setRows] = useState<DeliveryRowDraft[]>(() =>
    plannedQuantity !== null ? initialDeliveryRows(today, plannedQuantity) : [],
  );
  const [closeRemainder, setCloseRemainder] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The field shows a typed date it did not take (a day ahead, half a date):
  // nothing is sent while it does, never the previous date (QA 2026-11-30 E-1).
  const [dateRefused, setDateRefused] = useState(false);

  const leistungId = leistung?.id ?? null;

  useEffect(() => {
    if (!leistungId) return;
    const currentToday = appDateKey(new Date());
    setServiceDate(initialDate || currentToday);
    setDateRefused(false);
    setCloseRemainder(false);
    setError(null);
    nextRowIdRef.current = 2;
    if (plannedQuantity !== null) {
      setRows(initialDeliveryRows(currentToday, plannedQuantity, "delivery-row-1"));
    } else {
      setRows([]);
    }
  }, [initialDate, leistungId, plannedQuantity]);

  const splitEvaluation = useMemo(
    () =>
      canSplit && plannedQuantity !== null
        ? evaluateDeliveryPlan(rows, { today, plannedQuantity, unitPrice })
        : null,
    [canSplit, plannedQuantity, rows, today, unitPrice],
  );

  const singleValid =
    /^\d{4}-\d{2}-\d{2}$/u.test(serviceDate) && serviceDate <= today && !dateRefused;
  const valid = canSplit ? Boolean(splitEvaluation?.valid) : singleValid;

  function updateRow(id: string, patch: Partial<DeliveryRowDraft>) {
    setRows((current) =>
      current.map((row) => (row.id === id ? { ...row, ...patch } : row)),
    );
  }

  function addRow() {
    if (busy || plannedQuantity === null || rows.length >= MAX_DELIVERY_ROWS) return;
    const rowId = `delivery-row-${nextRowIdRef.current}`;
    nextRowIdRef.current += 1;
    setRows((current) => [
      ...current,
      {
        id: rowId,
        serviceDate: today,
        quantity: nextDeliveryRowQuantity(current, plannedQuantity),
        dateRefused: false,
      },
    ]);
  }

  function removeRow(id: string) {
    if (busy || rows.length <= 1) return;
    setRows((current) => current.filter((row) => row.id !== id));
  }

  async function submit() {
    if (!orderId || !leistung || !valid || busy) return;
    if (!canSplit && dateRefused) return;
    setBusy(true);
    setError(null);
    try {
      if (correcting) {
        await setOrderLeistungServiceDate(orderId, leistung.id, serviceDate);
      } else if (canSplit && splitEvaluation) {
        const payload = buildDeliverLeistungPayload(rows, splitEvaluation, closeRemainder);
        await deliverOrderLeistung(orderId, leistung.id, payload);
        notifyOrderBudgetChanged(orderId);
      } else {
        await deliverOrderLeistung(orderId, leistung.id, serviceDate);
        notifyOrderBudgetChanged(orderId);
      }
      clearApiCache(`/orders/${orderId}`);
      onDelivered();
      onClose();
    } catch (reason) {
      if (reason instanceof ApiRequestError && reason.code === "leistung_split_not_allowed") {
        setError(
          de
            ? "Für diese Position ist keine Aufteilung oder Mengenänderung möglich."
            : "Для этой позиции недоступны разбивка по датам и изменение количества.",
        );
      } else {
        setError(
          reason instanceof Error
            ? reason.message
            : correcting
              ? de
                ? "Das Leistungsdatum wurde nicht gespeichert"
                : "Дата оказания не сохранена"
              : de
                ? "Die Leistung konnte nicht als erbracht markiert werden"
                : "Не удалось отметить услугу как оказанную",
        );
      }
    } finally {
      setBusy(false);
    }
  }

  const formatQty = (value: number) => formatDeliveryQuantityDisplay(value, lang);
  // «+1 день», «2 дня»: the unit takes the form of its count (QA T3-21).
  const qtyWithUnit = (value: number) =>
    unitLabel ? `${formatQty(value)} ${serviceBillingUnitCountLabel(unitLabel, value, lang)}` : formatQty(value);

  return (
    <Dialog open={Boolean(leistung)} onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent
        className={canSplit ? "sm:max-w-xl" : "sm:max-w-md"}
        data-testid="deliver-leistung-dialog"
      >
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={CheckCircle2}>
              {correcting
                ? de ? "Leistungsdatum" : "Дата оказания"
                : de ? "Als erbracht markieren" : "Отметить как оказанную"}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>

        <div className="space-y-3">
          <p className="break-words text-sm font-medium text-foreground">{leistung?.name}</p>

          {unsignedOrder && !correcting ? (
            <div data-testid="deliver-leistung-unsigned-order">
              <Banner tone="warning" withIcon>
                {de
                  ? "Der Auftrag ist noch nicht unterschrieben."
                  : "Заказ ещё не подписан."}
              </Banner>
            </div>
          ) : null}

          {!correcting && plannedQuantity !== null ? (
            <div
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/70 bg-muted/25 px-3 py-2 text-xs"
              data-testid="deliver-leistung-plan-summary"
            >
              <span className="text-muted-foreground">
                {de ? "Geplant" : "Запланировано"}:{" "}
                <strong className="font-mono font-semibold text-foreground tabular-nums">
                  {qtyWithUnit(plannedQuantity)}
                </strong>
              </span>
              {unitPrice !== null ? (
                <span className="font-mono text-muted-foreground tabular-nums">
                  × {formatMoneyLabel(unitPrice, leistung?.currency)}
                </span>
              ) : null}
            </div>
          ) : null}

          {canSplit && splitEvaluation && plannedQuantity !== null ? (
            <div className="space-y-2.5">
              <div className="hidden grid-cols-[minmax(0,1fr)_8.5rem_2rem] items-center gap-2 text-xs font-medium text-muted-foreground sm:grid">
                <span>{de ? "Leistungsdatum" : "Дата оказания"}</span>
                <span>{de ? "Menge" : "Количество"}</span>
                <span />
              </div>

              <div className="max-h-72 space-y-2 overflow-y-auto pr-0.5" data-testid="deliver-leistung-rows">
                {rows.map((row, index) => {
                  const rowEval = splitEvaluation.rows[index];
                  const rowDateId = `${fieldId}-date-${row.id}`;
                  const rowQtyId = `${fieldId}-qty-${row.id}`;
                  const rowNumber = index + 1;

                  return (
                    <div
                      key={row.id}
                      className="grid grid-cols-1 gap-2 rounded-lg border border-border/60 bg-background p-2 sm:grid-cols-[minmax(0,1fr)_8.5rem_2rem] sm:items-start sm:border-0 sm:bg-transparent sm:p-0"
                      data-testid="deliver-leistung-row"
                    >
                      <div className="min-w-0 space-y-1">
                        <label
                          htmlFor={rowDateId}
                          className="block text-[11px] font-medium text-muted-foreground sm:sr-only"
                        >
                          {de ? `Leistungsdatum ${rowNumber}` : `Дата оказания ${rowNumber}`}
                        </label>
                        <GuardedDateInput
                          id={rowDateId}
                          max={today}
                          value={row.serviceDate}
                          disabled={busy}
                          aria-label={de ? `Leistungsdatum ${rowNumber}` : `Дата оказания ${rowNumber}`}
                          aria-invalid={rowEval?.dateProblem ? true : undefined}
                          onChange={(event) => updateRow(row.id, { serviceDate: event.target.value })}
                          onRefusedChange={(refused) => updateRow(row.id, { dateRefused: refused })}
                        />
                        {rowEval?.dateProblem === "future" ? (
                          <p role="alert" className="text-xs text-destructive">
                            {de ? "Das Datum darf nicht in der Zukunft liegen." : "Дата не может быть в будущем."}
                          </p>
                        ) : rowEval?.dateProblem === "empty" || rowEval?.dateProblem === "invalid" ? (
                          <p role="alert" className="text-xs text-destructive">
                            {de ? "Gültiges Datum eingeben." : "Укажите корректную дату."}
                          </p>
                        ) : null}
                      </div>

                      <div className="min-w-0 space-y-1">
                        <label
                          htmlFor={rowQtyId}
                          className="block text-[11px] font-medium text-muted-foreground sm:sr-only"
                        >
                          {de ? `Menge ${rowNumber}` : `Количество ${rowNumber}`}
                        </label>
                        <Input
                          id={rowQtyId}
                          className="font-mono tabular-nums"
                          inputMode="decimal"
                          value={row.quantity}
                          disabled={busy}
                          placeholder={de ? "Menge" : "Кол-во"}
                          aria-label={de ? `Menge ${rowNumber}` : `Количество ${rowNumber}`}
                          aria-invalid={rowEval?.quantityProblem ? true : undefined}
                          onChange={(event) => updateRow(row.id, { quantity: event.target.value })}
                        />
                        {rowEval?.quantityProblem ? (
                          <p role="alert" className="text-xs text-destructive">
                            {deliveryQuantityProblemMessage(rowEval.quantityProblem, lang)}
                          </p>
                        ) : null}
                      </div>

                      <div className="flex items-start justify-end pt-0.5">
                        {rows.length > 1 ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                            disabled={busy}
                            aria-label={de ? `Zeile ${rowNumber} entfernen` : `Удалить дату ${rowNumber}`}
                            title={de ? "Zeile entfernen" : "Удалить дату"}
                            data-testid="deliver-leistung-remove-row"
                            onClick={() => removeRow(row.id)}
                          >
                            <Trash2 className="size-3.5" />
                          </Button>
                        ) : (
                          <span className="inline-block size-8" aria-hidden="true" />
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={busy || rows.length >= MAX_DELIVERY_ROWS}
                  data-testid="deliver-leistung-add-row"
                  onClick={addRow}
                >
                  <Plus className="size-3.5" />
                  {de ? "Datum hinzufügen" : "Добавить дату"}
                </Button>
                {rows.length >= MAX_DELIVERY_ROWS ? (
                  <span className="text-xs text-muted-foreground">
                    {de
                      ? `Maximal ${MAX_DELIVERY_ROWS} Daten`
                      : `Максимум ${MAX_DELIVERY_ROWS} дат`}
                  </span>
                ) : null}
              </div>

              <div
                className={cn(
                  "space-y-2 rounded-lg border px-3 py-2.5 text-xs",
                  splitEvaluation.kind === "exact" &&
                    "border-emerald-200/80 bg-emerald-50/60 text-emerald-950 dark:border-emerald-900/60 dark:bg-emerald-950/30 dark:text-emerald-100",
                  splitEvaluation.kind === "partial" &&
                    "border-sky-200/80 bg-sky-50/60 text-sky-950 dark:border-sky-900/60 dark:bg-sky-950/30 dark:text-sky-100",
                  splitEvaluation.kind === "excess" &&
                    "border-amber-200/90 bg-amber-50/70 text-amber-950 dark:border-amber-900/60 dark:bg-amber-950/30 dark:text-amber-100",
                )}
                data-testid="deliver-leistung-summary"
                data-delivery-kind={splitEvaluation.kind}
              >
                {splitEvaluation.kind === "exact" ? (
                  <div className="flex flex-wrap items-center justify-between gap-1 font-medium">
                    <span>
                      {de
                        ? `Planmäßig: ${qtyWithUnit(splitEvaluation.totalQuantity)} von ${formatQty(plannedQuantity)}`
                        : `По плану: ${qtyWithUnit(splitEvaluation.totalQuantity)} из ${formatQty(plannedQuantity)}`}
                    </span>
                    {rows.length > 1 ? (
                      <span className="font-mono tabular-nums opacity-85">
                        {de ? `Aufgeteilt auf ${rows.length} Daten` : `Разбивка на ${ruDateCountLabel(rows.length)}`}
                      </span>
                    ) : null}
                  </div>
                ) : null}

                {splitEvaluation.kind === "partial" ? (
                  <div className="space-y-2" data-testid="deliver-leistung-partial-summary">
                    <div className="flex flex-wrap items-center justify-between gap-1 font-medium">
                      <span>
                        {de
                          ? `Teilerbringung: ${qtyWithUnit(splitEvaluation.totalQuantity)} von ${formatQty(plannedQuantity)}`
                          : `Частичное выполнение: ${qtyWithUnit(splitEvaluation.totalQuantity)} из ${formatQty(plannedQuantity)}`}
                      </span>
                      <span className="font-mono font-semibold tabular-nums">
                        {de
                          ? `Rest: ${qtyWithUnit(splitEvaluation.remainingQuantity)}`
                          : `Остаток: ${qtyWithUnit(splitEvaluation.remainingQuantity)}`}
                      </span>
                    </div>

                    <div className="space-y-1.5">
                      <div
                        role="radiogroup"
                        aria-label={de ? "Umgang mit dem Rest" : "Что сделать с остатком"}
                        data-testid="deliver-leistung-remainder-choice"
                        className="inline-flex flex-wrap rounded-md border border-border/70 bg-background/85 p-0.5"
                      >
                        {(
                          [
                            {
                              value: false,
                              label: de ? "Im Plan belassen" : "Оставить в плане",
                            },
                            {
                              value: true,
                              label: de ? "Rest abschließen" : "Закрыть остаток",
                            },
                          ] as const
                        ).map((option) => {
                          const active = closeRemainder === option.value;
                          return (
                            <button
                              key={String(option.value)}
                              type="button"
                              role="radio"
                              aria-checked={active}
                              disabled={busy}
                              data-testid={
                                option.value
                                  ? "deliver-leistung-close-remainder"
                                  : "deliver-leistung-keep-remainder"
                              }
                              className={cn(
                                "rounded px-2.5 py-1 text-xs font-medium transition-colors",
                                active
                                  ? "bg-primary text-primary-foreground shadow-xs"
                                  : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
                              )}
                              onClick={() => setCloseRemainder(option.value)}
                            >
                              {option.label}
                            </button>
                          );
                        })}
                      </div>
                      <p className="text-[11px] leading-snug opacity-85">
                        {closeRemainder
                          ? de
                            ? `Der Rest (${qtyWithUnit(splitEvaluation.remainingQuantity)}) wird geschlossen; die Position schließt mit ${qtyWithUnit(splitEvaluation.totalQuantity)} ab.`
                            : `Остаток (${qtyWithUnit(splitEvaluation.remainingQuantity)}) будет закрыт; позиция завершится с фактическим объёмом ${qtyWithUnit(splitEvaluation.totalQuantity)}.`
                          : de
                            ? `Der Rest (${qtyWithUnit(splitEvaluation.remainingQuantity)}) bleibt als «Geplant» für spätere Termine offen.`
                            : `Остаток (${qtyWithUnit(splitEvaluation.remainingQuantity)}) останется со статусом «Запланировано» для последующего выполнения.`}
                      </p>
                    </div>
                  </div>
                ) : null}

                {splitEvaluation.kind === "excess" ? (
                  <div className="space-y-1" data-testid="deliver-leistung-excess-summary">
                    <div className="flex flex-wrap items-center justify-between gap-1 font-medium">
                      <span>
                        {de
                          ? `Über Plan: +${qtyWithUnit(splitEvaluation.excessQuantity)}`
                          : `Сверх плана: +${qtyWithUnit(splitEvaluation.excessQuantity)}`}
                      </span>
                      <span className="font-mono font-semibold tabular-nums">
                        {de
                          ? `${formatQty(splitEvaluation.totalQuantity)} statt ${formatQty(plannedQuantity)}`
                          : `${formatQty(splitEvaluation.totalQuantity)} вместо ${formatQty(plannedQuantity)}`}
                      </span>
                    </div>
                    <p className="text-[11px] leading-snug opacity-85">
                      {de
                        ? "Alle angegebenen Daten und Ist-Mengen werden erfasst; die Kundenunterschrift bleibt erhalten."
                        : "Будут зафиксированы все указанные даты и фактический объём; подпись клиента сохранится."}
                    </p>
                    {/* The excess against the contract sum of GMED's own services: warns, never blocks (QA T3-13).
                        Shown only when the caller says the line is no outlay. */}
                    {orderId && leistung?.isCostPassthrough === false ? (
                      <OrderBudgetIndicator
                        orderId={orderId}
                        lang={lang}
                        deltaGross={excessOwnServicesGross({
                          excessQuantity: splitEvaluation.excessQuantity,
                          unitPrice,
                          vatRate: leistung?.vatRate,
                          discountPercent: leistung?.discountPercent,
                          isCostPassthrough: leistung?.isCostPassthrough,
                        })}
                        testId="deliver-leistung-budget"
                      />
                    ) : null}
                  </div>
                ) : null}
              </div>

              {splitEvaluation.totalExceedsMax ? (
                <p role="alert" className="text-xs text-destructive">
                  {de
                    ? "Die Gesamtmenge überschreitet das zulässige Maximum."
                    : "Суммарное количество превышает допустимый максимум."}
                </p>
              ) : null}
              {splitEvaluation.totalAmountExceedsMax ? (
                <p role="alert" className="text-xs text-destructive">
                  {de
                    ? "Der Gesamtbetrag überschreitet das zulässige Maximum."
                    : "Итоговая сумма превышает допустимый максимум."}
                </p>
              ) : null}
            </div>
          ) : (
            <>
              <Field htmlFor={fieldId} label={de ? "Leistungsdatum" : "Дата оказания"}>
                <GuardedDateInput
                  id={fieldId}
                  max={today}
                  value={serviceDate}
                  disabled={busy}
                  aria-invalid={!singleValid || undefined}
                  onChange={(event) => setServiceDate(event.target.value)}
                  onRefusedChange={setDateRefused}
                />
              </Field>
              {serviceDate > today ? (
                <p role="alert" className="text-xs text-destructive">
                  {de ? "Das Datum darf nicht in der Zukunft liegen." : "Дата не может быть в будущем."}
                </p>
              ) : null}
            </>
          )}

          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
        </div>

        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
            {de ? "Abbrechen" : "Отмена"}
          </Button>
          <Button
            type="button"
            disabled={!valid || busy}
            data-testid="deliver-leistung-confirm"
            onClick={() => void submit()}
          >
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCircle2 className="size-4" />}
            {correcting
              ? de ? "Speichern" : "Сохранить"
              : de ? "Als erbracht markieren" : "Отметить как оказанную"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
