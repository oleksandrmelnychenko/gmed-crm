import { livekitUrl, type VideoCall, type VideoCallRecordingConsent } from "./api";
import { startCallRecorder, type CallRecorderHandle, type RecordedCallResult } from "./call-recorder";
import { clearAllRingLeases } from "./call-sounds";
import {
  DISCONNECT_REMOVED,
  DISCONNECT_TAKEN_OVER,
  E2EE_UNSUPPORTED_ERROR,
  type CallDevice,
  type CallRoom,
  type CallRoomEvent,
  type RoomTile,
} from "./livekit-room";
import type { TabClaim } from "./tab-claim";

/**
 * The one call of this tab, outside any page: header panel, mini window and
 * expanded view are views of this store, so moving between sections (or a
 * page falling into the error boundary) never ends the call. Only `leave`,
 * `endForAll`, `reset` and an end on the server disconnect the room.
 *
 * Plain TypeScript with injected dependencies; the server is the truth and
 * every realtime event only triggers a re-read (`refresh`).
 */

/** How long a ring stays on screen, counted from when this tab first saw it. */
export const RING_WINDOW_MS = 45_000;
/** While connected the idle logout is told about activity this often. */
export const ACTIVITY_INTERVAL_MS = 60_000;
/** While waiting for staff or ringing, the server is re-read this often (a lost event must not strand anyone). */
export const POLL_INTERVAL_MS = 10_000;
/** A failed upload of a recording is sent again after this pause, then after twice as long each time. */
export const UPLOAD_RETRY_AFTER_MS = 5_000;
const UPLOAD_RETRY_AT_MOST_MS = 120_000;
/** The server takes a recording up to 60 minutes after the call. */
export const UPLOAD_RETRY_FOR_MS = 50 * 60_000;
/** sessionStorage: the call this tab was connected to (survives a reload; never a token). */
const CONNECTED_CALL_KEY = "gmed_video_call_connected";
/**
 * sessionStorage: the invitations this tab already rang for, as
 * `{user id}:{call id}:{invited_at}` (ids and a time only), so a reload does
 * not ring again, a new invitation does, and another person signing in to the
 * tab inherits nothing.
 */
const RUNG_CALLS_KEY = "gmed_video_call_rung";
const RUNG_CALLS_KEPT = 50;
/**
 * An invitation seen for the first time when it started ringing longer ago
 * than this (`ringStartedAt`: my `invited_at` or the first staff join,
 * whichever is later) does not ring (a reload or a new tab during a long
 * conference): the bell and «Присоединиться» stay the way in. One that becomes
 * ringable while this tab runs rings anyway.
 */
export const RING_START_LIMIT_MS = 120_000;
/** The server closes every call this long after it was created (`max_call_age` in `reconcile.rs`). */
export const CALL_MAX_AGE_MS = 4 * 60 * 60_000;
/** The people in the call are told this long before that. */
export const CALL_LIMIT_WARNING_MS = 5 * 60_000;
/** Another person must speak this long before the mini window turns to them. */
export const SPEAKER_SWITCH_MS = 800;

export type VideoCallPhase = "idle" | "prejoin" | "connecting" | "connected" | "reconnecting";
export type VideoCallView = "panel" | "expanded";
export type VideoCallError =
  | "busy"
  | "leave_first"
  | "device_denied"
  | "connect_failed"
  | "call_full"
  | "e2ee_unsupported"
  | "appointment_outside_window"
  | "appointment_not_online"
  | "lead_no_portal_access";
export type VideoCallNotice = {
  kind: "declined" | "ended" | "staff_left" | "appointment_changed" | "device_denied" | "camera_missing" | "ending_soon" | "recording_saved" | "recording_limit" | "recording_consent_failed" | "recording_failed";
  name?: string;
};
export type VideoCallRecordingStatus = "idle" | "requesting" | "recording" | "uploading";

export interface CallTile {
  key: string;
  userId: string;
  name: string;
  role: string;
  isLocal: boolean;
  kind: "camera" | "screen";
  micOn: boolean;
  camOn: boolean;
}

export interface VideoCallSnapshot {
  phase: VideoCallPhase;
  view: VideoCallView;
  call: VideoCall | null;
  waitingForStaff: boolean;
  incoming: VideoCall[];
  /** Open calls of mine that a staff member already entered (the «Сейчас идёт» list). */
  open: VideoCall[];
  resumable: VideoCall | null;
  micOn: boolean;
  camOn: boolean;
  sharing: boolean;
  canShareScreen: boolean;
  audioBlocked: boolean;
  e2eeActive: boolean;
  recordingStatus: VideoCallRecordingStatus;
  devices: { cameras: CallDevice[]; microphones: CallDevice[] };
  /** The camera and microphone really in use (or chosen for when they are switched on). */
  devicesInUse?: { camera?: string; microphone?: string };
  /** Everybody speaking right now. */
  speakingIds?: string[];
  /** The other person who speaks or spoke last; does not change on a short interjection. */
  speakerId?: string | null;
  tiles: CallTile[];
  connectedAt: number | null;
  error: VideoCallError | null;
  notice: VideoCallNotice | null;
  /** Bumped each time the server has been told that I left, ended or cancelled a call here (a cue to re-read lists). */
  finished: number;
}

export interface VideoCallApi {
  fetchActiveVideoCalls(): Promise<VideoCall[]>;
  fetchVideoCall(id: string): Promise<VideoCall>;
  createVideoCall(input: { userIds: string[]; patientId?: string | null }): Promise<VideoCall>;
  openAppointmentCall(appointmentId: string): Promise<VideoCall>;
  createLeadVideoCall(leadId: string): Promise<VideoCall>;
  addVideoCallParticipant(callId: string, input: { userId: string; patientId?: string | null }): Promise<VideoCall>;
  ringVideoCallParticipant(callId: string, userId: string): Promise<VideoCall>;
  joinVideoCall(id: string): Promise<{ token: string; e2ee_key?: string; call: VideoCall }>;
  leaveVideoCall(id: string): Promise<void>;
  declineVideoCall(id: string): Promise<void>;
  endVideoCall(id: string): Promise<void>;
  requestVideoCallRecording?(id: string): Promise<VideoCall>;
  respondVideoCallRecordingConsent?(id: string, consent: VideoCallRecordingConsent, requestedAt?: string | null): Promise<VideoCall>;
  cancelVideoCallRecording?(id: string, requestedAt?: string | null): Promise<VideoCall>;
  uploadVideoCallRecording?(id: string, blob: Blob, durationSeconds?: number, requestedAt?: string | null, pausedFor?: readonly string[]): Promise<unknown>;
}

export interface VideoCallStoreDeps {
  api: VideoCallApi;
  createRoom: () => Promise<CallRoom>;
  now: () => number;
  setTimer: (fn: () => void, ms: number) => unknown;
  clearTimer: (handle: unknown) => void;
  claim: TabClaim;
  markActivity: () => void;
  me: () => { id: string; isStaff: boolean } | null;
  listCallDevices: () => Promise<{ cameras: CallDevice[]; microphones: CallDevice[] }>;
  canShareScreen: () => boolean;
  /** Defaults to `sessionStorage`. */
  storage?: Pick<Storage, "getItem" | "setItem" | "removeItem">;
  /** The media server URL; defaults to `livekitUrl(window.location)`. */
  serverUrl?: () => string;
}

export interface EnterChoice {
  mic: boolean;
  cam: boolean;
  micDeviceId?: string;
  camDeviceId?: string;
}

export interface VideoCallStore {
  getSnapshot(): VideoCallSnapshot;
  subscribe(listener: () => void): () => void;
  refresh(): Promise<void>;
  onRealtimeEvent(callId: string): void;
  /** Creates (or reuses) the call and opens the pre-join; API errors are rethrown. */
  startCall(input: { userIds: string[]; patientId?: string | null }): Promise<void>;
  /** Opens (or creates) the call for an online appointment and opens pre-join. */
  openAppointmentCall(appointmentId: string): Promise<void>;
  /** Creates (or reuses) a call to a lead's active cabinet login(s) and opens pre-join. */
  startLeadCall(leadId: string): Promise<void>;
  /** Adds one person to the call I am in; API errors (e.g. the 403 with `refused_user_ids`) are rethrown. */
  addParticipant(input: { userId: string; patientId?: string | null }): Promise<void>;
  /** «Позвонить ещё раз» in the call I am in; API errors are rethrown. */
  ringAgain(userId: string): Promise<void>;
  openPrejoin(callId: string): Promise<void>;
  enter(choice: EnterChoice): Promise<void>;
  decline(callId: string): Promise<void>;
  toggleMic(): Promise<void>;
  toggleCam(): Promise<void>;
  toggleScreenShare(): Promise<void>;
  loadDevices(): Promise<void>;
  switchDevice(kind: "camera" | "microphone", deviceId: string): Promise<void>;
  enableAudio(): Promise<void>;
  setView(view: VideoCallView): void;
  requestRecording(): Promise<void>;
  respondRecordingConsent(consent: VideoCallRecordingConsent): Promise<void>;
  stopRecording(): Promise<void>;
  /** Whether closing the page now would lose a recording: one is running or not yet on the server. */
  hasUnsavedRecording?(): boolean;
  leave(): Promise<void>;
  endForAll(): Promise<void>;
  /** The page is being left (`pagehide`): hang up here; the call stays on offer should the page come back. */
  pageLeft(): void;
  reset(): void;
}

type BaseState = Omit<VideoCallSnapshot, "incoming" | "open" | "resumable" | "tiles">;

/** The server's code of a failed request: the video routes put it in `body.code`, the chat's own checks (e.g. 422 `patient_context_required`) only in `body.error`, which `ApiRequestError.code` carries. */
export function errorCode(error: unknown): string | null {
  if (typeof error !== "object" || error === null) return null;
  const { body, code } = error as { body?: { code?: unknown } | null; code?: unknown };
  if (typeof body?.code === "string") return body.code;
  return typeof code === "string" ? code : null;
}

/** Worth sending again: no answer at all, or a fault of the server; never a refusal. */
function isTemporaryFailure(error: unknown): boolean {
  const status = errorStatus(error);
  return status === null ? errorCode(error) !== "aborted" : status === 0 || status >= 500;
}

function errorStatus(error: unknown): number | null {
  if (typeof error !== "object" || error === null) return null;
  const { status } = error as { status?: unknown };
  return typeof status === "number" ? status : null;
}

/** Maps a server video-call error to a store error code. */
export function mapCallApiError(error: unknown): VideoCallError {
  const code = errorCode(error);
  if (code === "appointment_outside_window") return "appointment_outside_window";
  if (code === "appointment_not_online") return "appointment_not_online";
  if (code === "video_call_lead_no_portal_access") return "lead_no_portal_access";
  if (code === "video_call_busy") return "busy";
  if (code === "video_call_already_connected") return "leave_first";
  if (code === "video_call_full") return "call_full";
  return "connect_failed";
}

/** The call is gone for me: ended, unknown, or no longer allowed. */
function isGone(error: unknown): boolean {
  const status = errorStatus(error);
  return status === 404 || status === 403 || errorCode(error) === "video_call_ended";
}

const TILE_RANK = (tile: RoomTile) => {
  if (!tile.isLocal) return tile.kind === "screen" ? 0 : 1;
  return tile.kind === "camera" ? 2 : 3;
};

/** A remote screen first, then the others, the own camera, the own screen last. */
export function sortTiles<T extends RoomTile>(tiles: T[]): T[] {
  return tiles
    .map((tile, index) => ({ tile, index }))
    .sort((a, b) => TILE_RANK(a.tile) - TILE_RANK(b.tile) || a.index - b.index)
    .map(({ tile }) => tile);
}

/** The notice for a call that ended on the server while I was in it. */
export function noticeFor(call: VideoCall | null, meId: string | null): VideoCallNotice {
  if (call?.end_reason === "declined") {
    const name =
      call.kind === "direct"
        ? call.participants.find((p) => p.state === "declined" && p.user_id !== meId)?.name
        : undefined;
    return name ? { kind: "declined", name } : { kind: "declined" };
  }
  if (call?.end_reason === "staff_left") return { kind: "staff_left" };
  if (call?.end_reason === "appointment_changed") return { kind: "appointment_changed" };
  return { kind: "ended" };
}

/** When `userId` was last invited to the call (the server's `invited_at`). */
export function participantInvitedAt(call: VideoCall, userId: string): string | null {
  return call.participants.find((p) => p.user_id === userId)?.invited_at ?? null;
}

/**
 * When an invitation started to ring: the first staff join rings the people of
 * the create, an add or «Позвонить ещё раз» rings at its own time, so the later
 * of the two. `null` while no staff member is in (nothing rings yet).
 */
export function ringStartedAt(call: Pick<VideoCall, "staff_joined_at">, invitedAt: string | null): number | null {
  if (call.staff_joined_at === null) return null;
  const joined = Date.parse(call.staff_joined_at);
  const invited = invitedAt === null ? Number.NaN : Date.parse(invitedAt);
  return Number.isNaN(invited) ? joined : Math.max(joined, invited);
}

function sameValue(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  return JSON.stringify(a) === JSON.stringify(b);
}

function defaultStorage(): Pick<Storage, "getItem" | "setItem" | "removeItem"> | undefined {
  try {
    return typeof sessionStorage === "undefined" ? undefined : sessionStorage;
  } catch {
    return undefined;
  }
}

export function createVideoCallStore(deps: VideoCallStoreDeps): VideoCallStore {
  const storage = deps.storage ?? defaultStorage();
  const serverUrl = deps.serverUrl ?? (() => livekitUrl(window.location));
  const canShare = deps.canShareScreen();

  const initialBase = (): BaseState => ({
    phase: "idle",
    view: "panel",
    call: null,
    waitingForStaff: false,
    micOn: false,
    camOn: false,
    sharing: false,
    canShareScreen: canShare,
    audioBlocked: false,
    e2eeActive: false,
    recordingStatus: "idle",
    devices: { cameras: [], microphones: [] },
    devicesInUse: {},
    speakingIds: [],
    speakerId: null,
    connectedAt: null,
    error: null,
    notice: null,
    finished: 0,
  });

  /** Everything that ends the time in a call, back to idle. */
  const outOfCall: Partial<BaseState> = {
    phase: "idle",
    call: null,
    waitingForStaff: false,
    micOn: false,
    camOn: false,
    sharing: false,
    audioBlocked: false,
    e2eeActive: false,
    recordingStatus: "idle",
    devicesInUse: {},
    speakingIds: [],
    speakerId: null,
    connectedAt: null,
  };

  let base = initialBase();
  let snapshot: VideoCallSnapshot = { ...base, incoming: [], open: [], resumable: null, tiles: [] };
  const listeners = new Set<() => void>();

  let active: VideoCall[] = [];
  // The ring state below is kept per invitation (`ringKey`: the call and my
  // `invited_at`), so «Позвонить ещё раз» rings again whatever happened to the
  // invitation before.
  /** When this tab first saw each invitation ring. */
  const firstSeen = new Map<string, number>();
  /** Answered, declined or opened in another tab. */
  const claimedElsewhere = new Set<string>();
  /** Answered or declined in this tab: never rings here again. */
  const handled = new Set<string>();
  /** Seen too late to ring (see `RING_START_LIMIT_MS`) or rung before a reload: never rings in this run. */
  const quiet = new Set<string>();
  /** The invitations that could ring in the previous `apply`: one that could not is news, not a reload. */
  let ringableBefore = new Set<string>();
  /** Whether `/active` was read once in this run: later new calls are news, not a reload. */
  let loadedOnce = false;
  /** Left here, the server's leave still in flight: not offered again. */
  const leaving = new Set<string>();
  /** Taken over by another device or removed: not offered again until entered anew. */
  const noResume = new Set<string>();

  let room: CallRoom | null = null;
  let roomOff: (() => void) | null = null;
  let roomTiles: RoomTile[] = [];
  let recorder: CallRecorderHandle | null = null;
  let recorderCallId: string | null = null;
  let recorderRequestedAt: string | null = null;
  let recordingGeneration = 0;
  const finishingRecordings = new Set<string>();
  /** The calls whose finished file is still on its way to the server. */
  const uploadingRecordings = new Set<string>();
  /**
   * Per recording request (`recordingKey`): who was in the call without an
   * answer, so the recorder stood still for them (the server saves the file
   * only with their names), and who ever consented. The recorder runs only
   * with people of the second kind, so they never become unanswered again.
   */
  const answersFor = new Map<string, { unanswered: Set<string>; granted: Set<string> }>();
  let stoppedRequest: string | null = null;
  /** Bumped by everything that makes earlier answers stale. */
  let epoch = 0;
  let refreshSeq = 0;
  /** Per call id, the `refreshSeq` at which a local mutation (`addParticipant`/`ringAgain`) wrote `answer`. */
  const mutatedAtSeq = new Map<string, number>();
  let entering = false;
  /** The call the server was told I join; a dropped room keeps it, so leaving that call later is a leave. */
  let joinedCallId: string | null = null;
  /** Whether the current room has reported its own microphone and camera. */
  let localKnown = false;
  /** The room went away while it was still being entered. */
  let droppedOnEntry = false;
  let pendingChoice: EnterChoice | null = null;
  const chosen: { camera?: string; microphone?: string } = {};
  const toggling = new Set<"mic" | "cam" | "screen">();
  let ringTimer: unknown = null;
  let ringTimerAt: number | null = null;
  let activityTimer: unknown = null;
  let pollTimer: unknown = null;
  let limitTimer: unknown = null;
  let speakerTimer: unknown = null;
  let nextSpeaker: string | null = null;

  // --- storage ---------------------------------------------------------------
  const remembered = (): string | null => {
    try {
      return storage?.getItem(CONNECTED_CALL_KEY) ?? null;
    } catch {
      return null;
    }
  };
  const remember = (callId: string) => {
    try {
      storage?.setItem(CONNECTED_CALL_KEY, callId);
    } catch {
      /* Storage unavailable: a reload just does not offer the call again. */
    }
  };
  const forget = () => {
    try {
      storage?.removeItem(CONNECTED_CALL_KEY);
    } catch {
      /* Storage unavailable. */
    }
  };
  const rungBefore = (): string[] => {
    try {
      const parsed: unknown = JSON.parse(storage?.getItem(RUNG_CALLS_KEY) ?? "[]");
      return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string") : [];
    } catch {
      return [];
    }
  };
  /** The invitations (`{user}:{ringKey}`) an earlier page load of this tab rang for. */
  const rungAtLoad = new Set(rungBefore());
  const rememberRung = (entry: string) => {
    try {
      const entries = [...rungBefore().filter((id) => id !== entry), entry].slice(-RUNG_CALLS_KEPT);
      storage?.setItem(RUNG_CALLS_KEY, JSON.stringify(entries));
    } catch {
      /* Storage unavailable: a reload may ring once more. */
    }
  };

  // --- derived state ---------------------------------------------------------
  const myState = (call: VideoCall, meId: string) => call.participants.find((p) => p.user_id === meId)?.state;

  /** One invitation of mine: the call and when I was last invited to it. */
  const ringKey = (call: VideoCall, meId: string | null) =>
    `${call.id}:${(meId === null ? undefined : call.participants.find((p) => p.user_id === meId)?.invited_at) ?? ""}`;

  /** The current invitation of `callId` as this tab knows it. */
  const keyOf = (callId: string) => {
    const call = active.find((c) => c.id === callId) ?? (base.call?.id === callId ? base.call : null);
    return call ? ringKey(call, deps.me()?.id ?? null) : `${callId}:`;
  };

  /**
   * Whether the call can ring for me: my own state is `invited` (in a
   * conference the call is already `active` once two others answered, and a
   * person added later is rung in a running call) and a staff member is in.
   * For an online appointment opened early by a patient, the patient is still
   * rung once staff enters if they are not already on the pre-join screen.
   */
  const mayRingFor = (call: VideoCall, meId: string) =>
    call.state !== "ended" &&
    // The server rings only once a staff member is in.
    call.staff_joined_at !== null &&
    (call.kind === "appointment" || call.initiator_user_id !== meId ||
      call.participants.some((p) => p.user_id === meId && p.invited_by && p.invited_by !== meId)) &&
    myState(call, meId) === "invited";

  const ringingForMe = (meId: string, now: number) =>
    active.filter((call) => {
      const key = ringKey(call, meId);
      return (
        mayRingFor(call, meId) &&
        call.id !== base.call?.id &&
        !handled.has(key) &&
        !quiet.has(key) &&
        !claimedElsewhere.has(key) &&
        (firstSeen.get(key) ?? now) + RING_WINDOW_MS > now
      );
    });

  /** A call nobody of staff entered yet is left out: joining it would be the first staff join that rings everybody. */
  const computeOpen = (): VideoCall[] =>
    active.filter((call) => call.state !== "ended" && call.staff_joined_at !== null);

  const computeIncoming = (): VideoCall[] => {
    const me = deps.me();
    if (!me || entering || (base.phase !== "idle" && base.phase !== "prejoin")) return [];
    return ringingForMe(me.id, deps.now());
  };

  const computeResumable = (): VideoCall | null => {
    const me = deps.me();
    if (!me || base.phase !== "idle") return null;
    const stored = remembered();
    return (
      active.find(
        (call) =>
          call.state !== "ended" &&
          !leaving.has(call.id) &&
          !noResume.has(call.id) &&
          (myState(call, me.id) === "present" || call.id === stored),
      ) ?? active.find((call) =>
        call.kind !== "direct" && call.state !== "ended" && !leaving.has(call.id) &&
        !noResume.has(call.id) && myState(call, me.id) === "left" &&
        call.participants.some((p) => p.state === "present"),
      ) ?? null
    );
  };

  const computeTiles = (): CallTile[] => {
    const people = base.call?.participants ?? [];
    return sortTiles(roomTiles).map((tile) => {
      const person = people.find((p) => p.user_id === tile.userId);
      return { ...tile, name: person?.name ?? "", role: person?.role ?? "" };
    });
  };

  const scheduleRingTimer = (incoming: VideoCall[]) => {
    let next: number | null = null;
    const meId = deps.me()?.id ?? null;
    for (const call of incoming) {
      const expiry = (firstSeen.get(ringKey(call, meId)) ?? deps.now()) + RING_WINDOW_MS;
      if (next === null || expiry < next) next = expiry;
    }
    if (next === ringTimerAt) return;
    if (ringTimer !== null) deps.clearTimer(ringTimer);
    ringTimer = null;
    ringTimerAt = next;
    if (next === null) return;
    ringTimer = deps.setTimer(
      () => {
        ringTimer = null;
        ringTimerAt = null;
        publish();
      },
      Math.max(0, next - deps.now()),
    );
  };

  const schedulePoll = (next: VideoCallSnapshot) => {
    const needed = (next.phase === "prejoin" && next.waitingForStaff) || next.incoming.length > 0;
    if (!needed) {
      if (pollTimer !== null) deps.clearTimer(pollTimer);
      pollTimer = null;
      return;
    }
    if (pollTimer !== null) return;
    pollTimer = deps.setTimer(() => {
      pollTimer = null;
      // Re-arms through `publish`, also when the refresh failed or was stale.
      void refresh().then(() => publish());
    }, POLL_INTERVAL_MS);
  };

  function publish(patch: Partial<BaseState> = {}) {
    base = { ...base, ...patch };
    const next: VideoCallSnapshot = {
      ...base,
      incoming: computeIncoming(),
      open: computeOpen(),
      resumable: computeResumable(),
      tiles: computeTiles(),
    };
    scheduleRingTimer(next.incoming);
    schedulePoll(next);
    const keys = Object.keys(next) as (keyof VideoCallSnapshot)[];
    if (keys.every((key) => sameValue(next[key], snapshot[key]))) return;
    snapshot = next;
    for (const listener of [...listeners]) listener();
  }

  // --- room ------------------------------------------------------------------
  const inCall = () => base.phase === "connected" || base.phase === "reconnecting";

  const stopActivity = () => {
    if (activityTimer !== null) deps.clearTimer(activityTimer);
    activityTimer = null;
  };
  const startActivity = () => {
    stopActivity();
    const tick = () => {
      activityTimer = null;
      if (!inCall()) return;
      // Only extend idle logout while another participant is actually present
      // in the call (an abandoned solo room must not bypass idle logout).
      if (roomTiles.some((tile) => !tile.isLocal)) {
        deps.markActivity();
      }
      activityTimer = deps.setTimer(tick, ACTIVITY_INTERVAL_MS);
    };
    activityTimer = deps.setTimer(tick, ACTIVITY_INTERVAL_MS);
  };

  const stopLimitWarning = () => {
    if (limitTimer !== null) deps.clearTimer(limitTimer);
    limitTimer = null;
  };
  const startLimitWarning = (call: VideoCall) => {
    stopLimitWarning();
    const left = Date.parse(call.created_at) + CALL_MAX_AGE_MS - deps.now();
    if (!(left > 0)) return;
    const warn = () => {
      limitTimer = null;
      if (inCall() && base.call?.id === call.id) publish({ notice: { kind: "ending_soon" } });
    };
    limitTimer = deps.setTimer(warn, Math.max(0, left - CALL_LIMIT_WARNING_MS));
  };

  const stopSpeakerTimer = () => {
    if (speakerTimer !== null) deps.clearTimer(speakerTimer);
    speakerTimer = null;
    nextSpeaker = null;
  };
  const onSpeakers = (userIds: string[]) => {
    publish({ speakingIds: [...userIds].sort() });
    const others = userIds.filter((id) => id !== deps.me()?.id);
    const shown = base.speakerId ?? null;
    const candidate = shown !== null && others.includes(shown) ? null : (others[0] ?? null);
    if (candidate === nextSpeaker) return;
    stopSpeakerTimer();
    if (candidate === null) return;
    if (shown === null) {
      publish({ speakerId: candidate });
      return;
    }
    nextSpeaker = candidate;
    speakerTimer = deps.setTimer(() => {
      stopSpeakerTimer();
      if (inCall()) publish({ speakerId: candidate });
    }, SPEAKER_SWITCH_MS);
  };

  /** Said again after every refused press, so an earlier one is taken back first. */
  const clearDeviceNotice = () => {
    if (base.notice?.kind === "device_denied" || base.notice?.kind === "camera_missing") publish({ notice: null });
  };
  const deviceRefused = (kind: "camera" | "microphone", error: unknown) => {
    const missing = kind === "camera" && (error as { name?: unknown } | null)?.name === "NotFoundError";
    publish({ notice: { kind: missing ? "camera_missing" : "device_denied" } });
  };

  const recordingKey = (callId: string, requestedAt: string | null | undefined) => `${callId}:${requestedAt ?? ""}`;

  /** Remembers who is in the call with and without a consent to my request of `requestedAt`. */
  const noteAnswers = (call: VideoCall, requestedAt: string | null | undefined) => {
    const meId = deps.me()?.id;
    const key = recordingKey(call.id, requestedAt);
    const answers = answersFor.get(key) ?? { unanswered: new Set<string>(), granted: new Set<string>() };
    answersFor.set(key, answers);
    const waiting = new Set(call.participants
      .filter((p) => p.state === "present" && !p.recording_consent).map((p) => p.user_id));
    if (room && base.call?.id === call.id) {
      const answered = new Set(call.participants.filter((p) => p.recording_consent).map((p) => p.user_id));
      for (const tile of roomTiles) if (!answered.has(tile.userId)) waiting.add(tile.userId);
    }
    // The answers to a colleague's later request say nothing about mine.
    if (call.recording?.requested_at === requestedAt) {
      for (const p of call.participants) {
        if (p.recording_consent !== "granted") continue;
        answers.granted.add(p.user_id);
        answers.unanswered.delete(p.user_id);
      }
    }
    for (const id of waiting) if (id !== meId && !answers.granted.has(id)) answers.unanswered.add(id);
  };

  /** Sends the file until the server has it or refuses it. */
  const uploadRecording = async (
    callId: string,
    result: RecordedCallResult,
    requestedAt: string | null | undefined,
    stillSignedIn: () => boolean,
  ): Promise<boolean> => {
    const giveUpAt = deps.now() + UPLOAD_RETRY_FOR_MS;
    const unanswered = () => [...(answersFor.get(recordingKey(callId, requestedAt))?.unanswered ?? [])];
    // Who came in after the recorder had stopped was not recorded either, also when I am out of the call.
    const lookAgain = async () => {
      try {
        noteAnswers(await deps.api.fetchVideoCall(callId), requestedAt);
      } catch {
        /* Still offline: the next attempt says so. */
      }
    };
    let lateArrivalsChecked = false;
    for (let attempt = 0; stillSignedIn() && deps.api.uploadVideoCallRecording; attempt += 1) {
      const paused = unanswered();
      try {
        await deps.api.uploadVideoCallRecording(callId, result.blob, result.durationSeconds, requestedAt, paused);
        return true;
      } catch (error) {
        // The one refusal worth a second try: somebody came in while the file was on its way.
        if (errorCode(error) === "video_call_recording_consent_required" && !lateArrivalsChecked) {
          lateArrivalsChecked = true;
          await lookAgain();
          if (unanswered().some((id) => !paused.includes(id))) continue;
          return false;
        }
        if (!isTemporaryFailure(error) || deps.now() >= giveUpAt) return false;
      }
      const pause = Math.min(UPLOAD_RETRY_AFTER_MS * 2 ** attempt, UPLOAD_RETRY_AT_MOST_MS);
      await new Promise<void>((resolve) => void deps.setTimer(resolve, pause));
      if (!stillSignedIn()) return false;
      await lookAgain();
    }
    return false;
  };

  const stopAndUploadRecording = async (
    callId: string,
    cancelOnServer: boolean,
    reachedLimit = false,
  ): Promise<void> => {
    if (finishingRecordings.has(callId)) return;
    const activeRecorder = recorder;
    const requestedAt = recorderRequestedAt ?? base.call?.recording?.requested_at;
    if (requestedAt) stoppedRequest = callId + ":" + requestedAt;
    const generation = recordingGeneration;
    const owner = deps.me()?.id;
    const stillSignedIn = () => generation === recordingGeneration && !!owner && deps.me()?.id === owner;
    finishingRecordings.add(callId);
    recorder = null;
    recorderCallId = null;
    recorderRequestedAt = null;
    let saved = false;
    try {
      if (activeRecorder) {
        uploadingRecordings.add(callId);
        publish({ recordingStatus: "uploading" });
        const result = await activeRecorder.stop();
        if (result) saved = await uploadRecording(callId, result, requestedAt, stillSignedIn);
      }
    } catch {
      saved = false;
    } finally {
      if (cancelOnServer && stillSignedIn() && deps.api.cancelVideoCallRecording) {
        try {
          const updated = await deps.api.cancelVideoCallRecording(callId, requestedAt);
          if (stillSignedIn() && base.call?.id === callId && base.call.recording?.requested_at === requestedAt) {
            applyMutation(updated);
          }
        } catch {
          /* Closed calls and superseded requests cannot be cancelled. */
        }
      }
      if (generation === recordingGeneration) {
        finishingRecordings.delete(callId);
        uploadingRecordings.delete(callId);
        answersFor.delete(recordingKey(callId, requestedAt));
      }
      if (stillSignedIn() && (!base.call || base.call.id === callId)) {
        const kind = !saved ? "recording_failed" : reachedLimit ? "recording_limit" : "recording_saved";
        publish(activeRecorder ? { recordingStatus: "idle", notice: { kind } } : { recordingStatus: "idle" });
      }
    }
  };

  const mayRecord = (id: string) => base.call?.participants.some(
    (participant) => participant.user_id === id && participant.state === "present" && participant.recording_consent === "granted",
  ) ?? false;

  const syncRecorderWithCall = (call: VideoCall | null) => {
    if (!call || !room || !inCall()) return;
    if (call.recording?.requested_at && call.recording.requested_by === deps.me()?.id) {
      noteAnswers(call, call.recording.requested_at);
    }
    if (finishingRecordings.has(call.id)) {
      // Back in the call while the file is still being sent.
      if (uploadingRecordings.has(call.id)) publish({ recordingStatus: "uploading" });
      return;
    }
    const meId = deps.me()?.id;
    const rec = call.recording;
    const mine = !!meId && rec?.requested_by === meId && !!rec.requested_at;

    if (recorder && (!mine || recorderCallId !== call.id || recorderRequestedAt !== rec?.requested_at)) {
      // A withdrawal invalidates the pending file, including when the next
      // consent prompt has already replaced the previous one.
      recorder.abort();
      recorder = null;
      recorderCallId = null;
      recorderRequestedAt = null;
      publish({ recordingStatus: "idle" });
    }
    // If cancellation failed, an old poll must never start the recorder again.
    if (!mine || stoppedRequest === call.id + ":" + rec.requested_at) {
      if (base.recordingStatus === "requesting") publish({ recordingStatus: "idle" });
      return;
    }
    // Room events can precede the server's presence update. Pause immediately
    // until both sources agree, even when the newcomer has only a microphone.
    const ready = rec.all_present_consented && mayRecord(meId) &&
      roomTiles.every((tile) => mayRecord(tile.userId));
    if (!ready) {
      recorder?.setPaused(true);
      publish({ recordingStatus: "requesting" });
      return;
    }
    if (recorder) {
      recorder.setPaused(false);
    } else {
      const handle = startCallRecorder(
        room,
        (userId) => base.call?.participants.find((p) => p.user_id === userId)?.name ?? "",
        mayRecord,
        (reason) => {
          if (recorder === handle) void stopAndUploadRecording(call.id, true, reason === "limit");
        },
      );
      if (!handle) {
        void stopAndUploadRecording(call.id, true);
        publish({ notice: { kind: "recording_failed" } });
        return;
      }
      recorder = handle;
      recorderCallId = call.id;
      recorderRequestedAt = rec.requested_at;
    }
    publish({ recordingStatus: "recording" });
  };

  /** Detaches and disconnects the room (stopping every local track). */
  const releaseRoom = (): Promise<void> => {
    const current = room;
    room = null;
    roomOff?.();
    roomOff = null;
    roomTiles = [];
    localKnown = false;
    stopLimitWarning();
    stopSpeakerTimer();
    return current ? current.disconnect().catch(() => undefined) : Promise.resolve();
  };

  const onRoomEvent = (owner: CallRoom) => (event: CallRoomEvent) => {
    if (owner !== room) return;
    switch (event.type) {
      case "tracks":
        roomTiles = event.tiles;
        syncRecorderWithCall(base.call);
        publish();
        return;
      case "local":
        localKnown = true;
        publish({
          micOn: event.micOn,
          camOn: event.camOn,
          sharing: event.sharing,
          devicesInUse: {
            camera: event.cameraId ?? chosen.camera,
            microphone: event.microphoneId ?? chosen.microphone,
          },
        });
        return;
      case "speakers":
        onSpeakers(event.userIds);
        return;
      case "audio":
        publish({ audioBlocked: event.blocked });
        return;
      case "e2ee":
        publish({ e2eeActive: event.active });
        return;
      case "connection":
        if (event.state === "reconnecting" && base.phase === "connected") publish({ phase: "reconnecting" });
        else if (event.state === "connected" && base.phase === "reconnecting") publish({ phase: "connected" });
        else if (event.state === "disconnected" && inCall()) {
          if (event.reason === DISCONNECT_TAKEN_OVER || event.reason === DISCONNECT_REMOVED) endedHere();
          else void roomDropped();
        } else if (event.state === "disconnected" && base.phase === "connecting") {
          if (event.reason === DISCONNECT_TAKEN_OVER || event.reason === DISCONNECT_REMOVED) endedHere();
          else droppedOnEntry = true;
        }
        return;
    }
  };

  /** The call ended on the server (or is no longer mine) while I had it open. */
  const endedOnServer = (call: VideoCall | null, callId: string) => {
    if (recorder && recorderCallId) {
      void stopAndUploadRecording(recorderCallId, false);
    }
    epoch += 1;
    entering = false;
    joinedCallId = null;
    pendingChoice = null;
    stopActivity();
    void releaseRoom();
    forget();
    handled.add(call ? ringKey(call, deps.me()?.id ?? null) : keyOf(callId));
    const targets = call?.participants.filter((person) => person.user_id !== deps.me()?.id);
    const busy = call?.initiator_user_id === deps.me()?.id && targets?.length && targets.every((p) => p.state === "busy");
    publish({ ...outOfCall, error: busy ? "busy" : null, notice: busy ? null : noticeFor(call, deps.me()?.id ?? null) });
  };

  /** In the call on another device now, or removed from it: over in this tab, nothing to resume. */
  const endedHere = () => {
    const call = base.call;
    if (!call) return;
    noResume.add(call.id);
    endedOnServer(null, call.id);
  };

  /** The room dropped on its own (network, media server): end or offer again. */
  const roomDropped = async () => {
    const call = base.call;
    if (!call) return;
    const at = ++epoch;
    entering = false;
    stopActivity();
    if (recorder && recorderCallId === call.id) void stopAndUploadRecording(call.id, true);
    void releaseRoom();
    // Neither a resume offer nor an error until the server said whether the
    // call still runs (the media server often closes the room before the
    // realtime event of a hang-up arrives). `remember`ed stays.
    leaving.add(call.id);
    publish({ ...outOfCall, error: null, notice: null });
    let fresh: VideoCall | null = null;
    let gone = false;
    try {
      fresh = await deps.api.fetchVideoCall(call.id);
    } catch (error) {
      gone = isGone(error);
    }
    leaving.delete(call.id);
    if (at !== epoch) return;
    if (gone || fresh?.state === "ended") {
      joinedCallId = null;
      forget();
      const meId = deps.me()?.id ?? null;
      handled.add(ringKey(fresh ?? call, meId));
      publish({ notice: noticeFor(fresh, meId) });
    } else {
      publish({ error: "connect_failed" });
    }
    await refresh();
  };

  // --- server state ----------------------------------------------------------
  type Detail = { id: string; call: VideoCall | null; gone: boolean };

  const refresh = async (): Promise<void> => {
    if (!deps.me()) return;
    const seq = ++refreshSeq;
    const at = epoch;
    const ids = [...new Set([base.call?.id ?? null, remembered()])].filter((id): id is string => id !== null);
    let calls: VideoCall[];
    let details: Detail[];
    try {
      [calls, details] = await Promise.all([
        deps.api.fetchActiveVideoCalls().catch((error: unknown) => {
          if (errorCode(error) === "video_not_configured") return [] as VideoCall[];
          throw error;
        }),
        Promise.all(
          ids.map((id) =>
            deps.api.fetchVideoCall(id).then(
              (call): Detail => ({ id, call, gone: false }),
              (error: unknown): Detail => ({ id, call: null, gone: isGone(error) }),
            ),
          ),
        ),
      ]);
    } catch {
      return; // Network trouble: keep what we have; the next event reads again.
    }
    if (seq !== refreshSeq || at !== epoch) return;
    let nextCalls = calls;
    let nextDetails = details;
    if (mutatedAtSeq.size > 0) {
      const activeById = new Map(active.map((c) => [c.id, c]));
      for (const [id, floor] of [...mutatedAtSeq]) {
        if (seq > floor) {
          mutatedAtSeq.delete(id);
          continue;
        }
        const known = base.call?.id === id ? base.call : (activeById.get(id) ?? null);
        if (!known) continue;
        nextCalls = nextCalls.map((c) => (c.id === id && c.state !== "ended" ? known : c));
        nextDetails = nextDetails.map((d) =>
          d.id === id && !d.gone && d.call?.state !== "ended" ? { ...d, call: known } : d,
        );
      }
    }
    apply(nextCalls, nextDetails);
  };

  const applyMutation = (answer: VideoCall) => {
    mutatedAtSeq.set(answer.id, refreshSeq);
    active = active.map((c) => (c.id === answer.id ? answer : c));
    publish({ call: answer });
  };

  const apply = (calls: VideoCall[], details: Detail[]) => {
    const now = deps.now();
    const wasLoaded = loadedOnce;
    active = calls;
    loadedOnce = true;
    const meId = deps.me()?.id ?? null;
    const keysNow = new Set(calls.map((call) => ringKey(call, meId)));
    for (const key of [...firstSeen.keys()]) if (!keysNow.has(key)) firstSeen.delete(key);
    for (const key of [...quiet]) if (!keysNow.has(key)) quiet.delete(key);
    // The window starts when an invitation can ring here: the first time it
    // shows me `invited` after a staff member is in, unless it is old news
    // (rung more than two minutes ago, counted from my own invitation or the
    // first staff join, whichever came later).
    const ringable = new Set<string>();
    for (const call of calls) {
      if (meId === null || !mayRingFor(call, meId)) continue;
      const key = ringKey(call, meId);
      ringable.add(key);
      if (base.call?.id !== call.id && (inCall() || base.phase === "connecting")) {
        quiet.add(key);
        continue;
      }
      if (firstSeen.has(key) || quiet.has(key)) continue;
      const start = ringStartedAt(call, participantInvitedAt(call, meId));
      const fresh = start === null || !(now - start > RING_START_LIMIT_MS);
      const newHere = wasLoaded && !ringableBefore.has(key);
      const entry = `${meId}:${key}`;
      if (!rungAtLoad.has(entry) && (fresh || newHere)) {
        firstSeen.set(key, now);
        rememberRung(entry);
      } else {
        quiet.add(key);
      }
    }
    ringableBefore = ringable;

    const stored = remembered();
    const storedDetail = stored ? details.find((d) => d.id === stored) : undefined;
    if (stored && stored !== base.call?.id && (storedDetail?.gone || storedDetail?.call?.state === "ended")) {
      forget();
    }

    const current = base.call;
    if (current) {
      const detail = details.find((d) => d.id === current.id);
      const fresh = detail?.call ?? calls.find((call) => call.id === current.id) ?? null;
      if (detail?.gone || fresh?.state === "ended") {
        endedOnServer(fresh, current.id);
        return;
      }
      if (fresh) {
        base = { ...base, call: fresh };
        syncRecorderWithCall(fresh);
      }
      if (base.waitingForStaff && base.phase === "prejoin" && fresh?.staff_joined_at) {
        if (pendingChoice && !entering) {
          publish();
          void runEnter(pendingChoice);
          return;
        }
        base = { ...base, waitingForStaff: false };
      }
    }
    publish();
  };

  // --- entering --------------------------------------------------------------
  const runEnter = async (choice: EnterChoice) => {
    const call = base.call;
    if (!call) return;
    entering = true;
    const at = ++epoch;
    try {
      publish({ error: null, notice: null });
      let created: CallRoom;
      try {
        created = await deps.createRoom();
      } catch {
        // `livekit-client` did not load (an old chunk after a deploy, offline).
        if (at === epoch) publish({ phase: "prejoin", waitingForStaff: false, error: "connect_failed" });
        return;
      }
      if (at !== epoch) {
        void created.disconnect().catch(() => undefined);
        return;
      }
      room = created;
      roomOff = created.onEvent(onRoomEvent(created));

      let micOn = false;
      let camOn = false;
      if (choice.mic) {
        try {
          await created.setMicrophone(true, choice.micDeviceId);
          micOn = true;
        } catch {
          /* Refused or missing: the call can still go on with the camera. */
        }
        if (at !== epoch) return;
      }
      if (choice.cam) {
        try {
          await created.setCamera(true, choice.camDeviceId);
          camOn = true;
        } catch {
          /* Refused or missing: microphone only. */
        }
        if (at !== epoch) return;
      }
      if ((choice.mic || choice.cam) && !micOn && !camOn) {
        void releaseRoom();
        pendingChoice = null;
        publish({ waitingForStaff: false, error: "device_denied" });
        return;
      }
      if (choice.micDeviceId) chosen.microphone = choice.micDeviceId;
      if (choice.camDeviceId) chosen.camera = choice.camDeviceId;
      publish({ phase: "connecting", micOn, camOn });

      let token: string;
      let e2eeKey: string | undefined;
      // Set before the answer: a leave while the join is in flight must tell
      // the server, which may already have rung the other side.
      joinedCallId = call.id;
      try {
        const answer = await deps.api.joinVideoCall(call.id);
        if (at !== epoch) return;
        token = answer.token;
        e2eeKey = answer.e2ee_key;
        base = { ...base, call: answer.call };
      } catch (error) {
        if (at !== epoch) return;
        joinedCallId = null;
        void releaseRoom();
        const back: Partial<BaseState> = { phase: "prejoin", micOn: false, camOn: false };
        const code = errorCode(error);
        if (code === "video_call_busy" || code === "video_call_already_connected") {
          pendingChoice = null;
          if (code === "video_call_busy") active = active.filter((entry) => entry.id !== call.id);
          publish({ ...outOfCall, error: mapCallApiError(error), notice: null, finished: base.finished + 1 });
          void refresh();
        } else if (code === "video_call_waiting_for_staff") publish({ ...back, waitingForStaff: true });
        else if (code === "video_call_full") publish({ ...back, waitingForStaff: false, error: "call_full" });
        else if (code === "appointment_outside_window") {
          publish({ ...back, waitingForStaff: false, error: "appointment_outside_window" });
        } else if (code === "appointment_not_online") {
          publish({ ...back, waitingForStaff: false, error: "appointment_not_online" });
        } else if (isGone(error)) endedOnServer(null, call.id);
        else publish({ ...back, waitingForStaff: false, error: "connect_failed" });
        return;
      }

      try {
        localKnown = false;
        droppedOnEntry = false;
        // Token and E2EE key live only in this call frame (and E2EE worker memory).
        await (e2eeKey ? created.connect(serverUrl(), token, e2eeKey) : created.connect(serverUrl(), token));
        if (at === epoch && droppedOnEntry) throw new Error("room_dropped");
      } catch (connectError) {
        if (at !== epoch) return;
        void releaseRoom();
        const isE2eeUnsupported =
          connectError instanceof Error && connectError.message === E2EE_UNSUPPORTED_ERROR;
        publish({
          phase: "prejoin",
          micOn: false,
          camOn: false,
          waitingForStaff: false,
          error: isE2eeUnsupported ? "e2ee_unsupported" : "connect_failed",
        });
        return;
      }
      if (at !== epoch || room !== created) {
        // Left (or reset) while connecting: this room is not ours any more.
        void created.disconnect().catch(() => undefined);
        return;
      }
      // Invitations already pending in parallel must not start ringing
      // again on hang-up, even if no intervening refresh ran.
      const joiningUser = deps.me()?.id;
      for (const other of active) {
        if (other.id !== call.id && joiningUser && mayRingFor(other, joiningUser)) {
          quiet.add(ringKey(other, joiningUser));
        }
      }
      remember(call.id);
      handled.add(ringKey(base.call ?? call, deps.me()?.id ?? null));
      pendingChoice = null;
      // What the room reported wins: a device can be lost while it is published.
      if (localKnown) ({ micOn, camOn } = base);
      publish({
        phase: "connected",
        connectedAt: deps.now(),
        waitingForStaff: false,
        micOn,
        camOn,
        // The preview asks for the camera only: a refused microphone was not said yet.
        notice: choice.mic && !micOn ? { kind: "device_denied" } : null,
      });
      startActivity();
      startLimitWarning(base.call ?? call);
    } finally {
      if (at === epoch) {
        entering = false;
        // Back on the camera check: a call that rings meanwhile shows again.
        publish();
      }
    }
  };

  // --- leaving ---------------------------------------------------------------
  const finish = async (how: "leave" | "end") => {
    const call = base.call;
    if (base.phase === "idle" || !call) return;
    if (how === "end" && !call.can_end) return;
    const wasJoined = joinedCallId === call.id;
    // Closing the pre-join of a call I was rung for and never entered says
    // no, so the caller is not left ringing. Cancelling my own call that never
    // rang (no staff member entered) is a leave: the server closes it at once.
    const me = deps.me();
    const meId = me?.id ?? null;
    const isAppointmentPatientWaiting =
      call.kind === "appointment" &&
      !me?.isStaff &&
      base.phase === "prejoin" &&
      !wasJoined &&
      call.staff_joined_at === null;
    const declines =
      how === "leave" &&
      base.phase === "prejoin" &&
      !wasJoined &&
      !isAppointmentPatientWaiting &&
      meId !== null &&
      mayRingFor(call, meId);
    const cancelsOwn =
      how === "leave" &&
      base.phase === "prejoin" &&
      !wasJoined &&
      !isAppointmentPatientWaiting &&
      meId !== null &&
      call.initiator_user_id === meId &&
      call.staff_joined_at === null;
    if (recorder && recorderCallId === call.id) {
      // Capture stops now. Never keep the camera or microphone connected
      // while a multi-megabyte upload is in flight.
      void stopAndUploadRecording(call.id, true);
    } else if (call.recording?.requested_by === meId && meId && inCall()) {
      void stopAndUploadRecording(call.id, true);
    }
    epoch += 1;
    entering = false;
    joinedCallId = null;
    pendingChoice = null;
    stopActivity();
    const disconnecting = releaseRoom();
    leaving.add(call.id);
    const key = ringKey(call, meId);
    if (!isAppointmentPatientWaiting) {
      handled.add(key);
      deps.claim.release(call.id, key);
    }
    forget();
    publish({ ...outOfCall, error: null, notice: null });
    await disconnecting;
    let endFailure: unknown;
    try {
      if (how === "end") await deps.api.endVideoCall(call.id);
      else if (wasJoined || cancelsOwn) await deps.api.leaveVideoCall(call.id);
      else if (declines) await deps.api.declineVideoCall(call.id);
    } catch (error) {
      if (how === "end") endFailure = error;
      /* The server closes a call nobody is in on its own (webhook, reconciler);
         a decline it refuses (`video_call_not_declinable`) changes nothing. */
    }
    // A refresh begun before the POST answered is dropped by its sequence
    // number; the epoch stays, so a call entered meanwhile is not cut off.
    await refresh();
    leaving.delete(call.id);
    publish({ finished: base.finished + 1 });
    if (endFailure) throw endFailure;
  };

  deps.claim.onClaimed((callId, claimedKey) => {
    claimedElsewhere.add(claimedKey ?? keyOf(callId));
    publish();
  });

  return {
    getSnapshot: () => snapshot,

    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },

    refresh,

    onRealtimeEvent() {
      // The event says only that something changed; the server says what.
      void refresh();
    },

    async startCall(input) {
      const me = deps.me();
      if (!me?.isStaff || entering || (base.phase !== "idle" && base.phase !== "prejoin")) return;
      const at = ++epoch;
      const call = await deps.api.createVideoCall(input);
      if (at !== epoch) return;
      const key = ringKey(call, me.id);
      handled.add(key);
      if (call.initiator_user_id !== me.id) deps.claim.claim(call.id, key);
      noResume.delete(call.id);
      publish({ phase: "prejoin", call, waitingForStaff: false, error: null, notice: null });
    },

    async openAppointmentCall(appointmentId) {
      const me = deps.me();
      if (!me || entering || (base.phase !== "idle" && base.phase !== "prejoin")) return;
      pendingChoice = null;
      publish({ error: null, notice: null });
      const at = ++epoch;
      let call: VideoCall;
      try {
        call = await deps.api.openAppointmentCall(appointmentId);
      } catch (error) {
        if (at !== epoch) return;
        publish({ error: mapCallApiError(error) });
        return;
      }
      if (at !== epoch) return;
      const key = ringKey(call, me.id);
      const waitingForStaff = !me.isStaff && call.staff_joined_at === null;
      if (!waitingForStaff) {
        handled.add(key);
        if (call.initiator_user_id !== me.id) deps.claim.claim(call.id, key);
      }
      noResume.delete(call.id);
      if (call.state === "ended") {
        publish({ notice: noticeFor(call, me.id) });
        return;
      }
      publish({ phase: "prejoin", call, waitingForStaff, error: null, notice: null });
    },

    async startLeadCall(leadId) {
      const me = deps.me();
      if (!me?.isStaff || entering || (base.phase !== "idle" && base.phase !== "prejoin")) return;
      pendingChoice = null;
      publish({ error: null, notice: null });
      const at = ++epoch;
      let call: VideoCall;
      try {
        call = await deps.api.createLeadVideoCall(leadId);
      } catch (error) {
        if (at !== epoch) return;
        publish({ error: mapCallApiError(error) });
        return;
      }
      if (at !== epoch) return;
      const key = ringKey(call, me.id);
      handled.add(key);
      if (call.initiator_user_id !== me.id) deps.claim.claim(call.id, key);
      noResume.delete(call.id);
      if (call.state === "ended") {
        publish({ notice: noticeFor(call, me.id) });
        return;
      }
      publish({ phase: "prejoin", call, waitingForStaff: false, error: null, notice: null });
    },

    async addParticipant(input) {
      const call = base.call;
      if (!call) return;
      // Rethrown as is: the dialog shows the refusal; the snapshot stays.
      const answer = await deps.api.addVideoCallParticipant(call.id, input);
      // Left (or moved on) while the add ran: the answer is not ours any more.
      if (base.call?.id !== call.id) return;
      // Keep the newer answer for this call without dropping unrelated calls from an in-flight refresh.
      applyMutation(answer);
    },

    async ringAgain(userId) {
      const call = base.call;
      if (!call) return;
      const answer = await deps.api.ringVideoCallParticipant(call.id, userId);
      if (base.call?.id !== call.id) return;
      applyMutation(answer);
    },

    async openPrejoin(callId) {
      if (entering || (base.phase !== "idle" && base.phase !== "prejoin")) return;
      pendingChoice = null;
      noResume.delete(callId);
      let call = active.find((c) => c.id === callId) ?? (base.call?.id === callId ? base.call : null);
      if (call) {
        const key = ringKey(call, deps.me()?.id ?? null);
        handled.add(key);
        deps.claim.claim(callId, key);
      }
      const at = ++epoch;
      if (!call) {
        try {
          call = await deps.api.fetchVideoCall(callId);
        } catch {
          publish();
          return;
        }
        if (at !== epoch) return;
        const key = ringKey(call, deps.me()?.id ?? null);
        handled.add(key);
        deps.claim.claim(callId, key);
      }
      if (call.state === "ended") {
        publish({ notice: noticeFor(call, deps.me()?.id ?? null) });
        return;
      }
      const me = deps.me();
      const waitingForStaff = Boolean(
        me && !me.isStaff && call.kind === "appointment" && call.staff_joined_at === null,
      );
      // Answered during the camera check of another call: that one is left or
      // declined first, as if it had been closed.
      if (base.phase === "prejoin" && base.call && base.call.id !== callId) void finish("leave");
      publish({ phase: "prejoin", call, waitingForStaff, error: null, notice: null });
    },

    async enter(choice) {
      if (base.phase !== "prejoin" || entering || !base.call) return;
      pendingChoice = choice;
      await runEnter(choice);
    },

    async decline(callId) {
      const key = keyOf(callId);
      handled.add(key);
      deps.claim.claim(callId, key);
      if (base.call?.id === callId && base.phase === "prejoin") {
        epoch += 1;
        entering = false;
        pendingChoice = null;
        void releaseRoom();
        publish({ ...outOfCall, error: null });
      } else {
        publish();
      }
      try {
        await deps.api.declineVideoCall(callId);
      } catch (error) {
        // `video_call_not_declinable`: already in it elsewhere, nothing to undo.
        // Anything else: the server never heard the decline, so it rings again here.
        if (errorCode(error) !== "video_call_not_declinable") {
          handled.delete(key);
          publish();
        }
      }
      await refresh();
    },

    async toggleMic() {
      const current = room;
      if (!current || !inCall() || toggling.has("mic")) return;
      toggling.add("mic");
      const next = !base.micOn;
      clearDeviceNotice();
      try {
        await current.setMicrophone(next, next ? chosen.microphone : undefined);
        if (room === current) publish({ micOn: next });
      } catch (error) {
        if (room === current && next) deviceRefused("microphone", error);
      } finally {
        toggling.delete("mic");
      }
    },

    async toggleCam() {
      const current = room;
      if (!current || !inCall() || toggling.has("cam")) return;
      toggling.add("cam");
      const next = !base.camOn;
      clearDeviceNotice();
      try {
        await current.setCamera(next, next ? chosen.camera : undefined);
        if (room === current) publish({ camOn: next });
      } catch (error) {
        if (room === current && next) deviceRefused("camera", error);
      } finally {
        toggling.delete("cam");
      }
    },

    async toggleScreenShare() {
      const current = room;
      if (!current || !inCall() || !base.canShareScreen || toggling.has("screen")) return;
      toggling.add("screen");
      const next = !base.sharing;
      try {
        await current.setScreenShare(next);
        if (room === current) publish({ sharing: next });
      } catch {
        /* The picker was dismissed: nothing is shared. */
      } finally {
        toggling.delete("screen");
      }
    },

    async loadDevices() {
      try {
        publish({ devices: await deps.listCallDevices() });
      } catch {
        /* No device list: the defaults are used. */
      }
    },

    async switchDevice(kind, deviceId) {
      const current = room;
      if (!current || !inCall()) {
        chosen[kind] = deviceId;
        return;
      }
      clearDeviceNotice();
      try {
        await current.switchDevice(kind, deviceId);
      } catch (error) {
        // The select keeps showing the device in use.
        if (room === current) deviceRefused(kind, error);
        return;
      }
      if (room !== current) return;
      chosen[kind] = deviceId;
      publish({ devicesInUse: { ...base.devicesInUse, [kind]: deviceId } });
    },

    async enableAudio() {
      const current = room;
      if (!current) return;
      try {
        await current.startAudio();
        if (room === current) publish({ audioBlocked: false });
      } catch {
        /* Still blocked: the flag stays. */
      }
    },

    setView(view) {
      publish({ view });
    },

    async requestRecording() {
      const call = base.call;
      if (!call || !inCall() || !deps.api.requestVideoCallRecording) return;
      // A new request would make the server refuse the file of the last one.
      if (finishingRecordings.has(call.id)) return;
      let answer: VideoCall;
      try {
        answer = await deps.api.requestVideoCallRecording(call.id);
      } catch (error) {
        if (base.call?.id !== call.id) return;
        publish({ notice: { kind: "recording_failed" } });
        // A colleague was faster: show whose recording it is.
        if (errorCode(error) === "video_call_recording_by_other") await refresh();
        return;
      }
      if (base.call?.id !== call.id) return;
      applyMutation(answer);
      syncRecorderWithCall(answer);
    },

    async respondRecordingConsent(consent) {
      const call = base.call;
      if (!call || !inCall() || !deps.api.respondVideoCallRecordingConsent) return;
      let answer: VideoCall;
      try {
        answer = await deps.api.respondVideoCallRecordingConsent(call.id, consent, call.recording?.requested_at);
      } catch {
        if (base.call?.id === call.id) {
          publish({ notice: { kind: "recording_consent_failed" } });
          await refresh();
        }
        return;
      }
      if (base.call?.id !== call.id) return;
      applyMutation(answer);
      syncRecorderWithCall(answer);
    },

    async stopRecording() {
      const call = base.call;
      if (!call) return;
      await stopAndUploadRecording(call.id, true);
    },

    hasUnsavedRecording: () => recorder !== null || uploadingRecordings.size > 0,

    leave: () => finish("leave"),

    endForAll: () => finish("end"),

    pageLeft() {
      const call = base.call;
      if (!call || (!room && !entering)) return;
      epoch += 1;
      entering = false;
      pendingChoice = null;
      stopActivity();
      if (recorder && recorderCallId === call.id) void stopAndUploadRecording(call.id, true);
      void releaseRoom();
      publish({ ...outOfCall, error: null, notice: null });
    },

    reset() {
      recordingGeneration += 1;
      finishingRecordings.clear();
      uploadingRecordings.clear();
      answersFor.clear();
      stoppedRequest = null;
      recorderRequestedAt = null;
      recorder?.abort();
      recorder = null;
      recorderCallId = null;
      clearAllRingLeases();
      epoch += 1;
      refreshSeq += 1;
      mutatedAtSeq.clear();
      entering = false;
      joinedCallId = null;
      pendingChoice = null;
      stopActivity();
      void releaseRoom();
      forget();
      active = [];
      firstSeen.clear();
      quiet.clear();
      rungAtLoad.clear();
      loadedOnce = false;
      try {
        storage?.removeItem(RUNG_CALLS_KEY);
      } catch {
        /* Storage unavailable. */
      }
      claimedElsewhere.clear();
      handled.clear();
      ringableBefore = new Set();
      leaving.clear();
      noResume.clear();
      delete chosen.camera;
      delete chosen.microphone;
      base = initialBase();
      publish();
    },
  };
}
