import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { crossTabSessionChange, subscribeCrossTabSession } from "./cross-tab-session";

function token(sub: string) {
  const encode = (value: object) => btoa(JSON.stringify(value)).replace(/=+$/, "").replace(/\+/g, "-").replace(/\//g, "_");
  return `${encode({ alg: "HS256" })}.${encode({ sub, exp: 4_102_444_800 })}.signature`;
}

function storageEvent(key: string | null) {
  return Object.assign(new Event("storage"), { key });
}

describe("cross-tab session changes (F-038)", () => {
  let events: EventTarget;

  beforeEach(() => {
    events = new EventTarget();
    vi.stubGlobal("window", {
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("tells a token refresh of the same account from a sign-out and an account switch", () => {
    expect(crossTabSessionChange("user-a", token("user-a"))).toBe("same");
    expect(crossTabSessionChange("user-a", null)).toBe("signed-out");
    expect(crossTabSessionChange("user-a", token("user-b"))).toBe("switched");
    expect(crossTabSessionChange("user-a", "not-a-jwt")).toBe("switched");
  });

  it("reports a sign-out in another tab once", () => {
    let stored: string | null = token("user-a");
    const onChange = vi.fn();
    const unsubscribe = subscribeCrossTabSession("user-a", () => stored, onChange);

    // Another tab refreshed the token of the same account: nothing to do.
    stored = token("user-a");
    events.dispatchEvent(storageEvent("gmed_access_token"));
    // Unrelated keys are ignored.
    stored = null;
    events.dispatchEvent(storageEvent("gmed_last_activity"));
    expect(onChange).not.toHaveBeenCalled();

    events.dispatchEvent(storageEvent("gmed_access_token"));
    events.dispatchEvent(storageEvent(null));
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("signed-out");
    unsubscribe();
  });

  it("reports another account signing in, also through a cleared storage", () => {
    let stored: string | null = token("user-a");
    const onChange = vi.fn();
    const unsubscribe = subscribeCrossTabSession("user-a", () => stored, onChange);

    stored = token("user-b");
    events.dispatchEvent(storageEvent(null));
    expect(onChange).toHaveBeenCalledWith("switched");
    unsubscribe();
  });

  it("stops listening once unsubscribed", () => {
    const onChange = vi.fn();
    const unsubscribe = subscribeCrossTabSession("user-a", () => null, onChange);
    unsubscribe();
    events.dispatchEvent(storageEvent("gmed_access_token"));
    expect(onChange).not.toHaveBeenCalled();
  });
});
