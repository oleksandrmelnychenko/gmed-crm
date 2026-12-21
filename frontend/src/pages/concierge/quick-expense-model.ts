import type { Lang } from "@/lib/i18n";
import { normalizeMoneyInput } from "@/lib/money";

import {
  calculateConciergeExpenseNetFromGross,
  calculateConciergeExpenseVatFromGross,
  minorUnitsToMoneyString,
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

export const QUICK_EXPENSE_VAT_RATES = ["19", "7", "0"] as const;
export type QuickExpenseVatRate = (typeof QUICK_EXPENSE_VAT_RATES)[number];

/** One gross field at the cash desk; the receipt's VAT rate splits it. */
export function quickExpenseAmounts(
  grossInput: string,
  vatRate: QuickExpenseVatRate = "19",
): QuickExpenseAmounts | null {
  const minor = moneyStringToMinorUnits(normalizeMoneyInput(grossInput) ?? "");
  if (minor === null || minor <= 0) return null;
  const gross = minorUnitsToMoneyString(minor);
  const net = calculateConciergeExpenseNetFromGross(gross, vatRate);
  const vat = calculateConciergeExpenseVatFromGross(gross, vatRate);
  if (!net || !vat) return null;
  return { net, vat, gross };
}
