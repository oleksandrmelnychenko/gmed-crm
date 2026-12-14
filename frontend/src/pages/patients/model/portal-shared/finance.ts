import {
  normalizePortalLang,
  portalText as selectPortalCopy,
  type PortalLang,
} from "@/lib/portal-i18n";
import type {
  PortalAccountStatement,
  PortalAccountStatementItem,
  PortalInvoiceItem,
  PortalInvoiceLineItem,
  PortalMollieStatus,
  PortalStatementPayerGroup,
} from "./types";

const CENT = 0.004;

function roundedAmount(value: number) {
  return Math.round(value * 100) / 100;
}

export function portalInvoiceLineFigures(
  line: Pick<PortalInvoiceLineItem, "quantity" | "unit_price" | "vat_rate" | "discount_percent" | "discount_amount">,
  labels: { quantity: string; unitPrice: string; discount: string; net: string; vat: string },
  formatCurrency: (value: string) => string,
): string[] {
  const present = (value: unknown) => value !== null && value !== undefined && String(value).trim() !== "";
  const numeric = (value: unknown) => Number(String(value).trim());
  const decimal = (value: unknown) => {
    const parsed = numeric(value);
    return Number.isFinite(parsed) ? String(parsed).replace(".", ",") : String(value).trim();
  };
  const discountPercent = present(line.discount_percent) ? numeric(line.discount_percent) : 0;
  const discountAmount = present(line.discount_amount) ? numeric(line.discount_amount) : 0;
  const discount =
    Number.isFinite(discountPercent) && discountPercent > 0
      ? Number.isFinite(discountAmount) && discountAmount > 0
        ? `${labels.discount} ${decimal(discountPercent)} %: −${formatCurrency(String(line.discount_amount).trim())} ${labels.net}`
        : `${labels.discount} ${decimal(discountPercent)} %`
      : null;
  return [
    present(line.quantity) ? `${labels.quantity} ${decimal(line.quantity)}` : null,
    present(line.unit_price) ? `${labels.unitPrice} ${formatCurrency(String(line.unit_price))}` : null,
    discount,
    present(line.vat_rate) ? `${labels.vat} ${decimal(line.vat_rate)} %` : null,
  ].filter((figure): figure is string => figure !== null);
}

export function portalStatementOpenAmount(item: PortalAccountStatementItem): {
  kind: "due" | "available";
  amount: string;
} {
  const open = item.invoice_balance_due ?? item.amount_due ?? "0";
  if (item.kind === "prepayment" && !(Number(open) > 0)) {
    return { kind: "available", amount: item.prepayment_available ?? "0" };
  }
  return { kind: "due", amount: open };
}

export function portalStatementSettled(item: PortalAccountStatementItem): {
  settled: number;
  overpayment: number;
} {
  const booked = Number(item.cash_paid ?? 0) + Number(item.prepayment_applied ?? 0);
  const payable = item.adjusted_amount_gross != null
    ? Number(item.adjusted_amount_gross)
    : Number(item.amount_gross ?? 0) - Number(item.credited_amount ?? 0);
  if (!(payable >= 0) || !Number.isFinite(booked)) {
    return { settled: roundedAmount(booked || 0), overpayment: 0 };
  }
  const overpayment = booked - payable > CENT ? booked - payable : 0;
  return { settled: roundedAmount(booked - overpayment), overpayment: roundedAmount(overpayment) };
}

export function portalInvoiceIsThirdParty(invoice: Pick<PortalInvoiceItem, "third_party_payer">): boolean {
  return invoice.third_party_payer === true;
}

export function portalInvoicePaidByRepresentative(
  invoice: Pick<PortalInvoiceItem, "third_party_payer" | "payer_is_representative">,
): boolean {
  return portalInvoiceIsThirdParty(invoice) && invoice.payer_is_representative === true;
}

export function portalInvoiceNeedsPaymentProof(
  invoice: Pick<PortalInvoiceItem, "status" | "last_payment_proof_at" | "third_party_payer">
    & Partial<Pick<PortalInvoiceItem, "amount_to_pay" | "balance_due">>,
): boolean {
  return (
    !["paid", "cancelled"].includes(invoice.status) &&
    !invoice.last_payment_proof_at &&
    !portalInvoiceIsThirdParty(invoice) &&
    !portalInvoiceNothingToPay(invoice)
  );
}

export function portalInvoiceHasStornoDocument(
  invoice: Pick<PortalInvoiceItem, "status" | "storno_document" | "has_storno_document">,
): boolean {
  if (invoice.status !== "cancelled") return false;
  if (invoice.storno_document !== undefined) return Boolean(invoice.storno_document);
  return invoice.has_storno_document === true;
}

export function portalInvoiceNeedsNoPaymentProof(
  invoice: Pick<PortalInvoiceItem, "status" | "display_status">
    & Partial<Pick<PortalInvoiceItem, "amount_to_pay" | "balance_due" | "third_party_payer">>,
): boolean {
  return ["paid", "cancelled", "credited"].includes(invoice.display_status ?? invoice.status)
    || ["paid", "cancelled"].includes(invoice.status)
    || portalInvoiceIsThirdParty(invoice)
    || portalInvoiceNothingToPay(invoice);
}

export function portalInvoiceShownStatus(
  invoice: { status: string; display_status?: string; amount_to_pay?: unknown; balance_due?: unknown },
): string {
  const status = invoice.display_status ?? invoice.status;
  return ["partially_paid", "sent", "overdue"].includes(status) && portalInvoiceNothingToPay(invoice)
    ? "paid"
    : status;
}

export function portalInvoiceNothingToPay(
  invoice: { status: string; amount_to_pay?: unknown; balance_due?: unknown },
): boolean {
  if (invoice.status === "draft") return false;
  const raw = invoice.amount_to_pay ?? invoice.balance_due;
  if (raw === undefined || raw === null || raw === "") return false;
  const due = Number(raw);
  return Number.isFinite(due) && Math.round(due * 100) <= 0;
}

export function portalThirdPartyPayerLabel(
  payer: string | null | undefined,
  settled: boolean,
  lang: PortalLang | string,
): string {
  const name = payer?.trim();
  const normalized = normalizePortalLang(lang, "ru");
  if (normalized === "de") {
    if (settled) return `Bezahlt von ${name || "einem Dritten"}`;
    return `Zahlt ${name || "ein Dritter"}`;
  }
  if (normalized === "en") {
    if (settled) return `Paid by ${name || "a third party"}`;
    return `Payable by ${name || "a third party"}`;
  }
  if (normalized === "es") {
    if (settled) return `Pagado por ${name || "un tercero"}`;
    return `Paga ${name || "un tercero"}`;
  }
  if (settled) return `Оплачено: ${name || "третье лицо"}`;
  return `Оплачивает ${name || "третье лицо"}`;
}

export function portalOwnOpenBalances(
  invoices: readonly (Pick<PortalInvoiceItem, "currency" | "status" | "balance_due" | "third_party_payer" | "portal_visibility">
    & Partial<Pick<PortalInvoiceItem, "amount_to_pay">>)[],
): Map<string, number> {
  const totals = new Map<string, number>();
  for (const invoice of invoices) {
    if (invoice.portal_visibility?.amounts_visible_to_patient === false) continue;
    if (invoice.status === "cancelled" || portalInvoiceIsThirdParty(invoice)) continue;
    const currency = invoice.currency ?? "EUR";
    const due = Math.max(0, Number(invoice.amount_to_pay ?? invoice.balance_due ?? 0));
    totals.set(currency, roundedAmount((totals.get(currency) ?? 0) + due));
  }
  return totals;
}

export function portalStatementSplit(items: readonly PortalAccountStatementItem[]): {
  own: PortalAccountStatementItem[];
  thirdParty: PortalStatementPayerGroup[];
} {
  const thirdPartyInvoices = new Map<string, string>();
  const representativeInvoices = new Set<string>();
  for (const item of items) {
    if (item.paid_by === "third_party") thirdPartyInvoices.set(item.id, item.recipient_name?.trim() ?? "");
    if (item.paid_by === "third_party" && item.paid_by_representative === true) representativeInvoices.add(item.id);
  }
  const own: PortalAccountStatementItem[] = [];
  const groups = new Map<string, PortalStatementPayerGroup>();
  for (const item of items) {
    const invoiceId = item.paid_by === "third_party" ? item.id : item.invoice_id ?? undefined;
    const payer = invoiceId ? thirdPartyInvoices.get(invoiceId) : undefined;
    if (payer === undefined || !invoiceId) {
      own.push(item);
      continue;
    }
    const representative = representativeInvoices.has(invoiceId);
    const key = `${representative ? "representative" : "payer"}:${payer}`;
    const group = groups.get(key) ?? { payer, items: [], due: 0, representative };
    group.items.push(item);
    if (item.paid_by === "third_party" && item.amounts_visible) {
      group.due = roundedAmount(group.due + Math.max(0, Number(portalStatementOpenAmount(item).amount) || 0));
    }
    groups.set(key, group);
  }
  return { own, thirdParty: [...groups.values()] };
}

export function portalStatementAvailableCredit(summary: Pick<PortalAccountStatement["summary"], "available_prepayment" | "credit_balance">): {
  advance: number;
  overpayment: number;
} {
  return {
    advance: roundedAmount(Math.max(0, Number(summary.available_prepayment ?? 0))),
    overpayment: roundedAmount(Math.max(0, Number(summary.credit_balance ?? 0))),
  };
}

export function portalMollieReturnNotice(
  status: PortalMollieStatus | string,
  lang: PortalLang | string,
  bookingProblem?: string | null,
): { tone: "success" | "info" | "error"; text: string } {
  const resolved = normalizePortalLang(lang, "ru");
  if (bookingProblem && bookingProblem !== "authorized_capture_required") {
    return {
      tone: "error",
      text: selectPortalCopy(resolved, {
        de: "Die Zahlung ist bei Mollie eingegangen, konnte dieser Rechnung jedoch nicht automatisch zugeordnet werden. Unsere Buchhaltung prüft den Vorgang.",
        ru: "Оплата прошла в Mollie, но не могла быть автоматически зачислена на этот счёт. Бухгалтерия проверит операцию.",
        en: "The payment was received by Mollie, but could not be matched to this invoice automatically. Our billing team will review it.",
        es: "El pago se recibió en Mollie, pero no pudo asignarse automáticamente a esta factura. Nuestro equipo de facturación lo revisará.",
      }),
    };
  }
  if (status === "paid") {
    return {
      tone: "success",
      text: selectPortalCopy(resolved, {
        de: "Zahlung erhalten. Vielen Dank!",
        ru: "Оплата получена. Спасибо!",
        en: "Payment received. Thank you!",
        es: "Pago recibido. ¡Muchas gracias!",
      }),
    };
  }
  if (status === "error") {
    return {
      tone: "error",
      text: selectPortalCopy(resolved, {
        de: "Der Zahlungsstatus konnte derzeit nicht abgerufen werden. Bitte aktualisieren Sie die Seite, um den Status erneut zu prüfen.",
        ru: "Не удалось проверить статус оплаты. Нажмите «Обновить», чтобы проверить статус повторно.",
        en: "The payment status could not be checked right now. Please refresh the page to check again.",
        es: "No se pudo comprobar el estado del pago en este momento. Actualice la página para comprobarlo de nuevo.",
      }),
    };
  }
  if (status === "canceled" || status === "expired" || status === "failed") {
    return {
      tone: "error",
      text: selectPortalCopy(resolved, {
        de: "Die Zahlung wurde nicht abgeschlossen.",
        ru: "Оплата не завершена.",
        en: "The payment was not completed.",
        es: "El pago no se completó.",
      }),
    };
  }
  return {
    tone: "info",
    text: selectPortalCopy(resolved, {
      de: "Die Zahlung wird noch bearbeitet. Der Status wird automatisch aktualisiert.",
      ru: "Оплата ещё обрабатывается. Статус обновится автоматически.",
      en: "The payment is still being processed. The status will update automatically.",
      es: "El pago aún se está procesando. El estado se actualizará automáticamente.",
    }),
  };
}
