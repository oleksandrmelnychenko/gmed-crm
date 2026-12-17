import { memo, useCallback, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Ban,
  CheckCircle2,
  LoaderCircle,
  Pencil,
  ReceiptText,
  Trash2,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { apiFetch, clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { byServiceDay } from "@/lib/service-day-order";
import { cn } from "@/lib/utils";
import { updateInvoiceStatus } from "@/pages/invoices/data/invoice-api";
import { invoiceConfirmationField } from "@/pages/invoices/model/invoice-errors";
import type { InvoiceItem } from "@/pages/invoices/model/types";

import {
  createBasketInvoice,
  createOrderEstimate,
  fetchOrderQuotes,
  splitOrderBasketItemsSequentially,
  updateOrderBasketItem,
} from "../../data/order-basket-api";
import { runWithFinally } from "../../model/async-task";
import {
  basketDateLabel,
  basketItemBillable,
  basketItemRemovable,
  basketOpenQuantity,
  basketQuantityProblemMessage,
  basketUnitRequiresWholeNumber,
  invoiceDraftLine,
  invoiceDraftLineProblem,
  invoiceDraftRest,
  invoiceDraftTotals,
  invoiceableQuoteId,
  openBasketItems,
  parseBasketAmount,
  parseBasketQuantity,
  type BasketItem,
  type InvoiceDraftLine,
  type OrderBasket,
} from "../../model/order-basket";
import { localizeBasketError } from "../../model/order-basket-errors";
import { OrderInvoiceReleaseDialog } from "../order-patient-invoice-modals";
import { ItemChips, NUMBER, type Tx } from "./basket-shared";

const EMPTY_STRING_SET: ReadonlySet<string> = new Set();
const REMAINDER_CHOICES = ["open", "not_billable"] as const;

const OpenBasketColumn = memo(function OpenBasketColumn({
  open,
  processed,
  canEdit,
  canBill,
  tx,
  de,
  money,
  onMoveToInvoice,
  onMarkProcessed,
  onReopen,
  onEdit,
  onRemove,
}: {
  open: readonly BasketItem[];
  processed: readonly BasketItem[];
  canEdit: boolean;
  canBill: boolean;
  tx: Tx;
  de: boolean;
  money: (value: unknown) => string;
  onMoveToInvoice: (item: BasketItem) => void;
  onMarkProcessed: (item: BasketItem) => void;
  onReopen: (item: BasketItem) => void;
  onEdit: (item: BasketItem) => void;
  onRemove: (item: BasketItem) => void;
}) {
  return (
    <div className="space-y-2 rounded-xl border border-border/70 bg-card p-3">
      <h4 className="text-xs font-semibold">
        {tx("Выполнено", "Erbracht")} <span className={cn(NUMBER, "text-muted-foreground")}>{open.length}</span>
      </h4>
      {open.length === 0 ? <p className="text-xs text-muted-foreground">—</p> : null}
      <ul className="space-y-1.5">
        {open.map((item) => (
          <li key={item.id} className="flex flex-col gap-2 rounded-lg border border-border/60 p-2 sm:flex-row sm:flex-wrap sm:items-start">
            <div className="flex min-w-0 flex-1 items-start justify-between gap-2 sm:min-w-[12rem]">
              <div className="min-w-0 flex-1">
                <div className="break-words text-sm font-medium sm:truncate">{item.description}</div>
                <div className="break-words text-xs text-muted-foreground">
                  <span className={NUMBER}>{basketDateLabel(item)}</span>
                  {" · "}
                  <span className={NUMBER}>{basketOpenQuantity(item).toLocaleString("de-DE")} × {money(item.unit_price)}</span>
                  {item.provider_id && item.provider_name ? (
                    <>
                      {" · "}
                      <StaffLink to={`/providers/${item.provider_id}`} className="text-sky-700 hover:underline dark:text-sky-400">
                        {item.provider_name}
                      </StaffLink>
                    </>
                  ) : null}
                  {item.performed_by_name ? ` · ${item.performed_by_name}` : ""}
                </div>
                <ItemChips item={item} tx={tx} de={de} />
              </div>
              <span className={cn(NUMBER, "shrink-0 text-sm font-semibold")}>
                {money(item.on_invoice ? item.open_gross : item.gross)}
              </span>
            </div>
            {canBill || (canEdit && item.editable) ? (
              <div className="flex flex-wrap items-center gap-1.5 sm:flex-col sm:items-end sm:gap-1">
                {canBill ? (
                  <Button
                    type="button"
                    size="sm"
                    className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                    onClick={() => onMoveToInvoice(item)}
                  >
                    {tx("В счёт", "Abrechnen")}
                    <ArrowRight className="size-3.5 shrink-0" />
                  </Button>
                ) : null}
                {canBill && item.editable ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-auto min-h-9 max-w-full whitespace-normal py-1.5 text-left pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                    onClick={() => onMarkProcessed(item)}
                  >
                    <Ban className="size-3.5 shrink-0" />
                    {tx("Учтено, не выставлять", "Erfasst, nicht berechnen")}
                  </Button>
                ) : null}
                {(item.editable && canEdit) || basketItemRemovable(item, canEdit) ? (
                  <div className="flex flex-wrap items-center justify-end gap-1">
                    {item.editable && canEdit ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                        onClick={() => onEdit(item)}
                      >
                        <Pencil className="size-3.5 shrink-0" />
                        {tx("Изменить", "Bearbeiten")}
                      </Button>
                    ) : null}
                    {basketItemRemovable(item, canEdit) ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        className="min-h-9 text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                        data-testid={`basket-remove-item-${item.id}`}
                        onClick={() => onRemove(item)}
                      >
                        <Trash2 className="size-3.5 shrink-0" />
                        {tx("Удалить", "Entfernen")}
                      </Button>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      {processed.length > 0 ? (
        <div className="space-y-1 border-t border-border/60 pt-2">
          <h5 className="text-[11px] font-semibold text-muted-foreground">
            {tx("Учтено, не выставляется", "Erfasst, nicht berechnet")}
          </h5>
          {processed.map((item) => (
            <div key={item.id} className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground opacity-80">
              <span className="min-w-0 flex-1 break-words sm:truncate">
                {basketDateLabel(item)} · {item.description}{item.not_billable_reason ? ` · ${item.not_billable_reason}` : ""}
              </span>
              <span className={cn(NUMBER, "shrink-0")}>{money(item.gross)}</span>
              {canBill ? (
                <Button
                  type="button"
                  size="xs"
                  variant="ghost"
                  className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                  onClick={() => onReopen(item)}
                >
                  {tx("Вернуть", "Zurück")}
                </Button>
              ) : null}
              {basketItemRemovable(item, canEdit) ? (
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  className="size-9 text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:size-11 lg:pointer-fine:size-6"
                  aria-label={tx("Удалить", "Entfernen")}
                  title={tx("Удалить", "Entfernen")}
                  data-testid={`basket-remove-item-${item.id}`}
                  onClick={() => onRemove(item)}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              ) : null}
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
});

const InvoiceDraftLineRow = memo(function InvoiceDraftLineRow({
  line,
  item,
  tx,
  de,
  money,
  onRemoveLine,
  onUpdateLine,
}: {
  line: InvoiceDraftLine;
  item: BasketItem;
  tx: Tx;
  de: boolean;
  money: (value: unknown) => string;
  onRemoveLine: (id: string) => void;
  onUpdateLine: (id: string, patch: Partial<InvoiceDraftLine>) => void;
}) {
  const problem = invoiceDraftLineProblem(line, item);
  const rest = invoiceDraftRest(line, item);
  const wholeOnly =
    !item.is_cost_passthrough
    && item.source !== "concierge_service"
    && basketUnitRequiresWholeNumber(item.unit_label);

  return (
    <li className="space-y-1.5 rounded-lg border border-border/60 p-2">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-medium">{item.description}</div>
          <div className={cn(NUMBER, "text-xs text-muted-foreground")}>
            {basketDateLabel(item)} · {money(item.unit_price)}
          </div>
        </div>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          aria-label={tx("Вернуть в выполненные", "Zurück zu erbracht")}
          onClick={() => onRemoveLine(line.id)}
        >
          <ArrowLeft className="size-3.5" />
        </Button>
      </div>
      <div aria-hidden="true" className="grid grid-cols-2 gap-1.5 text-[11px] text-muted-foreground sm:grid-cols-[5rem_5rem_1fr]">
        <span>{tx("Кол-во", "Menge")}</span>
        <span>{tx("Скидка, %", "Rabatt, %")}</span>
      </div>
      <div className="!mt-0.5 grid grid-cols-2 gap-1.5 sm:grid-cols-[5rem_5rem_1fr]">
        <Input
          aria-label={tx("Кол-во", "Menge")}
          data-testid={`basket-line-quantity-${line.id}`}
          className={cn(NUMBER, problem && "border-destructive")}
          inputMode={wholeOnly ? "numeric" : "decimal"}
          step={wholeOnly ? "1" : "any"}
          min={wholeOnly ? "1" : undefined}
          aria-invalid={problem !== null || undefined}
          value={line.quantity}
          disabled={item.is_cost_passthrough || item.source === "concierge_service"}
          onChange={(event) => onUpdateLine(line.id, { quantity: event.target.value })}
        />
        <Input
          aria-label={tx("Скидка, %", "Rabatt, %")}
          className={NUMBER}
          inputMode="decimal"
          value={line.discount}
          disabled={item.is_cost_passthrough || item.on_invoice || item.source === "concierge_service"}
          onChange={(event) => onUpdateLine(line.id, { discount: event.target.value })}
        />
        <Input
          aria-label={tx("Примечание", "Hinweis")}
          className="col-span-2 sm:col-span-1"
          maxLength={300}
          value={line.note}
          disabled={item.source === "concierge_service"}
          placeholder={tx("Примечание", "Hinweis")}
          onChange={(event) => onUpdateLine(line.id, { note: event.target.value })}
        />
      </div>
      {problem === "whole_number_required" ? (
        <p role="alert" data-testid={`basket-line-quantity-error-${line.id}`} className="text-xs text-destructive">
          {basketQuantityProblemMessage("whole_number_required", de, item.unit_label)}
        </p>
      ) : problem === "above_delivered" ? (
        <p role="alert" className="text-xs text-destructive">
          {tx(
            `Больше выполненного (${basketOpenQuantity(item).toLocaleString("ru-RU")})`,
            `Mehr als erbracht (${basketOpenQuantity(item).toLocaleString("de-DE")})`,
          )}
        </p>
      ) : problem === "invalid" ? (
        <p role="alert" className="text-xs text-destructive">
          {basketQuantityProblemMessage("invalid", de, item.unit_label)}
        </p>
      ) : null}
      {rest > 0 && problem === null ? (
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="text-muted-foreground">
            {tx("Остаток", "Rest")} <span className={NUMBER}>{rest.toLocaleString(de ? "de-DE" : "ru-RU")}</span>:
          </span>
          <div role="radiogroup" className="inline-flex flex-wrap rounded-md border border-border/70 p-0.5">
            {REMAINDER_CHOICES.map((choice) => (
              <button
                key={choice}
                type="button"
                role="radio"
                aria-checked={line.remainder === choice}
                className={cn(
                  "min-h-8 rounded px-2 py-1 font-medium pointer-coarse:min-h-10 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0.5",
                  line.remainder === choice ? "bg-primary text-primary-foreground" : "text-muted-foreground hover:bg-muted/60",
                )}
                onClick={() => onUpdateLine(line.id, { remainder: choice })}
              >
                {choice === "open" ? tx("Не обработано", "Offen lassen") : tx("Учтено, не выставлять", "Erfasst, nicht berechnen")}
              </button>
            ))}
          </div>
        </div>
      ) : null}
    </li>
  );
});

export function BasketInvoiceColumns({
  basket,
  orderId,
  patientId,
  canEdit,
  canBill,
  lang,
  tx,
  de,
  money,
  onEdit,
  onRemove,
  onChanged,
}: {
  basket: OrderBasket;
  orderId: string;
  patientId: string | null;
  canEdit: boolean;
  canBill: boolean;
  lang: Lang;
  tx: Tx;
  de: boolean;
  money: (value: unknown) => string;
  onEdit: (item: BasketItem) => void;
  onRemove: (item: BasketItem) => void;
  onChanged: () => void;
}) {
  const [lines, setLines] = useState<InvoiceDraftLine[]>([]);
  const [invoiceType, setInvoiceType] = useState<"interim" | "final">("interim");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestIdRef = useRef<string | null>(null);
  const [estimateMissing, setEstimateMissing] = useState(false);
  const [pendingRelease, setPendingRelease] = useState<InvoiceItem | null>(null);
  const [confirmIssue, setConfirmIssue] = useState<{ withEstimate: boolean } | null>(null);

  const byId = useMemo(() => new Map(basket.items.map((item) => [item.id, item])), [basket.items]);
  const activeLines = useMemo(
    () =>
      byServiceDay(
        lines.filter((line) => {
          const item = byId.get(line.id);
          return Boolean(item && basketItemBillable(item));
        }),
        (line) => byId.get(line.id),
      ),
    [lines, byId],
  );

  const movedIdsKey = activeLines.map((line) => line.id).join("\u0001");
  const moved = useMemo(
    () => (movedIdsKey ? new Set(movedIdsKey.split("\u0001")) : EMPTY_STRING_SET),
    [movedIdsKey],
  );
  const open = useMemo(() => openBasketItems(basket.items, moved), [basket.items, moved]);
  const processed = useMemo(
    () => basket.items.filter((item) => !item.patient_billable && !item.on_invoice),
    [basket.items],
  );
  const totals = useMemo(() => invoiceDraftTotals(activeLines, byId), [activeLines, byId]);

  const moveToInvoice = useCallback(
    (item: BasketItem) => {
      setLines((current) => [
        ...current.filter((entry) => entry.id !== item.id && byId.has(entry.id)),
        invoiceDraftLine(item),
      ]);
    },
    [byId],
  );

  const removeLine = useCallback((id: string) => {
    setLines((current) => current.filter((entry) => entry.id !== id));
  }, []);

  const updateLine = useCallback((id: string, patch: Partial<InvoiceDraftLine>) => {
    setLines((current) => current.map((line) => (line.id === id ? { ...line, ...patch } : line)));
  }, []);

  const handleMarkProcessed = useCallback(
    (item: BasketItem) => {
      setError(null);
      void updateOrderBasketItem(orderId, item.id, { patient_billable: false })
        .then(() => onChanged())
        .catch((reason: unknown) => {
          setError(localizeBasketError(reason, lang, tx("Не сохранено", "Nicht gespeichert"), basket.currency));
        });
    },
    [basket.currency, lang, onChanged, orderId, tx],
  );

  const handleReopen = useCallback(
    (item: BasketItem) => {
      setError(null);
      setLines((current) => current.filter((entry) => entry.id !== item.id));
      void updateOrderBasketItem(orderId, item.id, { patient_billable: true })
        .then(() => onChanged())
        .catch((reason: unknown) => {
          setError(localizeBasketError(reason, lang, tx("Не сохранено", "Nicht gespeichert"), basket.currency));
        });
    },
    [basket.currency, lang, onChanged, orderId, tx],
  );

  const hasProblem = activeLines.some((line) => {
    const item = byId.get(line.id);
    return !item || invoiceDraftLineProblem(line, item) !== null;
  });

  async function createInvoice(withEstimate = false, issueImmediately = false) {
    if (!patientId || activeLines.length === 0 || busy || hasProblem) return;
    setBusy(true);
    setError(null);
    let changed = false;
    await runWithFinally(
      async () => {
        try {
          let quoteId = invoiceableQuoteId(await fetchOrderQuotes(orderId));
          if (!quoteId && !withEstimate) {
            setEstimateMissing(true);
            setError(tx("У заказа нет сметы для счёта", "Der Auftrag hat keinen abrechenbaren Kostenvoranschlag"));
            return;
          }
          if (quoteId) setEstimateMissing(false);

          const discountUpdates: Array<{ itemId: string; discount: string }> = [];
          const splits: Array<{ orderLeistungId: string; quantity: string; remainder: "open" | "not_billable" }> = [];
          for (const line of activeLines) {
            const item = byId.get(line.id);
            if (!item || item.is_cost_passthrough || item.source === "concierge_service" || item.on_invoice) continue;
            const discount = parseBasketAmount(line.discount) ?? 0;
            if (!item.quoted && discount !== Number(item.discount_percent)) {
              discountUpdates.push({ itemId: item.id, discount: String(discount) });
            }
            if (invoiceDraftRest(line, item) > 0) {
              splits.push({
                orderLeistungId: item.id,
                quantity: String(parseBasketQuantity(line.quantity)),
                remainder: line.remainder,
              });
            }
          }
          if (discountUpdates.length > 0) {
            await Promise.all(
              discountUpdates.map(async ({ itemId, discount }) => {
                await updateOrderBasketItem(orderId, itemId, { discount_percent: discount });
                changed = true;
              }),
            );
          }
          if (splits.length > 0) {
            await splitOrderBasketItemsSequentially(orderId, splits, () => {
              changed = true;
            });
          }

          if (!quoteId) {
            quoteId = (await createOrderEstimate(orderId)).id;
            changed = true;
          }
          const requestId = requestIdRef.current ?? crypto.randomUUID();
          requestIdRef.current = requestId;
          const invoice = await createBasketInvoice({
            requestId,
            patientId,
            orderId,
            quoteId,
            currency: basket.currency,
            invoiceType,
            lines: activeLines,
          });
          setLines([]);
          requestIdRef.current = null;
          setEstimateMissing(false);
          clearApiCache("/invoices");
          clearApiCache("/orders");

          if (issueImmediately) {
            try {
              const released = await updateInvoiceStatus(invoice.id, { status: "sent" });
              const issuedNum = released.invoice_number ? ` ${released.invoice_number}` : "";
              toast.success(de ? `Rechnung${issuedNum} ausgestellt` : `Счёт${issuedNum} выставлен`, 6000);
              onChanged();
              return;
            } catch (releaseReason: unknown) {
              onChanged();
              if (invoiceConfirmationField(releaseReason)) {
                const draft = await apiFetch<InvoiceItem>(`/invoices/${encodeURIComponent(invoice.id)}`, { forceFresh: true }).catch(() => null);
                if (draft) {
                  setPendingRelease(draft);
                  return;
                }
              }
              setError(
                localizeBasketError(
                  releaseReason,
                  lang,
                  tx(
                    "Черновик создан, но выставить счёт сразу не удалось — проверьте в «Счета пациенту».",
                    "Entwurf erstellt, sofortiges Ausstellen fehlgeschlagen — bitte unter «Patientenrechnungen» prüfen.",
                  ),
                  basket.currency,
                ),
              );
              return;
            }
          }

          const number = invoice.invoice_number ? ` ${invoice.invoice_number}` : "";
          toast.success(de ? `Rechnungsentwurf${number} erstellt` : `Черновик счёта${number} создан`, 6000);
          onChanged();
        } catch (reason) {
          setError(localizeBasketError(reason, lang, tx("Счёт не создан", "Rechnung nicht erstellt"), basket.currency));
          if (changed) onChanged();
        }
      },
      () => setBusy(false),
    );
  }

  return (
    <div className="grid grid-cols-1 gap-3 lg:grid-cols-2" data-testid="basket-invoice-columns">
      <OpenBasketColumn
        open={open}
        processed={processed}
        canEdit={canEdit}
        canBill={canBill}
        tx={tx}
        de={de}
        money={money}
        onMoveToInvoice={moveToInvoice}
        onMarkProcessed={handleMarkProcessed}
        onReopen={handleReopen}
        onEdit={onEdit}
        onRemove={onRemove}
      />

      <div className="space-y-2 rounded-xl border border-primary/40 bg-card p-3">
        <h4 className="flex items-center gap-1.5 text-xs font-semibold">
          <SectionHeading icon={ReceiptText}>{tx("В счёт", "In die Rechnung")}</SectionHeading> <span className={cn(NUMBER, "text-muted-foreground")}>{activeLines.length}</span>
        </h4>
        {activeLines.length === 0 ? <p className="text-xs text-muted-foreground">—</p> : null}
        <ul className="space-y-1.5">
          {activeLines.map((line) => {
            const item = byId.get(line.id);
            if (!item) return null;
            return (
              <InvoiceDraftLineRow
                key={line.id}
                line={line}
                item={item}
                tx={tx}
                de={de}
                money={money}
                onRemoveLine={removeLine}
                onUpdateLine={updateLine}
              />
            );
          })}
        </ul>
        <dl className="space-y-0.5 border-t border-border/60 pt-2 text-xs">
          <div className="flex justify-between"><dt>{tx("Нетто", "Netto")}</dt><dd className={NUMBER}>{money(totals.net)}</dd></div>
          <div className="flex justify-between"><dt>{tx("НДС", "USt.")}</dt><dd className={NUMBER}>{money(totals.vat)}</dd></div>
          <div className="flex justify-between text-sm font-semibold"><dt>{tx("Брутто", "Brutto")}</dt><dd className={NUMBER}>{money(totals.gross)}</dd></div>
        </dl>
        {canBill ? (
          <div className="flex flex-wrap items-center justify-end gap-2">
            <NativeComboboxSelect
              aria-label={tx("Тип счёта", "Rechnungsart")}
              value={invoiceType}
              className="min-h-9 w-full pointer-coarse:min-h-11 sm:w-44 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onChange={(event) => setInvoiceType(event.target.value === "final" ? "final" : "interim")}
            >
              <option value="interim">{tx("Промежуточный", "Zwischenrechnung")}</option>
              <option value="final">{tx("Итоговый", "Schlussrechnung")}</option>
            </NativeComboboxSelect>
            <Button
              type="button"
              variant="outline"
              disabled={busy || activeLines.length === 0 || !patientId || hasProblem}
              onClick={() => void createInvoice(false, false)}
              data-testid="basket-create-invoice"
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : <ReceiptText className="size-4" />}
              {tx("Черновик", "Als Entwurf")}
            </Button>
            <Button
              type="button"
              className="bg-emerald-600 text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500"
              disabled={busy || activeLines.length === 0 || !patientId || hasProblem}
              onClick={() => setConfirmIssue({ withEstimate: false })}
              data-testid="basket-create-and-issue-invoice"
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCircle2 className="size-4" />}
              {tx("Выставить счёт", "Rechnung ausstellen")}
            </Button>
          </div>
        ) : null}
        {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
        {estimateMissing && canBill ? (
          <div className="flex flex-wrap justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy || activeLines.length === 0 || !patientId || hasProblem}
              onClick={() => void createInvoice(true, false)}
              data-testid="basket-create-estimate-and-invoice"
            >
              <ReceiptText className="size-4" />
              {tx("Создать смету и черновик", "KV & Entwurf erstellen")}
            </Button>
            <Button
              type="button"
              className="bg-emerald-600 text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500"
              disabled={busy || activeLines.length === 0 || !patientId || hasProblem}
              onClick={() => setConfirmIssue({ withEstimate: true })}
              data-testid="basket-create-estimate-and-issue"
            >
              <CheckCircle2 className="size-4" />
              {tx("Создать смету и выставить", "KV erstellen & ausstellen")}
            </Button>
          </div>
        ) : null}
      </div>
      {pendingRelease ? (
        <OrderInvoiceReleaseDialog
          invoice={pendingRelease}
          currency={basket.currency}
          lang={lang}
          onClose={() => setPendingRelease(null)}
          onReleased={onChanged}
        />
      ) : null}
      {confirmIssue ? (
        <IssueBasketInvoiceDialog
          gross={totals.gross}
          tx={tx}
          money={money}
          onClose={() => setConfirmIssue(null)}
          onConfirm={() => {
            const { withEstimate } = confirmIssue;
            setConfirmIssue(null);
            void createInvoice(withEstimate, true);
          }}
        />
      ) : null}
    </div>
  );
}

export function IssueBasketInvoiceDialog({
  gross,
  tx,
  money,
  onClose,
  onConfirm,
}: {
  gross: unknown;
  tx: Tx;
  money: (value: unknown) => string;
  onClose: () => void;
  onConfirm: () => void;
}) {
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-md" data-testid="basket-issue-invoice-dialog">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={CheckCircle2}>{tx("Выставить счёт", "Rechnung ausstellen")}</SectionHeading></DialogTitle>
          <DialogDescription>
            {tx(
              "Счёту будет присвоен официальный номер и зафиксирован PDF-документ. После выставления позиции счёта редактировать нельзя.",
              "Die Rechnung erhält eine fortlaufende Nummer und wird festgeschrieben. Positionen können danach nicht mehr geändert werden.",
            )}
          </DialogDescription>
        </DialogHeader>
        <div className="flex items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-xs">
          <span className="text-muted-foreground">{tx("Брутто", "Brutto")}</span>
          <span className={cn(NUMBER, "text-base font-semibold text-foreground")}>{money(gross)}</span>
        </div>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>{tx("Назад", "Zurück")}</Button>
          <Button
            type="button"
            className="bg-emerald-600 text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500"
            onClick={onConfirm}
            data-testid="basket-issue-invoice-confirm"
          >
            <CheckCircle2 className="size-4" />
            {tx("Выставить счёт", "Rechnung ausstellen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
