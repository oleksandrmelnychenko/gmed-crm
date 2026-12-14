import { memo, type ReactNode } from "react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Banner as ShellBanner, SuccessBanner, tokens } from "@/components/ui-shell";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { attachmentImportRefusalLabel } from "../../model/lead-attachment-import";
import { formatSize, useLeadLabels } from "../../model/leads-model";
import type { LeadAttachmentItem, LeadTranslator } from "../../model/leads-page-helpers";

export function leadDetailCardClass(extra?: string) {
  return cn(extra);
}

export function LeadBanner({
  tone,
  children,
}: {
  tone: "error" | "warning" | "success";
  children: ReactNode;
}) {
  if (tone === "success") {
    return <SuccessBanner>{children}</SuccessBanner>;
  }
  return <ShellBanner tone={tone}>{children}</ShellBanner>;
}

export function LeadField({
  label,
  htmlFor,
  error,
  children,
}: {
  label: ReactNode;
  htmlFor?: string;
  error?: string | null;
  children: ReactNode;
}) {
  return (
    <div className="space-y-1.5">
      <label htmlFor={htmlFor} className={tokens.text.label}>
        {label}
      </label>
      {children}
      {error ? (
        <p id={htmlFor ? `${htmlFor}-error` : undefined} role="alert" className="text-xs font-medium text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  );
}

export function LeadSectionTitle({ children }: { children: ReactNode }) {
  return (
    <h3 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
      <span aria-hidden className="size-1.5 rounded-full bg-[var(--dot,var(--brand))]" />
      <span>{children}</span>
    </h3>
  );
}

export function LeadDetailCard({ label, value }: { label: ReactNode; value: ReactNode }) {
  return (
    <div className="flex min-w-0 items-center gap-3 rounded-lg py-2">
      <span className="min-w-0 break-words text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 self-center bg-border/70" />
      <span className="max-w-[48%] shrink-0 break-words text-right text-sm font-semibold leading-snug text-foreground">
        {value}
      </span>
    </div>
  );
}

export function LeadWorkflowActionCard({
  icon,
  title,
  status,
  tone,
  action,
}: {
  icon: ReactNode;
  title: string;
  status: string;
  tone: "success" | "warning" | "info" | "muted";
  action: ReactNode;
}) {
  const toneClass = {
    success: "border-emerald-200 bg-emerald-50 text-emerald-700",
    warning: "border-amber-200 bg-amber-50 text-amber-700",
    info: "border-sky-200 bg-sky-50 text-sky-700",
    muted: "border-slate-200 bg-slate-50 text-slate-600",
  }[tone];

  return (
    <div className="rounded-xl border border-border bg-muted px-4 py-2.5">
      <div className="flex items-start gap-3">
        <div className="mt-0.5 flex size-6 shrink-0 items-center justify-center text-muted-foreground">
          {icon}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <p className="text-sm font-medium text-foreground">{title}</p>
            </div>
            <Badge variant="outline" className={cn("rounded-full", toneClass)}>
              {status}
            </Badge>
          </div>
          <div className="mt-3 flex justify-end">{action}</div>
        </div>
      </div>
    </div>
  );
}

export const LeadAttachmentsList = memo(function LeadAttachmentsList({
  attachments,
  lang,
  t,
  tx,
  onDownloadAttachment,
}: {
  attachments: readonly LeadAttachmentItem[];
  lang: Lang;
  t: Translations;
  tx: LeadTranslator;
  onDownloadAttachment: (file: LeadAttachmentItem) => void;
}) {
  const { dashOrValue } = useLeadLabels();

  return (
    <ul className="mt-4 space-y-1.5">
      {attachments.map((file) => {
        const refusalLabel = attachmentImportRefusalLabel(file, tx);
        return (
          <li
            key={file.id}
            className="flex items-center justify-between rounded-xl border border-border bg-muted px-3 py-2 text-sm [content-visibility:auto] [contain-intrinsic-size:auto_56px]"
          >
            <div>
              <div className="font-medium text-foreground">{file.file_name}</div>
              <div className="text-xs text-muted-foreground">
                {dashOrValue(file.content_type, t)} - {formatSize(file.size_bytes, lang)}
              </div>
              {refusalLabel ? (
                <div className="text-xs text-amber-700" data-attachment-refused={file.id}>
                  {refusalLabel}
                </div>
              ) : null}
            </div>
            <Button
              size="sm"
              variant="outline"
              onClick={() => onDownloadAttachment(file)}
            >
              {t.lead_download_attachment}
            </Button>
          </li>
        );
      })}
    </ul>
  );
});
