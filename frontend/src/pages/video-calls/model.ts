import type { RecentVideoCall } from "@/lib/video-call/api";
import type { VideoCallStaffTexts } from "@/lib/video-call/texts";

export { MAX_INVITEES, canPick, type PickedPerson } from "@/lib/video-call/view-model";

/** `m:ss` under an hour, `h:mm:ss` from an hour on. */
export function formatCallLength(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

/** The outcome in words; `null` for `answered`, which shows the length instead. */
export function outcomeWord(call: RecentVideoCall, texts: VideoCallStaffTexts): string | null {
  switch (call.outcome) {
    case "answered":
      return null;
    case "open":
      return texts.outcome_open;
    case "missed":
      return texts.outcome_missed;
    case "unanswered":
      return texts.outcome_unanswered;
    case "declined":
      return texts.outcome_declined;
    default:
      return null;
  }
}

/** Without video calls (switched off, native app) the page sends the user home. */
export function videoCallsPageMode(enabled: boolean): "page" | "redirect" {
  return enabled ? "page" : "redirect";
}
