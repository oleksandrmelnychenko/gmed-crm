import { formatMoneyAmount } from "@/lib/money";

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

function germanNumber(value: number): string {
  return value.toLocaleString("de-DE", { maximumFractionDigits: 4 });
}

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
