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
  /** What already went into the medical record (`recordEntryKey`), so it is not added twice. */
  added: readonly string[];
}

export const recordEntryKey = (target: videoCallApi.VideoCallRecordTarget, text: string) => `${target}\n${text}`;

export interface CallNotesDeps {
  api: Pick<
    typeof videoCallApi,
    "fetchVideoCallDetails" | "updateVideoCallMetadata" | "addVideoCallClinicalEntry"
  >;
  setTimer: (fn: () => void, ms: number) => unknown;
  clearTimer: (handle: unknown) => void;
  now: () => number;
}

class UnacknowledgedNotes extends Error {}

/** Saves `text`, which started from `base`; merge concurrent edits from another window of this account. */
export async function saveCallNotes(
  api: Pick<CallNotesDeps["api"], "fetchVideoCallDetails" | "updateVideoCallMetadata">,
  callId: string,
  base: string,
  text: string,
  isCurrent = () => true,
): Promise<{ details: videoCallApi.VideoCallDetails; sent: string }> {
  let from = base;
  let sent = text;
  for (let merges = 0; ; merges += 1) {
    try {
      const details = await api.updateVideoCallMetadata(callId, { notes: sent.trim() || null, notes_base: from });
      // A successful response must acknowledge the edit, including an explicit clear.
      if ((details.notes ?? "").trim() !== sent.trim()) {
        throw new UnacknowledgedNotes("Notes not saved");
      }
      return { details, sent };
    } catch (error) {
      if (!isCurrent() || errorCode(error) !== "video_call_notes_changed" || merges >= MAX_MERGES) throw error;
      const theirs = (await api.fetchVideoCallDetails(callId)).notes ?? "";
      if (!isCurrent()) throw error;
      sent = mergeCallNotes(from, sent, theirs);
      from = theirs;
    }
  }
}

/** Worth another try without the person doing anything: no answer at all, or a server fault. */
function isTemporary(error: unknown) {
  if (error instanceof UnacknowledgedNotes) return false;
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
  // More than one close/switch can wait on the same network request.
  let intent = 0;
  /** The entry id of each piece sent to the record: a repeated press after a lost answer sends the same one. */
  const entryIds = new Map<string, string>();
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
        const { details, sent } = await saveCallNotes(deps.api, callId, base, text, () => session === mySession);
        if (session !== mySession || !state) return true;
        // Typed on while saving: merge any changes made from another window of this account.
        const typed = state.text;
        const merged = sent === text ? typed : typed === text ? sent : mergeCallNotes(text, typed, sent);
        base = details.notes ?? "";
        dirtySince = null;
        set({ text: merged, save: "saved", patientId: state.patientId ?? details.patient_id ?? null });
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
      set({ load: "ready", text: base, save: "saved", patientId: state.patientId ?? details.patient_id ?? null });
    } catch {
      if (session === mySession) set({ load: "failed" });
    }
  }

  function discard() {
    intent += 1;
    session += 1;
    stopTimer();
    inflight = null;
    base = "";
    dirtySince = null;
    entryIds.clear();
    if (!state) return;
    state = null;
    emit();
  }

  async function close(): Promise<boolean> {
    const request = ++intent;
    if (!(await flush()) || request !== intent) return false;
    discard();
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
      const request = ++intent;
      if (state && state.userId === target.userId) {
        if (state.callId === target.callId) return;
        if (!(await flush()) || request !== intent) return;
      }
      discard();
      state = { ...target, text: "", load: "loading", save: "saved", added: [] };
      await load();
    },
    // Adding a portal participant can link an ongoing staff call to a patient.
    // The server only links once. A stale update must not undo that link or touch the draft.
    syncCall(target: CallNotesTarget) {
      if (!state || state.userId !== target.userId || state.callId !== target.callId) return;
      const patientId = state.patientId ?? target.patientId;
      if (patientId !== state.patientId || state.name !== target.name) set({ patientId, name: target.name });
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
    /** Adds a piece of the notes to the medical record; rejects when it could not be added. */
    async addToRecord(target: videoCallApi.VideoCallRecordTarget, text: string) {
      if (!state) return;
      const key = recordEntryKey(target, text);
      if (state.added.includes(key)) return;
      const mySession = session;
      const id = entryIds.get(key) ?? crypto.randomUUID();
      entryIds.set(key, id);
      await deps.api.addVideoCallClinicalEntry(state.callId, id, target, text);
      if (session === mySession && state) set({ added: [...state.added, key] });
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
