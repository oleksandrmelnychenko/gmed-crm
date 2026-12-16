import type { RefObject, UIEvent } from "react";
import {
  ArrowDown,
  Check,
  CheckCheck,
  Clock3,
  LoaderCircle,
  MessageSquare,
  RotateCcw,
  Trash2,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { formatAppTime } from "@/lib/app-time-zone";
import type { Lang, Translations } from "@/lib/i18n";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { cn } from "@/lib/utils";

import {
  chatMessageDateKey,
  isSameChatMessageGroup,
  splitChatTextLinks,
  timeAgo,
} from "../model/chat-model";
import {
  formatChatDay,
  formatMessageExpiry,
  formatSharedPatient,
  portalChatTime,
} from "../model/chat-page-state";
import type { ChatSharedPatient, Message } from "../model/types";
import { ChatAttachment } from "./chat-attachment";

export function ChatMessageList({
  t,
  lang,
  myId,
  isPatientUser,
  messagesScrollRef,
  messagesEndRef,
  messagesCount,
  displayMsgs,
  messageLoading,
  messageError,
  messageSearch,
  hasOlderMessages,
  olderMessagesLoading,
  showScrollToLatest,
  expiryClock,
  sending,
  deletingMessageId,
  hasMultipleSharedPatients,
  sharedPatientById,
  loadAttachmentBlob,
  onScroll,
  onRetryMessages,
  onLoadOlder,
  onRetryTextMessage,
  onRequestDelete,
  onScrollToLatest,
}: {
  t: Translations;
  lang: Lang;
  myId: string;
  isPatientUser: boolean;
  messagesScrollRef: RefObject<HTMLDivElement | null>;
  messagesEndRef: RefObject<HTMLDivElement | null>;
  messagesCount: number;
  displayMsgs: Message[];
  messageLoading: boolean;
  messageError: boolean;
  messageSearch: string;
  hasOlderMessages: boolean;
  olderMessagesLoading: boolean;
  showScrollToLatest: boolean;
  expiryClock: number;
  sending: boolean;
  deletingMessageId: string | null;
  hasMultipleSharedPatients: boolean;
  sharedPatientById: Map<string, ChatSharedPatient>;
  loadAttachmentBlob: (message: Message) => Promise<Blob>;
  onScroll: (event: UIEvent<HTMLDivElement>) => void;
  onRetryMessages: () => void;
  onLoadOlder: () => void;
  onRetryTextMessage: (message: Message) => void;
  onRequestDelete: (message: Message) => void;
  onScrollToLatest: () => void;
}) {
  const messageLoadError = messageError ? (
    <div
      role="alert"
      className="mx-auto flex max-w-sm items-center gap-3 rounded-xl border border-destructive/30 bg-card px-4 py-3 shadow-sm"
    >
      <p className="flex-1 text-sm text-destructive">{t.common_error}</p>
      <Button type="button" variant="outline" size="sm" onClick={onRetryMessages}>
        {t.common_refresh}
      </Button>
    </div>
  ) : null;

  return (
    <div className="relative min-h-0 flex-1">
      <div
        ref={messagesScrollRef}
        data-testid="chat-message-history"
        onScroll={onScroll}
        className="h-full overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] px-3 py-3 sm:px-5 sm:py-4"
        role="log"
        aria-live="polite"
        aria-relevant="additions text"
        aria-label={t.chat_message_history}
      >
        {messageLoading && displayMsgs.length === 0 ? (
          <div className="flex h-full items-center justify-center text-sm text-muted-foreground">
            {t.common_loading}
          </div>
        ) : null}
        {messagesCount === 0 ? messageLoadError : null}
        {!messageLoading && !messageError && !messageSearch && displayMsgs.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center text-sm text-muted-foreground">
            <MessageSquare className="size-8 opacity-40" />
            <p>{t.chat_empty_conversation}</p>
          </div>
        ) : null}
        {!messageLoading && !messageError && messageSearch && displayMsgs.length === 0 ? (
          <p className="py-8 text-center text-sm text-muted-foreground">
            {t.chat_no_message_matches}
          </p>
        ) : null}
        {hasOlderMessages ? (
          <div className="mb-4 flex justify-center">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={olderMessagesLoading}
              onClick={onLoadOlder}
            >
              {olderMessagesLoading ? t.common_loading : t.chat_load_older}
            </Button>
          </div>
        ) : null}
        {displayMsgs.map((m, index) => {
          const mine = m.from_user === myId;
          const previousMessage = displayMsgs[index - 1];
          const nextMessage = displayMsgs[index + 1];
          const groupedWithPrevious = isSameChatMessageGroup(previousMessage, m);
          const groupedWithNext = isSameChatMessageGroup(m, nextMessage);
          const startsNewDay =
            !previousMessage ||
            chatMessageDateKey(previousMessage.created_at) !== chatMessageDateKey(m.created_at);
          const hasText = !!m.message?.trim();
          const hasAttachment = !!m.attachment_key;
          const messagePatient =
            hasMultipleSharedPatients && m.patient_id
              ? sharedPatientById.get(m.patient_id)
              : undefined;
          const readReceipt =
            mine && m.read_at
              ? `${t.chat_seen} ${isPatientUser ? portalChatTime(m.read_at) : timeAgo(m.read_at, lang)}`
              : null;
          const expiryLabel = m.expires_at
            ? t.chat_message_expires.replace(
                "{time}",
                formatMessageExpiry(m.expires_at, lang, expiryClock),
              )
            : null;

          return (
            <div key={m.id} className={groupedWithPrevious ? "mt-1" : "mt-3"}>
              {startsNewDay ? (
                <div
                  role="separator"
                  className="my-4 flex items-center gap-3 text-[10px] text-muted-foreground"
                >
                  <span className="h-px flex-1 bg-border" />
                  {isPatientUser ? (
                    <PortalDateChip>{formatChatDay(m.created_at)}</PortalDateChip>
                  ) : (
                    <span className="rounded-full border border-border/70 bg-card px-2 py-0.5 font-mono tabular-nums">{formatChatDay(m.created_at)}</span>
                  )}
                  <span className="h-px flex-1 bg-border" />
                </div>
              ) : null}
              <div
                className={cn(
                  "group/message flex flex-col",
                  mine ? "items-end" : "items-start",
                )}
              >
                {messagePatient ? (
                  <span
                    data-testid={`chat-message-patient-${m.id}`}
                    className="mb-0.5 inline-flex max-w-[85%] items-center rounded-md border border-border/70 bg-muted/60 px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground sm:max-w-[70%]"
                  >
                    {formatSharedPatient(messagePatient)}
                  </span>
                ) : null}
                {hasAttachment ? (
                  <ChatAttachment message={m} mine={mine} loadBlob={loadAttachmentBlob} />
                ) : null}
                {hasText && (
                  <div
                    data-testid={`chat-message-text-${m.id}`}
                    className={cn(
                      "max-w-[85%] whitespace-pre-wrap wrap-anywhere rounded-2xl px-3.5 py-2 text-sm leading-5 sm:max-w-[70%]",
                      mine
                        ? cn(
                            "bg-primary/10 text-foreground",
                            groupedWithPrevious && "rounded-tr-md",
                            groupedWithNext && "rounded-br-md",
                          )
                        : cn(
                            "bg-muted text-foreground",
                            groupedWithPrevious && "rounded-tl-md",
                            groupedWithNext && "rounded-bl-md",
                          ),
                    )}
                  >
                    {splitChatTextLinks(m.message ?? "").map((part, partIndex) =>
                      part.kind === "link" ? (
                        <a
                          key={partIndex}
                          href={part.href}
                          target="_blank"
                          rel="noopener noreferrer"
                          className="underline underline-offset-2 hover:opacity-80"
                        >
                          {part.text}
                        </a>
                      ) : (
                        <span key={partIndex}>{part.text}</span>
                      ),
                    )}
                  </div>
                )}
                <div className="mt-0.5 flex min-h-5 items-center gap-1.5 px-1 text-[11px] text-muted-foreground sm:text-[10px]">
                  {m.delivery_state === "sending" ? (
                    <span className="inline-flex items-center gap-1">
                      <LoaderCircle className="size-3 animate-spin" />
                      {t.chat_message_sending}
                    </span>
                  ) : null}
                  {mine && !m.delivery_state ? (
                    <span
                      className={cn("inline-flex items-center gap-1", m.is_read && "text-primary")}
                      title={readReceipt ?? t.chat_message_sent}
                    >
                      {m.is_read ? (
                        <CheckCheck className="size-3.5" />
                      ) : (
                        <Check className="size-3.5" />
                      )}
                      {m.is_read ? t.chat_seen : t.chat_message_sent}
                    </span>
                  ) : null}
                  {m.delivery_state === "failed" ? (
                    <>
                      <span className="text-destructive">{t.chat_message_failed}</span>
                      <button
                        type="button"
                        className="inline-flex min-h-11 items-center gap-1 rounded px-2 py-1 font-medium text-foreground hover:bg-muted sm:min-h-0 sm:px-1 sm:py-0.5 pointer-coarse:min-h-11 pointer-coarse:px-2"
                        onClick={() => onRetryTextMessage(m)}
                        disabled={sending}
                      >
                        <RotateCcw className="size-3" />
                        {t.chat_message_retry}
                      </button>
                    </>
                  ) : null}
                  {expiryLabel ? (
                    <span className="inline-flex items-center gap-1">
                      <Clock3 className="size-3" />
                      {expiryLabel}
                    </span>
                  ) : null}
                  {!groupedWithNext && m.delivery_state !== "sending" ? (
                    <span className="font-mono tabular-nums">
                      {isPatientUser ? (
                        <time
                          dateTime={m.created_at}
                          title={formatPortalTimestamp(m.created_at)}
                        >
                          {formatAppTime(m.created_at)}
                        </time>
                      ) : (
                        timeAgo(m.created_at, lang)
                      )}
                    </span>
                  ) : null}
                  {mine && m.delivery_state !== "sending" ? (
                    <button
                      type="button"
                      className="inline-flex size-11 items-center justify-center rounded text-muted-foreground transition-colors hover:bg-destructive/10 hover:text-destructive sm:size-7 pointer-coarse:size-11"
                      onClick={() => onRequestDelete(m)}
                      disabled={deletingMessageId === m.id}
                      aria-label={t.chat_message_delete}
                      title={t.chat_message_delete}
                    >
                      <Trash2 className="size-3.5 sm:size-3 pointer-coarse:size-3.5" />
                    </button>
                  ) : null}
                </div>
              </div>
            </div>
          );
        })}
        <div ref={messagesEndRef} />
      </div>
      {messageError && messagesCount > 0 ? (
        <div className="absolute inset-x-3 top-3 z-10">{messageLoadError}</div>
      ) : null}
      {showScrollToLatest ? (
        <div className="absolute bottom-3 right-3 z-10">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="min-h-11 bg-card shadow-sm sm:min-h-0 pointer-coarse:min-h-11"
            onClick={onScrollToLatest}
          >
            <ArrowDown className="size-4" />
            {t.chat_scroll_latest}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
