import { apiFetch } from "@/lib/api";

/** `CallView` of `crates/server/src/video/calls.rs`. */
export type VideoCallKind = "direct" | "group";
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

export function createVideoCall(input: { peerUserId: string; patientId?: string | null }): Promise<VideoCall> {
  return apiFetch<VideoCall>("/video-calls", {
    method: "POST",
    body: JSON.stringify({ peer_user_id: input.peerUserId, patient_id: input.patientId ?? null }),
  });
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
