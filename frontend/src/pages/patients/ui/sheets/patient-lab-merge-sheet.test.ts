import { describe, expect, it } from "vitest";

import { defaultLabMergeTarget } from "./patient-lab-merge-sheet";

describe("defaultLabMergeTarget", () => {
  it("keeps the name that carries both spellings", () => {
    expect(defaultLabMergeTarget(["GOT", "GOT (ASAT)"])).toBe("GOT (ASAT)");
    expect(defaultLabMergeTarget(["Gamma-GT", "GGT"])).toBe("Gamma-GT");
  });

  it("keeps the first name when they are equally long", () => {
    expect(defaultLabMergeTarget(["PSA", "psa"])).toBe("PSA");
  });
});
