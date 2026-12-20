import { memo } from "react";
import { Download, FileText, ReceiptText } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { StaffLink } from "@/components/staff-link";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { CompanyFinancialAccount } from "@/pages/company-finance/types";
import { downloadDocumentFile } from "@/pages/documents/data/document-api";
import { openDetachedDocument } from "@/pages/documents/ui/floating-viewer/detached-document-store";
import { Button } from "@/components/ui/button";
import { conciergeServiceHref } from "@/pages/invoices/concierge-billing/model";

import {
  basketDateLabel,
  basketItemPartlyBilled,
  conciergeReceiptStateLabel,
  outlayKindLabel,
  receiptKindLabel,
  type BasketConciergeReceipt,
  type BasketItem,
  type OrderBasket,
} from "../../model/order-basket";

export type Tx = (ru: string, de: string) => string;

export const NUMBER = "font-mono tabular-nums";

export const OUTLAY_RECEIPT_ACCEPT = "application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png";
export const OUTLAY_RECEIPT_MAX_BYTES = 25 * 1024 * 1024;

export type BasketProviderOption = {
  id: string;
  name: string;
  legal_name?: string | null;
  address_city?: string | null;
  address_street?: string | null;
  is_active?: boolean;
};

export type BasketOutlayDraft = {
  key: number;
  description: string;
  amount: string;
  providerId?: string;
  providerName?: string;
  supplierName?: string;
  invoiceNumber?: string;
  invoiceDate?: string;
};

export type PaymentMethod = "bank_transfer" | "cash" | "card" | "other";

export function accountPaymentMethod(account: CompanyFinancialAccount | undefined): PaymentMethod {
  if (account?.account_type === "bank") return "bank_transfer";
  if (account?.account_type === "cash") return "cash";
  if (account?.account_type === "card") return "card";
  return "other";
}

export function basketItemStatusLabel(item: BasketItem, tx: Tx): string {
  if (!item.patient_billable) return tx("Не выставляется", "Nicht an Patient");
  if (basketItemPartlyBilled(item)) return tx("Частично в счёте", "Teilweise in Rechnung");
  if (item.on_invoice) return tx("В счёте", "In Rechnung");
  return tx("К выставлению", "Offen");
}

export function ItemChips({ item, tx, de }: { item: BasketItem; tx: Tx; de: boolean }) {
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

export function DocumentLink({ item, tx }: { item: BasketItem; tx: Tx }) {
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

function SumRow({
  label,
  net,
  vat,
  gross,
  money,
  muted,
}: {
  label: string;
  net?: unknown;
  vat?: unknown;
  gross: unknown;
  money: (value: unknown) => string;
  muted?: boolean;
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

const EMPTY_RECEIPTS: readonly BasketConciergeReceipt[] = [];
const EMPTY_WAITING: readonly NonNullable<OrderBasket["concierge_awaiting_price"]>[number][] = [];

export const BasketSumsFooter = memo(function BasketSumsFooter({
  basket,
  tx,
  money,
}: {
  basket: OrderBasket;
  tx: Tx;
  money: (value: unknown) => string;
}) {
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
});

const RECEIPT_STATE_TONE: Record<BasketConciergeReceipt["state"], StatusChipTone> = {
  awaiting_rebilling: "warning",
  on_patient_invoice: "success",
  billed_as_service: "success",
  paid_by_patient: "neutral",
  not_rebilled: "neutral",
};

export const BasketConciergeRows = memo(function BasketConciergeRows({
  basket,
  tx,
  de,
  onBillReceipt,
}: {
  basket: OrderBasket;
  tx: Tx;
  de: boolean;
  /** Opens the patient-invoice link of a receipt that still waits for rebilling. */
  onBillReceipt?: (externalInvoiceId: string) => void;
}) {
  const receipts = basket.concierge_receipts ?? EMPTY_RECEIPTS;
  const waiting = basket.concierge_awaiting_price ?? EMPTY_WAITING;
  if (receipts.length === 0 && waiting.length === 0) return null;
  return (
    <div className="space-y-1 rounded-xl border border-border/70 bg-card p-3" data-testid="basket-concierge-rows">
      <h4 className="flex items-center gap-1.5 text-xs font-semibold">
        <SectionHeading icon={ReceiptText}>{tx("Консьерж", "Concierge")}</SectionHeading> <span className={cn(NUMBER, "text-muted-foreground")}>{receipts.length + waiting.length}</span>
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
            {onBillReceipt && receipt.state === "awaiting_rebilling" ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-7 rounded-md px-2 text-xs pointer-coarse:min-h-11"
                data-testid={`basket-concierge-bill-${receipt.id}`}
                onClick={() => onBillReceipt(receipt.id)}
              >
                {tx("В счёт пациента", "In Patientenrechnung")}
              </Button>
            ) : null}
          </li>
        ))}
      </ul>
    </div>
  );
});
