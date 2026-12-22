import type { Lang } from "@/lib/i18n";
import type { MoneyInputProblem } from "@/lib/money";
import { moneyInputProblem, normalizeMoneyInput } from "@/lib/money";

import {
  calculateConciergeExpenseNetFromGross,
  calculateConciergeExpenseVatFromGross,
  minorUnitsToMoneyString,
  type ConciergeExpenseSubmitInput,
  moneyStringToMinorUnits,
} from "./expense-receipt-model";
import { conciergeTaskServiceTypeLabel, type ConciergeTaskServiceType } from "./model";

export const QUICK_EXPENSE_TITLE_MAX = 255;
export const QUICK_EXPENSE_VENDOR_MAX = 200;
export const QUICK_EXPENSE_COMMENT_MAX = 300;

/** «Покупка / Аптека — Apotheke am Markt»; the comment stands in when no vendor is given. */
export function quickExpenseTaskTitle(
  type: ConciergeTaskServiceType,
  lang: Lang,
  vendor: string,
  comment: string,
) {
  const label = conciergeTaskServiceTypeLabel(type, lang);
  const detail = (vendor.trim() || comment.trim()).replace(/\s+/g, " ");
  const title = detail ? `${label} — ${detail}` : label;
  return title.length > QUICK_EXPENSE_TITLE_MAX
    ? `${title.slice(0, QUICK_EXPENSE_TITLE_MAX - 1).trimEnd()}…`
    : title;
}

export type QuickExpenseAmounts = { net: string; vat: string; gross: string };

/** The day on the receipt starts as the day of the work, never later than today. */
export function receiptDateOf(workDay: string | null | undefined, today: string): string {
  const day = /^\d{4}-\d{2}-\d{2}/.exec(workDay ?? "")?.[0] ?? today;
  return day > today ? today : day;
}

export const QUICK_EXPENSE_VAT_RATES = ["19", "7", "0"] as const;
export type QuickExpenseVatRate = (typeof QUICK_EXPENSE_VAT_RATES)[number];

/** «12,5 €» is typed as it stands on the receipt; the field itself names the currency. */
function withoutEuroSign(value: string) {
  return value.trim().replace(/^(?:€|eur)\s*|\s*(?:€|eur)$/giu, "");
}

export function quickExpenseAmountProblem(grossInput: string): MoneyInputProblem | null {
  return moneyInputProblem(withoutEuroSign(grossInput));
}

/** One gross field at the cash desk; the receipt's VAT rate splits it. */
export function quickExpenseAmounts(
  grossInput: string,
  vatRate: QuickExpenseVatRate = "19",
): QuickExpenseAmounts | null {
  const minor = moneyStringToMinorUnits(normalizeMoneyInput(withoutEuroSign(grossInput)) ?? "");
  if (minor === null || minor <= 0) return null;
  const gross = minorUnitsToMoneyString(minor);
  const net = calculateConciergeExpenseNetFromGross(gross, vatRate);
  const vat = calculateConciergeExpenseVatFromGross(gross, vatRate);
  if (!net || !vat) return null;
  return { net, vat, gross };
}

type QuickExpensePayload = Omit<ConciergeExpenseSubmitInput, "requestId" | "expenseDate">;

export type QuickExpenseAttempt = {
  requestId: string;
  expenseDate: string;
  payloadKey: string;
  /** Some send of this id got no answer: the receipt may be saved. */
  unanswered: boolean;
};

/**
 * The id a save goes out with. A repeat keeps it, and so does a changed amount
 * while an earlier send is unanswered: the server then either saves the new
 * data or says that the first receipt is there, never both. Only after a clear
 * refusal do changed data get an id of their own.
 */
export function nextQuickExpenseAttempt(
  previous: QuickExpenseAttempt | null,
  payload: QuickExpensePayload,
  expenseDate: string,
  newId: () => string,
): QuickExpenseAttempt {
  const { file, ...fields } = payload;
  const payloadKey = JSON.stringify([fields, expenseDate, file && [file.name, file.size, file.type, file.lastModified]]);
  if (previous?.unanswered) return { ...previous, payloadKey, expenseDate };
  if (previous?.payloadKey === payloadKey) return previous;
  return { requestId: newId(), expenseDate, payloadKey, unanswered: false };
}

/** The request may have been carried out: no readable answer, or a server-side failure. */
export function requestOutcomeUnknown(error: unknown) {
  const status = error && typeof error === "object" ? (error as { status?: unknown }).status : undefined;
  return typeof status !== "number" || status < 400 || status >= 500;
}

/**
 * The order a receipt goes to once the server has named the possible ones; the
 * list read before the task existed knows neither their currency nor drafts.
 */
export function quickExpenseOrder<T extends { id: string }>(
  eligible: readonly T[],
  picked: string,
): { orderId: string | null; ask: boolean } {
  if (eligible.some((order) => order.id === picked)) return { orderId: picked, ask: false };
  return { orderId: null, ask: eligible.length > 1 || (eligible.length === 1 && picked !== "") };
}
