import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { isPortalRouteLocked } from "@/lib/portal-subscription";
import { usePortalLang } from "@/lib/portal-i18n";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { callNotes } from "@/lib/video-call/call-notes-store";
import { videoCallStaffTexts, videoCallTexts, type VideoCallLang } from "@/lib/video-call/texts";
import { otherPartyLabel, type CallScreen } from "@/lib/video-call/view-model";
import { useLeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-language";

import { useVideoCall } from "./video-call-provider";

/** The language of the call's words: console ru/de, portal de/ru/en/es, lead cabinet de/ru/en (never Ukrainian). */
function useVideoCallLang(portal: boolean): VideoCallLang {
  const { user } = useAuth();
  const { lang } = useLang();
  const { portalLang } = usePortalLang();
  const leadCabinetLang = useLeadCabinetLang(user, lang);
  if (!portal) return lang;
  if (isLeadPortalUser(user)) {
    return leadCabinetLang === "uk" ? "ru" : leadCabinetLang;
  }
  return portalLang;
}

/** Hanging up waits this long at most for the last words of the notes. */
const NOTES_FLUSH_MS = 1_500;

/** Only the current account may see that a notes window is open. */
export function useOpenNotesCallId(): string | null {
  const { user } = useAuth();
  const read = () => {
    const notes = callNotes.getSnapshot();
    return notes && notes.userId === user?.id ? notes.callId : null;
  };
  return useSyncExternalStore(callNotes.subscribe, read, read);
}

/** Props for the call views, or `null` while video calls are off. */
export function useCallScreen(): CallScreen | null {
  const call = useVideoCall();
  // Both patient portal and lead cabinet logins are non-staff.
  const portal = call.enabled && !call.isStaff;
  const { user } = useAuth();
  const patientId = usePortalPatientId(user?.id);
  const canChat = portal
    ? user?.role === "patient" && !isLeadPortalUser(user) && !isPortalRouteLocked(user, patientId, "/chat")
    : hasCapability(user, "chat.use");
  const lang = useVideoCallLang(portal);
  const notesCallId = useOpenNotesCallId();
  const activeCallId = call.snapshot.call?.id;
  const { actions: store, meId } = call;
  const actions = useMemo(() => {
    const finish = async (how: "leave" | "endForAll") => {
      if (!activeCallId) return;
      const notes = callNotes.getSnapshot();
      if (notes?.callId === activeCallId && notes.userId === meId) {
        await callNotes.flushWithin(NOTES_FLUSH_MS);
      }
      // Another call may already have taken this one's place during the save.
      if (store.getSnapshot().call?.id === activeCallId) await store[how]();
    };
    return {
      ...store,
      leave: () => finish("leave"),
      endForAll: () => finish("endForAll"),
    };
  }, [activeCallId, meId, store]);
  return useMemo(
    () =>
      call.enabled
        ? {
            snapshot: call.snapshot,
            actions,
            texts: videoCallTexts(lang),
            staffTexts: portal ? null : videoCallStaffTexts(lang === "ru" ? "ru" : "de"),
            lang,
            portal,
            meId: call.meId,
            isStaff: call.isStaff,
            canChat,
            notesOpen: !portal && notesCallId !== null && notesCallId === call.snapshot.call?.id,
            toggleNotes: () => {
              const current = call.snapshot.call;
              if (portal || !current || !call.meId) return;
              if (notesCallId === current.id) void callNotes.close();
              else {
                void callNotes.open({
                  callId: current.id,
                  userId: call.meId,
                  name: otherPartyLabel(current, call.meId),
                  patientId: current.patient_id,
                });
              }
            },
            attach: call.attach,
          }
        : null,
    [actions, call, canChat, lang, notesCallId, portal],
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
