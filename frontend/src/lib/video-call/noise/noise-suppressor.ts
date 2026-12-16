import type { NoiseEngine } from "./rnnoise-engine";

/**
 * `normal` takes off at most 18 dB, so quiet word ends stay in the voice;
 * `strong` is everything the filter can do; `off` is the untouched microphone.
 */
export type NoiseMode = "normal" | "strong" | "off";

/** How much of the untouched microphone is mixed back in. */
export const DRY_SHARE: Record<NoiseMode, number> = { normal: 10 ** (-18 / 20), strong: 0, off: 1 };

/** One second of frames, the window in which the cost is measured. */
const WINDOW_FRAMES = 100;
/** Cleaning may take half of real time; above it the sound would break up. */
const MAX_WINDOW_MS = 500;
/** One busy second is not a slow device; three in a row are. */
const SLOW_WINDOWS = 3;
/** The first seconds run code that the browser has not optimised yet. */
const WARM_UP_FRAMES = 300;
/** A muted microphone gives exact zeros: after this many frames the filter rests. */
const REST_AFTER_FRAMES = 50;

export interface NoiseSuppressor {
  setMode(mode: NoiseMode): void;
  /** Any block length; `output` has the length of `input`. */
  process(input: Float32Array, output: Float32Array): void;
}

/**
 * Cuts the stream into frames for the engine and mixes the result with the
 * untouched sound, delayed equally. If the engine breaks or is too slow for
 * this device, the untouched sound goes on and `onGiveUp` is told once.
 */
export function createNoiseSuppressor(options: {
  engine: NoiseEngine;
  frame: number;
  engineDelay: number;
  mode: NoiseMode;
  now: () => number;
  onGiveUp: (reason: "error" | "slow") => void;
}): NoiseSuppressor {
  const { engine, frame, engineDelay, now, onGiveUp } = options;
  const wet = new Float32Array(frame);
  let filled = 0;
  const pending = new Float32Array(frame);
  // The untouched sound, `engineDelay` behind, to line up with the engine's.
  const past = new Float32Array(engineDelay + frame);
  // One finished frame is always ahead, so every block length can be served.
  const ready = new Float32Array(frame * 2);
  let readyFrom = 0;
  let readyCount = frame;

  let share = DRY_SHARE[options.mode];
  let target = share;
  let givenUp = false;
  let silentFrames = 0;
  let frames = 0;
  let spent = 0;
  let slowWindows = 0;

  const giveUp = (reason: "error" | "slow") => {
    givenUp = true;
    target = 1;
    onGiveUp(reason);
  };

  const clean = () => {
    const started = now();
    try {
      engine(wet);
    } catch {
      giveUp("error");
      return false;
    }
    if (!Number.isFinite(wet[0])) {
      giveUp("error");
      return false;
    }
    spent += now() - started;
    frames += 1;
    if (frames % WINDOW_FRAMES === 0) {
      slowWindows = frames > WARM_UP_FRAMES && spent > MAX_WINDOW_MS ? slowWindows + 1 : 0;
      if (slowWindows === SLOW_WINDOWS) giveUp("slow");
      spent = 0;
    }
    return true;
  };

  const finishFrame = () => {
    past.copyWithin(0, frame);
    past.set(pending, engineDelay);
    silentFrames = pending.every((sample) => sample === 0) ? silentFrames + 1 : 0;

    const resting = silentFrames > REST_AFTER_FRAMES;
    const untouched = givenUp || (share === 1 && target === 1);
    wet.set(pending);
    const cleaned = !resting && !untouched && clean();
    const from = cleaned ? share : 1;
    const to = cleaned ? target : 1;
    for (let i = 0; i < frame; i += 1) {
      const dry = past[i];
      const part = from + ((to - from) * (i + 1)) / frame;
      ready[(readyFrom + readyCount + i) % ready.length] = part === 1 ? dry : wet[i] + part * (dry - wet[i]);
    }
    readyCount += frame;
    share = target;
  };

  return {
    setMode(mode) {
      if (!givenUp) target = DRY_SHARE[mode];
    },
    process(input, output) {
      for (let i = 0; i < input.length; i += 1) {
        pending[filled] = input[i];
        filled += 1;
        if (filled === frame) {
          finishFrame();
          filled = 0;
        }
        output[i] = ready[readyFrom];
        readyFrom = (readyFrom + 1) % ready.length;
        readyCount -= 1;
      }
    },
  };
}
