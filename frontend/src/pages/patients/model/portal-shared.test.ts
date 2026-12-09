import { describe, expect, it } from "vitest";

import { t } from "@/lib/i18n";

import {
  formatPortalDate,
  invoiceTypeLabel,
  portalInvoiceHasStornoDocument,
  portalInvoiceLineFigures,
  portalInvoiceNeedsNoPaymentProof,
  portalMollieReturnNotice,
  portalStatusLabel,
  portalThirdPartyPayerLabel,
  portalTranslationDefaultLanguage,
  recommendationDecisionLabel,
  recommendationTypeLabel,
  feedbackStatusLabel,
  formatPortalAverage,
  isOpenOwnServiceRequest,
  PORTAL_REQUEST_DATE_OR_REASON_KEY,
  PORTAL_REQUEST_DATE_PROBLEM_KEYS,
  portalUpcomingServices,
  portalAppointmentPlaceLabel,
  portalDocumentTypeLabels,
  portalDocumentValueLabel,
  portalRequestDateProblem,
  portalRequestNeedsDateOrReason,
  portalServiceStatus,
} from "./portal-shared";
import {
  portalAccountStateLabel,
  portalInvoiceCreditLine,
  portalInvoicesText,
  portalPaymentMethodLabel,
} from "../portal-invoices-page";
import {
  formatPortalAgeYears,
  portalMedicalRecordText,
} from "../portal-medical-record-page";
import { portalRecommendationsText } from "../portal-recommendations-page";

describe("appointment request dates (global QA 2026-11-10)", () => {
  const today = "2026-11-10";

  it("refuses a period that ends before it starts and dates in the past", () => {
    expect(portalRequestDateProblem("2026-11-25", "2026-11-20", today)).toBe("inverted");
    expect(portalRequestDateProblem("2020-01-01", "2020-01-02", today)).toBe("past");
    expect(portalRequestDateProblem("2026-11-09", null, today)).toBe("past");
    expect(portalRequestDateProblem(null, "2026-11-09", today)).toBe("past");
  });

  it("takes today, later days and a request without dates", () => {
    expect(portalRequestDateProblem(today, today, today)).toBeNull();
    expect(portalRequestDateProblem("2026-11-20", "2026-11-25", today)).toBeNull();
    expect(portalRequestDateProblem("", "", today)).toBeNull();
    expect(portalRequestDateProblem(null, undefined, today)).toBeNull();
  });

  it("has a Russian and a German text for both refusals", () => {
    for (const key of Object.values(PORTAL_REQUEST_DATE_PROBLEM_KEYS)) {
      expect(t("ru").uiText[key], key).toBeTruthy();
      expect(t("de").uiText[key], key).toBeTruthy();
      expect(t("ru").uiText[key]).not.toMatch(/preferred_date|must be/);
    }
  });

  it("asks for a date or a reason before sending, as the server does (QA 2026-12-08, T9-09)", () => {
    expect(portalRequestNeedsDateOrReason("", "", "")).toBe(true);
    expect(portalRequestNeedsDateOrReason(null, undefined, "   ")).toBe(true);
    expect(portalRequestNeedsDateOrReason("2031-05-10", "", "")).toBe(false);
    expect(portalRequestNeedsDateOrReason("", "2031-05-12", "")).toBe(false);
    expect(portalRequestNeedsDateOrReason("", "", "Kontrolle")).toBe(false);
    expect(t("ru").uiText[PORTAL_REQUEST_DATE_OR_REASON_KEY]).toBe("Укажите желаемую дату или причину визита.");
    expect(t("de").uiText[PORTAL_REQUEST_DATE_OR_REASON_KEY]).toBeTruthy();
  });
});

describe("formatPortalAverage", () => {
  it("writes the average with a decimal comma, like the staff page", () => {
    expect(formatPortalAverage(5)).toBe("5,0");
    expect(formatPortalAverage(3.5)).toBe("3,5");
    expect(formatPortalAverage(4.94)).toBe("4,9");
  });
});

// Outside a browser the portal labels follow the default language (Russian).
const ru = t("ru");

describe("portalDocumentTypeLabels", () => {
  it("names a type and a category with the same label once", () => {
    // "medical_report" and "report" are both "medical report" in the portal.
    expect(portalDocumentTypeLabels("medical_report", "report")).toEqual([
      portalDocumentValueLabel("medical_report"),
    ]);
  });

  it("keeps a category that says more than the type", () => {
    expect(portalDocumentTypeLabels("passport_scan", "identity")).toEqual([
      portalDocumentValueLabel("passport_scan"),
      portalDocumentValueLabel("identity"),
    ]);
  });

  it("skips an empty category", () => {
    expect(portalDocumentTypeLabels("invoice", null)).toEqual([portalDocumentValueLabel("invoice")]);
    expect(portalDocumentTypeLabels("invoice", " ")).toHaveLength(1);
  });
});

describe("portalAppointmentPlaceLabel", () => {
  it("names clinic and doctor, else the free-text location", () => {
    expect(
      portalAppointmentPlaceLabel({
        provider_name: "Charité Berlin",
        doctor_name: "Dr. Mia Muster",
        location: "Clinic Berlin",
      }),
    ).toBe("Charité Berlin / Dr. Mia Muster");
    expect(
      portalAppointmentPlaceLabel({ provider_name: null, doctor_name: " ", location: "Clinic Berlin" }),
    ).toBe("Clinic Berlin");
    expect(portalAppointmentPlaceLabel({ provider_name: null, doctor_name: null, location: null })).toBe("");
  });
});

describe("feedbackStatusLabel", () => {
  it("names the feedback states instead of an unknown value", () => {
    expect(feedbackStatusLabel("submitted")).toBe(ru.feedback_status_submitted);
    expect(feedbackStatusLabel("reviewed")).toBe(ru.feedback_status_reviewed);
    expect(feedbackStatusLabel("archived")).toBe(ru.feedback_status_archived);
    expect(feedbackStatusLabel("something_else")).toBe(ru.common_unknown_value);
  });
});

describe("portal services (concierge QA 2026-11-12 D-8, D-9)", () => {
  it("counts only the patient's own requests nobody booked yet", () => {
    expect(isOpenOwnServiceRequest({ request_source: "patient_portal", status: "planned" })).toBe(true);
    expect(isOpenOwnServiceRequest({ request_source: "patient_portal", status: "confirmed" })).toBe(false);
    expect(isOpenOwnServiceRequest({ request_source: "staff", status: "planned" })).toBe(false);
  });

  it("calls an own request nobody booked «requested», not «planned» (QA 2026-11-12 S3-14)", () => {
    expect(portalServiceStatus({ request_source: "patient_portal", status: "planned" })).toBe("requested");
    expect(portalServiceStatus({ request_source: "staff", status: "planned" })).toBe("planned");
    expect(portalServiceStatus({ request_source: "patient_portal", status: "booked" })).toBe("booked");
  });

  it("lists open services soonest first, closed ones after", () => {
    const services = [
      { id: "late", status: "confirmed", starts_at: "2026-11-20T09:00:00Z" },
      { id: "done", status: "completed", starts_at: "2026-11-01T09:00:00Z" },
      { id: "no-time", status: "planned", starts_at: null },
      { id: "evening", status: "confirmed", starts_at: "2026-11-14T19:00:00Z" },
      { id: "noon", status: "confirmed", starts_at: "2026-11-14T13:30:00Z" },
    ];
    expect(portalUpcomingServices(services).map((item) => item.id)).toEqual([
      "noon",
      "evening",
      "late",
      "no-time",
    ]);
  });
});

describe("payment proof of a settled invoice (QA 2026-11-15, A-7)", () => {
  it("asks for none on paid, cancelled, fully credited, third-party, or zero-due / advance-covered invoices", () => {
    expect(portalInvoiceNeedsNoPaymentProof({ status: "paid" })).toBe(true);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "cancelled" })).toBe(true);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "sent", display_status: "credited" })).toBe(true);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "sent", third_party_payer: true })).toBe(true);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "sent", balance_due: "500.00", amount_to_pay: "0.00" })).toBe(true);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "overdue", balance_due: "0.00" })).toBe(true);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "sent", display_status: "sent" })).toBe(false);
    expect(portalInvoiceNeedsNoPaymentProof({ status: "overdue", balance_due: "120.00", amount_to_pay: "120.00" })).toBe(false);
  });
});

describe("portalInvoiceHasStornoDocument", () => {
  it("requires a non-null storno_document on detail payloads or has_storno_document === true on list payloads", () => {
    expect(portalInvoiceHasStornoDocument({ status: "cancelled", storno_document: { id: "s1" } })).toBe(true);
    expect(portalInvoiceHasStornoDocument({ status: "cancelled", storno_document: null })).toBe(false);
    expect(portalInvoiceHasStornoDocument({ status: "cancelled", storno_document: null, has_storno_document: true })).toBe(false);
    expect(portalInvoiceHasStornoDocument({ status: "cancelled", has_storno_document: true })).toBe(true);
    expect(portalInvoiceHasStornoDocument({ status: "cancelled", has_storno_document: false })).toBe(false);
    expect(portalInvoiceHasStornoDocument({ status: "cancelled" })).toBe(false);
    expect(portalInvoiceHasStornoDocument({ status: "sent", storno_document: { id: "s1" } })).toBe(false);
  });
});

describe("portalMollieReturnNotice", () => {
  it("tells paid, still processing, not paid and polling error apart", async () => {
    const { portalMollieReturnNotice } = await import("./portal-shared");
    expect(portalMollieReturnNotice("paid", "de")).toEqual({ tone: "success", text: "Zahlung erhalten. Vielen Dank!" });
    expect(portalMollieReturnNotice("open", "ru").tone).toBe("info");
    expect(portalMollieReturnNotice("pending", "ru").tone).toBe("info");
    expect(portalMollieReturnNotice("canceled", "ru")).toEqual({ tone: "error", text: "Оплата не завершена." });
    expect(portalMollieReturnNotice("expired", "de").tone).toBe("error");
    expect(portalMollieReturnNotice("error", "ru").tone).toBe("error");
    expect(portalMollieReturnNotice("error", "de").tone).toBe("error");
    expect(portalMollieReturnNotice("error", "ru").text).not.toEqual(portalMollieReturnNotice("pending", "ru").text);
    expect(portalMollieReturnNotice("paid", "ru", "invoice_closed").tone).toBe("error");
    expect(portalMollieReturnNotice("paid", "de", "invoice_closed").text).toContain("Buchhaltung");
    expect(portalMollieReturnNotice("authorized", "de", "authorized_capture_required").tone).toBe("info");
  });
});

describe("portal invoice line figures (QA E-2 2026-11-30)", () => {
  const labels = { quantity: "Кол-во", unitPrice: "Цена за единицу", discount: "Скидка", net: "нетто", vat: "НДС" };
  const euro = (value: string) => `${Number(value).toFixed(2).replace(".", ",")} €`;

  it("shows the line discount like the PDF so quantity × price − discount + VAT adds up", () => {
    expect(
      portalInvoiceLineFigures(
        { quantity: "2", unit_price: "240.00", vat_rate: "19", discount_percent: "10", discount_amount: "48.00" },
        labels,
        euro,
      ),
    ).toEqual(["Кол-во 2", "Цена за единицу 240,00 €", "Скидка 10 %: −48,00 € нетто", "НДС 19 %"]);
  });

  it("shows no discount on an undiscounted line and only the figures a line has", () => {
    expect(
      portalInvoiceLineFigures({ quantity: "5", unit_price: "95", vat_rate: "19", discount_percent: "0" }, labels, euro),
    ).toEqual(["Кол-во 5", "Цена за единицу 95,00 €", "НДС 19 %"]);
    expect(
      portalInvoiceLineFigures({ quantity: "", unit_price: "", vat_rate: "", discount_percent: null }, labels, euro),
    ).toEqual([]);
  });

  it("keeps the percent when an older discounted line has no stored amount", () => {
    expect(
      portalInvoiceLineFigures({ quantity: "1", unit_price: "100", vat_rate: "0", discount_percent: 12.5 }, labels, euro),
    ).toEqual(["Кол-во 1", "Цена за единицу 100,00 €", "Скидка 12,5 %", "НДС 0 %"]);
  });
});

describe("portal EN and ES localization", () => {
  it("translates portal statuses, types, payer notices, dates, and Mollie return banners in EN and ES", () => {
    expect(portalStatusLabel("overdue", "en")).toBe("Overdue");
    expect(portalStatusLabel("overdue", "es")).toBe("Vencido");
    expect(portalStatusLabel("paid", "en")).toBe("Paid");
    expect(portalStatusLabel("paid", "es")).toBe("Pagado");
    expect(invoiceTypeLabel("interim", "en")).toBe("Interim");
    expect(invoiceTypeLabel("interim", "es")).toBe("Intermedia");
    expect(recommendationTypeLabel("lab_test", "en")).toBe("Lab test");
    expect(recommendationTypeLabel("lab_test", "es")).toBe("Análisis de laboratorio");
    expect(recommendationDecisionLabel("schedule", "en")).toBe("Appointment requested");
    expect(recommendationDecisionLabel("schedule", "es")).toBe("Cita solicitada");
    expect(portalDocumentValueLabel("medical_report", "en")).toBe("Medical report");
    expect(portalDocumentValueLabel("medical_report", "es")).toBe("Informe médico");
    expect(formatPortalDate(null, "en")).toBe("Not set");
    expect(formatPortalDate(null, "es")).toBe("Sin especificar");

    expect(portalThirdPartyPayerLabel("Allianz", false, "en")).toBe("Payable by Allianz");
    expect(portalThirdPartyPayerLabel("Allianz", true, "es")).toBe("Pagado por Allianz");

    expect(portalMollieReturnNotice("paid", "en").text).toBe("Payment received. Thank you!");
    expect(portalMollieReturnNotice("paid", "es").text).toBe("Pago recibido. ¡Muchas gracias!");
    expect(portalMollieReturnNotice("failed", "es").tone).toBe("error");

    expect(portalTranslationDefaultLanguage("es-ES", "de")).toBe("es");
    expect(portalTranslationDefaultLanguage(null, "en")).toBe("en");
  });

  it("provides complete EN and ES copy for medical record, recommendations, and invoices", () => {
    expect(portalMedicalRecordText("en").title).toBe("Medical record");
    expect(portalMedicalRecordText("es").title).toBe("Historia clínica");
    expect(portalMedicalRecordText("en").criticalAllergies).toBe("Medically relevant");
    expect(portalMedicalRecordText("es").criticalAllergies).toBe("Médicamente relevantes");
    expect(formatPortalAgeYears("en", 1)).toBe("1 year");
    expect(formatPortalAgeYears("en", 42)).toBe("42 years");
    expect(formatPortalAgeYears("es", 1)).toBe("1 año");
    expect(formatPortalAgeYears("es", 42)).toBe("42 años");

    expect(portalRecommendationsText("en").title).toBe("Medical recommendations");
    expect(portalRecommendationsText("es").title).toBe("Recomendaciones médicas");
    expect(portalRecommendationsText("en").schedule).toBe("Request appointment");
    expect(portalRecommendationsText("es").schedule).toBe("Solicitar cita");

    expect(portalInvoicesText("en").myInvoices).toBe("My invoices");
    expect(portalInvoicesText("es").myInvoices).toBe("Mis facturas");
    expect(portalPaymentMethodLabel("bank_transfer", "en")).toBe("Bank transfer");
    expect(portalPaymentMethodLabel("bank_transfer", "es")).toBe("Transferencia bancaria");
    expect(portalAccountStateLabel("partially_paid", "en")).toBe("Partially paid");
    expect(portalAccountStateLabel("partially_paid", "es")).toBe("Pagado parcialmente");
    expect(
      portalInvoiceCreditLine(
        { total_gross: 500, credited_amount: 50, currency: "EUR" },
        "es",
        (value) => `${value} €`,
      ),
    ).toBe("500 € menos nota de abono 50 €");
  });
});
