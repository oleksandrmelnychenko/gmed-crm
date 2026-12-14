import { useCallback, useEffect, useMemo, useState } from "react";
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
}: {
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
  const tx: Tx = (ru, german) => (de ? german : ru);
  const [basket, setBasket] = useState<OrderBasket | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const [dialog, setDialog] = useState<"service" | "outlay" | null>(null);
  const [draft, setDraft] = useState<BasketOutlayDraft | null>(null);
  const [editing, setEditing] = useState<BasketItem | null>(null);
  const [removing, setRemoving] = useState<BasketItem | null>(null);
  const [view, setView] = useState<"invoice" | "table">(billingView ? "invoice" : "table");

  useEffect(() => {
    let active = true;
    setLoading(true);
    fetchOrderBasket(orderId)
      .then((value) => {
        if (!active) return;
        setBasket(value);
        setError(null);
      })
      .catch((reason) => {
        if (active) {
          setError(
            localizeBasketError(
              reason,
              lang,
              lang === "de" ? "Leistungskorb nicht geladen" : "Корзина не загружена",
              currency,
            ),
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [orderId, revision, reloadNonce, lang, currency]);

  useEffect(() => {
    if (!outlayDraft || !basket || !canEdit) return;
    setDraft(outlayDraft);
    setDialog("outlay");
    onOutlayDraftUsed?.();
  }, [outlayDraft, basket, canEdit, onOutlayDraftUsed]);

  const reload = useCallback(() => {
    clearApiCache(`/orders/${orderId}`);
    notifyOrderBudgetChanged(orderId);
    if (onChanged) onChanged();
    else setRevision((value) => value + 1);
  }, [onChanged, orderId]);

  const money = (value: unknown) => formatMoneyAmount(value, basket?.currency || currency);
  const items = useMemo(() => basket?.items ?? [], [basket]);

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
                {(
                  [
                    { key: "invoice", label: tx("В счёт", "Abrechnen"), Icon: Columns2 },
                    { key: "table", label: tx("Таблица", "Tabelle"), Icon: Table2 },
                  ] as const
                ).map(({ key, label, Icon }) => {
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
                      onClick={() => setView(key)}
                    >
                      <Icon aria-hidden="true" className="size-3.5 shrink-0" />
                      <span>{label}</span>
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
      {basket ? <BasketConciergeRows basket={basket} tx={tx} de={de} /> : null}

      {basket && dialog ? (
        <BasketItemDialog
          mode={dialog}
          item={null}
          draft={dialog === "outlay" ? draft : null}
          canRecordPayment={canRecordPayment && dialog === "outlay"}
          basket={basket}
          orderId={orderId}
          patientId={patientId}
          currentUserId={currentUserId}
          tx={tx}
          de={de}
          onClose={() => {
            setDialog(null);
            setDraft(null);
          }}
          onSaved={reload}
        />
      ) : null}
      {basket && editing ? (
        <BasketItemDialog
          mode={editing.is_cost_passthrough ? "outlay" : "service"}
          item={editing}
          basket={basket}
          orderId={orderId}
          patientId={patientId}
          currentUserId={currentUserId}
          tx={tx}
          de={de}
          onClose={() => setEditing(null)}
          onSaved={reload}
        />
      ) : null}
      {removing ? (
        <RemoveBasketItemDialog
          item={removing}
          orderId={orderId}
          lang={lang}
          tx={tx}
          money={money}
          onClose={() => setRemoving(null)}
          onRemoved={reload}
        />
      ) : null}
    </section>
  );
}
