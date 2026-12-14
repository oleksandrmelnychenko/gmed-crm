import { formatAppDate } from "@/lib/app-time-zone";
import { moneyLineAmounts, roundCents } from "@/lib/money";

export type OutlayKind = "patient_invoice" | "subcontractor";

export type BasketItem = {
  id: string;
  kind: "service" | "kostenuebernahme";
  source: "basket" | "interpreter_report" | "appointment" | "order" | "concierge_service";
  status: string;
  description: string;
  agency_service_id: string | null;
  service_name: string | null;
  unit_label: string | null;
  service_date: string | null;
  service_date_to: string | null;
  quantity: string;
  unit_price: string;
  discount_percent: string;
  vat_rate: string;
  vat_category: string | null;
  net: string;
  vat: string;
  gross: string;
  is_cost_passthrough: boolean;
  outlay_kind: OutlayKind | null;
  invoice_note: string | null;
  patient_billable: boolean;
  not_billable_reason: string | null;
  document_id: string | null;
  document_name: string | null;
  document_mime_type?: string | null;
  external_invoice_id: string | null;
  provider_id?: string | null;
  provider_name?: string | null;
  added_by: string | null;
  added_by_name: string | null;
  performed_by: string | null;
  performed_by_name: string | null;
  added_at: string | null;
  on_invoice: boolean;
  billed_quantity?: string;
  open_quantity?: string;
  open_gross?: string;
  quoted: boolean;
  editable: boolean;
  basket_item: boolean;
};

export type BasketSums = { net: string; vat: string; gross: string };

export type BasketStaff = { id: string; name: string; role: string };

export type BasketConciergeReceipt = {
  id: string;
  external_invoice_number: string;
  date: string | null;
  description: string | null;
  vendor_name: string | null;
  amount_gross: string;
  currency: string;
  concierge_service_id: string | null;
  state:
    | "on_patient_invoice"
    | "billed_as_service"
    | "paid_by_patient"
    | "not_rebilled"
    | "awaiting_rebilling";
  invoice_id: string | null;
  invoice_number: string | null;
  invoice_status: string | null;
};

export type BasketConciergeAwaitingPrice = {
  id: string;
  description: string;
  service_date: string | null;
  quantity: string;
  currency: string;
  performed_by_name: string | null;
  state: "awaiting_price";
};

export type OrderBasket = {
  order_id: string;
  currency: string;
  order_created_on?: string | null;
  items: BasketItem[];
  concierge_receipts?: BasketConciergeReceipt[];
  concierge_awaiting_price?: BasketConciergeAwaitingPrice[];
  staff: BasketStaff[];
  sums: {
    services: BasketSums;
    kostenuebernahme: BasketSums;
    kostenuebernahme_patient_invoice: BasketSums;
    kostenuebernahme_subcontractor: BasketSums;
    internal: BasketSums;
    total_gross: string;
  };
};

export type InvoiceDraftLine = {
  id: string;
  source?: BasketItem["source"];
  quantity: string;
  discount: string;
  note: string;
  remainder: "open" | "not_billable";
};

type BilledState = Pick<BasketItem, "quantity" | "on_invoice" | "open_quantity">;

const WHOLE_NUMBER_UNIT_PATTERNS: readonly RegExp[] = [
  /^(?:item|items|piece|pieces|pcs|pc|stk|st[uü]ck|stueck|шт|штук[аи]?)$/u,
  /^(?:ride|rides|trip|trips|fahrt(?:en)?|transfer(?:s)?|поездк[аи]|поездок|трансфер(?:а|ов|ы)?)$/u,
  /^(?:appointment|appointments|termin(?:e|en)?|при[её]м(?:а|ов|ы)?)$/u,
];

function normalizedBasketUnit(unitLabel: string | null | undefined): string {
  return (unitLabel ?? "")
    .trim()
    .toLocaleLowerCase("de-DE")
    .replace(/^(?:pro|per|за)\s+/u, "")
    .replace(/\((?:e?n|e|s)\)$/u, "")
    .replace(/\.+$/u, "")
    .trim();
}

export function basketUnitRequiresWholeNumber(unitLabel: string | null | undefined): boolean {
  const normalized = normalizedBasketUnit(unitLabel);
  if (!normalized) return false;
  return WHOLE_NUMBER_UNIT_PATTERNS.some((pattern) => pattern.test(normalized));
}

export function parseBasketQuantity(raw: string): number | null {
  const text = raw.trim().replace(/\s/g, "");
  if (!text) return null;
  if (/^\d+(?:[.,]\d+)?$/.test(text)) {
    const value = Number(text.replace(",", "."));
    return Number.isFinite(value) ? value : null;
  }
  if (/^\d{1,3}(?:\.\d{3})+(?:,\d+)?$/.test(text)) {
    const value = Number(text.replace(/\./g, "").replace(",", "."));
    return Number.isFinite(value) ? value : null;
  }
  return null;
}

export function isWholeBasketQuantity(value: number): boolean {
  return Number.isFinite(value) && Math.abs(value - Math.round(value)) <= 1e-9;
}

export type BasketQuantityProblem = "invalid" | "whole_number_required";

export function basketQuantityProblem(
  raw: string,
  unitLabel?: string | null,
): BasketQuantityProblem | null {
  const text = raw.trim().replace(/\s/g, "");
  const wholeOnly = basketUnitRequiresWholeNumber(unitLabel);
  const quantity = parseBasketQuantity(text);
  if (quantity === null || quantity <= 0) {
    if (wholeOnly && /^[1-9]\d*[.,]$/.test(text)) {
      return "whole_number_required";
    }
    return "invalid";
  }
  if (wholeOnly && !isWholeBasketQuantity(quantity)) {
    return "whole_number_required";
  }
  return null;
}

export function basketQuantityProblemMessage(
  problem: BasketQuantityProblem,
  de: boolean,
  unitLabel?: string | null,
): string {
  if (problem === "whole_number_required") {
    return de
      ? "Für diese Einheit bitte eine ganze Zahl angeben."
      : "Для этой единицы измерения укажите целое число.";
  }
  if (basketUnitRequiresWholeNumber(unitLabel)) {
    return de
      ? "Bitte eine ganze Zahl größer als null angeben."
      : "Укажите целое число больше нуля.";
  }
  return de
    ? "Bitte eine Menge größer als null angeben."
    : "Укажите количество больше нуля.";
}

export function formatBasketQuantityInput(raw: string, unitLabel?: string | null): string {
  const value = parseBasketQuantity(raw);
  if (value !== null && basketUnitRequiresWholeNumber(unitLabel) && isWholeBasketQuantity(value)) {
    return String(Math.round(value));
  }
  return raw.replace(".", ",");
}

export function basketOpenQuantity(item: BilledState): number {
  const open = item.on_invoice ? Number(item.open_quantity ?? 0) : Number(item.quantity);
  return Number.isFinite(open) && open > 0 ? open : 0;
}

export function basketItemPartlyBilled(item: BilledState): boolean {
  return item.on_invoice && basketOpenQuantity(item) > 0;
}

export type InvoiceDraftLineProblem = BasketQuantityProblem | "above_delivered";

export function invoiceDraftLineProblem(
  line: Pick<InvoiceDraftLine, "quantity">,
  item: BilledState & Partial<Pick<BasketItem, "unit_label" | "is_cost_passthrough" | "source">>,
): InvoiceDraftLineProblem | null {
  const enforceWhole = !item.is_cost_passthrough && item.source !== "concierge_service";
  const quantityProblem = basketQuantityProblem(line.quantity, enforceWhole ? item.unit_label : null);
  if (quantityProblem !== null) return quantityProblem;
  const quantity = parseBasketQuantity(line.quantity);
  if (quantity === null || quantity <= 0) return "invalid";
  if (quantity > basketOpenQuantity(item) + 1e-9) return "above_delivered";
  return null;
}

export function invoiceDraftRest(
  line: Pick<InvoiceDraftLine, "quantity">,
  item: BilledState & Pick<BasketItem, "is_cost_passthrough">,
): number {
  if (item.is_cost_passthrough || item.on_invoice) return 0;
  const quantity = parseBasketQuantity(line.quantity);
  if (quantity === null || quantity <= 0) return 0;
  const rest = Math.round((Number(item.quantity) - quantity) * 10_000) / 10_000;
  return rest > 0 ? rest : 0;
}

export function basketDateLabel(item: Pick<BasketItem, "service_date" | "service_date_to">): string {
  if (!item.service_date) return "—";
  const from = formatAppDate(item.service_date);
  return item.service_date_to && item.service_date_to !== item.service_date
    ? `${from}–${formatAppDate(item.service_date_to)}`
    : from;
}

export function receiptKindLabel(item: Pick<BasketItem, "document_mime_type" | "document_name">): string {
  const mime = (item.document_mime_type ?? "").toLowerCase();
  if (mime === "application/pdf") return "PDF";
  if (mime === "image/jpeg" || mime === "image/jpg") return "JPG";
  if (mime === "image/png") return "PNG";
  const extension = /\.([a-z0-9]{2,4})$/i.exec(item.document_name ?? "")?.[1]?.toUpperCase();
  if (extension === "JPEG") return "JPG";
  return extension && ["PDF", "JPG", "PNG"].includes(extension) ? extension : "PDF";
}

export function amountInputText(value: string | null | undefined): string {
  const amount = Number(value);
  if (value === null || value === undefined || value.trim() === "" || !Number.isFinite(amount)) return "";
  return amount.toFixed(2).replace(".", ",");
}

export const DAY_BEFORE_ORDER_WARNING_DAYS = 30;

export function dayFarBeforeOrder(day: string | null | undefined, orderCreatedOn: string | null | undefined): boolean {
  if (!day || !orderCreatedOn) return false;
  const stated = Date.parse(`${day}T00:00:00Z`);
  const created = Date.parse(`${orderCreatedOn}T00:00:00Z`);
  if (!Number.isFinite(stated) || !Number.isFinite(created)) return false;
  return created - stated > DAY_BEFORE_ORDER_WARNING_DAYS * 86_400_000;
}

export function basketCatalogServiceLabel(service: { service_name: string; name_ru?: string | null }, de: boolean): string {
  const ru = service.name_ru?.trim();
  if (de || !ru || ru === service.service_name.trim()) return service.service_name;
  return `${ru} · ${service.service_name}`;
}

export function outlayKindLabel(kind: OutlayKind | null, de: boolean): string {
  if (kind === "patient_invoice") return de ? "Rechnung des Patienten, von uns bezahlt" : "Счёт пациента, оплачен нами";
  if (kind === "subcontractor") return de ? "Subunternehmer" : "Субподрядчик";
  return "";
}

export function conciergeReceiptStateLabel(
  receipt: Pick<BasketConciergeReceipt, "state" | "invoice_number" | "invoice_status">,
  de: boolean,
): string {
  const number = receipt.invoice_number?.trim();
  const draft = receipt.invoice_status === "draft";
  switch (receipt.state) {
    case "on_patient_invoice":
    case "billed_as_service":
      if (draft) return de ? "Im Rechnungsentwurf" : "В черновике счёта";
      if (number) return de ? `In Patientenrechnung ${number}` : `В счёте пациенту ${number}`;
      if (receipt.state === "billed_as_service") return de ? "Über eine Auftragsleistung" : "Через услугу заказа";
      return de ? "In Patientenrechnung" : "В счёте пациенту";
    case "paid_by_patient":
      return de ? "Vom Patienten bezahlt" : "Оплачено пациентом";
    case "not_rebilled":
      return de ? "Nicht weiterberechnet" : "Не перевыставляется";
    default:
      return de ? "Wartet auf Weiterberechnung" : "Ожидает перевыставления";
  }
}

export function parseBasketAmount(raw: string): number | null {
  const text = raw.trim().replace(/\s|€/g, "");
  if (!text) return null;
  if (!/^\d[\d.,]*$/.test(text)) return null;
  const normalized = text.includes(",") ? text.replace(/\./g, "").replace(",", ".") : text;
  const value = Number(normalized);
  return Number.isFinite(value) ? value : null;
}

export function basketItemBillable(item: BilledState & Pick<BasketItem, "patient_billable">): boolean {
  return item.patient_billable && basketOpenQuantity(item) > 0;
}

export function basketItemRemovable(
  item: Pick<BasketItem, "editable" | "basket_item" | "on_invoice" | "billed_quantity">,
  canEdit: boolean,
): boolean {
  const billed = Number(item.billed_quantity ?? 0);
  return (
    canEdit &&
    item.editable &&
    item.basket_item &&
    !item.on_invoice &&
    (!Number.isFinite(billed) || billed <= 0)
  );
}

export function openBasketItems(items: readonly BasketItem[], moved: ReadonlySet<string>): BasketItem[] {
  return items.filter((item) => basketItemBillable(item) && !moved.has(item.id));
}

export function invoiceDraftLine(item: BasketItem): InvoiceDraftLine {
  const rawQuantity = item.on_invoice ? item.open_quantity ?? "0" : item.quantity;
  const parsedQuantity = parseBasketQuantity(rawQuantity);
  const quantity =
    !item.is_cost_passthrough
    && item.source !== "concierge_service"
    && basketUnitRequiresWholeNumber(item.unit_label)
    && parsedQuantity !== null
    && isWholeBasketQuantity(parsedQuantity)
      ? String(Math.round(parsedQuantity))
      : rawQuantity;
  return {
    id: item.id,
    source: item.source,
    quantity,
    discount: item.is_cost_passthrough ? "0" : item.discount_percent,
    note: item.invoice_note ?? "",
    remainder: "open",
  };
}

export function invoiceDraftTotals(
  lines: readonly InvoiceDraftLine[],
  items: ReadonlyMap<string, BasketItem>,
): { net: number; vat: number; gross: number } {
  let net = 0;
  let vat = 0;
  for (const line of lines) {
    const item = items.get(line.id);
    if (!item) continue;
    const quantity = parseBasketQuantity(line.quantity) ?? 0;
    const discount = item.is_cost_passthrough ? 0 : parseBasketAmount(line.discount) ?? 0;
    const rate = item.is_cost_passthrough ? 0 : Number(item.vat_rate) || 0;
    const amounts = moneyLineAmounts(quantity, Number(item.unit_price) || 0, rate, discount);
    net += amounts.net;
    vat += amounts.vat;
  }
  return { net: roundCents(net), vat: roundCents(vat), gross: roundCents(net + vat) };
}

function requestQuantity(raw: string): string {
  const value = parseBasketQuantity(raw);
  return value === null ? raw.trim() : String(value);
}

const CLOSED_QUOTE_STATUSES = new Set(["rejected", "expired", "superseded", "cancelled"]);

export function basketInvoiceSelection(
  lines: readonly InvoiceDraftLine[],
  quoteLines: readonly { source_order_leistung_id?: string | null; discount_percent?: string | number | null }[],
) {
  const line_items: { line_index: number; quantity: string; comment?: string; discount_percent?: string }[] = [];
  const order_services: { order_leistung_id: string; quantity: string; comment: string }[] = [];
  const concierge_service_ids: string[] = [];
  const quoteIndexByLeistungId = new Map<string, number>();
  for (let i = 0; i < quoteLines.length; i += 1) {
    const sourceId = quoteLines[i].source_order_leistung_id;
    if (sourceId && !quoteIndexByLeistungId.has(sourceId)) {
      quoteIndexByLeistungId.set(sourceId, i);
    }
  }
  for (const line of lines) {
    if (line.source === "concierge_service") {
      concierge_service_ids.push(line.id);
      continue;
    }
    const quantity = requestQuantity(line.quantity);
    const comment = line.note.trim();
    const index = quoteIndexByLeistungId.get(line.id);
    if (index !== undefined) {
      const discount = parseBasketAmount(line.discount) ?? 0;
      const raised = Math.abs(discount - Number(quoteLines[index].discount_percent ?? 0)) > 1e-9;
      line_items.push({
        line_index: index,
        quantity,
        ...(comment ? { comment } : {}),
        ...(raised ? { discount_percent: String(discount) } : {}),
      });
    } else {
      order_services.push({ order_leistung_id: line.id, quantity, comment });
    }
  }
  return { line_items, order_services, concierge_service_ids };
}

export function invoiceableQuoteId(
  quotes: readonly { id: string; status: string; created_at?: string | null }[],
): string | null {
  let latest: { id: string; created_at?: string | null } | null = null;
  for (const quote of quotes) {
    if (CLOSED_QUOTE_STATUSES.has(quote.status)) continue;
    if (!latest || String(quote.created_at ?? "").localeCompare(String(latest.created_at ?? "")) > 0) {
      latest = quote;
    }
  }
  return latest?.id ?? null;
}
