import { useEffect, useRef } from "react";

import { toast } from "@/components/ui/toast";
import type { VideoCallNotice, VideoCallPhase } from "@/lib/video-call/call-store";
import { fillVideoCallText, type VideoCallTexts } from "@/lib/video-call/texts";

import { IncomingVideoCall } from "./incoming-video-call";
import { VideoCallMiniWindow } from "./video-call-mini-window";
import { VideoCallOverlay } from "./video-call-overlay";
import { VideoCallPrejoin } from "./video-call-prejoin";
import { useCallScreen } from "./video-call-provider";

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
      <IncomingVideoCall />
      <VideoCallPrejoin />
      <VideoCallOverlay />
      <VideoCallMiniWindow />
    </>
  );
}
