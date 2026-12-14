import { useCallback, useRef } from "react";

import {
  chatE2EUnavailableText,
  decryptAttachmentFromPeerWithKey,
  decryptMessageFromPeerWithKey,
  fetchMessageKeyByFingerprint,
  getLocalMessageKey,
  importLegacyMessageKeys,
  type MessageKeyEnvelope,
} from "@/lib/chat-e2e";
import type { Lang, Translations } from "@/lib/i18n";

import {
  convertAttachmentFromE2E,
  convertMessageFromE2E,
  downloadMessageAttachmentBytes,
} from "../data/chat-api";
import { chatAttachmentMime } from "./attachments";
import { createE2ERescueQueue, type E2ERescueJob } from "./e2e-rescue";
import type { Message } from "./types";

export function useChatE2E({
  myId,
  lang,
  t,
}: {
  myId: string;
  lang: Lang;
  t: Translations;
}) {
  const peerMessageKeyCacheRef = useRef<Record<string, MessageKeyEnvelope>>({});
  const peerMessageKeyRequestsRef = useRef(
    new Map<string, Promise<MessageKeyEnvelope | null>>(),
  );
  const afterRescueRef = useRef<(job: E2ERescueJob) => void>(() => undefined);
  const rescueQueueRef = useRef<ReturnType<typeof createE2ERescueQueue> | null>(null);

  const getRescueQueue = useCallback(() => {
    rescueQueueRef.current ??= createE2ERescueQueue({
      convertText: convertMessageFromE2E,
      convertAttachment: convertAttachmentFromE2E,
      onConverted: (job) => afterRescueRef.current(job),
    });
    return rescueQueueRef.current;
  }, []);

  const setAfterRescue = useCallback((handler: (job: E2ERescueJob) => void) => {
    afterRescueRef.current = handler;
  }, []);

  const loadPeerMessageKey = useCallback(
    async (peerId: string, fingerprint: string) => {
      const cacheId = `${peerId}:${fingerprint}`;
      const cached = peerMessageKeyCacheRef.current[cacheId];
      if (cached) return cached;
      const pending = peerMessageKeyRequestsRef.current.get(cacheId);
      if (pending) return pending;
      const request = fetchMessageKeyByFingerprint(peerId, fingerprint);
      peerMessageKeyRequestsRef.current.set(cacheId, request);
      try {
        const key = await request;
        if (key) peerMessageKeyCacheRef.current[cacheId] = key;
        return key;
      } finally {
        peerMessageKeyRequestsRef.current.delete(cacheId);
      }
    },
    [],
  );

  const loadLegacyKeys = useCallback(
    async (message: Message) => {
      const mine = message.from_user === myId;
      const ownFingerprint = mine
        ? message.sender_key_fingerprint
        : message.recipient_key_fingerprint;
      const peerFingerprint = mine
        ? message.recipient_key_fingerprint
        : message.sender_key_fingerprint;
      if (!ownFingerprint || !peerFingerprint) return null;
      const localKey = await getLocalMessageKey(myId, ownFingerprint);
      if (!localKey) return null;
      const peerKey = await loadPeerMessageKey(
        mine ? message.to_user : message.from_user,
        peerFingerprint,
      );
      return peerKey ? { localKey, peerKey } : null;
    },
    [loadPeerMessageKey, myId],
  );

  const loadLegacyAttachmentWithKey = useCallback(
    async (message: Message) => {
      if (!message.attachment_key) throw new Error(t.chat_attachment_load_failed);
      await importLegacyMessageKeys(myId).catch(() => undefined);
      const keys = await loadLegacyKeys(message).catch(() => null);
      if (!keys) throw new Error(t.chat_secure_attachment_unavailable);
      let ciphertext: ArrayBuffer;
      try {
        ciphertext = await downloadMessageAttachmentBytes(message.attachment_key);
      } catch {
        throw new Error(t.chat_attachment_load_failed);
      }
      try {
        return await decryptAttachmentFromPeerWithKey(
          message,
          new Uint8Array(ciphertext),
          keys.localKey,
          keys.peerKey,
        );
      } catch {
        throw new Error(t.chat_secure_attachment_decrypt_failed);
      }
    },
    [
      loadLegacyKeys,
      myId,
      t.chat_attachment_load_failed,
      t.chat_secure_attachment_unavailable,
      t.chat_secure_attachment_decrypt_failed,
    ],
  );

  const queueLegacyRescue = useCallback(
    (peerId: string, message: Message, textKeyBase64?: string) => {
      if (message.id.startsWith("local-")) return;
      const queue = getRescueQueue();
      const text = message.message;
      if (message.is_e2e && !message.decryption_failed && text?.trim() && textKeyBase64) {
        queue.enqueue({
          kind: "text",
          peerId,
          messageId: message.id,
          text,
          e2eKey: textKeyBase64,
        });
      }
      if (message.attachment_is_e2e && message.attachment_key) {
        queue.enqueue({
          kind: "attachment",
          peerId,
          messageId: message.id,
          filename: message.attachment_filename || "attachment",
          load: () => loadLegacyAttachmentWithKey(message),
        });
      }
    },
    [getRescueQueue, loadLegacyAttachmentWithKey],
  );

  const hydrateMessages = useCallback(
    async (peerId: string, rawMessages: Message[]) => {
      if (!rawMessages.some((message) => message.is_e2e || message.attachment_is_e2e)) {
        return rawMessages;
      }
      await importLegacyMessageKeys(myId).catch(() => undefined);
      const unavailable = chatE2EUnavailableText(lang);
      const hydrated = await Promise.all(
        rawMessages.map(async (message) => {
          if (!message.is_e2e && !message.attachment_is_e2e) {
            return { message, readable: false, textKeyBase64: undefined as string | undefined };
          }
          const keys = await loadLegacyKeys(message).catch(() => null);
          if (!message.is_e2e) {
            return {
              message,
              readable: Boolean(keys),
              textKeyBase64: undefined as string | undefined,
            };
          }
          if (keys) {
            try {
              const { text, keyBase64 } = await decryptMessageFromPeerWithKey(
                message,
                keys.localKey,
                keys.peerKey,
              );
              return {
                message: { ...message, message: text, decryption_failed: false },
                readable: true,
                textKeyBase64: keyBase64,
              };
            } catch {
              // Falls through to placeholder below.
            }
          }
          return {
            message: { ...message, message: unavailable, decryption_failed: true },
            readable: false,
            textKeyBase64: undefined as string | undefined,
          };
        }),
      );
      for (const { message, readable, textKeyBase64 } of hydrated) {
        if (readable) queueLegacyRescue(peerId, message, textKeyBase64);
      }
      return hydrated.map(({ message }) => message);
    },
    [lang, loadLegacyKeys, myId, queueLegacyRescue],
  );

  const loadAttachmentBlob = useCallback(
    async (message: Message) => {
      if (!message.attachment_key) throw new Error(t.chat_attachment_load_failed);
      let bytes: ArrayBuffer | Uint8Array<ArrayBuffer>;
      if (message.attachment_is_e2e) {
        const decrypted = await loadLegacyAttachmentWithKey(message);
        bytes = decrypted.bytes.slice();
      } else {
        try {
          bytes = await downloadMessageAttachmentBytes(message.attachment_key);
        } catch {
          throw new Error(t.chat_attachment_load_failed);
        }
      }
      return new Blob([bytes], { type: chatAttachmentMime(message.attachment_filename ?? "") });
    },
    [loadLegacyAttachmentWithKey, t.chat_attachment_load_failed],
  );

  return {
    setAfterRescue,
    hydrateMessages,
    loadAttachmentBlob,
  };
}
