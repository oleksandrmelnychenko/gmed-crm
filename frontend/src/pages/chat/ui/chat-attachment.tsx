import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useRef, useState } from "react";
import { Paperclip, Download, Eye, FileText, LoaderCircle, Shield, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { PdfPreview } from "@/components/pdf-pages-preview";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { chatAttachmentMime, chatAttachmentPreviewKind, downloadChatAttachment } from "../model/attachments";
import { formatSize } from "../model/chat-model";
import type { Message } from "../model/types";

function useBlobUrl(blob: Blob | null) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!blob) { setUrl(""); return; }
    const next = URL.createObjectURL(blob);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [blob]);
  return url;
}

function AttachmentPreview({ blob, filename, onClose }: { blob: Blob; filename: string; onClose: () => void }) {
  const { t } = useLang();
  const kind = chatAttachmentPreviewKind(filename);
  const url = useBlobUrl(kind === "image" ? blob : null);
  const [text, setText] = useState("");
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let cancelled = false;
    if (kind === "text") void blob.slice(0, 256_000).text().then((value) => { if (!cancelled) setText(value); });
    if (kind === "pdf") void blob.slice(0, 5).text().then((value) => { if (!cancelled && value !== "%PDF-") setFailed(true); });
    return () => { cancelled = true; };
  }, [blob, kind]);
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }} dirty={false}>
      <DialogContent className="flex max-h-[90dvh] flex-col gap-3 p-4 sm:max-w-4xl sm:p-6">
        <DialogHeader>
          <DialogTitle className="break-all"><SectionHeading icon={Paperclip}>{filename}</SectionHeading></DialogTitle>
          <DialogDescription>{formatSize(blob.size)}</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 overflow-auto rounded-lg border bg-muted/20">
          {failed || !kind ? <p className="p-5 text-sm text-muted-foreground">{t.chat_attachment_preview_unavailable}</p>
            : kind === "image" ? <img src={url || undefined} alt={filename} onError={() => setFailed(true)} className="mx-auto max-h-[65dvh] object-contain" />
            : kind === "pdf" ? <PdfPreview source={blob} className="h-[65dvh] w-full overflow-y-auto p-2 sm:p-3" />
            : <pre className="max-h-[65dvh] whitespace-pre-wrap break-words p-4 text-sm">{text}{blob.size > 256_000 ? `\n\n${t.chat_attachment_preview_truncated}` : ""}</pre>}
        </div>
        <div className="flex justify-end pb-[max(0.5rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
          <Button type="button" className="min-h-11 w-full sm:min-h-9 sm:w-auto pointer-coarse:min-h-11" onClick={() => downloadChatAttachment(blob, filename)}>
            <Download />{t.chat_attachment_download}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

export function PendingAttachment({ file, busy, onRemove }: { file: File; busy: boolean; onRemove: () => void }) {
  const { t } = useLang();
  const [preview, setPreview] = useState(false);
  const kind = chatAttachmentPreviewKind(file.name);
  const [blob] = useState(() => new Blob([file], { type: chatAttachmentMime(file.name) }));
  const thumbnail = useBlobUrl(kind === "image" ? blob : null);
  return (
    <div className="flex min-w-0 items-center gap-2 rounded-lg border bg-background px-2.5 py-1.5">
      <button type="button" disabled={!kind || busy} onClick={() => setPreview(true)} aria-label={`${t.chat_attachment_preview}: ${file.name}`} className="flex min-h-11 min-w-0 flex-1 items-center gap-2 text-left sm:min-h-0 pointer-coarse:min-h-11">
        {thumbnail ? <img src={thumbnail} alt="" className="size-10 shrink-0 rounded object-cover" /> : <FileText className="size-5 shrink-0 text-muted-foreground" />}
        <span className="min-w-0 flex-1"><span className="block truncate text-xs font-medium">{file.name}</span><span className="text-[11px] text-muted-foreground sm:text-[10px]">{formatSize(file.size)}</span></span>
      </button>
      <Button type="button" variant="ghost" size="icon-sm" className="size-11 shrink-0 sm:size-8 pointer-coarse:size-11" disabled={busy} onClick={onRemove} aria-label={`${t.common_remove}: ${file.name}`}><X className="size-4" /></Button>
      {preview ? <AttachmentPreview blob={blob} filename={file.name} onClose={() => setPreview(false)} /> : null}
    </div>
  );
}

type AttachmentMessage = Pick<Message, "id" | "attachment_filename" | "attachment_size" | "attachment_is_e2e">;

export function ChatAttachment<T extends AttachmentMessage>({ message, mine, loadBlob, remove }: {
  remove?: { label: string; request: () => void };
  message: T; mine: boolean; loadBlob: (message: T) => Promise<Blob>;
}) {
  const { t } = useLang();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [preview, setPreview] = useState<Blob | null>(null);
  const mounted = useRef(true);
  const lock = useRef(false);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const filename = message.attachment_filename || "attachment";
  const canPreview = Boolean(chatAttachmentPreviewKind(filename));
  async function open(action: "preview" | "download") {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      const blob = await loadBlob(message);
      if (!mounted.current) return;
      if (action === "preview") setPreview(blob);
      else downloadChatAttachment(blob, filename);
    } catch (cause) {
      if (mounted.current) setError(cause instanceof Error ? cause.message : t.chat_attachment_load_failed);
    } finally {
      lock.current = false;
      if (mounted.current) setBusy(false);
    }
  }
  return (
    <div data-testid={`chat-attachment-${message.id}`} className="mb-1 w-full max-w-[min(100%,340px)]">
      <div className={cn("rounded-xl px-3 py-2", mine ? "bg-primary/10" : "bg-muted")}>
        <button type="button" onClick={() => void open("download")} disabled={busy} aria-label={`${t.chat_attachment_download}: ${filename}`} className="flex min-h-11 w-full min-w-0 items-center gap-2.5 text-left disabled:opacity-60 sm:min-h-0 pointer-coarse:min-h-11">
          {busy ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : message.attachment_is_e2e ? <Shield className="size-4 shrink-0" /> : <FileText className="size-4 shrink-0" />}
          <span className="min-w-0 flex-1"><span className="block break-all text-xs font-medium">{filename}</span><span className="text-[11px] opacity-75 sm:text-[10px]">{formatSize(message.attachment_size ?? 0)}</span></span>
          <Download className="size-4 shrink-0 opacity-75 sm:size-3.5" />
        </button>
        {canPreview || (mine && remove) ? <div className="mt-1 flex flex-wrap items-center justify-between gap-x-1">
          {canPreview ? <button type="button" disabled={busy} onClick={() => void open("preview")} className="inline-flex min-h-11 items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs font-medium underline underline-offset-2 transition-colors hover:bg-background/60 disabled:opacity-60 sm:min-h-7 sm:px-1.5 sm:py-1 sm:text-[11px] pointer-coarse:min-h-11 pointer-coarse:px-2 pointer-coarse:py-1.5 pointer-coarse:text-xs" aria-label={`${t.chat_attachment_preview}: ${filename}`}><Eye className="size-3.5" />{t.chat_attachment_preview}</button> : null}
          {mine && remove && (
            <button type="button" disabled={busy} title={remove.label} aria-label={remove.label + " · " + filename}
              onClick={remove.request}
              className="ml-auto grid size-11 shrink-0 place-items-center rounded-lg hover:bg-current/10 disabled:opacity-60 sm:size-8 pointer-coarse:size-11">
              <Trash2 className="size-4" aria-hidden="true" />
            </button>
          )}
        </div> : null}
        {message.attachment_is_e2e ? <p className="mt-1 text-[11px] opacity-75 sm:text-[10px]">{t.chat_secure_attachment_unscanned}</p> : null}
      </div>
      {error ? <p role="alert" className="mt-1 break-words text-xs text-destructive">{error}</p> : null}
      {preview ? <AttachmentPreview blob={preview} filename={filename} onClose={() => setPreview(null)} /> : null}
    </div>
  );
}
