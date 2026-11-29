import {
  apiFetch,
  apiFetchFile,
  clearApiCache,
  getWebSocketAccessToken,
  openAuthenticatedApiWebSocket,
} from "@/lib/api";

import { chatAttachmentMime } from "../model/attachments";
import type { Conversation, Message, UserItem } from "../model/types";
import { notifyChatRead } from "@/lib/chat-read-events";

type JsonPayload = Record<string, unknown>;

export type SentMessageReceipt = {
  ok: boolean;
  id: string;
  created_at: string;
  expires_at?: string | null;
  client_message_id?: string | null;
  patient_id?: string | null;
  duplicate?: boolean;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function parseSentMessageReceipt(value: unknown): SentMessageReceipt {
  if (
    !isRecord(value) ||
    value.ok !== true ||
    typeof value.id !== "string" ||
    !value.id ||
    typeof value.created_at !== "string" ||
    !value.created_at ||
    Number.isNaN(Date.parse(value.created_at)) ||
    (value.expires_at !== undefined &&
      value.expires_at !== null &&
      (typeof value.expires_at !== "string" || Number.isNaN(Date.parse(value.expires_at)))) ||
    (value.client_message_id !== undefined &&
      value.client_message_id !== null &&
      typeof value.client_message_id !== "string") ||
    (value.patient_id !== undefined &&
      value.patient_id !== null &&
      typeof value.patient_id !== "string") ||
    (value.duplicate !== undefined && typeof value.duplicate !== "boolean")
  ) {
    throw new Error("Invalid message delivery receipt");
  }
  return value as SentMessageReceipt;
}

export function fetchConversations() {
  return apiFetch<Conversation[]>("/messages/conversations", { cache: "no-store" });
}

export async function fetchLatestPeerMessage(peerId: string) {
  const messages = await apiFetch<Message[]>(`/messages/${encodeURIComponent(peerId)}?limit=1`, { cache: "no-store" });
  return messages[0];
}

export function fetchPeerMessages(
  peerId: string,
  before?: Pick<Message, "created_at" | "id">,
) {
  const params = new URLSearchParams({ limit: "100" });
  if (before) {
    params.set("before_created_at", before.created_at);
    params.set("before_id", before.id);
  }
  return apiFetch<Message[]>(`/messages/${peerId}?${params.toString()}`, { cache: "no-store" });
}

export async function markPeerMessagesRead(peerId: string) {
  const receipt = await apiFetch(`/messages/${peerId}/read`, { method: "POST" });
  notifyChatRead();
  return receipt;
}

export async function markAllMessagesRead() {
  await apiFetch("/messages/read-all", { method: "POST" });
  clearApiCache("/messages/unread-total");
  clearApiCache("/messages/conversations");
  notifyChatRead();
}

export function fetchAllowedPeers(searchTerm: string) {
  const query = searchTerm.trim()
    ? `/messages/allowed-peers?search=${encodeURIComponent(searchTerm.trim())}`
    : "/messages/allowed-peers";
  return apiFetch<UserItem[]>(query);
}

/**
 * One person the user may chat with, by id (a `/chat?peer=` deep link before
 * any conversation exists). `null` when the server does not offer this person:
 * the user may not chat with them. The result is filtered here too, so an
 * older server that ignores `id` still answers correctly.
 */
export async function fetchAllowedPeer(peerId: string) {
  const peers = await apiFetch<UserItem[]>(
    `/messages/allowed-peers?id=${encodeURIComponent(peerId)}`,
    { cache: "no-store" },
  );
  return peers.find((peer) => peer.id === peerId) ?? null;
}

export async function sendPeerMessage(peerId: string, payload: JsonPayload) {
  const receipt = await apiFetch<unknown>(`/messages/${peerId}`, {
    method: "POST",
    body: JSON.stringify(payload),
  });
  return parseSentMessageReceipt(receipt);
}

export async function uploadPeerAttachment(peerId: string, formData: FormData) {
  const rawReceipt = await apiFetch<unknown>(`/messages/${peerId}/upload`, {
    method: "POST",
    body: formData,
    timeoutMs: 120_000,
  });
  const receipt = parseSentMessageReceipt(rawReceipt);
  if (!isRecord(rawReceipt) || typeof rawReceipt.attachment_key !== "string" || !rawReceipt.attachment_key) {
    throw new Error("Invalid attachment delivery receipt");
  }
  clearApiCache();
  return { ...receipt, attachment_key: rawReceipt.attachment_key };
}

/** Hands the decrypted text of an old end-to-end message back to the server once,
 * together with the per-message AES-256-GCM key (`e2eKey`) so the server can
 * cryptographically verify the stored ciphertext before replacing it. */
export async function convertMessageFromE2E(messageId: string, text: string, e2eKey: string) {
  await apiFetch(`/messages/${encodeURIComponent(messageId)}/convert-from-e2e`, {
    method: "POST",
    body: JSON.stringify({ text, e2e_key: e2eKey }),
  });
}

/** Hands the decrypted bytes of an old end-to-end attachment back to the server once,
 * together with the per-message AES-256-GCM key (`e2eKey`) for cryptographic verification. */
export async function convertAttachmentFromE2E(
  messageId: string,
  bytes: Uint8Array,
  filename: string,
  e2eKey: string,
) {
  const formData = new FormData();
  formData.append("file", new Blob([Uint8Array.from(bytes)], { type: chatAttachmentMime(filename) }), filename);
  formData.append("e2e_key", e2eKey);
  await apiFetch(`/messages/${encodeURIComponent(messageId)}/convert-attachment-from-e2e`, {
    method: "POST",
    body: formData,
    timeoutMs: 120_000,
  });
  clearApiCache();
}

export async function deletePeerMessage(peerId: string, messageId: string) {
  await apiFetch(`/messages/${peerId}/${messageId}`, { method: "DELETE" });
  clearApiCache();
}

export async function downloadMessageAttachmentBytes(fileKey: string) {
  const { blob } = await apiFetchFile(`/messages/file/${encodeURIComponent(fileKey)}`, { timeoutMs: 120_000 });
  return blob.arrayBuffer();
}

export async function openMessagesSocket() {
  const token = await getWebSocketAccessToken();
  if (!token) return null;
  return openAuthenticatedApiWebSocket("/messages/ws", token);
}
