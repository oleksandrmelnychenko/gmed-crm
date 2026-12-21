import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { reloadOnceForStaleChunk } from "@/lib/stale-chunk";
import type { VideoCallSnapshot, VideoCallStore } from "@/lib/video-call/call-store";

import { mountElement } from "./test-react-mount";
import { makeCall, makeSnapshot } from "./video-call-test-fixtures";
import { VideoCallProvider, useVideoCall, type VideoCallContextValue } from "./video-call-provider";

vi.mock("react", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react")>();
  const { wrapReactHooks } = await import("./test-react-mount");
  return wrapReactHooks(actual);
});

const authState = vi.hoisted(() => ({
  user: null as null | { id: string; role: string; portal_mode?: string | null; video_calls_enabled: boolean },
  loading: false,
}));

vi.mock("@/lib/auth", () => ({
  useAuth: () => authState,
}));

vi.mock("@/lib/realtime", () => ({
  useRealtimeSubscription: vi.fn(),
}));

vi.mock("@/lib/mobile/runtime", () => ({
  isNativeRuntime: () => false,
}));

const storeHarness = vi.hoisted(() => {
  let snap: VideoCallSnapshot = {
    phase: "idle",
    view: "panel",
    call: null,
    waitingForStaff: false,
    incoming: [],
    open: [],
    resumable: null,
    micOn: false,
    camOn: false,
    sharing: false,
    canShareScreen: false,
    audioBlocked: false,
    e2eeActive: false,
    recordingStatus: "idle",
    devices: { cameras: [], microphones: [] },
    tiles: [],
    connectedAt: null,
    error: null,
    notice: null,
    finished: 0,
  };
  const listeners = new Set<() => void>();
  const noop = () => Promise.resolve();
  const store: VideoCallStore = {
    getSnapshot: () => snap,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    refresh: vi.fn(noop),
    onRealtimeEvent: vi.fn(),
    startCall: vi.fn(noop),
    openAppointmentCall: vi.fn(noop),
    startLeadCall: vi.fn(noop),
    addParticipant: vi.fn(noop),
    ringAgain: vi.fn(noop),
    openPrejoin: vi.fn(noop),
    enter: vi.fn(noop),
    decline: vi.fn(noop),
    toggleMic: vi.fn(noop),
    toggleCam: vi.fn(noop),
    toggleScreenShare: vi.fn(noop),
    loadDevices: vi.fn(noop),
    switchDevice: vi.fn(noop),
    enableAudio: vi.fn(noop),
    setView: vi.fn(),
    requestRecording: vi.fn(noop),
    respondRecordingConsent: vi.fn(noop),
    stopRecording: vi.fn(noop),
    leave: vi.fn(noop),
    endForAll: vi.fn(noop),
    pageLeft: vi.fn(),
    reset: vi.fn(),
  };
  return {
    store,
    setSnapshot(next: VideoCallSnapshot) {
      snap = next;
      for (const listener of [...listeners]) listener();
    },
  };
});

vi.mock("@/lib/video-call/call-store", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/video-call/call-store")>();
  return {
    ...actual,
    createVideoCallStore: () => storeHarness.store,
  };
});

const soundMocks = vi.hoisted(() => {
  const instances: { play: ReturnType<typeof vi.fn>; unlock: ReturnType<typeof vi.fn>; armUnlock: ReturnType<typeof vi.fn>; dispose: ReturnType<typeof vi.fn> }[] = [];
  const createCallSounds = vi.fn(() => {
    const inst = {
      play: vi.fn(),
      unlock: vi.fn(),
      armUnlock: vi.fn(),
      dispose: vi.fn(),
    };
    instances.push(inst);
    return inst;
  });
  return { instances, createCallSounds };
});

vi.mock("@/lib/video-call/call-sounds", () => ({
  browserAudioFactory: () => null,
  browserLocalStorage: () => undefined,
  createCallSounds: soundMocks.createCallSounds,
}));

beforeEach(() => {
  authState.user = { id: "staff-1", role: "patient_manager", video_calls_enabled: true };
  authState.loading = false;
  storeHarness.setSnapshot(makeSnapshot({ phase: "idle", call: null, incoming: [], tiles: [] }));
  soundMocks.instances.length = 0;
  soundMocks.createCallSounds.mockClear();
  vi.stubGlobal("window", {
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("automatic updates during a call", () => {
  it("keeps the same call when a module fails after collapse, but still recovers when idle", () => {
    const reload = vi.fn();
    const setItem = vi.fn();
    Object.assign(window, {
      location: { pathname: "/patients", search: "", reload },
      sessionStorage: { getItem: () => null, setItem },
    });
    const root = mountElement(<VideoCallProvider><div /></VideoCallProvider>);
    const stale = new Error("Failed to fetch dynamically imported module: /assets/notification-panel-old.js");
    try {
      for (const phase of ["connecting", "connected", "reconnecting"] as const) {
        storeHarness.setSnapshot(makeSnapshot({ phase, view: "expanded" }));
        storeHarness.setSnapshot(makeSnapshot({ phase, view: "panel" }));
        expect(reloadOnceForStaleChunk(stale)).toBe(false);
      }
      expect(reload).not.toHaveBeenCalled();
      expect(setItem).not.toHaveBeenCalled();
      storeHarness.setSnapshot(makeSnapshot({ phase: "idle", call: null, tiles: [] }));
      expect(reloadOnceForStaleChunk(stale)).toBe(true);
      expect(reload).toHaveBeenCalledOnce();
    } finally {
      root.unmount();
    }
  });
});

describe("leaving the page", () => {
  it("hangs up on pagehide only and asks the server again when the page comes back", () => {
    const root = mountElement(<VideoCallProvider><div /></VideoCallProvider>);
    const added = vi.mocked(window.addEventListener).mock.calls as unknown as [string, (event: unknown) => void][];
    const fire = (name: string, event: unknown = {}) => {
      for (const [type, listener] of added) if (type === name) listener(event);
    };
    fire("beforeunload");
    expect(storeHarness.store.pageLeft).not.toHaveBeenCalled();
    fire("pagehide", { persisted: true });
    expect(storeHarness.store.pageLeft).toHaveBeenCalledOnce();
    vi.mocked(storeHarness.store.refresh).mockClear();
    fire("pageshow", { persisted: false });
    expect(storeHarness.store.refresh).not.toHaveBeenCalled();
    fire("pageshow", { persisted: true });
    expect(storeHarness.store.refresh).toHaveBeenCalledOnce();
    root.unmount();
  });

  it("re-reads the devices when one is plugged in during a call", () => {
    const media = { addEventListener: vi.fn(), removeEventListener: vi.fn() };
    vi.stubGlobal("navigator", { mediaDevices: media });
    const root = mountElement(<VideoCallProvider><div /></VideoCallProvider>);
    expect(media.addEventListener).not.toHaveBeenCalled();
    storeHarness.setSnapshot(makeSnapshot({ phase: "connected" }));
    expect(media.addEventListener).toHaveBeenCalledWith("devicechange", expect.any(Function));
    (media.addEventListener.mock.calls[0]![1] as () => void)();
    expect(storeHarness.store.loadDevices).toHaveBeenCalledOnce();
    root.unmount();
    expect(media.removeEventListener).toHaveBeenCalledOnce();
  });
});

describe("VideoCallProvider call sounds lifecycle", () => {
  it("loads_call_sounds_lazily_and_disposes_on_sign_out_and_unmount", async () => {
    const root = mountElement(
      <VideoCallProvider>
        <div />
      </VideoCallProvider>,
    );

    // Idle with no incoming calls: call-sounds is not loaded or created.
    await Promise.resolve();
    expect(soundMocks.createCallSounds).not.toHaveBeenCalled();

    // Incoming ring arrives -> lazily imports call-sounds and plays ringtone.
    storeHarness.setSnapshot(makeSnapshot({ phase: "idle", call: null, incoming: [makeCall({ id: "ring-1" })], tiles: [] }));
    await vi.waitFor(() => {
      expect(soundMocks.createCallSounds).toHaveBeenCalledTimes(1);
      expect(soundMocks.instances[0]!.play).toHaveBeenCalledWith({ kind: "ring", key: "ring-1" });
    });

    // Sign-out (enabled flips to false) disposes call sounds (closing AudioContext).
    authState.user = null;
    root.rerender(
      <VideoCallProvider>
        <div />
      </VideoCallProvider>,
    );
    expect(soundMocks.instances[0]!.dispose).toHaveBeenCalledTimes(1);

    // Sign back in with an incoming ring, then unmount provider -> disposes again.
    authState.user = { id: "staff-1", role: "patient_manager", video_calls_enabled: true };
    storeHarness.setSnapshot(makeSnapshot({ phase: "idle", call: null, incoming: [makeCall({ id: "ring-2" })], tiles: [] }));
    root.rerender(
      <VideoCallProvider>
        <div />
      </VideoCallProvider>,
    );
    await vi.waitFor(() => {
      expect(soundMocks.createCallSounds).toHaveBeenCalledTimes(2);
      expect(soundMocks.instances[1]!.play).toHaveBeenCalledWith({ kind: "ring", key: "ring-2" });
    });

    root.unmount();
    expect(soundMocks.instances[1]!.dispose).toHaveBeenCalledTimes(1);
  });

  it("enables_video_calls_for_lead_cabinet_and_exposes_appointment_and_lead_call_helpers", async () => {
    authState.user = {
      id: "lead-portal-1",
      role: "patient",
      portal_mode: "lead",
      video_calls_enabled: true,
    };
    let observed: VideoCallContextValue | null = null;
    function Probe() {
      observed = useVideoCall();
      return null;
    }

    const root = mountElement(
      <VideoCallProvider>
        <Probe />
      </VideoCallProvider>,
    );

    expect(observed!.enabled).toBe(true);
    expect(observed!.isStaff).toBe(false);
    await observed!.openAppointmentCall("apt-42");
    expect(storeHarness.store.openAppointmentCall).toHaveBeenCalledWith("apt-42");
    await observed!.startLeadCall("lead-99");
    expect(storeHarness.store.startLeadCall).toHaveBeenCalledWith("lead-99");
    root.unmount();
  });
});
