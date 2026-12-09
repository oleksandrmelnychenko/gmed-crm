import type { CompanyBalanceSide, CompanyCashMovement, CompanyCounterpartyBalance, CompanyPatientPosition, CompanyProviderLiability, CompanyProviderPosition } from "./types";

export type PatientSideFilter = "all" | CompanyBalanceSide | "reconciliation";
export type ProviderSettlementFilter = "open" | "in_review" | "partial" | "settled" | "expected" | "all";
type ProviderIdentity = Pick<CompanyProviderPosition, "provider_id" | "provider_name">;
const normalize = (value: string) => value.trim().replace(/\s+/g, " ").toLowerCase();

export function providerGroupKey(row: ProviderIdentity) {
  const name = normalize(row.provider_name ?? "");
  return row.provider_id ?? (name ? `supplier:${name}` : "__unassigned__");
}

export function providerDisplayName(row: ProviderIdentity, fallback: string) {
  return row.provider_name?.trim() || fallback;
}

function matchesSearch(search: string, ...values: (string | null | undefined)[]) {
  return normalize(values.filter(Boolean).join(" ")).includes(normalize(search));
}

export function filterPatientPositions(rows: readonly CompanyPatientPosition[], side: PatientSideFilter, search: string) {
  return rows.filter(row => matchesSearch(search, row.patient_name, row.patient_pid)
    && (side === "all" || (side === "reconciliation" ? row.reconciliation_required : row.balance_side === side)));
}

export function filterCounterpartyBalances(rows: readonly CompanyCounterpartyBalance[], side: CompanyBalanceSide | "all", search: string) {
  return rows.filter(row => matchesSearch(search, row.recipient_name)
    && (side === "all" || row.balance_side === side));
}

function matchesProviderStatus(row: CompanyProviderLiability, status: ProviderSettlementFilter) {
  if (status === "all") return true;
  if (status === "partial") return row.settlement_status === "partial";
  return row.liability_kind === (status === "open" ? "payable" : status);
}

export function filterProviderDocuments(rows: readonly CompanyProviderLiability[], status: ProviderSettlementFilter, selectedGroup: string | null, search = "") {
  return rows.filter(row => (selectedGroup === null || providerGroupKey(row) === selectedGroup)
    && matchesProviderStatus(row, status)
    && matchesSearch(search, row.provider_name, row.external_invoice_number, row.patient_name, row.patient_pid, row.order_number));
}

export function filterProviderPositions(rows: readonly CompanyProviderPosition[], documents: readonly CompanyProviderLiability[], status: ProviderSettlementFilter, selectedGroup: string | null, search: string) {
  const matchingGroups = new Set(filterProviderDocuments(documents, status, selectedGroup, search).map(providerGroupKey));
  return rows.filter(row => {
    if (selectedGroup !== null && providerGroupKey(row) !== selectedGroup) return false;
    if (status === "open" && Number(row.payable_remaining_gross) <= 0) return false;
    if (status === "in_review" && Number(row.in_review_remaining_gross ?? 0) <= 0) return false;
    if (status === "expected" && Number(row.expected_remaining_gross) <= 0) return false;
    if (status === "partial" && row.partial_invoice_count <= 0) return false;
    // A supplier may have paid and unpaid invoices at the same time.
    if (status === "settled" && row.settled_invoice_count <= 0) return false;
    return matchesSearch(search, row.provider_name) || matchingGroups.has(providerGroupKey(row));
  });
}

export type CashMovementOperation = {
  label: string;
  reference: string | null;
};

const cashOperationLabels = {
  ru: {
    invoicePayment: "Оплата счета",
    invoicePaymentReversal: "Отмена оплаты счета",
    invoiceRefund: "Возврат по счету",
    invoiceRefundReversal: "Отмена возврата по счету",
    providerPayment: "Оплата поставщику",
    providerPaymentReversal: "Отмена оплаты поставщику",
    conciergePayment: "Оплата партнеру Concierge",
    conciergePaymentReversal: "Отмена оплаты партнеру Concierge",
    externalInvoicePayment: "Оплата счета поставщика",
    creditTransferOut: "Зачёт переплаты в другой счёт",
    creditTransferIn: "Зачёт переплаты из другого счёта",
    creditTransferOutReversal: "Сторно зачёта переплаты в другой счёт",
    creditTransferInReversal: "Сторно зачёта переплаты из другого счёта",
  },
  de: {
    invoicePayment: "Rechnungszahlung",
    invoicePaymentReversal: "Storno der Rechnungszahlung",
    invoiceRefund: "Rückerstattung zur Rechnung",
    invoiceRefundReversal: "Storno der Rückerstattung",
    providerPayment: "Zahlung an Lieferanten",
    providerPaymentReversal: "Storno der Lieferantenzahlung",
    conciergePayment: "Zahlung an Concierge-Partner",
    conciergePaymentReversal: "Storno der Concierge-Partnerzahlung",
    externalInvoicePayment: "Zahlung der Lieferantenrechnung",
    creditTransferOut: "Guthabenumbuchung auf andere Rechnung",
    creditTransferIn: "Guthabenumbuchung aus anderer Rechnung",
    creditTransferOutReversal: "Storno der Guthabenumbuchung auf andere Rechnung",
    creditTransferInReversal: "Storno der Guthabenumbuchung aus anderer Rechnung",
  },
} as const;

type CashOperationKey = keyof (typeof cashOperationLabels)["ru"];

// A credit transfer between two invoices is no refund and no receipt (QA
// D3-05): the ledger names it with the other invoice as reference.
const cashOperationPatterns: ReadonlyArray<[RegExp, CashOperationKey]> = [
  [/^Reversal of credit applied to invoice\s*(.*)$/i, "creditTransferOutReversal"],
  [/^Reversal of credit from invoice\s*(.*)$/i, "creditTransferInReversal"],
  [/^Credit applied to invoice\s*(.*)$/i, "creditTransferOut"],
  [/^Credit from invoice\s*(.*)$/i, "creditTransferIn"],
  [/^invoice_payment payment\s*(.*)$/i, "invoicePayment"],
  [/^invoice_payment reversal\s*(.*)$/i, "invoicePaymentReversal"],
  [/^invoice_refund refund\s*(.*)$/i, "invoiceRefund"],
  [/^invoice_refund reversal\s*(.*)$/i, "invoiceRefundReversal"],
  [/^Provider payment reversal\s*(.*)$/i, "providerPaymentReversal"],
  [/^Provider payment\s*(.*)$/i, "providerPayment"],
  [/^Concierge partner payment reversal\s*(.*)$/i, "conciergePaymentReversal"],
  [/^Concierge partner payment\s*(.*)$/i, "conciergePayment"],
  [/^External invoice payment\s*(.*)$/i, "externalInvoicePayment"],
];

/** Turns the technical accounting-entry description into a readable operation label. */
export function describeCashMovement(description: string, lang: "ru" | "de"): CashMovementOperation {
  const trimmed = description.trim();
  for (const [pattern, key] of cashOperationPatterns) {
    const match = trimmed.match(pattern);
    if (match) {
      const reference = match[1]?.trim() ?? "";
      return { label: cashOperationLabels[lang][key], reference: reference || null };
    }
  }
  return { label: trimmed || "—", reference: null };
}

/**
 * Whether a cash movement brought money in: the sign of its `signed_amount`.
 * A reversal stays on the side of the operation it cancels (`movement`) but
 * moves money the other way (QA 2026-12-08 T5-01: «Отмена оплаты … + 95,20 €»).
 */
export function cashMovementIsInflow(row: Pick<CompanyCashMovement, "movement" | "signed_amount">): boolean {
  const signed = Number.parseFloat(String(row.signed_amount));
  return Number.isFinite(signed) ? signed >= 0 : row.movement === "inflow";
}
