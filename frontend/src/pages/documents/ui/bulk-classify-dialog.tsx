import { useEffect, useId, useMemo, useState } from "react";
import { LoaderCircle, Tags, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { Field, inputClass, selectClass } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { fetchDocumentCategories, updateDocument } from "@/pages/documents/data/document-api";
import { documentTypeOptions } from "@/pages/documents/model/document-type-options";

/** A document to classify: its id and what names it in a failure. */
export type BulkClassifyDocument = {
  id: string;
  auto_name?: string | null;
  original_filename?: string | null;
  filename?: string | null;
};

type Failure = { id: string; name: string; message: string };

/** Requests at a time: a few in parallel, without flooding the server with one per photo. */
const CONCURRENCY = 3;

function documentName(document: BulkClassifyDocument) {
  return (
    document.auto_name?.trim() || document.original_filename?.trim() || document.filename?.trim() || document.id
  );
}

function applyLabel(count: number, lang: "de" | "ru") {
  if (lang === "de") return `Auf ${count} ${count === 1 ? "Dokument" : "Dokumente"} anwenden`;
  const singular = count % 10 === 1 && count % 100 !== 11;
  return `Применить к ${count} ${singular ? "документу" : "документам"}`;
}

/**
 * One type (and, when filled, a document date and the issuing clinic) for
 * several documents at once (owner 2026-11-30): the existing update endpoint
 * once per document; an empty optional field keeps each document's value.
 * `onApplied` gets the ids that failed (empty when all were changed), after
 * which the list is refreshed; failures stay listed in the dialog.
 */
export function BulkClassifyDialog({
  open,
  documents,
  onOpenChange,
  onApplied,
}: {
  open: boolean;
  documents: readonly BulkClassifyDocument[];
  onOpenChange: (open: boolean) => void;
  onApplied: (failedIds: string[]) => void;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const fieldId = useId();
  const [arts, setArts] = useState<string[]>([]);
  const [art, setArt] = useState("");
  const [documentDate, setDocumentDate] = useState("");
  const [institution, setInstitution] = useState("");
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState(0);
  const [failures, setFailures] = useState<Failure[]>([]);

  useEffect(() => {
    if (!open) return;
    setArt("");
    setDocumentDate("");
    setInstitution("");
    setFailures([]);
    setProgress(0);
    let cancelled = false;
    // The standard types are offered without the lookups too.
    void fetchDocumentCategories()
      .then((lookups) => {
        if (!cancelled) setArts(lookups.arts);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [open]);

  const typeOptions = useMemo(
    () => documentTypeOptions(arts, lang, { specificOnly: true }),
    [arts, lang],
  );
  const count = documents.length;

  async function apply() {
    if (busy || count === 0 || !art) return;
    const payload: Record<string, string> = { art };
    if (documentDate) payload.document_date = documentDate;
    if (institution.trim()) payload.source_institution = institution.trim();
    const queue = [...documents];
    const failed: Failure[] = [];
    let done = 0;
    setBusy(true);
    setFailures([]);
    setProgress(0);
    async function worker() {
      for (let next = queue.shift(); next; next = queue.shift()) {
        try {
          await updateDocument(next.id, payload);
        } catch (error) {
          failed.push({
            id: next.id,
            name: documentName(next),
            message:
              error instanceof Error && error.message
                ? error.message
                : tx("Не удалось сохранить документ.", "Das Dokument konnte nicht gespeichert werden."),
          });
        }
        done += 1;
        setProgress(done);
      }
    }
    try {
      await Promise.all(Array.from({ length: Math.min(CONCURRENCY, count) }, () => worker()));
    } finally {
      setBusy(false);
    }
    const changed = count - failed.length;
    if (changed > 0) {
      toast.success(tx(`Классифицировано документов: ${changed}`, `Dokumente klassifiziert: ${changed}`));
    }
    onApplied(failed.map((item) => item.id));
    if (failed.length === 0) {
      onOpenChange(false);
    } else {
      setFailures(failed);
    }
  }

  return (
    <Dialog
      open={open}
      dirty={Boolean(art || documentDate || institution.trim()) && !busy}
      onOpenChange={(next) => {
        if (!busy) onOpenChange(next);
      }}
    >
      <DialogContent className="sm:max-w-[480px]">
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={Tags}>{tx("Классификация документов", "Dokumente klassifizieren")}</SectionHeading>
          </DialogTitle>
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            void apply();
          }}
        >
          <Field label={tx("Тип документа", "Dokumentart")} htmlFor={`${fieldId}-art`} required>
            <NativeComboboxSelect
              id={`${fieldId}-art`}
              value={art}
              required
              disabled={busy}
              onChange={(event) => setArt(event.target.value)}
              className={selectClass}
            >
              <option value="">{tx("Выберите тип", "Dokumentart wählen")}</option>
              {typeOptions.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={tx("Дата документа", "Dokumentdatum")} htmlFor={`${fieldId}-date`}>
              <Input
                id={`${fieldId}-date`}
                type="date"
                value={documentDate}
                disabled={busy}
                onChange={(event) => setDocumentDate(event.target.value)}
                className={inputClass}
              />
            </Field>
            <Field label={tx("Клиника / учреждение", "Klinik / Einrichtung")} htmlFor={`${fieldId}-institution`}>
              <Input
                id={`${fieldId}-institution`}
                value={institution}
                disabled={busy}
                onChange={(event) => setInstitution(event.target.value)}
                className={inputClass}
              />
            </Field>
          </div>
          {failures.length > 0 ? (
            <div role="alert" className="rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-xs text-destructive">
              <p className="font-medium">
                {tx(`Не удалось изменить: ${failures.length}`, `Nicht geändert: ${failures.length}`)}
              </p>
              <ul className="mt-1 max-h-40 space-y-0.5 overflow-y-auto">
                {failures.map((failure) => (
                  <li key={failure.id} className="wrap-anywhere" data-bulk-classify-failure={failure.id}>
                    <span className="font-medium">{failure.name}</span>: {failure.message}
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => onOpenChange(false)}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button type="submit" size="sm" disabled={busy || count === 0 || !art}>
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {busy ? `${tx("Сохранение…", "Wird gespeichert…")} ${progress}/${count}` : applyLabel(count, lang)}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** «Выбрано: N · Классифицировать» above a list with selected documents. */
export function BulkClassifyBar({
  count,
  disabled = false,
  className,
  onClassify,
  onClear,
}: {
  count: number;
  disabled?: boolean;
  className?: string;
  onClassify: () => void;
  onClear: () => void;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  if (count === 0) return null;
  return (
    <div
      className={cn(
        "flex flex-wrap items-center gap-2 rounded-lg border border-primary/30 bg-primary/5 px-3 py-1.5 text-sm",
        className,
      )}
      data-testid="bulk-classify-bar"
    >
      <span className="font-medium text-foreground tabular-nums">
        {tx("Выбрано", "Ausgewählt")}: {count}
      </span>
      <Button type="button" size="xs" disabled={disabled} onClick={onClassify}>
        <Tags aria-hidden="true" className="size-3.5" />
        {tx("Классифицировать", "Klassifizieren")}
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        className="ml-auto"
        title={tx("Снять выбор", "Auswahl aufheben")}
        aria-label={tx("Снять выбор", "Auswahl aufheben")}
        onClick={onClear}
      >
        <X aria-hidden="true" className="size-3.5" />
      </Button>
    </div>
  );
}
