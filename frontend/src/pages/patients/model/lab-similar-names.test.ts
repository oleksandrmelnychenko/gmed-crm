import { describe, expect, it } from "vitest";

import { similarLabNames } from "./lab-similar-names";

const use = (name: string, ...units: string[]) => ({ name, units });

describe("similarLabNames", () => {
  it("finds misread letters and abbreviations", () => {
    expect(similarLabNames([
      use("Transferin", "g/L"), use("Transferrin", "g/l"),
      use("Procalcitonin (PCT)", "%"), use("PCT", "%"),
      use("Kreatinin (S)", "mg/dl"), use("Kreatinin", "mg/dl"),
      use("Eisen", "µg/dl"),
    ])).toEqual([["Transferin", "Transferrin"], ["Procalcitonin (PCT)", "PCT"], ["Kreatinin (S)", "Kreatinin"]]);
  });

  it("does not propose other analytes", () => {
    expect(similarLabNames([
      use("Vitamin B1", "ng/l"), use("Vitamin B12", "ng/l"),
      use("Immunglobulin A", "g/l"), use("Immunglobulin G", "g/l"),
      use("Albumin", "%"), use("Albumin (S)", "g/l"),
      use("alpha-1-Globulin", "%"), use("alpha-2-Globulin", "%"),
    ])).toEqual([]);
  });
});
