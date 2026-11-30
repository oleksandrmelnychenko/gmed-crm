import { describe, expect, it } from "vitest";

import {
  groupPortalClosureItems,
  portalClosureItemKey,
  portalClosureItemLabel,
  portalClosureKindLabel,
} from "./patient-portal-closure-model";

describe("patient portal closure model", () => {
  it("groups items in the dialog's order and leaves empty groups out", () => {
    const groups = groupPortalClosureItems([
      { kind: "chat", id: "u1", label: "Anna" },
      { kind: "document", id: "d1", label: "Befund.pdf" },
      { kind: "invoice", id: "i1", label: "R-1" },
      { kind: "document", id: "d2", label: "Brief.pdf" },
    ]);
    expect(groups.map((group) => group.kind)).toEqual(["document", "invoice", "chat"]);
    expect(groups[0].items.map((item) => item.id)).toEqual(["d1", "d2"]);
  });

  it("names clinical sections and kinds in RU and DE", () => {
    expect(portalClosureItemLabel({ kind: "clinical", id: "diagnoses" }, "ru")).toBe("Диагнозы");
    expect(portalClosureItemLabel({ kind: "clinical", id: "lab_results" }, "de")).toBe("Laborwerte");
    expect(portalClosureItemLabel({ kind: "document", id: "d", label: " " }, "de")).toBe("—");
    expect(portalClosureKindLabel("invoice", "de")).toBe("Rechnungen und Zahlungen");
    expect(portalClosureKindLabel("order", "ru")).toBe("Заказы и планы");
  });

  it("keys items case-insensitively by kind and id", () => {
    expect(portalClosureItemKey({ kind: "document", id: "AB-1" })).toBe("document:ab-1");
  });
});
