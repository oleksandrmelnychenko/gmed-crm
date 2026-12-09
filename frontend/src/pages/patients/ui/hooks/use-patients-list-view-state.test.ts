import { describe, expect, it } from "vitest";

import {
  buildPatientAccessSearchParams,
  resolveInitialPatientFilters,
  type PersistedPatientFilters,
} from "./use-patients-list-view-state";

describe("patient list access-request deep-link filter resolution", () => {
  const persisted: PersistedPatientFilters = {
    activeOnly: "prospective",
    providerId: "prov-1",
    doctorId: "doc-2",
  };

  it("clears conflicting remembered filters and opens all statuses on ?access=<id>&q=<number>", () => {
    const params = new URLSearchParams("access=pat-42&q=PT-0042");
    expect(resolveInitialPatientFilters(params, persisted)).toEqual({
      search: "PT-0042",
      activeOnly: "",
      providerId: "",
      doctorId: "",
      insuranceProvider: "",
    });
  });

  it("normalizes ?access=<id> URL params in one write without leaving stale filter params", () => {
    const params = new URLSearchParams(
      "access=pat-42&q=PT-0042&active=prospective&provider=prov-1&doctor=doc-2&filters=name:contains:Foo",
    );
    const normalized = buildPatientAccessSearchParams(params);

    expect(normalized.get("access")).toBeNull();
    expect(normalized.get("q")).toBe("PT-0042");
    expect(normalized.get("active")).toBe("");
    expect(normalized.get("provider")).toBeNull();
    expect(normalized.get("doctor")).toBeNull();
    expect(normalized.get("filters")).toBeNull();
  });

  it("still restores remembered filters on ordinary /patients visits (QA T6-15)", () => {
    const params = new URLSearchParams("");
    expect(resolveInitialPatientFilters(params, persisted)).toEqual({
      search: "",
      activeOnly: "prospective",
      providerId: "prov-1",
      doctorId: "doc-2",
      insuranceProvider: "",
    });
  });

  it("honors explicit URL filter overrides when ?access is absent", () => {
    const params = new URLSearchParams("active=false&provider=prov-9&q=Meyer");
    expect(resolveInitialPatientFilters(params, persisted)).toEqual({
      search: "Meyer",
      activeOnly: "false",
      providerId: "prov-9",
      doctorId: "doc-2",
      insuranceProvider: "",
    });
  });
});
