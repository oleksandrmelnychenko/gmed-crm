import { type ReactNode, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Ban,
  CheckCircle2,
  Columns2,
  Download,
  FileText,
  LoaderCircle,
  Pencil,
  Plus,
  ReceiptText,
  Search,
  ShoppingBasket,
  Table2,
  Trash2,
  X,
} from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { notifyOrderBudgetChanged } from "@/components/order-budget/order-budget";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { fieldAudienceInputClass, FieldLabelWithAudience } from "@/components/ui/field-audience-badge";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { Field } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputProblem, parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import { approveProviderInvoice, createCompanyProviderPayment, fetchCompanyFinancialAccounts } from "@/pages/company-finance/data";
import type { CompanyFinancialAccount } from "@/pages/company-finance/types";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { downloadDocumentFile } from "@/pages/documents/data/document-api";
import { openDetachedDocument } from "@/pages/documents/ui/floating-viewer/detached-document-store";
import { updateInvoiceStatus } from "@/pages/invoices/data/invoice-api";
import { conciergeServiceHref } from "@/pages/invoices/concierge-billing/model";
import { invoiceConfirmationField } from "@/pages/invoices/model/invoice-errors";
import type { InvoiceItem } from "@/pages/invoices/model/types";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";
import { OrderInvoiceReleaseDialog } from "./order-patient-invoice-modals";

import {
  addOrderBasketItem,
  createBasketInvoice,
  createOrderEstimate,
  fetchOrderBasket,
  fetchOrderQuotes,
  removeOrderBasketItem,
  splitOrderBasketItem,
  updateOrderBasketItem,
  uploadOutlayDocument,
} from "../data/order-basket-api";
import {
  amountInputText,
  basketCatalogServiceLabel,
  basketDateLabel,
  basketItemBillable,
  basketItemPartlyBilled,
  basketItemRemovable,
  basketOpenQuantity,
  basketQuantityProblem,
  basketQuantityProblemMessage,
  basketUnitRequiresWholeNumber,
  conciergeReceiptStateLabel,
  dayFarBeforeOrder,
  DAY_BEFORE_ORDER_WARNING_DAYS,
  formatBasketQuantityInput,
  invoiceableQuoteId,
  invoiceDraftLine,
  invoiceDraftLineProblem,
  invoiceDraftRest,
  invoiceDraftTotals,
  openBasketItems,
  outlayKindLabel,
  parseBasketAmount,
  parseBasketQuantity,
  receiptKindLabel,
  type BasketConciergeReceipt,
  type BasketItem,
  type InvoiceDraftLine,
  type OrderBasket,
  type OutlayKind,
} from "../model/order-basket";
import { localizeBasketError } from "../model/order-basket-errors";
import { serviceBillingUnitLabel } from "../model/order-service-presentation";

type Tx = (ru: string, de: string) => string;

const NUMBER = "font-mono tabular-nums";

/** Accepted original invoice / receipt formats for Kostenübernahme uploads. */
export const OUTLAY_RECEIPT_ACCEPT = "application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png";
/** The server's upload limit (`documents::MAX_FILE_SIZE`): a larger file is named before it is sent (QA T3-09). */
export const OUTLAY_RECEIPT_MAX_BYTES = 25 * 1024 * 1024;

type BasketProviderOption = {
  id: string;
  name: string;
  legal_name?: string | null;
  address_city?: string | null;
  address_street?: string | null;
  is_active?: boolean;
};

/** A supplier invoice GMED paid, handed over from «Счета клиник и партнёров». */
export type BasketOutlayDraft = {
  key: number;
  description: string;
  amount: string;
  /** Optional linked provider from «Провайдеры» (clinic, pharmacy, partner). */
  providerId?: string;
  providerName?: string;
  /** From the supplier invoice form: who issued the invoice, its number and date. */
  supplierName?: string;
  invoiceNumber?: string;
  invoiceDate?: string;
};

type PaymentMethod = "bank_transfer" | "cash" | "card" | "other";

function accountPaymentMethod(account: CompanyFinancialAccount | undefined): PaymentMethod {
  if (account?.account_type === "bank") return "bank_transfer";
  if (account?.account_type === "cash") return "cash";
  if (account?.account_type === "card") return "card";
  return "other";
}

/** The «Корзина» sub-tab of the order's commercial section. */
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
  /** PM, Billing and CEO on a non-cancelled order (completed orders still accept late outlays and delivered services). */
  canEdit: boolean;
  /** What a non-cancelled order delivered is still billed: defaults to `canEdit`. */
  canBill?: boolean;
  /** Billing and the CEO work in two columns: done → into the invoice. */
  billingView: boolean;
  reloadNonce?: number;
  onChanged?: () => void;
  outlayDraft?: BasketOutlayDraft | null;
  onOutlayDraftUsed?: () => void;
  /** CEO and Billing record GMED's payment of a Kostenübernahme in the company balance. */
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
              <Button type="button" className="h-8 rounded-lg px-3" onClick={() => setDialog("service")} data-testid="basket-add-service">
                <Plus className="size-4" />
                {tx("Добавить услугу", "Leistung hinzufügen")}
              </Button>
              <Button type="button" className="h-8 rounded-lg px-3" onClick={() => setDialog("outlay")} data-testid="basket-add-outlay">
                <Plus className="size-4" />
                {tx("Возмещение расходов", "Kostenübernahme")}
              </Button>
            </>
          ) : null}
        </div>
      </div>

      {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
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

function ItemChips({ item, tx, de }: { item: BasketItem; tx: Tx; de: boolean }) {
  return (
    <span className="mt-1 flex flex-wrap gap-1">
      {item.source === "concierge_service" ? (
        <StatusChip tone="info" className="text-[10px] leading-4">
          {tx("Консьерж", "Concierge")}
        </StatusChip>
      ) : null}
      {item.is_cost_passthrough ? (
        <StatusChip tone="info" className="text-[10px] leading-4">
          {outlayKindLabel(item.outlay_kind, de) || (de ? "Kostenübernahme" : "Возмещение расходов")}
        </StatusChip>
      ) : null}
      {!item.patient_billable ? (
        <StatusChip tone="neutral" className="text-[10px] leading-4" title={item.not_billable_reason ?? undefined}>
          {tx("Не выставляется пациенту", "Nicht an Patient")}
        </StatusChip>
      ) : null}
      {basketItemPartlyBilled(item) ? (
        <StatusChip tone="warning" className="text-[10px] leading-4">
          {tx("В счёте", "In Rechnung")}{" "}
          <span className={NUMBER}>
            {Number(item.billed_quantity ?? 0).toLocaleString("de-DE")} / {Number(item.quantity).toLocaleString("de-DE")}
          </span>
        </StatusChip>
      ) : item.on_invoice ? (
        <StatusChip tone="success" className="text-[10px] leading-4">{tx("В счёте", "In Rechnung")}</StatusChip>
      ) : null}
    </span>
  );
}

/** The receipt of an item: its kind opens the viewer, the arrow downloads it (QA T3-09). */
function DocumentLink({ item, tx }: { item: BasketItem; tx: Tx }) {
  if (!item.document_id) return <span className="text-muted-foreground">—</span>;
  const documentId = item.document_id;
  const title = item.document_name || tx("Счёт", "Rechnung");
  const downloadLabel = `${tx("Скачать", "Herunterladen")}: ${title}`;
  return (
    <span className="inline-flex items-center gap-1.5">
      <button
        type="button"
        className="inline-flex items-center gap-1 text-sky-700 hover:text-sky-800"
        onClick={() => openDetachedDocument({ documentId, title })}
        aria-label={title}
        title={title}
      >
        <FileText className="size-3.5" />
        {receiptKindLabel(item)}
      </button>
      <button
        type="button"
        className="inline-flex items-center text-muted-foreground hover:text-foreground"
        onClick={() => {
          void downloadDocumentFile(documentId, title).catch(() =>
            toast.error(tx("Файл не скачан", "Datei nicht heruntergeladen")),
          );
        }}
        aria-label={downloadLabel}
        title={downloadLabel}
      >
        <Download className="size-3.5" />
      </button>
    </span>
  );
}

function basketItemStatusLabel(item: BasketItem, tx: Tx): string {
  if (!item.patient_billable) return tx("Не выставляется", "Nicht an Patient");
  if (basketItemPartlyBilled(item)) return tx("Частично в счёте", "Teilweise in Rechnung");
  if (item.on_invoice) return tx("В счёте", "In Rechnung");
  return tx("К выставлению", "Offen");
}

export function BasketTable({
  items,
  tx,
  de,
  money,
  canEdit,
  onEdit,
  onRemove,
}: {
  items: BasketItem[];
  tx: Tx;
  de: boolean;
  money: (value: unknown) => string;
  canEdit: boolean;
  onEdit: (item: BasketItem) => void;
  onRemove: (item: BasketItem) => void;
}) {
  const [search, setSearch] = useState("");
  const visibleItems = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return items;
    return items.filter((item) =>
      [
        item.description,
        item.provider_name ?? "",
        item.performed_by_name ?? "",
        item.invoice_note ?? "",
        item.not_billable_reason ?? "",
        item.document_name ?? "",
        basketDateLabel(item),
        basketItemStatusLabel(item, tx),
      ]
        .join(" ")
        .toLowerCase()
        .includes(q),
    );
  }, [items, search, tx]);

  const columns: ColumnDef<BasketItem>[] = [
    {
      id: "date",
      label: tx("Дата", "Datum"),
      accessor: (item) => item.service_date ?? "",
      filterType: "date",
      width: 108,
      render: (item) => <span className={cn(NUMBER, "whitespace-nowrap")}>{basketDateLabel(item)}</span>,
    },
    {
      id: "service",
      label: tx("Услуга", "Leistung"),
      accessor: (item) => item.description,
      required: true,
      pinned: "left",
      minWidth: 240,
      width: 300,
      render: (item) => (
        <div className="min-w-0 space-y-0.5">
          <div title={item.description} className="line-clamp-2 font-medium leading-snug text-foreground">
            {item.description}
          </div>
          {/* The linked provider, current also after a switch (QA T3-05). */}
          {item.provider_id && item.provider_name ? (
            <StaffLink
              to={`/providers/${item.provider_id}`}
              title={item.provider_name}
              className="block truncate text-[11px] leading-4 text-sky-700 hover:underline dark:text-sky-400"
            >
              {item.provider_name}
            </StaffLink>
          ) : null}
          {item.source === "concierge_service" || item.is_cost_passthrough ? (
            <div className="flex flex-wrap gap-1">
              {item.source === "concierge_service" ? (
                <StatusChip tone="info" className="py-0 text-[10px] leading-4">
                  {tx("Консьерж", "Concierge")}
                </StatusChip>
              ) : null}
              {item.is_cost_passthrough ? (
                <StatusChip tone="info" className="py-0 text-[10px] leading-4">
                  {outlayKindLabel(item.outlay_kind, de) || (de ? "Kostenübernahme" : "Возмещение расходов")}
                </StatusChip>
              ) : null}
            </div>
          ) : null}
        </div>
      ),
    },
    {
      id: "status",
      label: tx("Статус", "Status"),
      accessor: (item) => basketItemStatusLabel(item, tx),
      filterType: "enum",
      width: 155,
      render: (item) => {
        if (!item.patient_billable) {
          // The reason is read in the row, not only on hover (QA T3-14).
          return (
            <div className="min-w-0 space-y-0.5">
              <StatusChip tone="neutral" className="py-0 text-[11px] leading-5">
                {tx("Не выставляется", "Nicht an Patient")}
              </StatusChip>
              {item.not_billable_reason ? (
                <div className="line-clamp-2 text-[11px] leading-4 text-muted-foreground" title={item.not_billable_reason}>
                  {item.not_billable_reason}
                </div>
              ) : null}
            </div>
          );
        }
        if (basketItemPartlyBilled(item)) {
          return (
            <StatusChip tone="warning" className="py-0 text-[11px] leading-5">
              {tx("В счёте", "In Rechnung")}{" "}
              <span className={NUMBER}>
                {Number(item.billed_quantity ?? 0).toLocaleString("de-DE")}/{Number(item.quantity).toLocaleString("de-DE")}
              </span>
            </StatusChip>
          );
        }
        if (item.on_invoice) {
          return (
            <StatusChip tone="success" className="py-0 text-[11px] leading-5">
              {tx("В счёте", "In Rechnung")}
            </StatusChip>
          );
        }
        return (
          <StatusChip tone="warning" className="py-0 text-[11px] leading-5">
            {tx("К выставлению", "Offen")}
          </StatusChip>
        );
      },
    },
    {
      id: "performer",
      label: tx("Исполнитель", "Ausgeführt von"),
      accessor: (item) => item.performed_by_name ?? "",
      width: 165,
      render: (item) => <span className="truncate">{item.performed_by_name || "—"}</span>,
    },
    {
      id: "quantity",
      label: tx("Кол-во", "Menge"),
      accessor: (item) => Number(item.quantity),
      filterType: "number",
      align: "right",
      width: 78,
      render: (item) => <span className={NUMBER}>{Number(item.quantity).toLocaleString("de-DE")}</span>,
    },
    {
      id: "unit_price",
      label: tx("Цена", "Einzelpreis"),
      accessor: (item) => Number(item.unit_price),
      filterType: "number",
      align: "right",
      width: 105,
      render: (item) => (
        <div className="text-right">
          <span className={NUMBER}>{money(item.unit_price)}</span>
          {Number(item.discount_percent) > 0 ? (
            <div className={cn(NUMBER, "text-[10.5px] text-muted-foreground")}>
              −{Number(item.discount_percent).toLocaleString("de-DE")} %
            </div>
          ) : null}
        </div>
      ),
    },
    {
      id: "discount",
      label: tx("Скидка", "Rabatt"),
      accessor: (item) => Number(item.discount_percent),
      filterType: "number",
      align: "right",
      width: 84,
      render: (item) => (
        <span className={NUMBER}>{Number(item.discount_percent) > 0 ? `${Number(item.discount_percent).toLocaleString("de-DE")} %` : "—"}</span>
      ),
    },
    {
      id: "gross",
      label: tx("Брутто", "Brutto"),
      accessor: (item) => Number(item.gross),
      filterType: "number",
      align: "right",
      width: 112,
      render: (item) => <span className={cn(NUMBER, "font-semibold")}>{money(item.gross)}</span>,
    },
    {
      id: "note",
      label: tx("Примечание", "Hinweis"),
      accessor: (item) => item.invoice_note ?? "",
      minWidth: 160,
      width: 180,
      render: (item) => <span className="line-clamp-2 text-xs">{item.invoice_note || "—"}</span>,
    },
    {
      id: "document",
      label: tx("Документ", "Beleg"),
      accessor: (item) => item.document_name ?? "",
      width: 96,
      render: (item) => <DocumentLink item={item} tx={tx} />,
    },
  ];
  return (
    <DataTableSurface
      rows={visibleItems}
      columns={columns}
      rowId={(item) => item.id}
      defaultDensity="compact"
      defaultHiddenColumns={["discount", "note"]}
      storageKey="orders:basket-v2"
      rowsGrowWithContent
      mobilePrimaryColumnId="service"
      mobileDetailColumnIds={["date", "status", "performer", "quantity", "unit_price", "gross", "note", "document"]}
      rowBackground={(item) => (item.patient_billable ? null : "bg-muted/35 text-muted-foreground")}
      toolbarStart={
        <div className="relative w-full min-w-0 flex-1 sm:min-w-44 sm:max-w-xs">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            aria-label={tx("Поиск в корзине", "Im Leistungskorb suchen")}
            placeholder={tx("Поиск по услуге, исполнителю…", "Leistung, Mitarbeiter…")}
            className="h-9 pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs"
          />
        </div>
      }
      rowActionsAlwaysVisible
      rowActionsWidth={76}
      rowActionsLabel={<span className="sr-only">{tx("Действия", "Aktionen")}</span>}
      rowActions={(item) =>
        canEdit && item.editable ? (
          <div className="flex items-center gap-0.5">
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              aria-label={tx("Изменить", "Bearbeiten")}
              title={tx("Изменить", "Bearbeiten")}
              onClick={() => onEdit(item)}
            >
              <Pencil className="size-3.5" />
            </Button>
            {basketItemRemovable(item, canEdit) ? (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="text-destructive hover:bg-destructive/10 hover:text-destructive"
                aria-label={tx("Удалить", "Entfernen")}
                title={tx("Удалить", "Entfernen")}
                data-testid={`basket-table-remove-item-${item.id}`}
                onClick={() => onRemove(item)}
              >
                <Trash2 className="size-3.5" />
              </Button>
            ) : null}
          </div>
        ) : null
      }
      emptyState={<p className="px-4 py-6 text-center text-xs text-muted-foreground">{tx("Корзина пуста", "Der Leistungskorb ist leer")}</p>}
    />
  );
}

function SumRow({ label, net, vat, gross, money, muted }: {
  label: string; net?: unknown; vat?: unknown; gross: unknown; money: (value: unknown) => string; muted?: boolean;
}) {
  return (
    <div className={cn("grid grid-cols-[minmax(0,1fr)_auto_auto_auto] items-baseline gap-x-2.5 py-1 sm:gap-x-6", muted && "text-muted-foreground")}>
      <dt className="min-w-0 break-words text-xs font-medium">{label}</dt>
      <dd className={cn(NUMBER, "text-[11px] sm:text-xs")}>{net === undefined ? "" : money(net)}</dd>
      <dd className={cn(NUMBER, "text-[11px] sm:text-xs")}>{vat === undefined ? "" : money(vat)}</dd>
      <dd className={cn(NUMBER, "text-xs font-semibold sm:text-sm")}>{money(gross)}</dd>
    </div>
  );
}

function BasketSumsFooter({ basket, tx, money }: { basket: OrderBasket; tx: Tx; money: (value: unknown) => string }) {
  const sums = basket.sums;
  return (
    <div className="ml-auto w-full max-w-xl overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] rounded-xl border border-border/70 bg-card px-3 py-2 sm:px-4">
      <dl className="min-w-[18rem]" data-testid="basket-sums">
        <div className="grid grid-cols-[minmax(0,1fr)_auto_auto_auto] gap-x-2.5 text-[11px] font-medium text-muted-foreground sm:gap-x-6">
          <span />
          <span>{tx("Нетто", "Netto")}</span>
          <span>{tx("НДС", "USt.")}</span>
          <span>{tx("Брутто", "Brutto")}</span>
        </div>
        <SumRow label={tx("Услуги", "Leistungen")} net={sums.services.net} vat={sums.services.vat} gross={sums.services.gross} money={money} />
        <SumRow label={tx("Возмещение расходов (0 %)", "Kostenübernahme (0 %)")} net={sums.kostenuebernahme.net} vat={sums.kostenuebernahme.vat} gross={sums.kostenuebernahme.gross} money={money} />
        <SumRow label={`· ${tx("Счёт пациента, оплачен нами", "Rechnung des Patienten, von uns bezahlt")}`} gross={sums.kostenuebernahme_patient_invoice.gross} money={money} muted />
        <SumRow label={`· ${tx("Субподрядчик", "Subunternehmer")}`} gross={sums.kostenuebernahme_subcontractor.gross} money={money} muted />
        <div className="border-t border-border/70">
          <SumRow label={tx("Итого", "Gesamt")} gross={sums.total_gross} money={money} />
        </div>
        <SumRow label={tx("Внутренние", "Intern")} net={sums.internal.net} vat={sums.internal.vat} gross={sums.internal.gross} money={money} muted />
      </dl>
    </div>
  );
}

const RECEIPT_STATE_TONE: Record<BasketConciergeReceipt["state"], StatusChipTone> = {
  awaiting_rebilling: "warning",
  on_patient_invoice: "success",
  billed_as_service: "success",
  paid_by_patient: "neutral",
  not_rebilled: "neutral",
};

/**
 * The order's Concierge receipts and its ready concierge services without a
 * sale price: shown read-only, outside the sums and the billing queue
 * (QA 2026-12-08, T7-19 / T7-21).
 */
export function BasketConciergeRows({ basket, tx, de }: { basket: OrderBasket; tx: Tx; de: boolean }) {
  const receipts = basket.concierge_receipts ?? [];
  const waiting = basket.concierge_awaiting_price ?? [];
  if (receipts.length === 0 && waiting.length === 0) return null;
  return (
    <div className="space-y-1 rounded-xl border border-border/70 bg-card p-3" data-testid="basket-concierge-rows">
      <h4 className="flex items-center gap-1.5 text-xs font-semibold">
        <ReceiptText className="size-3.5" />
        {tx("Консьерж", "Concierge")} <span className={cn(NUMBER, "text-muted-foreground")}>{receipts.length + waiting.length}</span>
      </h4>
      <ul className="divide-y divide-border/60">
        {waiting.map((service) => (
          <li key={service.id} data-testid={`basket-concierge-awaiting-${service.id}`} className="flex flex-wrap items-center gap-x-2 gap-y-1 py-1.5 text-xs">
            <span className={cn(NUMBER, "text-muted-foreground")}>{basketDateLabel({ service_date: service.service_date, service_date_to: null })}</span>
            <StaffLink to={conciergeServiceHref(service.id)} className="min-w-0 flex-1 break-words font-medium text-sky-700 hover:underline dark:text-sky-400">
              {service.description}
            </StaffLink>
            {service.performed_by_name ? <span className="text-muted-foreground">{service.performed_by_name}</span> : null}
            <StatusChip tone="warning" className="text-[10px] leading-4">{tx("Ожидает цену от менеджера", "Preis durch PM erforderlich")}</StatusChip>
          </li>
        ))}
        {receipts.map((receipt) => (
          <li key={receipt.id} data-testid={`basket-concierge-receipt-${receipt.id}`} className="flex flex-wrap items-center gap-x-2 gap-y-1 py-1.5 text-xs">
            <span className={cn(NUMBER, "text-muted-foreground")}>{basketDateLabel({ service_date: receipt.date, service_date_to: null })}</span>
            <span className="min-w-0 flex-1 break-words">
              <span className="font-medium">{receipt.description || receipt.external_invoice_number}</span>
              {receipt.vendor_name ? <span className="text-muted-foreground"> · {receipt.vendor_name}</span> : null}
            </span>
            <span className={cn(NUMBER, "shrink-0 font-semibold")}>{formatMoneyAmount(receipt.amount_gross, receipt.currency)}</span>
            <StatusChip tone={RECEIPT_STATE_TONE[receipt.state] ?? "neutral"} className="text-[10px] leading-4">
              {conciergeReceiptStateLabel(receipt, de)}
            </StatusChip>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Billing's two columns: «Выполнено» (open) → «В счёт», then draft or immediate release. */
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
  const [requestId, setRequestId] = useState(() => crypto.randomUUID());
  // The order has no estimate an invoice is made from: Billing creates it here.
  const [estimateMissing, setEstimateMissing] = useState(false);
  const [pendingRelease, setPendingRelease] = useState<InvoiceItem | null>(null);
  // Issuing asks first, as in «Счета пациенту» (QA T3-04).
  const [confirmIssue, setConfirmIssue] = useState<{ withEstimate: boolean } | null>(null);
  const byId = useMemo(() => new Map(basket.items.map((item) => [item.id, item])), [basket.items]);

  // Items that left the basket (invoiced elsewhere, removed) leave the column.
  useEffect(() => {
    setLines((current) => current.filter((line) => {
      const item = byId.get(line.id);
      return item && basketItemBillable(item);
    }));
  }, [byId]);

  const moved = useMemo(() => new Set(lines.map((line) => line.id)), [lines]);
  const open = openBasketItems(basket.items, moved);
  const processed = basket.items.filter((item) => !item.patient_billable && !item.on_invoice);
  const totals = invoiceDraftTotals(lines, byId);

  async function markProcessed(item: BasketItem) {
    setError(null);
    try {
      await updateOrderBasketItem(orderId, item.id, { patient_billable: false });
      onChanged();
    } catch (reason) {
      setError(localizeBasketError(reason, lang, tx("Не сохранено", "Nicht gespeichert"), basket.currency));
    }
  }

  async function reopen(item: BasketItem) {
    setError(null);
    try {
      await updateOrderBasketItem(orderId, item.id, { patient_billable: true });
      onChanged();
    } catch (reason) {
      setError(localizeBasketError(reason, lang, tx("Не сохранено", "Nicht gespeichert"), basket.currency));
    }
  }

  const hasProblem = lines.some((line) => {
    const item = byId.get(line.id);
    return !item || invoiceDraftLineProblem(line, item) !== null;
  });

  function updateLine(id: string, patch: Partial<InvoiceDraftLine>) {
    setLines((current) => current.map((line) => (line.id === id ? { ...line, ...patch } : line)));
  }

  async function createInvoice(withEstimate = false, issueImmediately = false) {
    if (!patientId || lines.length === 0 || busy || hasProblem) return;
    setBusy(true);
    setError(null);
    let changed = false;
    try {
      // The quote first: nothing is stored when there is none to bill.
      let quoteId = invoiceableQuoteId(await fetchOrderQuotes(orderId));
      if (!quoteId && !withEstimate) {
        setEstimateMissing(true);
        setError(tx("У заказа нет сметы для счёта", "Der Auftrag hat keinen abrechenbaren Kostenvoranschlag"));
        return;
      }
      if (quoteId) setEstimateMissing(false);
      for (const line of lines) {
        const item = byId.get(line.id);
        // An estimate line billed in part keeps its terms: only its rest is billed.
        if (!item || item.is_cost_passthrough || item.source === "concierge_service" || item.on_invoice) continue;
        // A changed discount is the item's: it is stored before billing. An
        // estimate line keeps its terms; a higher discount goes on the invoice line.
        const discount = parseBasketAmount(line.discount) ?? 0;
        if (!item.quoted && discount !== Number(item.discount_percent)) {
          await updateOrderBasketItem(orderId, item.id, { discount_percent: String(discount) });
          changed = true;
        }
        // Less than delivered: the item keeps the billed part, the rest
        // becomes an item of its own (open or not billed).
        if (invoiceDraftRest(line, item) > 0) {
          await splitOrderBasketItem(orderId, item.id, String(parseBasketQuantity(line.quantity)), line.remainder);
          changed = true;
        }
      }
      // A missing estimate is made once discounts and parts are stored: it
      // lists the items as they are billed.
      if (!quoteId) {
        quoteId = (await createOrderEstimate(orderId)).id;
        changed = true;
      }
      const invoice = await createBasketInvoice({
        requestId,
        patientId,
        orderId,
        quoteId,
        currency: basket.currency,
        invoiceType,
        lines,
      });
      setLines([]);
      setRequestId(crypto.randomUUID());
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
              tx("Черновик создан, но выставить счёт сразу не удалось — проверьте в «Счета пациенту».", "Entwurf erstellt, sofortiges Ausstellen fehlgeschlagen — bitte unter «Patientenrechnungen» prüfen."),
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
      // Discounts and splits already stored show at once.
      if (changed) onChanged();
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="grid grid-cols-1 gap-3 lg:grid-cols-2" data-testid="basket-invoice-columns">
      <div className="space-y-2 rounded-xl border border-border/70 bg-card p-3">
        <h4 className="text-xs font-semibold">{tx("Выполнено", "Erbracht")} <span className={cn(NUMBER, "text-muted-foreground")}>{open.length}</span></h4>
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
                <span className={cn(NUMBER, "shrink-0 text-sm font-semibold")}>{money(item.on_invoice ? item.open_gross : item.gross)}</span>
              </div>
              {canBill || (canEdit && item.editable) ? (
                <div className="flex flex-wrap items-center gap-1.5 sm:flex-col sm:items-end sm:gap-1">
                  {canBill ? (
                    <Button type="button" size="sm" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" onClick={() => setLines((current) => [...current, invoiceDraftLine(item)])}>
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
                      onClick={() => void markProcessed(item)}
                    >
                      <Ban className="size-3.5 shrink-0" />
                      {tx("Учтено, не выставлять", "Erfasst, nicht berechnen")}
                    </Button>
                  ) : null}
                  {(item.editable && canEdit) || basketItemRemovable(item, canEdit) ? (
                    <div className="flex flex-wrap items-center justify-end gap-1">
                      {item.editable && canEdit ? (
                        <Button type="button" size="sm" variant="ghost" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" onClick={() => onEdit(item)}>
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
            <h5 className="text-[11px] font-semibold text-muted-foreground">{tx("Учтено, не выставляется", "Erfasst, nicht berechnet")}</h5>
            {processed.map((item) => (
              <div key={item.id} className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground opacity-80">
                <span className="min-w-0 flex-1 break-words sm:truncate">{basketDateLabel(item)} · {item.description}{item.not_billable_reason ? ` · ${item.not_billable_reason}` : ""}</span>
                <span className={cn(NUMBER, "shrink-0")}>{money(item.gross)}</span>
                {canBill ? (
                  <Button type="button" size="xs" variant="ghost" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" onClick={() => void reopen(item)}>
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

      <div className="space-y-2 rounded-xl border border-primary/40 bg-card p-3">
        <h4 className="flex items-center gap-1.5 text-xs font-semibold">
          <ReceiptText className="size-3.5" />
          {tx("В счёт", "In die Rechnung")} <span className={cn(NUMBER, "text-muted-foreground")}>{lines.length}</span>
        </h4>
        {lines.length === 0 ? <p className="text-xs text-muted-foreground">—</p> : null}
        <ul className="space-y-1.5">
          {lines.map((line) => {
            const item = byId.get(line.id);
            if (!item) return null;
            const problem = invoiceDraftLineProblem(line, item);
            const rest = invoiceDraftRest(line, item);
            const wholeOnly =
              !item.is_cost_passthrough
              && item.source !== "concierge_service"
              && basketUnitRequiresWholeNumber(item.unit_label);
            return (
              <li key={line.id} className="space-y-1.5 rounded-lg border border-border/60 p-2">
                <div className="flex items-start gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-medium">{item.description}</div>
                    <div className={cn(NUMBER, "text-xs text-muted-foreground")}>{basketDateLabel(item)} · {money(item.unit_price)}</div>
                  </div>
                  <Button type="button" size="icon-sm" variant="ghost" aria-label={tx("Вернуть в выполненные", "Zurück zu erbracht")}
                    onClick={() => setLines((current) => current.filter((entry) => entry.id !== line.id))}>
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
                    onChange={(event) => updateLine(line.id, { quantity: event.target.value })}
                  />
                  <Input aria-label={tx("Скидка, %", "Rabatt, %")} className={NUMBER} inputMode="decimal" value={line.discount}
                    disabled={item.is_cost_passthrough || item.on_invoice || item.source === "concierge_service"} onChange={(event) => updateLine(line.id, { discount: event.target.value })} />
                  <Input aria-label={tx("Примечание", "Hinweis")} className="col-span-2 sm:col-span-1" maxLength={300} value={line.note}
                    disabled={item.source === "concierge_service"}
                    placeholder={tx("Примечание", "Hinweis")} onChange={(event) => updateLine(line.id, { note: event.target.value })} />
                </div>
                {problem === "whole_number_required" ? (
                  <p role="alert" data-testid={`basket-line-quantity-error-${line.id}`} className="text-xs text-destructive">
                    {basketQuantityProblemMessage("whole_number_required", de, item.unit_label)}
                  </p>
                ) : problem === "above_delivered" ? (
                  <p role="alert" className="text-xs text-destructive">
                    {tx(`Больше выполненного (${basketOpenQuantity(item).toLocaleString("ru-RU")})`, `Mehr als erbracht (${basketOpenQuantity(item).toLocaleString("de-DE")})`)}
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
                      {(["open", "not_billable"] as const).map((choice) => (
                        <button
                          key={choice}
                          type="button"
                          role="radio"
                          aria-checked={line.remainder === choice}
                          className={cn(
                            "min-h-8 rounded px-2 py-1 font-medium pointer-coarse:min-h-10 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0.5",
                            line.remainder === choice ? "bg-primary text-primary-foreground" : "text-muted-foreground hover:bg-muted/60",
                          )}
                          onClick={() => updateLine(line.id, { remainder: choice })}
                        >
                          {choice === "open" ? tx("Не обработано", "Offen lassen") : tx("Учтено, не выставлять", "Erfasst, nicht berechnen")}
                        </button>
                      ))}
                    </div>
                  </div>
                ) : null}
              </li>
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
              disabled={busy || lines.length === 0 || !patientId || hasProblem}
              onClick={() => void createInvoice(false, false)}
              data-testid="basket-create-invoice"
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : <ReceiptText className="size-4" />}
              {tx("Черновик", "Als Entwurf")}
            </Button>
            <Button
              type="button"
              className="bg-emerald-600 text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500"
              disabled={busy || lines.length === 0 || !patientId || hasProblem}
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
            <Button type="button" variant="outline" disabled={busy || lines.length === 0 || !patientId || hasProblem}
              onClick={() => void createInvoice(true, false)} data-testid="basket-create-estimate-and-invoice">
              <ReceiptText className="size-4" />
              {tx("Создать смету и черновик", "KV & Entwurf erstellen")}
            </Button>
            <Button
              type="button"
              className="bg-emerald-600 text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500"
              disabled={busy || lines.length === 0 || !patientId || hasProblem}
              onClick={() => setConfirmIssue({ withEstimate: true })}
              data-testid="basket-create-estimate-and-issue"
            >
              <CheckCircle2 className="size-4" />
              {tx("Создать смету и выставить", "KV erstellen & ausstellen")}
            </Button>
          </div>
        ) : null}
      </div>
      <OrderInvoiceReleaseDialog
        invoice={pendingRelease}
        currency={basket.currency}
        lang={lang}
        onClose={() => setPendingRelease(null)}
        onReleased={() => onChanged()}
      />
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

/** The confirmation «Счета пациенту» asks before an invoice is issued. */
export function IssueBasketInvoiceDialog({ gross, tx, money, onClose, onConfirm }: {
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

export function RemoveBasketItemDialog({ item, orderId, lang, tx, money, onClose, onRemoved }: {
  item: BasketItem;
  orderId: string;
  lang?: Lang;
  tx: Tx;
  money?: (value: unknown) => string;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const resolvedLang: Lang = lang ?? (tx("ru", "de") === "de" ? "de" : "ru");
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fieldId = useId();
  const trimmedReason = reason.trim();
  const valid = trimmedReason.length >= 3;
  async function submit() {
    if (!valid || busy) return;
    setBusy(true);
    setError(null);
    try {
      await removeOrderBasketItem(orderId, item.id, trimmedReason);
      toast.success(tx("Позиция удалена из корзины", "Position aus dem Leistungskorb entfernt"));
      onRemoved();
      onClose();
    } catch (reason_) {
      setError(localizeBasketError(reason_, resolvedLang, tx("Не удалено", "Nicht entfernt")));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-md" data-testid="remove-basket-item-dialog">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={Trash2}>{tx("Удалить из корзины", "Aus dem Leistungskorb entfernen")}</SectionHeading></DialogTitle>
        </DialogHeader>
        <div className="space-y-1 rounded-lg border border-border/70 bg-muted/25 px-3 py-2">
          <p className="break-words text-sm font-medium text-foreground">{item.description}</p>
          <p className={cn(NUMBER, "text-xs text-muted-foreground")}>
            {basketDateLabel(item)}
            {" · "}
            {Number(item.quantity).toLocaleString("de-DE")}
            {money ? ` × ${money(item.unit_price)} · ${money(item.gross)}` : ""}
          </p>
        </div>
        <Field htmlFor={fieldId} label={tx("Причина", "Grund")} required>
          <Input
            id={fieldId}
            value={reason}
            maxLength={1000}
            disabled={busy}
            placeholder={tx("Например: добавлено по ошибке или дубликат", "z. B. versehentlich erfasst oder Duplikat")}
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>
        {trimmedReason.length > 0 && trimmedReason.length < 3 ? (
          <p className="text-xs text-muted-foreground">
            {tx("Укажите не менее 3 символов.", "Bitte mindestens 3 Zeichen angeben.")}
          </p>
        ) : null}
        {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
          <Button
            type="button"
            variant="destructive"
            disabled={!valid || busy}
            data-testid="remove-basket-item-confirm"
            onClick={() => void submit()}
          >
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Trash2 className="size-4" />}
            {tx("Удалить", "Entfernen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** What is missing or wrong in one field of the item dialog. */
function FieldProblem({ show, testId, children }: { show: boolean; testId: string; children: ReactNode }) {
  if (!show) return null;
  return (
    <p role="alert" className="text-xs text-destructive" data-testid={testId}>
      {children}
    </p>
  );
}

/** Pure field-problem evaluation for `BasketItemDialog` (QA T3-09, T3-12, T2-36). */
export function basketItemFormProblems(input: {
  outlay: boolean;
  editing: boolean;
  factsEditable: boolean;
  serviceId: string;
  quantityProblem: ReturnType<typeof basketQuantityProblem>;
  description: string;
  amountValue: number | null;
  outlayKind: OutlayKind | "";
  reasonRequired: boolean;
  billable: boolean;
  reason: string;
  fileTooLarge: boolean;
}) {
  return {
    service: !input.outlay && !input.editing && !input.serviceId,
    quantity: !input.outlay && input.factsEditable && input.quantityProblem !== null,
    description: input.outlay && !input.description.trim(),
    amount: input.outlay && (input.amountValue === null || input.amountValue <= 0),
    kind: input.outlay && !input.outlayKind,
    reason: input.reasonRequired && !input.billable && !input.reason.trim(),
    receiptTooLarge: input.outlay && input.factsEditable && input.fileTooLarge,
  };
}

/** Add or edit a basket item: a catalogue service or a Kostenübernahme. */
export function BasketItemDialog({
  mode,
  item,
  draft = null,
  canRecordPayment = false,
  basket,
  orderId,
  patientId,
  currentUserId,
  tx,
  de,
  onClose,
  onSaved,
}: {
  mode: "service" | "outlay";
  item: BasketItem | null;
  draft?: BasketOutlayDraft | null;
  canRecordPayment?: boolean;
  basket: OrderBasket;
  orderId: string;
  patientId: string | null;
  currentUserId: string | null;
  tx: Tx;
  de: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const ids = {
    catalog: useId(), quantity: useId(), price: useId(), from: useId(), to: useId(), note: useId(),
    performer: useId(), provider: useId(), description: useId(), amount: useId(), file: useId(),
    discount: useId(), reason: useId(), account: useId(), method: useId(),
  };
  const lang: Lang = de ? "de" : "ru";
  const today = appDateKey(new Date());
  const editing = item !== null;
  const outlay = mode === "outlay";
  // Day, quantity and amount change only on items added through the basket.
  const factsEditable = !editing || item.basket_item;
  const [catalog, setCatalog] = useState<AgencyServiceItem[]>([]);
  const [serviceId, setServiceId] = useState(item?.agency_service_id ?? "");
  const [quantity, setQuantity] = useState(
    item ? formatBasketQuantityInput(item.quantity, item.unit_label) : "1",
  );
  const [unitPrice, setUnitPrice] = useState(item && !outlay ? amountInputText(item.unit_price) : "");
  const [discount, setDiscount] = useState(item && Number(item.discount_percent) > 0 ? item.discount_percent.replace(".", ",") : "");
  const [from, setFrom] = useState(item?.service_date ?? (outlay ? "" : today));
  const [to, setTo] = useState(item?.service_date_to ?? "");
  const [note, setNote] = useState(item?.invoice_note ?? "");
  // A new item defaults to the author; an item without a performer keeps none.
  const [performer, setPerformer] = useState(item ? item.performed_by ?? "" : currentUserId ?? "");
  const [billable, setBillable] = useState(item?.patient_billable ?? true);
  const [reason, setReason] = useState(item?.not_billable_reason ?? "");
  const [description, setDescription] = useState(item ? item.description.replace(/^Kostenübernahme:\s*/, "") : draft?.description ?? "");
  const [selectedProvider, setSelectedProvider] = useState<BasketProviderOption | null>(() => {
    if (item?.provider_id) {
      return { id: item.provider_id, name: item.provider_name || item.provider_id };
    }
    if (!editing && draft?.providerId) {
      return { id: draft.providerId, name: draft.providerName || draft.supplierName || draft.providerId };
    }
    return null;
  });
  const [providerSearch, setProviderSearch] = useState("");
  const [providerLookup, setProviderLookup] = useState<{ query: string; items: BasketProviderOption[]; error: boolean } | null>(null);
  const [amount, setAmount] = useState(item && outlay ? amountInputText(item.unit_price) : draft?.amount ?? "");
  const [outlayKind, setOutlayKind] = useState<OutlayKind | "">(item?.outlay_kind ?? "");
  const [file, setFile] = useState<File | null>(null);
  const [fileTooLarge, setFileTooLarge] = useState(false);
  // Remounts the picker when the chosen file is removed, so the same file can be chosen again.
  const [filePickerKey, setFilePickerKey] = useState(0);
  // The original receipt file is filed once: a retry after a refused item reuses the upload.
  const uploadedFile = useRef<{ file: File; id: string } | null>(null);
  const [dateRefused, setDateRefused] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ message: string; snapshot: string } | null>(null);
  // What is missing shows once saving was tried, not before input (QA T3-12).
  const [showErrors, setShowErrors] = useState(false);
  const [requestId] = useState(() => crypto.randomUUID());
  const [paymentRequestId] = useState(() => crypto.randomUUID());
  const [accounts, setAccounts] = useState<CompanyFinancialAccount[]>([]);
  const [accountId, setAccountId] = useState("");
  const [method, setMethod] = useState<PaymentMethod>("bank_transfer");
  // A refusal of the server stands only until a field changes (QA T3-12).
  const formSnapshot = [
    serviceId, quantity, unitPrice, discount, from, to, note, performer, String(billable), reason, description,
    selectedProvider?.id ?? "", amount, outlayKind, file ? `${file.name}:${file.size}:${file.lastModified}` : "",
    String(fileTooLarge), accountId, method,
  ].join("\u0001");
  const error = failure?.snapshot === formSnapshot ? failure.message : null;
  const recordsPayment = outlay && !editing && canRecordPayment;
  const currency = basket.currency || "EUR";
  const providerQuery = providerSearch.trim();
  const providerResults = providerLookup?.query === providerQuery ? providerLookup.items : [];
  const providerOptions = selectedProvider && !providerResults.some((candidate) => candidate.id === selectedProvider.id)
    ? [selectedProvider, ...providerResults]
    : providerResults;

  useEffect(() => {
    if (!outlay || !factsEditable) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      const params = new URLSearchParams({ active_only: "true" });
      if (providerQuery) params.set("search", providerQuery);
      void apiFetch<BasketProviderOption[]>(`/providers?${params}`, { signal: controller.signal })
        .then((items) => {
          if (!controller.signal.aborted) {
            setProviderLookup({
              query: providerQuery,
              items: items.filter((candidate) => candidate.is_active !== false),
              error: false,
            });
          }
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setProviderLookup({ query: providerQuery, items: [], error: true });
          }
        });
    }, 180);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [outlay, factsEditable, providerQuery]);

  useEffect(() => {
    if (!recordsPayment) return;
    let active = true;
    fetchCompanyFinancialAccounts(currency)
      .then((payload) => {
        if (!active) return;
        const usable = payload.items.filter((account) => account.is_active && account.currency === currency);
        setAccounts(usable);
        if (usable.length === 1) {
          setAccountId(usable[0].id);
          setMethod(accountPaymentMethod(usable[0]));
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [recordsPayment, currency]);

  useEffect(() => {
    if (outlay || editing) return;
    let active = true;
    fetchAgencyServices("/agency-services?active_only=true")
      .then((services) => {
        if (active) setCatalog(services.filter((service) => service.is_active));
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [outlay, editing]);

  const chosenService = catalog.find((service) => service.id === serviceId);
  const unitLabel = outlay ? null : editing ? item.unit_label : chosenService?.unit_label ?? null;
  const wholeNumberOnly = !outlay && basketUnitRequiresWholeNumber(unitLabel);
  const quantityValue = parseBasketQuantity(quantity);
  const quantityProblem = !outlay && factsEditable ? basketQuantityProblem(quantity, unitLabel) : null;
  const amountValue = parseMoneyInput(amount);
  const periodValid = !to || (Boolean(from) && to >= from);
  // The price field names a negative or unreadable amount under itself: the
  // item is not sent while it does (QA T3-01).
  const unitPriceValid = !factsEditable || moneyInputProblem(unitPrice, { allowZero: true }) === null;
  // GMED's payment needs its day: an empty optional payment day stays empty
  // and is never recorded as today (QA T3-10).
  const paymentDayMissing = recordsPayment && Boolean(accountId) && !from;
  // Why the patient is not billed is stated when it is set here (QA T3-14);
  // an item marked «Учтено, не выставлять» without one may stay so.
  const reasonRequired = !editing || item.patient_billable || Boolean(item.not_billable_reason);
  // Each missing or wrong field is named under itself once saving was tried
  // (QA T3-12: «Добавить» stayed grey without a word).
  const problems = basketItemFormProblems({
    outlay,
    editing,
    factsEditable,
    serviceId,
    quantityProblem,
    description,
    amountValue,
    outlayKind,
    reasonRequired,
    billable,
    reason,
    fileTooLarge,
  });
  const valid =
    !dateRefused &&
    (outlay || Boolean(from)) &&
    (!from || from <= today) &&
    periodValid &&
    !paymentDayMissing &&
    (outlay || unitPriceValid) &&
    !Object.values(problems).some(Boolean);
  const shown = (problem: boolean) => showErrors && problem;

  /** Files the chosen receipt once; a retry after a refused item reuses the upload. */
  async function uploadedReceiptId(): Promise<string | null> {
    if (!file || !patientId) return null;
    if (uploadedFile.current?.file !== file) {
      const uploaded = await uploadOutlayDocument(file, patientId, orderId, description, from);
      uploadedFile.current = { file, id: uploaded.id };
    }
    return uploadedFile.current.id;
  }

  function chooseReceipt(chosen: File | null) {
    const tooLarge = chosen !== null && chosen.size > OUTLAY_RECEIPT_MAX_BYTES;
    setFileTooLarge(tooLarge);
    setFile(tooLarge ? null : chosen);
    if (tooLarge) setFilePickerKey((key) => key + 1);
  }

  function removeReceipt() {
    setFile(null);
    setFileTooLarge(false);
    setFilePickerKey((key) => key + 1);
  }

  async function submit() {
    if (busy) return;
    if (!valid) {
      setShowErrors(true);
      return;
    }
    setBusy(true);
    setFailure(null);
    try {
      const common = {
        invoice_note: note.trim() || null,
        patient_billable: billable,
        not_billable_reason: billable ? null : reason.trim() || null,
        performed_by: performer || null,
      };
      if (!editing) {
        if (outlay) {
          // Supplier, number and date of the supplier invoice form belong to
          // the invoice it named: another one typed here takes none of them.
          const handedOver = draft && description.trim() === draft.description.trim() ? draft : null;
          const documentId = await uploadedReceiptId();
          const created = await addOrderBasketItem(orderId, {
            request_id: requestId,
            kind: "kostenuebernahme",
            description: description.trim(),
            amount_gross: amountValue,
            paid_on: from || null,
            outlay_kind: outlayKind,
            document_id: documentId,
            ...(selectedProvider ? { provider_id: selectedProvider.id, supplier_name: selectedProvider.name } : {}),
            ...(!selectedProvider && handedOver?.supplierName ? { supplier_name: handedOver.supplierName } : {}),
            ...(handedOver?.invoiceNumber ? { external_invoice_number: handedOver.invoiceNumber } : {}),
            ...(handedOver?.invoiceDate && handedOver.invoiceDate <= today ? { invoice_date: handedOver.invoiceDate } : {}),
            ...common,
          });
          // GMED paid this invoice: approve the supplier invoice the basket
          // filed and record the payment in the company balance (owner 2026-12-03).
          const externalInvoiceId = created.external_invoice_id;
          if (recordsPayment && accountId && from && externalInvoiceId && amountValue !== null) {
            try {
              await approveProviderInvoice(externalInvoiceId).catch(() => undefined);
              await createCompanyProviderPayment(externalInvoiceId, {
                request_id: paymentRequestId,
                financial_account_id: accountId,
                amount_gross: amountValue.toFixed(2),
                paid_on: from,
                payment_method: method,
                reference: null,
                note: description.trim().slice(0, 1000),
              });
            } catch (paymentError) {
              const detail = localizeBasketError(paymentError, lang, "", currency);
              const prefix = tx("Расход добавлен, оплата GMED не записана", "Kostenübernahme erfasst, Zahlung von GMED nicht gebucht");
              toast.error(detail ? `${prefix}: ${detail}` : `${prefix}.`, 8000);
            }
          }
        } else {
          await addOrderBasketItem(orderId, {
            request_id: requestId,
            kind: "service",
            agency_service_id: serviceId,
            quantity: quantityValue,
            ...(unitPrice.trim() ? { unit_price: parseMoneyInput(unitPrice) } : {}),
            service_date: from,
            service_date_to: to || null,
            ...common,
          });
        }
      } else {
        // A receipt chosen while editing is added or replaces the old one (QA T3-09).
        const receiptId = outlay && factsEditable ? await uploadedReceiptId() : null;
        const facts = factsEditable
          ? outlay
            ? {
                description: description.trim(),
                amount_gross: amountValue,
                ...(receiptId ? { document_id: receiptId } : {}),
                // A cleared payment day is sent blank: it stays unknown (QA T3-10).
                ...(from !== (item.service_date ?? "") ? { service_date: from } : {}),
                outlay_kind: outlayKind || undefined,
                ...((selectedProvider?.id ?? null) !== (item.provider_id ?? null)
                  ? { provider_id: selectedProvider?.id ?? null }
                  : {}),
              }
            : {
                quantity: quantityValue,
                ...(unitPrice.trim() ? { unit_price: parseMoneyInput(unitPrice) } : {}),
                service_date: from,
                service_date_to: to || null,
              }
          : {};
        await updateOrderBasketItem(orderId, item.id, {
          ...facts,
          ...(outlay ? {} : { discount_percent: discount.trim() || "0" }),
          ...common,
          not_billable_reason: billable ? null : reason.trim() || null,
        });
      }
      onSaved();
      onClose();
    } catch (reason_) {
      setFailure({
        message: localizeBasketError(reason_, lang, tx("Не сохранено", "Nicht gespeichert"), currency),
        snapshot: formSnapshot,
      });
    } finally {
      setBusy(false);
    }
  }

  const title = editing
    ? tx("Изменить позицию", "Position bearbeiten")
    : outlay
      ? tx("Возмещение расходов", "Kostenübernahme")
      : tx("Добавить услугу", "Leistung hinzufügen");

  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-lg" data-testid="basket-item-dialog">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={outlay ? ReceiptText : ShoppingBasket}>{title}</SectionHeading></DialogTitle>
        </DialogHeader>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {outlay ? (
            <>
              <Field
                htmlFor={ids.provider}
                label={tx("Провайдер (необязательно)", "Anbieter (optional)")}
                className="sm:col-span-2"
              >
                <NativeComboboxSelect
                  id={ids.provider}
                  data-testid="basket-outlay-provider"
                  value={selectedProvider?.id ?? ""}
                  disabled={!factsEditable}
                  onSearchChange={setProviderSearch}
                  emptyLabel={
                    providerLookup?.query !== providerQuery
                      ? tx("Поиск…", "Suche…")
                      : providerLookup?.error
                        ? tx("Список провайдеров недоступен — введите название ниже вручную.", "Anbieterliste nicht verfügbar — Namen unten manuell eingeben.")
                        : tx("Провайдер не найден — оставьте пустым и введите вручную ниже.", "Kein Anbieter gefunden — leer lassen und unten manuell eingeben.")
                  }
                  onChange={(event) => {
                    const next = providerOptions.find((candidate) => candidate.id === event.target.value) ?? null;
                    const previousName = selectedProvider?.name?.trim() ?? "";
                    const current = description.trim();
                    setSelectedProvider(next);
                    if (next && (!current || (previousName && current === previousName))) {
                      setDescription(next.name);
                    } else if (next && previousName && current.startsWith(previousName)) {
                      // «Apotheke A, Rezept 123» follows a switch to «Apotheke B» (QA T3-05).
                      setDescription(`${next.name}${current.slice(previousName.length)}`);
                    }
                  }}
                >
                  <option value="">{tx("Не выбран (ввести вручную ниже)", "Kein Anbieter (unten manuell)")}</option>
                  {providerOptions.map((candidate) => (
                    <option
                      key={candidate.id}
                      value={candidate.id}
                      data-search-text={[candidate.name, candidate.legal_name, candidate.address_city, candidate.address_street].filter(Boolean).join(" ")}
                    >
                      {[candidate.name, candidate.address_city, candidate.address_street].filter(Boolean).join(" · ")}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field
                htmlFor={ids.description}
                label={
                  <FieldLabelWithAudience audience={billable ? "patient" : "internal"} lang={lang}>
                    {tx("Счёт: кем выставлен, №", "Rechnung: Aussteller, Nr.")}
                  </FieldLabelWithAudience>
                }
                required
                className="sm:col-span-2"
              >
                <Input id={ids.description} value={description} maxLength={400} disabled={!factsEditable}
                  aria-invalid={shown(problems.description) || undefined}
                  className={cn(
                    fieldAudienceInputClass(billable ? "patient" : "internal"),
                    shown(problems.description) && "border-destructive",
                  )}
                  onChange={(event) => setDescription(event.target.value)} />
                <FieldProblem show={shown(problems.description)} testId="basket-item-problem-description">
                  {tx("Укажите, кем выставлен счёт.", "Bitte den Aussteller der Rechnung angeben.")}
                </FieldProblem>
              </Field>
              <div className="sm:col-span-2">
                <span className="mb-1.5 block text-xs font-medium">{tx("Вид счёта", "Art der Rechnung")} <span className="text-destructive">*</span></span>
                <div role="radiogroup" className="inline-flex flex-wrap rounded-lg border border-border/70 p-0.5">
                  {(["patient_invoice", "subcontractor"] as const).map((kind) => (
                    <button
                      key={kind}
                      type="button"
                      role="radio"
                      aria-checked={outlayKind === kind}
                      disabled={!factsEditable}
                      className={cn(
                        "rounded-md px-2.5 py-1 text-xs font-medium",
                        outlayKind === kind ? "bg-primary text-primary-foreground" : "text-muted-foreground hover:bg-muted/60",
                      )}
                      onClick={() => setOutlayKind(kind)}
                    >
                      {outlayKindLabel(kind, de)}
                    </button>
                  ))}
                </div>
                <FieldProblem show={shown(problems.kind)} testId="basket-item-problem-kind">
                  {tx("Выберите вид счёта.", "Bitte die Art der Rechnung wählen.")}
                </FieldProblem>
              </div>
              <Field htmlFor={ids.amount} label={tx("Сумма (без НДС)", "Betrag (ohne USt.)")} required>
                <MoneyInput id={ids.amount} value={amount} disabled={!factsEditable} className={NUMBER} onChange={(event) => setAmount(event.target.value)} />
                <FieldProblem show={shown(outlay && amount.trim() === "")} testId="basket-item-problem-amount">
                  {tx("Укажите сумму.", "Bitte den Betrag angeben.")}
                </FieldProblem>
              </Field>
              <Field
                htmlFor={ids.from}
                label={recordsPayment && accountId ? tx("Дата оплаты", "Zahlungsdatum") : tx("Дата оплаты (необязательно)", "Zahlungsdatum (optional)")}
                required={recordsPayment && Boolean(accountId)}
              >
                <GuardedDateInput id={ids.from} max={today} value={from} disabled={!factsEditable}
                  onChange={(event) => setFrom(event.target.value)} onRefusedChange={setDateRefused} />
                <FieldProblem show={shown(paymentDayMissing)} testId="basket-outlay-payment-day-missing">
                  {tx("Укажите дату оплаты.", "Bitte das Zahlungsdatum angeben.")}
                </FieldProblem>
              </Field>
              {recordsPayment ? (
                <>
                  <Field htmlFor={ids.account} label={tx("Оплачено GMED со счёта", "Von GMED bezahlt über Konto")}>
                    <NativeComboboxSelect id={ids.account} value={accountId}
                      onChange={(event) => {
                        setAccountId(event.target.value);
                        setMethod(accountPaymentMethod(accounts.find((account) => account.id === event.target.value)));
                      }}>
                      <option value="">—</option>
                      {accounts.map((account) => (
                        <option key={account.id} value={account.id}>{account.name}</option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field htmlFor={ids.method} label={tx("Способ оплаты", "Zahlungsart")}>
                    <NativeComboboxSelect id={ids.method} value={method} disabled={!accountId}
                      onChange={(event) => setMethod(event.target.value as PaymentMethod)}>
                      <option value="bank_transfer">{tx("Банковский перевод", "Überweisung")}</option>
                      <option value="cash">{tx("Наличные", "Bar")}</option>
                      <option value="card">{tx("Карта", "Karte")}</option>
                      <option value="other">{tx("Другое", "Sonstiges")}</option>
                    </NativeComboboxSelect>
                  </Field>
                </>
              ) : null}
              {factsEditable ? (
                <Field htmlFor={ids.file} label={tx("Счёт / чек (PDF, JPG, PNG)", "Rechnung / Beleg (PDF, JPG, PNG)")} className="sm:col-span-2">
                  <div className="flex min-w-0 items-center gap-1.5">
                    <FilePicker key={filePickerKey} id={ids.file} accept={OUTLAY_RECEIPT_ACCEPT} selected={file}
                      className="min-w-0 flex-1"
                      emptyLabel={editing && item.document_id ? item.document_name || undefined : undefined}
                      onChange={(event) => chooseReceipt(event.target.files?.[0] ?? null)} />
                    {file || fileTooLarge ? (
                      <Button type="button" variant="ghost" size="icon-sm" className="shrink-0"
                        aria-label={tx("Убрать файл", "Datei entfernen")} title={tx("Убрать файл", "Datei entfernen")}
                        data-testid="basket-outlay-receipt-remove" onClick={removeReceipt}>
                        <X className="size-3.5" />
                      </Button>
                    ) : null}
                  </div>
                  {fileTooLarge ? (
                    <p role="alert" className="mt-1 text-xs text-destructive" data-testid="basket-outlay-receipt-too-large">
                      {tx("Файл больше 25 МБ.", "Die Datei ist größer als 25 MB.")}
                    </p>
                  ) : null}
                </Field>
              ) : null}
            </>
          ) : (
            <>
              {!editing ? (
                <Field htmlFor={ids.catalog} label={tx("Услуга", "Leistung")} required className="sm:col-span-2">
                  <NativeComboboxSelect id={ids.catalog} value={serviceId} onChange={(event) => setServiceId(event.target.value)}>
                    <option value="">{tx("Выберите услугу", "Leistung wählen")}</option>
                    {catalog.map((service) => (
                      <option key={service.id} value={service.id}>
                        {basketCatalogServiceLabel(service, de)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                  <FieldProblem show={shown(problems.service)} testId="basket-item-problem-service">
                    {tx("Выберите услугу.", "Bitte eine Leistung wählen.")}
                  </FieldProblem>
                </Field>
              ) : (
                <p className="text-sm font-medium sm:col-span-2">{item.description}</p>
              )}
              <Field
                htmlFor={ids.quantity}
                label={unitLabel ? `${tx("Кол-во", "Menge")} (${serviceBillingUnitLabel(unitLabel, tx)})` : tx("Кол-во", "Menge")}
                required
              >
                <Input
                  id={ids.quantity}
                  data-testid="basket-item-quantity"
                  className={cn(
                    NUMBER,
                    ((factsEditable && quantityProblem === "whole_number_required") || shown(problems.quantity))
                      && "border-destructive",
                  )}
                  inputMode={wholeNumberOnly ? "numeric" : "decimal"}
                  step={wholeNumberOnly ? "1" : "any"}
                  min={wholeNumberOnly ? "1" : undefined}
                  aria-invalid={
                    (factsEditable && quantityProblem === "whole_number_required")
                    || shown(problems.quantity)
                    || undefined
                  }
                  value={quantity}
                  disabled={!factsEditable}
                  onChange={(event) => setQuantity(event.target.value)}
                />
                <FieldProblem
                  show={(factsEditable && quantityProblem === "whole_number_required") || shown(problems.quantity)}
                  testId="basket-item-problem-quantity"
                >
                  {basketQuantityProblemMessage(quantityProblem ?? "invalid", de, unitLabel)}
                </FieldProblem>
              </Field>
              <Field htmlFor={ids.price} label={tx("Цена за ед.", "Einzelpreis")}>
                <MoneyInput id={ids.price} className={NUMBER} value={unitPrice} disabled={!factsEditable} allowZero
                  placeholder={chosenService ? String(chosenService.unit_price ?? "").replace(".", ",") : undefined}
                  onChange={(event) => setUnitPrice(event.target.value)} />
              </Field>
              <Field htmlFor={ids.from} label={tx("Дата", "Datum")} required>
                <GuardedDateInput id={ids.from} max={today} value={from} disabled={!factsEditable}
                  onChange={(event) => setFrom(event.target.value || today)} onRefusedChange={setDateRefused} />
              </Field>
              <Field htmlFor={ids.to} label={tx("по (период)", "bis (Zeitraum)")}>
                <Input id={ids.to} type="date" min={from} value={to} disabled={!factsEditable} onChange={(event) => setTo(event.target.value)} />
              </Field>
              {editing ? (
                <Field htmlFor={ids.discount} label={tx("Скидка, %", "Rabatt, %")}>
                  <Input id={ids.discount} className={NUMBER} inputMode="decimal" value={discount} disabled={item.quoted} onChange={(event) => setDiscount(event.target.value)} />
                </Field>
              ) : null}
            </>
          )}
          <Field htmlFor={ids.performer} label={tx("Исполнитель", "Ausgeführt von")}>
            <NativeComboboxSelect id={ids.performer} value={performer} onChange={(event) => setPerformer(event.target.value)}>
              <option value="">—</option>
              {basket.staff.map((person) => (
                <option key={person.id} value={person.id}>{person.name}</option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field
            htmlFor={ids.note}
            label={
              <FieldLabelWithAudience audience={billable ? "patient" : "internal"} lang={lang}>
                {tx("Примечание в счёте", "Hinweis auf der Rechnung")}
              </FieldLabelWithAudience>
            }
            className="sm:col-span-2"
          >
            <Input
              id={ids.note}
              value={note}
              maxLength={300}
              className={fieldAudienceInputClass(billable ? "patient" : "internal")}
              onChange={(event) => setNote(event.target.value)}
            />
          </Field>
          <label className="flex items-center gap-2 text-sm sm:col-span-2">
            <input type="checkbox" checked={!billable} onChange={(event) => setBillable(!event.target.checked)} />
            {tx("Не выставлять пациенту", "Nicht an Patient berechnen")}
          </label>
          {!billable ? (
            <Field
              htmlFor={ids.reason}
              label={
                <FieldLabelWithAudience audience="internal" lang={lang}>
                  {tx("Причина", "Grund")}
                </FieldLabelWithAudience>
              }
              required={reasonRequired}
              className="sm:col-span-2"
            >
              <Input id={ids.reason} value={reason} maxLength={300} aria-invalid={shown(problems.reason) || undefined}
                className={cn(
                  fieldAudienceInputClass("internal"),
                  shown(problems.reason) && "border-destructive",
                )}
                onChange={(event) => setReason(event.target.value)} />
              <FieldProblem show={shown(problems.reason)} testId="basket-item-problem-reason">
                {tx("Укажите причину.", "Bitte den Grund angeben.")}
              </FieldProblem>
            </Field>
          ) : null}
        </div>
        {from > today ? <p role="alert" className="text-xs text-destructive">{tx("Дата не может быть в будущем.", "Das Datum darf nicht in der Zukunft liegen.")}</p> : null}
        {/* A day long before the order is named, never refused: backdated outlays are real (QA T3-11). */}
        {factsEditable && basket.order_created_on && dayFarBeforeOrder(from, basket.order_created_on) ? (
          <p className="text-xs text-amber-700 dark:text-amber-400" data-testid="basket-item-day-before-order">
            {tx(
              `Дата более чем на ${DAY_BEFORE_ORDER_WARNING_DAYS} дней раньше заказа от ${formatAppDate(basket.order_created_on)}.`,
              `Das Datum liegt über ${DAY_BEFORE_ORDER_WARNING_DAYS} Tage vor dem Auftrag vom ${formatAppDate(basket.order_created_on)}.`,
            )}
          </p>
        ) : null}
        {!periodValid ? <p role="alert" className="text-xs text-destructive">{tx("Конец периода раньше начала.", "Das Ende liegt vor dem Beginn.")}</p> : null}
        {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
          <Button type="button" disabled={busy} onClick={() => void submit()} data-testid="basket-item-save">
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Plus className="size-4" />}
            {editing ? tx("Сохранить", "Speichern") : tx("Добавить", "Hinzufügen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
