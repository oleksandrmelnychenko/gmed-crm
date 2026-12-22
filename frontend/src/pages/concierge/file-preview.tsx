import { useEffect, useState } from "react";
import { ExternalLink, FileText, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import type { Lang } from "@/lib/i18n";

function fileSize(bytes: number, lang: Lang) {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} ${lang === "de" ? "KB" : "КБ"}`;
  return `${(bytes / 1024 / 1024).toFixed(1).replace(".", ",")} ${lang === "de" ? "MB" : "МБ"}`;
}

/** Address of a chosen file for as long as it is shown. */
function useFileUrl(file: File) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    const next = URL.createObjectURL(file);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [file]);
  return url;
}

/** The chosen receipt itself, large enough to see that it is the right and a readable one. */
export function ChosenFilePreview({ file, lang, disabled, removeLabel, onRemove }: {
  file: File;
  lang: Lang;
  disabled: boolean;
  removeLabel: string;
  onRemove: () => void;
}) {
  const url = useFileUrl(file);
  const openLabel = lang === "de" ? "Groß öffnen" : "Открыть крупно";
  const image = file.type.startsWith("image/");
  return (
    <div className="min-w-0 overflow-hidden rounded-lg border border-border/60 bg-muted/20" data-testid="chosen-file-preview">
      {url && image ? (
        <a href={url} target="_blank" rel="noreferrer" title={openLabel} className="block">
          <img src={url} alt={file.name} className="max-h-72 w-full object-contain" />
        </a>
      ) : null}
      {url && !image ? <iframe src={`${url}#toolbar=0&navpanes=0&view=FitH`} title={file.name} className="block h-72 w-full border-0 bg-white" /> : null}
      <div className="flex min-w-0 items-center gap-1 border-t border-border/60 bg-card py-1 pr-1 pl-3">
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-medium text-foreground" title={file.name}>{file.name}</span>
          <span className="block text-xs text-muted-foreground">{fileSize(file.size, lang)}</span>
        </span>
        {url ? (
          <a href={url} target="_blank" rel="noreferrer" aria-label={openLabel} title={openLabel} className="inline-flex size-10 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground">
            <ExternalLink className="size-4" aria-hidden />
          </a>
        ) : null}
        <Button type="button" variant="ghost" className="size-10 shrink-0 p-0" disabled={disabled} aria-label={removeLabel} title={removeLabel} onClick={onRemove}><X /></Button>
      </div>
    </div>
  );
}

/** A small picture in a list of files; other kinds keep their icon. */
export function FileThumbnail({ file }: { file: File }) {
  const url = useFileUrl(file);
  if (!url) return <span className="size-12 shrink-0" />;
  return (
    <a href={url} target="_blank" rel="noreferrer" aria-label={file.name} className="flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-md border border-border/60 bg-muted/20">
      {file.type.startsWith("image/")
        ? <img src={url} alt="" className="size-full object-cover" />
        : <FileText className="size-5 text-muted-foreground" />}
    </a>
  );
}
