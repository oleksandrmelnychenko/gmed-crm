import { afterEach, describe, expect, it, vi } from "vitest";

import { startCallRecorder } from "./call-recorder";
import type { CallRoom } from "./livekit-room";

function setup(failConstruction = false) {
  vi.useFakeTimers();
  const stopTrack = vi.fn();
  const track = { kind: "video", stop: stopTrack };
  const canvasStream = { getVideoTracks: () => [track], getTracks: () => [track] };
  const canvas = { getContext: () => null, captureStream: () => canvasStream };
  vi.stubGlobal("document", { createElement: () => canvas });
  vi.stubGlobal("window", { setInterval, clearInterval });
  vi.stubGlobal("MediaStream", class {});
  class Recorder {
    state = "inactive";
    mimeType = "video/webm";
    ondataavailable?: (e: { data: Blob }) => void;
    onstop?: () => void;
    onerror?: () => void;
    start() { this.state = "recording"; }
    pause() { this.state = "paused"; }
    resume() { this.state = "recording"; }
    stop() {
      this.state = "inactive";
      this.ondataavailable?.({ data: new Blob(["last"]) });
      this.onstop?.();
    }
  }
  const raw = new Recorder();
  vi.stubGlobal("MediaRecorder", class extends Recorder {
    constructor() {
      super();
      if (failConstruction) throw new Error("codec unavailable");
      return raw;
    }
  });
  const keepVideoFlowing = vi.fn<NonNullable<CallRoom["keepVideoFlowing"]>>();
  const room = { keepVideoFlowing, getMediaStreams: () => ({ audioTracks: [], videoTracks: [] }) } as unknown as CallRoom;
  const onFinish = vi.fn();
  const handle = startCallRecorder(room, () => "", (id) => id === "granted", onFinish)!;
  return { raw, handle, stopTrack, onFinish, keepVideoFlowing };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("call recorder", () => {
  it("excludes time waiting for consent and includes the final chunk", async () => {
    const { raw, handle, stopTrack } = setup();
    raw.ondataavailable?.({ data: new Blob(["first"]) });
    vi.advanceTimersByTime(2000);
    handle.setPaused(true);
    vi.advanceTimersByTime(9000);
    handle.setPaused(true);
    expect(raw.state).toBe("paused");
    handle.setPaused(false);
    vi.advanceTimersByTime(1000);
    const result = await handle.stop();
    expect(result?.durationSeconds).toBe(3);
    expect(await result?.blob.text()).toBe("firstlast");
    expect(stopTrack).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("keeps only consented pictures coming and gives them back at the end", async () => {
    const { handle, keepVideoFlowing } = setup();
    const wanted = () => ["granted", "unanswered"].filter(keepVideoFlowing.mock.lastCall![0]);
    expect(wanted()).toEqual(["granted"]);
    const before = keepVideoFlowing.mock.calls.length;
    vi.advanceTimersByTime(1000);
    expect(keepVideoFlowing.mock.calls.length).toBe(before + 1);
    await handle.stop();
    expect(wanted()).toEqual([]);
  });

  it("releases the captured stream when a codec fails to initialize", () => {
    const { handle, stopTrack } = setup(true);
    expect(handle).toBeNull();
    expect(stopTrack).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each(["onerror", "onstop"] as const)("discards partial media on unexpected %s", async (event) => {
    const { raw, handle, stopTrack, onFinish } = setup();
    raw.ondataavailable?.({ data: new Blob(["partial"]) });
    raw.state = "inactive";
    raw[event]?.();
    raw.onstop?.();
    expect(onFinish).toHaveBeenCalledExactlyOnceWith("error");
    expect(await handle.stop()).toBeNull();
    expect(stopTrack).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("saves before the upload cap and ignores the final size notification", async () => {
    const { raw, handle, onFinish } = setup();
    onFinish.mockImplementation(() => handle.stop());
    const chunk = { size: 70 * 1024 * 1024 } as Blob;
    raw.ondataavailable?.({ data: chunk });
    expect(onFinish).not.toHaveBeenCalled();
    raw.ondataavailable?.({ data: chunk });
    expect(onFinish).toHaveBeenCalledExactlyOnceWith("limit");
    expect(raw.state).toBe("inactive");
    expect(await handle.stop()).toBeNull();
    expect(vi.getTimerCount()).toBe(0);
  });
});
