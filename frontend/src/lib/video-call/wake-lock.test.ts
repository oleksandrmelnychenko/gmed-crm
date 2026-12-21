import { afterEach, describe, expect, it, vi } from "vitest";

import { holdScreenAwake } from "./wake-lock";

afterEach(() => vi.unstubAllGlobals());

describe("holdScreenAwake", () => {
  it("asks again when the page is seen again and releases at the end", async () => {
    const locks: { released: boolean; release: ReturnType<typeof vi.fn> }[] = [];
    const request = vi.fn(async () => {
      const lock = { released: false, release: vi.fn(async () => undefined) };
      locks.push(lock);
      return lock;
    });
    let onVisible: () => void = () => undefined;
    const page = {
      visibilityState: "visible",
      addEventListener: (_name: string, listener: () => void) => (onVisible = listener),
      removeEventListener: vi.fn(),
    };
    vi.stubGlobal("navigator", { wakeLock: { request } });
    vi.stubGlobal("document", page);

    const release = holdScreenAwake();
    await vi.waitFor(() => expect(locks).toHaveLength(1));
    await Promise.resolve();
    onVisible();
    expect(request).toHaveBeenCalledTimes(1);

    // Hidden: the browser took the lock away.
    locks[0].released = true;
    onVisible();
    await vi.waitFor(() => expect(locks).toHaveLength(2));
    await Promise.resolve();
    release();
    expect(locks[1].release).toHaveBeenCalledTimes(1);
    expect(page.removeEventListener).toHaveBeenCalledTimes(1);
  });

  it("does nothing where the browser has no wake lock", () => {
    vi.stubGlobal("navigator", {});
    vi.stubGlobal("document", {});
    expect(() => holdScreenAwake()()).not.toThrow();
  });
});
