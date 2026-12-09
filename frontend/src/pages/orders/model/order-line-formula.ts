import { formatMoneyAmount } from "@/lib/money";

/** The amounts of an estimate or invoice line as the server stores them. */
export type OrderFormulaLine = {
  quantity: string | number;
  unit_price: string | number;
  discount_percent?: string | number | null;
  vat_rate?: string | number | null;
  line_net: string | number;
  line_gross: string | number;
};

function decimalNumber(value: unknown): number {
  const numeric = typeof value === "number" ? value : Number(String(value ?? "").trim().replace(",", "."));
  return Number.isFinite(numeric) ? numeric : 0;
}

/** "1,5", "3", "12,5": quantities and percentages with the German comma. */
function germanNumber(value: number): string {
  return value.toLocaleString("de-DE", { maximumFractionDigits: 4 });
}

/**
 * The formula of an estimate or invoice line in the order workspace, e.g.
 * «3 × 95,00 € − 10 % = 256,50 € нетто + НДС 19 % =» with the gross amount
 * as `total`. The line read «3 × 95,00 € = 305,24 €»: the net price times
 * the quantity seemed to give the gross amount, the discount and the VAT were
 * hidden and the quantity read «2.5» (QA 2026-12-08, T1-10 / T2-20). A line
 * without VAT ends with its net amount, which is then its total.
 */
export function orderLineFormula(
  line: OrderFormulaLine,
  currency: string,
  lang: "ru" | "de",
): { formula: string; total: string } {
  const de = lang === "de";
  const discount = decimalNumber(line.discount_percent);
  const vatRate = decimalNumber(line.vat_rate);
  let formula = `${germanNumber(decimalNumber(line.quantity))} × ${formatMoneyAmount(line.unit_price, currency)}`;
  if (discount > 0) formula += ` − ${germanNumber(discount)} %`;
  formula += vatRate > 0
    ? ` = ${formatMoneyAmount(line.line_net, currency)} ${de ? "netto" : "нетто"} + ${de ? "MwSt." : "НДС"} ${germanNumber(vatRate)} % =`
    : " =";
  return { formula, total: formatMoneyAmount(line.line_gross, currency) };
}
