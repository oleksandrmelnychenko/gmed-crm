import { describe, expect, it } from "vitest";

import { formatPayAmount, payLangFrom, payLinkMessage, type PayLinkInfo } from "./pay-link-model";

const info = (state: PayLinkInfo["state"]): PayLinkInfo => ({
  invoice_number: "RE-2026-0001",
  amount_to_pay: "119.00",
  currency: "EUR",
  state,
});

describe("pay link page model", () => {
  it("picks the first supported browser language, German otherwise", () => {
    expect(payLangFrom(["uk-UA", "ru"])).toBe("uk");
    expect(payLangFrom(["fr-FR", "en-US"])).toBe("en");
    expect(payLangFrom(["fr-FR"])).toBe("de");
    expect(payLangFrom([])).toBe("de");
  });

  it("shows the pay button only while the invoice is payable", () => {
    expect(payLinkMessage(info("payable"), false, "de")).toBeNull();
    expect(payLinkMessage(info("paid"), false, "de")).toContain("bezahlt");
    expect(payLinkMessage(info("closed"), false, "ru")).toContain("нечего");
    expect(payLinkMessage(info("unavailable"), false, "en")).toContain("not available");
  });

  it("says the payment is processing after the return while it is still open", () => {
    expect(payLinkMessage(info("payable"), true, "uk")).toContain("обробляється");
    expect(payLinkMessage(info("paid"), true, "uk")).toContain("оплачено");
  });

  it("formats the amount in the page language", () => {
    expect(formatPayAmount("119.00", "EUR", "de").replace(/\s/g, " ")).toBe("119,00 €");
    expect(formatPayAmount("1234.5", "EUR", "en")).toBe("€1,234.50");
  });
});
