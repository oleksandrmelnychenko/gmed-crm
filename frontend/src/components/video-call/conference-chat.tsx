import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { ArrowDown, ChevronDown, LoaderCircle, Paperclip, Send, Users, X } from "lucide-react";
import { ChatAttachment, PendingAttachment } from "@/pages/chat/ui/chat-attachment";
import {
  CHAT_ATTACHMENT_ACCEPT, CHAT_ATTACHMENT_MAX_COUNT, chatAttachmentProblem, chatClipboardFiles,
  type PendingChatAttachment,
} from "@/pages/chat/model/attachments";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { useLang } from "@/lib/i18n";
import { ApiRequestError } from "@/lib/api";
import { cn } from "@/lib/utils";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { videoCallTexts, type VideoCallLang } from "@/lib/video-call/texts";
import { useVideoCall } from "./video-call-provider";
import {
  conferenceTexts, listConferences, loadConference, mergeConferenceMessages, readConference,
  deleteConferenceFile, loadConferenceFile, sendConferenceFile, sendConferenceMessage, type ConferenceMessage, type ConferenceThread,
} from "@/lib/video-call/conference-chat";

const CHANGED = "gmed:conference-chat-changed";
const notify = () => window.dispatchEvent(new Event(CHANGED));
const stamp = (value: string, lang: VideoCallLang) =>
  new Date(value).toLocaleString(lang, { dateStyle: "short", timeStyle: "short" });

type Identity = { lang: VideoCallLang; myId: string };

/** Check the counter without fetching or marking any message as read. */
export function ConferenceUnread({ id }: { id: string }) {
  const [count, setCount] = useState(0);
  useEffect(() => {
    if (typeof document === "undefined") return;
    const ac = new AbortController();
    const refresh = async () => {
      if (document.hidden) return;
      try {
        const { items } = await listConferences(0, ac.signal, id);
        if (!ac.signal.aborted) setCount(items.find((item) => item.id === id)?.unread ?? 0);
      } catch {
        if (!ac.signal.aborted) setCount(0);
      }
    };
    void refresh();
    const timer = window.setInterval(refresh, 8000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      ac.abort();
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [id]);
  return count > 0 ? (
    <span className="absolute -top-1.5 -right-2 rounded-full bg-primary px-1 text-[10px] leading-4 text-primary-foreground">
      {count > 99 ? "99+" : count}
    </span>
  ) : null;
}

export function ConferenceList({ lang, myId, search, activeId, onOpen }: Identity & {
  search: string; activeId: string | null; onOpen: (callId: string) => void;
}) {
  const t = conferenceTexts(lang);
  const [items, setItems] = useState<ConferenceThread[]>([]);
  const [limit, setLimit] = useState(3);
  const [more, setMore] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const ac = new AbortController();
    let busy = false;
    const reload = async () => {
      if (busy || document.hidden) return;
      busy = true;
      try {
        let offset: number | null = 0;
        const groups = new Map<string, ConferenceThread>();
        do {
          const page = await listConferences(offset, ac.signal);
          if (ac.signal.aborted) return;
          for (const group of page.items) groups.set(group.id, group);
          offset = page.next;
        } while (offset !== null && groups.size < limit);
        setMore(offset !== null);
        setItems([...groups.values()]);
        setFailed(false);
      } catch {
        if (!ac.signal.aborted) {
          setFailed(true);
          setItems([]);
        }
      } finally {
        busy = false;
      }
    };
    void reload();
    const timer = window.setInterval(reload, 15000);
    window.addEventListener(CHANGED, reload);
    document.addEventListener("visibilitychange", reload);
    return () => {
      ac.abort();
      window.clearInterval(timer);
      window.removeEventListener(CHANGED, reload);
      document.removeEventListener("visibilitychange", reload);
    };
  }, [limit]);
  const query = search.trim().toLocaleLowerCase();
  const matches = items.filter((g) => !query || g.members.some((m) => m.name.toLocaleLowerCase().includes(query))
    || t.label.toLocaleLowerCase().includes(query));
  if (!matches.length && !failed && !more) return null;
  return (
    <section aria-label={t.groups} className="border-b border-border pb-1">
      <h3 className="px-4 pt-2 pb-1 text-xs font-semibold text-muted-foreground">{t.groups}</h3>
      {failed && <button className="px-4 py-2 text-sm text-primary" onClick={notify}>{t.failed} · {t.retry}</button>}
      {matches.slice(0, limit).map((g) => {
        const title = g.members.filter((m) => m.id !== myId).map((m) => m.name).join(", ") || t.label;
        return (
          <button key={g.id} type="button" aria-current={activeId === g.id ? "page" : undefined} onClick={() => onOpen(g.id)}
            className={cn("flex w-full items-center gap-3 px-3 py-2.5 text-left hover:bg-muted/60", activeId === g.id && "bg-primary/10")}>
            <span className="grid size-10 shrink-0 place-items-center rounded-full bg-primary/10 text-primary"><Users className="size-5" /></span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm font-medium" title={title}>{title}</span>
              <span className="block truncate text-xs text-muted-foreground">{stamp(g.created_at, lang)}</span>
            </span>
            {g.unread > 0 && <span className="rounded-full bg-primary px-2 py-0.5 text-xs text-primary-foreground">{g.unread}</span>}
          </button>
        );
      })}
      {(matches.length > limit || more) && (
        <button type="button" onClick={() => setLimit((l) => Math.max(l + 15, items.length + 1))}
          className="flex items-center gap-1 px-4 py-2 text-xs font-medium text-primary"><ChevronDown className="size-4" />{t.more}</button>
      )}
    </section>
  );
}

type Draft = { text: string; files: PendingChatAttachment[]; clientId?: string; busy?: boolean; failed?: boolean };
export type ConferenceDrafts = Map<string, Draft>;
const empty: Draft = { text: "", files: [] };
const draftEvents = new EventTarget();
function subscribeDrafts(listener: () => void) {
  draftEvents.addEventListener("change", listener);
  return () => draftEvents.removeEventListener("change", listener);
}

type Props = Identity & { id: string; drafts: ConferenceDrafts; onClose: () => void; inCall?: boolean };

function ReturnToConference({ id, lang }: { id: string; lang: VideoCallLang }) {
  const { enabled, snapshot, actions } = useVideoCall();
  if (!enabled || snapshot.phase !== "idle" || !snapshot.open.some((c) => c.id === id)) return null;
  return (
    <button type="button" className="min-h-10 max-w-[42%] rounded-lg bg-primary/10 px-2 text-xs font-medium text-primary"
      onClick={() => void actions.openPrejoin(id)}>{videoCallTexts(lang).return}</button>
  );
}

export function ConferenceChat(props: Props) {
  const patient = usePortalPatientId(props.myId);
  const identity = [props.myId, patient, props.id].join("/");
  return <Thread key={identity} draftKey={identity} {...props} />;
}

function Thread({ id, myId, lang, drafts, draftKey, onClose, inCall }: Props & { draftKey: string }) {
  const t = conferenceTexts(lang);
  const { t: common } = useLang();
  const [deleteSeq, setDeleteSeq] = useState<number | null>(null);
  const [deleting, setDeleting] = useState(false);
  const deletionRev = useRef<number | undefined>(undefined);
  const removed = useRef(new Set<number>());
  const draft = useSyncExternalStore(subscribeDrafts, () => drafts.get(draftKey) ?? empty, () => empty);
  const update = (next: Draft) => {
    if (next.text || next.files.length || next.busy) drafts.set(draftKey, next);
    else drafts.delete(draftKey);
    draftEvents.dispatchEvent(new Event("change"));
  };
  const sending = Boolean(draft.busy);
  const picker = useRef<HTMLInputElement>(null);
  const [fileError, setFileError] = useState("");
  const [thread, setThread] = useState<ConferenceThread | null>(null);
  const [messages, setMessages] = useState<ConferenceMessage[]>([]);
  const [more, setMore] = useState(false);
  const [error, setError] = useState("");
  const [newMessages, setNewMessages] = useState(false);
  const [revision, setRevision] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const last = useRef<number | undefined>(undefined);
  const top = useRef<{ height: number; scroll: number } | null>(null);
  const follow = useRef(true);
  const read = useRef(0);
  const older = useRef<AbortController | null>(null);
  const refresh = () => setRevision((n) => n + 1);

  // Apply deletions to older pages too, even if a history response was in flight.
  function mergePage(page: ConferenceMessage[], deletions: number[] = []) {
    for (const seq of deletions) removed.current.add(seq);
    const ids = page.length ? new Set(removed.current) : new Set(deletions);
    if (page.length || ids.size) setMessages((prev) => mergeConferenceMessages(prev, page, ids));
  }

  async function confirmDelete() {
    if (deleteSeq === null || deleting) return;
    setDeleting(true);
    setFileError("");
    try {
      await deleteConferenceFile(id, deleteSeq);
      mergePage([], [deleteSeq]);
      refresh();
    } catch {
      setFileError(t.deleteFailed);
    } finally {
      setDeleting(false);
      setDeleteSeq(null);
    }
  }

  useLayoutEffect(() => {
    const el = input.current;
    if (!el) return;
    const fit = () => {
      el.style.height = "auto";
      el.style.height = Math.max(44, el.scrollHeight + 2) + "px";
    };
    fit();
    if (typeof ResizeObserver === "undefined") return;
    let width = el.clientWidth;
    const observer = new ResizeObserver(() => {
      if (width !== el.clientWidth) {
        width = el.clientWidth;
        fit();
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [draft.text, Boolean(thread)]);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let timer: number;
    let busy = false;
    const poll = async () => {
      if (signal.aborted || busy || document.hidden) return;
      busy = true;
      let delay = 3000;
      try {
        const initial = last.current === undefined;
        const page = await loadConference(id, { after: last.current, deletedAfter: deletionRev.current }, signal);
        if (signal.aborted) return;
        if (initial) setMore(page.more);
        else if (page.more) delay = 100;
        last.current = page.messages.at(-1)?.seq ?? last.current ?? 0;
        setThread(page.thread);
        deletionRev.current = page.deletion_rev;
        mergePage(page.messages, page.deleted_attachments);
        if (page.deleted_attachments?.length === 50) delay = 100;
        setError("");
      } catch (e) {
        if (signal.aborted) return;
        if (e instanceof ApiRequestError && [401, 403, 404].includes(e.status ?? 0)) {
          older.current?.abort();
          setMessages([]);
          setThread(null);
          last.current = undefined;
          deletionRev.current = undefined;
          removed.current.clear();
          setDeleteSeq(null);
          setError(t.unavailable);
          delay = inCall ? 3000 : 30000;
        } else {
          setError(t.failed);
          delay = 8000;
        }
      } finally {
        busy = false;
        if (!signal.aborted) {
          window.clearTimeout(timer);
          timer = window.setTimeout(poll, delay);
        }
      }
    };
    void poll();
    document.addEventListener("visibilitychange", poll);
    return () => {
      controller.abort();
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", poll);
    };
  }, [id, revision, t, inCall]);

  useEffect(() => () => older.current?.abort(), []);

  // Keep the latest message in view when rotating the phone or opening its keyboard.
  useEffect(() => {
    const el = list.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (follow.current) el.scrollTop = el.scrollHeight;
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const markRead = () => {
    const seq = last.current;
    if (!seq || read.current >= seq || document.hidden || !follow.current) return;
    read.current = seq;
    void readConference(id, seq).then(notify).catch(() => {
      if (read.current === seq) read.current = 0;
    });
  };

  const newest = useRef(0);
  useLayoutEffect(() => {
    const latest = messages.at(-1)?.seq ?? 0;
    const advanced = latest > newest.current;
    newest.current = latest;
    const el = list.current;
    if (!el || !messages.length) return;
    if (top.current) {
      el.scrollTop = top.current.scroll + el.scrollHeight - top.current.height;
      top.current = null;
    } else if (follow.current) {
      el.scrollTop = el.scrollHeight;
    } else if (advanced) {
      setNewMessages(true);
    }
  }, [messages]);

  useEffect(() => {
    if (thread?.unread) markRead();
  }, [thread, messages]);

  async function earlier() {
    const seq = messages[0]?.seq;
    if (!seq || older.current) return;
    const ac = new AbortController();
    older.current = ac;
    try {
      const page = await loadConference(id, { before: seq }, ac.signal);
      if (ac.signal.aborted || !list.current) return;
      if (page.messages.length) top.current = { height: list.current.scrollHeight, scroll: list.current.scrollTop };
      mergePage(page.messages);
      setMore(page.more);
    } catch {
      if (!ac.signal.aborted) setError(t.failed);
    } finally {
      older.current = null;
    }
  }

  function addFiles(files: File[]) {
    if (!thread || sending || !files.length) return;
    if (files.length + draft.files.length > CHAT_ATTACHMENT_MAX_COUNT) {
      setFileError(t.limit);
      return;
    }
    for (const file of files) {
      const problem = chatAttachmentProblem(file);
      if (problem) {
        setFileError(problem === "size" ? t.limit : t.invalid);
        return;
      }
    }
    setFileError("");
    update({ text: draft.text, files: [...draft.files, ...files.map((file) => ({ file, id: crypto.randomUUID() }))] });
    input.current?.focus();
  }

  async function send() {
    const pending = drafts.get(draftKey);
    if (!thread || !pending || pending.busy || (!pending.text.trim() && !pending.files.length)) return;
    let current: Draft = { ...pending, clientId: pending.clientId ?? crypto.randomUUID(), busy: true, failed: false };
    update(current);
    setFileError("");
    try {
      if (!current.files.length) {
        await sendConferenceMessage(id, current.text.trim(), current.clientId!);
      }
      while (current.files.length) {
        const [first, ...rest] = current.files;
        await sendConferenceFile(id, first.file, current.text.trim(), first.id);
        // A newly mounted composer sees the same progress. Do not start a
        // second upload after the user leaves this conversation.
        if (drafts.get(draftKey) !== current) return;
        current = { text: "", files: rest, busy: true };
        update(current);
        if (!input.current && rest.length) break;
      }
      if (drafts.get(draftKey) === current) update({ ...current, text: "", busy: false });
      follow.current = true;
      refresh();
      notify();
    } catch {
      if (drafts.get(draftKey) === current) update({ ...current, busy: false, failed: true });
    } finally {
      input.current?.focus();
    }
  }

  const names = thread?.members.map((m) => m.id === myId ? t.you : m.name).join(", ");
  return (
    <section aria-label={t.label} data-testid="conference-chat"
      onPaste={(event) => {
        const files = chatClipboardFiles(event.clipboardData);
        if (!files.length) return;
        event.preventDefault();
        event.stopPropagation();
        addFiles(files);
      }}
      onDragOver={(event) => {
        if (!event.dataTransfer.types.includes("Files")) return;
        event.preventDefault();
        event.stopPropagation();
        event.dataTransfer.dropEffect = sending || !thread ? "none" : "copy";
      }}
      onDrop={(event) => {
        if (!event.dataTransfer.files.length) return;
        event.preventDefault();
        event.stopPropagation();
        addFiles(Array.from(event.dataTransfer.files));
      }}
      onKeyDown={(event) => {
      if (event.key === "Escape" && !event.nativeEvent.isComposing) {
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }
    }} className={cn("relative flex min-w-0 flex-col overflow-hidden bg-card",
      inCall ? "h-[62%] min-h-40 shrink-0 rounded-lg border sm:h-1/2 lg:h-auto lg:w-96" : "min-h-0 flex-1")}>
      <header className="flex items-center gap-2 border-b px-3 py-2">
        <Users className="size-5 shrink-0 text-primary" />
        <div className="min-w-0 flex-1">
          <h3 className="truncate text-sm font-semibold">{t.label}</h3>
          <p className="max-h-16 overflow-y-auto text-xs wrap-anywhere text-muted-foreground" title={names}>{names ?? (error || t.loading)}</p>
        </div>
        {!inCall && <ReturnToConference id={id} lang={lang} />}
        <button type="button" aria-label={t.close} onClick={onClose} className="grid size-9 place-items-center rounded-lg hover:bg-muted">
          <X className="size-4" />
        </button>
      </header>
      <div ref={list} role="log" aria-label={t.label} className="min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-contain bg-background p-3 [overflow-anchor:none]"
        onScroll={(e) => {
          const el = e.currentTarget;
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 45;
          if (follow.current) { setNewMessages(false); if (thread?.unread) markRead(); }
        }}>
        {more && <button type="button" className="mx-auto block py-1 text-xs text-primary" onClick={() => void earlier()}>{t.more}</button>}
        {!messages.length && thread && <p className="p-3 text-center text-sm text-muted-foreground">{t.empty}</p>}
        {messages.map((m) => {
          const mine = m.sender_id === myId;
          return (
            <article key={m.seq} className={cn("w-fit max-w-[88%] rounded-2xl px-3 py-2", mine
              ? "ml-auto rounded-br-sm bg-primary text-primary-foreground" : "rounded-bl-sm border bg-card")}>
              {!mine && <p className="text-xs font-semibold text-primary">{thread?.members.find((u) => u.id === m.sender_id)?.name}</p>}
              {m.attachment_filename && (
                <ChatAttachment mine={mine}
                  message={{ id: String(m.seq), attachment_filename: m.attachment_filename, attachment_size: m.attachment_size ?? null }}
                  remove={mine ? { label: t.deleteFile, request: () => setDeleteSeq(m.seq) } : undefined}
                  loadBlob={() => loadConferenceFile(id, m.seq)} />
              )}
              {m.attachment_deleted && <p className="text-xs italic opacity-80">{t.deleted}</p>}
              {m.text && <p className="select-text text-sm whitespace-pre-wrap [overflow-wrap:anywhere]">{m.text}</p>}
              <time className="mt-0.5 block text-right text-[10px] opacity-80" dateTime={m.created_at}>{stamp(m.created_at, lang)}</time>
            </article>
          );
        })}
      </div>
      {newMessages && <button type="button" className="flex items-center justify-center gap-1 py-1 text-xs text-primary"
        onClick={() => { if (list.current) list.current.scrollTop = list.current.scrollHeight; }}><ArrowDown className="size-3" />{t.newMessages}</button>}
      {error && <button type="button" className="py-2 text-xs text-destructive" onClick={refresh}>{error} · {t.retry}</button>}
      {thread && fileError && <p role="alert" className="px-3 py-1 text-xs text-destructive">{fileError}</p>}
      {thread && draft.failed && <p role="alert" className="px-3 py-1 text-xs text-destructive">{t.unsent}</p>}
      <DirtyDismissConfirmDialog open={deleteSeq !== null && messages.some((m) => m.seq === deleteSeq && m.attachment_filename)}
        title={t.deleteFile} message={t.confirmDelete} cancelLabel={common.common_cancel}
        confirmLabel={common.common_delete} destructive confirmDisabled={deleting}
        onCancel={() => { if (!deleting) setDeleteSeq(null); }} onConfirm={() => void confirmDelete()} />
      {thread && inCall && <p className="px-3 py-1.5 text-xs leading-4 text-muted-foreground">{t.saved}</p>}
      {thread && draft.files.length > 0 && (
        <div data-testid="conference-attachment-queue" className="max-h-[34%] shrink-0 space-y-1 overflow-y-auto border-t p-2">
          {draft.files.map(({ id, file }) => (
            <PendingAttachment key={id} file={file} busy={sending} onRemove={() => {
              setFileError("");
              update({ text: draft.text, files: draft.files.filter((item) => item.id !== id) });
            }} />
          ))}
        </div>
      )}
      {thread && <form className="flex shrink-0 items-center gap-1.5 border-t px-2 py-2.5" onSubmit={(e) => { e.preventDefault(); void send(); }}>
        <input type="file" ref={picker} className="hidden" accept={CHAT_ATTACHMENT_ACCEPT} multiple
          onChange={(event) => {
            addFiles(Array.from(event.target.files ?? []));
            event.target.value = "";
          }} />
        <button type="button" aria-label={t.attach} title={t.attach + " · Ctrl+V / ⌘V"} disabled={sending}
          onClick={() => picker.current?.click()} className="grid size-11 shrink-0 place-items-center rounded-lg hover:bg-muted disabled:opacity-45">
          <Paperclip className="size-[18px]" />
        </button>
        <textarea ref={input} rows={1} maxLength={4000}
          className="max-h-[min(110px,22dvh)] min-h-11 min-w-0 flex-1 resize-none rounded-xl border bg-background px-3 py-[11px] text-base leading-5 focus-visible:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/15 sm:text-sm sm:leading-5"
          placeholder={t.hint} aria-label={t.hint} value={draft.text} readOnly={sending}
          onChange={(e) => update({ text: e.currentTarget.value, files: draft.files })}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void send(); }
          }} />
        <button type="submit" aria-label={t.send} disabled={(!draft.text.trim() && !draft.files.length) || sending}
          className="grid size-11 shrink-0 place-items-center rounded-xl bg-primary text-primary-foreground transition-colors hover:bg-primary/90 disabled:bg-muted disabled:text-muted-foreground">
          {sending ? <LoaderCircle aria-label={t.uploading} className="size-4 animate-spin" /> : <Send className="size-[18px]" />}
        </button>
      </form>}
    </section>
  );
}
