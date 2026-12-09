/**
 * The final invoice bills what was actually delivered, not the estimate 1:1
 * (owner 2026-11-17): the server proposes the delivered quantity per estimate
 * line (`final_quantity`, «по смете» where the order records no delivery)
 * and the delivered services outside the estimate; staff may set any
 * quantity, 0 leaves the line out.
 */
import { moneyFinalLinePartAmounts, moneyLineAmounts, roundCents, toCents } from "@/lib/money";

import type { CreateForm, DeliveredOrderService, InvoiceLineItem, QuoteOption } from "./types";

/** One VAT category of a planned set-off. */
export type FinalPreviewRow = {
  kind: "taxed" | "zero_rated" | "passthrough";
  vat_rate: string;
  net: string;
  vat: string;
  gross: string;
};

/** `POST /quotes/{id}/final-preview`: the final invoice and the set-off its release makes. */
export type FinalInvoicePreview = {
  total_net: string;
  total_vat: string;
  total_gross: string;
  advances: {
    invoice_id: string;
    invoice_number: string | null;
    total_gross: string;
    paid_gross: string;
    available_gross: string;
    deduction_gross: string;
    deduction_rows: FinalPreviewRow[];
    /** Paid money no VAT category of the final takes: set off as a payment at the release (owner 2026-11-17). */
    rest_applied_gross?: string;
  }[];
  deducted_gross: string;
  rest_applied_gross?: string;
  /** What the patient is asked: after the deductions and the advance rests set off. */
  due_gross: string;
  /** The Leistungszeitraum the issued invoice prints for these lines. */
  service_period?: { from: string; to: string } | null;
  interim_invoices: { invoice_id: string; invoice_number: string | null; total_gross: string; status: string }[];
};

type FinalForm =Pick<CreateForm, "selectedLineIndexes" | "lineQuantities" | "orderServiceQuantities">;

function numberOf(value: unknown) {
  const number = Number(value ?? 0);
  return Number.isFinite(number) ? number : 0;
}

/** Decimal comma, up to two places, as on the invoice. */
export function formatQuantity(value: number) {
  return value.toLocaleString("de-DE", { maximumFractionDigits: 2 });
}

/** A proposed quantity for the form: empty for none, not a standing «0» (owner 2026-11-28). */
function proposedQuantity(value: unknown) {
  const number = numberOf(value);
  return number > 0 ? String(number) : "";
}

/** What the final invoice proposes: every estimate line with its delivered quantity and the services outside it. */
export function createFinalInvoiceSelection(
  lines: InvoiceLineItem[],
  extras: DeliveredOrderService[] = [],
) {
  const isCancelled = (line: InvoiceLineItem) =>
    Boolean(line.service_cancelled || line.interim_blocked === "service_cancelled");
  return {
    selectedLineIndexes: lines.flatMap((line, index) => (isCancelled(line) ? [] : [index])),
    lineQuantities: Object.fromEntries(lines.map((line, index) => [
      String(index),
      isCancelled(line) ? "" : proposedQuantity(line.final_quantity ?? line.remaining_quantity ?? line.quantity),
    ])),
    orderServiceQuantities: Object.fromEntries(extras.map((extra) => [
      extra.order_leistung_id,
      proposedQuantity(extra.quantity),
    ])),
  };
}

function quantityOf(values: Record<string, string> | undefined, key: string) {
  const raw = values?.[key];
  if (raw === undefined || raw.trim() === "") return 0;
  const number = Number(raw.replace(",", "."));
  return Number.isFinite(number) ? number : Number.NaN;
}

/** Quantity typed for an estimate line; 0 leaves it out. NaN when not a number. */
export function finalLineQuantity(form: FinalForm, index: number) {
  return quantityOf(form.lineQuantities, String(index));
}

export function finalServiceQuantity(form: FinalForm, serviceId: string) {
  return quantityOf(form.orderServiceQuantities, serviceId);
}

/** Amounts the line bills on the final invoice, as the server prices them. */
export function finalLineAmounts(line: InvoiceLineItem, quantity: number) {
  if (!(quantity > 0)) return { net: 0, vat: 0, gross: 0 };
  const billedKnown = line.invoiced_net !== undefined && line.invoiced_gross !== undefined;
  return moneyFinalLinePartAmounts({
    quantity,
    unitPriceNet: numberOf(line.unit_price),
    vatRatePercent: numberOf(line.vat_rate),
    discountPercent: numberOf(line.discount_percent),
    lineQuantity: numberOf(line.quantity),
    billedQuantity: numberOf(line.invoiced_quantity),
    lineNet: billedKnown ? numberOf(line.line_net) : Number.NaN,
    lineGross: billedKnown ? numberOf(line.line_gross) : Number.NaN,
    billedNet: numberOf(line.invoiced_net),
    billedGross: numberOf(line.invoiced_gross),
  });
}

export function finalServiceAmounts(service: DeliveredOrderService, quantity: number) {
  if (!(quantity > 0)) return { net: 0, vat: 0, gross: 0 };
  return moneyLineAmounts(quantity, numberOf(service.unit_price), numberOf(service.vat_rate), numberOf(service.discount_percent));
}

/**
 * Delivered services by where the final and interim dialogs show them: a
 * further delivery day of an estimate line (`quote_line_index`) under that
 * line, without «добавлено в ходе заказа»; a service outside the estimate at
 * the end, with it (owner 2026-12-09, QA T4-10).
 */
export function groupDeliveredServicesByLine(
  lineCount: number,
  services: DeliveredOrderService[],
) {
  const days = new Map<number, DeliveredOrderService[]>();
  const added: DeliveredOrderService[] = [];
  for (const service of services) {
    const index = service.quote_line_index;
    if (index != null && Number.isInteger(index) && index >= 0 && index < lineCount) {
      days.set(index, [...(days.get(index) ?? []), service]);
    } else {
      added.push(service);
    }
  }
  return { daysOf: (index: number) => days.get(index) ?? [], added };
}

/**
 * One estimate line against what is billed of it now: the estimate, the actual
 * quantity (already invoiced + this invoice + the delivery days of the line on
 * rows of their own) and the difference in quantity and gross. `ownActual` is
 * the line's own part, without those rows.
 */
export function finalLineComparison(
  line: InvoiceLineItem,
  index: number,
  form: FinalForm,
  extras: DeliveredOrderService[] = [],
) {
  const estimate = numberOf(line.quantity);
  const own = finalLineQuantity(form, index);
  // What earlier invoices billed and the order never delivered comes off
  // again when the line bills nothing more: eight hours paid ahead, five
  // worked, are five actual hours (owner 2026-11-29).
  const credited = own > 0 ? 0 : numberOf(line.not_delivered_credit_quantity);
  // «фактически» beside the line's own quantity: its rows of their own are
  // not counted there, or typing it in bills them twice (QA 2026-11-19,
  // B S2-2 / D S2-3).
  const ownActual = roundCents(numberOf(line.invoiced_quantity) + (Number.isFinite(own) ? own : 0) - credited);
  // Every delivery day of the line counts against its estimate: 2 h + 1 h of
  // 3 h estimated is the estimate, not «меньше сметы» (owner 2026-12-09, QA
  // T4-10). Services outside the estimate (no line) are not counted.
  const days = extras
    .filter((extra) => extra.quote_line_index === index)
    .reduce((sum, extra) => {
      const quantity = finalServiceQuantity(form, extra.order_leistung_id);
      return sum + (Number.isFinite(quantity) && quantity > 0 ? quantity : 0);
    }, 0);
  const actual = roundCents(ownActual + days);
  const difference = roundCents(actual - estimate);
  // The difference priced as one line (VAT on its net), as the invoice prices
  // a line: −2,5 h is −254,36, not 2,5 × a rounded unit gross (QA 2026-11-19).
  const differenceLineGross = moneyLineAmounts(Math.abs(difference), numberOf(line.unit_price), numberOf(line.vat_rate), numberOf(line.discount_percent)).gross;
  const sign = difference < 0 ? -1 : 1;
  return {
    estimate,
    actual,
    ownActual,
    difference,
    differenceGross: sign * differenceLineGross,
    recorded: line.delivery_basis !== "estimate",
    notDelivered: actual <= 0,
    aboveEstimate: toCents(actual) > toCents(estimate),
  };
}

/** Net, VAT and gross of the final invoice: estimate lines and services outside the estimate. */
export function finalInvoiceTotals(
  lines: InvoiceLineItem[],
  form: FinalForm,
  extras: DeliveredOrderService[] = [],
) {
  const totals = { net: 0, vat: 0, gross: 0, lineGrossByIndex: {} as Record<number, number>, serviceGrossById: {} as Record<string, number> };
  const add = (amounts: { net: number; vat: number; gross: number }) => {
    totals.net = roundCents(totals.net + amounts.net);
    totals.vat = roundCents(totals.vat + amounts.vat);
    totals.gross = roundCents(totals.gross + amounts.gross);
  };
  lines.forEach((line, index) => {
    const quantity = finalLineQuantity(form, index);
    const amounts = finalLineAmounts(line, quantity);
    // A quantity billed before and never delivered is credited back when the
    // line bills nothing more (server `not_delivered_credit_line`, QA3 C S1-1).
    const creditGross = numberOf(line.not_delivered_credit_gross);
    if (!(quantity > 0) && creditGross > 0) {
      const creditNet = numberOf(line.not_delivered_credit_net);
      amounts.net = roundCents(amounts.net - creditNet);
      amounts.vat = roundCents(amounts.vat - (creditGross - creditNet));
      amounts.gross = roundCents(amounts.gross - creditGross);
    }
    totals.lineGrossByIndex[index] = amounts.gross;
    add(amounts);
  });
  for (const extra of extras) {
    const amounts = finalServiceAmounts(extra, finalServiceQuantity(form, extra.order_leistung_id));
    totals.serviceGrossById[extra.order_leistung_id] = amounts.gross;
    add(amounts);
  }
  return totals;
}

/** Gross of the own services outside the estimate the final bills (pass-through costs left out, as the contract budget counts). */
export function finalOwnExtrasGross(form: FinalForm, extras: DeliveredOrderService[] = []) {
  return roundCents(extras
    .filter((extra) => !extra.is_cost_passthrough)
    .reduce((sum, extra) => sum + finalServiceAmounts(extra, finalServiceQuantity(form, extra.order_leistung_id)).gross, 0));
}

/**
 * «по смете X € · фактически Y €»: the estimate gross against what the
 * quote's invoices bill of it before plus this final invoice.
 */
export function finalInvoiceSummary(
  quote: Pick<QuoteOption, "line_items"> | null | undefined,
  form: FinalForm,
  extras: DeliveredOrderService[] = [],
) {
  const lines = quote?.line_items ?? [];
  const estimate = roundCents(lines.reduce((sum, line) => sum + numberOf(line.line_gross), 0));
  const billedBefore = roundCents(lines.reduce((sum, line) => sum + numberOf(line.invoiced_gross), 0));
  const actual = roundCents(billedBefore + finalInvoiceTotals(lines, form, extras).gross);
  return { estimate, actual, difference: roundCents(actual - estimate) };
}

/** Every quantity is a number of at least 0, no cancelled service is billed, and the invoice bills something. */
export function isFinalSelectionValid(
  lines: InvoiceLineItem[],
  form: FinalForm,
  extras: DeliveredOrderService[] = [],
) {
  if (
    lines.some(
      (line, index) =>
        (line.service_cancelled || line.interim_blocked === "service_cancelled") &&
        finalLineQuantity(form, index) > 0,
    )
  ) {
    return false;
  }
  const quantities = [
    ...lines.map((_, index) => finalLineQuantity(form, index)),
    ...extras.map((extra) => finalServiceQuantity(form, extra.order_leistung_id)),
  ];
  return quantities.every((quantity) => Number.isFinite(quantity) && quantity >= 0)
    && quantities.some((quantity) => quantity > 0);
}

/** The services outside the estimate as the API takes them (quantity above 0). */
export function finalOrderServicesPayload(
  form: FinalForm & Pick<CreateForm, "orderServiceComments">,
  extras: DeliveredOrderService[] = [],
) {
  return extras.flatMap((extra) => {
    const quantity = finalServiceQuantity(form, extra.order_leistung_id);
    const comment = (form.orderServiceComments?.[extra.order_leistung_id] ?? "").trim();
    return quantity > 0 ? [{ order_leistung_id: extra.order_leistung_id, quantity, ...(comment ? { comment } : {}) }] : [];
  });
}

/** «+2 ч · +142,80 €», «−1 ч · −71,40 €». */
export function formatFinalDifference(
  difference: number,
  differenceGross: number,
  quantityText: (value: string) => string,
  money: (value: number) => string,
) {
  const sign = difference > 0 ? "+" : "−";
  const amountSign = differenceGross > 0 ? "+" : "−";
  return `${sign}${quantityText(formatQuantity(Math.abs(difference)))} · ${amountSign}${money(Math.abs(differenceGross))}`;
}
