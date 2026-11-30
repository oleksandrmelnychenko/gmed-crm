import { describe, expect, it } from "vitest";

import type { LeadRepresentative } from "../data/lead-portal-intake-api";
import { soleCustodyChoices, soleCustodyNeedsChoice } from "./lead-custody";

function person(id: string, first: string, last: string, relation: string, slot: string | null): LeadRepresentative {
  return {
    id,
    slot,
    role: "legal_representative",
    relation,
    first_name: first,
    last_name: last,
  } as LeadRepresentative;
}

describe("sole custody choice (QA 2026-11-30, B-3)", () => {
  it("offers every parent, not only the first one, and no guardian", () => {
    const choices = soleCustodyChoices({
      representatives: [
        person("p1", "Jonas", "Becker", "father", "rep1"),
        person("p2", "Maria", "Becker", "mother", "rep2"),
        person("g1", "Vera", "Vormund", "guardian", null),
      ],
    });
    expect(choices).toEqual([
      { id: "p1", name: "Jonas Becker" },
      { id: "p2", name: "Maria Becker" },
    ]);
    expect(soleCustodyNeedsChoice(choices)).toBe(true);
  });

  it("asks nothing with one parent on file", () => {
    const choices = soleCustodyChoices({ representatives: [person("p1", "Anna", "Muster", "mother", "rep1")] });
    expect(soleCustodyNeedsChoice(choices)).toBe(false);
  });
});
