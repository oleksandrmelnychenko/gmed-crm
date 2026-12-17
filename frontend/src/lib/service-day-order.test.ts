import { describe, expect, it } from "vitest";

import { byServiceDay } from "./service-day-order";

describe("byServiceDay", () => {
  it("orders positions by day across services, undated ones last", () => {
    const rows = [
      { name: "hours", service_date: "2026-12-10" },
      { name: "advance" },
      { name: "hours", service_date: "2026-12-09" },
      { name: "care", service_date: "2026-12-10", service_date_to: "2026-12-12" },
      { name: "transfer", service_date: "2026-12-10" },
      { name: "hours", service_date: "2026-12-11" },
      { name: "credit", service_date: null },
    ];
    expect(byServiceDay(rows, (row) => row).map((row) => `${row.name} ${row.service_date ?? "—"}`)).toEqual([
      "hours 2026-12-09",
      "hours 2026-12-10",
      "transfer 2026-12-10",
      "care 2026-12-10",
      "hours 2026-12-11",
      "advance —",
      "credit —",
    ]);
    expect(rows[0].service_date).toBe("2026-12-10");
  });
});
