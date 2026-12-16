import type { LocalAudioTrack } from "livekit-client";

import { loadNoiseModel, NOISE_FILTER_NAME, startNoiseFilter, type NoiseFilter } from "./noise-filter";
import { noiseSetting } from "./noise-setting";

/**
 * Keeps the noise filter of one call on the published microphone, following
 * the setting. Whatever goes wrong, the plain microphone stays published.
 */
export interface MicNoise {
  /** Puts the filter on the current microphone if it is missing there. */
  refresh(): void;
  close(): void;
}

export function createMicNoise(microphone: () => LocalAudioTrack | undefined): MicNoise {
  let closed = false;
  let running = false;
  let again = false;
  // Too slow or broken here: not tried again until the person chooses anew.
  let broken = false;
  let active: { filter: NoiseFilter; track: LocalAudioTrack } | null = null;

  const attached = (track: LocalAudioTrack) => track.getProcessor()?.name === NOISE_FILTER_NAME;

  const attach = async (track: LocalAudioTrack) => {
    let filter: NoiseFilter | null = null;
    try {
      const started = await startNoiseFilter(noiseSetting.get().mode, (reason) => {
        if (closed || active?.filter !== started) return;
        active = null;
        broken = reason === "broken";
        noiseSetting.setUnavailable(true);
        void track.stopProcessor().catch(() => undefined);
      });
      filter = started;
      // Left the call, or the microphone is another one by now.
      if (closed || microphone() !== track) {
        await filter.destroy();
        again = !closed;
        return;
      }
      active = { filter, track };
      await track.setProcessor(filter);
      filter.setMode(noiseSetting.get().mode);
      noiseSetting.setUnavailable(false);
    } catch {
      active = null;
      await filter?.destroy().catch(() => undefined);
      if (!closed) noiseSetting.setUnavailable(true);
    }
  };

  const run = async () => {
    if (running) {
      again = true;
      return;
    }
    running = true;
    try {
      do {
        again = false;
        const { mode } = noiseSetting.get();
        const track = microphone();
        if (closed || !track) continue;
        if (active && active.track === track && attached(track)) active.filter.setMode(mode);
        else if (mode !== "off" && !broken) await attach(track);
      } while (again && !closed);
    } finally {
      running = false;
    }
  };

  noiseSetting.setUnavailable(false);
  let mode = noiseSetting.get().mode;
  const unsubscribe = noiseSetting.subscribe(() => {
    if (noiseSetting.get().mode === mode) return;
    mode = noiseSetting.get().mode;
    broken = false;
    void run();
  });
  if (mode !== "off") void loadNoiseModel().catch(() => undefined);

  return {
    refresh: () => void run(),
    close() {
      closed = true;
      unsubscribe();
      void active?.filter.destroy().catch(() => undefined);
      active = null;
    },
  };
}
