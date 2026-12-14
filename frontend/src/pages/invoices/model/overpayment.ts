import { moneyInputText, parseMoneyInput, roundCents, toCents } from "@/lib/money";

export type InvoiceCreditTransfer = {
  id: string;
  direction: "in" | "out";
  source_invoice_id: string;
  source_invoice_number: string;
  target_invoice_id: string;
  target_invoice_number: string;
  amount_gross: string;
  currency: string;
  transferred_on: string;
  note: string | null;
  created_by_name: string;
  created_at: string;
  is_reversed: boolean;
};

export type InvoiceCreditTransferTarget = {
  invoice_id: string;
  invoice_number: string;
  invoice_type: string;
  order_number: string | null;
  balance_due: string;
  recipient_name?: string | null;
  same_recipient?: boolean;
};

function text(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

export function creditTransferTargets(targets: readonly InvoiceCreditTransferTarget[] | undefined): InvoiceCreditTransferTarget[] {
  return (targets ?? []).filter((target) => target.same_recipient !== false);
}

export function creditTransferTargetLabel(
  target: InvoiceCreditTransferTarget,
  template: string,
  lang: string,
  money: (value: unknown) => string,
): string {
  const base = template
    .replace("{number}", target.invoice_number)
    .replace("{order}", target.order_number ?? "—")
    .replace("{amount}", money(target.balance_due));
  const recipient = text(target.recipient_name);
  if (!recipient) return base;
  const other = target.same_recipient === false
    ? lang === "de" ? " (anderer Empfänger)" : " (другой получатель)"
    : "";
  return `${base} · ${lang === "de" ? "Empfänger" : "получатель"}: ${recipient}${other}`;
}

export function creditablePrepayments<T extends { same_recipient?: boolean }>(advances: readonly T[] | undefined): T[] {
  return (advances ?? []).filter((advance) => advance.same_recipient !== false);
}

export const CREDIT_TRANSFER_METHOD = "credit_transfer";

function amount(value: unknown): number {
  return parseMoneyInput(String(value ?? ""));
}

export function paymentOverpayment(receipt: unknown, balanceDue: unknown): number {
  const paid = amount(receipt);
  const open = amount(balanceDue);
  if (!Number.isFinite(paid) || paid <= 0) return 0;
  const excess = roundCents(paid - (Number.isFinite(open) ? Math.max(open, 0) : 0));
  return toCents(excess) > 0 ? excess : 0;
}

export function overpaymentConfirmed(acceptedFor: string | null, typed: string): boolean {
  if (acceptedFor === null) return false;
  const accepted = amount(acceptedFor);
  const current = amount(typed);
  return Number.isFinite(accepted) && Number.isFinite(current) && toCents(accepted) === toCents(current);
}

export function creditTransferDefaultAmount(credit: unknown, targetBalance: unknown): string {
  const available = Math.min(amount(credit), amount(targetBalance));
  return Number.isFinite(available) && available > 0 ? moneyInputText(roundCents(available)) : "";
}

export function creditTransferDefaultsKey(
  credit: unknown,
  targets: readonly InvoiceCreditTransferTarget[],
): string {
  return [String(credit ?? ""), ...targets.map((target) => `${target.invoice_id}:${target.balance_due}`)].join("|");
}

export type CreditTransferProblem = "invalid_amount" | "exceeds_credit" | "exceeds_target" | "no_target";

export function creditTransferProblem(
  transfer: unknown,
  credit: unknown,
  targetBalance: unknown,
): CreditTransferProblem | null {
  if (!Number.isFinite(amount(targetBalance))) return "no_target";
  const value = amount(transfer);
  if (!Number.isFinite(value) || toCents(value) <= 0) return "invalid_amount";
  if (toCents(value) > toCents(amount(credit))) return "exceeds_credit";
  if (toCents(value) > toCents(amount(targetBalance))) return "exceeds_target";
  return null;
}
