import { moneyInputText, parseMoneyInput, roundCents, toCents } from "@/lib/money";

export type OrderPrepaymentTerms = {
  prepayment_required: boolean;
  prepayment_amount: string;
  prepayment_due_at: string | null;
};

export type OrderPrepaymentError = "amount_required" | "amount_exceeds_total";

export function blankOrderPrepaymentTerms(): OrderPrepaymentTerms {
  return { prepayment_required: false, prepayment_amount: "", prepayment_due_at: null };
}

function prepaymentAmount(value: string): number | null {
  const amount = parseMoneyInput(value);
  return toCents(amount) > 0 ? roundCents(amount) : null;
}

export function orderPrepaymentError(
  terms: OrderPrepaymentTerms,
  total: number | null,
): OrderPrepaymentError | null {
  if (!terms.prepayment_required) return null;
  const amount = prepaymentAmount(terms.prepayment_amount);
  if (amount === null) return "amount_required";
  if (total !== null && toCents(amount) > toCents(total)) return "amount_exceeds_total";
  return null;
}

export function orderPrepaymentErrorMessage(error: OrderPrepaymentError, lang: "de" | "ru") {
  if (error === "amount_exceeds_total") {
    return lang === "de"
      ? "Die Vorauszahlung darf die Auftragssumme nicht übersteigen."
      : "Предоплата не может превышать сумму заказа.";
  }
  return lang === "de"
    ? "Bitte geben Sie die Vorauszahlung als positiven Betrag an."
    : "Укажите сумму предоплаты больше нуля.";
}

export function orderPrepaymentTerms(order: {
  prepayment_required?: boolean;
  prepayment_amount?: unknown;
  prepayment_due_at?: string | null;
}): OrderPrepaymentTerms {
  return {
    prepayment_required: Boolean(order.prepayment_required),
    prepayment_amount: order.prepayment_amount == null ? "" : moneyInputText(order.prepayment_amount),
    prepayment_due_at: order.prepayment_due_at ?? null,
  };
}

export function orderPrepaymentUpdate(terms: OrderPrepaymentTerms) {
  const amount = prepaymentAmount(terms.prepayment_amount);
  if (!terms.prepayment_required || amount === null) return { prepayment_required: false };
  return {
    prepayment_required: true,
    prepayment_amount: amount.toFixed(2),
    prepayment_due_at: terms.prepayment_due_at ?? "",
  };
}

export function orderPrepaymentPayload(terms: OrderPrepaymentTerms) {
  const amount = prepaymentAmount(terms.prepayment_amount);
  if (!terms.prepayment_required || amount === null) return {};
  return {
    prepayment_required: true,
    prepayment_amount: amount.toFixed(2),
    ...(terms.prepayment_due_at ? { prepayment_due_at: terms.prepayment_due_at } : {}),
  };
}

export function orderNotYetBilledGross(
  orderTotal: unknown,
  billedGross: string | undefined,
  finalInvoiceIssued = false,
  billedOutsideOrderTotal = 0,
) {
  if (finalInvoiceIssued) return 0;
  const billedOnTotal = Number(billedGross ?? 0) - (Number.isFinite(billedOutsideOrderTotal) ? billedOutsideOrderTotal : 0);
  const rest = Number(orderTotal ?? 0) - billedOnTotal;
  return Number.isFinite(rest) && rest >= 0.005 ? Math.round(rest * 100) / 100 : 0;
}

export function billedOutsideOrderTotalGross(
  services: ReadonlyArray<{ planned_revenue_gross: string | null; actual_revenue_gross: string }> | null | undefined,
): number {
  const cents = (services ?? [])
    .filter((service) => service.planned_revenue_gross === null)
    .reduce((sum, service) => {
      const amount = Number(service.actual_revenue_gross ?? 0);
      return Number.isFinite(amount) ? sum + toCents(amount) : sum;
    }, 0);
  return cents / 100;
}
