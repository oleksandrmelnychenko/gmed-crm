import { Suspense, lazy, useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { callNotes } from "@/lib/video-call/call-notes-store";
import { otherPartyLabel } from "@/lib/video-call/view-model";
import type { VideoCallError, VideoCallNotice, VideoCallPhase } from "@/lib/video-call/call-store";
import type { VideoCallLang, VideoCallTexts } from "@/lib/video-call/texts";
import type { LeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-lang-helpers";
import { useLeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-language";

import { useOpenNotesCallId } from "./use-call-screen";
import { useVideoCall } from "./video-call-provider";

const IncomingVideoCall = lazy(() =>
  import("./incoming-video-call").then((module) => ({
    default: module.IncomingVideoCall,
  })),
);
const VideoCallPrejoin = lazy(() =>
  import("./video-call-prejoin").then((module) => ({
    default: module.VideoCallPrejoin,
  })),
);
const VideoCallOverlay = lazy(() =>
  import("./video-call-overlay").then((module) => ({
    default: module.VideoCallOverlay,
  })),
);
const VideoCallMiniWindow = lazy(() =>
  import("./video-call-mini-window").then((module) => ({
    default: module.VideoCallMiniWindow,
  })),
);
const VideoCallNotesWindow = lazy(() =>
  import("./video-call-notes").then((module) => ({
    default: module.VideoCallNotesWindow,
  })),
);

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

function noticeText(
  notice: VideoCallNotice,
  texts: VideoCallTexts,
  fill: (template: string, values: Record<string, string>) => string,
): string {
  if (notice.kind === "declined") {
    return notice.name ? fill(texts.declined, { name: notice.name }) : texts.ended;
  }
  if (notice.kind === "appointment_changed") return texts.appointment_changed;
  if (notice.kind === "device_denied") return texts.device_denied;
  if (notice.kind === "camera_missing") return texts.camera_missing;
  if (notice.kind === "ending_soon") return texts.ending_soon;
  if (notice.kind === "recording_saved") return texts.recording_saved;
  if (notice.kind === "recording_limit") return texts.recording_limit;
  if (notice.kind === "recording_consent_failed") return texts.recording_consent_failed;
  if (notice.kind === "recording_failed") return texts.recording_failed;
  return notice.kind === "staff_left" ? texts.staff_left : texts.ended;
}

function errorText(error: VideoCallError, texts: VideoCallTexts): string {
  switch (error) {
    case "busy":
      return texts.busy;
    case "leave_first":
      return texts.leave_first;
    case "call_full":
      return texts.call_full;
    case "e2ee_unsupported":
      return texts.e2ee_unsupported;
    case "appointment_outside_window":
      return texts.appointment_outside_window;
    case "appointment_not_online":
      return texts.appointment_not_online;
    case "lead_no_portal_access":
      return texts.lead_no_portal_access;
    case "device_denied":
      return texts.device_denied;
    default:
      return texts.connect_failed;
  }
}

async function resolveVideoCallLang(
  portal: boolean,
  leadCabinet: boolean,
  leadCabinetLang: LeadCabinetLang,
  staffLang: "de" | "ru",
  preferredLanguage: string | null,
): Promise<VideoCallLang> {
  if (!portal) return staffLang;
  if (leadCabinet) return leadCabinetLang === "uk" ? "ru" : leadCabinetLang;
  const portalI18n = await import("@/lib/portal-i18n");
  let stored: string | null = null;
  if (typeof window !== "undefined") {
    try {
      stored = window.localStorage.getItem("gmed_portal_lang");
    } catch {
      stored = null;
    }
  }
  if (stored) return portalI18n.normalizePortalLang(stored, staffLang);
  if (preferredLanguage) {
    const normalized = portalI18n.normalizePortalLang(preferredLanguage, staffLang);
    if (normalized === "en" || normalized === "es") return normalized;
  }
  return portalI18n.getPortalLang();
}

/**
 * Everything of the call outside the top bar, mounted next to (not inside)
 * the route error boundary: a crashing page or a page without the shell
 * keeps the mini window and its «Выйти». Remote sound is played by the room
 * itself, so nothing here renders audio.
 */
export function VideoCallLayer() {
  const call = useVideoCall();
  const { user } = useAuth();
  const { lang } = useLang();
  const enabled = call.enabled;
  const portal = enabled && !call.isStaff;
  const leadCabinet = isLeadPortalUser(user);
  const leadCabinetLang = useLeadCabinetLang(user, lang);
  const preferredLanguage = user?.preferred_language ?? null;
  const snapshot = enabled ? call.snapshot : null;
  const actions = enabled ? call.actions : null;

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
    if (!notice || !enabled || shownNoticeRef.current === notice) return;
    shownNoticeRef.current = notice;
    void Promise.all([
      import("@/components/ui/toast"),
      import("@/lib/video-call/texts"),
      resolveVideoCallLang(portal, leadCabinet, leadCabinetLang, lang, preferredLanguage),
    ])
      .then(([{ toast }, { fillVideoCallText, videoCallTexts }, effectiveLang]) => {
        toast.info(noticeText(notice, videoCallTexts(effectiveLang), fillVideoCallText));
      })
      .catch(() => undefined);
  }, [enabled, lang, leadCabinet, leadCabinetLang, notice, portal, preferredLanguage]);

  // A dropped call or start/open failure: said once as a toast.
  const idleError = phase === "idle" ? (snapshot?.error ?? null) : null;
  const shownErrorRef = useRef<string | null>(null);
  useEffect(() => {
    if (!idleError) {
      shownErrorRef.current = null;
      return;
    }
    if (!enabled || shownErrorRef.current === idleError) return;
    shownErrorRef.current = idleError;
    void Promise.all([
      import("@/components/ui/toast"),
      import("@/lib/video-call/texts"),
      resolveVideoCallLang(portal, leadCabinet, leadCabinetLang, lang, preferredLanguage),
    ])
      .then(([{ toast }, { videoCallTexts }, effectiveLang]) => {
        toast.error(errorText(idleError, videoCallTexts(effectiveLang)));
      })
      .catch(() => undefined);
  }, [enabled, idleError, lang, leadCabinet, leadCabinetLang, portal, preferredLanguage]);

  // The text of one account never shows to the next one.
  const notesCallId = useOpenNotesCallId();
  const meId = call.meId;
  useEffect(() => {
    const open = callNotes.getSnapshot();
    if (open && (!call.isStaff || !enabled || open.userId !== meId)) callNotes.discard();
  }, [meId, notesCallId, call.isStaff, enabled]);

  const current = snapshot?.call;
  useEffect(() => {
    if (!call.isStaff || !meId || !current || current.id !== notesCallId) return;
    callNotes.syncCall({
      callId: current.id,
      userId: meId,
      name: otherPartyLabel(current, meId),
      patientId: current.patient_id,
    });
  }, [call.isStaff, current, meId, notesCallId]);

  if (!enabled || !snapshot) return null;

  const hasCall = Boolean(snapshot.call);
  const showIncoming = (phase === "idle" || phase === "prejoin") && snapshot.incoming.length > 0;
  const showPrejoin = hasCall && (phase === "prejoin" || phase === "connecting");
  const showInCall = hasCall && (phase === "connected" || phase === "reconnecting");

  // Expanded, the notes are a column inside the call.
  const showNotes =
    notesCallId !== null &&
    call.isStaff &&
    !(showInCall && snapshot.view === "expanded" && snapshot.call?.id === notesCallId);

  if (!showIncoming && !showPrejoin && !showInCall && !showNotes) return null;

  return (
    <>
      {showPrejoin ? (
        <Suspense fallback={null}>
          <VideoCallPrejoin key={snapshot.call?.id} />
        </Suspense>
      ) : null}
      {showInCall ? (
        <Suspense fallback={null}>
          <VideoCallOverlay />
        </Suspense>
      ) : null}
      {showIncoming || showInCall || showNotes ? (
        <VideoCallFloatingRoot>
          {showIncoming ? (
            <Suspense fallback={null}>
              <IncomingVideoCall />
            </Suspense>
          ) : null}
          {showInCall ? (
            <Suspense fallback={null}>
              <VideoCallMiniWindow />
            </Suspense>
          ) : null}
          {showNotes ? (
            <Suspense fallback={null}>
              <VideoCallNotesWindow />
            </Suspense>
          ) : null}
        </VideoCallFloatingRoot>
      ) : null}
    </>
  );
}
