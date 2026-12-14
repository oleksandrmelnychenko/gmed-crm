import type { SetStateAction } from "react";

import { formatAppDate, formatAppTime } from "@/lib/app-time-zone";
import type { Translations } from "@/lib/i18n";
import { formatPortalTimestamp } from "@/lib/portal-datetime";

import type { PendingChatAttachment } from "./attachments";
import type { ChatSharedPatient, Conversation, Message, UserItem } from "./types";

export type ChatConnectionStatus = "connecting" | "connected" | "reconnecting" | "offline";

export const CHAT_TIMER_OPTIONS = [0, 60, 60 * 60, 24 * 60 * 60, 7 * 24 * 60 * 60] as const;

export type ChatDraft = {
  input: string;
  pendingFiles: PendingChatAttachment[];
  messageTimerSeconds: number;
  selectedPatientId?: string;
};

export type ChatUploadAttempt = {
  caption: string;
  timer: number;
  patientId?: string;
  id: string;
  formData?: FormData;
};

export type ChatAttachmentUploadProgress = {
  peerId: string;
  fileId: string;
  index: number;
  total: number;
  name: string;
};

export type RoutePeerLookup = UserItem | "refused" | "failed";

export type ChatPageState = {
  conversations: Conversation[];
  messages: Message[];
  activePeer: string | null;
  activeName: string;
  activeRole: string;
  input: string;
  loading: boolean;
  messageLoading: boolean;
  olderMessagesLoading: boolean;
  hasOlderMessages: boolean;
  connectionStatus: ChatConnectionStatus;
  sending: boolean;
  conversationError: boolean;
  messageError: boolean;
  userError: boolean;
  search: string;
  messageSearch: string;
  showNewChat: boolean;
  allUsers: UserItem[];
  userSearch: string;
  pendingFiles: PendingChatAttachment[];
  secureStatus: string | null;
  messageTimerSeconds: number;
  deleteTarget: Message | null;
  deletingMessageId: string | null;
  expiryClock: number;
  usersLoading: boolean;
  showScrollToLatest: boolean;
};

export type ChatPagePatch =
  | Partial<ChatPageState>
  | ((current: ChatPageState) => Partial<ChatPageState>);

export function createInitialChatPageState(): ChatPageState {
  return {
    conversations: [],
    messages: [],
    activePeer: null,
    activeName: "",
    activeRole: "",
    input: "",
    loading: true,
    messageLoading: false,
    olderMessagesLoading: false,
    hasOlderMessages: false,
    connectionStatus: "connecting",
    sending: false,
    conversationError: false,
    messageError: false,
    userError: false,
    search: "",
    messageSearch: "",
    showNewChat: false,
    allUsers: [],
    userSearch: "",
    pendingFiles: [],
    secureStatus: null,
    messageTimerSeconds: 0,
    deleteTarget: null,
    deletingMessageId: null,
    expiryClock: Date.now(),
    usersLoading: false,
    showScrollToLatest: false,
  };
}

export function chatPageReducer(state: ChatPageState, patch: ChatPagePatch): ChatPageState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function createChatPageFieldPatch<K extends keyof ChatPageState>(
  field: K,
  value: SetStateAction<ChatPageState[K]>,
): ChatPagePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: ChatPageState[K]) => ChatPageState[K])(current[field])
        : value;
    return { [field]: nextValue } as Partial<ChatPageState>;
  };
}

export function formatSharedPatient(patient: ChatSharedPatient) {
  return patient.patient_id ? `${patient.name} (${patient.patient_id})` : patient.name;
}

export function portalChatTime(iso: string) {
  return (
    (formatAppDate(iso) === formatAppDate(new Date())
      ? formatAppTime(iso)
      : formatPortalTimestamp(iso)) || "—"
  );
}

export function formatChatDay(iso: string) {
  return formatAppDate(iso) || iso.slice(0, 10);
}

export function formatMessageExpiry(iso: string, lang: "de" | "ru", now: number) {
  const remainingSeconds = Math.max(0, Math.ceil((new Date(iso).getTime() - now) / 1000));
  const formatter = new Intl.RelativeTimeFormat(lang === "de" ? "de-DE" : "ru-RU", {
    numeric: "always",
  });
  if (remainingSeconds < 60) return formatter.format(remainingSeconds, "second");
  if (remainingSeconds < 3600) return formatter.format(Math.ceil(remainingSeconds / 60), "minute");
  if (remainingSeconds < 86400) return formatter.format(Math.ceil(remainingSeconds / 3600), "hour");
  return formatter.format(Math.ceil(remainingSeconds / 86400), "day");
}

export function formatMessageTimerLabel(seconds: number, t: Translations) {
  if (seconds === 60) return t.chat_message_timer_minute;
  if (seconds === 60 * 60) return t.chat_message_timer_hour;
  if (seconds === 24 * 60 * 60) return t.chat_message_timer_day;
  if (seconds === 7 * 24 * 60 * 60) return t.chat_message_timer_week;
  return t.chat_message_timer_off;
}
