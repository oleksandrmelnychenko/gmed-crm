import { readFileSync } from "node:fs";

import { describe, expect, it, vi } from "vitest";

import { createNoiseSuppressor, type NoiseMode } from "./noise-suppressor";
import { createRnnoise, ENGINE_DELAY, FRAME } from "./rnnoise-engine";

const BLOCK = 128;
const DELAY = FRAME + ENGINE_DELAY;

function suppressor(mode: NoiseMode, engine: (frame: Float32Array) => void, now = () => 0) {
  const onGiveUp = vi.fn();
  return { onGiveUp, suppressor: createNoiseSuppressor({ engine, frame: FRAME, engineDelay: ENGINE_DELAY, mode, now, onGiveUp }) };
}

function run(target: ReturnType<typeof createNoiseSuppressor>, input: Float32Array): Float32Array {
  const output = new Float32Array(input.length);
  for (let i = 0; i + BLOCK <= input.length; i += BLOCK) {
    target.process(input.subarray(i, i + BLOCK), output.subarray(i, i + BLOCK));
  }
  return output;
}

const tone = (length: number) => Float32Array.from({ length }, (_, i) => 0.3 * Math.sin(i / 7));
const level = (x: Float32Array) => 20 * Math.log10(Math.sqrt(x.reduce((sum, v) => sum + v * v, 0) / x.length) + 1e-9);

/** Short clicks with silence between them, the shape of typing. */
function clicks(length: number): Float32Array {
  let seed = 7;
  const random = () => {
    seed = (seed * 16_807) % 2_147_483_647;
    return seed / 2_147_483_647 - 0.5;
  };
  const x = new Float32Array(length);
  for (let start = 2_000; start < length; start += 7_000) {
    for (let i = 0; i < 1_500 && start + i < length; i += 1) x[start + i] = 0.5 * random() * Math.exp(-i / 200);
  }
  return x;
}

describe("noise suppressor", () => {
  it("off gives back the untouched microphone and never runs the engine", () => {
    const engine = vi.fn();
    const input = tone(BLOCK * 60);
    const output = run(suppressor("off", engine).suppressor, input);
    expect(engine).not.toHaveBeenCalled();
    expect(output.subarray(DELAY)).toEqual(input.subarray(0, input.length - DELAY));
  });

  it("normal leaves a removed sound 18 dB down, strong takes it away", () => {
    const silence = (frame: Float32Array) => frame.fill(0);
    const input = tone(BLOCK * 200);
    const drop = (mode: NoiseMode) => level(input) - level(run(suppressor(mode, silence).suppressor, input).subarray(DELAY));
    expect(drop("normal")).toBeCloseTo(18, 0);
    expect(drop("strong")).toBeGreaterThan(100);
  });

  it("changes the mode while running", () => {
    const target = suppressor("strong", (frame) => frame.fill(0)).suppressor;
    run(target, tone(BLOCK * 60));
    target.setMode("off");
    run(target, tone(BLOCK * 60));
    expect(level(run(target, tone(BLOCK * 60)))).toBeGreaterThan(-20);
    target.setMode("strong");
    run(target, tone(BLOCK * 60));
    expect(level(run(target, tone(BLOCK * 60)))).toBeLessThan(-100);
  });

  it("a broken engine is told once and the microphone goes on", () => {
    const { suppressor: target, onGiveUp } = suppressor("strong", () => {
      throw new Error("trap");
    });
    const input = tone(BLOCK * 60);
    const output = run(target, input);
    target.setMode("strong");
    expect(onGiveUp.mock.calls).toEqual([["error"]]);
    expect(output.subarray(DELAY)).toEqual(input.subarray(0, input.length - DELAY));
  });

  it("gives up on a device that is too slow, not on one busy second", () => {
    let clock = 0;
    let cost = 8;
    const { suppressor: target, onGiveUp } = suppressor("normal", () => void (clock += cost), () => clock);
    const second = tone(BLOCK * 375);
    for (let i = 0; i < 5; i += 1) run(target, second);
    expect(onGiveUp).not.toHaveBeenCalled();
    cost = 1;
    run(target, second);
    cost = 8;
    run(target, second);
    run(target, second);
    expect(onGiveUp).not.toHaveBeenCalled();
    run(target, second);
    run(target, second);
    expect(onGiveUp.mock.calls).toEqual([["slow"]]);
  });

  it("rests while the microphone is muted", () => {
    const engine = vi.fn();
    const target = suppressor("normal", engine).suppressor;
    run(target, new Float32Array(BLOCK * 375 * 4));
    expect(engine.mock.calls.length).toBeLessThan(60);
  });

  it("takes typing away with the real model", () => {
    const weights = readFileSync(new URL("./rnnoise/rnnoise.bin", import.meta.url));
    const input = clicks(BLOCK * 1_500);
    const drop = (mode: NoiseMode) => {
      const output = run(suppressor(mode, createRnnoise(weights)).suppressor, input);
      // The model needs a moment to settle.
      return level(input.subarray(48_000, input.length - DELAY)) - level(output.subarray(48_000 + DELAY));
    };
    expect(drop("normal")).toBeGreaterThan(15);
    expect(drop("strong")).toBeGreaterThan(30);
  });
});
