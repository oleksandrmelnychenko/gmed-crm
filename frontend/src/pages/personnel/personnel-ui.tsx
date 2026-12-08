import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useId, useState, type ReactNode } from "react";
import { Download, Eye, FileWarning, LoaderCircle, type LucideIcon } from "lucide-react";

import type { ColumnDef } from "@/components/data-table/types";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { CountBadge, Field, textareaClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { PdfPreview } from "@/components/pdf-pages-preview";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { downloadBlob } from "@/lib/api";
import { getLang, useLang, type Translations, useLanguageBound } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { pdfPreviewBlob } from "@/pages/documents/data/document-api";

import { canPreviewInline } from "./model";
import { localizePersonnelError } from "./server-errors";

/** Server message in the UI language (see `server-errors.ts`), or `fallback`. */
export function errorMessage(error: unknown, fallback: string): string {
  return error instanceof Error && error.message
    ? localizePersonnelError(error.message, getLang())
    : fallback;
}

/** Translated category name; the archive label (e.g. "Stundenzettel") when unknown. */
export function categoryLabel(t: Translations, code: string, fallback?: string): string {
  const tr = t as unknown as Record<string, string | undefined>;
  return tr[`personnel_category_${code}`] ?? fallback ?? code;
}

/** Short category name for narrow column headers (completeness matrix). */
export function categoryShortLabel(t: Translations, code: string, fallback?: string): string {
  const tr = t as unknown as Record<string, string | undefined>;
  return tr[`personnel_category_short_${code}`] ?? categoryLabel(t, code, fallback);
}

export function sourceLabel(t: Translations, source: string): string {
  const tr = t as unknown as Record<string, string | undefined>;
  return tr[`personnel_source_${source}`] ?? source;
}

/** The archive file name, monospaced: it is the legally relevant identifier. */
export function ArchiveName({ name, className }: { name: string; className?: string }) {
  return (
    <span className={cn("break-all font-mono text-xs text-foreground", className)}>{name}</span>
  );
}

/** Muted one-line notice (the app's read-only banner look). */
export function MutedNote({
  icon: Icon,
  children,
  className,
}: {
  icon?: LucideIcon;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      role="note"
      className={cn(
        "flex max-w-4xl items-start gap-2 py-1 text-xs leading-5 text-muted-foreground",
        className,
      )}
    >
      {Icon ? <Icon aria-hidden className="mt-0.5 size-4 shrink-0" /> : null}
      <span className="min-w-0">{children}</span>
    </div>
  );
}

/** Section title at the start of a table toolbar (like the providers' interaction history). */
export function TableTitle({ children, count, icon }: { children: ReactNode; count?: number; icon: LucideIcon }) {
  return (
    <>
      <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
        <SectionHeading icon={icon}>{children}</SectionHeading>
        {count !== undefined ? <CountBadge>{count}</CountBadge> : null}
      </span>
      <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
    </>
  );
}

/**
 * The eye-icon preview column of the app's document tables. Personnel files
 * are not GMed documents, so the shared column (with its e-signature action)
 * is not used here.
 */
export function previewColumn<T>({
  label,
  getTitle,
  onPreview,
}: {
  label: string;
  getTitle: (row: T) => string;
  onPreview: (row: T) => void;
}): ColumnDef<T> {
  return {
    id: "preview",
    label,
    accessor: () => "",
    sortable: false,
    required: true,
    pinned: "left",
    width: 56,
    cellClassName: "flex items-center justify-center",
    render: (row) => (
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        className="size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
        title={label}
        aria-label={`${label}: ${getTitle(row)}`}
        onClick={(event) => {
          event.stopPropagation();
          onPreview(row);
        }}
      >
        <Eye className="size-4" />
      </Button>
    ),
  };
}

/** Icon-only row action of the app's tables (ghost, 3.5 icon, title + aria-label). */
export function RowIconAction({
  icon: Icon,
  label,
  onClick,
  destructive = false,
  disabled = false,
  busy = false,
}: {
  icon: LucideIcon;
  label: string;
  onClick: () => void;
  destructive?: boolean;
  disabled?: boolean;
  busy?: boolean;
}) {
  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      className={cn(
        "size-10 min-h-10 min-w-10 shrink-0 rounded-md pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7",
        destructive && "text-destructive hover:bg-destructive/10 hover:text-destructive",
      )}
      title={label}
      aria-label={label}
      disabled={disabled || busy}
      onClick={(event) => {
        event.stopPropagation();
        onClick();
      }}
    >
      {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Icon className="size-3.5" />}
    </Button>
  );
}

type LoadedFile = { blob: Blob; contentType: string; filename: string | null };

/**
 * Shows a stored file in the app's document preview shell (the API needs the
 * bearer token, so a plain link cannot open it). A PDF is drawn by pdf.js;
 * images and text go to a fully sandboxed frame through a blob URL. TIFF and
 * unknown types are offered as a download only.
 */
export function FilePreviewDialog({
  open,
  fileName,
  mimeType,
  load,
  onClose,
  note,
}: {
  open: boolean;
  fileName: string;
  mimeType: string;
  load: () => Promise<LoadedFile>;
  onClose: () => void;
  /** Shown after the MIME type, e.g. that the access is logged. */
  note?: ReactNode;
}) {
  const { errorMessage } = usePersonnelLabels();
  const { t } = useLang();
  const [file, setFile] = useState<LoadedFile | null>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [pdfData, setPdfData] = useState<ArrayBuffer | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    let objectUrl: string | null = null;
    setLoading(true);
    setError("");
    setFile(null);
    setUrl(null);
    setPdfData(null);
    load()
      .then(async (loaded) => {
        if (cancelled) return;
        setFile(loaded);
        if (canPreviewInline(mimeType)) {
          // The blob type is forced to the stored type, never the response's.
          // A PDF is drawn by pdf.js, and only when the bytes are a real PDF.
          if (mimeType === "application/pdf") {
            const pdf = await pdfPreviewBlob(loaded.blob);
            const data = pdf ? await pdf.arrayBuffer() : null;
            if (!cancelled && data) setPdfData(data);
            return;
          }
          const typed = new Blob([loaded.blob], { type: mimeType });
          if (cancelled) return;
          objectUrl = URL.createObjectURL(typed);
          setUrl(objectUrl);
        }
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(errorMessage(reason, t.common_failed_load));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
      if (objectUrl) {
        const urlToRevoke = objectUrl;
        window.setTimeout(() => URL.revokeObjectURL(urlToRevoke), 60_000);
      }
    };
    // `load` is recreated by callers on every render; the file is identified by name.
  }, [open, fileName, mimeType]);

  const isImage = mimeType.startsWith("image/");

  return (
    <Dialog open={open} onOpenChange={(next) => (!next ? onClose() : undefined)} allowImplicitDismissal>
      <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:w-[min(92vw,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] sm:max-w-[1500px] lg:w-[78vw]">
        <DialogHeader className="shrink-0 border-b border-border/70 px-3 py-2.5">
          <div className="flex min-w-0 flex-wrap items-start justify-between gap-2 pr-10">
            <div className="min-w-0">
              <DialogTitle className="truncate font-mono text-base" title={fileName}>
                <SectionHeading icon={Eye}>{fileName || t.personnel_preview}</SectionHeading>
              </DialogTitle>
              <DialogDescription className="truncate">
                {[mimeType, note].filter(Boolean).map((part, index) => (
                  <span key={index}>
                    {index > 0 ? " · " : ""}
                    {part}
                  </span>
                ))}
              </DialogDescription>
            </div>
            <Button
              type="button"
              size="sm"
              className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
              disabled={!file}
              onClick={() => file && downloadBlob(file.blob, file.filename || fileName)}
            >
              <Download className="size-3.5" />
              {t.personnel_download}
            </Button>
          </div>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted p-2 sm:p-3">
          {loading ? (
            <div className="flex h-full min-h-48 items-center justify-center rounded-lg border border-border bg-card text-sm text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {t.common_loading}
            </div>
          ) : error ? (
            <div
              role="alert"
              className="flex h-full min-h-48 items-center justify-center rounded-lg border border-destructive/30 bg-card p-6 text-center text-sm text-destructive"
            >
              {error}
            </div>
          ) : pdfData ? (
            <PdfPreview
              source={pdfData}
              className="h-full min-h-0 w-full overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border bg-muted/40 p-2 sm:p-3"
            />
          ) : url && isImage ? (
            <div className="flex min-h-full items-center justify-center rounded-lg border border-border bg-card p-2">
              <img
                src={url}
                alt={fileName || t.personnel_preview}
                className="max-h-full max-w-full rounded object-contain"
              />
            </div>
          ) : url ? (
            <iframe
              title={fileName || t.personnel_preview}
              src={url}
              sandbox=""
              className="h-full min-h-[240px] w-full rounded-lg border border-border bg-white"
            />
          ) : file ? (
            <div className="flex h-full min-h-48 flex-col items-center justify-center rounded-lg border border-border bg-card p-6 text-center">
              <FileWarning className="mb-3 size-8 text-muted-foreground" />
              <p className="max-w-md text-sm text-muted-foreground">{t.personnel_preview_unavailable}</p>
            </div>
          ) : null}
        </div>
        <div className="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-border/70 bg-card px-3 py-2.5 pb-[max(0.625rem,var(--safe-area-bottom))]">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
            onClick={onClose}
          >
            {t.common_close}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** Asks for a mandatory reason before a recorded action (discard, delete, legal hold). */
export function ReasonDialog({
  open,
  icon,
  title,
  description,
  confirmLabel,
  destructive = false,
  optional = false,
  onConfirm,
  onClose,
}: {
  open: boolean;
  icon: LucideIcon;
  title: ReactNode;
  description?: ReactNode;
  confirmLabel: string;
  destructive?: boolean;
  /** The reason may stay empty (e.g. releasing a legal hold). */
  optional?: boolean;
  onConfirm: (reason: string) => Promise<void>;
  onClose: () => void;
}) {
  const { errorMessage } = usePersonnelLabels();
  const { t } = useLang();
  const reasonId = useId();
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (open) {
      setReason("");
      setError("");
    }
  }, [open]);

  const reasonValid = optional || Boolean(reason.trim());

  const submit = async () => {
    if (!reasonValid) {
      setError(t.personnel_reason_required);
      return;
    }
    setBusy(true);
    setError("");
    try {
      await onConfirm(reason.trim());
      onClose();
    } catch (reasonError) {
      setError(errorMessage(reasonError, t.common_failed_update));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => (!next ? onClose() : undefined)} dirty={Boolean(reason)}>
      <DialogContent className="max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] pb-[max(1rem,var(--safe-area-bottom))] sm:w-[calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-[460px]">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={icon}>{title}</SectionHeading></DialogTitle>
          {description ? <DialogDescription>{description}</DialogDescription> : null}
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <Field
            label={optional ? t.personnel_reason_optional : t.personnel_reason}
            htmlFor={reasonId}
            required={!optional}
          >
            <textarea
              id={reasonId}
              className={cn(textareaClass, "min-h-24")}
              value={reason}
              maxLength={2000}
              disabled={busy}
              aria-invalid={Boolean(error) && !reasonValid}
              onChange={(event) => setReason(event.target.value)}
            />
          </Field>
          {error ? (
            <div role="alert" className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive">
              <p>{error}</p>
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={busy}>
              {t.common_cancel}
            </Button>
            <Button type="submit" variant={destructive ? "destructive" : "default"} disabled={busy || !reasonValid}>
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {confirmLabel}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Compact field group with a divider between adjacent sections. */
export function FormSection({ title, icon, hint, children }: { title: ReactNode; icon: LucideIcon; hint?: ReactNode; children: ReactNode }) {
  return (
    <section className="space-y-2 border-b border-border/60 pb-3 last:border-b-0 last:pb-0">
      <div className="space-y-1">
        <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
        {hint ? <p className="text-xs text-muted-foreground">{hint}</p> : null}
      </div>
      {children}
    </section>
  );
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `usePersonnelLabels()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const PERSONNEL_LANGUAGE_HELPERS = {
  errorMessage,
};

export function usePersonnelLabels() {
  return useLanguageBound(PERSONNEL_LANGUAGE_HELPERS);
}
