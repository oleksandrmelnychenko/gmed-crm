import type { Lang } from "@/lib/i18n";
import { normalizeMoneyInput } from "@/lib/money";

import { minorUnitsToMoneyString, moneyStringToMinorUnits } from "./expense-receipt-model";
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

/**
 * One gross field at the cash desk: the VAT split is not known there, so the
 * whole sum goes as net with zero VAT, which satisfies net + vat = gross.
 */
export function quickExpenseAmounts(grossInput: string): QuickExpenseAmounts | null {
  const minor = moneyStringToMinorUnits(normalizeMoneyInput(grossInput) ?? "");
  if (minor === null || minor <= 0) return null;
  const gross = minorUnitsToMoneyString(minor);
  return { net: gross, vat: "0.00", gross };
}
