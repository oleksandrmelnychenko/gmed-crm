import { describe, expect, it } from "vitest";

import { mainDiagnosesFirst } from "./diagnosis-order";

describe("mainDiagnosesFirst", () => {
  it("puts main diagnoses first, then secondary, keeping the order within a kind", () => {
    const items = [
      { id: "s1", kind: "secondary" },
      { id: "p1", kind: "prozedur" },
      { id: "m1", kind: "main" },
      { id: "s2", kind: "secondary" },
      { id: "m2", kind: "main" },
    ];
    expect(mainDiagnosesFirst(items).map((item) => item.id)).toEqual(["m1", "m2", "s1", "s2", "p1"]);
  });
});
