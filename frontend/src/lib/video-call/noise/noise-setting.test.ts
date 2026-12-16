import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

function stubStorage(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  vi.stubGlobal("window", {
    localStorage: { getItem: (key: string) => data.get(key) ?? null, setItem: (key: string, value: string) => data.set(key, value) },
  });
  return data;
}

describe("noise setting", () => {
  it("reduces noise by default, also without storage or with a foreign value", async () => {
    expect((await import("./noise-setting")).noiseSetting.get().mode).toBe("normal");
    vi.resetModules();
    stubStorage({ gmed_call_noise_mode: "loud" });
    expect((await import("./noise-setting")).noiseSetting.get().mode).toBe("normal");
  });

  it("is remembered on this device", async () => {
    const data = stubStorage();
    const { noiseSetting } = await import("./noise-setting");
    const listener = vi.fn();
    noiseSetting.subscribe(listener);
    noiseSetting.setMode("strong");
    expect(listener).toHaveBeenCalledTimes(1);
    expect(data.get("gmed_call_noise_mode")).toBe("strong");
    vi.resetModules();
    expect((await import("./noise-setting")).noiseSetting.get().mode).toBe("strong");
  });
});
