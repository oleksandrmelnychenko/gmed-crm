import type {
  CompanyConciergeExpenseContext,
  CompanyConciergeExpenseItem,
  CompanyConciergeExpensePostPayload,
  CompanyConciergeExpensePaymentMethod,
  CompanyConciergeExpenseReviewRow,
  CompanyConciergeExpenseStatus,
  CompanyFinancialAccount,
} from "./types";

export type ExpenseReviewFilter = CompanyConciergeExpenseStatus | "all";

export type ExpensePostForm = {
  orderId: string;
  orderLeistungId: string;
  providerId: string;
  financialAccountId: string;
  paidOn: string;
  paymentMethod: CompanyConciergeExpensePaymentMethod;
  paymentReference: string;
};

export type ExpensePostValidationError =
  | "order_invalid"
  | "order_locked"
  | "order_service_invalid"
  | "order_service_required"
  | "order_service_locked"
  | "provider_required"
  | "paid_on_required"
  | "paid_on_invalid"
  | "financial_account_required"
  | "financial_account_invalid"
  | "payment_reference_required";

export type StableRequestIdEntry = {
  fingerprint: string;
  requestId: string;
};

export function filterConciergeExpenseQueue(
  rows: CompanyConciergeExpenseReviewRow[],
  status: ExpenseReviewFilter,
  query: string,
) {
  const needle = query.trim().toLocaleLowerCase();
  return rows.filter((row) => {
    if (status !== "all" && row.status !== status) return false;
    if (!needle) return true;
    return [
      row.vendor,
      row.service.patient_name,
      row.service.patient_pid,
      row.service.title,
      row.order_number,
      row.order_leistung_name,
      row.submitted_by.display_name,
    ].some((value) => value?.toLocaleLowerCase().includes(needle));
  });
}

export function eligibleExpenseOrders(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
) {
  return context.eligible_orders.filter((order) => (
    order.status !== "cancelled"
    && order.currency.toLocaleUpperCase() === expense.currency.toLocaleUpperCase()
    && (!expense.order_id || order.id === expense.order_id)
  ));
}

export function eligibleExpenseOrderServices(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
  orderId: string,
) {
  const serviceProviderId = context.task?.provider_id ?? context.service?.provider_id ?? null;
  const order = eligibleExpenseOrders(expense, context).find((candidate) => candidate.id === orderId);
  return (order?.leistungen ?? []).filter((service) => (
    (!expense.order_leistung_id || service.id === expense.order_leistung_id)
    && (!serviceProviderId || !service.provider_id || service.provider_id === serviceProviderId)
  ));
}

/** The reviewer names the partner when the task and the position have none. */
export function expensePartnerChoiceOpen(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
  orderServiceProviderId: string | null,
) {
  if (orderServiceProviderId) return false;
  const taskPartnerId = context.task?.provider_id ?? context.service?.provider_id;
  if (!taskPartnerId) {
    return expense.paid_by === "unpaid"
      || (expense.paid_by === "agency" && !expense.vendor?.trim());
  }
  // The task has a partner, but the unpaid receipt names another vendor.
  return expense.paid_by === "unpaid" && !expenseNamesTaskPartner(expense, context);
}

function expenseNamesTaskPartner(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
) {
  const taskPartnerId = context.task?.provider_id ?? context.service?.provider_id;
  const vendor = expense.vendor?.trim().toLocaleLowerCase() ?? "";
  const partner = (context.partners ?? []).find((candidate) => candidate.id === taskPartnerId);
  // An unknown partner (not in the list) is left to the server's own check.
  return !vendor || !partner || partner.name.trim().toLocaleLowerCase() === vendor;
}

/** The partners the reviewer may name: never the task's own for a foreign receipt. */
export function expensePartnerChoices(context: CompanyConciergeExpenseContext) {
  const taskPartnerId = context.task?.provider_id ?? context.service?.provider_id;
  return (context.partners ?? []).filter((partner) => partner.id !== taskPartnerId);
}

/** The partner whose name is the vendor on the receipt, if there is exactly one. */
export function proposedExpensePartnerId(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
) {
  const vendor = expense.vendor?.trim().toLocaleLowerCase();
  if (!vendor) return "";
  const matches = expensePartnerChoices(context)
    .filter((partner) => partner.name.trim().toLocaleLowerCase() === vendor);
  return matches.length === 1 ? matches[0].id : "";
}

export function validateExpensePostForm(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
  accounts: CompanyFinancialAccount[],
  form: ExpensePostForm,
  today: string,
): ExpensePostValidationError[] {
  const errors: ExpensePostValidationError[] = [];
  const order = eligibleExpenseOrders(expense, context).find((candidate) => candidate.id === form.orderId);
  if (form.orderId && !order) errors.push("order_invalid");
  if (expense.order_id && form.orderId !== expense.order_id) errors.push("order_locked");

  const orderService = eligibleExpenseOrderServices(expense, context, form.orderId)
    .find((candidate) => candidate.id === form.orderLeistungId);
  if (form.orderLeistungId && !orderService) errors.push("order_service_invalid");
  if (order && !form.orderLeistungId && order.leistungen.some((service) => service.is_cost_passthrough)) {
    errors.push("order_service_required");
  }
  if (expense.order_leistung_id && form.orderLeistungId !== expense.order_leistung_id) {
    errors.push("order_service_locked");
  }
  if (
    expensePartnerChoiceOpen(expense, context, orderService?.provider_id ?? null)
    && !expensePartnerChoices(context).some((partner) => partner.id === form.providerId)
  ) {
    errors.push("provider_required");
  }

  // A receipt the concierge paid himself is booked without a bank payment:
  // the bank moves with the payout, so there is no date or account to give.
  if (expense.paid_by === "agency" && !expense.paid_by_submitter) {
    if (!form.paidOn) errors.push("paid_on_required");
    else if (form.paidOn < expense.expense_date || form.paidOn > today) {
      errors.push("paid_on_invalid");
    }
    if (!form.financialAccountId) errors.push("financial_account_required");
    else {
      const account = accounts.find((candidate) => candidate.id === form.financialAccountId);
      if (
        !account
        || !account.is_active
        || account.currency.toLocaleUpperCase() !== expense.currency.toLocaleUpperCase()
        || (form.paidOn && account.opening_balance_on > form.paidOn)
      ) {
        errors.push("financial_account_invalid");
      }
    }
    if (!form.paymentReference.trim()) errors.push("payment_reference_required");
  }
  return [...new Set(errors)];
}

export function buildExpensePostPayload(
  expense: CompanyConciergeExpenseItem,
  form: ExpensePostForm,
  requestId: string,
): CompanyConciergeExpensePostPayload {
  const agency = expense.paid_by === "agency" && !expense.paid_by_submitter;
  return {
    request_id: requestId,
    order_id: form.orderId || null,
    order_leistung_id: form.orderLeistungId || null,
    provider_id: form.providerId || null,
    financial_account_id: agency ? form.financialAccountId || null : null,
    paid_on: agency ? form.paidOn || null : null,
    payment_method: agency ? form.paymentMethod : null,
    payment_reference: agency ? form.paymentReference.trim() || null : null,
  };
}

export function validateExpenseRejection(reason: string) {
  const length = [...reason.trim()].length;
  return length >= 1 && length <= 2000;
}

type CodeLabels = Record<string, [de: string, ru: string]>;

const EXTERNAL_INVOICE_STATUS_LABELS: CodeLabels = {
  expected: ["Erwartet", "Ожидается"],
  received: ["Zu prüfen", "На проверке"],
  approved: ["Zu zahlen", "К оплате"],
  overdue: ["Überfällig", "Просрочен"],
  paid: ["Bezahlt", "Оплачен"],
  cancelled: ["Storniert", "Сторнирован"],
};

const EXTERNAL_INVOICE_PAYER_LABELS: CodeLabels = {
  agency: ["GMED", "GMED"],
  patient: ["Patient", "Пациент"],
  unpaid: ["Noch nicht bezahlt", "Ещё не оплачено"],
};

const PROVIDER_SETTLEMENT_LABELS: CodeLabels = {
  paid: ["Bezahlt", "Оплачено"],
  partial: ["Teilweise bezahlt", "Частично оплачено"],
  unpaid: ["Offen", "Не оплачено"],
  paid_by_patient: ["Vom Patienten bezahlt", "Оплачено пациентом"],
};

export function externalInvoiceCodeLabel(
  kind: "status" | "paid_by" | "settlement_status",
  code: string | null | undefined,
  lang: string,
) {
  if (!code) return "—";
  const labels = kind === "status"
    ? EXTERNAL_INVOICE_STATUS_LABELS
    : kind === "paid_by"
      ? EXTERNAL_INVOICE_PAYER_LABELS
      : PROVIDER_SETTLEMENT_LABELS;
  const pair = Object.hasOwn(labels, code) ? labels[code] : undefined;
  if (!pair) return code;
  return lang === "de" ? pair[0] : pair[1];
}

export function proposedExpenseOrderId(
  expense: CompanyConciergeExpenseItem,
  context: CompanyConciergeExpenseContext,
) {
  if (expense.order_id) return expense.order_id;
  const eligible = eligibleExpenseOrders(expense, context);
  const mapped = context.mapped_order?.id;
  if (mapped) return eligible.some((order) => order.id === mapped) ? mapped : "";
  if (context.service) return "";
  const active = context.eligible_orders.filter((order) => order.status === "active");
  return active.length === 1 && eligible.some((order) => order.id === active[0].id) ? active[0].id : "";
}

export function unmappedTransitLines(
  context: CompanyConciergeExpenseContext,
  orderId: string,
  orderLeistungId: string,
) {
  if (!orderId) return [];
  const order = context.eligible_orders.find((candidate) => candidate.id === orderId);
  if (!order) return [];
  const transit = order.leistungen.filter((service) => service.is_cost_passthrough);
  if (transit.some((service) => service.id === orderLeistungId)) return [];
  return transit;
}

export function defaultExpenseAccount(
  accounts: CompanyFinancialAccount[],
  currency: string,
) {
  const normalized = currency.toLocaleUpperCase();
  const matching = accounts.filter((account) => (
    account.is_active && account.currency.toLocaleUpperCase() === normalized
  ));
  return matching.find((account) => account.is_default) ?? matching[0];
}

export function resolveStableRequestId(
  registry: Map<string, StableRequestIdEntry>,
  key: string,
  payload: unknown,
  generate: () => string,
) {
  const fingerprint = JSON.stringify(payload);
  const existing = registry.get(key);
  if (existing?.fingerprint === fingerprint) return existing.requestId;
  const requestId = generate();
  registry.set(key, { fingerprint, requestId });
  return requestId;
}
