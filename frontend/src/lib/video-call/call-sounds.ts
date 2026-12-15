import { callSoundFor, type CallSound, type CallSoundKind } from "./call-sound-decision";

export { callSoundFor, type CallSound, type CallSoundKind };

/**
 * The call's two sounds, made with the Web Audio API (no audio files): the
 * ring tone while an incoming card is on screen, and a quiet ring-back for
 * the caller while their own call rings and nobody else has entered.
 *
 * Browsers start an `AudioContext` suspended until an activating user gesture:
 * unlock listeners stay armed until `ctx.state === "running"` and re-arm if a
 * sound later finds the context suspended again. A sound asked for while the
 * context is suspended starts silently and sounds from the first cycle after it
 * runs. Nothing here throws or logs.
 */

/** The part of `AudioContext` the sounds use. */
export interface AudioContextLike {
  readonly state: string;
  readonly currentTime: number;
  readonly destination: unknown;
  resume(): Promise<void>;
  close?(): Promise<void> | void;
  createOscillator(): OscillatorLike;
  createGain(): GainLike;
}

export interface OscillatorLike {
  frequency: { value: number };
  connect(target: unknown): unknown;
  start(when?: number): void;
  stop(when?: number): void;
}

export interface GainLike {
  gain: {
    setValueAtTime(value: number, time: number): unknown;
    linearRampToValueAtTime(value: number, time: number): unknown;
  };
  connect(target: unknown): unknown;
  disconnect(): void;
}

/** Makes the context; `null` where the browser has no Web Audio. */
export type AudioFactory = () => AudioContextLike | null;

/** Event target for autoplay-unlock gestures and `pagehide` lease release. */
export type CallSoundsTarget = Pick<EventTarget, "addEventListener" | "removeEventListener">;

export interface CallSoundsDeps {
  audio: AudioFactory;
  setTimer: (fn: () => void, ms: number) => unknown;
  clearTimer: (handle: unknown) => void;
  now: () => number;
  /** Shared between the tabs of this browser (localStorage): one tab rings per call. */
  storage?: Storage;
  tabId?: string;
  /** Browser window or test event target; defaults to `window` when present. */
  target?: CallSoundsTarget | null;
}

export interface CallSounds {
  /** Plays `sound` (or nothing): the same sound again changes nothing. */
  play(sound: CallSound | null): void;
  /** Attempts to create and resume the context on a user gesture. */
  unlock(): void;
  /** Arms gesture unlock listeners until the context reaches `running`. */
  armUnlock(): void;
  dispose(): void;
}

interface Pattern {
  /** Hz; two at once make the classic two-tone ring. */
  tones: number[];
  volume: number;
  /** `[start, end]` seconds of each burst within one cycle. */
  bursts: [number, number][];
  cycleMs: number;
}

const PATTERNS: Record<CallSoundKind, Pattern> = {
  // Two short bursts, then a pause: 0.4 s on, 0.2 off, 0.4 on, 2 s off.
  ring: { tones: [400, 450], volume: 0.12, bursts: [[0, 0.4], [0.6, 1]], cycleMs: 3000 },
  // The European ring-back: 1 s of 425 Hz every 5 s, quieter.
  ringback: { tones: [425], volume: 0.04, bursts: [[0, 1]], cycleMs: 5000 },
};

const RAMP_SECONDS = 0.02;
/** localStorage key of the tab that rings for a call. */
export const RING_LEASE_PREFIX = "gmed_video_call_ring_owner:";

const UNLOCK_EVENTS = ["pointerdown", "click", "touchend", "keydown"] as const;
const NON_ACTIVATING_KEYS = new Set([
  "Escape",
  "Tab",
  "Shift",
  "Control",
  "Alt",
  "Meta",
  "CapsLock",
  "NumLock",
  "ScrollLock",
]);

/** `window.AudioContext ?? window.webkitAudioContext`, or `null`. */
export function browserAudioFactory(): AudioContextLike | null {
  if (typeof window === "undefined") return null;
  const scope = window as unknown as {
    AudioContext?: new () => AudioContextLike;
    webkitAudioContext?: new () => AudioContextLike;
  };
  const Context = scope.AudioContext ?? scope.webkitAudioContext;
  return Context ? new Context() : null;
}

/** `window.localStorage`, or `undefined` when unavailable. */
export function browserLocalStorage(): Storage | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

/** Removes all ring lease keys from storage (called on sign-out for privacy on shared workstations). */
export function clearAllRingLeases(storage: Storage | undefined = browserLocalStorage()): void {
  if (!storage) return;
  try {
    const keys: string[] = [];
    for (let i = 0; i < storage.length; i += 1) {
      const key = storage.key(i);
      if (key && key.startsWith(RING_LEASE_PREFIX)) keys.push(key);
    }
    for (const key of keys) storage.removeItem(key);
  } catch {
    /* Storage unavailable. */
  }
}

export function createCallSounds(deps: CallSoundsDeps): CallSounds {
  const tabId = deps.tabId ?? Math.random().toString(36).slice(2);
  const target: CallSoundsTarget | null =
    deps.target !== undefined ? deps.target : typeof window !== "undefined" ? window : null;
  let context: AudioContextLike | null = null;
  let contextFailed = false;
  let disposed = false;
  let current: CallSound | null = null;
  let timer: unknown = null;
  /** Whether the current cycle made a sound (a skipped one is made up on unlock). */
  let sounding = false;
  let unlockArmed = false;
  let nodes: { oscillators: OscillatorLike[]; gain: GainLike }[] = [];

  const ensureContext = (): AudioContextLike | null => {
    if (disposed || context || contextFailed) return context;
    try {
      context = deps.audio();
    } catch {
      context = null;
    }
    if (!context) contextFailed = true;
    return context;
  };

  const leaseKey = (sound: CallSound) => `${RING_LEASE_PREFIX}${sound.key}`;
  const leaseMs = (sound: CallSound) => PATTERNS[sound.kind].cycleMs * 2;

  const pruneExpiredLeases = (storage: Storage, now: number) => {
    try {
      const stale: string[] = [];
      for (let i = 0; i < storage.length; i += 1) {
        const key = storage.key(i);
        if (!key || !key.startsWith(RING_LEASE_PREFIX)) continue;
        const raw = storage.getItem(key);
        if (!raw) {
          stale.push(key);
          continue;
        }
        try {
          const lease = JSON.parse(raw) as { until?: unknown };
          if (typeof lease.until !== "number" || lease.until <= now) stale.push(key);
        } catch {
          stale.push(key);
        }
      }
      for (const key of stale) storage.removeItem(key);
    } catch {
      /* Storage unavailable. */
    }
  };

  /** Whether this tab may sound `sound` now; renews the lease when it may. */
  const holdLease = (sound: CallSound): boolean => {
    if (sound.kind !== "ring" || !deps.storage) return true;
    try {
      const now = deps.now();
      pruneExpiredLeases(deps.storage, now);
      const raw = deps.storage.getItem(leaseKey(sound));
      const lease = raw ? (JSON.parse(raw) as { tab?: unknown; until?: unknown }) : null;
      if (lease && lease.tab !== tabId && typeof lease.until === "number" && lease.until > now) return false;
      deps.storage.setItem(leaseKey(sound), JSON.stringify({ tab: tabId, until: now + leaseMs(sound) }));
    } catch {
      /* Storage unavailable: every tab rings. */
    }
    return true;
  };

  const releaseLease = (sound: CallSound) => {
    if (sound.kind !== "ring" || !deps.storage) return;
    try {
      const raw = deps.storage.getItem(leaseKey(sound));
      const lease = raw ? (JSON.parse(raw) as { tab?: unknown }) : null;
      if (lease?.tab === tabId) deps.storage.removeItem(leaseKey(sound));
    } catch {
      /* Storage unavailable. */
    }
  };

  const silence = () => {
    for (const { oscillators, gain } of nodes) {
      for (const oscillator of oscillators) {
        try {
          oscillator.stop();
        } catch {
          /* Already stopped. */
        }
      }
      try {
        gain.disconnect();
      } catch {
        /* Already disconnected. */
      }
    }
    nodes = [];
  };

  const disarmUnlock = () => {
    if (!unlockArmed || !target) return;
    unlockArmed = false;
    for (const eventName of UNLOCK_EVENTS) {
      target.removeEventListener(eventName, onUnlockGesture, true);
    }
  };

  const armUnlock = () => {
    if (disposed || unlockArmed || contextFailed || !target) return;
    if (context?.state === "running") return;
    unlockArmed = true;
    for (const eventName of UNLOCK_EVENTS) {
      target.addEventListener(eventName, onUnlockGesture, true);
    }
  };

  /** Schedules one cycle of `sound` from now; `false` when nothing could sound. */
  const soundCycle = (sound: CallSound): boolean => {
    const ctx = ensureContext();
    if (!ctx) return false;
    if (ctx.state !== "running") {
      armUnlock();
      return false;
    }
    if (!holdLease(sound)) return false;
    const pattern = PATTERNS[sound.kind];
    // Stop and disconnect any prior cycle's nodes so lagged timers cannot overlap or leak them.
    silence();
    try {
      const start = ctx.currentTime;
      for (const [from, to] of pattern.bursts) {
        const gain = ctx.createGain();
        const at = start + from;
        const end = start + to;
        gain.gain.setValueAtTime(0, at);
        gain.gain.linearRampToValueAtTime(pattern.volume, at + RAMP_SECONDS);
        gain.gain.setValueAtTime(pattern.volume, end - RAMP_SECONDS);
        gain.gain.linearRampToValueAtTime(0, end);
        gain.connect(ctx.destination);
        const oscillators = pattern.tones.map((tone) => {
          const oscillator = ctx.createOscillator();
          oscillator.frequency.value = tone;
          oscillator.connect(gain);
          oscillator.start(at);
          oscillator.stop(end);
          return oscillator;
        });
        nodes.push({ oscillators, gain });
      }
      return true;
    } catch {
      silence();
      return false;
    }
  };

  const tick = () => {
    timer = null;
    if (disposed) return;
    const sound = current;
    if (!sound) return;
    sounding = soundCycle(sound);
    timer = deps.setTimer(tick, PATTERNS[sound.kind].cycleMs);
  };

  const stop = () => {
    if (timer !== null) deps.clearTimer(timer);
    timer = null;
    silence();
    if (current) releaseLease(current);
    current = null;
    sounding = false;
  };

  const unlock = () => {
    if (disposed) return;
    const ctx = ensureContext();
    if (!ctx) {
      disarmUnlock();
      return;
    }
    if (ctx.state === "running") {
      disarmUnlock();
      if (current && !sounding) {
        if (timer !== null) deps.clearTimer(timer);
        tick();
      }
      return;
    }
    let resumed: Promise<void>;
    try {
      resumed = ctx.resume();
    } catch {
      return;
    }
    void Promise.resolve(resumed)
      .then(() => {
        if (disposed || ctx !== context) return;
        if (ctx.state !== "running") return;
        disarmUnlock();
        // A sound waiting silently starts now instead of at its next cycle.
        if (current && !sounding) {
          if (timer !== null) deps.clearTimer(timer);
          tick();
        }
      })
      .catch(() => undefined);
  };

  function onUnlockGesture(event: Event) {
    if (event.type === "keydown") {
      const key = (event as { key?: unknown }).key;
      if (typeof key === "string" && NON_ACTIVATING_KEYS.has(key)) return;
    }
    unlock();
  }

  const onPageHide = () => {
    stop();
  };
  target?.addEventListener("pagehide", onPageHide);

  return {
    play(sound) {
      if (disposed) return;
      if (sound?.kind === current?.kind && sound?.key === current?.key) return;
      stop();
      if (!sound) return;
      current = sound;
      tick();
    },
    unlock,
    armUnlock,
    dispose() {
      if (disposed) return;
      disposed = true;
      disarmUnlock();
      target?.removeEventListener("pagehide", onPageHide);
      stop();
      const ctx = context;
      context = null;
      if (ctx?.close) {
        try {
          void Promise.resolve(ctx.close()).catch(() => undefined);
        } catch {
          /* Already closed. */
        }
      }
    },
  };
}
