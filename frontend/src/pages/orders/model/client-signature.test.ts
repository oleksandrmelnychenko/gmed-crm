import { describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/lib/api";
import { t } from "@/lib/i18n";
import { ORDER_API_ERROR_KEYS } from "@/lib/order-api-errors";

import {
  SignedTermsChangeCancelled,
  clientSignatureNote,
  documentMatchesOrderTerms,
  isSignedTermsChange,
  signedTermsBudgetBufferNote,
  signedTermsChangeConfirmText,
  withSignedTermsConfirmation,
} from "./client-signature";
import type { OrderClientSignature } from "./types";

const refusal = () => new ApiRequestError("Клиент подписал заказ …", {
  status: 409,
  code: "order_signed_terms_change",
  body: {
    error: "order_signed_terms_change",
    signed_total_label: "889,15 €",
    new_total_label: "1.002,20 €",
  },
});

const signature = (overrides: Partial<OrderClientSignature> = {}): OrderClientSignature => ({
  signed_total: "889.15",
  signed_date_from: "2026-10-25",
  signed_date_to: "2026-10-30",
  signed_at: "2026-10-12T10:00:00Z",
  signed_document_id: "doc-1",
  terms_changed_at: null,
  changes_await_signature: false,
  ...overrides,
});

describe("the client's signature covers the signed terms (QA C3-01)", () => {
  it("has a German and a Russian text for both refusals", () => {
    for (const code of ["order_signed_terms_change", "order_document_outdated"]) {
      const key = ORDER_API_ERROR_KEYS[code];
      expect(t("de").uiText[key], code).toBeTruthy();
      expect(t("ru").uiText[key], code).toBeTruthy();
    }
    expect(t("ru").uiText.api_orders_signed_terms_change).toContain("{signed_total_label}");
    expect(t("de").uiText.api_orders_signed_terms_change).toContain("{new_total_label}");
  });

  it("recognises only the refusal of a signed terms change", () => {
    expect(isSignedTermsChange(refusal())).toBe(true);
    expect(isSignedTermsChange(new ApiRequestError("x", { status: 409, code: "other" }))).toBe(false);
    expect(isSignedTermsChange(new Error("x"))).toBe(false);
  });

  it("sends the change again with the confirmation after a yes", async () => {
    const attempt = vi.fn(async (confirm: boolean) => {
      if (!confirm) throw refusal();
      return "saved";
    });
    const ask = vi.fn(() => true);
    await expect(withSignedTermsConfirmation(attempt, ask)).resolves.toBe("saved");
    expect(attempt.mock.calls).toEqual([[false], [true]]);
    expect(ask).toHaveBeenCalledOnce();
  });

  it("keeps the signature after a no and does not resend", async () => {
    const attempt = vi.fn(async () => {
      throw refusal();
    });
    await expect(withSignedTermsConfirmation(attempt, () => false)).rejects.toBeInstanceOf(
      SignedTermsChangeCancelled,
    );
    expect(attempt).toHaveBeenCalledOnce();
  });

  it("passes other errors through without asking", async () => {
    const ask = vi.fn(() => true);
    await expect(
      withSignedTermsConfirmation(async () => {
        throw new Error("network");
      }, ask),
    ).rejects.toThrow("network");
    expect(ask).not.toHaveBeenCalled();
  });

  it("names the signed total and the screen's own new total", () => {
    const text = signedTermsChangeConfirmText(refusal(), 1317.55);
    expect(text).toContain("889,15");
    expect(text).toMatch(/1\.317,55/);
    expect(signedTermsChangeConfirmText(refusal(), null)).toMatch(/1\.002,20/);
  });

  it("never names a screen total of 0,00 € over the server's new total", () => {
    const text = signedTermsChangeConfirmText(refusal(), 0);
    expect(text).toMatch(/1\.002,20/);
    expect(text).not.toContain("0,00 €");
  });

  it("says what changes when the totals stay equal", () => {
    const text = signedTermsChangeConfirmText(new ApiRequestError("refused", {
      status: 409,
      body: {
        signed_total_label: "889,15 €",
        new_total_label: "889,15 €",
        changed_terms: ["prepayment"],
        signed_prepayment_label: "100,00 €",
        new_prepayment_label: "800,00 €",
      },
    }), null);
    expect(text).toContain("100,00 € → 800,00 €");
    expect(text).not.toContain("{");
  });

  it("counts only order documents made after the last change of the terms", () => {
    expect(documentMatchesOrderTerms("2026-10-12T09:00:00Z", null)).toBe(true);
    expect(documentMatchesOrderTerms("2026-10-12T09:00:00Z", "2026-10-12T10:00:00Z")).toBe(false);
    expect(documentMatchesOrderTerms("2026-10-12T11:00:00Z", "2026-10-12T10:00:00Z")).toBe(true);
    expect(documentMatchesOrderTerms(null, "2026-10-12T10:00:00Z")).toBe(false);
    // Made at the moment of the change counts, as on the server (documents.rs sets it so).
    expect(documentMatchesOrderTerms("2026-10-12T10:00:00Z", "2026-10-12T10:00:00Z")).toBe(true);
  });

  it("says that changes wait for the client's signature after a reset", () => {
    const note = clientSignatureNote(
      signature({ terms_changed_at: "2026-10-12T11:00:00Z", changes_await_signature: true }),
      false,
      "1002.20",
      "EUR",
      0,
    );
    expect(note?.tone).toBe("warning");
    expect(note?.text).toContain("889,15");
    expect(note?.text).toContain("12.10.2026");
  });

  it("shows the signed total next to billing actuals and nothing when they match", () => {
    const actuals = clientSignatureNote(signature(), true, "1147.98", "EUR", 735.49);
    expect(actuals?.tone).toBe("info");
    expect(actuals?.text).toContain("889,15");
    expect(actuals?.text).toMatch(/1\.147,98/);
    expect(clientSignatureNote(signature(), true, "889.15", "EUR", 0)).toBeNull();
    expect(clientSignatureNote(null, true, "889.15", "EUR", 0)).toBeNull();
  });

  it("names the delivered part apart from the order total with planned lines (QA T2-09)", () => {
    const note = clientSignatureNote(signature(), true, "1786.99", "EUR", 1374.49);
    expect(note?.text).toMatch(/1\.786,99/);
    expect(note?.text).toMatch(/1\.374,49/);
    expect(note?.text.indexOf("1.374,49")).toBeGreaterThan(note?.text.indexOf("1.786,99") ?? -1);
  });
});

describe("signedTermsBudgetBufferNote", () => {
  const refusalWith = (body: Record<string, unknown>) =>
    new ApiRequestError("refused", { status: 409, code: "order_signed_terms_change", body });

  it("counts only GMED's own services, not pass-through costs (QA T1-23)", () => {
    // Gross 2.662,51 → 5.162,51 because of a 2.500 pass-through line: +93,9 %;
    // the own services grew from 2.662,51 to 2.800,00 only.
    const note = signedTermsBudgetBufferNote(refusalWith({
      signed_total: "2662.51",
      new_total: "5162.51",
      signed_own_total: "2662.51",
      new_own_total: "2800.00",
    }), "ru");
    expect(note).toContain("Отклонение +5,2 %");
    expect(note).toContain("в пределах буфера");
  });

  it("falls back to the gross totals of an older refusal", () => {
    const note = signedTermsBudgetBufferNote(refusalWith({
      signed_total: "1000",
      new_total: "1300",
    }), "de");
    expect(note).toContain("Abweichung +30,0 %");
    expect(note).toContain("über dem Budgetpuffer");
  });

  it("gives no note without own services signed", () => {
    expect(signedTermsBudgetBufferNote(refusalWith({
      signed_total: "2500",
      new_total: "2700",
      signed_own_total: "0",
      new_own_total: "200",
    }), "ru")).toBeNull();
  });
});
