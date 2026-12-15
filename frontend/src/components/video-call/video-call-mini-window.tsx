import { Maximize2, PhoneOff, Volume2 } from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";

import { Button } from "@/components/ui/button";
import {
  MINI_WINDOW_DRAG_THRESHOLD,
  clampMiniWindowPosition,
  readMiniWindowPosition,
  storeMiniWindowPosition,
  type MiniWindowPosition,
} from "@/lib/video-call/mini-window-position";
import { isInCall, otherPartyLabel, type CallScreen } from "@/lib/video-call/view-model";

import { TrackView } from "./track-view";
import { useCallScreen } from "./use-call-screen";

type Drag = { pointerId: number; startX: number; startY: number; originX: number; originY: number; moved: boolean };

function viewportSize() {
  return { width: window.innerWidth, height: window.innerHeight };
}

/**
 * Pointer drag (mouse, touch, pen) by the window's body, clamped inside the
 * viewport and kept for the session. A press that starts on a button never
 * drags, and a drag never ends in a button's click.
 */
function useMiniWindowDrag() {
  const [position, setPosition] = useState<MiniWindowPosition | null>(() => readMiniWindowPosition());
  const [viewport, setViewport] = useState(() => (typeof window === "undefined" ? null : viewportSize()));
  const drag = useRef<Drag | null>(null);
  const latest = useRef<MiniWindowPosition | null>(position);

  useEffect(() => {
    const onResize = () => setViewport(viewportSize());
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const onPointerDown = (event: ReactPointerEvent<HTMLElement>) => {
    if (event.button !== 0 || (event.target as Element).closest("button, a, input, select, textarea")) return;
    const rect = event.currentTarget.getBoundingClientRect();
    drag.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      originX: rect.left,
      originY: rect.top,
      moved: false,
    };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };
  const onPointerMove = (event: ReactPointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (!current || current.pointerId !== event.pointerId) return;
    const dx = event.clientX - current.startX;
    const dy = event.clientY - current.startY;
    if (!current.moved && Math.hypot(dx, dy) < MINI_WINDOW_DRAG_THRESHOLD) return;
    current.moved = true;
    const next = clampMiniWindowPosition({ x: current.originX + dx, y: current.originY + dy }, viewportSize());
    latest.current = next;
    setPosition(next);
  };
  const onPointerEnd = (event: ReactPointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (!current || current.pointerId !== event.pointerId) return;
    drag.current = null;
    if (current.moved && latest.current) storeMiniWindowPosition(latest.current);
  };

  const placed = position && viewport ? clampMiniWindowPosition(position, viewport) : null;
  return {
    style: placed ? { left: placed.x, top: placed.y, right: "auto", bottom: "auto" } : undefined,
    handlers: { onPointerDown, onPointerMove, onPointerUp: onPointerEnd, onPointerCancel: onPointerEnd },
  };
}

/**
 * The picture of a running call, bottom right above the portal's tab bar
 * until the user drags it elsewhere. It is there on every page (also where
 * no top bar is), so «Выйти» is always within reach; hidden only while the
 * call is expanded.
 */
export function VideoCallMiniWindowView({ screen }: { screen: CallScreen }) {
  const { snapshot, actions, texts } = screen;
  const call = snapshot.call;
  const { style, handlers } = useMiniWindowDrag();
  if (!call || !isInCall(snapshot) || snapshot.view === "expanded") return null;

  // A remote screen first, then a remote camera (the store sorts them); never the own picture.
  const tile = snapshot.tiles.find((candidate) => !candidate.isLocal);
  const name = tile?.name || otherPartyLabel(call, screen.meId);
  const meParticipant = screen.meId ? call.participants.find((p) => p.user_id === screen.meId) : undefined;
  const needsRecordingConsent =
    Boolean(call.recording?.requested_by) &&
    call.recording?.requested_by !== screen.meId &&
    (meParticipant?.recording_consent ?? null) === null;
  // The own states in words: the header shows them as icons only below 1800 px.
  const states = [
    snapshot.phase === "reconnecting" ? texts.reconnecting : null,
    snapshot.recordingStatus === "recording" || call.recording?.all_present_consented
      ? texts.recording_active
      : null,
    snapshot.micOn ? null : texts.mic_off,
    snapshot.camOn ? null : texts.camera_off,
    snapshot.sharing ? texts.sharing : null,
  ].filter((state): state is string => state !== null);

  return (
    <section
      aria-label={texts.call}
      data-testid="video-call-mini-window"
      style={style}
      {...handlers}
      className="fixed bottom-[calc(5rem+var(--safe-area-bottom))] right-[max(0.75rem,var(--safe-area-right))] z-[60] h-[135px] w-[240px] cursor-grab touch-none overflow-hidden rounded-xl border border-border bg-card shadow-lg select-none active:cursor-grabbing lg:bottom-[max(1rem,var(--safe-area-bottom))]"
    >
      <TrackView
        trackKey={tile?.key ?? ""}
        bindKey={`${tile?.key ?? ""}:${snapshot.connectedAt ?? 0}`}
        showVideo={Boolean(tile && (tile.kind === "screen" || tile.camOn))}
        name={name}
        attach={screen.attach}
        fit={tile?.kind === "screen" ? "contain" : "cover"}
      />
      <div className="absolute inset-x-0 top-0 flex min-w-0 flex-col gap-0.5 bg-gradient-to-b from-black/55 to-transparent px-2 pt-1.5 pb-3 text-white">
        <span className="truncate text-[12px] font-medium">{name}</span>
        {states.map((state) => (
          <span key={state} data-call-state className="truncate text-[11px] leading-tight">
            {state}
          </span>
        ))}
      </div>
      <div className="absolute inset-x-0 bottom-0 flex flex-col gap-1 p-1.5">
        {needsRecordingConsent ? (
          <div className="rounded bg-amber-500/95 p-1.5 text-[11px] text-amber-950 shadow">
            <p className="font-semibold leading-tight">{texts.recording_consent_title}</p>
            <div className="mt-1 flex gap-1">
              <Button
                type="button"
                size="xs"
                variant="secondary"
                className="flex-1"
                onClick={() => void actions.respondRecordingConsent("granted")}
              >
                {texts.recording_consent_allow}
              </Button>
              <Button
                type="button"
                size="xs"
                variant="outline"
                onClick={() => void actions.respondRecordingConsent("declined")}
              >
                {texts.recording_consent_decline}
              </Button>
            </div>
          </div>
        ) : null}
        {snapshot.audioBlocked ? (
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={texts.enable_audio}
            aria-label={texts.enable_audio}
            onClick={() => void actions.enableAudio()}
            className="w-full"
          >
            <Volume2 aria-hidden="true" />
            {texts.enable_audio}
          </Button>
        ) : null}
        <div className="flex justify-end gap-1">
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={texts.expand}
            aria-label={texts.expand}
            onClick={() => actions.setView("expanded")}
          >
            <Maximize2 aria-hidden="true" />
            {texts.expand}
          </Button>
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={texts.leave}
            aria-label={texts.leave}
            onClick={() => void actions.leave()}
            className="text-destructive hover:text-destructive"
          >
            <PhoneOff aria-hidden="true" />
            {texts.leave}
          </Button>
        </div>
      </div>
    </section>
  );
}

export function VideoCallMiniWindow() {
  const screen = useCallScreen();
  if (!screen) return null;
  return <VideoCallMiniWindowView screen={screen} />;
}
