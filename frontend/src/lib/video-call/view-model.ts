import { formatRoleLabel } from "@/lib/role-labels";

import type { VideoCall, VideoCallParticipant } from "./api";
import type { VideoCallSnapshot, VideoCallStore } from "./call-store";
import type { VideoCallLang, VideoCallTexts } from "./texts";

/**
 * Everything a call view needs, handed down as props: the presentational
 * views render from this alone, so tests can give them a fixed snapshot.
 */
export interface CallScreen {
  snapshot: VideoCallSnapshot;
  actions: VideoCallStore;
  texts: VideoCallTexts;
  lang: VideoCallLang;
  /** The patient portal (roles of staff are shown as «GMED»). */
  portal: boolean;
  meId: string | null;
  isStaff: boolean;
  /** Binds a tile's video to an element; returns the detach. */
  attach: (trackKey: string, element: HTMLMediaElement) => () => void;
}

export type InCallPhase = "connecting" | "connected" | "reconnecting";

export function isInCall(snapshot: Pick<VideoCallSnapshot, "phase">): boolean {
  return snapshot.phase === "connected" || snapshot.phase === "reconnecting";
}

const ACTIVE = (p: VideoCallParticipant) => p.state !== "declined" && p.state !== "left";

/**
 * The other person of the call: in a direct call the other participant, with
 * more than two people the first other present participant plus «+N».
 */
export function otherPartyLabel(call: VideoCall, meId: string | null): string {
  const others = call.participants.filter((p) => p.user_id !== meId);
  const counted = others.filter(ACTIVE);
  const pool = counted.length > 0 ? counted : others;
  const first = pool.find((p) => p.state === "present") ?? pool[0];
  if (!first) return "";
  const rest = pool.length - 1;
  return rest > 0 ? `${first.name} +${rest}` : first.name;
}

/** The person who started the call (the caller on an incoming card). */
export function callerOf(call: VideoCall): VideoCallParticipant | undefined {
  return call.participants.find((p) => p.user_id === call.initiator_user_id) ?? call.participants[0];
}

export function participantOf(call: VideoCall | null, userId: string): VideoCallParticipant | undefined {
  return call?.participants.find((p) => p.user_id === userId);
}

/**
 * The role under a name. The console words every role (ru/de); the portal has
 * no role wording of its own, so a staff member is «GMED» there and a patient
 * has no role line.
 */
export function participantRoleLabel(
  person: Pick<VideoCallParticipant, "role" | "is_staff"> | undefined,
  screen: Pick<CallScreen, "portal" | "lang">,
): string {
  if (!person) return "";
  if (screen.portal) return person.is_staff ? "GMED" : "";
  return formatRoleLabel(person.role, screen.lang === "ru" ? "ru" : "de");
}

/** `mm:ss` since `connectedAt`. */
export function formatCallDuration(connectedAt: number | null, now: number): string {
  if (connectedAt === null) return "00:00";
  const total = Math.max(0, Math.floor((now - connectedAt) / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

export function initialsOf(name: string): string {
  return name
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((word) => word[0]?.toUpperCase() ?? "")
    .join("");
}

/**
 * Whether the running call must be reset when the signed-in person or their
 * access changes: a sign-out or another account, or video calls switched off
 * (`video_calls_enabled` true → false) for the same person.
 */
export function callResetNeeded(change: {
  previousUserId: string | null;
  userId: string | null;
  wasEnabled: boolean;
  enabled: boolean;
}): boolean {
  const { previousUserId, userId, wasEnabled, enabled } = change;
  if (previousUserId && previousUserId !== userId) return true;
  return wasEnabled && !enabled && previousUserId === userId;
}
