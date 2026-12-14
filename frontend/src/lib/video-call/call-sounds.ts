import type { VideoCallSnapshot } from "./call-store";

/**
 * The call's two sounds, made with the Web Audio API (no audio files): the
 * ring tone while an incoming card is on screen, and a quiet ring-back for
 * the caller while their own call rings and nobody else has entered.
 *
 * Browsers start an `AudioContext` suspended until the first user gesture:
 * the provider calls `unlock()` on the first pointerdown/keydown. A sound
 * asked for while the context is suspended starts silently and sounds from
 * the first cycle after it runs. Nothing here throws or logs.
 */

export type CallSoundKind = "ring" | "ringback";

/** The sound the snapshot asks for; `key` names the call it belongs to. */
export interface CallSound {
  kind: CallSoundKind;
  key: string;
}

/**
 * The ring while a card is shown (the store's 45 s window; answer, decline,
 * another tab, the call ending or a reset take the card away); otherwise the
 * ring-back while my own connected call still rings and nobody else is in it.
 */
export function callSoundFor(snapshot: VideoCallSnapshot): CallSound | null {
  const card = snapshot.incoming[0];
  if (card) return { kind: "ring", key: card.id };
  const call = snapshot.call;
  if (!call || snapshot.phase !== "connected" || call.state !== "ringing") return null;
  if (snapshot.tiles.some((tile) => !tile.isLocal)) return null;
  return { kind: "ringback", key: call.id };
}

/** The part of `AudioContext` the sounds use. */
export interface AudioContextLike {
  readonly state: string;
  readonly currentTime: number;
  readonly destination: unknown;
  resume(): Promise<void>;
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

export interface CallSoundsDeps {
  audio: AudioFactory;
  setTimer: (fn: () => void, ms: number) => unknown;
  clearTimer: (handle: unknown) => void;
  now: () => number;
  /** Shared between the tabs of this browser (localStorage): one tab rings per call. */
  storage?: Storage;
  tabId?: string;
}

export interface CallSounds {
  /** Plays `sound` (or nothing): the same sound again changes nothing. */
  play(sound: CallSound | null): void;
  /** The first user gesture: create and resume the context. */
  unlock(): void;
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
const LEASE_PREFIX = "gmed_video_call_ring_owner:";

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

export function createCallSounds(deps: CallSoundsDeps): CallSounds {
  const tabId = deps.tabId ?? Math.random().toString(36).slice(2);
  let context: AudioContextLike | null = null;
  let contextFailed = false;
  let current: CallSound | null = null;
  let timer: unknown = null;
  /** Whether the current cycle made a sound (a skipped one is made up on unlock). */
  let sounding = false;
  let nodes: { oscillators: OscillatorLike[]; gain: GainLike }[] = [];

  const ensureContext = (): AudioContextLike | null => {
    if (context || contextFailed) return context;
    try {
      context = deps.audio();
    } catch {
      context = null;
    }
    if (!context) contextFailed = true;
    return context;
  };

  const leaseKey = (sound: CallSound) => `${LEASE_PREFIX}${sound.key}`;
  const leaseMs = (sound: CallSound) => PATTERNS[sound.kind].cycleMs * 2;

  /** Whether this tab may sound `sound` now; renews the lease when it may. */
  const holdLease = (sound: CallSound): boolean => {
    if (sound.kind !== "ring" || !deps.storage) return true;
    try {
      const raw = deps.storage.getItem(leaseKey(sound));
      const lease = raw ? (JSON.parse(raw) as { tab?: unknown; until?: unknown }) : null;
      const now = deps.now();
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

  /** Schedules one cycle of `sound` from now; `false` when nothing could sound. */
  const soundCycle = (sound: CallSound): boolean => {
    const ctx = ensureContext();
    if (!ctx || ctx.state !== "running") return false;
    if (!holdLease(sound)) return false;
    const pattern = PATTERNS[sound.kind];
    try {
      nodes = [];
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

  return {
    play(sound) {
      if (sound?.kind === current?.kind && sound?.key === current?.key) return;
      stop();
      if (!sound) return;
      current = sound;
      tick();
    },
    unlock() {
      const ctx = ensureContext();
      if (!ctx || ctx.state === "running") return;
      let resumed: Promise<void>;
      try {
        resumed = ctx.resume();
      } catch {
        return;
      }
      void Promise.resolve(resumed)
        .then(() => {
          // A sound waiting silently starts now instead of at its next cycle.
          if (current && !sounding && ctx.state === "running") {
            if (timer !== null) deps.clearTimer(timer);
            tick();
          }
        })
        .catch(() => undefined);
    },
    dispose() {
      stop();
    },
  };
}
