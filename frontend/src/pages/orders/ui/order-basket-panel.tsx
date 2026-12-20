import { startTransition, useCallback, useEffect, useState } from "react";
import {
  Columns2,
  LoaderCircle,
  Plus,
  ShoppingBasket,
  Table2,
} from "lucide-react";

import { notifyOrderBudgetChanged } from "@/components/order-budget/order-budget";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";

import { fetchOrderBasket } from "../data/order-basket-api";
import type { BasketItem, OrderBasket } from "../model/order-basket";
import { localizeBasketError } from "../model/order-basket-errors";
import {
  BasketInvoiceColumns,
  IssueBasketInvoiceDialog,
} from "./basket/basket-invoice-columns";
import {
  BasketItemDialog,
  RemoveBasketItemDialog,
  basketItemFormProblems,
} from "./basket/basket-item-dialog";
import {
  BasketConciergeRows,
  BasketSumsFooter,
  OUTLAY_RECEIPT_ACCEPT,
  OUTLAY_RECEIPT_MAX_BYTES,
  type BasketOutlayDraft,
  type Tx,
} from "./basket/basket-shared";
import { BasketTable } from "./basket/basket-table";

export {
  BasketConciergeRows,
  BasketInvoiceColumns,
  BasketItemDialog,
  BasketTable,
  IssueBasketInvoiceDialog,
  OUTLAY_RECEIPT_ACCEPT,
  OUTLAY_RECEIPT_MAX_BYTES,
  RemoveBasketItemDialog,
  basketItemFormProblems,
  type BasketOutlayDraft,
};

const EMPTY_ITEMS: BasketItem[] = [];
const VIEW_TABS = [
  { key: "invoice", ru: "В счёт", de: "Abrechnen", Icon: Columns2 },
  { key: "table", ru: "Таблица", de: "Tabelle", Icon: Table2 },
] as const;

export function OrderBasketPanel({
  orderId,
  patientId,
  currency,
  lang,
  currentUserId,
  canEdit,
  canBill = canEdit,
  billingView,
  reloadNonce,
  onChanged,
  outlayDraft,
  onOutlayDraftUsed,
  canRecordPayment = false,
  onBillConciergeReceipt,
}: {
  onBillConciergeReceipt?: (externalInvoiceId: string) => void;
  orderId: string;
  patientId: string | null;
  currency: string;
  lang: Lang;
  currentUserId: string | null;
  canEdit: boolean;
  canBill?: boolean;
  billingView: boolean;
  reloadNonce?: number;
  onChanged?: () => void;
  outlayDraft?: BasketOutlayDraft | null;
  onOutlayDraftUsed?: () => void;
  canRecordPayment?: boolean;
}) {
  const de = lang === "de";
  const tx: Tx = useCallback((ru, german) => (de ? german : ru), [de]);
  const [revision, setRevision] = useState(0);
  const fetchKey = `${orderId}:${revision}:${reloadNonce ?? 0}`;
  const [basketState, setBasketState] = useState<{
    key: string;
    basket: OrderBasket | null;
    errorCause: unknown;
  }>({ key: "", basket: null, errorCause: null });
  const [dialog, setDialog] = useState<"service" | "outlay" | null>(null);
  const [dismissedDraftKey, setDismissedDraftKey] = useState<number | null>(null);
  const [editing, setEditing] = useState<BasketItem | null>(null);
  const [removing, setRemoving] = useState<BasketItem | null>(null);
  const [view, setView] = useState<"invoice" | "table">(billingView ? "invoice" : "table");

  useEffect(() => {
    let active = true;
    fetchOrderBasket(orderId)
      .then((value) => {
        if (!active) return;
        setBasketState({ key: fetchKey, basket: value, errorCause: null });
      })
      .catch((reason: unknown) => {
        if (!active) return;
        setBasketState((prev) => ({
          key: fetchKey,
          basket: prev.basket && prev.basket.order_id === orderId ? prev.basket : null,
          errorCause: reason,
        }));
      });
    return () => {
      active = false;
    };
  }, [orderId, fetchKey]);

  const basket = basketState.basket && basketState.basket.order_id === orderId ? basketState.basket : null;
  const loading = basketState.key !== fetchKey;
  const error =
    basketState.errorCause !== null
      ? localizeBasketError(
          basketState.errorCause,
          lang,
          de ? "Leistungskorb nicht geladen" : "Корзина не загружена",
          currency,
        )
      : null;

  const activeOutlayDraft =
    basket && canEdit && outlayDraft && dismissedDraftKey !== outlayDraft.key ? outlayDraft : null;
  const activeDialog = dialog ?? (activeOutlayDraft ? "outlay" : null);

  const reload = useCallback(() => {
    clearApiCache(`/orders/${orderId}`);
    notifyOrderBudgetChanged(orderId);
    if (onChanged) onChanged();
    else setRevision((value) => value + 1);
  }, [onChanged, orderId]);

  const basketCurrency = basket?.currency || currency;
  const money = useCallback(
    (value: unknown) => formatMoneyAmount(value, basketCurrency),
    [basketCurrency],
  );
  const items = basket?.items ?? EMPTY_ITEMS;

  const handleCloseCreateDialog = useCallback(() => {
    if (activeOutlayDraft) {
      setDismissedDraftKey(activeOutlayDraft.key);
      onOutlayDraftUsed?.();
    }
    setDialog(null);
  }, [activeOutlayDraft, onOutlayDraftUsed]);

  const handleCloseEditDialog = useCallback(() => setEditing(null), []);
  const handleCloseRemoveDialog = useCallback(() => setRemoving(null), []);

  return (
    <section className="space-y-3" data-testid="order-basket-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">
          <SectionHeading icon={ShoppingBasket}>{tx("Корзина", "Leistungskorb")}</SectionHeading>
        </h3>
        <div className="flex flex-wrap items-center gap-2">
          {billingView ? (
            <div className="inline-flex items-center gap-2">
              <span className="hidden text-xs font-medium text-muted-foreground sm:inline">
                {tx("Вид:", "Ansicht:")}
              </span>
              <div
                role="tablist"
                aria-label={tx("Режим отображения корзины", "Ansicht des Leistungskorbs")}
                className="inline-flex h-8 items-center rounded-lg border border-border bg-muted/80 p-0.5"
              >
                {VIEW_TABS.map(({ key, ru, de: deLabel, Icon }) => {
                  const active = view === key;
                  return (
                    <button
                      key={key}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      className={cn(
                        "inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-md px-2.5 text-xs transition-[background-color,color,box-shadow] duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                        active
                          ? "bg-card font-semibold text-foreground shadow-xs ring-1 ring-border/70"
                          : "font-medium text-muted-foreground hover:text-foreground",
                      )}
                      onClick={() => startTransition(() => setView(key))}
                    >
                      <Icon aria-hidden="true" className="size-3.5 shrink-0" />
                      <span>{tx(ru, deLabel)}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          ) : null}
          {billingView && canEdit ? (
            <span aria-hidden="true" className="hidden h-5 w-px bg-border/80 sm:inline-block" />
          ) : null}
          {canEdit ? (
            <>
              <Button
                type="button"
                className="h-8 rounded-lg px-3"
                onClick={() => setDialog("service")}
                data-testid="basket-add-service"
              >
                <Plus className="size-4" />
                {tx("Добавить услугу", "Leistung hinzufügen")}
              </Button>
              <Button
                type="button"
                className="h-8 rounded-lg px-3"
                onClick={() => setDialog("outlay")}
                data-testid="basket-add-outlay"
              >
                <Plus className="size-4" />
                {tx("Возмещение расходов", "Kostenübernahme")}
              </Button>
            </>
          ) : null}
        </div>
      </div>

      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      {loading && !basket ? (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">
          <LoaderCircle className="size-4 animate-spin" />
          {tx("Загрузка…", "Wird geladen…")}
        </p>
      ) : null}

      {basket && billingView && view === "invoice" ? (
        <BasketInvoiceColumns
          basket={basket}
          orderId={orderId}
          patientId={patientId}
          canEdit={canEdit}
          canBill={canBill}
          lang={lang}
          tx={tx}
          de={de}
          money={money}
          onEdit={setEditing}
          onRemove={setRemoving}
          onChanged={reload}
        />
      ) : null}

      {basket && (!billingView || view === "table") ? (
        <BasketTable
          items={items}
          tx={tx}
          de={de}
          money={money}
          canEdit={canEdit}
          onEdit={setEditing}
          onRemove={setRemoving}
        />
      ) : null}

      {basket ? <BasketSumsFooter basket={basket} tx={tx} money={money} /> : null}
      {basket ? <BasketConciergeRows basket={basket} tx={tx} de={de} onBillReceipt={onBillConciergeReceipt} /> : null}

      {basket && activeDialog ? (
        <BasketItemDialog
          key={activeOutlayDraft ? `outlay-draft-${activeOutlayDraft.key}` : `create-${activeDialog}`}
          mode={activeDialog}
          item={null}
          draft={activeDialog === "outlay" ? activeOutlayDraft : null}
          canRecordPayment={canRecordPayment && activeDialog === "outlay"}
          basket={basket}
          orderId={orderId}
          patientId={patientId}
          currentUserId={currentUserId}
          tx={tx}
          de={de}
          onClose={handleCloseCreateDialog}
          onSaved={reload}
        />
      ) : null}
      {basket && editing ? (
        <BasketItemDialog
          key={`edit-${editing.id}`}
          mode={editing.is_cost_passthrough ? "outlay" : "service"}
          item={editing}
          basket={basket}
          orderId={orderId}
          patientId={patientId}
          currentUserId={currentUserId}
          tx={tx}
          de={de}
          onClose={handleCloseEditDialog}
          onSaved={reload}
        />
      ) : null}
      {removing ? (
        <RemoveBasketItemDialog
          key={`remove-${removing.id}`}
          item={removing}
          orderId={orderId}
          lang={lang}
          tx={tx}
          money={money}
          onClose={handleCloseRemoveDialog}
          onRemoved={reload}
        />
      ) : null}
    </section>
  );
}
