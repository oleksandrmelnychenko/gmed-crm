import { useId, useState } from "react";
import { FileText, LoaderCircle, Upload, X, CircleAlert } from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";

import { buttonVariants } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { uploadDocument } from "@/pages/documents/data/document-api";
import {
  MAX_ASSET_ORIGIN_EVIDENCE,
  MAX_ASSET_ORIGIN_EVIDENCE_FILE_SIZE,
  assetOriginEvidenceUploadForm,
  type AssetOriginEvidence,
  type AssetOriginEvidenceSubject,
} from "@/pages/documents/model/asset-origin-evidence";
import { runWithFinally } from "@/pages/documents/model/async-runner";

type Props = {
  value: AssetOriginEvidence[];
  subject: AssetOriginEvidenceSubject;
  lang: "de" | "ru";
  disabled?: boolean;
  onChange: (next: AssetOriginEvidence[]) => void;
};

export function AssetOriginEvidenceField(props: Props) {
  const { value, subject, lang, onChange } = props;
  const disabled = props.disabled ?? false;
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const inputId = useId();
  const [uploading, setUploading] = useState(false);
  const [error, setError] = useState("");
  const hasSubject = Boolean(subject.patientId?.trim() || subject.leadId?.trim());
  const blocked = disabled || uploading || !hasSubject;

  async function upload(files: File[]) {
    if (files.length === 0 || !hasSubject) return;
    setError("");
    if (value.length + files.length > MAX_ASSET_ORIGIN_EVIDENCE) {
      setError(tx(
        `Не больше ${MAX_ASSET_ORIGIN_EVIDENCE} файлов`,
        `Höchstens ${MAX_ASSET_ORIGIN_EVIDENCE} Dateien`,
      ));
      return;
    }
    if (files.some((file) => file.size > MAX_ASSET_ORIGIN_EVIDENCE_FILE_SIZE)) {
      setError(tx("Размер файла не должен превышать 25 МБ", "Die Datei darf höchstens 25 MB groß sein"));
      return;
    }
    const jobs = files
      .map((file) => {
        const form = assetOriginEvidenceUploadForm(file, subject);
        return form ? { file, form } : null;
      })
      .filter((entry): entry is { file: File; form: FormData } => entry !== null);
    if (jobs.length === 0) return;

    setUploading(true);
    await runWithFinally(
      async () => {
        const results = await Promise.allSettled(
          jobs.map(async ({ file, form }) => {
            const uploaded = await uploadDocument(form);
            return { documentId: uploaded.id, filename: file.name };
          }),
        );
        const added: AssetOriginEvidence[] = [];
        let firstError: unknown = null;
        for (const result of results) {
          if (result.status === "fulfilled") {
            added.push(result.value);
          } else if (firstError === null) {
            firstError = result.reason;
          }
        }
        if (added.length > 0) {
          onChange([...value, ...added]);
        }
        if (firstError !== null) {
          setError(
            firstError instanceof Error && firstError.message
              ? firstError.message
              : tx("Не удалось загрузить файл", "Datei konnte nicht hochgeladen werden"),
          );
        }
      },
      () => {
        setUploading(false);
      },
    );
  }

  return (
    <div data-asset-origin-evidence className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[13px] font-medium text-foreground">
          {tx("Подтверждающие документы о происхождении активов", "Nachweise zur Herkunft der Vermögenswerte")}
        </span>
        <span className="inline-flex">
          <input
            id={inputId}
            type="file"
            multiple
            className="peer sr-only"
            accept=".pdf,.jpg,.jpeg,.png"
            disabled={blocked}
            onChange={(event) => {
              const files = Array.from(event.currentTarget.files ?? []);
              event.currentTarget.value = "";
              void upload(files);
            }}
          />
          <label
            htmlFor={inputId}
            className={cn(
              buttonVariants({ variant: "outline", size: "sm" }),
              "h-8 cursor-pointer rounded-lg peer-focus-visible:ring-2 peer-focus-visible:ring-ring",
              blocked && "pointer-events-none opacity-50",
            )}
          >
            {uploading
              ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
              : <Upload aria-hidden="true" className="size-3.5" />}
            {uploading ? tx("Загрузка…", "Wird hochgeladen…") : tx("Загрузить файлы", "Dateien hochladen")}
          </label>
        </span>
      </div>
      {hasSubject ? null : <StatusChip role="status" tone="warning" className="flex items-start"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>
        {tx("Сначала выберите пациента.", "Wählen Sie zuerst den Patienten aus.")}
      </span></StatusChip>}
      {value.length > 0 ? (
        <ul className="divide-y divide-border/60 overflow-hidden rounded-lg border border-border/60">
          {value.map((item) => (
            <li
              key={item.documentId}
              className="flex min-h-10 items-center justify-between gap-3 bg-muted/20 px-3 py-1.5"
            >
              <span className="flex min-w-0 items-center gap-2 text-sm text-foreground">
                <FileText aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                <span className="truncate">{item.filename || tx("Документ", "Dokument")}</span>
              </span>
              <button
                type="button"
                disabled={disabled || uploading}
                className="flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-50"
                title={tx("Убрать из формуляра (файл остаётся в документах)", "Aus dem Bogen entfernen (die Datei bleibt in der Akte)")}
                aria-label={`${tx("Убрать", "Entfernen")}: ${item.filename}`}
                onClick={() => onChange(value.filter((entry) => entry.documentId !== item.documentId))}
              >
                <X className="size-4" />
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      {error ? <p role="alert" className="text-xs leading-4 text-destructive">{error}</p> : null}
    </div>
  );
}
