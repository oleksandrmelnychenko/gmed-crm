import { describe, expect, it, vi } from "vitest";

import { makeCall, makeSnapshot } from "@/components/video-call/video-call-test-fixtures";

import {
  RING_LEASE_PREFIX,
  callSoundFor,
  createCallSounds,
  type AudioContextLike,
  type GainLike,
  type OscillatorLike,
} from "./call-sounds";
import type { CallTile } from "./call-store";

/** A fake `AudioContext` that records oscillators, gains, resumes and closes. */
function fakeAudio(initial: "running" | "suspended" = "running") {
  const made: { frequency: number; started: number; stopped: boolean[] }[] = [];
  const gains: { disconnected: number }[] = [];
  let closed = 0;
  const context = {
    state: initial as string,
    currentTime: 0,
    destination: {},
    resume: vi.fn<() => Promise<void>>(() => {
      context.state = "running";
      return Promise.resolve();
    }),
    close: vi.fn<() => Promise<void>>(() => {
      closed += 1;
      context.state = "closed";
      return Promise.resolve();
    }),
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
      const record = { disconnected: 0 };
      gains.push(record);
      return {
        gain: { setValueAtTime: () => undefined, linearRampToValueAtTime: () => undefined },
        connect: () => undefined,
        disconnect: () => {
          record.disconnected += 1;
        },
      };
    },
  } satisfies AudioContextLike & { state: string };
  return { context, made, gains, get closed() { return closed; } };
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

function memoryStorage(initial: Record<string, string> = {}): Storage {
  const values = new Map<string, string>(Object.entries(initial));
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

function trackedTarget() {
  const inner = new EventTarget();
  const counts = new Map<string, number>();
  return {
    counts,
    addEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: boolean | AddEventListenerOptions) {
      inner.addEventListener(type, listener, options);
      counts.set(type, (counts.get(type) ?? 0) + 1);
    },
    removeEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: boolean | EventListenerOptions) {
      inner.removeEventListener(type, listener, options);
      counts.set(type, Math.max(0, (counts.get(type) ?? 0) - 1));
    },
    dispatchEvent(event: Event) {
      return inner.dispatchEvent(event);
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

  it("never_plays_the_incoming_ringtone_while_entering_or_in_a_call", () => {
    const card = makeCall({ id: "incoming-2" });
    const activeCall = makeCall({ id: "active-1", state: "active" });
    const ringingMine = makeCall({ id: "mine", state: "ringing" });

    // The camera check of another call still rings; from entering on the card is hidden and silent.
    expect(callSoundFor(makeSnapshot({ phase: "prejoin", call: activeCall, incoming: [card] }))).toEqual({ kind: "ring", key: "incoming-2" });
    expect(callSoundFor(makeSnapshot({ phase: "connecting", call: activeCall, incoming: [card] }))).toBeNull();
    expect(callSoundFor(makeSnapshot({ phase: "connected", call: activeCall, incoming: [card] }))).toBeNull();
    expect(callSoundFor(makeSnapshot({ phase: "reconnecting", call: activeCall, incoming: [card] }))).toBeNull();

    // Outgoing ringing call keeps its own ringback rather than playing the hidden incoming ring.
    expect(
      callSoundFor(makeSnapshot({ phase: "connected", call: ringingMine, tiles: [tile(true)], incoming: [card] })),
    ).toEqual({ kind: "ringback", key: "mine" });
  });
});

describe("createCallSounds", () => {
  it("the_ring_sounds_two_tones_every_cycle_until_stopped", () => {
    const audio = fakeAudio();
    const timers = manualTimers();
    const sounds = createCallSounds({ audio: () => audio.context, ...timers, target: null });

    sounds.play({ kind: "ring", key: "c1" });
    expect(audio.made.map((o) => o.frequency)).toEqual([400, 450, 400, 450]);
    timers.advance(3000);
    expect(audio.made).toHaveLength(8);
    // The same sound again changes nothing.
    sounds.play({ kind: "ring", key: "c1" });
    expect(audio.made).toHaveLength(8);

    sounds.play(null);
    // The sounding cycle is cut off.
    expect(audio.made.slice(-4).every((o) => o.stopped.length >= 2)).toBe(true);
    expect(timers.pending()).toBe(0);
    timers.advance(30_000);
    expect(audio.made).toHaveLength(8);
  });

  it("sound_cycle_silences_prior_nodes_before_scheduling_next_cycle", () => {
    const audio = fakeAudio();
    const timers = manualTimers();
    const sounds = createCallSounds({ audio: () => audio.context, ...timers, target: null });

    sounds.play({ kind: "ring", key: "c1" });
    expect(audio.made).toHaveLength(4);
    expect(audio.gains).toHaveLength(2);
    expect(audio.gains.every((g) => g.disconnected === 0)).toBe(true);
    expect(audio.made.every((o) => o.stopped.length === 1)).toBe(true);

    // Next cycle must stop and disconnect the prior cycle's nodes before adding new ones.
    timers.advance(3000);
    expect(audio.made).toHaveLength(8);
    expect(audio.gains).toHaveLength(4);
    expect(audio.made.slice(0, 4).every((o) => o.stopped.length === 2)).toBe(true);
    expect(audio.gains.slice(0, 2).every((g) => g.disconnected === 1)).toBe(true);
    expect(audio.gains.slice(2, 4).every((g) => g.disconnected === 0)).toBe(true);

    sounds.dispose();
    expect(audio.gains.slice(2, 4).every((g) => g.disconnected === 1)).toBe(true);
  });

  it("the_ring_back_is_one_quiet_tone_and_gives_way_to_a_ring", () => {
    const audio = fakeAudio();
    const timers = manualTimers();
    const sounds = createCallSounds({ audio: () => audio.context, ...timers, target: null });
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
    const sounds = createCallSounds({ audio: () => audio.context, ...timers, target: null });
    expect(() => sounds.play({ kind: "ring", key: "c1" })).not.toThrow();
    timers.advance(6000);
    expect(audio.made).toHaveLength(0);

    sounds.unlock();
    await flush();
    expect(audio.made).toHaveLength(4);
    sounds.play(null);
  });

  it("unlock_retries_until_context_is_running_and_rearms_when_suspended_again", async () => {
    const audio = fakeAudio("suspended");
    const timers = manualTimers();
    const target = trackedTarget();
    // First resume resolves without unlocking (e.g. iOS pointerdown); second succeeds.
    audio.context.resume
      .mockImplementationOnce(() => Promise.resolve())
      .mockImplementationOnce(() => {
        audio.context.state = "running";
        return Promise.resolve();
      });

    const sounds = createCallSounds({ audio: () => audio.context, ...timers, target });
    sounds.play({ kind: "ring", key: "c1" });
    expect(audio.made).toHaveLength(0);
    expect(target.counts.get("pointerdown")).toBe(1);
    expect(target.counts.get("click")).toBe(1);
    expect(target.counts.get("touchend")).toBe(1);
    expect(target.counts.get("keydown")).toBe(1);

    // Non-activating keys do not strip listeners or attempt resume.
    for (const key of ["Tab", "Shift", "Escape"]) {
      target.dispatchEvent(Object.assign(new Event("keydown"), { key }));
    }
    expect(audio.context.resume).not.toHaveBeenCalled();
    expect(target.counts.get("keydown")).toBe(1);

    // Failed pointerdown keeps all unlock listeners armed.
    target.dispatchEvent(new Event("pointerdown"));
    await flush();
    expect(audio.context.resume).toHaveBeenCalledTimes(1);
    expect(audio.made).toHaveLength(0);
    expect(target.counts.get("pointerdown")).toBe(1);
    expect(target.counts.get("touchend")).toBe(1);

    // Activating touchend reaches `running`: listeners are removed and ring sounds immediately.
    target.dispatchEvent(new Event("touchend"));
    await flush();
    expect(audio.context.resume).toHaveBeenCalledTimes(2);
    expect(audio.made).toHaveLength(4);
    expect(target.counts.get("pointerdown")).toBe(0);
    expect(target.counts.get("click")).toBe(0);
    expect(target.counts.get("touchend")).toBe(0);
    expect(target.counts.get("keydown")).toBe(0);

    // Later interruption suspends the context again: starting a new sound re-arms unlock listeners.
    audio.context.state = "suspended";
    audio.context.resume.mockImplementationOnce(() => {
      audio.context.state = "running";
      return Promise.resolve();
    });
    sounds.play({ kind: "ring", key: "c2" });
    expect(audio.made).toHaveLength(4);
    expect(target.counts.get("click")).toBe(1);

    target.dispatchEvent(new Event("click"));
    await flush();
    expect(audio.made).toHaveLength(8);
    expect(target.counts.get("click")).toBe(0);
    sounds.dispose();
  });

  it("dispose_closes_audio_context_clears_listeners_and_ignores_late_resume", async () => {
    const audio = fakeAudio("suspended");
    const timers = manualTimers();
    const target = trackedTarget();
    const storage = memoryStorage();
    let resolveResume!: () => void;
    audio.context.resume.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveResume = () => {
            audio.context.state = "running";
            resolve();
          };
        }),
    );

    const sounds = createCallSounds({ audio: () => audio.context, ...timers, target, storage, tabId: "tab-1" });
    sounds.play({ kind: "ring", key: "c1" });
    sounds.unlock();
    expect(target.counts.get("pagehide")).toBe(1);
    expect(target.counts.get("click")).toBe(1);

    sounds.dispose();
    expect(audio.closed).toBe(1);
    expect(timers.pending()).toBe(0);
    expect(target.counts.get("pagehide")).toBe(0);
    expect(target.counts.get("click")).toBe(0);

    // A resume resolving after dispose must not schedule oscillators or timers.
    resolveResume();
    await flush();
    expect(audio.made).toHaveLength(0);
    expect(timers.pending()).toBe(0);
  });

  it("no_web_audio_or_a_failing_factory_never_throws", () => {
    const timers = manualTimers();
    for (const audio of [() => null, () => { throw new Error("blocked"); }]) {
      const sounds = createCallSounds({ audio, ...timers, target: null });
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
    const sounds = createCallSounds({ audio: () => broken.context, ...timers, target: null });
    expect(() => sounds.play({ kind: "ringback", key: "c2" })).not.toThrow();
  });

  it("only_one_tab_rings_for_the_same_call", () => {
    const storage = memoryStorage();
    const timers = manualTimers();
    const first = fakeAudio();
    const second = fakeAudio();
    const a = createCallSounds({ audio: () => first.context, ...timers, storage, tabId: "a", target: null });
    const b = createCallSounds({ audio: () => second.context, ...timers, storage, tabId: "b", target: null });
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

  it("pagehide_releases_held_lease_and_expired_leases_are_pruned_on_acquire", () => {
    const storage = memoryStorage({
      [`${RING_LEASE_PREFIX}expired`]: JSON.stringify({ tab: "dead", until: -1 }),
      [`${RING_LEASE_PREFIX}broken`]: "not-json",
      [`${RING_LEASE_PREFIX}live`]: JSON.stringify({ tab: "other", until: 99_999 }),
      gmed_theme: "dark",
    });
    const timers = manualTimers();
    const targetA = trackedTarget();
    const first = fakeAudio();
    const second = fakeAudio();
    const a = createCallSounds({ audio: () => first.context, ...timers, storage, tabId: "a", target: targetA });
    const b = createCallSounds({ audio: () => second.context, ...timers, storage, tabId: "b", target: null });

    a.play({ kind: "ring", key: "c1" });
    // Expired and corrupted ring leases are pruned; active leases and unrelated keys stay.
    expect(storage.getItem(`${RING_LEASE_PREFIX}expired`)).toBeNull();
    expect(storage.getItem(`${RING_LEASE_PREFIX}broken`)).toBeNull();
    expect(storage.getItem(`${RING_LEASE_PREFIX}live`)).not.toBeNull();
    expect(storage.getItem("gmed_theme")).toBe("dark");
    expect(storage.getItem(`${RING_LEASE_PREFIX}c1`)).not.toBeNull();

    b.play({ kind: "ring", key: "c1" });
    expect(second.made).toHaveLength(0);

    // Navigating away / closing tab A immediately releases its lease.
    targetA.dispatchEvent(new Event("pagehide"));
    expect(storage.getItem(`${RING_LEASE_PREFIX}c1`)).toBeNull();

    timers.advance(3000);
    expect(second.made.length).toBeGreaterThan(0);
    a.dispose();
    b.dispose();
  });
});
