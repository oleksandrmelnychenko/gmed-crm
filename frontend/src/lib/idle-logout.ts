import { useCallback, useEffect, useRef, useState } from "react";

const ACTIVITY_KEY = "gmed_last_activity";
const LIMIT_KEY = "gmed_idle_logout_minutes";
const CHECK_INTERVAL_MS = 30_000;
const WARNING_CHECK_INTERVAL_MS = 1_000;
const MIN_CHECK_DELAY_MS = 250;
const WRITE_THROTTLE_MS = 5_000;
export const ACTIVITY_EVENTS = [
  "pointerdown",
  "keydown",
  "wheel",
  "touchstart",
  "mousemove",
  "scroll",
] as const;

export const DEFAULT_IDLE_LOGOUT_MINUTES = 120;
export const IDLE_WARNING_MS = 2 * 60_000;

function asMinutes(value: unknown): number | null {
  const parsed = typeof value === "string" ? (value.trim() === "" ? Number.NaN : Number(value)) : value;
  return typeof parsed === "number" && Number.isFinite(parsed) && parsed >= 0 ? parsed : null;
}

export function resolveIdleLogoutMinutes(raw: string | undefined, serverMinutes?: number | null): number {
  return asMinutes(serverMinutes) ?? asMinutes(raw) ?? DEFAULT_IDLE_LOGOUT_MINUTES;
}

export function isIdleExpired(lastActivity: number | null, now: number, limitMinutes: number): boolean {
  return idlePhase(lastActivity, now, limitMinutes).kind === "expired";
}

export type IdlePhase =
  | { kind: "active"; warningAt: number | null }
  | { kind: "warning"; deadline: number }
  | { kind: "expired" };

export function idlePhase(lastActivity: number | null, now: number, limitMinutes: number): IdlePhase {
  if (limitMinutes <= 0 || lastActivity === null) return { kind: "active", warningAt: null };
  const limitMs = limitMinutes * 60_000;
  const deadline = lastActivity + limitMs;
  if (now >= deadline) return { kind: "expired" };
  if (limitMs <= IDLE_WARNING_MS) return { kind: "active", warningAt: null };
  const warningAt = deadline - IDLE_WARNING_MS;
  return now >= warningAt ? { kind: "warning", deadline } : { kind: "active", warningAt };
}

export interface IdleTrackerOptions {
  limitMinutes: number;
  now?: () => number;
  readStamp: () => number | null;
  writeStamp: (value: number) => void;
  onIdle: () => void;
  onWarning: (deadline: number | null) => void;
}

export interface IdleTracker {
  /** Input in this tab. Ignored while the warning is open: only "continue" (or another tab) ends it. */
  activity: (at?: number) => void;
  /** "Continue working": a fresh stamp for every tab, the warning closes. */
  stayActive: () => void;
  check: () => number;
}

export function createIdleTracker(options: IdleTrackerOptions): IdleTracker {
  const now = options.now ?? Date.now;
  let lastSeen = now();
  let lastWritten = Number.NEGATIVE_INFINITY;
  let warningDeadline: number | null = null;
  let ended = false;

  const write = (value: number) => {
    lastWritten = value;
    options.writeStamp(value);
  };
  const setWarning = (deadline: number | null) => {
    if (deadline === warningDeadline) return;
    warningDeadline = deadline;
    options.onWarning(deadline);
  };

  write(lastSeen);

  const check = () => {
    if (ended) return CHECK_INTERVAL_MS;
    const at = now();
    const phase = idlePhase(Math.max(lastSeen, options.readStamp() ?? 0), at, options.limitMinutes);
    if (phase.kind === "expired") {
      ended = true;
      setWarning(null);
      options.onIdle();
      return CHECK_INTERVAL_MS;
    }
    if (phase.kind === "warning") {
      setWarning(phase.deadline);
      return WARNING_CHECK_INTERVAL_MS;
    }
    setWarning(null);
    return phase.warningAt === null
      ? CHECK_INTERVAL_MS
      : Math.min(CHECK_INTERVAL_MS, Math.max(MIN_CHECK_DELAY_MS, phase.warningAt - at));
  };

  return {
    activity(at = now()) {
      if (ended || warningDeadline !== null) return;
      // The first input after a sleep past the limit (or into the warning)
      // must not revive the session: the phase is checked before it counts.
      const phase = idlePhase(Math.max(lastSeen, options.readStamp() ?? 0), at, options.limitMinutes);
      if (phase.kind !== "active") {
        check();
        return;
      }
      lastSeen = at;
      if (lastSeen - lastWritten >= WRITE_THROTTLE_MS) write(lastSeen);
    },
    stayActive() {
      if (ended) return;
      lastSeen = now();
      write(lastSeen);
      setWarning(null);
    },
    check,
  };
}

/** The trackers running in this tab (one per mounted `useIdleLogout`). */
const liveTrackers = new Set<IdleTracker>();

/**
 * Counts as input for every tracker of this browser, like a pointer event:
 * this tab's trackers take it (same warning and expiry gating), and their
 * stamp write tells the other tabs. Used while a video call runs without
 * mouse or keyboard input.
 */
export function markUserActivity(now: number = Date.now()): void {
  for (const tracker of liveTrackers) tracker.activity(now);
}

/** Lets `markUserActivity` reach `tracker`; returns the unregister. */
export function registerIdleTracker(tracker: IdleTracker): () => void {
  liveTrackers.add(tracker);
  return () => {
    liveTrackers.delete(tracker);
  };
}

function readLastActivity(): number | null {
  try {
    const raw = window.localStorage.getItem(ACTIVITY_KEY);
    const parsed = raw === null ? Number.NaN : Number(raw);
    return Number.isFinite(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function writeLastActivity(value: number) {
  try {
    window.localStorage.setItem(ACTIVITY_KEY, String(value));
  } catch {
    void 0;
  }
}

function rememberIdleLimit(minutes: number) {
  try {
    window.localStorage.setItem(LIMIT_KEY, String(minutes));
  } catch {
    void 0;
  }
}

export function rememberedIdleLogoutMinutes(): number | null {
  try {
    return asMinutes(window.localStorage.getItem(LIMIT_KEY));
  } catch {
    return null;
  }
}

export function forgetLastActivity() {
  try {
    window.localStorage.removeItem(ACTIVITY_KEY);
  } catch {
    void 0;
  }
}

export function isStoredSessionIdleExpired(limitMinutes: number, now = Date.now()): boolean {
  return isIdleExpired(readLastActivity(), now, limitMinutes);
}

export interface IdleLogoutState {
  warningDeadline: number | null;
  stayActive: () => void;
}

function startIdleMonitor(options: {
  limitMinutes: number;
  onIdle: () => void;
  onWarning: (deadline: number | null) => void;
  onTrackerMount: (tracker: IdleTracker) => void;
  onTrackerUnmount: (tracker: IdleTracker) => void;
}): () => void {
  let disposed = false;
  let timer: number | undefined;
  const tracker = createIdleTracker({
    limitMinutes: options.limitMinutes,
    readStamp: readLastActivity,
    writeStamp: writeLastActivity,
    onIdle: options.onIdle,
    onWarning: options.onWarning,
  });
  options.onTrackerMount(tracker);
  const unregister = registerIdleTracker(tracker);
  const check = () => {
    if (disposed) return;
    window.clearTimeout(timer);
    const nextDelay = tracker.check();
    if (disposed) return;
    timer = window.setTimeout(check, nextDelay);
  };
  const touch = () => tracker.activity();
  const onVisible = () => {
    if (document.visibilityState === "visible") check();
  };
  const onStorage = (event: StorageEvent) => {
    if (event.key === ACTIVITY_KEY) check();
  };

  check();
  const listenerOptions = { capture: true, passive: true } as const;
  for (const name of ACTIVITY_EVENTS) window.addEventListener(name, touch, listenerOptions);
  document.addEventListener("visibilitychange", onVisible);
  window.addEventListener("storage", onStorage);

  return () => {
    disposed = true;
    document.removeEventListener("visibilitychange", onVisible);
    window.removeEventListener("storage", onStorage);
    for (const name of ACTIVITY_EVENTS) window.removeEventListener(name, touch, listenerOptions);
    window.clearTimeout(timer);
    unregister();
    options.onTrackerUnmount(tracker);
    options.onWarning(null);
  };
}

export function useIdleLogout(active: boolean, onIdle: () => void, limitMinutes: number): IdleLogoutState {
  const onIdleRef = useRef(onIdle);
  const trackerRef = useRef<IdleTracker | null>(null);
  const [warningDeadline, setWarningDeadline] = useState<number | null>(null);
  useEffect(() => {
    onIdleRef.current = onIdle;
  }, [onIdle]);

  useEffect(() => {
    if (active) rememberIdleLimit(limitMinutes);
    if (!active || limitMinutes <= 0) return undefined;

    return startIdleMonitor({
      limitMinutes,
      onIdle: () => onIdleRef.current(),
      onWarning: setWarningDeadline,
      onTrackerMount: (tracker) => {
        trackerRef.current = tracker;
      },
      onTrackerUnmount: (tracker) => {
        if (trackerRef.current === tracker) trackerRef.current = null;
      },
    });
  }, [active, limitMinutes]);

  const stayActive = useCallback(() => trackerRef.current?.stayActive(), []);
  return { warningDeadline, stayActive };
}
