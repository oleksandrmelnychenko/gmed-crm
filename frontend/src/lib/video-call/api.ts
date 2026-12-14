import { apiFetch } from "@/lib/api";

/** `CallView` of `crates/server/src/video/calls.rs`. */
export type VideoCallKind = "direct" | "group" | "appointment";
export type VideoCallState = "ringing" | "active" | "ended";
/** `EndReason::as_str` of `crates/server/src/video/lifecycle.rs`. */
export type VideoCallEndReason =
  | "completed"
  | "missed"
  | "declined"
  | "ended_by_staff"
  | "staff_left"
  | "timeout"
  | "appointment_changed";
export type VideoCallParticipantState = "invited" | "present" | "declined" | "left";

export interface VideoCallParticipant {
  user_id: string;
  name: string;
  role: string;
  is_staff: boolean;
  state: VideoCallParticipantState;
  /** Who invited this person (the initiator's own row names the initiator). */
  invited_by: string | null;
  /** When this person was last invited (create, add, «Позвонить ещё раз»), RFC 3339. */
  invited_at: string;
}

export interface VideoCall {
  id: string;
  kind: VideoCallKind;
  state: VideoCallState;
  end_reason: VideoCallEndReason | null;
  created_at: string;
  staff_joined_at: string | null;
  ended_at: string | null;
  patient_id: string | null;
  initiator_user_id: string | null;
  participants: VideoCallParticipant[];
  /** Whether the viewer may end the call for everyone. */
  can_end: boolean;
}

export interface VideoCallJoin {
  /** The 2-minute LiveKit token: keep it in memory for the `connect` only. */
  token: string;
  call: VideoCall;
}

// Call state must never come from a shared in-flight request started before a
// change: `no-store` keeps these reads out of the GET cache and its dedupe.
const FRESH: RequestInit = { cache: "no-store" };

export async function fetchActiveVideoCalls(): Promise<VideoCall[]> {
  const body = await apiFetch<{ calls: VideoCall[] }>("/video-calls/active", FRESH);
  return body.calls;
}

export function fetchVideoCall(id: string): Promise<VideoCall> {
  return apiFetch<VideoCall>(`/video-calls/${encodeURIComponent(id)}`, FRESH);
}

/** One invitee makes a direct call (an open one of the same two people is reused), 2–5 a conference. */
export function createVideoCall(input: { userIds: string[]; patientId?: string | null }): Promise<VideoCall> {
  return apiFetch<VideoCall>("/video-calls", {
    method: "POST",
    body: JSON.stringify({ user_ids: input.userIds, patient_id: input.patientId ?? null }),
  });
}

/** «Добавить участника»: answers the call as the adder sees it now. */
export function addVideoCallParticipant(
  callId: string,
  input: { userId: string; patientId?: string | null },
): Promise<VideoCall> {
  return apiFetch<VideoCall>(`/video-calls/${encodeURIComponent(callId)}/participants`, {
    method: "POST",
    body: JSON.stringify({ user_id: input.userId, patient_id: input.patientId ?? null }),
  });
}

/** «Позвонить ещё раз»: rings a participant who declined or did not answer; answers the call as the caller sees it now. */
export function ringVideoCallParticipant(callId: string, userId: string): Promise<VideoCall> {
  return apiFetch<VideoCall>(
    `/video-calls/${encodeURIComponent(callId)}/participants/${encodeURIComponent(userId)}/ring`,
    { method: "POST" },
  );
}

/** `RecentCall` of `GET /video-calls/recent`: one of my 30 most recent calls. */
export type RecentVideoCallOutcome = "open" | "answered" | "missed" | "unanswered" | "declined";

export interface RecentVideoCall {
  id: string;
  kind: VideoCallKind;
  created_at: string;
  ended_at: string | null;
  outgoing: boolean;
  outcome: RecentVideoCallOutcome;
  /** Only for `answered`. */
  duration_seconds: number | null;
  /** Everybody but me, in invitation order. */
  people: { user_id: string; name: string; role: string; is_staff: boolean }[];
}

export async function fetchRecentVideoCalls(): Promise<RecentVideoCall[]> {
  const body = await apiFetch<{ calls: RecentVideoCall[] }>("/video-calls/recent", FRESH);
  return body.calls;
}

/** `CallablePerson` of `GET /video-calls/callable`: a colleague, or a patient's login with the patients I share with it. */
export interface CallablePerson {
  id: string;
  name: string;
  role: string;
  is_staff: boolean;
  shared_patients?: { id: string; name: string; patient_id: string | null }[];
}

export async function fetchCallablePeople(search: string): Promise<CallablePerson[]> {
  const body = await apiFetch<{ people: CallablePerson[] }>(
    `/video-calls/callable?search=${encodeURIComponent(search)}`,
    FRESH,
  );
  return body.people;
}

/** The invitees named by a 403 `video_call_invitees_not_allowed`; `[]` for any other error. */
export function refusedUserIds(error: unknown): string[] {
  if (typeof error !== "object" || error === null) return [];
  const { status, body } = error as { status?: unknown; body?: { code?: unknown; refused_user_ids?: unknown } | null };
  if (status !== 403 || body?.code !== "video_call_invitees_not_allowed") return [];
  const ids = body.refused_user_ids;
  return Array.isArray(ids) ? ids.filter((id): id is string => typeof id === "string") : [];
}

export function joinVideoCall(id: string): Promise<VideoCallJoin> {
  return apiFetch<VideoCallJoin>(`/video-calls/${encodeURIComponent(id)}/join`, { method: "POST" });
}

export async function leaveVideoCall(id: string): Promise<void> {
  await apiFetch<void>(`/video-calls/${encodeURIComponent(id)}/leave`, { method: "POST" });
}

export async function declineVideoCall(id: string): Promise<void> {
  await apiFetch<void>(`/video-calls/${encodeURIComponent(id)}/decline`, { method: "POST" });
}

export async function endVideoCall(id: string): Promise<void> {
  await apiFetch<void>(`/video-calls/${encodeURIComponent(id)}/end`, { method: "POST" });
}

/** The media server, at the same origin under `/livekit`. */
export function livekitUrl(loc: Pick<Location, "protocol" | "host">): string {
  return `${loc.protocol === "http:" ? "ws" : "wss"}://${loc.host}/livekit`;
}
