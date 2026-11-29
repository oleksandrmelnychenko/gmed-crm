import { describe, expect, it } from "vitest";

import { localizeExternalInvoiceAllocationError } from "./external-invoice-allocation-sheet";
import {
  localizedOrderGroupError,
  orderGroupStatusLabel,
  orderPayerRoleWithoutEntity,
} from "./order-group-panel";

const tx = (...texts: [ru: string, de: string]) => texts[0];
const txDe = (...texts: [ru: string, de: string]) => texts[1];

describe("orderGroupStatusLabel", () => {
  it("shows order statuses in the staff language instead of raw values", () => {
    expect(orderGroupStatusLabel("active", tx)).toBe("Активен");
    expect(orderGroupStatusLabel("cancelled", tx)).toBe("Отменён");
    expect(orderGroupStatusLabel("paused", txDe)).toBe("Pausiert");
    expect(orderGroupStatusLabel("future_status", tx)).toBe("future_status");
  });
});

describe("localizedOrderGroupError", () => {
  it("translates grouping errors of the server", () => {
    expect(
      localizedOrderGroupError("Only a standalone order can be grouped under a head", tx),
    ).toBe("В группу можно добавить только отдельный заказ.");
    expect(localizedOrderGroupError("Insufficient permissions", txDe)).toBe(
      "Für diese Aktion fehlen die Berechtigungen.",
    );
    expect(localizedOrderGroupError("Unexpected", tx)).toBe("Unexpected");
  });
});

describe("orderPayerRoleWithoutEntity", () => {
  it("flags a payer role chosen without a relative, payer PID, or payer name", () => {
    expect(
      orderPayerRoleWithoutEntity({ relationId: "", patientPid: "  ", name: "", role: "cost_bearer" }),
    ).toBe(true);
    expect(
      orderPayerRoleWithoutEntity({ relationId: "", patientPid: "", name: "", role: "" }),
    ).toBe(false);
    expect(
      orderPayerRoleWithoutEntity({ relationId: "rel-1", patientPid: "", name: "", role: "cost_bearer" }),
    ).toBe(false);
    expect(
      orderPayerRoleWithoutEntity({ relationId: "", patientPid: "P-100", name: "", role: "contracting_party" }),
    ).toBe(false);
    expect(
      orderPayerRoleWithoutEntity({ relationId: "", patientPid: "", name: "Max Muster", role: "invoice_address" }),
    ).toBe(false);
  });
});

describe("localizeExternalInvoiceAllocationError", () => {
  it("translates allocation errors into RU and DE instead of leaking raw English", () => {
    const cases = [
      "Allocation exceeds remaining external receivable",
      "Allocation exceeds adjusted patient invoice total",
      "Patient invoice is not eligible for allocation",
      "Invoices must share order, patient and currency",
      "Active allocation not found",
      "External invoice has no allocatable patient receivable",
    ];
    for (const message of cases) {
      const ru = localizeExternalInvoiceAllocationError(new Error(message), "ru", "fallback");
      const de = localizeExternalInvoiceAllocationError(new Error(message), "de", "fallback");
      expect(ru).not.toBe(message);
      expect(de).not.toBe(message);
    }
    expect(
      localizeExternalInvoiceAllocationError(Object.assign(new Error("Forbidden"), { status: 403 }), "ru", "fallback"),
    ).toBe("Недостаточно прав для этого действия.");
    expect(localizeExternalInvoiceAllocationError(null, "de", "Fallback DE")).toBe("Fallback DE");
  });
});
