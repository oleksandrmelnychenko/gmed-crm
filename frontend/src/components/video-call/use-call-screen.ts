import { useEffect, useMemo, useState } from "react";

import { useLang } from "@/lib/i18n";
import { usePortalLang } from "@/lib/portal-i18n";
import { videoCallStaffTexts, videoCallTexts, type VideoCallLang } from "@/lib/video-call/texts";
import type { CallScreen } from "@/lib/video-call/view-model";

import { useVideoCall } from "./video-call-provider";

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
