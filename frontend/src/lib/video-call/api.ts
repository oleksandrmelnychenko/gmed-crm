import { apiFetch, apiFetchFile } from "@/lib/api";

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
export type VideoCallParticipantState = "invited" | "present" | "declined" | "left" | "busy";
export type VideoCallRecordingConsent = "granted" | "declined";

export interface VideoCallRecordingState {
  requested_by: string | null;
  requested_at: string | null;
  all_present_consented: boolean;
}

export interface VideoCallParticipant {
  user_id: string;
  name: string;
  role: string;
  is_staff: boolean;
  state: VideoCallParticipantState;
  /** Who last invited this person, including a return invitation to the initial caller. */
  invited_by: string | null;
  /** When this person was last invited (create, add, «Позвонить ещё раз»), RFC 3339. */
  invited_at: string;
  /** Explicit § 201 StGB recording consent for the current recording request. */
  recording_consent?: VideoCallRecordingConsent | null;
}

export interface AppointmentVideoCallSummary {
  id: string;
  state: VideoCallState;
  ended_at: string | null;
  end_reason: VideoCallEndReason | null;
  duration_seconds: number | null;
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
  appointment_id?: string | null;
  lead_id?: string | null;
  initiator_user_id: string | null;
  participants: VideoCallParticipant[];
  /** Whether the viewer may end the call for everyone. */
  can_end: boolean;
  recording?: VideoCallRecordingState;
}

export interface VideoCallJoin {
  /** The 45-second LiveKit token: keep it in memory for the `connect` only. */
  token: string;
  /** Per-call 256-bit base64 E2EE key: kept in worker memory only, never sent to LiveKit. */
  e2ee_key?: string;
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

/** Opens (or creates) the video call for an online appointment. */
export function openAppointmentCall(appointmentId: string): Promise<VideoCall> {
  return apiFetch<VideoCall>(`/video-calls/appointments/${encodeURIComponent(appointmentId)}`, {
    method: "POST",
  });
}

/** Starts (or reuses) a video call to a lead's active cabinet login(s). */
export function createLeadVideoCall(leadId: string): Promise<VideoCall> {
  return apiFetch<VideoCall>("/video-calls", {
    method: "POST",
    body: JSON.stringify({ lead_id: leadId }),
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
  /** Everybody but me (or all participants in CEO `scope=all`), in invitation order. */
  people: { user_id: string; name: string; role: string; is_staff: boolean }[];
  title?: string | null;
  has_notes?: boolean;
  recording_count?: number;
  patient_id?: string | null;
  appointment_id?: string | null;
  lead_id?: string | null;
  can_edit?: boolean;
  can_delete?: boolean;
}

export interface FetchRecentVideoCallsParams {
  search?: string;
  scope?: "mine" | "all";
  outcome?: string;
  hasRecording?: boolean;
  limit?: number;
  /** The `next` of the page before. */
  after?: RecentVideoCallsCursor;
}

export interface RecentVideoCallsCursor {
  before: string;
  before_id: string;
}

export interface RecentVideoCallsPage {
  calls: RecentVideoCall[];
  /** Where the next page starts; `null` at the end of the list. */
  next: RecentVideoCallsCursor | null;
}

export async function fetchRecentVideoCalls(params?: FetchRecentVideoCallsParams): Promise<RecentVideoCallsPage> {
  const query = new URLSearchParams();
  if (params?.search?.trim()) query.set("search", params.search.trim());
  if (params?.scope === "all") query.set("scope", "all");
  if (params?.outcome?.trim()) query.set("outcome", params.outcome.trim());
  if (params?.hasRecording) query.set("has_recording", "true");
  if (params?.limit) query.set("limit", String(params.limit));
  if (params?.after) {
    query.set("before", params.after.before);
    query.set("before_id", params.after.before_id);
  }
  const suffix = query.toString();
  const body = await apiFetch<{ calls: RecentVideoCall[]; next?: RecentVideoCallsCursor | null }>(
    suffix ? `/video-calls/recent?${suffix}` : "/video-calls/recent",
    FRESH,
  );
  return { calls: body.calls, next: body.next ?? null };
}

export interface VideoCallPresenceSession {
  joined_at: string;
  left_at: string | null;
}

export interface VideoCallDetailedParticipant extends VideoCallParticipant {
  sessions: VideoCallPresenceSession[];
}

export interface VideoCallRecording {
  id: string;
  call_id: string;
  recorded_by: string | null;
  recorded_by_name: string | null;
  mime_type: string;
  size_bytes: number;
  duration_seconds: number | null;
  consent_count: number;
  created_at: string;
}

/** The sections of the medical record a piece of the notes can go to, in the order of the buttons. */
export const VIDEO_CALL_RECORD_TARGETS = [
  "complaints",
  "anamnese_aktuelle",
  "diagnosis",
  "anamnese_vorgeschichte",
  "anamnese_familie",
  "anamnese_sozial",
  "anamnese_vegetative",
] as const;
export type VideoCallRecordTarget = (typeof VIDEO_CALL_RECORD_TARGETS)[number];

/** What went from a call into the patient's medical record. */
export interface VideoCallClinicalEntry {
  id: string;
  target: VideoCallRecordTarget;
  text: string;
  created_by_name: string | null;
  created_at: string;
}

export interface VideoCallDetails {
  id: string;
  kind: VideoCallKind;
  state: VideoCallState;
  end_reason: VideoCallEndReason | null;
  created_at: string;
  staff_joined_at: string | null;
  ended_at: string | null;
  duration_seconds: number | null;
  patient_id: string | null;
  appointment_id?: string | null;
  lead_id?: string | null;
  initiator_user_id: string | null;
  title: string | null;
  notes: string | null;
  notes_updated_at: string | null;
  notes_updated_by_name: string | null;
  participants: VideoCallDetailedParticipant[];
  recordings: VideoCallRecording[];
  clinical_entries: VideoCallClinicalEntry[];
  can_edit: boolean;
  can_delete: boolean;
  can_end: boolean;
}

export function fetchVideoCallDetails(id: string): Promise<VideoCallDetails> {
  return apiFetch<VideoCallDetails>(`/video-calls/${encodeURIComponent(id)}/details`, FRESH);
}

export function updateVideoCallMetadata(
  id: string,
  /** `notes_base`: the notes the edit started from; other ones on the server refuse it (`video_call_notes_changed`). */
  input: { title?: string | null; notes?: string | null; notes_base?: string },
): Promise<VideoCallDetails> {
  return apiFetch<VideoCallDetails>(`/video-calls/${encodeURIComponent(id)}`, {
    method: "PATCH",
    body: JSON.stringify(input),
  });
}

/**
 * Adds `text` to the medical record of the call's patient (the server takes the patient from the call).
 * Sending the same `entryId` again writes nothing twice.
 */
export async function addVideoCallClinicalEntry(
  id: string,
  entryId: string,
  target: VideoCallRecordTarget,
  text: string,
): Promise<void> {
  await apiFetch(`/video-calls/${encodeURIComponent(id)}/clinical-entries`, {
    method: "POST",
    body: JSON.stringify({ id: entryId, target, text }),
  });
}

export async function deleteVideoCall(id: string): Promise<void> {
  await apiFetch<void>(`/video-calls/${encodeURIComponent(id)}`, { method: "DELETE" });
}

export function requestVideoCallRecording(id: string): Promise<VideoCall> {
  return apiFetch<VideoCall>(`/video-calls/${encodeURIComponent(id)}/recording/request`, { method: "POST" });
}

function recordingVersion(requestedAt?: string | null) {
  return requestedAt ? "?requested_at=" + encodeURIComponent(requestedAt) : "";
}

export function respondVideoCallRecordingConsent(
  id: string,
  consent: VideoCallRecordingConsent,
  requestedAt?: string | null,
): Promise<VideoCall> {
  return apiFetch<VideoCall>(`/video-calls/${encodeURIComponent(id)}/recording/consent${recordingVersion(requestedAt)}`, {
    method: "POST",
    body: JSON.stringify({ consent }),
  });
}

export function cancelVideoCallRecording(id: string, requestedAt?: string | null): Promise<VideoCall> {
  return apiFetch<VideoCall>(`/video-calls/${encodeURIComponent(id)}/recording/cancel${recordingVersion(requestedAt)}`, {
    method: "POST",
  });
}

export function uploadVideoCallRecording(
  id: string,
  blob: Blob,
  durationSeconds?: number,
  requestedAt?: string | null,
  /** The people the recorder stood still for: in the call without an answer to the request. */
  pausedFor: readonly string[] = [],
): Promise<VideoCallRecording> {
  const form = new FormData();
  const ext = blob.type.includes("mp4") ? "mp4" : blob.type.includes("ogg") ? "ogg" : "webm";
  form.append("file", blob, `recording.${ext}`);
  if (typeof durationSeconds === "number" && Number.isFinite(durationSeconds) && durationSeconds >= 0) {
    form.append("duration_seconds", String(Math.round(durationSeconds)));
  }
  if (pausedFor.length) form.append("paused_for", JSON.stringify(pausedFor));
  return apiFetch<VideoCallRecording>(`/video-calls/${encodeURIComponent(id)}/recordings${recordingVersion(requestedAt)}`, {
    method: "POST",
    body: form,
    timeoutMs: 900_000,
  });
}

export async function fetchVideoCallRecordingBlob(
  callId: string,
  recordingId: string,
  signal?: AbortSignal,
): Promise<{ blob: Blob; contentType: string }> {
  const result = await apiFetchFile(
    `/video-calls/${encodeURIComponent(callId)}/recordings/${encodeURIComponent(recordingId)}/stream`,
    { cache: "no-store", signal, timeoutMs: 120_000 },
  );
  return { blob: result.blob, contentType: result.contentType };
}

export async function deleteVideoCallRecording(callId: string, recordingId: string): Promise<void> {
  await apiFetch<void>(
    `/video-calls/${encodeURIComponent(callId)}/recordings/${encodeURIComponent(recordingId)}`,
    { method: "DELETE" },
  );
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
