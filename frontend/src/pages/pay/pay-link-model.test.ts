import { describe, expect, it } from "vitest";

import {
  PAY_TEXT,
  PayLinkError,
  formatPayAmount,
  payLangFrom,
  payLinkMessage,
  payLinkStartErrorMessage,
  type PayLang,
  type PayLinkInfo,
} from "./pay-link-model";

const info = (state: PayLinkInfo["state"], booking_problem?: PayLinkInfo["booking_problem"]): PayLinkInfo => ({
  invoice_number: "RE-2026-0001",
  amount_to_pay: "119.00",
  currency: "EUR",
  state,
  ...(booking_problem !== undefined ? { booking_problem } : {}),
});

describe("pay link page model", () => {
  it("picks the first supported browser language, German otherwise", () => {
    expect(payLangFrom(["uk-UA", "ru"])).toBe("uk");
    expect(payLangFrom(["fr-FR", "en-US"])).toBe("en");
    expect(payLangFrom(["fr-FR"])).toBe("de");
    expect(payLangFrom([])).toBe("de");
  });

  it("shows the pay button only while the invoice is payable", () => {
    expect(payLinkMessage(info("payable"), "de")).toBeNull();
    expect(payLinkMessage(info("paid"), "de")).toContain("bezahlt");
    expect(payLinkMessage(info("closed"), "ru")).toContain("нечего");
    expect(payLinkMessage(info("unavailable"), "en")).toContain("not available");
  });

  it("says the payment is processing while Mollie confirms it", () => {
    expect(payLinkMessage(info("processing"), "uk")).toContain("обробляється");
    expect(payLinkMessage(info("paid"), "uk")).toContain("оплачено");
  });

  it("explains booking problems in all 4 languages without inviting another payment", () => {
    const langs: PayLang[] = ["de", "en", "ru", "uk"];
    for (const lang of langs) {
      const msg = payLinkMessage(info("booking_problem", "invoice_closed"), lang);
      expect(msg).toBeTruthy();
      expect(msg).toContain("Mollie");
      expect(msg).toContain("GMED");
      expect(msg).not.toBe(PAY_TEXT[lang].closed);
    }
    expect(payLinkMessage(info("booking_problem", "authorized_capture_required"), "en")).toContain("Mollie");
  });

  it("localizes 409 checkout conflicts separately from generic failures", () => {
    const langs: PayLang[] = ["de", "en", "ru", "uk"];
    for (const lang of langs) {
      expect(payLinkStartErrorMessage(new PayLinkError(409, "mollie_payment_in_progress"), lang))
        .toBe(PAY_TEXT[lang].paymentInProgress);
      expect(payLinkStartErrorMessage(new PayLinkError(409, "mollie_nothing_due"), lang))
        .toBe(PAY_TEXT[lang].nothingDue);
      expect(payLinkStartErrorMessage(new PayLinkError(409, "invoice_not_payable"), lang))
        .toBe(PAY_TEXT[lang].nothingDue);
      expect(payLinkStartErrorMessage(new PayLinkError(500), lang))
        .toBe(PAY_TEXT[lang].failed);
      expect(PAY_TEXT[lang].checkStatus).toBeTruthy();
    }
  });

  it("formats the amount in the page language", () => {
    expect(formatPayAmount("119.00", "EUR", "de").replace(/\s/g, " ")).toBe("119,00 €");
    expect(formatPayAmount("1234.5", "EUR", "en")).toBe("€1,234.50");
  });
});
