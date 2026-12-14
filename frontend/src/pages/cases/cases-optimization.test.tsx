import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it, vi } from "vitest";

import { runWithErrorHandling, runWithFinally } from "./model/async-runner";

const apiFetchMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", () => ({
  apiFetch: apiFetchMock,
}));

import { fetchCaseTextSnippets, fetchCases } from "./data/case-api";

describe("cases optimization & isolation invariants", () => {
  it("lazy-loads create and snippet sheets without literal NUL bytes or eager deferredSearch bypass", () => {
    const pageSource = readFileSync(resolve(__dirname, "page.tsx"), "utf8");
    expect(pageSource).not.toContain("\u0000");
    expect(pageSource).toContain('import("./ui/case-create-sheet")');
    expect(pageSource).toContain('import("./ui/case-snippet-library-sheet")');
    expect(pageSource).not.toMatch(/^import .*from "\.\/ui\/case-create-sheet"/m);
    expect(pageSource).not.toMatch(/^import .*from "\.\/ui\/case-snippet-library-sheet"/m);
    expect(pageSource).toContain("deferredSearch");
  });

  it("forwards AbortSignal to case list and snippet fetchers", async () => {
    apiFetchMock.mockResolvedValue([]);
    const controller = new AbortController();

    await fetchCases("/cases?search=abc", { signal: controller.signal });
    expect(apiFetchMock).toHaveBeenCalledWith(
      "/cases?search=abc",
      { signal: controller.signal },
    );

    await fetchCaseTextSnippets({ signal: controller.signal });
    expect(apiFetchMock).toHaveBeenCalledWith(
      "/cases/text-snippets",
      { cacheTtlMs: 300_000, signal: controller.signal },
    );
  });

  it("runs finally callbacks reliably in async-runner helpers", async () => {
    let finallyCalls = 0;
    const ok = await runWithFinally(
      async () => "done",
      () => {
        finallyCalls += 1;
      },
    );
    expect(ok).toBe("done");
    expect(finallyCalls).toBe(1);

    let caughtMessage = "";
    await runWithErrorHandling(
      async () => {
        throw new Error("boom");
      },
      (error) => {
        caughtMessage = error instanceof Error ? error.message : String(error);
      },
      () => {
        finallyCalls += 1;
      },
    );
    expect(caughtMessage).toBe("boom");
    expect(finallyCalls).toBe(2);
  });
});
