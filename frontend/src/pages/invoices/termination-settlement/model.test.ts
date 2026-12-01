import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  canCreateFinalInvoice,
  countDueInFull,
  finalInvoiceAmount,
  isValidForceNote,
  settlementActionErrorMessage,
  settlementBalanceClass,
  settlementBalanceLabel,
  settlementBalanceTone,
  settlementLineStatusLabel,
  settlementWarningLabel,
  toAmount,
} from "./model";
import type { TerminationSettlement, TerminationSettlementLine } from "./api";

const figures = {
  accrued_net: "0",
  accrued_gross: "0",
  invoiced_gross: "0",
  paid_gross: "0",
  balance_gross: "0",
  uninvoiced_gross: "0",
};

function line(overrides: Partial<TerminationSettlementLine>): TerminationSettlementLine {
  return {
    source: "order_service",
    order_leistung_id: "l1",
    external_invoice_id: null,
    description: "Service",
    quantity: "1",
    unit_price: "100",
    vat_rate: "19",
    net: "100",
    vat: "19",
    gross: "119",
    status: "delivered",
    due_in_full: false,
    is_cost_passthrough: false,
    ...overrides,
  };
}

describe("termination settlement model", () => {
  it("parses decimal strings", () => {
    expect(toAmount("749.7")).toBe(749.7);
    expect(toAmount("-12,50")).toBe(-12.5);
    expect(toAmount("abc")).toBe(0);
    expect(toAmount(null)).toBe(0);
  });

  it("classifies the balance sign with a half-cent tolerance", () => {
    expect(settlementBalanceTone("749.7")).toBe("owed");
    expect(settlementBalanceTone("-20")).toBe("refund");
    expect(settlementBalanceTone("0.004")).toBe("even");
    expect(settlementBalanceTone("-0.001")).toBe("even");
    expect(settlementBalanceClass("10")).toContain("amber");
    expect(settlementBalanceClass("-10")).toContain("rose");
    expect(settlementBalanceClass("0")).toContain("emerald");
  });

  it("labels the balance in RU and DE", () => {
    expect(settlementBalanceLabel("749.7", "EUR", "ru")).toMatch(/^Пациент должен 749,70\s€$/);
    expect(settlementBalanceLabel("-20", "EUR", "ru")).toMatch(/^Вернуть пациенту 20,00\s€$/);
    expect(settlementBalanceLabel("0", "EUR", "ru")).toMatch(/^Итог: 0,00\s€$/);
    expect(settlementBalanceLabel("749.7", "EUR", "de")).toMatch(/^Patient schuldet 749,70\s€$/);
    expect(settlementBalanceLabel("-20", "EUR", "de")).toMatch(/^Erstattung an Patient 20,00\s€$/);
  });

  it("allows a final invoice only for an open settlement with an uninvoiced amount", () => {
    const base = { status: "open" as const, current: { ...figures, warnings: [] } };
    expect(canCreateFinalInvoice({ ...base, current: { ...base.current, uninvoiced_gross: "50" } })).toBe(true);
    expect(canCreateFinalInvoice(base)).toBe(false);
    expect(canCreateFinalInvoice({ ...base, current: { ...base.current, uninvoiced_gross: "-5" } })).toBe(false);
    expect(
      canCreateFinalInvoice({
        status: "settled",
        current: { ...base.current, uninvoiced_gross: "50" },
      } satisfies Pick<TerminationSettlement, "status" | "current">),
    ).toBe(false);
  });

  it("offers the final invoice for what is billable now, or its existing draft", () => {
    const base = { status: "open" as const, current: { ...figures, warnings: [] } };
    // 29.30 uninvoiced service, 50 on another draft: the final invoice bills 29.30.
    const open = { ...base, current: { ...base.current, uninvoiced_gross: "79.3", billable_gross: "29.3" } };
    expect(canCreateFinalInvoice(open)).toBe(true);
    expect(finalInvoiceAmount(open)).toBe(29.3);
    const onlyDrafts = { ...base, current: { ...base.current, uninvoiced_gross: "50", billable_gross: "0" } };
    expect(canCreateFinalInvoice(onlyDrafts)).toBe(false);
    expect(
      canCreateFinalInvoice({
        ...onlyDrafts,
        final_invoice: { id: "i", invoice_number: "INV-1", status: "draft", total_gross: "50" },
      }),
    ).toBe(true);
  });

  it("requires a note of at least three characters for a forced close", () => {
    expect(isValidForceNote("  ab ")).toBe(false);
    expect(isValidForceNote("abc")).toBe(true);
  });

  it("labels lines and counts flat fees due in full", () => {
    expect(settlementLineStatusLabel(line({ status: "cancelled" }), "ru")).toBe("Отменено");
    expect(settlementLineStatusLabel(line({ status: "cancelled" }), "de")).toBe("Storniert");
    expect(settlementLineStatusLabel(line({ due_in_full: true }), "de")).toBe("Pauschale, voll fällig");
    // A third-party cost carries its supplier invoice status, worded as on the invoices pages.
    expect(settlementLineStatusLabel(line({ source: "third_party_cost", status: "approved" }), "ru")).toBe("К оплате");
    expect(settlementLineStatusLabel(line({ source: "third_party_cost", status: "overdue" }), "de")).toBe("Überfällig");
    expect(settlementLineStatusLabel(line({ status: "approved" }), "ru")).toBe("Утверждено");
    expect(countDueInFull([line({ due_in_full: true }), line({}), line({ due_in_full: true })])).toBe(2);
  });

  it("maps settlement API errors", () => {
    const notBalanced = new ApiRequestError("x", {
      status: 409,
      body: { error: "termination_settlement_not_balanced" },
    });
    expect(settlementActionErrorMessage(notBalanced, "ru", "fallback")).toContain("не сведён");
    const nothing = new ApiRequestError("x", { status: 422, body: { error: "nothing_to_invoice" } });
    expect(settlementActionErrorMessage(nothing, "de", "fallback")).toContain("nicht berechneten");
    const settled = new ApiRequestError("The termination settlement is already closed", {
      status: 409,
      body: { error: "conflict" },
    });
    expect(settlementActionErrorMessage(settled, "ru", "fallback")).toBe("Расчёт уже закрыт.");
    const draftConflict = new ApiRequestError(
      "A third-party invoice was billed by another draft; reload and try again",
      { status: 409 },
    );
    expect(settlementActionErrorMessage(draftConflict, "ru", "fallback")).toContain("другой черновик");
    expect(settlementActionErrorMessage(draftConflict, "de", "fallback")).toContain("anderen Entwurf");
    const staleConflict = new ApiRequestError("Quote changed; reload and try again", { status: 409 });
    expect(settlementActionErrorMessage(staleConflict, "ru", "fallback")).toContain("изменились");
    expect(settlementActionErrorMessage(staleConflict, "de", "fallback")).toContain("geändert");
    expect(settlementActionErrorMessage(new Error("boom"), "ru", "fallback")).toBe("fallback");
  });

  it("translates backend settlement warning codes and never exposes raw snake_case", () => {
    for (const code of [
      "order_service_amount_invalid",
      "order_service_currency_mismatch",
      "external_invoice_currency_mismatch",
      "unmatched_invoice_lines",
      "some_future_warning_code",
    ]) {
      const ru = settlementWarningLabel(code, "ru");
      const de = settlementWarningLabel(code, "de");
      expect(ru).not.toContain("_");
      expect(de).not.toContain("_");
      expect(ru.length).toBeGreaterThan(10);
      expect(de.length).toBeGreaterThan(10);
    }
    expect(settlementWarningLabel("external_invoice_currency_mismatch", "de")).toContain("Partnerrechnung");
    expect(settlementWarningLabel("unmatched_invoice_lines", "ru")).toContain("строка счёта");
  });
});
