import { describe, expect, it } from "vitest";

import {
  buildVisitDateWarnings,
  visitDateWarningText,
} from "./visit-date-warnings";

describe("buildVisitDateWarnings (QA T2-12)", () => {
  const today = "2026-12-09";

  it("warns in RU and DE when an open planned or confirmed visit is dated in the past", () => {
    for (const status of ["planned", "confirmed"]) {
      const warnings = buildVisitDateWarnings({
        status,
        date: "2026-12-01",
        today,
      });
      expect(warnings).toHaveLength(1);
      expect(warnings[0].kind).toBe("past_date");
      expect(visitDateWarningText(warnings[0], "ru")).toBe(
        "Дата приёма в прошлом (01.12.2026).",
      );
      expect(visitDateWarningText(warnings[0], "de")).toBe(
        "Das Termindatum liegt in der Vergangenheit (01.12.2026).",
      );
    }
  });

  it("does not warn for today or future dates, nor for non-open statuses", () => {
    expect(
      buildVisitDateWarnings({ status: "planned", date: today, today }),
    ).toEqual([]);
    expect(
      buildVisitDateWarnings({ status: "confirmed", date: "2026-12-15", today }),
    ).toEqual([]);
    for (const status of ["in_progress", "completed", "cancelled", null, undefined]) {
      expect(
        buildVisitDateWarnings({ status, date: "2026-12-01", today }),
      ).toEqual([]);
    }
  });

  it("warns when a visit date or multi-day end date falls outside the order period", () => {
    const orderPeriod = { dateFrom: "2026-12-10", dateTo: "2026-12-20" };

    // Inside inclusive bounds -> no warning
    expect(
      buildVisitDateWarnings({
        status: "planned",
        date: "2026-12-10",
        endDate: "2026-12-20",
        orderPeriod,
        today,
      }),
    ).toEqual([]);

    // Before dateFrom
    const before = buildVisitDateWarnings({
      status: "planned",
      date: "2026-12-09",
      orderPeriod,
      today,
    });
    expect(before).toHaveLength(1);
    expect(before[0].kind).toBe("outside_order_period");
    expect(visitDateWarningText(before[0], "ru")).toBe(
      "Дата приёма вне периода заказа (10.12.2026 – 20.12.2026).",
    );
    expect(visitDateWarningText(before[0], "de")).toBe(
      "Das Termindatum liegt außerhalb des Auftragszeitraums (10.12.2026 – 20.12.2026).",
    );

    // Multi-day visit starts inside the period but ends after dateTo
    const spanningPastEnd = buildVisitDateWarnings({
      status: "confirmed",
      date: "2026-12-19",
      endDate: "2026-12-22",
      orderPeriod,
      today,
    });
    expect(spanningPastEnd.map((warning) => warning.kind)).toEqual([
      "outside_order_period",
    ]);
  });

  it("handles one-sided order periods (dateFrom only or dateTo only)", () => {
    const fromOnly = buildVisitDateWarnings({
      status: "planned",
      date: "2026-12-10",
      orderPeriod: { dateFrom: "2026-12-12", dateTo: null },
      today,
    });
    expect(fromOnly).toHaveLength(1);
    expect(visitDateWarningText(fromOnly[0], "ru")).toBe(
      "Дата приёма раньше начала периода заказа (с 12.12.2026).",
    );
    expect(visitDateWarningText(fromOnly[0], "de")).toBe(
      "Das Termindatum liegt vor dem Beginn des Auftragszeitraums (ab 12.12.2026).",
    );

    const toOnly = buildVisitDateWarnings({
      status: "planned",
      date: "2026-12-21",
      orderPeriod: { dateFrom: null, dateTo: "2026-12-20" },
      today,
    });
    expect(toOnly).toHaveLength(1);
    expect(visitDateWarningText(toOnly[0], "ru")).toBe(
      "Дата приёма позже окончания периода заказа (до 20.12.2026).",
    );
    expect(visitDateWarningText(toOnly[0], "de")).toBe(
      "Das Termindatum liegt nach dem Ende des Auftragszeitraums (bis 20.12.2026).",
    );
  });

  it("emits both warnings when an open visit is both in the past and outside the order period", () => {
    const warnings = buildVisitDateWarnings({
      status: "confirmed",
      date: "2026-12-05",
      orderPeriod: { dateFrom: "2026-12-10", dateTo: "2026-12-20" },
      today,
    });
    expect(warnings.map((warning) => warning.kind)).toEqual([
      "past_date",
      "outside_order_period",
    ]);
  });

  it("ignores empty or invalid dates safely", () => {
    expect(
      buildVisitDateWarnings({
        status: "planned",
        date: "",
        orderPeriod: { dateFrom: "2026-12-10", dateTo: "2026-12-20" },
        today,
      }),
    ).toEqual([]);
    expect(
      buildVisitDateWarnings({
        status: "planned",
        date: "not-a-date",
        today,
      }),
    ).toEqual([]);
  });
});
