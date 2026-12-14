import {
  createContext,
  use,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { markUserActivity } from "@/lib/idle-logout";
import { isNativeRuntime } from "@/lib/mobile/runtime";
import { usePortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import * as videoCallApi from "@/lib/video-call/api";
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
import { videoCallStaffTexts, videoCallTexts, type VideoCallLang } from "@/lib/video-call/texts";
import { callResetNeeded, type CallScreen } from "@/lib/video-call/view-model";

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
  addParticipant: done,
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
  leave: done,
  endForAll: done,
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
  const enabled =
    Boolean(user?.video_calls_enabled) && !isNativeRuntime() && !isLeadPortalUser(user);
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

  // Sign-in, account change and sign-out. Never while the session is still
  // being restored: `reset()` forgets the call a reload may return to.
  const previousUserRef = useRef<string | null>(null);
  const previousEnabledRef = useRef(false);
  useEffect(() => {
    if (loading || !store) return;
    const previous = previousUserRef.current;
    previousUserRef.current = userId;
    const resetCall = callResetNeeded({ previousUserId: previous, userId, wasEnabled: previousEnabledRef.current, enabled });
    previousEnabledRef.current = enabled;
    applySignedInUser(resetCall, userId && enabled ? { id: userId, isStaff } : null);
  }, [enabled, isStaff, loading, store, userId]);

  useRealtimeSubscription(VIDEO_CALL_EVENTS, (event) => {
    if (enabled && holder?.me) holder.store.onRealtimeEvent(event.entity_id);
  });
  useRealtimeSubscription(REALTIME_CONNECTED_EVENTS, () => {
    if (enabled && holder?.me) void holder.store.refresh();
  });

  const attach = useCallback<Attach>(
    (trackKey, element) => shared?.room?.attach(trackKey, element) ?? noDetach,
    [],
  );

  const value = useMemo<VideoCallContextValue>(
    () =>
      enabled && store
        ? { snapshot: live, actions: store, enabled: true, attach, meId: userId, isStaff }
        : DISABLED,
    [attach, enabled, isStaff, live, store, userId],
  );

  return <VideoCallContext.Provider value={value}>{children}</VideoCallContext.Provider>;
}

/** The call of this tab; an idle, disabled call outside the provider or when video is off. */
export function useVideoCall(): VideoCallContextValue {
  return use(VideoCallContext);
}

/** The language of the call's words: the console's ru/de, the portal's de/ru/en/es. */
function useVideoCallLang(portal: boolean): VideoCallLang {
  const { lang } = useLang();
  const { portalLang } = usePortalLang();
  return portal ? portalLang : lang;
}

/** Props for the call views, or `null` while video calls are off. */
export function useCallScreen(): CallScreen | null {
  const call = useVideoCall();
  // Only a patient login is not staff; the lead cabinet never has calls.
  const portal = call.enabled && !call.isStaff;
  const lang = useVideoCallLang(portal);
  return useMemo(
    () =>
      call.enabled
        ? {
            snapshot: call.snapshot,
            actions: call.actions,
            texts: videoCallTexts(lang),
            staffTexts: portal ? null : videoCallStaffTexts(lang === "ru" ? "ru" : "de"),
            lang,
            portal,
            meId: call.meId,
            isStaff: call.isStaff,
            attach: call.attach,
          }
        : null,
    [call, lang, portal],
  );
}

/** The current time, ticking every second while `running`. */
export function useCallClock(running: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return undefined;
    const tick = () => setNow(Date.now());
    tick();
    const handle = window.setInterval(tick, 1_000);
    return () => window.clearInterval(handle);
  }, [running]);
  return now;
}
