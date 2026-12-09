import { describe, expect, it } from "vitest";

import {
  PAY_LANGS,
  PAY_TEXT,
  PayLinkError,
  formatPayAmount,
  initialPayLang,
  payLangFrom,
  payLinkMessage,
  payLinkStartErrorMessage,
  storePayLang,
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
    expect(payLangFrom(["ru-RU", "en"])).toBe("ru");
    expect(payLangFrom(["fr-FR", "en-US"])).toBe("en");
    expect(payLangFrom(["fr-FR"])).toBe("de");
    expect(payLangFrom([])).toBe("de");
  });

  it("offers no Ukrainian: a Ukrainian browser or kept choice reads the next language (owner 2026-12-09, QA T9-15)", () => {
    expect(payLangFrom(["uk-UA", "ru"])).toBe("ru");
    expect(payLangFrom(["uk"])).toBe("de");
    const data = new Map<string, string>([["gmed_pay_link_lang", "uk"]]);
    const storage = { getItem: (key: string) => data.get(key) ?? null, setItem: (key: string, value: string) => void data.set(key, value) };
    expect(initialPayLang(storage, ["en-GB"])).toBe("en");
    expect(PAY_LANGS.map((option) => option.label)).toEqual(["DE", "EN", "RU"]);
  });

  it("keeps the language chosen on the page over the browser's (QA 2026-12-08, T9-16)", () => {
    const data = new Map<string, string>();
    const storage = { getItem: (key: string) => data.get(key) ?? null, setItem: (key: string, value: string) => void data.set(key, value) };
    expect(initialPayLang(storage, ["ru-RU"])).toBe("ru");
    storePayLang(storage, "en");
    expect(initialPayLang(storage, ["ru-RU"])).toBe("en");
    data.set("gmed_pay_link_lang", "fr");
    expect(initialPayLang(storage, ["en-GB"])).toBe("en");
    const blocked = { getItem: () => { throw new Error("blocked"); }, setItem: () => { throw new Error("blocked"); } };
    expect(initialPayLang(blocked, ["ru"])).toBe("ru");
    expect(() => storePayLang(blocked, "de")).not.toThrow();
    expect(initialPayLang(null, [])).toBe("de");
    expect(PAY_LANGS.map((option) => option.value)).toEqual(["de", "en", "ru"]);
    for (const option of PAY_LANGS) expect(PAY_TEXT[option.value].language).toBeTruthy();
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
