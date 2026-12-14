import { describe, expect, it } from "vitest";

import { makeCall, makeSnapshot } from "@/components/video-call/video-call-test-fixtures";

import {
  callSoundFor,
  createCallSounds,
  type AudioContextLike,
  type GainLike,
  type OscillatorLike,
} from "./call-sounds";
import type { CallTile } from "./call-store";

/** A fake `AudioContext` that records the oscillators it made. */
function fakeAudio(initial: "running" | "suspended" = "running") {
  const made: { frequency: number; started: number; stopped: boolean[] }[] = [];
  const context = {
    state: initial as string,
    currentTime: 0,
    destination: {},
    resume() {
      context.state = "running";
      return Promise.resolve();
    },
    createOscillator(): OscillatorLike {
      const record = { frequency: 0, started: -1, stopped: [] as boolean[] };
      made.push(record);
      const oscillator = {
        frequency: {
          get value() {
            return record.frequency;
          },
          set value(hz: number) {
            record.frequency = hz;
          },
        },
        connect: () => undefined,
        start: (when?: number) => {
          record.started = when ?? 0;
        },
        stop: () => {
          record.stopped.push(true);
        },
      };
      return oscillator;
    },
    createGain(): GainLike {
      return {
        gain: { setValueAtTime: () => undefined, linearRampToValueAtTime: () => undefined },
        connect: () => undefined,
        disconnect: () => undefined,
      };
    },
  } satisfies AudioContextLike & { state: string };
  return { context, made };
}

function manualTimers() {
  let now = 0;
  const timers = new Map<number, { at: number; fn: () => void }>();
  let next = 1;
  return {
    now: () => now,
    setTimer: (fn: () => void, ms: number) => {
      const id = next++;
      timers.set(id, { at: now + ms, fn });
      return id;
    },
    clearTimer: (handle: unknown) => {
      timers.delete(handle as number);
    },
    advance(ms: number) {
      const until = now + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.at <= until).sort((a, b) => a[1].at - b[1].at)[0];
        if (!due) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].fn();
      }
      now = until;
    },
    pending: () => timers.size,
  };
}

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    clear: () => values.clear(),
    getItem: (key) => values.get(key) ?? null,
    key: (index) => [...values.keys()][index] ?? null,
    removeItem: (key) => {
      values.delete(key);
    },
    setItem: (key, value) => {
      values.set(key, value);
    },
  };
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

const tile = (isLocal: boolean): CallTile => ({
  key: isLocal ? "me" : "other",
  userId: isLocal ? "me" : "other",
  name: "Probe",
  role: "patient_manager",
  isLocal,
  kind: "camera",
  micOn: true,
  camOn: true,
});

describe("callSoundFor", () => {
  it("rings_while_a_card_is_shown_and_rings_back_while_my_call_rings_alone", () => {
    const card = makeCall({ id: "incoming-1" });
    expect(callSoundFor(makeSnapshot({ phase: "idle", call: null, incoming: [card] }))).toEqual({
      kind: "ring",
      key: "incoming-1",
    });
    // The card gone (answered, declined, another tab, ended, reset): silence.
    expect(callSoundFor(makeSnapshot({ phase: "idle", call: null, incoming: [] }))).toBeNull();

    const mine = makeCall({ id: "mine", state: "ringing" });
    expect(callSoundFor(makeSnapshot({ phase: "connected", call: mine, tiles: [tile(true)] }))).toEqual({
      kind: "ringback",
      key: "mine",
    });
    // Somebody entered, the call is answered, not yet connected, or over.
    expect(callSoundFor(makeSnapshot({ phase: "connected", call: mine, tiles: [tile(true), tile(false)] }))).toBeNull();
    expect(callSoundFor(makeSnapshot({ phase: "connected", call: makeCall({ state: "active" }) }))).toBeNull();
    expect(callSoundFor(makeSnapshot({ phase: "prejoin", call: mine }))).toBeNull();
    expect(callSoundFor(makeSnapshot({ phase: "idle", call: null }))).toBeNull();
  });
});

describe("createCallSounds", () => {
  it("the_ring_sounds_two_tones_every_cycle_until_stopped", () => {
    const audio = fakeAudio();
    const timers = manualTimers();
    const sounds = createCallSounds({ audio: () => audio.context, ...timers });

    sounds.play({ kind: "ring", key: "c1" });
    expect(audio.made.map((o) => o.frequency)).toEqual([400, 450, 400, 450]);
    timers.advance(3000);
    expect(audio.made).toHaveLength(8);
    // The same sound again changes nothing.
    sounds.play({ kind: "ring", key: "c1" });
    expect(audio.made).toHaveLength(8);

    sounds.play(null);
    // The sounding cycle is cut off (earlier cycles ended by their own schedule).
    expect(audio.made.slice(-4).every((o) => o.stopped.length >= 2)).toBe(true);
    expect(timers.pending()).toBe(0);
    timers.advance(30_000);
    expect(audio.made).toHaveLength(8);
  });

  it("the_ring_back_is_one_quiet_tone_and_gives_way_to_a_ring", () => {
    const audio = fakeAudio();
    const timers = manualTimers();
    const sounds = createCallSounds({ audio: () => audio.context, ...timers });
    sounds.play({ kind: "ringback", key: "mine" });
    expect(audio.made.map((o) => o.frequency)).toEqual([425]);
    timers.advance(5000);
    expect(audio.made).toHaveLength(2);
    sounds.play({ kind: "ring", key: "other" });
    expect(audio.made[1].stopped.length).toBeGreaterThanOrEqual(2);
    expect(audio.made.slice(2).map((o) => o.frequency)).toEqual([400, 450, 400, 450]);
    sounds.dispose();
    expect(timers.pending()).toBe(0);
  });

  it("a_suspended_context_starts_silently_and_sounds_once_unlocked", async () => {
    const audio = fakeAudio("suspended");
    const timers = manualTimers();
    const sounds = createCallSounds({ audio: () => audio.context, ...timers });
    expect(() => sounds.play({ kind: "ring", key: "c1" })).not.toThrow();
    timers.advance(6000);
    expect(audio.made).toHaveLength(0);

    sounds.unlock();
    await flush();
    expect(audio.made).toHaveLength(4);
    sounds.play(null);
  });

  it("no_web_audio_or_a_failing_factory_never_throws", () => {
    const timers = manualTimers();
    for (const audio of [() => null, () => { throw new Error("blocked"); }]) {
      const sounds = createCallSounds({ audio, ...timers });
      expect(() => {
        sounds.unlock();
        sounds.play({ kind: "ring", key: "c1" });
        timers.advance(10_000);
        sounds.play(null);
      }).not.toThrow();
    }
    const broken = fakeAudio();
    broken.context.createOscillator = () => {
      throw new Error("closed");
    };
    const sounds = createCallSounds({ audio: () => broken.context, ...timers });
    expect(() => sounds.play({ kind: "ringback", key: "c2" })).not.toThrow();
  });

  it("only_one_tab_rings_for_the_same_call", () => {
    const storage = memoryStorage();
    const timers = manualTimers();
    const first = fakeAudio();
    const second = fakeAudio();
    const a = createCallSounds({ audio: () => first.context, ...timers, storage, tabId: "a" });
    const b = createCallSounds({ audio: () => second.context, ...timers, storage, tabId: "b" });
    a.play({ kind: "ring", key: "c1" });
    b.play({ kind: "ring", key: "c1" });
    timers.advance(9000);
    expect(first.made.length).toBeGreaterThan(0);
    expect(second.made).toHaveLength(0);
    // The first tab's card goes: the other takes over at its next cycle.
    a.play(null);
    timers.advance(3000);
    expect(second.made.length).toBeGreaterThan(0);
    b.dispose();
  });
});
