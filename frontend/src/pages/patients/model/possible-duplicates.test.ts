import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import { possibleDuplicatePatients, possibleDuplicatesLabel } from "./possible-duplicates";

function conflict(body: Record<string, unknown>) {
  return new ApiRequestError("A patient with the same name and birth date already exists", {
    status: 409,
    code: String(body.error ?? ""),
    body,
  });
}

describe("possibleDuplicatePatients", () => {
  it("reads the patients the server named (QA T6-03)", () => {
    const error = conflict({
      error: "patient_possible_duplicate",
      duplicates: [
        { patient_id: "P-0001", name: "Mia Muster", id: "synthetic-id" },
        { patient_id: "P-0002", name: "Mia Muster" },
      ],
    });
    expect(possibleDuplicatePatients(error)).toEqual([
      { patientId: "P-0001", name: "Mia Muster", id: "synthetic-id" },
      { patientId: "P-0002", name: "Mia Muster" },
    ]);
  });

  it("ignores every other error", () => {
    expect(possibleDuplicatePatients(conflict({ error: "other_conflict" }))).toBeNull();
    expect(possibleDuplicatePatients(new Error("network"))).toBeNull();
    expect(
      possibleDuplicatePatients(
        new ApiRequestError("x", { status: 422, body: { error: "patient_possible_duplicate" } }),
      ),
    ).toBeNull();
  });
});

describe("possibleDuplicatesLabel", () => {
  it("names number and name of each patient", () => {
    expect(
      possibleDuplicatesLabel([
        { patientId: "P-0001", name: "Mia Muster" },
        { patientId: "P-0002", name: "Mia Muster" },
      ]),
    ).toBe("P-0001 Mia Muster, P-0002 Mia Muster");
  });
});
