import {
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type RefObject,
  type SetStateAction,
} from "react";

import type { Translations } from "@/lib/i18n";

import {
  deletePeerMessage,
  fetchPeerMessages,
  sendPeerMessage,
  uploadPeerAttachment,
  type SentMessageReceipt,
} from "../data/chat-api";
import {
  CHAT_ATTACHMENT_MAX_COUNT,
  chatAttachmentMime,
  chatAttachmentProblem,
  type PendingChatAttachment,
} from "./attachments";
import { mergeChatMessages, reconcileChatMessages } from "./chat-model";
import type {
  ChatAttachmentUploadProgress,
  ChatDraft,
  ChatPagePatch,
  ChatUploadAttempt,
} from "./chat-page-state";
import { buildAttachmentFormData, buildTextMessagePayload } from "./outgoing";
import type { Message } from "./types";

export function useChatDelivery({
  t,
  myId,
  activePeer,
  input,
  pendingFiles,
  messageTimerSeconds,
  deleteTarget,
  deletingMessageId,
  needsPatientSelection,
  effectivePatientId,
  activePeerRef,
  messageRequestIdRef,
  scrollToBottomRef,
  outboxRef,
  draftRef,
  dispatchChatState,
  setInput,
  setMessages,
  setPendingFiles,
  setMessageTimerSeconds,
  setSecureStatus,
  setSending,
  setDeleteTarget,
  setDeletingMessageId,
  hydrateMessages,
  loadConversations,
  loadMessagesForPeer,
}: {
  t: Translations;
  myId: string;
  activePeer: string | null;
  input: string;
  pendingFiles: PendingChatAttachment[];
  messageTimerSeconds: number;
  deleteTarget: Message | null;
  deletingMessageId: string | null;
  needsPatientSelection: boolean;
  effectivePatientId: string | undefined;
  activePeerRef: RefObject<string | null>;
  messageRequestIdRef: RefObject<number>;
  scrollToBottomRef: RefObject<boolean>;
  outboxRef: RefObject<Map<string, Message>>;
  draftRef: RefObject<Map<string, ChatDraft>>;
  dispatchChatState: Dispatch<ChatPagePatch>;
  setInput: (value: SetStateAction<string>) => void;
  setMessages: (value: SetStateAction<Message[]>) => void;
  setPendingFiles: (value: SetStateAction<PendingChatAttachment[]>) => void;
  setMessageTimerSeconds: (value: SetStateAction<number>) => void;
  setSecureStatus: (value: SetStateAction<string | null>) => void;
  setSending: (value: SetStateAction<boolean>) => void;
  setDeleteTarget: (value: SetStateAction<Message | null>) => void;
  setDeletingMessageId: (value: SetStateAction<string | null>) => void;
  hydrateMessages: (peerId: string, rawMessages: Message[]) => Promise<Message[]>;
  loadConversations: () => Promise<void>;
  loadMessagesForPeer: (
    peerId: string,
    markRead?: boolean,
    preserveHistory?: boolean,
  ) => Promise<void>;
}) {
  const uploadAttemptRef = useRef(new Map<string, ChatUploadAttempt>());
  const sendLockRef = useRef(false);
  const [attachmentUpload, setAttachmentUpload] = useState<ChatAttachmentUploadProgress | null>(
    null,
  );

  const canAcceptFiles = () => Boolean(activePeer && !sendLockRef.current);

  const addPendingFiles = (files: File[]) => {
    if (!activePeer || sendLockRef.current || !files.length) return;
    const additions: PendingChatAttachment[] = [];
    const errors: string[] = [];
    const overLimit: string[] = [];
    for (const file of files) {
      const problem = chatAttachmentProblem(file);
      if (problem) {
        errors.push(
          file.name +
            ": " +
            (problem === "size"
              ? t.chat_attachment_too_large
              : problem === "name"
                ? t.chat_attachment_name_invalid
                : t.chat_attachment_type_blocked),
        );
        continue;
      }
      if (
        [...pendingFiles, ...additions].some(
          (entry) =>
            entry.file.name === file.name &&
            entry.file.size === file.size &&
            entry.file.lastModified === file.lastModified,
        )
      ) {
        continue;
      }
      if (pendingFiles.length + additions.length >= CHAT_ATTACHMENT_MAX_COUNT) {
        overLimit.push(file.name);
        continue;
      }
      additions.push({ id: crypto.randomUUID(), file });
    }
    if (overLimit.length) {
      errors.push(t.chat_attachments_not_added.replace("{names}", overLimit.join(", ")));
    }
    setPendingFiles((current) => [...current, ...additions]);
    setSecureStatus(errors.length ? errors.join(" ") : null);
  };

  const removePendingFile = (fileId: string) => {
    uploadAttemptRef.current.delete(fileId);
    setPendingFiles((current) => current.filter((item) => item.id !== fileId));
  };

  const finishAttachmentDraft = (peerId: string, fileId: string, caption: string) => {
    const update = (draft: ChatDraft) => {
      const remaining = draft.pendingFiles.filter((entry) => entry.id !== fileId);
      return {
        pendingFiles: remaining,
        input: caption && draft.input.trim() === caption ? "" : draft.input,
        messageTimerSeconds: remaining.length ? draft.messageTimerSeconds : 0,
      };
    };
    const savedDraft = draftRef.current.get(peerId);
    if (savedDraft) draftRef.current.set(peerId, { ...savedDraft, ...update(savedDraft) });
    if (activePeerRef.current === peerId) dispatchChatState((current) => update(current));
  };

  const applyDeliveryReceipt = (
    peerId: string,
    clientMessageId: string,
    receipt: SentMessageReceipt,
  ) => {
    const pending = outboxRef.current.get(clientMessageId);
    if (pending) {
      outboxRef.current.set(clientMessageId, {
        ...pending,
        id: receipt.id,
        created_at: receipt.created_at,
        expires_at: receipt.expires_at ?? null,
        delivery_state: undefined,
      });
    }
    if (activePeerRef.current !== peerId) return;
    messageRequestIdRef.current += 1;
    setMessages((current) =>
      current.map((message) =>
        message.client_message_id === clientMessageId
          ? {
              ...message,
              id: receipt.id,
              created_at: receipt.created_at,
              expires_at: receipt.expires_at ?? message.expires_at,
              delivery_state: undefined,
            }
          : message,
      ),
    );
  };

  const deliverTextMessage = async (message: Message) => {
    const peerId = message.to_user;
    const clientMessageId = message.client_message_id;
    const text = message.message?.trim();
    if (!clientMessageId || !text) return;

    try {
      const receipt = await sendPeerMessage(
        peerId,
        buildTextMessagePayload(
          text,
          clientMessageId,
          message.retry_expires_in_seconds,
          message.patient_id,
        ),
      );

      applyDeliveryReceipt(peerId, clientMessageId, receipt);
      if (activePeerRef.current === peerId) {
        setSecureStatus(null);
        void loadMessagesForPeer(peerId).catch(() => undefined);
      }
      void loadConversations();
    } catch {
      try {
        const serverMessages = await fetchPeerMessages(peerId);
        if (serverMessages.some((item) => item.client_message_id === clientMessageId)) {
          const hydrated = await hydrateMessages(peerId, serverMessages);
          outboxRef.current.delete(clientMessageId);
          if (activePeerRef.current === peerId) {
            setMessages((current) => reconcileChatMessages(current, hydrated));
            setSecureStatus(null);
          }
          void loadConversations();
          return;
        }
      } catch {
        // Retry button keeps the idempotency key and can safely resend.
      }
      outboxRef.current.set(clientMessageId, { ...message, delivery_state: "failed" });
      if (activePeerRef.current === peerId) {
        setMessages((current) =>
          current.map((item) =>
            item.client_message_id === clientMessageId
              ? { ...item, delivery_state: "failed" }
              : item,
          ),
        );
        setSecureStatus(t.chat_message_send_failed);
      }
    } finally {
      sendLockRef.current = false;
      setSending(false);
    }
  };

  const retryTextMessage = async (message: Message) => {
    if (sendLockRef.current || message.delivery_state !== "failed") return;
    sendLockRef.current = true;
    setSending(true);
    if (message.client_message_id) {
      outboxRef.current.set(message.client_message_id, {
        ...message,
        delivery_state: "sending",
      });
    }
    setMessages((current) =>
      current.map((item) =>
        item.client_message_id === message.client_message_id
          ? { ...item, delivery_state: "sending" }
          : item,
      ),
    );
    await deliverTextMessage({ ...message, delivery_state: "sending" });
  };

  const confirmDeleteMessage = async () => {
    if (!deleteTarget || !activePeer || deletingMessageId) return;
    if (deleteTarget.id.startsWith("local-")) {
      if (deleteTarget.client_message_id) {
        outboxRef.current.delete(deleteTarget.client_message_id);
      }
      setMessages((current) => current.filter((message) => message.id !== deleteTarget.id));
      setDeleteTarget(null);
      return;
    }

    setDeletingMessageId(deleteTarget.id);
    try {
      await deletePeerMessage(activePeer, deleteTarget.id);
      setMessages((current) => current.filter((message) => message.id !== deleteTarget.id));
      setDeleteTarget(null);
      setSecureStatus(null);
      void loadConversations();
    } catch {
      setSecureStatus(t.chat_message_delete_failed);
    } finally {
      setDeletingMessageId(null);
    }
  };

  const handleSend = async (e: FormEvent) => {
    e.preventDefault();
    if (
      !activePeer ||
      sendLockRef.current ||
      needsPatientSelection ||
      (!input.trim() && !pendingFiles.length)
    ) {
      return;
    }

    if (pendingFiles.length) {
      const peerId = activePeer;
      const queued = pendingFiles;
      const caption = input.trim();
      const targetPatientId = effectivePatientId;
      setSending(true);
      sendLockRef.current = true;
      try {
        for (let index = 0; index < queued.length; index += 1) {
          const entry = queued[index];
          const entryCaption = index === 0 ? caption : "";
          setAttachmentUpload({
            peerId,
            fileId: entry.id,
            index: index + 1,
            total: queued.length,
            name: entry.file.name,
          });
          let attempt = uploadAttemptRef.current.get(entry.id);
          if (
            !attempt ||
            attempt.caption !== entryCaption ||
            attempt.timer !== messageTimerSeconds ||
            attempt.patientId !== targetPatientId
          ) {
            attempt = {
              id: crypto.randomUUID(),
              caption: entryCaption,
              timer: messageTimerSeconds,
              patientId: targetPatientId,
            };
            uploadAttemptRef.current.set(entry.id, attempt);
          }
          attempt.formData ??= buildAttachmentFormData({
            file: entry.file,
            caption: entryCaption,
            clientMessageId: attempt.id,
            expiresInSeconds: messageTimerSeconds,
            patientId: targetPatientId,
          });
          const receipt = await uploadPeerAttachment(peerId, attempt.formData);
          const delivered: Message = {
            id: receipt.id,
            client_message_id: attempt.id,
            created_at: receipt.created_at,
            expires_at: receipt.expires_at ?? null,
            from_user: myId,
            to_user: peerId,
            patient_id: receipt.patient_id ?? targetPatientId ?? null,
            message: entryCaption || null,
            is_e2e: false,
            is_read: false,
            read_at: null,
            attachment_key: receipt.attachment_key,
            attachment_filename: entry.file.name,
            attachment_mime: chatAttachmentMime(entry.file.name),
            attachment_size: entry.file.size,
            attachment_is_e2e: false,
          };
          outboxRef.current.set(attempt.id, delivered);
          if (activePeerRef.current === peerId) {
            messageRequestIdRef.current += 1;
            scrollToBottomRef.current = true;
            setMessages((current) => mergeChatMessages(current, [delivered]));
            setSecureStatus(null);
          }
          uploadAttemptRef.current.delete(entry.id);
          finishAttachmentDraft(peerId, entry.id, entryCaption);
        }
      } catch {
        if (activePeerRef.current === peerId) setSecureStatus(t.chat_attachment_send_failed);
      } finally {
        sendLockRef.current = false;
        setSending(false);
        setAttachmentUpload(null);
        void loadConversations();
        if (activePeerRef.current === peerId) {
          void loadMessagesForPeer(peerId).catch(() => undefined);
        }
      }
      return;
    }

    if (!input.trim()) return;
    sendLockRef.current = true;
    setSending(true);
    const msg = input.trim();
    const clientMessageId = crypto.randomUUID();
    const peerId = activePeer;
    const targetPatientId = effectivePatientId;
    const createdAt = new Date().toISOString();
    const optimisticMessage: Message = {
      id: `local-${clientMessageId}`,
      from_user: myId,
      to_user: peerId,
      patient_id: targetPatientId ?? null,
      message: msg,
      is_e2e: false,
      is_read: false,
      read_at: null,
      created_at: createdAt,
      expires_at: null,
      client_message_id: clientMessageId,
      delivery_state: "sending",
      retry_expires_in_seconds: messageTimerSeconds || undefined,
      attachment_filename: null,
      attachment_mime: null,
      attachment_size: null,
      attachment_key: null,
    };
    setInput("");
    setMessageTimerSeconds(0);
    draftRef.current.delete(peerId);
    outboxRef.current.set(clientMessageId, optimisticMessage);
    scrollToBottomRef.current = true;
    dispatchChatState({ showScrollToLatest: false });
    setMessages((current) => [optimisticMessage, ...current]);
    await deliverTextMessage(optimisticMessage);
  };

  return {
    attachmentUpload,
    canAcceptFiles,
    addPendingFiles,
    removePendingFile,
    handleSend,
    retryTextMessage,
    confirmDeleteMessage,
  };
}
