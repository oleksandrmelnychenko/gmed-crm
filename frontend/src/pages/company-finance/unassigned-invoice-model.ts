import { moneyInputProblem, parseMoneyInput, type MoneyInputProblem } from "@/lib/money";

import type { CompanyProviderLiability } from "./types";

/**
 * A supplier invoice without an order (company cost, or a patient cost not
 * assigned to an order yet) can be corrected or cancelled by CEO and billing
 * while it is unpaid and not cancelled (owner decision 2026-09-28).
 */
export function canCorrectUnassignedInvoice(
  liability: Pick<CompanyProviderLiability, "order_id" | "paid_by" | "company_paid_gross" | "status">,
) {
  return (
    !liability.order_id &&
    liability.paid_by === "unpaid" &&
    Number(liability.company_paid_gross) <= 0 &&
    ["expected", "received", "approved", "overdue"].includes(liability.status)
  );
}

export type UnassignedInvoiceAmountValidation =
  | { kind: "empty" }
  | { kind: "partial" }
  | { kind: "invalid"; problem: MoneyInputProblem }
  | { kind: "valid"; net: number; vat: number; gross: number };

/**
 * Validates the three optional correction amount inputs strictly so invalid
 * strings never turn into `NaN` (which `JSON.stringify` serializes as `null`).
 */
export function validateUnassignedInvoiceAmounts(
  netInput: string,
  vatInput: string,
  grossInput: string,
): UnassignedInvoiceAmountValidation {
  const inputs = [netInput, vatInput, grossInput];
  if (!inputs.some((value) => value.trim() !== "")) {
    return { kind: "empty" };
  }
  for (const input of inputs) {
    const problem = moneyInputProblem(input, { allowZero: true });
    if (problem) {
      return { kind: "invalid", problem };
    }
  }
  if (!inputs.every((value) => value.trim() !== "")) {
    return { kind: "partial" };
  }
  const parsed = inputs.map((value) => parseMoneyInput(value));
  if (parsed.some((value) => !Number.isFinite(value) || value < 0)) {
    return { kind: "invalid", problem: "unreadable" };
  }
  return {
    kind: "valid",
    net: parsed[0],
    vat: parsed[1],
    gross: parsed[2],
  };
}

export function buildUnassignedInvoiceUpdatePayload(input: {
  number: string;
  invoiceDate: string;
  dueDate: string;
  amounts: UnassignedInvoiceAmountValidation;
  expectedUpdatedAt?: string | null;
}): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    external_invoice_number: input.number.trim(),
    invoice_date: input.invoiceDate || null,
    due_date: input.dueDate || null,
  };
  if (input.amounts.kind === "valid") {
    payload.amount_net = input.amounts.net;
    payload.amount_vat = input.amounts.vat;
    payload.amount_gross = input.amounts.gross;
  }
  if (input.expectedUpdatedAt) {
    payload.expected_updated_at = input.expectedUpdatedAt;
  }
  return payload;
}
