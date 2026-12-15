export type DoubleBillingOrder = {
  id: string;
  order_number: string;
  services: Array<{ id: string; status: string; is_cost_passthrough?: boolean; name?: string | null }>;
};

export type DoubleBillingExpense = {
  id: string;
  external_invoice_number: string;
  proposed_order_id?: string | null;
  source_order_id: string | null;
  allocated_receivable_gross: string;
  order_service_billed?: boolean;
};

export type DoubleBillingQuoteLine = {
  description: string;
  is_cost_passthrough: boolean;
};

export function expenseOrderId(expense: DoubleBillingExpense) {
  return expense.proposed_order_id ?? expense.source_order_id ?? null;
}

export function orderTransitLines(order: DoubleBillingOrder | null | undefined) {
  return (order?.services ?? []).filter((service) => service.is_cost_passthrough && service.status !== "cancelled");
}

export function rebilledOrderExpenses<E extends DoubleBillingExpense>(
  orderId: string,
  expenses: E[],
  selectedExpenseIds: string[],
) {
  if (!orderId) return [];
  const selectedExpenseIdSet = new Set(selectedExpenseIds);
  return expenses.filter((expense) => (
    !expense.order_service_billed
    && expenseOrderId(expense) === orderId
    && (Number(expense.allocated_receivable_gross || 0) > 0 || selectedExpenseIdSet.has(expense.id))
  ));
}

export function doubleBillingWarnings<O extends DoubleBillingOrder, E extends DoubleBillingExpense>(input: {
  orders: O[];
  ordersById?: ReadonlyMap<string, O>;
  expenses: E[];
  selectedExpenseIds: string[];
  orderId: string;
  selectedQuoteLines: DoubleBillingQuoteLine[];
}) {
  const selectedExpenseIdSet = new Set(input.selectedExpenseIds);
  let ordersById = input.ordersById;
  if (!ordersById) {
    const map = new Map<string, O>();
    for (const candidate of input.orders) {
      if (!map.has(candidate.id)) map.set(candidate.id, candidate);
    }
    ordersById = map;
  }
  const checkedOrderIds = new Set<string>();
  const transitByOrder = new Map<string, { order: O; names: string[] }>();
  for (const expense of input.expenses) {
    if (!selectedExpenseIdSet.has(expense.id)) continue;
    const orderId = expenseOrderId(expense) ?? input.orderId;
    if (!orderId || checkedOrderIds.has(orderId)) continue;
    checkedOrderIds.add(orderId);
    const order = ordersById.get(orderId);
    if (!order) continue;
    const transit = orderTransitLines(order);
    if (transit.length) {
      transitByOrder.set(order.id, {
        order,
        names: transit.map((line) => line.name?.trim() || order.order_number),
      });
    }
  }
  const transitQuoteLines = input.selectedQuoteLines.filter((line) => line.is_cost_passthrough);
  const rebilled = transitQuoteLines.length
    ? rebilledOrderExpenses(input.orderId, input.expenses, input.selectedExpenseIds)
    : [];
  return {
    transitForSelectedExpenses: [...transitByOrder.values()],
    rebilledForTransitLines: rebilled.length
      ? { lines: transitQuoteLines.map((line) => line.description), expenses: rebilled }
      : null,
  };
}

type OrderCurrencyCacheEntry = {
  length: number;
  byOrderCurrency: Map<string, { id: string; currency: string }>;
};

const proposedOrderLookupCache = new WeakMap<
  readonly { id: string; currency: string }[],
  OrderCurrencyCacheEntry
>();

function getOrderCurrencyMap<T extends { id: string; currency: string }>(
  orders: readonly T[],
): Map<string, T> {
  const cached = proposedOrderLookupCache.get(orders);
  if (cached && cached.length === orders.length) {
    return cached.byOrderCurrency as Map<string, T>;
  }
  const byOrderCurrency = new Map<string, T>();
  for (const order of orders) {
    const key = `${order.id}\u0000${order.currency}`;
    if (!byOrderCurrency.has(key)) {
      byOrderCurrency.set(key, order);
    }
  }
  proposedOrderLookupCache.set(orders, {
    length: orders.length,
    byOrderCurrency,
  });
  return byOrderCurrency;
}

export function proposedOrderForExpense<T extends { id: string; currency: string }>(
  expense: DoubleBillingExpense & { currency: string },
  orders: readonly T[] | ReadonlyMap<string, T>,
): T | null {
  const orderId = expenseOrderId(expense);
  if (!orderId) return null;
  if (orders instanceof Map) {
    const match = orders.get(orderId);
    return match && match.currency === expense.currency ? match : null;
  }
  return getOrderCurrencyMap(orders as readonly T[]).get(`${orderId}\u0000${expense.currency}`) ?? null;
}

export type RebilledReceipt = DoubleBillingExpense & {
  latest_patient_invoice_number?: string | null;
};

export function rebilledReceiptLabels(expenses: RebilledReceipt[]) {
  return [...new Set(expenses.map((expense) => (
    expense.latest_patient_invoice_number?.trim() || expense.external_invoice_number
  )).filter(Boolean))];
}

export function transitLineRebilledWarning(
  lang: string,
  lineNames: string[],
  expenses: RebilledReceipt[],
) {
  const receipts = rebilledReceiptLabels(expenses);
  if (!receipts.length) return null;
  const lines = lineNames.map((name) => name.trim()).filter(Boolean).join(", ");
  if (lang === "de") {
    return `Belege dieses Auftrags wurden dem Patienten bereits weiterberechnet (${receipts.join(", ")}). `
      + `Concierge-Kosten werden über die Belege berechnet; eine Durchlaufposition${lines ? ` (${lines})` : ""} gilt nur für einen vorab bekannten Preis. `
      + "Prüfen, dass der Patient dieselben Kosten nicht doppelt zahlt.";
  }
  return `Расходы этого заказа уже перевыставлены пациенту по чекам (${receipts.join(", ")}). `
    + `Расходы Concierge выставляются через перевыставление чеков; транзитная позиция${lines ? ` (${lines})` : ""} — только для заранее известной цены. `
    + "Проверьте, что пациент не оплатит одни и те же расходы дважды.";
}
