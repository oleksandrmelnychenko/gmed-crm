import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyLabel, moneyLineAmounts, parseDiscountPercent, parseMoneyInput, roundCents } from "@/lib/money";

function moneyNumber(value: string | number | null | undefined): number {
  const numeric = typeof value === "number" ? value : Number(String(value ?? "").trim());
  return Number.isFinite(numeric) ? numeric : 0;
}

export type OrderBudget = {
  order_id: string;
  currency: string;
  contract?: {
    source: "order_signature" | "quote";
    signed_at: string | null;
    document_id: string | null;
    quote_number: string | null;
    quotes: number;
    amendments: number;
  } | null;
  contract_own_services_net: string | null;
  contract_own_services_gross: string | null;
  planned_own_services_net: string;
  planned_own_services_gross: string;
  invoiced_own_services_net?: string;
  invoiced_own_services_gross?: string;
  invoiced_own_services_advance_gross?: string;
  remaining_net: string | null;
  remaining_gross: string | null;
  over_by_net: string | null;
  over_by_gross: string | null;
  free_visit_units?: number;
  visit_fee_net?: string | null;
  visit_fee_gross?: string | null;
  concierge_vat_rate: string;
};

export function fetchOrderBudget(orderId: string) {
  return apiFetch<OrderBudget>(`/orders/${orderId}/budget`);
}

export type OrderBudgetBasis = "planned" | "invoiced";

export type OrderBudgetState =
  | { kind: "unset" }
  | {
      kind: "ok" | "near" | "over";
      basis: OrderBudgetBasis;
      currency: string;
      contract: number;
      current: number;
      projected: number;
      remaining: number;
      overBy: number;
    };

export const ORDER_BUDGET_NEAR_SHARE = 0.9;

export function orderBudgetState(
  budget: OrderBudget,
  options: { basis?: OrderBudgetBasis; deltaGross?: number } = {},
): OrderBudgetState {
  if (budget.contract_own_services_gross == null) return { kind: "unset" };
  const basis = options.basis ?? "planned";
  const contract = moneyNumber(budget.contract_own_services_gross);
  const current = moneyNumber(
    basis === "invoiced" ? budget.invoiced_own_services_gross : budget.planned_own_services_gross,
  );
  const billed = Number.isFinite(options.deltaGross) ? options.deltaGross ?? 0 : 0;
  const openAdvance = basis === "invoiced"
    ? Math.max(0, moneyNumber(budget.invoiced_own_services_advance_gross))
    : 0;
  const delta = billed > 0 ? Math.max(0, roundCents(billed - openAdvance)) : billed;
  const projected = roundCents(current + delta);
  let remaining = roundCents(contract - projected);
  if (remaining < 0 && remaining >= -0.05) {
    const rawCurrentNet = basis === "invoiced" ? budget.invoiced_own_services_net : budget.planned_own_services_net;
    const netsKnown = budget.contract_own_services_net != null && rawCurrentNet != null;
    const netsAgree = delta === 0 && netsKnown
      && moneyNumber(rawCurrentNet) <= moneyNumber(budget.contract_own_services_net);
    if (netsAgree || (delta !== 0 && remaining >= -0.02)) remaining = 0;
  }
  const kind = remaining < 0 ? "over" : projected > contract * ORDER_BUDGET_NEAR_SHARE ? "near" : "ok";
  return {
    kind,
    basis,
    currency: budget.currency,
    contract,
    current,
    projected,
    remaining,
    overBy: remaining < 0 ? -remaining : 0,
  };
}

export function orderBudgetText(state: OrderBudgetState, lang: Lang): string {
  const de = lang === "de";
  if (state.kind === "unset") return de ? "Vertragssumme nicht festgelegt" : "Договорная сумма не задана";
  const money = (value: number) => formatMoneyLabel(value, state.currency);
  const used =
    state.basis === "invoiced" ? (de ? "abgerechnet" : "выставлено") : de ? "geplant" : "запланировано";
  const amount =
    state.projected !== state.current ? `${money(state.current)} → ${money(state.projected)}` : money(state.current);
  const rest =
    state.kind === "over"
      ? de
        ? `Überschreitung um ${money(state.overBy)}`
        : `Превышение на ${money(state.overBy)}`
      : de
        ? `Rest ${money(state.remaining)}`
        : `остаток ${money(state.remaining)}`;
  return `${de ? "Laut Vertrag" : "По договору"} ${money(state.contract)} · ${used} ${amount} · ${rest}`;
}

export function orderBudgetSourceText(budget: OrderBudget, lang: Lang): string | null {
  const contract = budget.contract;
  if (!contract) return null;
  const de = lang === "de";
  const date = contract.signed_at ? formatAppDate(contract.signed_at) : "";
  const base =
    contract.source === "quote"
      ? `${de ? "KV" : "Смета"} ${contract.quote_number ?? ""}`.trim()
      : de
        ? "Unterschriebener Auftrag"
        : "Подписанный заказ";
  const amendments = contract.amendments
    ? de
      ? ` + ${contract.amendments} Nachtrag/Nachträge`
      : ` + доп. соглашения: ${contract.amendments}`
    : "";
  return `${base}${date ? ` ${date}` : ""}${amendments}`;
}

export function plannedVisitsDeltaGross(budget: OrderBudget, visits: number): number {
  const fee = moneyNumber(budget.visit_fee_gross);
  if (!fee || visits <= 0) return 0;
  return roundCents(Math.max(0, visits - Math.max(0, budget.free_visit_units ?? 0)) * fee);
}

export function serviceLineDeltaGross(line: {
  quantity: string;
  unitPrice: string;
  vatRate: string;
  discountPercent?: string;
  isCostPassthrough?: boolean;
}): number {
  if (line.isCostPassthrough) return 0;
  const quantity = Number(line.quantity.replace(",", "."));
  const unitPrice = parseMoneyInput(line.unitPrice);
  const vatRate = Number(line.vatRate.replace(",", ".") || "0");
  const discount = parseDiscountPercent(line.discountPercent ?? "");
  if (![quantity, unitPrice, vatRate].every(Number.isFinite) || quantity <= 0 || unitPrice < 0 || discount === null) return 0;
  return moneyLineAmounts(quantity, unitPrice, vatRate, discount).gross;
}

export function ownServicesGrossOfSelection(
  lines: readonly { is_cost_passthrough?: boolean | null }[],
  selectedLineIndexes: readonly number[],
  lineGrossByIndex: Readonly<Record<number, number>> | readonly number[],
  overageGross = 0,
): number {
  const gross = selectedLineIndexes.reduce((sum, index) => {
    if (lines[index]?.is_cost_passthrough) return sum;
    const value = (lineGrossByIndex as Record<number, number>)[index];
    return sum + (Number.isFinite(value) ? value : 0);
  }, 0);
  return roundCents(gross + (Number.isFinite(overageGross) ? overageGross : 0));
}

export function conciergeSaleGross(budget: OrderBudget, net: number): number {
  if (!Number.isFinite(net) || net <= 0) return 0;
  const rate = moneyNumber(budget.concierge_vat_rate);
  return roundCents(net + roundCents((net * rate) / 100));
}

const CHANGED_EVENT = "gmed:order-budget-changed";

export function notifyOrderBudgetChanged(orderId: string) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent(CHANGED_EVENT, { detail: { orderId } }));
}

export function onOrderBudgetChanged(orderId: string, listener: () => void) {
  if (typeof window === "undefined") return () => {};
  const handler = (event: Event) => {
    const detail = (event as CustomEvent<{ orderId?: string }>).detail;
    if (!detail?.orderId || detail.orderId === orderId) listener();
  };
  window.addEventListener(CHANGED_EVENT, handler);
  return () => window.removeEventListener(CHANGED_EVENT, handler);
}
