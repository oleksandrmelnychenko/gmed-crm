import { describe, expect, it } from "vitest";

import { callResetNeeded } from "./view-model";

describe("callResetNeeded", () => {
  const base = { previousUserId: "u-1", userId: "u-1", wasEnabled: true, enabled: true };

  it("keeps the call while the same person keeps access", () => {
    expect(callResetNeeded(base)).toBe(false);
  });

  it("resets on sign-out and on another account", () => {
    expect(callResetNeeded({ ...base, userId: null })).toBe(true);
    expect(callResetNeeded({ ...base, userId: "u-2" })).toBe(true);
  });

  it("resets when video calls are switched off for the same person", () => {
    expect(callResetNeeded({ ...base, enabled: false })).toBe(true);
  });

  it("does nothing on the first sign-in or when access was never on", () => {
    expect(callResetNeeded({ ...base, previousUserId: null, wasEnabled: false })).toBe(false);
    expect(callResetNeeded({ ...base, wasEnabled: false, enabled: false })).toBe(false);
    expect(callResetNeeded({ ...base, wasEnabled: false })).toBe(false);
  });
});
