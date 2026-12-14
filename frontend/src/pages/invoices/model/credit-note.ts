import { parseMoneyInput, roundCents, toCents } from "@/lib/money";

import type { InvoiceCreditableLine } from "./types";

export type CreditNoteMode = "lines" | "vat_rate" | "amount";

export function creditNoteLineIsPartial(
  line: { invoice_line_index: number; quantity: string | null; line_gross: string },
  invoiceLines?: ReadonlyArray<{ line_gross: string }> | null,
): boolean {
  if (line.quantity !== null) return false;
  const invoiceLine = invoiceLines?.[line.invoice_line_index];
  if (!invoiceLine) return true;
  return toCents(Number(line.line_gross)) !== toCents(Number(invoiceLine.line_gross));
}

export type CreditNoteLineDraft = {
  selected: boolean;
  amount: string;
};

export type CreditNoteSelectionDraft = {
  mode: CreditNoteMode;
  lines: Record<number, CreditNoteLineDraft>;
  vatRate: string;
  amountGross: string;
};

export type CreditNoteSelectionError =
  | "nothing_selected"
  | "invalid_amount"
  | "line_exceeded"
  | "vat_rate_missing"
  | "vat_rate_exceeded"
  | "limit_exceeded";

export function creditNoteLimit(value: unknown): number | null {
  if (value === null || value === undefined || String(value).trim() === "") return null;
  const numeric = amount(value);
  return Number.isFinite(numeric) ? Math.max(roundCents(numeric), 0) : null;
}

export function creditsByAmount(
  lines: readonly InvoiceCreditableLine[] | undefined,
  limit: number | null,
) {
  return (lines ?? []).length === 0 && limit !== null && toCents(limit) > 0;
}

export function effectiveCreditNoteSelection(
  lines: readonly InvoiceCreditableLine[] | undefined,
  limit: number | null,
  selection: CreditNoteSelectionDraft,
): CreditNoteSelectionDraft {
  if (creditsByAmount(lines, limit)) {
    return selection.mode === "amount" ? selection : { ...selection, mode: "amount" };
  }
  return selection.mode === "amount" ? { ...selection, mode: "lines" } : selection;
}

export function lineCreditable(line: InvoiceCreditableLine, limit: number | null) {
  const open = remaining(line);
  return limit === null ? open : Math.min(open, limit);
}

function amount(value: unknown): number {
  const numeric = Number(String(value ?? "").trim().replace(",", "."));
  return Number.isFinite(numeric) ? numeric : Number.NaN;
}

function remaining(line: InvoiceCreditableLine) {
  const value = amount(line.remaining_gross);
  return Number.isFinite(value) ? value : 0;
}

export function normalizeVatRate(value: unknown) {
  const numeric = amount(value);
  return Number.isFinite(numeric) ? String(roundCents(numeric)) : "";
}

export function openCreditableLines(lines: readonly InvoiceCreditableLine[] | undefined) {
  return (lines ?? []).filter((line) => toCents(remaining(line)) > 0);
}

export function creditableVatRates(lines: readonly InvoiceCreditableLine[] | undefined) {
  const byRate = new Map<string, number>();
  for (const line of openCreditableLines(lines)) {
    const rate = normalizeVatRate(line.vat_rate);
    byRate.set(rate, roundCents((byRate.get(rate) ?? 0) + remaining(line)));
  }
  return [...byRate.entries()]
    .map(([rate, remainingGross]) => ({ rate, remainingGross }))
    .sort((left, right) => Number(left.rate) - Number(right.rate));
}

export function creditNoteAmountUntouched(
  selection: Pick<CreditNoteSelectionDraft, "mode" | "amountGross">,
) {
  return (selection.mode === "amount" || selection.mode === "vat_rate") && selection.amountGross.trim() === "";
}

export function emptyCreditNoteSelection(
  lines: readonly InvoiceCreditableLine[] | undefined,
  limit: number | null = null,
): CreditNoteSelectionDraft {
  const rates = creditableVatRates(lines);
  return {
    mode: creditsByAmount(lines, limit) ? "amount" : "lines",
    lines: {},
    vatRate: rates.length === 1 ? rates[0].rate : "",
    amountGross: "",
  };
}

export function selectedLineAmount(line: InvoiceCreditableLine, draft: CreditNoteLineDraft) {
  return draft.amount.trim() === "" ? remaining(line) : parseMoneyInput(draft.amount);
}

function lineVatShare(line: InvoiceCreditableLine, gross: number) {
  const open = remaining(line);
  const openVat = amount(line.remaining_vat ?? line.line_vat);
  if (!Number.isFinite(openVat) || open <= 0) return 0;
  if (toCents(gross) === toCents(open)) return roundCents(openVat);
  return Math.min(roundCents((gross * openVat) / open), gross);
}

export type CreditNotePreview = {
  gross: number;
  vat: number;
  net: number;
  error: CreditNoteSelectionError | null;
};

export type CreditNotePreviewOptions = {
  limit?: number | null;
  vatRatio?: number;
};

export function previewCreditNote(
  lines: readonly InvoiceCreditableLine[] | undefined,
  draft: CreditNoteSelectionDraft,
  options: CreditNotePreviewOptions = {},
): CreditNotePreview {
  const preview = previewSelection(lines, draft, options.vatRatio ?? 0);
  const limit = options.limit ?? null;
  if (!preview.error && limit !== null && toCents(preview.gross) > toCents(limit)) {
    return { ...preview, error: "limit_exceeded" };
  }
  return preview;
}

function previewSelection(
  lines: readonly InvoiceCreditableLine[] | undefined,
  draft: CreditNoteSelectionDraft,
  vatRatio: number,
): CreditNotePreview {
  const all = lines ?? [];
  if (draft.mode === "amount") {
    const gross = parseMoneyInput(draft.amountGross);
    if (!Number.isFinite(gross) || toCents(gross) <= 0) {
      return { gross: 0, vat: 0, net: 0, error: "invalid_amount" };
    }
    const vat = Math.min(roundCents(gross * (Number.isFinite(vatRatio) ? vatRatio : 0)), roundCents(gross));
    return { gross: roundCents(gross), vat, net: roundCents(gross - vat), error: null };
  }
  if (draft.mode === "vat_rate") {
    const rate = creditableVatRates(all).find((entry) => entry.rate === draft.vatRate);
    const gross = parseMoneyInput(draft.amountGross);
    if (!rate) return { gross: 0, vat: 0, net: 0, error: "vat_rate_missing" };
    if (!Number.isFinite(gross) || toCents(gross) <= 0) {
      return { gross: 0, vat: 0, net: 0, error: "invalid_amount" };
    }
    const rateLines = openCreditableLines(all).filter(
      (line) => normalizeVatRate(line.vat_rate) === rate.rate,
    );
    const openVat = rateLines.reduce(
      (sum, line) => sum + amount(line.remaining_vat ?? line.line_vat),
      0,
    );
    const vat = rate.remainingGross > 0 ? roundCents((gross * openVat) / rate.remainingGross) : 0;
    return {
      gross: roundCents(gross),
      vat,
      net: roundCents(gross - vat),
      error: toCents(gross) > toCents(rate.remainingGross) ? "vat_rate_exceeded" : null,
    };
  }

  let gross = 0;
  let vat = 0;
  let selected = 0;
  let error: CreditNoteSelectionError | null = null;
  for (const line of all) {
    const lineDraft = draft.lines[line.line_index];
    if (!lineDraft?.selected) continue;
    selected += 1;
    const lineGross = selectedLineAmount(line, lineDraft);
    if (!Number.isFinite(lineGross) || toCents(lineGross) <= 0) {
      error ??= "invalid_amount";
      continue;
    }
    if (toCents(lineGross) > toCents(remaining(line))) {
      error ??= "line_exceeded";
      continue;
    }
    gross += lineGross;
    vat += lineVatShare(line, lineGross);
  }
  if (selected === 0) error = "nothing_selected";
  gross = roundCents(gross);
  vat = roundCents(vat);
  return { gross, vat, net: roundCents(gross - vat), error };
}

export function creditNoteSelectionPayload(
  lines: readonly InvoiceCreditableLine[] | undefined,
  draft: CreditNoteSelectionDraft,
): Record<string, unknown> {
  if (draft.mode === "amount") {
    return { amount_gross: roundCents(parseMoneyInput(draft.amountGross)).toFixed(2) };
  }
  if (draft.mode === "vat_rate") {
    return {
      vat_rate: draft.vatRate,
      amount_gross: roundCents(parseMoneyInput(draft.amountGross)).toFixed(2),
    };
  }
  return {
    lines: (lines ?? [])
      .filter((line) => draft.lines[line.line_index]?.selected)
      .map((line) => {
        const lineDraft = draft.lines[line.line_index];
        const gross = selectedLineAmount(line, lineDraft);
        return toCents(gross) === toCents(remaining(line))
          ? { line_index: line.line_index }
          : { line_index: line.line_index, amount_gross: roundCents(gross).toFixed(2) };
      }),
  };
}

export function creditedSupplierCostGross(
  lines: readonly InvoiceCreditableLine[] | undefined,
  lineItems: readonly { source_external_invoice_id?: string | null }[] | undefined,
  draft: CreditNoteSelectionDraft,
) {
  const rebills = (line: InvoiceCreditableLine) =>
    Boolean(lineItems?.[line.line_index]?.source_external_invoice_id);
  if (draft.mode === "amount") return 0;
  if (draft.mode === "vat_rate") {
    const gross = parseMoneyInput(draft.amountGross);
    const rateLines = openCreditableLines(lines).filter(
      (line) => normalizeVatRate(line.vat_rate) === draft.vatRate,
    );
    const open = rateLines.reduce((sum, line) => sum + remaining(line), 0);
    const costs = rateLines.filter(rebills).reduce((sum, line) => sum + remaining(line), 0);
    return Number.isFinite(gross) && open > 0 ? roundCents((gross * costs) / open) : 0;
  }
  return roundCents(
    (lines ?? [])
      .filter((line) => rebills(line) && draft.lines[line.line_index]?.selected)
      .map((line) => selectedLineAmount(line, draft.lines[line.line_index]))
      .filter(Number.isFinite)
      .reduce((sum, gross) => sum + gross, 0),
  );
}
