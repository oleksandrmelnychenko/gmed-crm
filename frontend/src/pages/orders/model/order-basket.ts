/**
 * The order basket («Корзина» / «Leistungskorb», client 2026-12-01): what was
 * actually delivered, with its day or period, GMED's paid outlays
 * (Kostenübernahme, 0 % VAT, the amount 1:1) and items the patient is not
 * billed for. Billing moves items into an invoice (column «В счёт») and
 * creates a draft invoice from them.
 */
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
  /** The receipt's file type: a photo of a receipt is no «PDF» (QA T3-09). */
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
  /** What active invoices bill of the quantity, drafts included. */
  billed_quantity?: string;
  /** Still to bill: the whole quantity, or the rest of an estimate line billed in part. */
  open_quantity?: string;
  open_gross?: string;
  /** An open estimate line bills it: its discount is the estimate's. */
  quoted: boolean;
  editable: boolean;
  basket_item: boolean;
};

export type BasketSums = { net: string; vat: string; gross: string };

export type BasketStaff = { id: string; name: string; role: string };

/** A posted Concierge receipt of the order: read-only, outside the sums (QA T7-19). */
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

/** A ready concierge service without a sale price (QA T7-21). */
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
  /** The day the order was created (YYYY-MM-DD): a day far before it is flagged (QA T3-11). */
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

/** One item in the invoice column, as the accountant set it. */
export type InvoiceDraftLine = {
  id: string;
  source?: BasketItem["source"];
  quantity: string;
  discount: string;
  note: string;
  /** Billed below the delivered quantity: the rest stays open or is recorded as not billed. */
  remainder: "open" | "not_billable";
};

type BilledState = Pick<BasketItem, "quantity" | "on_invoice" | "open_quantity">;

const WHOLE_NUMBER_UNIT_PATTERNS: readonly RegExp[] = [
  // Piece / item («Stück», «Stk.», «шт.», «item», «piece», «pcs»)
  /^(?:item|items|piece|pieces|pcs|pc|stk|st[uü]ck|stueck|шт|штук[аи]?)$/u,
  // Unit («Einheit», «ед.», «единица», «unit»)
  /^(?:unit|units|einheit(?:en)?|einh|ед|единиц[аы]?)$/u,
  // Package / flat fee («Paket», «Pauschale», «пакет», «паушаль»)
  /^(?:package|packages|paket(?:e|en)?|пакет(?:а|ов)?|pauschale(?:n)?|flat|паушал[ь]?)$/u,
  // Ride / transfer («Fahrt», «Transfer», «поездка», «трансфер»)
  /^(?:ride|rides|trip|trips|fahrt(?:en)?|transfer(?:s)?|поездк[аи]|поездок|трансфер(?:а|ов)?)$/u,
  // Appointment / visit / session («Termin», «Sitzung», «приём», «визит», «сеанс»)
  /^(?:appointment|appointments|termin(?:e|en)?|visit(?:s)?|sitzung(?:en)?|при[её]м(?:а|ов)?|визит(?:а|ов)?|сеанс(?:а|ов)?)$/u,
  // Hotel night («Nacht», «Übernachtung», «ночь»)
  /^(?:night|nights|nacht|n[äa]chte(?:n)?|ноч[ьи]|ночей|[üu]bernachtung(?:en)?)$/u,
  // Invoice / document / person («Rechnung», «Dokument», «Person», «счёт», «документ», «чел.»)
  /^(?:invoice|invoices|rechnung(?:en)?|сч[её]т(?:а|ов)?|document|documents|dokument(?:e|en)?|документ(?:а|ов)?|person(?:en)?|чел|человек(?:а)?)$/u,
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

/**
 * Whether quantities for this catalogue unit must be whole numbers (integers).
 * Continuous units (hours, minutes, days, weeks, months, etc.) allow decimals;
 * discrete/piece units (Stück/шт., Einheit/ед., Paket, Fahrt, Termin, Nacht,
 * etc.) require whole numbers.
 */
export function basketUnitRequiresWholeNumber(unitLabel: string | null | undefined): boolean {
  const normalized = normalizedBasketUnit(unitLabel);
  if (!normalized) return false;
  return WHOLE_NUMBER_UNIT_PATTERNS.some((pattern) => pattern.test(normalized));
}

/**
 * Parses a typed quantity («1,5», «1.255», «2», «1.000,5») matching backend
 * `quantity_input`: a single dot without a comma is a decimal separator, not
 * a thousands separator. Incomplete trailing separators («1,», «1.») return `null`.
 */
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

/**
 * Validates a typed basket service quantity against positivity and
 * whole-number unit rules; `null` when valid.
 */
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

/** Localized inline validation message for a basket quantity problem. */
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

/**
 * Formats a stored quantity string for editing in a form field: whole-number
 * units drop trailing `.00` («1.00» -> «1») while decimal values use a comma.
 */
export function formatBasketQuantityInput(raw: string, unitLabel?: string | null): string {
  const value = parseBasketQuantity(raw);
  if (value !== null && basketUnitRequiresWholeNumber(unitLabel) && isWholeBasketQuantity(value)) {
    return String(Math.round(value));
  }
  return raw.replace(".", ",");
}

/** The quantity no invoice bills yet. */
export function basketOpenQuantity(item: BilledState): number {
  const open = item.on_invoice ? Number(item.open_quantity ?? 0) : Number(item.quantity);
  return Number.isFinite(open) && open > 0 ? open : 0;
}

/** An interim from «Счета» billed part of the estimate line: its rest is still to bill. */
export function basketItemPartlyBilled(item: BilledState): boolean {
  return item.on_invoice && basketOpenQuantity(item) > 0;
}

export type InvoiceDraftLineProblem = BasketQuantityProblem | "above_delivered";

/** Why the line cannot be billed as typed; `null` when it can. */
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

/** The part not billed when the line takes less than was delivered (0 when none). */
export function invoiceDraftRest(
  line: Pick<InvoiceDraftLine, "quantity">,
  item: BilledState & Pick<BasketItem, "is_cost_passthrough">,
): number {
  // The rest of an estimate line billed in part stays on that line.
  if (item.is_cost_passthrough || item.on_invoice) return 0;
  const quantity = parseBasketQuantity(line.quantity);
  if (quantity === null || quantity <= 0) return 0;
  const rest = Math.round((Number(item.quantity) - quantity) * 10_000) / 10_000;
  return rest > 0 ? rest : 0;
}

/** «30.11.2026» or «30.11.2026–08.12.2026». */
export function basketDateLabel(item: Pick<BasketItem, "service_date" | "service_date_to">): string {
  if (!item.service_date) return "—";
  const from = formatAppDate(item.service_date);
  return item.service_date_to && item.service_date_to !== item.service_date
    ? `${from}–${formatAppDate(item.service_date_to)}`
    : from;
}

/** «PDF», «JPG» or «PNG»: what the receipt of an item is (QA T3-09: a photo read «PDF»). */
export function receiptKindLabel(item: Pick<BasketItem, "document_mime_type" | "document_name">): string {
  const mime = (item.document_mime_type ?? "").toLowerCase();
  if (mime === "application/pdf") return "PDF";
  if (mime === "image/jpeg" || mime === "image/jpg") return "JPG";
  if (mime === "image/png") return "PNG";
  const extension = /\.([a-z0-9]{2,4})$/i.exec(item.document_name ?? "")?.[1]?.toUpperCase();
  if (extension === "JPEG") return "JPG";
  return extension && ["PDF", "JPG", "PNG"].includes(extension) ? extension : "PDF";
}

/** An amount as the dialogs show it: «45,10», never «45,1» (QA T3-12). */
export function amountInputText(value: string | null | undefined): string {
  const amount = Number(value);
  if (value === null || value === undefined || value.trim() === "" || !Number.isFinite(amount)) return "";
  return amount.toFixed(2).replace(".", ",");
}

/** How many days before the order a stated day is flagged: backdated outlays are real, a typo years back is not. */
export const DAY_BEFORE_ORDER_WARNING_DAYS = 30;

/**
 * A day more than {@link DAY_BEFORE_ORDER_WARNING_DAYS} days before the order
 * was created (QA T3-11: 01.01.2019 on an order of 08.12.2026). Warns only.
 */
export function dayFarBeforeOrder(day: string | null | undefined, orderCreatedOn: string | null | undefined): boolean {
  if (!day || !orderCreatedOn) return false;
  const stated = Date.parse(`${day}T00:00:00Z`);
  const created = Date.parse(`${orderCreatedOn}T00:00:00Z`);
  if (!Number.isFinite(stated) || !Number.isFinite(created)) return false;
  return created - stated > DAY_BEFORE_ORDER_WARNING_DAYS * 86_400_000;
}

/**
 * A catalogue service in the basket picker. The row and the invoice carry its
 * German name, so the Russian picker names both (QA T3-21: «Услуги
 * переводчика» was picked, «Dolmetscherbetreuung» stood in the row).
 */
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

/** Where a Concierge receipt of the order stands with the patient's billing. */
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

/** The amount as typed («1.234,56», «12,5», «80») → number, `null` when unreadable. */
export function parseBasketAmount(raw: string): number | null {
  const text = raw.trim().replace(/\s|€/g, "");
  if (!text) return null;
  if (!/^\d[\d.,]*$/.test(text)) return null;
  const normalized = text.includes(",") ? text.replace(/\./g, "").replace(",", ".") : text;
  const value = Number(normalized);
  return Number.isFinite(value) ? value : null;
}

/** Billed to the patient with a quantity no invoice bills yet. */
export function basketItemBillable(item: BilledState & Pick<BasketItem, "patient_billable">): boolean {
  return item.patient_billable && basketOpenQuantity(item) > 0;
}

/**
 * Whether a basket item can be removed via `DELETE /orders/{id}/basket/{lid}`:
 * manually added basket service or Kostenübernahme outlay with zero billed quantity.
 */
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

/** Items still open in column «Выполнено»: billable, with a quantity on no invoice, not moved. */
export function openBasketItems(items: readonly BasketItem[], moved: ReadonlySet<string>): BasketItem[] {
  return items.filter((item) => basketItemBillable(item) && !moved.has(item.id));
}

/** The draft line an item starts with when it moves into the invoice. */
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

/** Net / VAT / gross of the invoice column as the server will bill it. */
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

/**
 * The invoice request of the invoice column: an item an estimate line bills
 * goes as that line (`line_items`), every other one as a delivered service
 * outside the estimate (`order_services`); the note is the position comment.
 */
export function basketInvoiceSelection(
  lines: readonly InvoiceDraftLine[],
  quoteLines: readonly { source_order_leistung_id?: string | null }[],
) {
  const line_items: { line_index: number; quantity: string; comment?: string }[] = [];
  const order_services: { order_leistung_id: string; quantity: string; comment: string }[] = [];
  const concierge_service_ids: string[] = [];
  for (const line of lines) {
    if (line.source === "concierge_service") {
      concierge_service_ids.push(line.id);
      continue;
    }
    const quantity = requestQuantity(line.quantity);
    const comment = line.note.trim();
    const index = quoteLines.findIndex((quoteLine) => quoteLine.source_order_leistung_id === line.id);
    if (index >= 0) {
      line_items.push({ line_index: index, quantity, ...(comment ? { comment } : {}) });
    } else {
      order_services.push({ order_leistung_id: line.id, quantity, comment });
    }
  }
  return { line_items, order_services, concierge_service_ids };
}

/** The order's quote an invoice is created from: the newest one still invoiceable. */
export function invoiceableQuoteId(
  quotes: readonly { id: string; status: string; created_at?: string | null }[],
): string | null {
  const open = quotes
    .filter((quote) => !["rejected", "expired", "superseded", "cancelled"].includes(quote.status))
    .sort((a, b) => String(b.created_at ?? "").localeCompare(String(a.created_at ?? "")));
  return open[0]?.id ?? null;
}
