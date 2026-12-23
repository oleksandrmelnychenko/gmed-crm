import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { reloadOnceForStaleChunk } from "./stale-chunk";

describe("reloadOnceForStaleChunk", () => {
  const stale = new Error("Importing a module script failed.");
  const reload = vi.fn();
  const stored = new Map<string, string>();

  beforeEach(() => {
    vi.useFakeTimers();
    reload.mockClear();
    stored.clear();
    vi.stubGlobal("window", {
      location: { pathname: "/orders", search: "?tab=a", reload },
      sessionStorage: {
        getItem: (key: string) => stored.get(key) ?? null,
        setItem: (key: string, value: string) => { stored.set(key, value); },
      },
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("does not loop on a missing file, and helps again after the next release", () => {
    expect(reloadOnceForStaleChunk(stale)).toBe(true);
    vi.advanceTimersByTime(5_000);
    expect(reloadOnceForStaleChunk(stale)).toBe(false);
    vi.advanceTimersByTime(30 * 60_000);
    expect(reloadOnceForStaleChunk(stale)).toBe(true);
    expect(reload).toHaveBeenCalledTimes(2);
  });

  it("leaves other errors alone", () => {
    expect(reloadOnceForStaleChunk(new Error("x is undefined"))).toBe(false);
    expect(reload).not.toHaveBeenCalled();
  });
});
