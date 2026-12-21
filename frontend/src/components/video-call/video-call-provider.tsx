import {
  createContext,
  use,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { useAuth } from "@/lib/auth";
import { markUserActivity } from "@/lib/idle-logout";
import { isNativeRuntime } from "@/lib/mobile/runtime";
import { useRealtimeSubscription } from "@/lib/realtime";
import { blockStaleChunkReloadWhile } from "@/lib/stale-chunk";
import * as videoCallApi from "@/lib/video-call/api";
import { callSoundFor, type CallSound } from "@/lib/video-call/call-sound-decision";
import type { CallSounds } from "@/lib/video-call/call-sounds";
import {
  createVideoCallStore,
  type VideoCallSnapshot,
  type VideoCallStore,
} from "@/lib/video-call/call-store";
import {
  canShareScreen,
  createLivekitRoom,
  listCallDevices,
  type CallRoom,
} from "@/lib/video-call/livekit-room";
import { createTabClaim } from "@/lib/video-call/tab-claim";
import { holdScreenAwake } from "@/lib/video-call/wake-lock";

/**
 * The one call store of the app. It lives at the root, outside every page and
 * outside the route error boundary, so moving between sections never ends a
 * call. Nothing here ends a call on its own: the only automatic `reset()` is
 * the reaction to the sign-out.
 */

type Attach = (trackKey: string, element: HTMLMediaElement) => () => void;

export interface VideoCallContextValue {
  snapshot: VideoCallSnapshot;
  actions: VideoCallStore;
  enabled: boolean;
  /** Binds a tile's video (the room is private to the store). */
  attach: Attach;
  meId: string | null;
  isStaff: boolean;
  openAppointmentCall: (appointmentId: string) => Promise<void>;
  startLeadCall: (leadId: string) => Promise<void>;
}

const VIDEO_CALL_EVENTS = ["video_call.ringing", "video_call.updated", "video_call.ended"] as const;
/** Every realtime handshake, also after a dropped connection: re-read what may have been missed. */
const REALTIME_CONNECTED_EVENTS = ["realtime.connected"] as const;

const IDLE_SNAPSHOT: VideoCallSnapshot = {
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

const done = () => Promise.resolve();
const NOOP_ACTIONS: VideoCallStore = {
  getSnapshot: () => IDLE_SNAPSHOT,
  subscribe: () => () => undefined,
  refresh: done,
  onRealtimeEvent: () => undefined,
  startCall: done,
  openAppointmentCall: done,
  startLeadCall: done,
  addParticipant: done,
  ringAgain: done,
  openPrejoin: done,
  enter: done,
  decline: done,
  toggleMic: done,
  toggleCam: done,
  toggleScreenShare: done,
  loadDevices: done,
  switchDevice: done,
  enableAudio: done,
  setView: () => undefined,
  requestRecording: done,
  respondRecordingConsent: done,
  stopRecording: done,
  leave: done,
  endForAll: done,
  pageLeft: () => undefined,
  reset: () => undefined,
};

const noDetach = () => undefined;
const NOOP_ATTACH: Attach = () => noDetach;

const DISABLED: VideoCallContextValue = {
  snapshot: IDLE_SNAPSHOT,
  actions: NOOP_ACTIONS,
  enabled: false,
  attach: NOOP_ATTACH,
  meId: null,
  isStaff: false,
  openAppointmentCall: done,
  startLeadCall: done,
};

const VideoCallContext = createContext<VideoCallContextValue>(DISABLED);

type Me = { id: string; isStaff: boolean };

/** The app's single store, created on the first enabled render (no channel, timer or request before). */
let shared: { store: VideoCallStore; me: Me | null; room: CallRoom | null } | null = null;

function sharedStore(): NonNullable<typeof shared> {
  if (shared) return shared;
  const holder: { store: VideoCallStore | null; me: Me | null; room: CallRoom | null } = {
    store: null,
    me: null,
    room: null,
  };
  holder.store = createVideoCallStore({
    api: videoCallApi,
    createRoom: async () => {
      const room = await createLivekitRoom();
      holder.room = room;
      return room;
    },
    now: () => Date.now(),
    setTimer: (fn, ms) => window.setTimeout(fn, ms),
    clearTimer: (handle) => window.clearTimeout(handle as number),
    claim: createTabClaim(),
    markActivity: () => markUserActivity(),
    me: () => holder.me,
    listCallDevices,
    canShareScreen,
    storage: safeSessionStorage(),
    serverUrl: () => videoCallApi.livekitUrl(window.location),
  });
  shared = holder as NonNullable<typeof shared>;
  return shared;
}

/**
 * The signed-in person changed: a sign-out (or another account) resets the
 * call, a sign-in reads the server once. Video calls switched off for the
 * same person (`video_calls_enabled` true → false) reset it too: the UI is
 * gone then, and a call left running would keep the microphone live.
 */
function applySignedInUser(resetCall: boolean, me: Me | null) {
  if (!shared) return;
  if (resetCall) {
    shared.me = null;
    shared.store.reset();
  }
  shared.me = me;
  if (me) void shared.store.refresh();
}

function safeSessionStorage(): Storage | undefined {
  try {
    return window.sessionStorage;
  } catch {
    return undefined;
  }
}

function subscribeNothing() {
  return () => undefined;
}

export function VideoCallProvider({ children }: { children: ReactNode }) {
  const { user, loading } = useAuth();
  const enabled = Boolean(user?.video_calls_enabled) && !isNativeRuntime();
  // Created once, on the first enabled render; kept for a later sign-in.
  const holder = enabled ? sharedStore() : shared;
  const store = holder?.store ?? null;
  const userId = user?.id ?? null;
  const isStaff = Boolean(user && user.role !== "patient");

  const live = useSyncExternalStore(
    store ? store.subscribe : subscribeNothing,
    store ? store.getSnapshot : () => IDLE_SNAPSHOT,
    () => IDLE_SNAPSHOT,
  );

  // A deploy may retire a lazy chunk while the room is still live. An automatic
  // reload would disconnect the media, even with the call collapsed in the header.
  useEffect(() => {
    if (!store || !enabled) return;
    return blockStaleChunkReloadWhile(
      () => store.getSnapshot().phase !== "idle" || Boolean(store.hasUnsavedRecording?.()),
    );
  }, [enabled, store]);

  // A recording lives in this page until the server has it, also after the hang-up.
  useEffect(() => {
    if (!store || !enabled) return;
    const warn = (event: BeforeUnloadEvent) => {
      if (!store.hasUnsavedRecording?.()) return;
      event.preventDefault();
      event.returnValue = true;
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [enabled, store]);

  // Leaving the page hangs up here (`pagehide`, never `beforeunload`: that one
  // also fires when the person then stays). Back from the browser's page cache
  // the call is over in this tab and the server says whether it can be resumed.
  useEffect(() => {
    if (!store || !enabled) return;
    const onPageHide = () => store.pageLeft();
    const onPageShow = (event: PageTransitionEvent) => {
      if (event.persisted) void store.refresh();
    };
    window.addEventListener("pagehide", onPageHide);
    window.addEventListener("pageshow", onPageShow);
    return () => {
      window.removeEventListener("pagehide", onPageHide);
      window.removeEventListener("pageshow", onPageShow);
    };
  }, [enabled, store]);

  // A headset or camera plugged in or out during a call flow: the lists follow.
  const callOpen = enabled && live.phase !== "idle";
  useEffect(() => {
    const media = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
    if (!store || !callOpen || !media?.addEventListener) return;
    const onDeviceChange = () => void store.loadDevices();
    media.addEventListener("devicechange", onDeviceChange);
    return () => media.removeEventListener("devicechange", onDeviceChange);
  }, [callOpen, store]);

  const talking = enabled && (live.phase === "connected" || live.phase === "reconnecting");
  useEffect(() => (talking ? holdScreenAwake() : undefined), [talking]);

  // Sign-in, account change and sign-out. Never while the session is still
  // being restored: `reset()` forgets the call a reload may return to.
  const previousUserRef = useRef<string | null>(null);
  const previousEnabledRef = useRef(false);
  useEffect(() => {
    if (loading || !store) return;
    const previous = previousUserRef.current;
    previousUserRef.current = userId;
    const wasEnabled = previousEnabledRef.current;
    previousEnabledRef.current = enabled;
    const resetCall =
      Boolean(previous && previous !== userId) || (wasEnabled && !enabled && previous === userId);
    applySignedInUser(resetCall, userId && enabled ? { id: userId, isStaff } : null);
  }, [enabled, isStaff, loading, store, userId]);

  useRealtimeSubscription(VIDEO_CALL_EVENTS, (event) => {
    if (enabled && holder?.me) holder.store.onRealtimeEvent(event.entity_id);
  });
  useRealtimeSubscription(REALTIME_CONNECTED_EVENTS, () => {
    if (enabled && holder?.me) void holder.store.refresh();
  });

  // The ring tone and the ring-back; lazy-loaded only when enabled and a sound
  // or active call flow needs audio, and disposed on sign-out or unmount.
  const sound = enabled ? callSoundFor(live) : null;
  const soundKind = sound?.kind ?? null;
  const soundKey = sound?.key ?? null;
  const inCallFlow = enabled && live.phase !== "idle";
  const soundsRef = useRef<CallSounds | null>(null);
  const soundsPromiseRef = useRef<Promise<CallSounds | null> | null>(null);
  const desiredSoundRef = useRef<CallSound | null>(null);
  const loadSoundsRef = useRef<(() => Promise<CallSounds | null>) | null>(null);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    loadSoundsRef.current = () => {
      if (soundsRef.current) return Promise.resolve(soundsRef.current);
      if (!soundsPromiseRef.current) {
        soundsPromiseRef.current = import("@/lib/video-call/call-sounds")
          .then(({ browserAudioFactory, browserLocalStorage, createCallSounds }) => {
            if (cancelled) return null;
            const created = createCallSounds({
              audio: browserAudioFactory,
              setTimer: (fn, ms) => window.setTimeout(fn, ms),
              clearTimer: (handle) => window.clearTimeout(handle as number),
              now: () => Date.now(),
              storage: browserLocalStorage(),
              target: window,
            });
            soundsRef.current = created;
            return created;
          })
          .catch(() => {
            soundsPromiseRef.current = null;
            return null;
          });
      }
      return soundsPromiseRef.current;
    };
    return () => {
      cancelled = true;
      loadSoundsRef.current = null;
      soundsPromiseRef.current = null;
      soundsRef.current?.dispose();
      soundsRef.current = null;
    };
  }, [enabled]);

  useEffect(() => {
    const next: CallSound | null = enabled && soundKind && soundKey ? { kind: soundKind, key: soundKey } : null;
    desiredSoundRef.current = next;
    if (!enabled) return;
    if (soundsRef.current) {
      soundsRef.current.play(next);
      if (!next && inCallFlow) soundsRef.current.armUnlock();
      return;
    }
    if (!next && !inCallFlow) return;
    void loadSoundsRef.current?.().then((instance) => {
      if (!instance || soundsRef.current !== instance) return;
      instance.play(desiredSoundRef.current);
      if (!desiredSoundRef.current) instance.armUnlock();
    });
  }, [enabled, inCallFlow, soundKind, soundKey]);

  const attach = useCallback<Attach>(
    (trackKey, element) => shared?.room?.attach(trackKey, element) ?? noDetach,
    [],
  );

  const openAppointmentCall = useCallback(
    (appointmentId: string) => (enabled && store ? store.openAppointmentCall(appointmentId) : done()),
    [enabled, store],
  );
  const startLeadCall = useCallback(
    (leadId: string) => (enabled && store ? store.startLeadCall(leadId) : done()),
    [enabled, store],
  );

  const value = useMemo<VideoCallContextValue>(
    () =>
      enabled && store
        ? {
            snapshot: live,
            actions: store,
            enabled: true,
            attach,
            meId: userId,
            isStaff,
            openAppointmentCall,
            startLeadCall,
          }
        : DISABLED,
    [attach, enabled, isStaff, live, openAppointmentCall, startLeadCall, store, userId],
  );

  return <VideoCallContext.Provider value={value}>{children}</VideoCallContext.Provider>;
}

/** The call of this tab; an idle, disabled call outside the provider or when video is off. */
export function useVideoCall(): VideoCallContextValue {
  return use(VideoCallContext);
}
