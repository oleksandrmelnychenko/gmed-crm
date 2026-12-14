import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { toast } from "@/components/ui/toast";
import type { VideoCallNotice, VideoCallPhase } from "@/lib/video-call/call-store";
import { fillVideoCallText, type VideoCallTexts } from "@/lib/video-call/texts";

import { IncomingVideoCall } from "./incoming-video-call";
import { VideoCallMiniWindow } from "./video-call-mini-window";
import { VideoCallOverlay } from "./video-call-overlay";
import { VideoCallPrejoin } from "./video-call-prejoin";
import { useCallScreen } from "./video-call-provider";

/**
 * The root of the incoming card and the mini window, a direct child of
 * `<body>`. A modal kit dialog (base-ui) puts `aria-hidden` on every other
 * child of `<body>` except live regions (`[aria-live]`, any value), and its
 * backdrops (z-50, plus an unstyled full-screen `data-base-ui-inert` layer)
 * cover the page. `aria-live="off"` keeps this root out of `aria-hidden`
 * without announcing anything, and its children sit at z-[60], above every
 * dialog layer: a ring can be answered and a call left while a form dialog
 * is open. A press here is no press on the dialog's backdrop, and like the
 * floating document window it carries the kit's overlay markers, so the kit
 * dialog and sheet never treat it as a dismissing outside press either.
 */
export const VIDEO_CALL_FLOATING_ROOT_PROPS = {
  "aria-live": "off",
  "data-overlay-interaction-root": "",
  "data-overlay-floating-window": "",
  "data-video-call-floating": "",
} as const;

/** Above the kit's dialog and sheet layers (z-50); below the toasts (z-[100]). */
export const VIDEO_CALL_FLOATING_Z_INDEX = 60;

export function VideoCallFloatingRoot({ children }: { children: ReactNode }) {
  const root = <div {...VIDEO_CALL_FLOATING_ROOT_PROPS}>{children}</div>;
  return typeof document === "undefined" ? root : createPortal(root, document.body);
}

/** Below Tailwind's `sm`: a call opens expanded. */
const PHONE_QUERY = "(max-width: 639.98px)";

function noticeText(notice: VideoCallNotice, texts: VideoCallTexts): string {
  if (notice.kind === "declined") {
    return notice.name ? fillVideoCallText(texts.declined, { name: notice.name }) : texts.ended;
  }
  return notice.kind === "staff_left" ? texts.staff_left : texts.ended;
}

/**
 * Everything of the call outside the top bar, mounted next to (not inside)
 * the route error boundary: a crashing page or a page without the shell
 * keeps the mini window and its «Выйти». Remote sound is played by the room
 * itself, so nothing here renders audio.
 */
export function VideoCallLayer() {
  const screen = useCallScreen();
  const snapshot = screen?.snapshot;
  const actions = screen?.actions;
  const texts = screen?.texts;

  // On entering: a phone opens the expanded view, a wider screen the panel
  // (a call left while expanded must not open the next one expanded). A
  // reconnect keeps whatever the person chose.
  const previousPhaseRef = useRef<VideoCallPhase>("idle");
  const phase = snapshot?.phase ?? "idle";
  useEffect(() => {
    const previous = previousPhaseRef.current;
    previousPhaseRef.current = phase;
    if (!actions || phase !== "connected" || previous !== "connecting") return;
    const phone = typeof window.matchMedia === "function" && window.matchMedia(PHONE_QUERY).matches;
    actions.setView(phone ? "expanded" : "panel");
  }, [actions, phase]);

  // A decline, an end or a staff member leaving is said once, as a toast.
  const notice = snapshot?.notice ?? null;
  const shownNoticeRef = useRef<VideoCallNotice | null>(null);
  useEffect(() => {
    if (!notice || !texts || shownNoticeRef.current === notice) return;
    shownNoticeRef.current = notice;
    toast.info(noticeText(notice, texts));
  }, [notice, texts]);

  // A dropped call that still runs: said once; the panel offers the way back.
  const idleError = phase === "idle" ? (snapshot?.error ?? null) : null;
  const shownErrorRef = useRef<string | null>(null);
  useEffect(() => {
    if (!idleError) {
      shownErrorRef.current = null;
      return;
    }
    if (!texts || shownErrorRef.current === idleError) return;
    shownErrorRef.current = idleError;
    toast.error(texts.connect_failed);
  }, [idleError, texts]);

  if (!screen) return null;
  return (
    <>
      <VideoCallPrejoin />
      <VideoCallOverlay />
      <VideoCallFloatingRoot>
        <IncomingVideoCall />
        <VideoCallMiniWindow />
      </VideoCallFloatingRoot>
    </>
  );
}
