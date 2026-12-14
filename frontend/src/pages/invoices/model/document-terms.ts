import { cachedNumberFormat } from "@/lib/intl-cache";
import { normalizeMoneyInput, parseMoneyInput, roundCents, sameCents } from "@/lib/money";

import { INVOICE_PAYMENT_METHODS } from "./payment-correction";

export type ReceivedPaymentForm = {
  enabled: boolean;
  receivedOn: string;
  amount: string;
  method: string;
};

export type ServicePeriodForm = {
  from: string;
  to: string;
};

export type ReceivedPaymentPayload = {
  received_on: string;
  amount_gross: string | null;
  payment_method: string;
};

export type ServicePeriodPayload = { from: string | null; to: string };

export const blankReceivedPayment = (): ReceivedPaymentForm => ({
  enabled: false,
  receivedOn: "",
  amount: "",
  method: "bank_transfer",
});

export function receivedPaymentFormFrom(payload: ReceivedPaymentPayload | null | undefined): ReceivedPaymentForm {
  if (!payload) return blankReceivedPayment();
  const amount = payload.amount_gross == null ? Number.NaN : Number(payload.amount_gross);
  return {
    enabled: true,
    receivedOn: payload.received_on,
    amount: Number.isFinite(amount) ? formatMoneyInput(amount) : "",
    method: payload.payment_method,
  };
}

export function formatMoneyInput(amount: number): string {
  return cachedNumberFormat("de-DE", { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(amount);
}

export type ReceivedPaymentProblem = "missing_date" | "future_date" | "invalid_amount" | "invalid_method";

export function receivedAmount(form: ReceivedPaymentForm, dueGross: number): number {
  if (form.amount.trim() === "") return roundCents(dueGross);
  return parseMoneyInput(form.amount);
}

export function receivedPaymentProblem(
  form: ReceivedPaymentForm,
  dueGross: number,
  today: string,
): ReceivedPaymentProblem | null {
  if (!form.enabled) return null;
  if (!form.receivedOn) return "missing_date";
  if (form.receivedOn > today) return "future_date";
  if (form.amount.trim() === "") return (INVOICE_PAYMENT_METHODS as readonly string[]).includes(form.method) ? null : "invalid_method";
  const amount = receivedAmount(form, dueGross);
  if (!Number.isFinite(amount) || amount <= 0 || !sameCents(amount, roundCents(amount))) return "invalid_amount";
  if (!(INVOICE_PAYMENT_METHODS as readonly string[]).includes(form.method)) return "invalid_method";
  return null;
}

export function receivedPaymentExcess(form: ReceivedPaymentForm, dueGross: number | null): number {
  if (!form.enabled || form.amount.trim() === "" || dueGross == null || !Number.isFinite(dueGross)) return 0;
  const amount = parseMoneyInput(form.amount);
  if (!Number.isFinite(amount)) return 0;
  return Math.max(0, roundCents(amount - roundCents(dueGross)));
}

export function receivedPaymentPayload(form: ReceivedPaymentForm): ReceivedPaymentPayload | null {
  if (!form.enabled) return null;
  return {
    received_on: form.receivedOn,
    amount_gross: form.amount.trim() === "" ? null : normalizeMoneyInput(form.amount) ?? form.amount,
    payment_method: form.method,
  };
}

export function receivedPaymentIsPartial(form: ReceivedPaymentForm, dueGross: number): boolean {
  if (!form.enabled) return false;
  const amount = receivedAmount(form, dueGross);
  return Number.isFinite(amount) && roundCents(amount) < roundCents(dueGross);
}

export function servicePeriodProblem(form: ServicePeriodForm): "missing_end" | "end_before_start" | null {
  if (!form.from && !form.to) return null;
  if (!form.to) return "missing_end";
  if (form.from && form.from > form.to) return "end_before_start";
  return null;
}

export function servicePeriodPayload(form: ServicePeriodForm, defaults: ServicePeriodForm): ServicePeriodPayload | null {
  if (!form.to || servicePeriodProblem(form)) return null;
  if (form.from === defaults.from && form.to === defaults.to) return null;
  return { from: form.from || null, to: form.to };
}

export function samePeriod(left: ServicePeriodForm, right: ServicePeriodForm): boolean {
  return left.from === right.from && left.to === right.to;
}

export function sameReceivedPayment(left: ReceivedPaymentForm, right: ReceivedPaymentForm): boolean {
  if (!left.enabled || !right.enabled) return left.enabled === right.enabled;
  const leftOpen = left.amount.trim() === "";
  const rightOpen = right.amount.trim() === "";
  return (
    left.receivedOn === right.receivedOn &&
    left.method === right.method &&
    leftOpen === rightOpen &&
    (leftOpen || sameCents(parseMoneyInput(left.amount), parseMoneyInput(right.amount)))
  );
}

export function receivedPaymentProblemText(problem: ReceivedPaymentProblem, de: boolean): string {
  switch (problem) {
    case "missing_date":
      return de ? "Eingangsdatum der Zahlung angeben." : "Укажите дату поступления оплаты.";
    case "future_date":
      return de ? "Das Eingangsdatum darf nicht in der Zukunft liegen." : "Дата поступления не может быть в будущем.";
    case "invalid_amount":
      return de ? "Betrag der Zahlung prüfen." : "Проверьте сумму оплаты.";
    case "invalid_method":
      return de ? "Zahlungsart wählen." : "Выберите способ оплаты.";
  }
}

export function receivedPaymentExcessText(due: string, excessText: string, de: boolean): string {
  return de
    ? `Mehr als der offene Betrag (${due}): ${excessText} werden Guthaben des Patienten.`
    : `Больше суммы к оплате (${due}): ${excessText} станут переплатой пациента.`;
}

export function servicePeriodProblemText(problem: "missing_end" | "end_before_start", de: boolean): string {
  return problem === "missing_end"
    ? (de ? "Ende des Leistungszeitraums angeben." : "Укажите конец периода услуг.")
    : (de ? "Das Ende liegt vor dem Beginn." : "Конец периода раньше начала.");
}

export function paymentMethodLabel(method: string, de: boolean): string {
  const labels: Record<string, [string, string]> = {
    bank_transfer: ["Überweisung", "Банковский перевод"],
    card: ["Karte", "Карта"],
    cash: ["Bar", "Наличные"],
    direct_debit: ["Lastschrift", "Прямое списание"],
    cheque: ["Scheck", "Чек"],
    other: ["Sonstige", "Другое"],
  };
  const label = labels[method];
  return label ? label[de ? 0 : 1] : method;
}

export function quotePeriodDefaults(
  quote: { order_period_from?: string | null; order_period_to?: string | null } | null | undefined,
): ServicePeriodForm {
  return { from: quote?.order_period_from ?? "", to: quote?.order_period_to ?? "" };
}

export type PeriodSuggestion = { kind: "programme" | "visits"; edge: "from" | "to"; date: string };

export function periodSuggestions(
  quote: {
    order_programme_from?: string | null;
    order_programme_to?: string | null;
    order_visits_from?: string | null;
    order_visits_to?: string | null;
  } | null | undefined,
  edge: "from" | "to",
): PeriodSuggestion[] {
  const programme = edge === "from" ? quote?.order_programme_from : quote?.order_programme_to;
  const visit = edge === "from" ? quote?.order_visits_from : quote?.order_visits_to;
  const suggestions: PeriodSuggestion[] = [];
  if (programme) suggestions.push({ kind: "programme", edge, date: programme });
  if (visit && visit !== programme) suggestions.push({ kind: "visits", edge, date: visit });
  return suggestions;
}

export function periodSuggestionLabel(suggestion: PeriodSuggestion, de: boolean): string {
  if (suggestion.kind === "programme") {
    return suggestion.edge === "from"
      ? (de ? "Programmbeginn" : "Начало программы")
      : (de ? "Programmende" : "Окончание программы");
  }
  return suggestion.edge === "from"
    ? (de ? "Erster Termin" : "Первый приём")
    : (de ? "Letzter Termin" : "Последний приём");
}

export type DocumentTermsBody = { payment_received?: ReceivedPaymentPayload; service_period?: ServicePeriodPayload };

export function createDocumentTermsPayload(
  form: { receivedPayment: ReceivedPaymentForm; servicePeriod: ServicePeriodForm | null },
): DocumentTermsBody {
  const body: DocumentTermsBody = {};
  const received = receivedPaymentPayload(form.receivedPayment);
  if (received) body.payment_received = received;
  const period = form.servicePeriod ? servicePeriodPayload(form.servicePeriod, { from: "", to: "" }) : null;
  if (period) body.service_period = period;
  return body;
}
