import { useEffect, useRef, useState, type FormEvent } from "react";
import { LoaderCircle, MessageSquare, Paperclip, Send, X } from "lucide-react";

import { clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import {
  fetchTopbarChatMessages,
  markTopbarChatRead,
  sendTopbarChatMessage,
  type ActiveSession,
  type ChatMessage,
} from "@/components/topbar-data";

import { compactTime, initials, roleDisplay, TOPBAR_REALTIME_EVENTS } from "./topbar-shared";

export type QuickChatSession = ActiveSession & {
  can_chat?: boolean;
};

type QuickChatMessage = ChatMessage & {
  id?: string;
  attachment_filename?: string | null;
  attachment_key?: string | null;
};

export function UsersPanel({
  users,
  currentUserId,
  onClose,
}: {
  users: QuickChatSession[];
  currentUserId?: string;
  onClose: () => void;
}) {
  const { t, lang } = useLang();
  const [chatUser, setChatUser] = useState<QuickChatSession | null>(null);
  const [chatMsgs, setChatMsgs] = useState<QuickChatMessage[]>([]);
  const [chatInput, setChatInput] = useState("");
  const [sending, setSending] = useState(false);
  const [chatError, setChatError] = useState<string | null>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const requestSeqRef = useRef(0);
  const sendSeqRef = useRef(0);
  const activePeerIdRef = useRef<string | null>(null);
  const sendingRef = useRef(false);

  useEffect(() => {
    return () => {
      requestSeqRef.current += 1;
      sendSeqRef.current += 1;
      activePeerIdRef.current = null;
    };
  }, []);

  const closeChat = () => {
    requestSeqRef.current += 1;
    sendSeqRef.current += 1;
    activePeerIdRef.current = null;
    sendingRef.current = false;
    setSending(false);
    setChatUser(null);
    setChatMsgs([]);
    setChatInput("");
    setChatError(null);
  };

  const openChat = (u: QuickChatSession) => {
    if (u.can_chat === false) return;
    const peerId = u.user_id;
    const seq = ++requestSeqRef.current;
    sendSeqRef.current += 1;
    activePeerIdRef.current = peerId;
    sendingRef.current = false;
    setSending(false);
    setChatUser(u);
    setChatMsgs([]);
    setChatInput("");
    setChatError(null);
    (fetchTopbarChatMessages(peerId) as Promise<QuickChatMessage[]>)
      .then((msgs) => {
        if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
        setChatMsgs(msgs);
      })
      .catch(() => {
        if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
        setChatError(t.chat_load_failed);
      });
    markTopbarChatRead(peerId).catch(() => undefined);
  };

  const sendMsg = async (e: FormEvent) => {
    e.preventDefault();
    if (!chatUser || sendingRef.current || !chatInput.trim()) return;
    const peerId = chatUser.user_id;
    const msg = chatInput;
    const sendId = ++sendSeqRef.current;
    sendingRef.current = true;
    setSending(true);
    setChatError(null);
    setChatInput("");
    try {
      await sendTopbarChatMessage(peerId, msg);
    } catch {
      if (activePeerIdRef.current === peerId) {
        setChatInput((current) => current || msg);
        setChatError(t.chat_message_send_failed);
      }
      return;
    } finally {
      if (sendSeqRef.current === sendId) {
        sendingRef.current = false;
        setSending(false);
      }
    }
    if (activePeerIdRef.current !== peerId) return;
    const seq = ++requestSeqRef.current;
    try {
      const msgs = (await fetchTopbarChatMessages(peerId)) as QuickChatMessage[];
      if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
      setChatMsgs(msgs);
    } catch {
      if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
      setChatError(t.chat_load_failed);
    }
  };

  useRealtimeSubscription(TOPBAR_REALTIME_EVENTS, (event) => {
    const peerId = activePeerIdRef.current;
    if (!peerId || event.type !== "notification.created") return;
    if (
      event.payload?.entity_type !== "message_peer" ||
      event.payload?.entity_id !== peerId
    ) {
      return;
    }

    const seq = ++requestSeqRef.current;
    clearApiCache(`/messages/${peerId}`);
    (fetchTopbarChatMessages(peerId) as Promise<QuickChatMessage[]>)
      .then((msgs) => {
        if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
        setChatMsgs(msgs);
        return markTopbarChatRead(peerId);
      })
      .catch(() => undefined);
  });

  useEffect(() => {
    bodyRef.current?.scrollTo(0, bodyRef.current.scrollHeight);
  }, [chatMsgs]);

  if (chatUser) {
    return (
      <>
        <button
          type="button"
          aria-label={t.common_cancel}
          className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
          onClick={onClose}
        />
        <div
          role="dialog"
          aria-label={chatUser.user_name}
          className="fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-lg border border-border bg-background shadow-xl animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(24rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] sm:max-h-[min(30rem,calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom)))]"
        >
          <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-4 py-2.5">
            <div className="flex min-w-0 items-center gap-2">
              <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-xs font-medium">
                {initials(chatUser.user_name)}
              </div>
              <div className="min-w-0">
                <p className="truncate text-sm font-semibold">{chatUser.user_name}</p>
                <p className="truncate text-[10px] text-muted-foreground">
                  {roleDisplay(chatUser.role, t)}
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={closeChat}
              title={t.common_close}
              aria-label={t.common_close}
              className="flex size-10 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none pointer-coarse:size-11"
            >
              <X aria-hidden="true" className="size-4" />
            </button>
          </div>

          <div ref={bodyRef} className="min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] p-4">
            {chatMsgs
              .slice()
              .reverse()
              .map((m, index) => {
                const mine = m.from_user === currentUserId;
                const text = (m.message ?? "").trim();
                const hasAttachment = Boolean(m.attachment_filename || m.attachment_key);
                const attachmentLabel = m.attachment_filename || (lang === "de" ? "Anhang" : "Вложение");
                return (
                  <div
                    key={m.id ?? `${m.from_user}:${m.created_at}:${index}`}
                    className={`flex flex-col ${mine ? "items-end" : "items-start"}`}
                  >
                    <div
                      className={`max-w-[75%] rounded-2xl px-3 py-2 text-sm ${
                        mine
                          ? "bg-foreground text-background"
                          : "bg-muted text-foreground"
                      }`}
                    >
                      {text ? <span>{text}</span> : null}
                      {hasAttachment ? (
                        <span className={cn("inline-flex items-center gap-1 text-xs opacity-80", text && "mt-1 block")}>
                          <Paperclip aria-hidden="true" className="size-3 shrink-0" />
                          <span className="truncate">{attachmentLabel}</span>
                        </span>
                      ) : null}
                    </div>
                    <span className="text-[10px] text-muted-foreground mt-0.5">
                      {compactTime(m.created_at)}
                    </span>
                  </div>
                );
              })}
          </div>

          {chatError ? (
            <p role="alert" className="shrink-0 border-t border-destructive/30 bg-destructive/5 px-3 py-1.5 text-xs text-destructive">
              {chatError}
            </p>
          ) : null}

          <form
            onSubmit={(e) => void sendMsg(e)}
            className="flex shrink-0 items-center gap-2 border-t border-border px-3 py-2"
          >
            <input
              type="text"
              name="chat_message"
              autoComplete="off"
              aria-label={t.topbar_message_placeholder}
              value={chatInput}
              onChange={(e) => setChatInput(e.target.value)}
              placeholder={t.topbar_message_placeholder}
              disabled={sending}
              className="h-10 min-w-0 flex-1 rounded-full bg-muted px-4 text-base outline-none placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
            />
            <button
              type="submit"
              disabled={sending || !chatInput.trim()}
              title={t.chat_send}
              aria-label={t.chat_send}
              className="flex size-10 shrink-0 items-center justify-center rounded-full bg-foreground text-background transition-opacity hover:opacity-80 disabled:cursor-not-allowed disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 pointer-coarse:size-11"
            >
              {sending ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <Send aria-hidden="true" className="size-4" />}
            </button>
          </form>
        </div>
      </>
    );
  }

  return (
    <>
      <button
        type="button"
        aria-label={t.common_close}
        className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
        onClick={onClose}
      />
      <div
        role="dialog"
        aria-label={t.topbar_online_users}
        className="fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-lg border border-border bg-background shadow-xl animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(20rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]"
      >
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-4 py-2.5">
          <h3 className="text-sm font-semibold">
            {t.topbar_online} ({users.length})
          </h3>
          <button
            type="button"
            onClick={onClose}
            title={t.common_close}
            aria-label={t.common_close}
            className="flex size-10 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none pointer-coarse:size-11"
          >
            <X aria-hidden="true" className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] sm:max-h-80">
          {users.map((u) => {
            const isCurrentUser = u.user_id === currentUserId;
            const canChat = !isCurrentUser && u.can_chat !== false;
            return (
              <button
                key={u.user_id}
                type="button"
                disabled={!canChat}
                onClick={() => {
                  if (canChat) openChat(u);
                }}
                className={cn(
                  "flex min-h-11 w-full items-center gap-3 px-4 py-2.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring motion-reduce:transition-none",
                  isCurrentUser
                    ? "cursor-default bg-primary/5"
                    : canChat
                      ? "cursor-pointer hover:bg-muted"
                      : "cursor-default opacity-75",
                )}
              >
                <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-xs font-medium">
                  {initials(u.user_name)}
                </div>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">
                    {u.user_name}
                    {isCurrentUser ? (
                      <span className="ml-1.5 font-normal text-primary">· {t.chat_you}</span>
                    ) : null}
                  </p>
                  <p className="text-xs text-muted-foreground">
                    {roleDisplay(u.role, t)}
                  </p>
                </div>
                {canChat ? (
                  <MessageSquare aria-hidden="true" className="size-4 shrink-0 text-primary" />
                ) : null}
              </button>
            );
          })}
        </div>
      </div>
    </>
  );
}
