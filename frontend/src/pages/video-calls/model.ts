import type { CallablePerson, RecentVideoCall } from "@/lib/video-call/api";
import type { VideoCallStaffTexts } from "@/lib/video-call/texts";

/** A ticked person of the picker; `patientId` is the patient chosen for a portal login with several. */
export type PickedPerson = { userId: string; isPortal: boolean; patientId: string | null };

/** At most this many invitees in «Новый звонок» (six people with the caller). */
export const MAX_INVITEES = 5;

/**
 * Whether `candidate` may be ticked: at most five people (`many`) or one
 * (`one`), never a second portal login. A ticked person may always be
 * unticked. The server checks all of it again.
 */
export function canPick(selected: PickedPerson[], candidate: CallablePerson, mode: "many" | "one"): boolean {
  if (selected.some((person) => person.userId === candidate.id)) return true;
  if (selected.length >= (mode === "one" ? 1 : MAX_INVITEES)) return false;
  return candidate.is_staff || !selected.some((person) => person.isPortal);
}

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
