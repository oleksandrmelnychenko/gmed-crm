import { describe, expect, it } from "vitest";

import { documentTypeOptions } from "./document-type-options";

describe("documentTypeOptions", () => {
  const stored = ["Arztbrief", "arztbrief", "medical_arztbrief", "medical_radiology_report", "patient_upload", "Attest"];

  it.each(["de", "ru"] as const)("offers every name once (%s)", (lang) => {
    const names = documentTypeOptions(stored, lang).map((type) => type.label.toLowerCase());
    expect(new Set(names).size).toBe(names.length);
  });

  it("offers the program code of a type and keeps an office's own type", () => {
    const options = documentTypeOptions(stored, "de");
    expect(options.filter((type) => type.label === "Arztbrief")).toEqual([
      { value: "arztbrief", label: "Arztbrief" },
    ]);
    expect(options).toContainEqual({ value: "Attest", label: "Attest" });
  });

  it("keeps the document's own type selectable", () => {
    const options = documentTypeOptions(stored, "de", { current: "medical_arztbrief" });
    expect(options.filter((type) => type.label === "Arztbrief")).toEqual([
      { value: "medical_arztbrief", label: "Arztbrief" },
    ]);
  });

  it("offers coded types, but no upload placeholders, for several documents at once", () => {
    const values = documentTypeOptions(stored, "de", { specificOnly: true }).map((type) => type.value);
    expect(values).toContain("arztbrief");
    expect(values).not.toContain("patient_upload");
  });
});
