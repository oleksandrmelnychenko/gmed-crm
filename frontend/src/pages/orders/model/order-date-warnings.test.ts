import { describe, expect, it } from "vitest";

import {
  appointmentDateWarning,
  orderPeriodPastWarning,
  prepaymentDuePastWarning,
} from "./order-date-warnings";

const today = "2026-12-09";

describe("orderPeriodPastWarning", () => {
  it("warns when the programme already ended (QA T2-12)", () => {
    expect(orderPeriodPastWarning({ date_from: "2020-01-01", date_to: "2020-01-05" }, today, "ru")).toBe(
      "Окончание программы уже в прошлом.",
    );
    expect(orderPeriodPastWarning({ date_from: "2026-12-01", date_to: "2026-12-08" }, today, "de")).toBe(
      "Das Programmende liegt in der Vergangenheit.",
    );
  });

  it("stays quiet for a running or future period, an empty end or inverted dates (they have their own error)", () => {
    expect(orderPeriodPastWarning({ date_from: "2026-12-01", date_to: today }, today, "ru")).toBeNull();
    expect(orderPeriodPastWarning({ date_from: "2026-12-14", date_to: "2026-12-18" }, today, "ru")).toBeNull();
    expect(orderPeriodPastWarning({ date_from: "2026-12-14", date_to: "" }, today, "ru")).toBeNull();
    expect(orderPeriodPastWarning({ date_from: "2026-12-05", date_to: "2026-12-01" }, today, "ru")).toBeNull();
  });
});

describe("prepaymentDuePastWarning", () => {
  it("warns for a due date before today, not for today or later", () => {
    expect(prepaymentDuePastWarning("2026-12-01", today, "ru")).toBe("Срок оплаты уже в прошлом.");
    expect(prepaymentDuePastWarning("2026-12-01T12:00:00Z", today, "de")).toBe(
      "Die Zahlungsfrist liegt in der Vergangenheit.",
    );
    expect(prepaymentDuePastWarning(today, today, "ru")).toBeNull();
    expect(prepaymentDuePastWarning(null, today, "ru")).toBeNull();
  });
});

describe("appointmentDateWarning", () => {
  const period = { date_from: "2026-12-14", date_to: "2026-12-18" };

  it("warns for a past date first", () => {
    expect(appointmentDateWarning("2026-12-01", period, today, "ru")).toBe("Дата уже в прошлом.");
  });

  it("warns for a date outside the order period", () => {
    expect(appointmentDateWarning("2026-12-10", period, today, "ru")).toBe(
      "Дата вне периода заказа (14.12.2026 – 18.12.2026).",
    );
    expect(appointmentDateWarning("2026-12-20", period, today, "de")).toBe(
      "Das Datum liegt außerhalb des Auftragszeitraums (14.12.2026 – 18.12.2026).",
    );
  });

  it("stays quiet inside the period, without a period or without a date", () => {
    expect(appointmentDateWarning("2026-12-14", period, today, "ru")).toBeNull();
    expect(appointmentDateWarning("2026-12-30", {}, today, "ru")).toBeNull();
    expect(appointmentDateWarning("", period, today, "ru")).toBeNull();
  });
});
