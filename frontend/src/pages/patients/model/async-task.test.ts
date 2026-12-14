import { describe, expect, it, vi } from "vitest";

import { runWithFinally } from "./async-task";

describe("runWithFinally", () => {
  it("resolves with task result and runs onFinally once", async () => {
    const onFinally = vi.fn();
    const result = await runWithFinally(async () => "ok", onFinally);
    expect(result).toBe("ok");
    expect(onFinally).toHaveBeenCalledTimes(1);
  });

  it("propagates rejection and still runs onFinally once", async () => {
    const onFinally = vi.fn();
    await expect(
      runWithFinally(async () => {
        throw new Error("boom");
      }, onFinally),
    ).rejects.toThrow("boom");
    expect(onFinally).toHaveBeenCalledTimes(1);
  });
});
