import { vi } from "vitest";

import type { VideoCall } from "@/lib/video-call/api";
import type { CallTile, VideoCallSnapshot, VideoCallStore } from "@/lib/video-call/call-store";
import { videoCallStaffTexts, videoCallTexts, type VideoCallLang } from "@/lib/video-call/texts";
import type { CallScreen } from "@/lib/video-call/view-model";

/** Synthetic people only. */
export const ME = "u-staff-1";
export const PEER = "u-patient-1";

export function makeCall(overrides: Partial<VideoCall> = {}): VideoCall {
  return {
    id: "call-1",
    kind: "direct",
    state: "active",
    end_reason: null,
    created_at: "2026-12-13T10:00:00Z",
    staff_joined_at: "2026-12-13T10:00:05Z",
    ended_at: null,
    patient_id: "p-1",
    initiator_user_id: ME,
    participants: [
      { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
      { user_id: PEER, name: "Probe Patientin", role: "patient", is_staff: false, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
    ],
    can_end: false,
    ...overrides,
  };
}

export function makeTile(overrides: Partial<CallTile> = {}): CallTile {
  return {
    key: `${PEER}:camera`,
    userId: PEER,
    name: "Probe Patientin",
    role: "patient",
    isLocal: false,
    kind: "camera",
    micOn: true,
    camOn: true,
    ...overrides,
  };
}

export function makeSnapshot(overrides: Partial<VideoCallSnapshot> = {}): VideoCallSnapshot {
  return {
    phase: "connected",
    view: "panel",
    call: makeCall(),
    waitingForStaff: false,
    incoming: [],
    open: [],
    resumable: null,
    micOn: true,
    camOn: true,
    sharing: false,
    canShareScreen: true,
    audioBlocked: false,
    e2eeActive: true,
    recordingStatus: "idle",
    devices: { cameras: [], microphones: [] },
    tiles: [makeTile(), makeTile({ key: `${ME}:camera`, userId: ME, name: "Testa Muster", role: "patient_manager", isLocal: true })],
    connectedAt: 1_000,
    error: null,
    notice: null,
    finished: 0,
    ...overrides,
  };
}

export function makeActions(): VideoCallStore {
  const done = () => Promise.resolve();
  return {
    getSnapshot: vi.fn(() => makeSnapshot()),
    subscribe: vi.fn(() => () => undefined),
    refresh: vi.fn(done),
    onRealtimeEvent: vi.fn(),
    startCall: vi.fn(done),
    openAppointmentCall: vi.fn(done),
    startLeadCall: vi.fn(done),
    addParticipant: vi.fn(done),
    ringAgain: vi.fn(done),
    openPrejoin: vi.fn(done),
    enter: vi.fn(done),
    decline: vi.fn(done),
    toggleMic: vi.fn(done),
    toggleCam: vi.fn(done),
    toggleScreenShare: vi.fn(done),
    loadDevices: vi.fn(done),
    switchDevice: vi.fn(done),
    enableAudio: vi.fn(done),
    setView: vi.fn(),
    requestRecording: vi.fn(done),
    respondRecordingConsent: vi.fn(done),
    stopRecording: vi.fn(done),
    leave: vi.fn(done),
    endForAll: vi.fn(done),
    pageLeft: vi.fn(),
    reset: vi.fn(),
  };
}

export function makeScreen(
  snapshot: Partial<VideoCallSnapshot> = {},
  options: { lang?: VideoCallLang; portal?: boolean; canChat?: boolean; isStaff?: boolean; meId?: string } = {},
): CallScreen {
  const lang = options.lang ?? "ru";
  const portal = options.portal ?? false;
  return {
    snapshot: makeSnapshot(snapshot),
    actions: makeActions(),
    texts: videoCallTexts(lang),
    staffTexts: portal ? null : videoCallStaffTexts(lang === "ru" ? "ru" : "de"),
    lang,
    portal,
    meId: options.meId ?? ME,
    isStaff: options.isStaff ?? true,
    canChat: options.canChat ?? true,
    notesOpen: false,
    toggleNotes: vi.fn(),
    attach: () => () => undefined,
  };
}

/** The accessible names of every button in the markup. */
export function buttonNames(html: string): string[] {
  return [...html.matchAll(/<button\b[^>]*?aria-label="([^"]*)"/g)].map((match) => decode(match[1] ?? ""));
}

function decode(value: string): string {
  return value.replace(/&amp;/g, "&").replace(/&quot;/g, '"').replace(/&#x27;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">");
}
