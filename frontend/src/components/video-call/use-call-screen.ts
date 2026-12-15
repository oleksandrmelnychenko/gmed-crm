import { useEffect, useMemo, useState } from "react";

import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { usePortalLang } from "@/lib/portal-i18n";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { videoCallStaffTexts, videoCallTexts, type VideoCallLang } from "@/lib/video-call/texts";
import type { CallScreen } from "@/lib/video-call/view-model";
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

/** Props for the call views, or `null` while video calls are off. */
export function useCallScreen(): CallScreen | null {
  const call = useVideoCall();
  // Both patient portal and lead cabinet logins are non-staff.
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
