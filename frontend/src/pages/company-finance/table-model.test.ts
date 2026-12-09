import { describe, expect, it } from "vitest";
import { cashMovementIsInflow, describeCashMovement, filterCounterpartyBalances, filterPatientPositions, filterProviderDocuments, filterProviderPositions, providerDisplayName, providerGroupKey } from "./table-model";
import type { CompanyCounterpartyBalance, CompanyPatientPosition, CompanyProviderLiability, CompanyProviderPosition } from "./types";

const supplier: CompanyProviderPosition = { provider_id: null, provider_name: "Telekom Deutschland GmbH", invoice_total_gross: "300", company_paid_gross: "150", payable_remaining_gross: "100", expected_remaining_gross: "50", invoice_count: 4, open_invoice_count: 2, partial_invoice_count: 1, settled_invoice_count: 1, latest_payment_on: null };
const invoice = (id: string, patch: Partial<CompanyProviderLiability> = {}): CompanyProviderLiability => ({ id, provider_id: null, provider_name: supplier.provider_name, external_invoice_number: id, invoice_date: null, due_date: null, status: "approved", paid_by: "unpaid", liability_kind: "payable", amount_gross: "100", company_paid_gross: "0", remaining_gross: "100", settlement_status: "unpaid", latest_payment_on: null, payment_count: 0, order_id: null, order_number: null, patient_id: null, patient_pid: null, patient_name: "", ...patch });
const documents = [invoice("OPEN"), invoice("PARTIAL", { settlement_status: "partial" }), invoice("PAID", { liability_kind: "settled", settlement_status: "paid" }), invoice("EXPECTED", { liability_kind: "expected", status: "expected" })];

describe("company finance table identity and filters", () => {
  it("shows named suppliers even without registry IDs and isolates their documents", () => {
    expect(providerDisplayName(supplier, "Unknown")).toBe("Telekom Deutschland GmbH");
    expect(providerDisplayName({ ...supplier, provider_name: " " }, "Unknown")).toBe("Unknown");
    expect(providerGroupKey(supplier)).toBe(providerGroupKey({ ...supplier, provider_name: " TELEKOM   Deutschland GmbH " }));
    const other = invoice("OTHER", { provider_name: "Stadtwerke" });
    const unknown = invoice("UNKNOWN", { provider_name: null });
    const linked = invoice("LINKED", { provider_id: "provider-1" });
    expect(new Set([supplier, other, unknown, linked].map(providerGroupKey)).size).toBe(4);
    expect(filterProviderDocuments([...documents, other, unknown, linked], "all", providerGroupKey(supplier)).map(row => row.id)).toEqual(["OPEN", "PARTIAL", "PAID", "EXPECTED"]);
  });
  it("keeps mixed suppliers in each applicable status and drills into the same status", () => {
    for (const [status, ids] of [["open", ["OPEN", "PARTIAL"]], ["partial", ["PARTIAL"]], ["settled", ["PAID"]], ["expected", ["EXPECTED"]]] as const) {
      expect(filterProviderPositions([supplier], documents, status, null, "")).toEqual([supplier]);
      expect(filterProviderDocuments(documents, status, providerGroupKey(supplier)).map(row => row.id)).toEqual(ids);
    }
  });
  it("lists an invoice in review apart from the open payables (QA T5-39)", () => {
    const reviewing = { ...supplier, in_review_remaining_gross: "80", in_review_invoice_count: 1 };
    const rows = [...documents, invoice("REVIEW", { liability_kind: "in_review", status: "received", amount_gross: "80", remaining_gross: "80" })];
    expect(filterProviderDocuments(rows, "open", providerGroupKey(supplier)).map(row => row.id)).toEqual(["OPEN", "PARTIAL"]);
    expect(filterProviderDocuments(rows, "in_review", providerGroupKey(supplier)).map(row => row.id)).toEqual(["REVIEW"]);
    expect(filterProviderPositions([reviewing], rows, "in_review", null, "")).toEqual([reviewing]);
    expect(filterProviderPositions([supplier], documents, "in_review", null, "")).toEqual([]);
  });
  it("combines status, selected supplier and text search without changing totals", () => {
    const other = { ...supplier, provider_id: "provider-2", provider_name: "Other Clinic" };
    const rows = [...documents, invoice("OTHER", { provider_id: other.provider_id, provider_name: other.provider_name })];
    expect(filterProviderPositions([supplier, other], rows, "all", null, " telekom ")).toEqual([supplier]);
    expect(filterProviderPositions([supplier, other], rows, "settled", null, "PAID")).toEqual([supplier]);
    expect(filterProviderPositions([supplier, other], rows, "open", null, "PAID")).toEqual([]);
    expect(filterProviderDocuments(rows, "all", providerGroupKey(supplier), "OTHER")).toEqual([]);
    expect(filterProviderPositions([supplier, other], rows, "all", providerGroupKey(supplier), "")).toEqual([supplier]);
    expect(supplier.invoice_total_gross).toBe("300");
  });
  it("searches patient names and IDs alongside balance and reconciliation filters", () => {
    const patient: CompanyPatientPosition = { patient_id: "p1", patient_pid: "P-001", patient_name: "Toni Müller", is_active: true, invoice_due: "450", external_receivable: "0", manual_balance: "0", available_prepayment: "0", calculated_balance: "450", balance_side: "debit", reconciliation_required: true };
    expect(filterPatientPositions([patient], "debit", "müller")).toEqual([patient]);
    expect(filterPatientPositions([patient], "reconciliation", "P-001")).toEqual([patient]);
    expect(filterPatientPositions([patient], "credit", "Toni")).toEqual([]);
    expect(filterPatientPositions([patient], "all", "missing")).toEqual([]);
  });
});

describe("describeCashMovement", () => {
  it("maps technical ledger descriptions to readable labels with the document reference", () => {
    expect(describeCashMovement("invoice_payment payment INV-20260919-0002", "ru")).toEqual({ label: "Оплата счета", reference: "INV-20260919-0002" });
    expect(describeCashMovement("invoice_payment reversal INV-20260919-0003", "ru")).toEqual({ label: "Отмена оплаты счета", reference: "INV-20260919-0003" });
    expect(describeCashMovement("invoice_refund refund INV-20260919-0002", "de")).toEqual({ label: "Rückerstattung zur Rechnung", reference: "INV-20260919-0002" });
    expect(describeCashMovement("Provider payment 088001138842", "ru")).toEqual({ label: "Оплата поставщику", reference: "088001138842" });
    expect(describeCashMovement("Provider payment reversal FZKNO-2026-1013-77", "de")).toEqual({ label: "Storno der Lieferantenzahlung", reference: "FZKNO-2026-1013-77" });
    expect(describeCashMovement("Concierge partner payment reversal X-1", "ru")).toEqual({ label: "Отмена оплаты партнеру Concierge", reference: "X-1" });
    expect(describeCashMovement("External invoice payment R-7", "ru")).toEqual({ label: "Оплата счета поставщика", reference: "R-7" });
    // QA D3-05: a credit transfer is no refund and no receipt.
    expect(describeCashMovement("Credit applied to invoice INV-20261012-0009", "ru")).toEqual({ label: "Зачёт переплаты в другой счёт", reference: "INV-20261012-0009" });
    expect(describeCashMovement("Credit from invoice INV-20261012-0002", "de")).toEqual({ label: "Guthabenumbuchung aus anderer Rechnung", reference: "INV-20261012-0002" });
    expect(describeCashMovement("Reversal of credit applied to invoice INV-9", "ru")).toEqual({ label: "Сторно зачёта переплаты в другой счёт", reference: "INV-9" });
  });

  it("keeps unknown descriptions as they are", () => {
    expect(describeCashMovement("Manual correction after audit", "ru")).toEqual({ label: "Manual correction after audit", reference: null });
    expect(describeCashMovement("  ", "de")).toEqual({ label: "—", reference: null });
  });
});

describe("cashMovementIsInflow", () => {
  // QA 2026-12-08 T5-01: a reversal keeps the side of what it cancels but
  // moves the money the other way.
  it("follows the signed amount, not the side of the operation", () => {
    expect(cashMovementIsInflow({ movement: "inflow", signed_amount: "95.2" })).toBe(true);
    expect(cashMovementIsInflow({ movement: "inflow", signed_amount: "-95.2" })).toBe(false);
    expect(cashMovementIsInflow({ movement: "outflow", signed_amount: "-100" })).toBe(false);
    expect(cashMovementIsInflow({ movement: "outflow", signed_amount: "100" })).toBe(true);
  });

  it("falls back to the side when the amount is unreadable", () => {
    expect(cashMovementIsInflow({ movement: "outflow", signed_amount: "" })).toBe(false);
    expect(cashMovementIsInflow({ movement: "inflow", signed_amount: "" })).toBe(true);
  });
});

describe("filterCounterpartyBalances", () => {
  const balance = (name: string, side: CompanyCounterpartyBalance["balance_side"], amount: string): CompanyCounterpartyBalance => ({ recipient_identity: `contact:${name}`, recipient_name: name, recipient_kind: "contact", entity_type: "custom", entity_id: null, provider_id: null, provider_doctor_id: null, invoice_due: side === "debit" ? amount : "0", overdue_due: "0", invoice_cash_credit: side === "credit" ? amount : "0", calculated_balance: side === "credit" ? `-${amount}` : amount, released_invoice_count: 1, balance_side: side });
  const rows = [balance("Klinik Nord", "debit", "200"), balance("Praxis Süd", "credit", "51.90")];

  it("filters by side and by the counterparty name", () => {
    expect(filterCounterpartyBalances(rows, "all", "").map((row) => row.recipient_name)).toEqual(["Klinik Nord", "Praxis Süd"]);
    expect(filterCounterpartyBalances(rows, "credit", "").map((row) => row.recipient_name)).toEqual(["Praxis Süd"]);
    expect(filterCounterpartyBalances(rows, "all", "  klinik  nord ").map((row) => row.recipient_name)).toEqual(["Klinik Nord"]);
  });
});
