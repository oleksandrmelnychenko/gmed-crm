import { normalizeMoneyInput, parseMoneyInput } from "@/lib/money";

export function normalizeAmountInput(value: string): string {
  return normalizeMoneyInput(value) ?? value.trim().replace(/\s/g, "");
}

export function amountInputText(value: string | number | null | undefined): string {
  const parsed = typeof value === "number" ? value : Number(String(value ?? "").trim());
  if (value === null || value === undefined || String(value).trim() === "" || !Number.isFinite(parsed)) {
    return "";
  }
  return parsed.toFixed(2).replace(".", ",");
}

export function amountInputValue(value: string): number {
  return parseMoneyInput(value);
}
