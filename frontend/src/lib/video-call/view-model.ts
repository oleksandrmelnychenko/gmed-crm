import { formatRoleLabel } from "@/lib/role-labels";

import type { CallablePerson, VideoCall, VideoCallParticipant } from "./api";
import { RING_START_LIMIT_MS, ringStartedAt, type CallTile, type VideoCallSnapshot, type VideoCallStore } from "./call-store";
import type { VideoCallLang, VideoCallStaffTexts, VideoCallTexts } from "./texts";

/**
 * Everything a call view needs, handed down as props: the presentational
 * views render from this alone, so tests can give them a fixed snapshot.
 */
export interface CallScreen {
  snapshot: VideoCallSnapshot;
  actions: VideoCallStore;
  texts: VideoCallTexts;
  /** The staff words (add participant); `null` in the portal. */
  staffTexts: VideoCallStaffTexts | null;
  lang: VideoCallLang;
  /** The patient portal (roles of staff are shown as «GMED»). */
  portal: boolean;
  meId: string | null;
  isStaff: boolean;
  canChat: boolean;
  /** The open notes window belongs to this call (staff only). */
  notesOpen: boolean;
  /** Opens the notes of this call, or saves and closes them. */
  toggleNotes: () => void;
  /** Binds a tile's video to an element; returns the detach. */
  attach: (trackKey: string, element: HTMLMediaElement) => () => void;
}

export type InCallPhase = "connecting" | "connected" | "reconnecting";

export function isInCall(snapshot: Pick<VideoCallSnapshot, "phase">): boolean {
  return snapshot.phase === "connected" || snapshot.phase === "reconnecting";
}

/** The picture of the mini window: a shared screen, else the other person who speaks or spoke last. */
export function miniWindowTile(snapshot: Pick<VideoCallSnapshot, "tiles" | "speakerId">): CallTile | undefined {
  const others = snapshot.tiles.filter((tile) => !tile.isLocal);
  return (
    others.find((tile) => tile.kind === "screen") ??
    others.find((tile) => tile.userId === snapshot.speakerId) ??
    others[0]
  );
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

/**
 * The caller on an incoming card: the person who invited me (an added
 * participant sees the adder), else the person who started the call.
 */
export function callerOf(call: VideoCall, meId: string | null): VideoCallParticipant | undefined {
  const invitedBy = meId === null ? null : (participantOf(call, meId)?.invited_by ?? null);
  const inviter = invitedBy !== null && invitedBy !== meId ? participantOf(call, invitedBy) : undefined;
  return inviter ?? call.participants.find((p) => p.user_id === call.initiator_user_id) ?? call.participants[0];
}

export interface AbsentParticipant {
  userId: string;
  name: string;
  state: "invited" | "declined" | "left" | "busy";
  /** When they were last invited (the server's `invited_at`). */
  invitedAt: string;
}

/** The people of the call who are not in it: still rung or said no, in invitation order (never me). */
export function absentParticipants(call: VideoCall, meId: string | null): AbsentParticipant[] {
  const absent: AbsentParticipant[] = [];
  for (const p of call.participants) {
    if (p.user_id === meId) continue;
    if (p.state !== "present") {
      absent.push({ userId: p.user_id, name: p.name, state: p.state, invitedAt: p.invited_at });
    }
  }
  return absent;
}

/**
 * Whether an invited person can still be ringing: two minutes from when they
 * were last invited (`invitedAt`) or from the first staff join, whichever is
 * later. Afterwards the people line says «Без ответа».
 */
export function stillRinging(call: VideoCall, invitedAt: string | null, now: number): boolean {
  const start = ringStartedAt(call, invitedAt);
  return start === null || !(now - start > RING_START_LIMIT_MS);
}

/** At most this many people in one call (`access::MAX_PEOPLE_PER_CALL` on the server). */
export const MAX_PEOPLE_PER_CALL = 6;

/**
 * «Добавить участника»: staff who are in the room, while fewer than six
 * people have not declined. The server checks all of it again.
 */
export function canAddParticipant(snapshot: VideoCallSnapshot, meId: string | null, isStaff: boolean): boolean {
  const call = snapshot.call;
  if (!isStaff || meId === null || snapshot.phase !== "connected" || !call) return false;
  if (participantOf(call, meId)?.state !== "present") return false;
  return call.participants.filter((p) => p.state !== "declined").length < MAX_PEOPLE_PER_CALL;
}

/** How soon the server lets the same person be rung again after their last invitation. */
export const RING_AGAIN_AFTER_MS = 30_000;

/**
 * A departure releases the person for an immediate return invitation.
 * All other retries respect the server cooldown and the six-person limit.
 */
export function canRingAgain(
  snapshot: VideoCallSnapshot,
  meId: string | null,
  isStaff: boolean,
  person: AbsentParticipant,
  now: number,
): boolean {
  const call = snapshot.call;
  if (!isStaff || meId === null || snapshot.phase !== "connected" || !call) return false;
  if (participantOf(call, meId)?.state !== "present") return false;
  if (person.userId === meId || !call.staff_joined_at) return false;
  if (person.state === "left") return true;
  const target = participantOf(call, person.userId);
  if (person.userId === call.initiator_user_id && (!target?.invited_by || target.invited_by === person.userId)) return false;
  const started = ringStartedAt(call, person.invitedAt);
  if (started === null || !(now - started >= RING_AGAIN_AFTER_MS)) return false;
  if (person.state === "busy") return true;
  if (person.state === "declined") {
    return call.participants.filter((p) => p.state !== "declined").length < MAX_PEOPLE_PER_CALL;
  }
  return !stillRinging(call, person.invitedAt, now);
}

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
