import { describe, expect, it } from "vitest";

import { basketQueuePatientLabel, basketQueuePeriod, canReadBasketBillingQueue, orderBasketHref, patientBillingHref } from "./model";

describe("basket billing queue", () => {
  it("opens the order's basket and the patient's consolidated billing workspace", () => {
    expect(orderBasketHref("o-1")).toBe("/orders/o-1?section=commercial&sub=basket");
    expect(patientBillingHref("p-1")).toBe("/patients/p-1?tab=billing");
  });

  it("is read by Billing, CEO, CEO assistant and PM only", () => {
    expect(canReadBasketBillingQueue("billing")).toBe(true);
    expect(canReadBasketBillingQueue("patient_manager")).toBe(true);
    expect(canReadBasketBillingQueue("concierge")).toBe(false);
    expect(canReadBasketBillingQueue(null)).toBe(false);
  });

  it("shows a period, a single day once and a dash without days", () => {
    const format = (day: string) => day.split("-").reverse().join(".");
    expect(basketQueuePeriod({ first_day: "2026-12-01", last_day: "2026-12-03" }, format)).toBe("01.12.2026 – 03.12.2026");
    expect(basketQueuePeriod({ first_day: "2026-12-01", last_day: "2026-12-01" }, format)).toBe("01.12.2026");
    expect(basketQueuePeriod({ first_day: null, last_day: null }, format)).toBe("—");
  });

  it("labels the patient with name and number", () => {
    expect(basketQueuePatientLabel({ patient_name: "Anna Test", patient_pid: "P-0001" })).toBe("Anna Test · P-0001");
    expect(basketQueuePatientLabel({ patient_name: " ", patient_pid: null })).toBe("—");
  });
});
