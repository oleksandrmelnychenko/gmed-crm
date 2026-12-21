import { describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/lib/api";

import type { VideoCall, VideoCallParticipant } from "./api";
import { callSoundFor } from "./call-sounds";
import {
  createVideoCallStore,
  errorCode,
  type VideoCallApi,
  type VideoCallSnapshot,
  type VideoCallStoreDeps,
} from "./call-store";
import type { CallRoom, CallRoomEvent } from "./livekit-room";
import type { TabClaim } from "./tab-claim";

// Synthetic people only.
const STAFF_CALLER = { id: "staff-2", name: "Anna Test" };
const STAFF_ME = { id: "staff-1", name: "Boris Test" };
const PATIENT = { id: "patient-1", name: "Petra Test" };
const STORAGE_KEY = "gmed_video_call_connected";

const COLLEAGUE = { id: "staff-3", name: "Clara Test" };
const INTERPRETER = { id: "staff-4", name: "Dora Test" };
/** An invitation older than every staff join of these tests: the ring counts from the staff join. */
const LONG_AGO = "1969-01-01T00:00:00Z";

function person(
  who: { id: string; name: string },
  isStaff: boolean,
  state: VideoCallParticipant["state"],
  invitedBy: string | null = null,
  invitedAt: string = LONG_AGO,
): VideoCallParticipant {
  return {
    user_id: who.id,
    name: who.name,
    role: isStaff ? "patient_manager" : "patient",
    is_staff: isStaff,
    state,
    invited_by: invitedBy,
    invited_at: invitedAt,
  };
}

/** Anna calls Clara, Dora and me; Clara and Dora are in, I am still rung. */
function makeConference(overrides: Partial<VideoCall> = {}): VideoCall {
  return makeCall({
    id: "conf-1",
    kind: "group",
    state: "active",
    participants: [
      person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
      person(COLLEAGUE, true, "present", STAFF_CALLER.id),
      person(INTERPRETER, true, "present", STAFF_CALLER.id),
      person(STAFF_ME, true, "invited", STAFF_CALLER.id),
    ],
    ...overrides,
  });
}

/** Anna calls me (Boris); she is in, I am rung. */
function makeCall(overrides: Partial<VideoCall> = {}): VideoCall {
  return {
    id: "call-1",
    kind: "direct",
    state: "ringing",
    end_reason: null,
    created_at: "2026-12-13T10:00:00Z",
    staff_joined_at: "2026-12-13T10:00:05Z",
    ended_at: null,
    patient_id: null,
    initiator_user_id: STAFF_CALLER.id,
    participants: [person(STAFF_CALLER, true, "present"), person(STAFF_ME, true, "invited")],
    can_end: true,
    ...overrides,
  };
}

function apiError(status: number, code: string) {
  // The shape of `ApiRequestError`: the server's code is in the body.
  return Object.assign(new Error(code), { status, code: "http_error", body: { error: "Conflict", code } });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function fakeRoom() {
  const listeners = new Set<(event: CallRoomEvent) => void>();
  return {
    connect: vi.fn<CallRoom["connect"]>(async () => undefined),
    disconnect: vi.fn<CallRoom["disconnect"]>(async () => undefined),
    setMicrophone: vi.fn<CallRoom["setMicrophone"]>(async () => undefined),
    setCamera: vi.fn<CallRoom["setCamera"]>(async () => undefined),
    setScreenShare: vi.fn<CallRoom["setScreenShare"]>(async () => undefined),
    switchDevice: vi.fn<CallRoom["switchDevice"]>(async () => undefined),
    startAudio: vi.fn<CallRoom["startAudio"]>(async () => undefined),
    onEvent(listener: (event: CallRoomEvent) => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    attach: vi.fn(() => () => undefined),
    emit(event: CallRoomEvent) {
      for (const listener of [...listeners]) listener(event);
    },
  };
}
type FakeRoom = ReturnType<typeof fakeRoom>;

function manualClock() {
  let now = 1_000_000;
  let nextId = 0;
  const timers = new Map<number, { at: number; fn: () => void }>();
  return {
    now: () => now,
    setTimer: (fn: () => void, ms: number) => {
      nextId += 1;
      timers.set(nextId, { at: now + ms, fn });
      return nextId;
    },
    clearTimer: (handle: unknown) => {
      timers.delete(handle as number);
    },
    advance(ms: number) {
      const target = now + ms;
      for (;;) {
        let due: [number, { at: number; fn: () => void }] | null = null;
        for (const entry of timers) {
          if (entry[1].at <= target && (!due || entry[1].at < due[1].at)) due = entry;
        }
        if (!due) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].fn();
      }
      now = target;
    },
  };
}

/** Tabs of one browser: a claim reaches every other tab with callId and ringKey. */
function claimBus() {
  const tabs = new Set<Set<(callId: string, ringKey?: string) => void>>();
  return (): TabClaim => {
    const own = new Set<(callId: string, ringKey?: string) => void>();
    tabs.add(own);
    return {
      claim(callId, ringKey) {
        for (const tab of tabs) if (tab !== own) for (const listener of tab) listener(callId, ringKey);
      },
      release: () => undefined,
      onClaimed(listener) {
        own.add(listener);
        return () => {
          own.delete(listener);
        };
      },
    };
  };
}

function memoryStorage(entries: Record<string, string> = {}) {
  const values = new Map(Object.entries(entries));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value);
    },
    removeItem: (key: string) => {
      values.delete(key);
    },
  };
}

type Setup = {
  me?: { id: string; isStaff: boolean };
  active?: VideoCall[];
  calls?: VideoCall[];
  storage?: ReturnType<typeof memoryStorage>;
  canShareScreen?: boolean;
  clock?: ReturnType<typeof manualClock>;
  claim?: TabClaim;
  server?: ReturnType<typeof fakeServer>;
  /** Shapes each room as it is created (refused devices, a slow connect). */
  onRoom?: (room: FakeRoom) => void;
};

function fakeServer(active: VideoCall[] = [], calls: VideoCall[] = []) {
  const server = {
    active,
    calls: new Map(calls.map((call) => [call.id, call])),
    tokens: 0,
  };
  const api = {
    fetchActiveVideoCalls: vi.fn(async () => server.active),
    fetchVideoCall: vi.fn(async (id: string) => {
      const found = server.calls.get(id) ?? server.active.find((call) => call.id === id);
      if (!found) throw apiError(404, "not_found");
      return found;
    }),
    createVideoCall: vi.fn<VideoCallApi["createVideoCall"]>(async () => makeCall()),
    openAppointmentCall: vi.fn<VideoCallApi["openAppointmentCall"]>(async (appointmentId) =>
      makeCall({ id: `apt-call-${appointmentId}`, kind: "appointment", appointment_id: appointmentId }),
    ),
    createLeadVideoCall: vi.fn<VideoCallApi["createLeadVideoCall"]>(async (leadId) =>
      makeCall({ id: `lead-call-${leadId}`, kind: "direct", lead_id: leadId }),
    ),
    addVideoCallParticipant: vi.fn<VideoCallApi["addVideoCallParticipant"]>(async (id) => makeCall({ id })),
    ringVideoCallParticipant: vi.fn<VideoCallApi["ringVideoCallParticipant"]>(async (id) => makeCall({ id })),
    joinVideoCall: vi.fn(async (id: string) => {
      server.tokens += 1;
      const found = server.calls.get(id) ?? server.active.find((call) => call.id === id) ?? makeCall({ id });
      return { token: `token-${server.tokens}`, call: found };
    }),
    leaveVideoCall: vi.fn<VideoCallApi["leaveVideoCall"]>(async () => undefined),
    declineVideoCall: vi.fn<VideoCallApi["declineVideoCall"]>(async () => undefined),
    endVideoCall: vi.fn<VideoCallApi["endVideoCall"]>(async () => undefined),
  };
  return Object.assign(server, { api });
}

function setup(options: Setup = {}) {
  const server = options.server ?? fakeServer(options.active, options.calls);
  const clock = options.clock ?? manualClock();
  const rooms: FakeRoom[] = [];
  const markActivity = vi.fn();
  const storage = options.storage ?? memoryStorage();
  const listCallDevices = vi.fn(async () => ({
    cameras: [
      { id: "cam-1", label: "Front camera" },
      { id: "cam-2", label: "USB camera" },
    ],
    microphones: [{ id: "mic-1", label: "Built-in microphone" }],
  }));
  const deps: VideoCallStoreDeps = {
    api: server.api,
    createRoom: async () => {
      const room = fakeRoom();
      options.onRoom?.(room);
      rooms.push(room);
      return room;
    },
    now: clock.now,
    setTimer: clock.setTimer,
    clearTimer: clock.clearTimer,
    claim: options.claim ?? claimBus()(),
    markActivity,
    me: () => options.me ?? { id: STAFF_ME.id, isStaff: true },
    listCallDevices,
    canShareScreen: () => options.canShareScreen ?? true,
    storage,
    serverUrl: () => "wss://gmed.test/livekit",
  };
  const store = createVideoCallStore(deps);
  const phases: VideoCallSnapshot["phase"][] = [];
  store.subscribe(() => phases.push(store.getSnapshot().phase));
  return { store, deps, server, api: server.api, clock, rooms, markActivity, storage, listCallDevices, phases };
}

async function connected(context: ReturnType<typeof setup>, callId = "call-1") {
  await context.store.openPrejoin(callId);
  await context.store.enter({ mic: true, cam: true });
  await flush();
  expect(context.store.getSnapshot().phase).toBe("connected");
  return context.rooms.at(-1)!;
}

vi.mock("./call-recorder", () => ({ startCallRecorder: vi.fn() }));

describe("local recording lifetime", () => {
  async function recording() {
    const { startCallRecorder } = await import("./call-recorder");
    const handle = {
      setPaused: vi.fn(),
      stop: vi.fn(async () => ({ blob: new Blob(["synthetic"]), durationSeconds: 4 })),
      abort: vi.fn(),
    };
    vi.mocked(startCallRecorder).mockReturnValue(handle);
    const call = makeCall({
      state: "active",
      participants: [STAFF_ME, STAFF_CALLER].map((who) => ({
        ...person(who, true, "present"), recording_consent: "granted" as const,
      })),
    });
    const context = setup({ active: [call] });
    const room = await connected(context);
    const approved = {
      ...call,
      recording: { requested_by: STAFF_ME.id, requested_at: "2026-12-13T10:01:00Z", all_present_consented: true },
    };
    context.deps.api.requestVideoCallRecording = vi.fn(async () => approved);
    context.deps.api.cancelVideoCallRecording = vi.fn(async () => call);
    const upload = vi.fn<NonNullable<VideoCallApi["uploadVideoCallRecording"]>>(async () => undefined);
    context.deps.api.uploadVideoCallRecording = upload;
    context.server.active = [approved];
    await context.store.requestRecording();
    expect(context.store.getSnapshot().recordingStatus).toBe("recording");
    return { ...context, room, handle, upload, call };
  }

  it.each(["leave", "endForAll"] as const)("disconnects on %s before the upload settles", async (how) => {
    const { store, room, api, upload, handle } = await recording();
    const pending = deferred<void>();
    upload.mockReturnValueOnce(pending.promise);
    const done = store[how]();
    await flush();
    expect(handle.stop).toHaveBeenCalledTimes(1);
    expect(room.disconnect).toHaveBeenCalledTimes(1);
    expect(store.getSnapshot().phase).toBe("idle");
    expect(how === "leave" ? api.leaveVideoCall : api.endVideoCall).toHaveBeenCalledTimes(1);
    pending.resolve();
    await done;
    await flush();
    expect(upload).toHaveBeenCalledTimes(1);
    expect(upload).toHaveBeenCalledWith("call-1", expect.any(Blob), 4, "2026-12-13T10:01:00Z", []);
    expect(store.getSnapshot().notice?.kind).toBe("recording_saved");
  });

  it("finalizes exactly once on an unexpected room disconnect", async () => {
    const { room, store, handle } = await recording();
    room.emit({ type: "connection", state: "disconnected", reason: "network" });
    await flush();
    expect(store.getSnapshot().phase).toBe("idle");
    expect(handle.stop).toHaveBeenCalledTimes(1);
  });

  it("stops capture as soon as an unconfirmed person appears in the room", async () => {
    const { room, store, handle } = await recording();
    room.emit({ type: "tracks", tiles: [{
      userId: COLLEAGUE.id, key: COLLEAGUE.id + ":camera", isLocal: false, kind: "camera", micOn: true, camOn: true,
    }] });
    expect(store.getSnapshot().recordingStatus).not.toBe("recording");
    expect(handle.setPaused).toHaveBeenCalledWith(true);
    await store.refresh();
    expect(store.getSnapshot().recordingStatus).not.toBe("recording");
  });

  it("names the people it stood still for in the upload", async () => {
    const { room, store, handle, upload, server } = await recording();
    const [approved] = server.active;
    // A newcomer is first a tile, then a participant who never answers and leaves.
    room.emit({ type: "tracks", tiles: [{
      userId: COLLEAGUE.id, key: COLLEAGUE.id + ":camera", isLocal: false, kind: "camera", micOn: true, camOn: true,
    }] });
    for (const state of ["present", "left"] as const) {
      server.active = [{
        ...approved,
        participants: [...approved.participants, person(COLLEAGUE, true, state), person(INTERPRETER, true, "invited")],
        recording: { ...approved.recording!, all_present_consented: state === "left" },
      }];
      room.emit({ type: "tracks", tiles: [] });
      await store.refresh();
    }
    expect(handle.setPaused).toHaveBeenLastCalledWith(false);
    await store.stopRecording();
    expect(upload.mock.calls[0][4]).toEqual([COLLEAGUE.id]);
  });

  it("sends the file again after a lost connection and frees the request only then", async () => {
    const { store, deps, upload, clock } = await recording();
    upload
      .mockRejectedValueOnce(new ApiRequestError("offline", { code: "network" }))
      .mockRejectedValueOnce(new ApiRequestError("slow", { code: "timeout" }))
      .mockRejectedValueOnce(apiError(502, "bad_gateway"));
    const done = store.stopRecording();
    await flush();
    for (const [index, pause] of [5_000, 10_000, 20_000].entries()) {
      expect(upload).toHaveBeenCalledTimes(index + 1);
      expect(store.getSnapshot().recordingStatus).toBe("uploading");
      expect(store.hasUnsavedRecording?.()).toBe(true);
      expect(deps.api.cancelVideoCallRecording).not.toHaveBeenCalled();
      clock.advance(pause - 1);
      await flush();
      expect(upload).toHaveBeenCalledTimes(index + 1);
      clock.advance(1);
      await flush();
    }
    await done;
    expect(upload).toHaveBeenCalledTimes(4);
    expect(deps.api.cancelVideoCallRecording).toHaveBeenCalledTimes(1);
    expect(store.hasUnsavedRecording?.()).toBe(false);
    expect(store.getSnapshot()).toMatchObject({ recordingStatus: "idle", notice: { kind: "recording_saved" } });
  });

  it("does not repeat a refused upload", async () => {
    const { store, deps, upload } = await recording();
    upload.mockRejectedValue(apiError(403, "video_call_recording_consent_required"));
    await store.stopRecording();
    expect(upload).toHaveBeenCalledTimes(1);
    expect(deps.api.cancelVideoCallRecording).toHaveBeenCalledTimes(1);
    expect(store.getSnapshot().notice?.kind).toBe("recording_failed");
  });

  it("names a person who came in during the upload and tries that refusal once more", async () => {
    const { store, server, upload } = await recording();
    const [approved] = server.active;
    // The consent of the other person is gone too: that one was recorded and is never named.
    server.active = [{
      ...approved,
      participants: [
        person(STAFF_ME, true, "left"),
        person(STAFF_CALLER, true, "present"),
        person(COLLEAGUE, true, "present"),
        { ...person(INTERPRETER, true, "present"), recording_consent: "declined" },
      ],
    }];
    upload.mockRejectedValue(apiError(403, "video_call_recording_consent_required"));
    await store.leave();
    await flush();
    expect(upload.mock.calls.map((call) => call[4])).toEqual([[], [COLLEAGUE.id]]);
    expect(store.getSnapshot().notice?.kind).toBe("recording_failed");
  });

  it("drops a pending upload on sign-out", async () => {
    const { store, deps, upload, clock } = await recording();
    upload.mockRejectedValue(new ApiRequestError("offline", { code: "network" }));
    const done = store.stopRecording();
    await flush();
    store.reset();
    clock.advance(60_000);
    await done;
    expect(upload).toHaveBeenCalledTimes(1);
    expect(deps.api.cancelVideoCallRecording).not.toHaveBeenCalled();
    expect(store.hasUnsavedRecording?.()).toBe(false);
  });

  it("does not submit media after the consent request was withdrawn", async () => {
    const { server, call, store, upload, handle } = await recording();
    server.active = [call];
    await store.refresh();
    expect(handle.abort).toHaveBeenCalledTimes(1);
    expect(upload).not.toHaveBeenCalled();
  });

  it("does not restart from a stale server view after a failed cancellation", async () => {
    const { store, deps, handle } = await recording();
    deps.api.cancelVideoCallRecording = vi.fn(async () => { throw new Error("network"); });
    await store.stopRecording();
    await store.refresh();
    expect(handle.stop).toHaveBeenCalledTimes(1);
    expect(store.getSnapshot().recordingStatus).toBe("idle");
  });

  it("keeps an upload failure visible after hang-up", async () => {
    const { store, upload } = await recording();
    upload.mockRejectedValueOnce(apiError(413, "too_large"));
    await store.leave();
    await flush();
    expect(store.getSnapshot().notice?.kind).toBe("recording_failed");
  });
});

const RUNG_KEY = "gmed_video_call_rung";
/** The manual clock starts at 1_000_000 ms: a staff join `secondsAgo` before it. */
const joinedAgo = (secondsAgo: number) => new Date(1_000_000 - secondsAgo * 1000).toISOString();

describe("an old conference after a reload", () => {
  it("an_old_conference_first_seen_on_load_does_not_ring", async () => {
    const old = makeConference({ staff_joined_at: joinedAgo(121) });
    const context = setup({ active: [old] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);
    // Still in «Сейчас идёт»: «Присоединиться» stays the way in.
    expect(context.store.getSnapshot().open.map((call) => call.id)).toEqual(["conf-1"]);
    // Quiet for good, not only for the first read.
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);

    const young = setup({ active: [makeConference({ staff_joined_at: joinedAgo(119) })] });
    await young.store.refresh();
    expect(young.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
  });

  it("a_person_added_to_an_old_call_while_the_tab_runs_rings", async () => {
    const context = setup({ active: [] });
    await context.store.refresh();
    context.clock.advance(5_000);
    context.server.active = [makeConference({ staff_joined_at: joinedAgo(600) })];
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
    context.clock.advance(45_000);
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("a_reload_in_the_same_tab_does_not_ring_again", async () => {
    const storage = memoryStorage();
    const clock = manualClock();
    const first = setup({ active: [makeConference({ staff_joined_at: joinedAgo(10) })], storage, clock });
    await first.store.refresh();
    expect(first.store.getSnapshot().incoming).toHaveLength(1);
    // Ids and the invitation time only.
    expect(JSON.parse(storage.values.get(RUNG_KEY) ?? "[]")).toEqual([`${STAFF_ME.id}:conf-1:${LONG_AGO}`]);

    clock.advance(5_000);
    const reloaded = setup({ active: [makeConference({ staff_joined_at: joinedAgo(10) })], storage, clock });
    await reloaded.store.refresh();
    expect(reloaded.store.getSnapshot().incoming).toEqual([]);

    // A sign-out forgets them.
    reloaded.store.reset();
    expect(storage.values.has(RUNG_KEY)).toBe(false);
  });

  /** The conference with my own row invited `secondsAgo` before the manual clock's start. */
  const invitedMe = (secondsAgo: number, overrides: Partial<VideoCall> = {}) =>
    makeConference({
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(COLLEAGUE, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "invited", COLLEAGUE.id, joinedAgo(secondsAgo)),
      ],
      ...overrides,
    });

  it("a_person_added_late_to_an_old_call_rings_on_a_fresh_load", async () => {
    // The call rang ten minutes ago; Clara added me ten seconds ago.
    const context = setup({ active: [invitedMe(10, { staff_joined_at: joinedAgo(600) })] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
    // Added more than two minutes ago: old news on a fresh load.
    const late = setup({ active: [invitedMe(121, { staff_joined_at: joinedAgo(600) })] });
    await late.store.refresh();
    expect(late.store.getSnapshot().incoming).toEqual([]);
  });

  it("the_ring_counts_from_the_staff_join_when_it_came_after_the_invitation", async () => {
    // Invited with the create three minutes ago, rung by the staff join ten seconds ago.
    const context = setup({ active: [invitedMe(180, { staff_joined_at: joinedAgo(10) })] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
  });

  it("a_person_rung_again_rings_again_even_after_declining_in_this_tab", async () => {
    const context = setup({ active: [invitedMe(5, { staff_joined_at: joinedAgo(60) })] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toHaveLength(1);
    await context.store.decline("conf-1");
    context.server.active = [
      invitedMe(5, {
        staff_joined_at: joinedAgo(60),
        participants: [
          person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
          person(COLLEAGUE, true, "present", STAFF_CALLER.id),
          person(STAFF_ME, true, "declined", COLLEAGUE.id, joinedAgo(5)),
        ],
      }),
    ];
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);

    // Forty seconds later Anna rings me again: a new invitation, a new card.
    context.clock.advance(40_000);
    context.server.active = [
      makeConference({
        staff_joined_at: joinedAgo(60),
        participants: [
          person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
          person(COLLEAGUE, true, "present", STAFF_CALLER.id),
          person(STAFF_ME, true, "invited", STAFF_CALLER.id, new Date(context.clock.now()).toISOString()),
        ],
      }),
    ];
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
    // It rings for its own 45 s.
    context.clock.advance(45_000);
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("another_tab_answering_one_invitation_does_not_hide_the_next", async () => {
    const server = fakeServer([invitedMe(5, { staff_joined_at: joinedAgo(60) })]);
    const tab = claimBus();
    const clock = manualClock();
    const first = setup({ server, clock, claim: tab() });
    const second = setup({ server, clock, claim: tab() });
    await first.store.refresh();
    await second.store.refresh();
    await first.store.decline("conf-1");
    expect(second.store.getSnapshot().incoming).toEqual([]);

    clock.advance(40_000);
    server.active = [invitedMe(-35, { staff_joined_at: joinedAgo(60) })];
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
  });

  it("a_rering_claimed_in_one_tab_stays_silent_in_a_tab_with_stale_active_list", async () => {
    const server = fakeServer([invitedMe(5, { staff_joined_at: joinedAgo(60) })]);
    const tab = claimBus();
    const clock = manualClock();
    const first = setup({ server, clock, claim: tab() });
    const second = setup({ server, clock, claim: tab() });
    await first.store.refresh();
    await second.store.refresh();
    await first.store.decline("conf-1");
    expect(second.store.getSnapshot().incoming).toEqual([]);

    // Re-ring arrives; Tab 1 refreshes and answers BEFORE Tab 2 refreshes its stale active list.
    clock.advance(40_000);
    const reRung = invitedMe(-35, { staff_joined_at: joinedAgo(60) });
    server.active = [reRung];
    await first.store.refresh();
    await first.store.openPrejoin("conf-1");

    // Tab 2 now catches up from /active: it must not ring for the already-claimed re-ring.
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming).toEqual([]);

    // First-ring race: Tab 1 claims a brand-new call before Tab 2 ever loaded it.
    const brandNew = makeConference({
      id: "conf-fresh",
      staff_joined_at: joinedAgo(-40),
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "invited", STAFF_CALLER.id, joinedAgo(-40)),
      ],
    });
    server.active = [reRung, brandNew];
    await first.store.refresh();
    await first.store.decline("conf-fresh");
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming).toEqual([]);
  });

  it("the_rung_memory_is_per_person_and_invitation", async () => {
    const storage = memoryStorage();
    const clock = manualClock();
    const first = setup({ active: [invitedMe(5)], storage, clock });
    await first.store.refresh();
    expect(first.store.getSnapshot().incoming).toHaveLength(1);

    // Another person signs in to the same tab: they inherit nothing.
    const otherCall = makeConference({
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(COLLEAGUE, true, "invited", STAFF_CALLER.id, joinedAgo(5)),
      ],
    });
    const other = setup({ active: [otherCall], storage, clock, me: { id: COLLEAGUE.id, isStaff: true } });
    await other.store.refresh();
    expect(other.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);

    // A reload after I was rung again: the new invitation rings.
    clock.advance(40_000);
    const reloaded = setup({ active: [invitedMe(-35)], storage, clock });
    await reloaded.store.refresh();
    expect(reloaded.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
    // An entry of the old format (a bare call id) is ignored.
    const legacy = setup({ active: [invitedMe(5)], storage: memoryStorage({ [RUNG_KEY]: '["conf-1"]' }), clock });
    await legacy.store.refresh();
    expect(legacy.store.getSnapshot().incoming).toHaveLength(1);
  });

  it("a_listed_call_that_becomes_ringable_rings_as_news", async () => {
    // Listed, but I am not invited (declined) in an old call.
    const declined = makeConference({
      staff_joined_at: joinedAgo(600),
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "declined", STAFF_CALLER.id, joinedAgo(600)),
      ],
    });
    const context = setup({ active: [declined] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);
    context.clock.advance(5_000);
    context.server.active = [
      makeConference({
        staff_joined_at: joinedAgo(600),
        participants: [
          person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
          person(STAFF_ME, true, "invited", STAFF_CALLER.id, joinedAgo(600)),
        ],
      }),
    ];
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);
  });
});

describe("video call store", () => {
  it("a_replayed_ring_for_an_ended_call_shows_nothing", async () => {
    // Review Focus 2: the call rang, ended, and its ring event is replayed 48 h later.
    const context = setup({ active: [makeCall()] });
    context.store.onRealtimeEvent("call-1");
    await flush();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["call-1"]);

    const ended = makeCall({ state: "ended", end_reason: "missed", ended_at: "2026-12-13T10:00:45Z" });
    context.server.active = [];
    context.server.calls.set("call-1", ended);
    context.store.onRealtimeEvent("call-1");
    await flush();
    expect(context.store.getSnapshot().incoming).toEqual([]);

    context.clock.advance(48 * 60 * 60_000);
    context.store.onRealtimeEvent("call-1");
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(context.api.fetchActiveVideoCalls).toHaveBeenCalledTimes(3);
    expect(snapshot.incoming).toEqual([]);
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.call).toBeNull();
    expect(snapshot.resumable).toBeNull();
    expect(snapshot.notice).toBeNull();
  });

  it("the_ring_leaves_the_screen_after_45_seconds", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["call-1"]);

    context.clock.advance(44_999);
    expect(context.store.getSnapshot().incoming).toHaveLength(1);
    context.clock.advance(1);
    expect(context.store.getSnapshot().incoming).toEqual([]);

    // A later refresh does not ring again: the window counts from the first sight.
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);
    // Still joinable through the notification.
    await context.store.openPrejoin("call-1");
    expect(context.store.getSnapshot().phase).toBe("prejoin");
  });

  it("does not ring the caller nor before a staff member is in", async () => {
    const mine = makeCall({
      id: "call-2",
      initiator_user_id: STAFF_ME.id,
      participants: [person(STAFF_ME, true, "invited"), person(PATIENT, false, "invited")],
    });
    const notYet = makeCall({ id: "call-3", staff_joined_at: null });
    const context = setup({ active: [mine, notYet] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);

    // The caller sits in the pre-join for a while; the 45 s start when she is in.
    context.clock.advance(50_000);
    context.server.active = [mine, { ...notYet, staff_joined_at: "2026-12-13T10:00:50Z" }];
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["call-3"]);
    context.clock.advance(44_999);
    expect(context.store.getSnapshot().incoming).toHaveLength(1);
    context.clock.advance(1);
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("a leave answered late does not cut off the next call", async () => {
    const leaveAnswer = deferred<undefined>();
    const connect = deferred<undefined>();
    let made = 0;
    const context = setup({
      active: [makeCall(), makeCall({ id: "call-9" })],
      onRoom: (room) => {
        made += 1;
        if (made === 2) room.connect.mockReturnValueOnce(connect.promise);
      },
    });
    await connected(context);
    context.api.leaveVideoCall.mockReturnValueOnce(leaveAnswer.promise);

    const leaving = context.store.leave();
    await flush();
    await context.store.openPrejoin("call-9");
    const roomsBefore = context.rooms.length;
    const entering = context.store.enter({ mic: true, cam: false });
    await flush();
    expect(context.store.getSnapshot().phase).toBe("connecting");
    leaveAnswer.resolve(undefined);
    await leaving;
    connect.resolve(undefined);
    await entering;
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("connected");
    expect(snapshot.call?.id).toBe("call-9");
    expect(context.rooms[roomsBefore].disconnect).not.toHaveBeenCalled();
  });

  it("a leave while the join is in flight tells the server", async () => {
    const context = setup({ active: [makeCall()] });
    const join = deferred<{ token: string; call: VideoCall }>();
    context.api.joinVideoCall.mockReturnValueOnce(join.promise);
    await context.store.openPrejoin("call-1");
    const entering = context.store.enter({ mic: false, cam: false });
    await flush();
    expect(context.store.getSnapshot().phase).toBe("connecting");

    await context.store.leave();
    join.resolve({ token: "token-late", call: makeCall() });
    await entering;
    await flush();

    expect(context.api.leaveVideoCall).toHaveBeenCalledWith("call-1");
    expect(context.rooms[0].connect).not.toHaveBeenCalled();
    expect(context.store.getSnapshot().phase).toBe("idle");
  });

  it("a room that cannot load keeps the prejoin with connect_failed", async () => {
    const context = setup({ active: [makeCall()] });
    const store = createVideoCallStore({
      ...context.deps,
      createRoom: () => Promise.reject(new TypeError("Failed to fetch dynamically imported module")),
    });
    await store.openPrejoin("call-1");
    await store.enter({ mic: true, cam: true });
    await flush();

    expect(store.getSnapshot().phase).toBe("prejoin");
    expect(store.getSnapshot().error).toBe("connect_failed");
    expect(context.api.joinVideoCall).not.toHaveBeenCalled();
  });

  it("answering_in_one_tab_hides_the_ring_in_the_others", async () => {
    const server = fakeServer([makeCall()]);
    const tab = claimBus();
    const clock = manualClock();
    const first = setup({ server, clock, claim: tab() });
    const second = setup({ server, clock, claim: tab() });
    await first.store.refresh();
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming).toHaveLength(1);

    await first.store.openPrejoin("call-1");

    expect(first.store.getSnapshot().phase).toBe("prejoin");
    expect(first.store.getSnapshot().incoming).toEqual([]);
    expect(second.store.getSnapshot().incoming).toEqual([]);
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming).toEqual([]);
  });

  it("a_patient_waits_and_enters_once_staff_joined", async () => {
    const waiting = makeCall({
      staff_joined_at: null,
      participants: [person(STAFF_CALLER, true, "invited"), person(PATIENT, false, "invited")],
    });
    const context = setup({ me: { id: PATIENT.id, isStaff: false }, calls: [waiting] });
    context.api.joinVideoCall.mockRejectedValueOnce(apiError(409, "video_call_waiting_for_staff"));

    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: false });
    await flush();

    let snapshot = context.store.getSnapshot();
    expect(snapshot.waitingForStaff).toBe(true);
    expect(snapshot.phase).toBe("prejoin");
    expect(snapshot.error).toBeNull();
    expect(context.api.joinVideoCall).toHaveBeenCalledTimes(1);
    // The microphone taken for the attempt is released while waiting.
    expect(context.rooms[0].disconnect).toHaveBeenCalled();

    context.server.calls.set("call-1", { ...waiting, staff_joined_at: "2026-12-13T10:01:00Z" });
    context.store.onRealtimeEvent("call-1");
    await flush();
    await flush();

    snapshot = context.store.getSnapshot();
    expect(context.api.joinVideoCall).toHaveBeenCalledTimes(2);
    expect(snapshot.phase).toBe("connected");
    expect(snapshot.waitingForStaff).toBe(false);
    expect(context.rooms[1].connect).toHaveBeenCalledWith("wss://gmed.test/livekit", "token-1");
    expect(context.rooms[1].setMicrophone).toHaveBeenCalledWith(true, undefined);
  });

  it("changing_the_view_never_disconnects", async () => {
    // Review Focus 4: the views come and go; the call goes on.
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);

    context.store.setView("expanded");
    expect(context.store.getSnapshot().view).toBe("expanded");
    context.store.setView("panel");
    context.server.active = [makeCall({ state: "active" })];
    await context.store.refresh();
    context.store.onRealtimeEvent("call-1");
    await flush();

    expect(room.disconnect).not.toHaveBeenCalled();
    expect(context.store.getSnapshot().phase).toBe("connected");
    expect(context.store.getSnapshot().view).toBe("panel");
  });

  it("an_open_call_is_offered_again_after_a_reload", async () => {
    // I was connected before the reload; the server has not seen me leave or has.
    const open = makeCall({
      state: "active",
      participants: [person(STAFF_CALLER, true, "present"), person(STAFF_ME, true, "left")],
    });
    const reloaded = setup({ active: [open], storage: memoryStorage({ [STORAGE_KEY]: "call-1" }) });
    await reloaded.store.refresh();
    expect(reloaded.store.getSnapshot().resumable?.id).toBe("call-1");
    expect(reloaded.store.getSnapshot().incoming).toEqual([]);

    // Still present on the server (another tab or a crash): offered too.
    const present = makeCall({
      state: "active",
      participants: [person(STAFF_CALLER, true, "present"), person(STAFF_ME, true, "present")],
    });
    const other = setup({ active: [present] });
    await other.store.refresh();
    expect(other.store.getSnapshot().resumable?.id).toBe("call-1");

    // A remembered call that has ended is forgotten.
    const storage = memoryStorage({ [STORAGE_KEY]: "call-1" });
    const gone = setup({ active: [], calls: [makeCall({ state: "ended", end_reason: "completed" })], storage });
    await gone.store.refresh();
    expect(gone.store.getSnapshot().resumable).toBeNull();
    expect(storage.values.has(STORAGE_KEY)).toBe(false);
  });

  it("leave_disconnects_and_tells_the_server", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    expect(context.storage.values.get(STORAGE_KEY)).toBe("call-1");

    const first = context.store.leave();
    const second = context.store.leave();
    await Promise.all([first, second]);
    await flush();

    expect(room.disconnect).toHaveBeenCalledTimes(1);
    expect(context.api.leaveVideoCall).toHaveBeenCalledTimes(1);
    expect(context.api.leaveVideoCall).toHaveBeenCalledWith("call-1");
    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.call).toBeNull();
    expect(snapshot.notice).toBeNull();
    expect(context.storage.values.has(STORAGE_KEY)).toBe(false);
  });

  it("reset_on_logout_disconnects", async () => {
    const context = setup({ active: [makeCall(), makeCall({ id: "call-9" })] });
    const room = await connected(context);
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);
    expect(context.store.getSnapshot().open.map((c) => c.id)).toEqual(expect.arrayContaining(["call-9"]));

    context.store.reset();
    await flush();

    expect(room.disconnect).toHaveBeenCalledTimes(1);
    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.call).toBeNull();
    expect(snapshot.incoming).toEqual([]);
    expect(snapshot.tiles).toEqual([]);
    expect(snapshot.resumable).toBeNull();
    expect(context.storage.values.has(STORAGE_KEY)).toBe(false);
    context.clock.advance(5 * 60_000);
    expect(context.markActivity).not.toHaveBeenCalled();
  });

  it("a_connected_call_marks_activity_every_minute", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);

    // Alone in an empty room: do not defeat idle lock.
    context.clock.advance(60_000);
    expect(context.markActivity).toHaveBeenCalledTimes(0);

    // Once a remote participant is connected, keep the session active every minute.
    room.emit({
      type: "tracks",
      tiles: [
        { key: "staff-1:camera", userId: STAFF_ME.id, isLocal: true, kind: "camera", micOn: true, camOn: true },
        { key: "staff-2:camera", userId: STAFF_CALLER.id, isLocal: false, kind: "camera", micOn: true, camOn: true },
      ],
    });
    context.clock.advance(60_000);
    expect(context.markActivity).toHaveBeenCalledTimes(1);
    context.clock.advance(60_000);
    expect(context.markActivity).toHaveBeenCalledTimes(2);

    await context.store.leave();
    context.clock.advance(180_000);
    expect(context.markActivity).toHaveBeenCalledTimes(2);
  });

  it("a_remote_screen_share_is_the_first_tile", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);

    room.emit({
      type: "tracks",
      tiles: [
        { key: "staff-1:camera", userId: STAFF_ME.id, isLocal: true, kind: "camera", micOn: true, camOn: true },
        { key: "staff-2:camera", userId: STAFF_CALLER.id, isLocal: false, kind: "camera", micOn: true, camOn: false },
        { key: "staff-2:screen", userId: STAFF_CALLER.id, isLocal: false, kind: "screen", micOn: true, camOn: true },
      ],
    });

    const tiles = context.store.getSnapshot().tiles;
    expect(tiles[0]).toMatchObject({ key: "staff-2:screen", kind: "screen", isLocal: false, name: "Anna Test" });
    expect(tiles.map((tile) => tile.key)).toEqual(["staff-2:screen", "staff-2:camera", "staff-1:camera"]);
    expect(tiles[2]).toMatchObject({ name: "Boris Test", role: "patient_manager", isLocal: true });
  });

  it("a_refused_camera_still_allows_microphone_only", async () => {
    const context = setup({
      active: [makeCall()],
      onRoom: (room) => room.setCamera.mockRejectedValue(new DOMException("denied", "NotAllowedError")),
    });
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: true, camDeviceId: "cam-1" });
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(context.rooms[0].setCamera).toHaveBeenCalledWith(true, "cam-1");
    expect(snapshot.phase).toBe("connected");
    expect(snapshot.micOn).toBe(true);
    expect(snapshot.camOn).toBe(false);
    expect(snapshot.error).toBeNull();
  });

  it("both refused devices keep the prejoin without a join", async () => {
    const context = setup({
      active: [makeCall()],
      onRoom: (room) => {
        room.setCamera.mockRejectedValue(new DOMException("denied", "NotAllowedError"));
        room.setMicrophone.mockRejectedValue(new DOMException("denied", "NotAllowedError"));
      },
    });
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: true });
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.error).toBe("device_denied");
    expect(snapshot.phase).toBe("prejoin");
    expect(context.api.joinVideoCall).not.toHaveBeenCalled();
  });

  it("entering with both off needs no device", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: false, cam: false });
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("connected");
    expect(snapshot.micOn).toBe(false);
    expect(snapshot.camOn).toBe(false);
    expect(context.rooms[0].setMicrophone).not.toHaveBeenCalledWith(true, expect.anything());
    expect(context.rooms[0].setCamera).not.toHaveBeenCalledWith(true, expect.anything());
  });

  it("a_decline_from_the_other_side_ends_with_a_named_notice", async () => {
    // I (Boris) call Petra and wait in the call; she declines.
    const mine = makeCall({
      initiator_user_id: STAFF_ME.id,
      staff_joined_at: null,
      participants: [person(STAFF_ME, true, "invited"), person(PATIENT, false, "invited")],
    });
    const context = setup({ active: [mine] });
    const room = await connected(context);

    context.server.active = [];
    context.server.calls.set("call-1", {
      ...mine,
      state: "ended",
      end_reason: "declined",
      ended_at: "2026-12-13T10:00:20Z",
      participants: [person(STAFF_ME, true, "left"), person(PATIENT, false, "declined")],
      can_end: false,
    });
    context.store.onRealtimeEvent("call-1");
    await flush();
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(room.disconnect).toHaveBeenCalledTimes(1);
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.call).toBeNull();
    expect(snapshot.notice).toEqual({ kind: "declined", name: "Petra Test" });
    expect(context.storage.values.has(STORAGE_KEY)).toBe(false);
    expect(context.api.leaveVideoCall).not.toHaveBeenCalled();
  });

  it("a dropped connection offers the open call again", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    context.server.active = [makeCall({ state: "active" })];

    room.emit({ type: "connection", state: "reconnecting" });
    expect(context.store.getSnapshot().phase).toBe("reconnecting");
    room.emit({ type: "connection", state: "disconnected", reason: "SIGNAL_CLOSE" });
    await flush();
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.resumable?.id).toBe("call-1");
    expect(snapshot.error).toBe("connect_failed");
    expect(snapshot.notice).toBeNull();
    expect(room.disconnect).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["video_call_busy", "busy"],
    ["video_call_already_connected", "leave_first"],
  ])("releases the preview without opening a second room for %s", async (code, expected) => {
    const context = setup({ active: [makeCall()] });
    context.api.joinVideoCall.mockRejectedValueOnce(apiError(409, code));
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: true });
    await flush();
    expect(context.store.getSnapshot()).toMatchObject({ phase: "idle", error: expected, call: null });
    expect(context.rooms[0].connect).not.toHaveBeenCalled();
    expect(context.rooms[0].disconnect).toHaveBeenCalledTimes(1);
  });

  it("allows the original caller to receive a new invitation from a colleague", async () => {
    const call = makeConference({ initiator_user_id: STAFF_ME.id, participants: [
      person(COLLEAGUE, true, "present", STAFF_ME.id),
      person(STAFF_ME, true, "invited", COLLEAGUE.id, joinedAgo(1)),
    ] });
    const context = setup({ active: [call] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((item) => item.id)).toEqual([call.id]);
    await context.store.openPrejoin(call.id);
    await context.store.leave();
    expect(context.api.declineVideoCall).toHaveBeenCalledWith(call.id);
  });

  it("a_full_room_is_reported_as_call_full", async () => {
    const context = setup({ active: [makeCall()] });
    context.api.joinVideoCall.mockRejectedValueOnce(apiError(409, "video_call_full"));
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: true });
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.error).toBe("call_full");
    expect(snapshot.phase).toBe("prejoin");
    expect(context.rooms[0].connect).not.toHaveBeenCalled();
    // Camera and microphone taken for the attempt are released.
    expect(context.rooms[0].disconnect).toHaveBeenCalledTimes(1);
  });

  it("devices_are_listed_for_the_prejoin_and_switchable_in_the_call", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.openPrejoin("call-1");
    await context.store.loadDevices();
    expect(context.store.getSnapshot().devices).toEqual({
      cameras: [
        { id: "cam-1", label: "Front camera" },
        { id: "cam-2", label: "USB camera" },
      ],
      microphones: [{ id: "mic-1", label: "Built-in microphone" }],
    });

    await context.store.enter({ mic: true, cam: true, micDeviceId: "mic-1", camDeviceId: "cam-1" });
    await flush();
    const room = context.rooms[0];
    expect(room.setMicrophone).toHaveBeenCalledWith(true, "mic-1");
    await context.store.switchDevice("camera", "cam-2");
    expect(room.switchDevice).toHaveBeenCalledWith("camera", "cam-2");

    // The camera turned on again uses the chosen device.
    await context.store.toggleCam();
    expect(context.store.getSnapshot().camOn).toBe(false);
    await context.store.toggleCam();
    expect(room.setCamera).toHaveBeenLastCalledWith(true, "cam-2");
    expect(context.store.getSnapshot().camOn).toBe(true);
  });

  it("blocked_audio_is_flagged_and_cleared_by_enable_audio", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);

    room.emit({ type: "audio", blocked: true });
    expect(context.store.getSnapshot().audioBlocked).toBe(true);

    await context.store.enableAudio();
    expect(room.startAudio).toHaveBeenCalledTimes(1);
    expect(context.store.getSnapshot().audioBlocked).toBe(false);
  });

  it("screen_sharing_is_off_where_the_browser_has_none", async () => {
    const context = setup({ active: [makeCall()], canShareScreen: false });
    expect(context.store.getSnapshot().canShareScreen).toBe(false);
    const room = await connected(context);

    await context.store.toggleScreenShare();
    expect(room.setScreenShare).not.toHaveBeenCalled();
    expect(context.store.getSnapshot().sharing).toBe(false);

    const desktop = setup({ active: [makeCall()], canShareScreen: true });
    expect(desktop.store.getSnapshot().canShareScreen).toBe(true);
    const desktopRoom = await connected(desktop);
    await desktop.store.toggleScreenShare();
    expect(desktopRoom.setScreenShare).toHaveBeenCalledWith(true);
    expect(desktop.store.getSnapshot().sharing).toBe(true);
  });

  it("a_late_refresh_does_not_bring_a_left_call_back", async () => {
    const context = setup({ active: [makeCall()] });
    await connected(context);
    const late = deferred<VideoCall[]>();
    context.api.fetchActiveVideoCalls.mockReturnValueOnce(late.promise);

    const refresh = context.store.refresh();
    await context.store.leave();
    // The server's answer from before the leave: I am still present.
    late.resolve([
      makeCall({
        state: "active",
        participants: [person(STAFF_CALLER, true, "present"), person(STAFF_ME, true, "present")],
      }),
    ]);
    await refresh;
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.call).toBeNull();
    expect(snapshot.resumable).toBeNull();
  });

  it("a_connect_that_finishes_after_leave_is_dropped", async () => {
    const connect = deferred<undefined>();
    const context = setup({ active: [makeCall()], onRoom: (room) => room.connect.mockReturnValueOnce(connect.promise) });
    await context.store.openPrejoin("call-1");
    const enter = context.store.enter({ mic: true, cam: false });
    await flush();
    expect(context.store.getSnapshot().phase).toBe("connecting");

    await context.store.leave();
    connect.resolve(undefined);
    await enter;
    await flush();

    expect(context.store.getSnapshot().phase).toBe("idle");
    expect(context.phases).not.toContain("connected");
    expect(context.rooms[0].disconnect).toHaveBeenCalled();
    expect(context.storage.values.has(STORAGE_KEY)).toBe(false);
  });

  it("a second enter while the first runs is ignored", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.openPrejoin("call-1");
    await Promise.all([context.store.enter({ mic: true, cam: true }), context.store.enter({ mic: true, cam: true })]);
    await flush();
    expect(context.rooms).toHaveLength(1);
    expect(context.api.joinVideoCall).toHaveBeenCalledTimes(1);
    expect(context.store.getSnapshot().phase).toBe("connected");
  });

  it("a_waiting_patient_enters_without_any_realtime_event", async () => {
    const waiting = makeCall({
      staff_joined_at: null,
      participants: [person(STAFF_CALLER, true, "invited"), person(PATIENT, false, "invited")],
    });
    const context = setup({ me: { id: PATIENT.id, isStaff: false }, calls: [waiting] });
    context.api.joinVideoCall.mockRejectedValueOnce(apiError(409, "video_call_waiting_for_staff"));
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: false });
    await flush();
    expect(context.store.getSnapshot().waitingForStaff).toBe(true);

    // Nobody joined yet: the 10 s re-check finds nothing and checks again later.
    context.clock.advance(10_000);
    await flush();
    expect(context.api.joinVideoCall).toHaveBeenCalledTimes(1);
    expect(context.store.getSnapshot().waitingForStaff).toBe(true);

    // Staff joined, but the realtime event never arrived.
    context.server.calls.set("call-1", { ...waiting, staff_joined_at: "2026-12-13T10:01:00Z" });
    context.clock.advance(10_000);
    await flush();
    await flush();

    expect(context.api.joinVideoCall).toHaveBeenCalledTimes(2);
    expect(context.store.getSnapshot().phase).toBe("connected");
    expect(context.store.getSnapshot().waitingForStaff).toBe(false);
    // Connected: no more re-checks.
    const reads = context.api.fetchVideoCall.mock.calls.length;
    context.clock.advance(30_000);
    await flush();
    expect(context.api.fetchVideoCall.mock.calls.length).toBe(reads);
  });

  it("a ring whose end event was lost leaves on the next re-check", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toHaveLength(1);

    context.server.active = [];
    context.clock.advance(10_000);
    await flush();
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("a failed re-enter after waiting does not keep waiting", async () => {
    const waiting = makeCall({
      staff_joined_at: null,
      participants: [person(STAFF_CALLER, true, "invited"), person(PATIENT, false, "invited")],
    });
    const context = setup({ me: { id: PATIENT.id, isStaff: false }, calls: [waiting] });
    context.api.joinVideoCall
      .mockRejectedValueOnce(apiError(409, "video_call_waiting_for_staff"))
      .mockRejectedValueOnce(apiError(500, "internal"));
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: false, cam: false });
    await flush();

    context.server.calls.set("call-1", { ...waiting, staff_joined_at: "2026-12-13T10:01:00Z" });
    context.store.onRealtimeEvent("call-1");
    await flush();
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(snapshot.error).toBe("connect_failed");
    expect(snapshot.waitingForStaff).toBe(false);
    expect(snapshot.phase).toBe("prejoin");

    // Later refreshes do not start another entry on their own.
    context.store.onRealtimeEvent("call-1");
    context.clock.advance(30_000);
    await flush();
    expect(context.store.getSnapshot().waitingForStaff).toBe(false);
    expect(context.api.joinVideoCall).toHaveBeenCalledTimes(2);
  });

  it("a_takeover_by_another_device_does_not_offer_to_resume", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    // The other device is in the call: the server shows me present.
    context.server.active = [
      makeCall({
        state: "active",
        participants: [person(STAFF_CALLER, true, "present"), person(STAFF_ME, true, "present")],
      }),
    ];

    room.emit({ type: "connection", state: "disconnected", reason: "taken_over" });
    await flush();
    await context.store.refresh();

    let snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.resumable).toBeNull();
    expect(snapshot.error).toBeNull();
    expect(snapshot.notice).toEqual({ kind: "ended" });
    expect(room.disconnect).toHaveBeenCalledTimes(1);
    expect(context.storage.values.has(STORAGE_KEY)).toBe(false);

    // Opening it again here is a new entry.
    await context.store.openPrejoin("call-1");
    expect(context.store.getSnapshot().phase).toBe("prejoin");

    // Removed by the server (access revoked): the same.
    const removed = setup({ active: [makeCall()] });
    const removedRoom = await connected(removed);
    removed.server.active = [makeCall({ state: "active" })];
    removedRoom.emit({ type: "connection", state: "disconnected", reason: "removed" });
    await flush();
    await removed.store.refresh();
    snapshot = removed.store.getSnapshot();
    expect(snapshot.resumable).toBeNull();
    expect(snapshot.notice).toEqual({ kind: "ended" });
  });

  it("a decline the server never heard rings again", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.refresh();
    context.api.declineVideoCall.mockRejectedValueOnce(apiError(503, "network"));
    await context.store.decline("call-1");
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["call-1"]);

    // Already in it elsewhere (409 not declinable): stays hidden.
    context.api.declineVideoCall.mockRejectedValueOnce(apiError(409, "video_call_not_declinable"));
    await context.store.decline("call-1");
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("cancelling_the_prejoin_of_an_incoming_call_declines_it", async () => {
    // Anna calls me; I answer, look at the pre-join and close it.
    const context = setup({ active: [makeCall()] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toHaveLength(1);
    await context.store.openPrejoin("call-1");
    expect(context.store.getSnapshot().phase).toBe("prejoin");

    // The server declines; the call ends for Anna.
    context.api.declineVideoCall.mockImplementationOnce(async () => {
      context.server.active = [];
    });
    await context.store.leave();
    await flush();

    expect(context.api.declineVideoCall).toHaveBeenCalledTimes(1);
    expect(context.api.declineVideoCall).toHaveBeenCalledWith("call-1");
    expect(context.api.leaveVideoCall).not.toHaveBeenCalled();
    expect(context.store.getSnapshot().phase).toBe("idle");
    expect(context.store.getSnapshot().incoming).toEqual([]);

    // A decline the server refuses (409) is not retried and does not ring again.
    const again = setup({ active: [makeCall({ id: "call-2" })] });
    await again.store.openPrejoin("call-2");
    again.api.declineVideoCall.mockRejectedValueOnce(apiError(409, "video_call_not_declinable"));
    await again.store.leave();
    await flush();
    again.clock.advance(30_000);
    await flush();
    expect(again.api.declineVideoCall).toHaveBeenCalledTimes(1);
    expect(again.store.getSnapshot().incoming).toEqual([]);

    // Leaving twice sends one decline.
    const twice = setup({ active: [makeCall({ id: "call-3" })] });
    await twice.store.openPrejoin("call-3");
    await Promise.all([twice.store.leave(), twice.store.leave()]);
    await flush();
    expect(twice.api.declineVideoCall).toHaveBeenCalledTimes(1);

    // Someone who was in the call, dropped and reopened the pre-join is not
    // declining it: nothing is sent.
    const back = setup({
      active: [
        makeCall({
          id: "call-4",
          state: "active",
          participants: [person(STAFF_CALLER, true, "present"), person(STAFF_ME, true, "left")],
        }),
      ],
    });
    await back.store.refresh();
    await back.store.openPrejoin("call-4");
    await back.store.leave();
    await flush();
    expect(back.api.declineVideoCall).not.toHaveBeenCalled();
    expect(back.api.leaveVideoCall).not.toHaveBeenCalled();

    // A cancel after the join was sent is a leave, not a decline.
    const entered = setup({ active: [makeCall({ id: "call-5" })] });
    await connected(entered, "call-5");
    await entered.store.leave();
    await flush();
    expect(entered.api.declineVideoCall).not.toHaveBeenCalled();
    expect(entered.api.leaveVideoCall).toHaveBeenCalledWith("call-5");
  });

  it("cancelling_my_own_unrung_call_tells_the_server", async () => {
    const mine = makeCall({
      initiator_user_id: STAFF_ME.id,
      staff_joined_at: null,
      participants: [person(STAFF_ME, true, "invited"), person(PATIENT, false, "invited")],
    });
    const context = setup({ active: [mine] });
    context.api.createVideoCall.mockResolvedValueOnce(mine);
    await context.store.startCall({ userIds: [PATIENT.id] });
    expect(context.store.getSnapshot().phase).toBe("prejoin");
    expect(context.store.getSnapshot().finished).toBe(0);

    // The server closes a never-rung call of its initiator at once (missed, no notices).
    const answer = deferred<void>();
    context.api.leaveVideoCall.mockReturnValueOnce(answer.promise);
    const leaving = context.store.leave();
    await flush();
    expect(context.store.getSnapshot().phase).toBe("idle");
    // «Последние звонки» re-reads only once the server heard it.
    expect(context.store.getSnapshot().finished).toBe(0);
    answer.resolve();
    await leaving;

    expect(context.api.leaveVideoCall).toHaveBeenCalledTimes(1);
    expect(context.api.leaveVideoCall).toHaveBeenCalledWith(mine.id);
    expect(context.api.declineVideoCall).not.toHaveBeenCalled();
    expect(context.api.endVideoCall).not.toHaveBeenCalled();
    expect(context.store.getSnapshot().finished).toBe(1);
  });

  it("a_refused_cancel_of_my_own_call_is_swallowed", async () => {
    const mine = makeCall({
      initiator_user_id: STAFF_ME.id,
      staff_joined_at: null,
      participants: [person(STAFF_ME, true, "invited"), person(PATIENT, false, "invited")],
    });
    const context = setup({ active: [mine] });
    context.api.createVideoCall.mockResolvedValueOnce(mine);
    await context.store.startCall({ userIds: [PATIENT.id] });
    context.api.leaveVideoCall.mockRejectedValueOnce(apiError(409, "video_call_ended"));
    await expect(context.store.leave()).resolves.toBeUndefined();
    expect(context.store.getSnapshot().phase).toBe("idle");
    expect(context.store.getSnapshot().error).toBeNull();
  });

  it("a_conference_invitee_rings_after_two_others_answered", async () => {
    // The call already runs (`active`); my own state is still `invited`.
    const context = setup({ active: [makeConference()] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-1"]);

    context.clock.advance(44_999);
    expect(context.store.getSnapshot().incoming).toHaveLength(1);
    context.clock.advance(1);
    expect(context.store.getSnapshot().incoming).toEqual([]);
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("the_ring_tone_follows_the_card_through_every_exit", async () => {
    const ring = { kind: "ring", key: "conf-1" };
    // Declined here.
    const declined = setup({ active: [makeConference()] });
    await declined.store.refresh();
    expect(callSoundFor(declined.store.getSnapshot())).toEqual(ring);
    await declined.store.decline("conf-1");
    expect(callSoundFor(declined.store.getSnapshot())).toBeNull();
    // The 45 s are over.
    const ignored = setup({ active: [makeConference()] });
    await ignored.store.refresh();
    ignored.clock.advance(45_000);
    expect(callSoundFor(ignored.store.getSnapshot())).toBeNull();
    // The call ended on the server.
    const ended = setup({ active: [makeConference()] });
    await ended.store.refresh();
    ended.server.active = [];
    await ended.store.refresh();
    expect(callSoundFor(ended.store.getSnapshot())).toBeNull();
    // A sign-out resets the tab.
    const reset = setup({ active: [makeConference()] });
    await reset.store.refresh();
    reset.store.reset();
    expect(callSoundFor(reset.store.getSnapshot())).toBeNull();
    // Answered: the pre-join is no ring and no ring-back.
    const answered = setup({ active: [makeConference()] });
    await answered.store.refresh();
    await answered.store.openPrejoin("conf-1");
    expect(callSoundFor(answered.store.getSnapshot())).toBeNull();
  });

  it("an_added_participant_rings_in_a_running_call", async () => {
    // Anna and Clara have talked for ten minutes; then Clara adds me.
    const running = makeCall({
      id: "conf-2",
      kind: "direct",
      state: "active",
      participants: [person(STAFF_CALLER, true, "present", STAFF_CALLER.id), person(COLLEAGUE, true, "present", STAFF_CALLER.id)],
    });
    const context = setup({ active: [] });
    await context.store.refresh();
    expect(context.store.getSnapshot().incoming).toEqual([]);

    context.clock.advance(10 * 60_000);
    context.server.active = [
      {
        ...running,
        kind: "group",
        participants: [...running.participants, person(STAFF_ME, true, "invited", COLLEAGUE.id)],
      },
    ];
    context.store.onRealtimeEvent("conf-2");
    await flush();
    expect(context.store.getSnapshot().incoming.map((call) => call.id)).toEqual(["conf-2"]);

    // The 45 s count from when it first rang here, not from the call's start.
    context.clock.advance(44_999);
    expect(context.store.getSnapshot().incoming).toHaveLength(1);
    context.clock.advance(1);
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("start_call_sends_every_invitee", async () => {
    const context = setup();
    context.api.createVideoCall.mockResolvedValueOnce(
      makeConference({ initiator_user_id: STAFF_ME.id, staff_joined_at: null }),
    );
    await context.store.startCall({ userIds: [STAFF_CALLER.id, COLLEAGUE.id, PATIENT.id], patientId: "p-1" });

    expect(context.api.createVideoCall).toHaveBeenCalledWith({
      userIds: [STAFF_CALLER.id, COLLEAGUE.id, PATIENT.id],
      patientId: "p-1",
    });
    expect(context.store.getSnapshot().phase).toBe("prejoin");
    expect(context.store.getSnapshot().call?.id).toBe("conf-1");
  });

  it("start_call_reusing_a_peer_initiated_direct_call_handles_and_claims_its_exact_ring_key", async () => {
    const invitedAt = joinedAgo(5);
    const peerDirect = makeCall({
      id: "call-reused",
      initiator_user_id: STAFF_CALLER.id,
      staff_joined_at: joinedAgo(5),
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id, invitedAt),
        person(STAFF_ME, true, "invited", STAFF_CALLER.id, invitedAt),
      ],
    });
    const server = fakeServer([peerDirect]);
    const tab = claimBus();
    const clock = manualClock();
    // Tab 2 already saw the incoming ring; Tab 1 has not refreshed /active yet.
    const first = setup({ server, clock, claim: tab() });
    const second = setup({ server, clock, claim: tab() });
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming.map((c) => c.id)).toEqual(["call-reused"]);

    server.api.createVideoCall.mockResolvedValueOnce(peerDirect);
    await first.store.startCall({ userIds: [STAFF_CALLER.id] });

    expect(first.store.getSnapshot().phase).toBe("prejoin");
    expect(first.store.getSnapshot().call?.id).toBe("call-reused");
    // Exact ringKey was broadcast so Tab 2 stops ringing immediately.
    expect(second.store.getSnapshot().incoming).toEqual([]);

    // Closing prejoin on Tab 1 even if the decline POST fails must not re-ring Tab 1 for this invitation.
    server.api.declineVideoCall.mockRejectedValueOnce(apiError(503, "network"));
    await first.store.leave();
    expect(first.store.getSnapshot().incoming).toEqual([]);

    // openPrejoin via fetchVideoCall (call not yet in active) also broadcasts the exact ringKey.
    const fetchedCall = makeCall({
      id: "call-fetched",
      initiator_user_id: STAFF_CALLER.id,
      staff_joined_at: joinedAgo(2),
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id, joinedAgo(2)),
        person(STAFF_ME, true, "invited", STAFF_CALLER.id, joinedAgo(2)),
      ],
    });
    server.calls.set("call-fetched", fetchedCall);
    await first.store.openPrejoin("call-fetched");
    server.active = [fetchedCall];
    await second.store.refresh();
    expect(second.store.getSnapshot().incoming).toEqual([]);
  });

  it("the_chat_call_still_starts_with_one_invitee", async () => {
    const mine = makeCall({
      initiator_user_id: STAFF_ME.id,
      staff_joined_at: null,
      participants: [person(STAFF_ME, true, "invited", STAFF_ME.id), person(PATIENT, false, "invited", STAFF_ME.id)],
    });
    const context = setup();
    context.api.createVideoCall.mockResolvedValueOnce(mine);
    await context.store.startCall({ userIds: [PATIENT.id], patientId: null });

    expect(context.api.createVideoCall).toHaveBeenCalledWith({ userIds: [PATIENT.id], patientId: null });
    const snapshot = context.store.getSnapshot();
    expect(snapshot.phase).toBe("prejoin");
    expect(snapshot.call?.kind).toBe("direct");
  });

  it("add_participant_rethrows_the_refusal", async () => {
    const context = setup({ active: [makeCall()] });
    await connected(context);
    const before = context.store.getSnapshot();
    const refusal = new ApiRequestError("You cannot call these people", {
      status: 403,
      code: "http_error",
      body: {
        error: "Forbidden",
        code: "video_call_invitees_not_allowed",
        message: "You cannot call these people",
        refused_user_ids: [PATIENT.id],
      },
    });
    context.api.addVideoCallParticipant.mockRejectedValueOnce(refusal);

    await expect(context.store.addParticipant({ userId: PATIENT.id, patientId: "p-1" })).rejects.toBe(refusal);
    expect(context.api.addVideoCallParticipant).toHaveBeenCalledWith("call-1", { userId: PATIENT.id, patientId: "p-1" });
    expect(context.store.getSnapshot()).toBe(before);
    expect(context.store.getSnapshot().phase).toBe("connected");
  });

  it("add_participant_shows_the_new_person_at_once", async () => {
    const context = setup({ active: [makeCall()] });
    await connected(context);
    const answer = makeCall({
      kind: "group",
      state: "active",
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "present", STAFF_CALLER.id),
        person(INTERPRETER, true, "invited", STAFF_ME.id),
      ],
    });
    context.api.addVideoCallParticipant.mockResolvedValueOnce(answer);

    await context.store.addParticipant({ userId: INTERPRETER.id });

    const snapshot = context.store.getSnapshot();
    expect(snapshot.call?.kind).toBe("group");
    expect(snapshot.call?.participants.map((p) => p.user_id)).toEqual([STAFF_CALLER.id, STAFF_ME.id, INTERPRETER.id]);
    expect(snapshot.phase).toBe("connected");
  });

  it("ring_again_shows_the_new_invitation_and_rethrows_a_refusal", async () => {
    const context = setup({ active: [makeCall()] });
    await connected(context);
    const answer = makeCall({
      kind: "group",
      state: "active",
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "present", STAFF_CALLER.id),
        person(INTERPRETER, true, "invited", STAFF_ME.id, "2026-12-13T10:05:00Z"),
      ],
    });
    context.api.ringVideoCallParticipant.mockResolvedValueOnce(answer);

    await context.store.ringAgain(INTERPRETER.id);
    expect(context.api.ringVideoCallParticipant).toHaveBeenCalledWith("call-1", INTERPRETER.id);
    const rung = context.store.getSnapshot().call?.participants.find((p) => p.user_id === INTERPRETER.id);
    expect(rung).toMatchObject({ state: "invited", invited_by: STAFF_ME.id, invited_at: "2026-12-13T10:05:00Z" });

    // A refusal comes back to the caller; the call stays as it was.
    const before = context.store.getSnapshot();
    context.api.ringVideoCallParticipant.mockRejectedValueOnce(apiError(409, "video_call_rung_recently"));
    await expect(context.store.ringAgain(INTERPRETER.id)).rejects.toMatchObject({ status: 409 });
    expect(context.store.getSnapshot()).toBe(before);

    // Not in a call: nothing is sent.
    await context.store.leave();
    context.api.ringVideoCallParticipant.mockClear();
    await context.store.ringAgain(INTERPRETER.id);
    expect(context.api.ringVideoCallParticipant).not.toHaveBeenCalled();
  });

  it("add_participant_and_ring_again_update_active_and_preserve_unrelated_incoming_from_inflight_refresh", async () => {
    const initial = makeCall({
      id: "call-1",
      state: "active",
      staff_joined_at: joinedAgo(10),
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id, joinedAgo(10)),
        person(STAFF_ME, true, "present", STAFF_CALLER.id, joinedAgo(10)),
      ],
    });
    const context = setup({ active: [initial] });
    await context.store.refresh();
    await connected(context, "call-1");

    // 1. In-flight refresh running while addParticipant resolves.
    const activeRefresh1 = deferred<VideoCall[]>();
    const detailRefresh1 = deferred<VideoCall>();
    context.api.fetchActiveVideoCalls.mockReturnValueOnce(activeRefresh1.promise);
    context.api.fetchVideoCall.mockReturnValueOnce(detailRefresh1.promise);
    const inFlight1 = context.store.refresh();

    const addedAnswer = makeCall({
      ...initial,
      kind: "group",
      participants: [...initial.participants, person(INTERPRETER, true, "invited", STAFF_ME.id, joinedAgo(1))],
    });
    context.api.addVideoCallParticipant.mockResolvedValueOnce(addedAnswer);
    await context.store.addParticipant({ userId: INTERPRETER.id });

    // `active` (`open`) updated in place immediately alongside `call`.
    expect(context.store.getSnapshot().call?.participants.map((p) => p.user_id)).toEqual([
      STAFF_CALLER.id,
      STAFF_ME.id,
      INTERPRETER.id,
    ]);
    expect(context.store.getSnapshot().open[0]?.participants.map((p) => p.user_id)).toEqual([
      STAFF_CALLER.id,
      STAFF_ME.id,
      INTERPRETER.id,
    ]);

    const unrelatedIncoming1 = makeCall({
      id: "call-incoming-1",
      staff_joined_at: joinedAgo(1),
      participants: [
        person(COLLEAGUE, true, "present", COLLEAGUE.id, joinedAgo(1)),
        person(STAFF_ME, true, "invited", COLLEAGUE.id, joinedAgo(1)),
      ],
    });
    activeRefresh1.resolve([initial, unrelatedIncoming1]);
    detailRefresh1.resolve(initial);
    await inFlight1;

    // Both the newer added participant AND the unrelated incoming call survive.
    expect(context.store.getSnapshot().call?.participants.map((p) => p.user_id)).toEqual([
      STAFF_CALLER.id,
      STAFF_ME.id,
      INTERPRETER.id,
    ]);
    expect(context.store.getSnapshot().open.find((c) => c.id === "call-1")?.participants.map((p) => p.user_id)).toEqual([
      STAFF_CALLER.id,
      STAFF_ME.id,
      INTERPRETER.id,
    ]);
    expect(context.store.getSnapshot().incoming).toEqual([]);
    expect(context.store.getSnapshot().open.map((c) => c.id)).toEqual(expect.arrayContaining(["call-incoming-1"]));

    // 2. In-flight refresh running while ringAgain resolves.
    const activeRefresh2 = deferred<VideoCall[]>();
    const detailRefresh2 = deferred<VideoCall>();
    context.api.fetchActiveVideoCalls.mockReturnValueOnce(activeRefresh2.promise);
    context.api.fetchVideoCall.mockReturnValueOnce(detailRefresh2.promise);
    const inFlight2 = context.store.refresh();

    const reRungAt = "2026-12-13T10:05:00Z";
    const rungAnswer = makeCall({
      ...addedAnswer,
      participants: [
        ...initial.participants,
        person(INTERPRETER, true, "invited", STAFF_ME.id, reRungAt),
      ],
    });
    context.api.ringVideoCallParticipant.mockResolvedValueOnce(rungAnswer);
    await context.store.ringAgain(INTERPRETER.id);

    const unrelatedIncoming2 = makeCall({
      id: "call-incoming-2",
      staff_joined_at: joinedAgo(0),
      participants: [
        person(COLLEAGUE, true, "present", COLLEAGUE.id, joinedAgo(0)),
        person(STAFF_ME, true, "invited", COLLEAGUE.id, joinedAgo(0)),
      ],
    });
    activeRefresh2.resolve([addedAnswer, unrelatedIncoming1, unrelatedIncoming2]);
    detailRefresh2.resolve(addedAnswer);
    await inFlight2;

    expect(
      context.store.getSnapshot().call?.participants.find((p) => p.user_id === INTERPRETER.id)?.invited_at,
    ).toBe(reRungAt);
    expect(
      context.store
        .getSnapshot()
        .open.find((c) => c.id === "call-1")
        ?.participants.find((p) => p.user_id === INTERPRETER.id)?.invited_at,
    ).toBe(reRungAt);
    expect(context.store.getSnapshot().incoming).toEqual([]);
    expect(context.store.getSnapshot().open.map((c) => c.id)).toEqual(expect.arrayContaining(["call-incoming-1", "call-incoming-2"]));
  });

  it("open_calls_are_in_the_snapshot", async () => {
    const running = makeConference({
      id: "conf-3",
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(COLLEAGUE, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "left", STAFF_CALLER.id),
      ],
    });
    const context = setup({ active: [running] });
    await context.store.refresh();
    expect(context.store.getSnapshot().open.map((call) => call.id)).toEqual(["conf-3"]);
  });

  it("a_call_no_staff_member_entered_is_not_in_open", async () => {
    // Created by Anna, she is still in the pre-join: «Присоединиться» must not be the first staff join.
    const notYet = makeConference({ id: "conf-4", state: "ringing", staff_joined_at: null });
    const running = makeConference({ id: "conf-5" });
    const context = setup({ active: [notYet, running] });
    await context.store.refresh();
    expect(context.store.getSnapshot().open.map((call) => call.id)).toEqual(["conf-5"]);
  });

  it("leaving_a_running_conference_offers_a_manual_return_without_ringing", async () => {
    const conference = makeConference({
      participants: [
        person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
        person(COLLEAGUE, true, "present", STAFF_CALLER.id),
        person(STAFF_ME, true, "invited", STAFF_CALLER.id),
      ],
    });
    const context = setup({ active: [conference] });
    await connected(context, "conf-1");
    // The others go on after my leave: the call still runs on the server.
    context.api.leaveVideoCall.mockImplementationOnce(async () => {
      context.server.active = [
        {
          ...conference,
          participants: [
            person(STAFF_CALLER, true, "present", STAFF_CALLER.id),
            person(COLLEAGUE, true, "present", STAFF_CALLER.id),
            person(STAFF_ME, true, "left", STAFF_CALLER.id),
          ],
        },
      ];
    });
    await context.store.leave();
    await flush();

    const snapshot = context.store.getSnapshot();
    expect(context.api.leaveVideoCall).toHaveBeenCalledWith("conf-1");
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.notice).toBeNull();
    expect(snapshot.incoming).toEqual([]);
    expect(snapshot.resumable?.id).toBe("conf-1");
    expect(snapshot.open.map((call) => call.id)).toEqual(["conf-1"]);
    await context.store.openPrejoin("conf-1");
    expect(context.store.getSnapshot().phase).toBe("prejoin");
  });

  it("the snapshot keeps its identity until something changes", async () => {
    const context = setup({ active: [makeCall()] });
    const before = context.store.getSnapshot();
    expect(context.store.getSnapshot()).toBe(before);
    await context.store.refresh();
    const after = context.store.getSnapshot();
    expect(after).not.toBe(before);
    expect(context.store.getSnapshot()).toBe(after);
  });

  it("openAppointmentCall puts a patient into waiting room until staff joins", async () => {
    const waitingAppointmentCall = makeCall({
      id: "apt-call-1",
      kind: "appointment",
      appointment_id: "apt-1",
      staff_joined_at: null,
      initiator_user_id: PATIENT.id,
      participants: [
        person(PATIENT, false, "invited", PATIENT.id),
        person(STAFF_CALLER, true, "invited", PATIENT.id),
      ],
    });
    const context = setup({
      me: { id: PATIENT.id, isStaff: false },
      calls: [waitingAppointmentCall],
    });
    context.api.openAppointmentCall.mockResolvedValueOnce(waitingAppointmentCall);

    await context.store.openAppointmentCall("apt-1");
    expect(context.api.openAppointmentCall).toHaveBeenCalledWith("apt-1");
    expect(context.store.getSnapshot().phase).toBe("prejoin");
    expect(context.store.getSnapshot().waitingForStaff).toBe(true);
    expect(context.store.getSnapshot().call?.appointment_id).toBe("apt-1");

    // Staff joins the appointment call -> realtime update clears waitingForStaff so patient can click Join.
    const joinedCall: VideoCall = {
      ...waitingAppointmentCall,
      staff_joined_at: "2026-12-13T10:01:00Z",
      participants: [
        person(PATIENT, false, "invited", PATIENT.id),
        person(STAFF_CALLER, true, "present", PATIENT.id),
      ],
    };
    context.server.calls.set("apt-call-1", joinedCall);
    context.server.active = [joinedCall];
    context.store.onRealtimeEvent("apt-call-1");
    await flush();
    await flush();

    expect(context.store.getSnapshot().phase).toBe("prejoin");
    expect(context.store.getSnapshot().waitingForStaff).toBe(false);
    expect(context.store.getSnapshot().incoming).toEqual([]);
  });

  it("a patient who closed an online appointment waiting room is still rung when staff joins", async () => {
    const waitingAppointmentCall = makeCall({
      id: "apt-call-2",
      kind: "appointment",
      appointment_id: "apt-2",
      staff_joined_at: null,
      initiator_user_id: PATIENT.id,
      participants: [
        person(PATIENT, false, "invited", PATIENT.id),
        person(STAFF_CALLER, true, "invited", PATIENT.id),
      ],
    });
    const context = setup({
      me: { id: PATIENT.id, isStaff: false },
      calls: [waitingAppointmentCall],
    });
    context.api.openAppointmentCall.mockResolvedValueOnce(waitingAppointmentCall);

    await context.store.openAppointmentCall("apt-2");
    expect(context.store.getSnapshot().waitingForStaff).toBe(true);

    // Closing the waiting room prejoin does not cancel or decline the appointment call.
    await context.store.leave();
    await flush();
    expect(context.api.leaveVideoCall).not.toHaveBeenCalled();
    expect(context.api.declineVideoCall).not.toHaveBeenCalled();
    expect(context.store.getSnapshot().phase).toBe("idle");

    // Staff later enters -> patient receives the incoming ring even though patient created the waiting room.
    const staffEntered: VideoCall = {
      ...waitingAppointmentCall,
      staff_joined_at: new Date(context.clock.now()).toISOString(),
      participants: [
        person(PATIENT, false, "invited", PATIENT.id),
        person(STAFF_CALLER, true, "present", PATIENT.id),
      ],
    };
    context.server.calls.set("apt-call-2", staffEntered);
    context.server.active = [staffEntered];
    await context.store.refresh();

    expect(context.store.getSnapshot().incoming.map((c) => c.id)).toEqual(["apt-call-2"]);
  });

  it("openAppointmentCall opens prejoin for staff and maps window/not_online errors", async () => {
    const context = setup({ me: { id: STAFF_ME.id, isStaff: true } });
    context.api.openAppointmentCall.mockRejectedValueOnce(apiError(409, "appointment_outside_window"));
    await context.store.openAppointmentCall("apt-early");
    expect(context.store.getSnapshot().phase).toBe("idle");
    expect(context.store.getSnapshot().error).toBe("appointment_outside_window");

    context.api.openAppointmentCall.mockRejectedValueOnce(apiError(422, "appointment_not_online"));
    await context.store.openAppointmentCall("apt-offline");
    expect(context.store.getSnapshot().error).toBe("appointment_not_online");

    const staffCall = makeCall({
      id: "apt-call-3",
      kind: "appointment",
      appointment_id: "apt-3",
      staff_joined_at: null,
      initiator_user_id: STAFF_ME.id,
    });
    context.api.openAppointmentCall.mockResolvedValueOnce(staffCall);
    await context.store.openAppointmentCall("apt-3");
    expect(context.store.getSnapshot().phase).toBe("prejoin");
    expect(context.store.getSnapshot().waitingForStaff).toBe(false);
    expect(context.store.getSnapshot().error).toBeNull();
  });

  it("startLeadCall opens prejoin for staff, maps no_portal_access error, and ignores non-staff", async () => {
    const patientContext = setup({ me: { id: PATIENT.id, isStaff: false } });
    await patientContext.store.startLeadCall("lead-1");
    expect(patientContext.api.createLeadVideoCall).not.toHaveBeenCalled();

    const context = setup({ me: { id: STAFF_ME.id, isStaff: true } });
    context.api.createLeadVideoCall.mockRejectedValueOnce(apiError(422, "video_call_lead_no_portal_access"));
    await context.store.startLeadCall("lead-no-login");
    expect(context.store.getSnapshot().phase).toBe("idle");
    expect(context.store.getSnapshot().error).toBe("lead_no_portal_access");

    const leadCall = makeCall({
      id: "lead-call-1",
      kind: "direct",
      lead_id: "lead-1",
      staff_joined_at: null,
      initiator_user_id: STAFF_ME.id,
    });
    context.api.createLeadVideoCall.mockResolvedValueOnce(leadCall);
    await context.store.startLeadCall("lead-1");
    expect(context.api.createLeadVideoCall).toHaveBeenCalledWith("lead-1");
    expect(context.store.getSnapshot().phase).toBe("prejoin");
    expect(context.store.getSnapshot().call?.lead_id).toBe("lead-1");
    expect(context.store.getSnapshot().error).toBeNull();
  });

  it("sets appointment_changed notice when an appointment call closes because the appointment changed", async () => {
    const aptCall = makeCall({
      id: "apt-call-live",
      kind: "appointment",
      appointment_id: "apt-live",
      state: "active",
    });
    const context = setup({ active: [aptCall], calls: [aptCall] });
    await connected(context, "apt-call-live");

    const closedCall: VideoCall = {
      ...aptCall,
      state: "ended",
      end_reason: "appointment_changed",
      ended_at: "2026-12-13T10:05:00Z",
    };
    context.server.active = [];
    context.server.calls.set("apt-call-live", closedCall);
    context.store.onRealtimeEvent("apt-call-live");
    await flush();
    await flush();

    expect(context.store.getSnapshot().phase).toBe("idle");
    expect(context.store.getSnapshot().notice).toEqual({ kind: "appointment_changed" });
  });
});

describe("two calls, devices and page leave", () => {
  const other = () => makeCall({ id: "call-2", initiator_user_id: COLLEAGUE.id,
    participants: [person(COLLEAGUE, true, "present"), person(STAFF_ME, true, "invited")] });

  it("a call rings during the camera check of another, and answering it declines the first", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.refresh();
    await context.store.openPrejoin("call-1");
    context.server.active = [makeCall(), other()];
    await context.store.refresh();
    expect(context.store.getSnapshot()).toMatchObject({ phase: "prejoin", call: { id: "call-1" }, incoming: [{ id: "call-2" }] });

    await context.store.openPrejoin("call-2");
    await flush();
    expect(context.store.getSnapshot()).toMatchObject({ phase: "prejoin", call: { id: "call-2" }, incoming: [] });
    expect(context.api.declineVideoCall.mock.calls).toEqual([["call-1"]]);
    expect(context.api.leaveVideoCall).not.toHaveBeenCalled();
  });

  it("dismissing the second call keeps the camera check", async () => {
    const context = setup({ active: [makeCall(), other()] });
    await context.store.refresh();
    await context.store.openPrejoin("call-1");
    await context.store.decline("call-2");
    expect(context.store.getSnapshot()).toMatchObject({ phase: "prejoin", call: { id: "call-1" }, incoming: [] });
    expect(context.api.declineVideoCall.mock.calls).toEqual([["call-2"]]);
  });

  it("nothing rings while entering, and it rings again when the entry fails", async () => {
    const opened = deferred<undefined>();
    const context = setup({
      active: [makeCall()],
      onRoom: (room) => room.setMicrophone.mockImplementation(() => opened.promise),
    });
    await context.store.openPrejoin("call-1");
    const entering = context.store.enter({ mic: true, cam: false });
    await flush();
    context.server.active = [makeCall(), other()];
    await context.store.refresh();
    expect(context.store.getSnapshot()).toMatchObject({ phase: "prejoin", incoming: [] });
    opened.reject(new DOMException("denied", "NotAllowedError"));
    await entering;
    expect(context.store.getSnapshot()).toMatchObject({ error: "device_denied", incoming: [{ id: "call-2" }] });
  });

  it("after a dropped call the camera check of another call is declined, not left", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    context.server.active = [makeCall({ state: "active" }), other()];
    room.emit({ type: "connection", state: "disconnected", reason: "SIGNAL_CLOSE" });
    await flush();
    await flush();
    await context.store.openPrejoin("call-2");
    await context.store.leave();
    expect(context.api.declineVideoCall.mock.calls).toEqual([["call-2"]]);
    expect(context.api.leaveVideoCall).not.toHaveBeenCalled();
  });

  it("shows the microphone and camera the room reports after joining", async () => {
    const context = setup({
      active: [makeCall()],
      onRoom: (room) => room.connect.mockImplementation(async () => {
        room.emit({ type: "local", micOn: false, camOn: true, sharing: false, cameraId: "cam-2" });
      }),
    });
    await connected(context);
    expect(context.store.getSnapshot()).toMatchObject({
      micOn: false, camOn: true, devicesInUse: { camera: "cam-2" }, notice: { kind: "device_denied" },
    });
  });

  it("a drop while connecting is no connected call", async () => {
    const context = setup({
      active: [makeCall()],
      onRoom: (room) => room.connect.mockImplementation(async () => {
        room.emit({ type: "connection", state: "disconnected", reason: "SIGNAL_CLOSE" });
      }),
    });
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: true, cam: true });
    expect(context.store.getSnapshot()).toMatchObject({ phase: "prejoin", error: "connect_failed", micOn: false });
    expect(context.rooms[0].disconnect).toHaveBeenCalledTimes(1);
  });

  it("a refused switch keeps the device in use and is said every time", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    await context.store.switchDevice("camera", "cam-1");
    expect(context.store.getSnapshot().devicesInUse?.camera).toBe("cam-1");
    room.switchDevice.mockRejectedValue(new DOMException("busy", "NotReadableError"));
    const notices = new Set<unknown>();
    for (let press = 0; press < 2; press += 1) {
      await context.store.switchDevice("camera", "cam-2");
      notices.add(context.store.getSnapshot().notice);
    }
    expect([...notices]).toEqual([{ kind: "device_denied" }, { kind: "device_denied" }]);
    expect(context.store.getSnapshot().devicesInUse?.camera).toBe("cam-1");
    await context.store.toggleCam();
    await context.store.toggleCam();
    expect(room.setCamera).toHaveBeenLastCalledWith(true, "cam-1");
  });

  it("says when the browser refuses the microphone during a call, not when it is switched off", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.openPrejoin("call-1");
    await context.store.enter({ mic: false, cam: false });
    expect(context.store.getSnapshot().notice).toBeNull();
    context.rooms[0].setMicrophone.mockRejectedValueOnce(new DOMException("denied", "NotAllowedError"));
    await context.store.toggleMic();
    expect(context.store.getSnapshot()).toMatchObject({ micOn: false, notice: { kind: "device_denied" } });
  });

  it("leaving the page hangs up here and a page brought back offers the call again", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    context.store.pageLeft();
    expect(room.disconnect).toHaveBeenCalledTimes(1);
    expect(context.store.getSnapshot()).toMatchObject({ phase: "idle", call: null, micOn: false, camOn: false });
    expect(context.api.leaveVideoCall).not.toHaveBeenCalled();
    context.server.active = [makeCall({ state: "active" })];
    await context.store.refresh();
    expect(context.store.getSnapshot().resumable?.id).toBe("call-1");
  });

  it("leaving the page keeps a camera check that has no room yet", async () => {
    const context = setup({ active: [makeCall()] });
    await context.store.openPrejoin("call-1");
    context.store.pageLeft();
    expect(context.store.getSnapshot().phase).toBe("prejoin");
  });

  it("the shown speaker changes only after somebody else really speaks", async () => {
    const context = setup({ active: [makeCall()] });
    const room = await connected(context);
    const speaker = () => context.store.getSnapshot().speakerId;
    room.emit({ type: "speakers", userIds: [STAFF_ME.id, "a"] });
    expect(speaker()).toBe("a");
    expect(context.store.getSnapshot().speakingIds).toEqual(["a", STAFF_ME.id]);
    room.emit({ type: "speakers", userIds: ["b"] });
    context.clock.advance(400);
    room.emit({ type: "speakers", userIds: ["a"] });
    context.clock.advance(2_000);
    expect(speaker()).toBe("a");
    room.emit({ type: "speakers", userIds: ["b"] });
    context.clock.advance(800);
    expect(speaker()).toBe("b");
    room.emit({ type: "speakers", userIds: [] });
    expect(speaker()).toBe("b");
  });

  it("warns five minutes before the server's four hours are over", async () => {
    const context = setup({ active: [makeCall({ created_at: new Date(1_000_000).toISOString() })] });
    await connected(context);
    context.clock.advance(4 * 60 * 60_000 - 5 * 60_000 - 1);
    expect(context.store.getSnapshot().notice).toBeNull();
    context.clock.advance(1);
    expect(context.store.getSnapshot().notice).toEqual({ kind: "ending_soon" });
  });
});

describe("errorCode", () => {
  it("reads the video routes' body code and the chat's own error code", () => {
    // Video routes: `{ error, code }` in the body.
    expect(errorCode(apiError(409, "video_call_busy"))).toBe("video_call_busy");
    // The chat's write check: 422 `{ error: "patient_context_required" }`, which `ApiRequestError.code` carries.
    const chat = new ApiRequestError("Select which patient this message belongs to", {
      status: 422,
      code: "patient_context_required",
      body: { error: "patient_context_required", message: "Select which patient this message belongs to" },
    });
    expect(errorCode(chat)).toBe("patient_context_required");
    expect(errorCode(null)).toBeNull();
  });
});
