/**
 * Owner 2026-11-15: a payment that pays an advance only in part is split pro
 * rata over its VAT categories; staff may set the split by hand. The server
 * validates the same rules (sum = payment, no negative part, no part above
 * what its category has open).
 */
import { formatMoneyLabel, moneyInputText, parseMoneyInput, roundCents, toCents } from "@/lib/money";

import type { AdvanceCategory } from "./types";

export type PaymentSplitValues = Record<string, string>;

export function categoryKey(category: Pick<AdvanceCategory, "kind" | "vat_rate">) {
  return `${category.kind}:${Number(category.vat_rate)}`;
}

export function categoryLabel(category: Pick<AdvanceCategory, "kind" | "vat_rate">, lang: string) {
  const de = lang === "de";
  if (category.kind === "passthrough") return de ? "Auslagen (ohne USt.)" : "Перевыставляемые расходы (без НДС)";
  if (category.kind === "zero_rated") return de ? "GMED-Leistungen 0 %" : "Услуги GMED 0 %";
  return de ? `GMED-Leistungen ${Number(category.vat_rate)} % USt.` : `Услуги GMED, НДС ${Number(category.vat_rate)} %`;
}

/** The categories with something still open. */
export function openCategories(categories: AdvanceCategory[] | undefined) {
  return (categories ?? []).filter((category) => toCents(Number(category.open_gross)) > 0);
}

/**
 * Whether a payment of `amount` is a part payment that can be split: more
 * than one open category and less than what is open in total.
 */
export function paymentSplitOffered(categories: AdvanceCategory[] | undefined, amount: number) {
  const open = openCategories(categories);
  const openTotal = open.reduce((sum, category) => sum + toCents(Number(category.open_gross)), 0);
  return open.length > 1 && toCents(amount) > 0 && toCents(amount) < openTotal;
}

/** Pro rata over the open amounts in integer cents (largest-remainder), strictly within [0, open_gross]. */
export function proRataSplit(categories: AdvanceCategory[] | undefined, amount: number): PaymentSplitValues {
  const open = openCategories(categories);
  const values: PaymentSplitValues = {};
  if (open.length === 0) return values;

  const caps = open.map((category) => toCents(Number(category.open_gross)));
  const totalCap = caps.reduce((sum, cap) => sum + cap, 0);
  const targetCents = Math.max(0, Math.min(Number.isFinite(amount) ? toCents(amount) : 0, totalCap));

  if (totalCap <= 0 || targetCents === 0) {
    open.forEach((category) => {
      values[categoryKey(category)] = moneyInputText(0);
    });
    return values;
  }

  const denom = BigInt(totalCap);
  const target = BigInt(targetCents);
  const items = open.map((category, index) => {
    const numerator = target * BigInt(caps[index]);
    const share = Math.min(caps[index], Number(numerator / denom));
    return {
      category,
      index,
      cap: caps[index],
      share,
      remainder: numerator % denom,
    };
  });

  let leftover = targetCents - items.reduce((sum, item) => sum + item.share, 0);
  if (leftover > 0) {
    const ranked = items
      .filter((item) => item.share < item.cap)
      .sort((a, b) => (b.remainder > a.remainder ? 1 : b.remainder < a.remainder ? -1 : a.index - b.index));
    for (const item of ranked) {
      if (leftover <= 0) break;
      item.share += 1;
      leftover -= 1;
    }
  }

  for (const item of items) {
    values[categoryKey(item.category)] = moneyInputText(item.share / 100);
  }
  return values;
}

/** The first problem of a split, as one short sentence; null when valid. */
export function paymentSplitProblem(
  categories: AdvanceCategory[] | undefined,
  amount: number,
  values: PaymentSplitValues,
  lang: string,
): string | null {
  const de = lang === "de";
  let sum = 0;
  for (const category of openCategories(categories)) {
    const raw = (values[categoryKey(category)] ?? "").trim();
    const value = raw === "" ? 0 : parseMoneyInput(raw);
    if (!Number.isFinite(value) || value < 0) {
      return de ? "Ein Anteil ist ungültig." : "Доля указана неверно.";
    }
    if (toCents(value) > toCents(Number(category.open_gross))) {
      return de ? "Ein Anteil ist größer als der offene Betrag seiner Kategorie." : "Доля больше открытого остатка категории.";
    }
    sum += toCents(value);
  }
  if (sum !== toCents(amount)) {
    return de ? "Die Anteile ergeben nicht den Zahlungsbetrag." : "Сумма долей не равна сумме платежа.";
  }
  return null;
}

/** The request field `category_split`. */
export function paymentSplitPayload(categories: AdvanceCategory[] | undefined, values: PaymentSplitValues) {
  return openCategories(categories).map((category) => ({
    kind: category.kind,
    vat_rate: category.kind === "taxed" ? category.vat_rate : "0",
    amount_gross: roundCents(parseMoneyInput(values[categoryKey(category)] || "0") || 0).toFixed(2),
  }));
}

/** A VAT split staff set by hand on a recorded payment, as the server lists it. */
export type PaymentCategorySplitPart = { kind: string; vat_rate: string; amount_gross: string };

/**
 * Per-category open capacity when correcting one payment of an advance:
 * only the edited payment is reversed, so other active payments still keep
 * their category allocations (matching `checked_payment_category_split` on the server).
 */
export function categoriesForPaymentCorrection(
  categories: readonly AdvanceCategory[],
  editedPayment: {
    id: string;
    amount_gross?: unknown;
    category_split?: readonly PaymentCategorySplitPart[] | null;
  },
  allPayments?: ReadonlyArray<{
    id: string;
    transaction_type: string;
    is_reversed: boolean;
    amount_gross?: unknown;
    category_split?: readonly PaymentCategorySplitPart[] | null;
  }>,
): AdvanceCategory[] {
  // When the edited payment carries an explicit split, add only its own parts back to open_gross.
  if (editedPayment.category_split?.length) {
    const editedByKey = new Map<string, number>();
    for (const part of editedPayment.category_split) {
      const key = categoryKey({
        kind: part.kind as AdvanceCategory["kind"],
        vat_rate: part.vat_rate,
      });
      editedByKey.set(key, (editedByKey.get(key) ?? 0) + Math.max(0, toCents(Number(part.amount_gross))));
    }
    return categories.map((category) => {
      const key = categoryKey(category);
      const grossCents = Math.max(0, toCents(Number(category.gross)));
      const openCents = Math.max(0, toCents(Number(category.open_gross)));
      const restored = Math.min(grossCents, openCents + (editedByKey.get(key) ?? 0));
      return {
        ...category,
        paid_gross: ((grossCents - restored) / 100).toFixed(2),
        open_gross: (restored / 100).toFixed(2),
      };
    });
  }

  // Otherwise the edited payment was split pro rata: subtract every OTHER active payment
  // (manual splits first, then pro-rata over the remaining pool) from category.gross.
  const otherPayments = (allPayments ?? []).filter(
    (item) => item.id !== editedPayment.id && item.transaction_type === "payment" && !item.is_reversed,
  );
  if (otherPayments.length === 0) {
    return categories.map((category) => ({
      ...category,
      paid_gross: "0.00",
      open_gross: (Math.max(0, toCents(Number(category.gross))) / 100).toFixed(2),
    }));
  }

  const manualByKey = new Map<string, number>();
  let otherProRataCents = 0;
  for (const item of otherPayments) {
    if (item.category_split?.length) {
      for (const part of item.category_split) {
        const key = categoryKey({
          kind: part.kind as AdvanceCategory["kind"],
          vat_rate: part.vat_rate,
        });
        manualByKey.set(key, (manualByKey.get(key) ?? 0) + Math.max(0, toCents(Number(part.amount_gross))));
      }
    } else {
      otherProRataCents += Math.max(0, toCents(Number(item.amount_gross ?? 0)));
    }
  }

  const afterManual: AdvanceCategory[] = categories.map((category) => {
    const grossCents = Math.max(0, toCents(Number(category.gross)));
    const manualCents = Math.min(grossCents, manualByKey.get(categoryKey(category)) ?? 0);
    const openCents = grossCents - manualCents;
    return {
      ...category,
      paid_gross: (manualCents / 100).toFixed(2),
      open_gross: (openCents / 100).toFixed(2),
    };
  });

  if (otherProRataCents <= 0) {
    return afterManual;
  }

  const proRata = proRataSplit(afterManual, otherProRataCents / 100);
  return afterManual.map((category) => {
    const grossCents = Math.max(0, toCents(Number(category.gross)));
    const openBefore = Math.max(0, toCents(Number(category.open_gross)));
    const proRataPart = toCents(parseMoneyInput(proRata[categoryKey(category)] ?? "0") || 0);
    const openAfter = Math.max(0, openBefore - proRataPart);
    return {
      ...category,
      paid_gross: ((grossCents - openAfter) / 100).toFixed(2),
      open_gross: (openAfter / 100).toFixed(2),
    };
  });
}

/** The split of a recorded payment in one short line: «19 % 50,00 € · 0 % 150,00 €». */
export function paymentSplitSummary(
  split: PaymentCategorySplitPart[] | null | undefined,
  lang: string,
  currency?: string | null,
): string | null {
  const parts = (split ?? []).filter((part) => toCents(Number(part.amount_gross)) > 0);
  if (parts.length === 0) return null;
  return parts
    .map((part) => {
      const name = part.kind === "passthrough"
        ? (lang === "de" ? "Auslagen" : "Расходы")
        : `${Number(part.kind === "taxed" ? part.vat_rate : 0)} %`;
      return `${name} ${formatMoneyLabel(part.amount_gross, currency)}`;
    })
    .join(" · ");
}
