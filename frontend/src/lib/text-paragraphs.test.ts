import { describe, expect, it } from "vitest";
import { textParagraphs } from "./text-paragraphs";

describe("textParagraphs", () => {
  it("splits at blank lines and keeps single line breaks", () => {
    expect(textParagraphs("Leber: unauffällig\nMilz: 11 cm\n\n\nBeurteilung:\r\nkein Befund  ")).toEqual([
      "Leber: unauffällig\nMilz: 11 cm",
      "Beurteilung:\nkein Befund",
    ]);
  });

  it("treats whitespace-only lines as paragraph breaks and drops empty input", () => {
    expect(textParagraphs("A\n   \nB")).toEqual(["A", "B"]);
    expect(textParagraphs("  \n\n ")).toEqual([]);
    expect(textParagraphs(null)).toEqual([]);
  });
});
