import type { RecentVideoCall, RecentVideoCallsPage } from "@/lib/video-call/api";
import type { VideoCallStore } from "@/lib/video-call/call-store";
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

/**
 * The first page read again while older pages are shown: the new page, then
 * the rows that followed its last row before.
 */
export function withFreshFirstPage(shown: RecentVideoCallsPage | null, first: RecentVideoCallsPage): RecentVideoCallsPage {
  const last = first.calls.at(-1);
  if (!shown || !first.next || !last) return first;
  const at = shown.calls.findIndex((call) => call.id === last.id);
  const older = at < 0 ? [] : shown.calls.slice(at + 1);
  return older.length ? { calls: [...first.calls, ...older], next: shown.next } : first;
}

export function withNextPage(shown: RecentVideoCallsPage, page: RecentVideoCallsPage): RecentVideoCallsPage {
  const known = new Set(shown.calls.map((call) => call.id));
  return { calls: [...shown.calls, ...page.calls.filter((call) => !known.has(call.id))], next: page.next };
}

/** The same people again; a lead without a patient card is called only through the lead. */
export async function callAgain(
  actions: Pick<VideoCallStore, "startCall" | "startLeadCall">,
  { userIds, patientId, leadId }: { userIds: string[]; patientId: string | null; leadId: string | null },
): Promise<void> {
  if (userIds.length === 0) return;
  if (leadId && !patientId) await actions.startLeadCall(leadId);
  else await actions.startCall({ userIds, patientId });
}
