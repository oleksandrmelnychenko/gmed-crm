import type { LocalAudioTrack } from "livekit-client";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { NoiseFilter, NoiseFilterLoss } from "./noise-filter";

const started: { mode: string; filter: NoiseFilter; lose: (reason: NoiseFilterLoss) => void }[] = [];
let startFails = false;

vi.mock("./noise-filter", () => ({
  NOISE_FILTER_NAME: "gmed-noise",
  loadNoiseModel: vi.fn(async () => new ArrayBuffer(0)),
  startNoiseFilter: vi.fn(async (mode: string, lose: (reason: NoiseFilterLoss) => void) => {
    if (startFails) throw new Error("no worklet");
    const filter = {
      name: "gmed-noise",
      setMode: vi.fn(),
      init: vi.fn(async () => undefined),
      restart: vi.fn(async () => undefined),
      destroy: vi.fn(async () => undefined),
    };
    started.push({ mode, filter, lose });
    return filter;
  }),
}));

import { createMicNoise } from "./mic-noise";
import { noiseSetting } from "./noise-setting";

function fakeTrack() {
  let processor: NoiseFilter | undefined;
  const track = {
    getProcessor: () => processor,
    setProcessor: vi.fn(async (next: NoiseFilter) => {
      processor = next;
    }),
    stopProcessor: vi.fn(async () => {
      processor = undefined;
    }),
  };
  return track as typeof track & LocalAudioTrack;
}

const settle = () => new Promise((resolve) => setTimeout(resolve));

beforeEach(() => {
  started.length = 0;
  startFails = false;
  noiseSetting.setMode("normal");
});

describe("microphone noise filter of a call", () => {
  it("is put on the published microphone once and follows the setting without a new track", async () => {
    const track = fakeTrack();
    const noise = createMicNoise(() => track);
    noise.refresh();
    noise.refresh();
    await settle();
    expect(started.map((one) => one.mode)).toEqual(["normal"]);
    expect(track.setProcessor).toHaveBeenCalledTimes(1);

    noiseSetting.setMode("strong");
    noiseSetting.setMode("off");
    await settle();
    expect(started[0].filter.setMode).toHaveBeenLastCalledWith("off");
    expect(track.setProcessor).toHaveBeenCalledTimes(1);
    expect(track.stopProcessor).not.toHaveBeenCalled();
    noise.close();
    expect(started[0].filter.destroy).toHaveBeenCalled();
  });

  it("does not start while the setting is off", async () => {
    noiseSetting.setMode("off");
    const track = fakeTrack();
    const noise = createMicNoise(() => track);
    noise.refresh();
    await settle();
    expect(started).toHaveLength(0);
    noiseSetting.setMode("normal");
    await settle();
    expect(started).toHaveLength(1);
    noise.close();
  });

  it("leaves the plain microphone when the filter cannot start", async () => {
    startFails = true;
    const track = fakeTrack();
    const noise = createMicNoise(() => track);
    noise.refresh();
    await settle();
    expect(track.setProcessor).not.toHaveBeenCalled();
    expect(noiseSetting.get()).toEqual({ mode: "normal", unavailable: true });
    noise.close();
  });

  it("goes back to the plain microphone when a running filter breaks, until the person chooses again", async () => {
    const track = fakeTrack();
    const noise = createMicNoise(() => track);
    noise.refresh();
    await settle();
    started[0].lose("broken");
    await settle();
    expect(track.stopProcessor).toHaveBeenCalledTimes(1);
    expect(noiseSetting.get().unavailable).toBe(true);
    noise.refresh();
    await settle();
    expect(started).toHaveLength(1);
    noiseSetting.setMode("strong");
    await settle();
    expect(started).toHaveLength(2);
    expect(noiseSetting.get().unavailable).toBe(false);
    noise.close();
  });

  it("comes back after an interruption", async () => {
    const track = fakeTrack();
    const noise = createMicNoise(() => track);
    noise.refresh();
    await settle();
    started[0].lose("interrupted");
    await settle();
    noise.refresh();
    await settle();
    expect(started).toHaveLength(2);
    noise.close();
  });

  it("follows a microphone published anew and drops a filter that comes too late", async () => {
    const first = fakeTrack();
    const second = fakeTrack();
    let current = first;
    const noise = createMicNoise(() => current);
    noise.refresh();
    current = second;
    await settle();
    expect(first.setProcessor).not.toHaveBeenCalled();
    expect(started[0].filter.destroy).toHaveBeenCalled();
    expect(second.setProcessor).toHaveBeenCalledTimes(1);

    const left = fakeTrack();
    const late = createMicNoise(() => left);
    late.refresh();
    late.close();
    await settle();
    expect(left.setProcessor).not.toHaveBeenCalled();
    noise.close();
  });
});
