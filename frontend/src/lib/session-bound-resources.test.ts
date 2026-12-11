import { afterEach, describe, expect, it, vi } from "vitest";

import {
  onSessionEnd,
  releaseSessionResources,
  trackSessionObjectUrl,
  trackSessionWindow,
  untrackSessionObjectUrl,
} from "./session-bound-resources";

function fakeWindow(closed = false) {
  return { closed, close: vi.fn() } as unknown as Window & { close: ReturnType<typeof vi.fn> };
}

describe("session-bound document views (F-116)", () => {
  afterEach(() => {
    releaseSessionResources();
    vi.restoreAllMocks();
  });

  it("closes the opened tabs, revokes the URLs and runs the cleanups at the session end", () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
    const tab = fakeWindow();
    const cleanup = vi.fn();
    trackSessionWindow(tab);
    trackSessionObjectUrl("blob:id-scan");
    onSessionEnd(cleanup);

    releaseSessionResources();

    expect(tab.close).toHaveBeenCalledTimes(1);
    expect(revoke).toHaveBeenCalledWith("blob:id-scan");
    expect(cleanup).toHaveBeenCalledTimes(1);

    // Tabs and URLs are released once; registered cleanups stay for the next session.
    releaseSessionResources();
    expect(tab.close).toHaveBeenCalledTimes(1);
    expect(revoke).toHaveBeenCalledTimes(1);
    expect(cleanup).toHaveBeenCalledTimes(2);
  });

  it("leaves tabs the user closed and URLs their viewer revoked", () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
    const closedTab = fakeWindow(true);
    trackSessionWindow(closedTab);
    trackSessionWindow(null);
    trackSessionObjectUrl("blob:closed-viewer");
    untrackSessionObjectUrl("blob:closed-viewer");

    releaseSessionResources();

    expect(closedTab.close).not.toHaveBeenCalled();
    expect(revoke).not.toHaveBeenCalled();
  });

  it("an unsubscribed cleanup no longer runs, a failing one does not stop the rest", () => {
    const removed = vi.fn();
    const failing = vi.fn(() => {
      throw new Error("boom");
    });
    const after = vi.fn();
    const unsubscribe = onSessionEnd(removed);
    const unsubscribeFailing = onSessionEnd(failing);
    const unsubscribeAfter = onSessionEnd(after);
    unsubscribe();

    releaseSessionResources();

    expect(removed).not.toHaveBeenCalled();
    expect(failing).toHaveBeenCalled();
    expect(after).toHaveBeenCalled();
    unsubscribeFailing();
    unsubscribeAfter();
  });
});
