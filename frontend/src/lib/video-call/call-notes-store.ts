import * as videoCallApi from "./api";
import { mergeCallNotes } from "./call-notes-merge";
import { errorCode } from "./call-store";

/** A pause in typing after which the notes are saved (every save is an audit record). */
export const NOTES_SAVE_AFTER_MS = 4_000;
/** Saved at the latest after this long of typing without a pause. */
export const NOTES_SAVE_AT_LATEST_MS = 20_000;
export const NOTES_RETRY_AFTER_MS = 10_000;
const MAX_MERGES = 5;

export interface CallNotesTarget {
  callId: string;
  /** Whose window it is; the text never outlives the sign-in. */
  userId: string;
  /** The other people of the call. */
  name: string;
  /** The patient of the call; without one nothing can go into a medical record. */
  patientId: string | null;
}

export interface CallNotesState extends CallNotesTarget {
  text: string;
  load: "loading" | "ready" | "failed";
  save: "saved" | "unsaved" | "saving" | "failed";
}

export interface CallNotesDeps {
  api: Pick<typeof videoCallApi, "fetchVideoCallDetails" | "updateVideoCallMetadata">;
  setTimer: (fn: () => void, ms: number) => unknown;
  clearTimer: (handle: unknown) => void;
  now: () => number;
}

/** Saves `text`, which started from `base`; somebody else's change meanwhile is merged in, never overwritten. */
export async function saveCallNotes(
  api: CallNotesDeps["api"],
  callId: string,
  base: string,
  text: string,
): Promise<{ details: videoCallApi.VideoCallDetails; sent: string }> {
  let from = base;
  let sent = text;
  for (let merges = 0; ; merges += 1) {
    try {
      const details = await api.updateVideoCallMetadata(callId, { notes: sent.trim() || null, notes_base: from });
      return { details, sent };
    } catch (error) {
      if (errorCode(error) !== "video_call_notes_changed" || merges >= MAX_MERGES) throw error;
      const theirs = (await api.fetchVideoCallDetails(callId)).notes ?? "";
      sent = mergeCallNotes(from, sent, theirs);
      from = theirs;
    }
  }
}

/** Worth another try without the person doing anything: no answer at all, or a server fault. */
function isTemporary(error: unknown) {
  const status = (error as { status?: unknown } | null)?.status;
  return typeof status !== "number" || status === 0 || status >= 500;
}

/**
 * The notes window of a call: one at a time, kept in memory only, outside the
 * views, so the text survives collapsing, expanding and the end of the call.
 * The window stays open until it is closed, and closes only once saved.
 */
export function createCallNotesStore(deps: CallNotesDeps) {
  let state: CallNotesState | null = null;
  let base = "";
  let dirtySince: number | null = null;
  let timer: unknown = null;
  let inflight: Promise<boolean> | null = null;
  /** Grows with every opened or dropped window: answers for an earlier one are ignored. */
  let session = 0;
  const listeners = new Set<() => void>();

  const emit = () => {
    for (const listener of listeners) listener();
  };
  const set = (patch: Partial<CallNotesState>) => {
    if (!state) return;
    state = { ...state, ...patch };
    emit();
  };
  const stopTimer = () => {
    if (timer !== null) deps.clearTimer(timer);
    timer = null;
  };
  const isDirty = () => state !== null && state.load === "ready" && state.text.trim() !== base.trim();
  const schedule = (ms: number) => {
    stopTimer();
    timer = deps.setTimer(() => {
      timer = null;
      void saveOnce();
    }, ms);
  };

  function saveOnce(): Promise<boolean> {
    if (inflight) return inflight;
    if (!state || !isDirty()) return Promise.resolve(true);
    stopTimer();
    const mySession = session;
    const { callId, text } = state;
    set({ save: "saving" });
    const run = (async () => {
      try {
        const { details, sent } = await saveCallNotes(deps.api, callId, base, text);
        if (session !== mySession || !state) return true;
        // Typed on while saving: what the colleague wrote is merged into what is in the field now.
        const typed = state.text;
        const merged = sent === text ? typed : typed === text ? sent : mergeCallNotes(text, typed, sent);
        base = details.notes ?? "";
        dirtySince = null;
        set({ text: merged, save: "saved" });
        if (isDirty()) {
          dirtySince = deps.now();
          set({ save: "unsaved" });
          schedule(NOTES_SAVE_AFTER_MS);
        }
        return true;
      } catch (error) {
        if (session !== mySession || !state) return false;
        set({ save: "failed" });
        if (isTemporary(error)) schedule(NOTES_RETRY_AFTER_MS);
        return false;
      }
    })().finally(() => {
      if (inflight === run) inflight = null;
    });
    inflight = run;
    return run;
  }

  /** Saves everything typed so far; `false` when it could not be saved. */
  async function flush(): Promise<boolean> {
    const mySession = session;
    while (session === mySession && (inflight || isDirty())) {
      if (!(await saveOnce())) return false;
    }
    return true;
  }

  async function load() {
    if (!state) return;
    const mySession = session;
    set({ load: "loading" });
    try {
      const details = await deps.api.fetchVideoCallDetails(state.callId);
      if (session !== mySession) return;
      base = details.notes ?? "";
      set({ load: "ready", text: base, save: "saved" });
    } catch {
      if (session === mySession) set({ load: "failed" });
    }
  }

  function discard() {
    session += 1;
    stopTimer();
    inflight = null;
    base = "";
    dirtySince = null;
    if (!state) return;
    state = null;
    emit();
  }

  async function close(): Promise<boolean> {
    const mySession = session;
    if (!(await flush())) return false;
    if (session === mySession) discard();
    return true;
  }

  return {
    getSnapshot: (): CallNotesState | null => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    /** Opens the notes of a call. Those of an earlier call are saved first and stay open if that fails. */
    async open(target: CallNotesTarget) {
      if (state && state.userId === target.userId) {
        if (state.callId === target.callId) return;
        if (!(await close())) return;
      }
      discard();
      state = { ...target, text: "", load: "loading", save: "saved" };
      await load();
    },
    setText(text: string) {
      if (!state || state.load !== "ready") return;
      set({ text });
      if (inflight) return;
      if (!isDirty()) {
        stopTimer();
        dirtySince = null;
        set({ save: "saved" });
        return;
      }
      dirtySince ??= deps.now();
      set({ save: "unsaved" });
      schedule(Math.max(0, Math.min(NOTES_SAVE_AFTER_MS, dirtySince + NOTES_SAVE_AT_LATEST_MS - deps.now())));
    },
    flush,
    /** `flush`, but hanging up never waits longer than `ms` for it. */
    flushWithin: (ms: number) =>
      new Promise<void>((resolve) => {
        if (!inflight && !isDirty()) {
          resolve();
          return;
        }
        const handle = deps.setTimer(resolve, ms);
        void flush().then(() => {
          deps.clearTimer(handle);
          resolve();
        });
      }),
    reload: load,
    close,
    discard,
  };
}

export const callNotes = createCallNotesStore({
  api: videoCallApi,
  setTimer: (fn, ms) => window.setTimeout(fn, ms),
  clearTimer: (handle) => window.clearTimeout(handle as number),
  now: () => Date.now(),
});
