import { useEffect, useRef, useState } from "react";
import { Check, Download, Files, FileText, Paperclip, Plus } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { apiFetch, clearApiCache, downloadApiFile } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { runWithFinally } from "../model/async-helpers";

const ALLOWED_DOC_EXT_RE = /\.(pdf|png|jpe?g|webp|docx?)$/i;
const READ_ROLES = new Set(["ceo", "billing", "patient_manager", "concierge"]);
const UPLOAD_ROLES = new Set(["ceo", "patient_manager", "concierge"]);
const EMPTY_DOCUMENTS: HotelDocument[] = [];

const copy = {
  ru: { title: "Документы гостиницы", add: "Добавить файл", name: "Название документа", notes: "Комментарий", choose: "Выбрать файл", save: "Загрузить", busy: "Загрузка…", cancel: "Отмена", empty: "Документы ещё не добавлены", download: "Скачать", failed: "Не удалось загрузить документы", uploadFailed: "Не удалось сохранить файл. Можно повторить загрузку.", downloadFailed: "Не удалось скачать файл", invalid: "Выберите непустой PDF, изображение или Word до 25 МБ", retry: "Повторить", link: "Чтобы прикреплять договоры, выберите гостиницу из провайдеров в карточке бронирования.", permission: "Документы доступны сотрудникам с правом просмотра документов провайдера.", formats: "PDF, PNG, JPG, WebP, DOC, DOCX · до 25 МБ", saved: "Файл сохранён" },
  de: { title: "Hoteldokumente", add: "Datei hinzufügen", name: "Dokumenttitel", notes: "Kommentar", choose: "Datei auswählen", save: "Hochladen", busy: "Wird geladen…", cancel: "Abbrechen", empty: "Noch keine Dokumente", download: "Herunterladen", failed: "Dokumente konnten nicht geladen werden", uploadFailed: "Datei konnte nicht gespeichert werden. Upload erneut versuchen.", downloadFailed: "Datei konnte nicht heruntergeladen werden", invalid: "Nicht leere PDF-, Bild- oder Word-Datei bis 25 MB auswählen", retry: "Erneut versuchen", link: "Zum Anhängen von Verträgen das Hotel in der Buchung aus den Anbietern auswählen.", permission: "Dokumente sind für Mitarbeiter mit Leserecht für Anbieterdokumente verfügbar.", formats: "PDF, PNG, JPG, WebP, DOC, DOCX · bis 25 MB", saved: "Datei gespeichert" },
} as const;

type HotelDocument = {
  id: string;
  auto_name: string;
  original_filename: string | null;
  created_at: string;
  notes: string | null;
};

export function HotelDocuments({
  providerId,
  role,
  lang,
  onDirty,
}: {
  providerId: string | null;
  role: string;
  lang: Lang;
  onDirty: (id: string, dirty: boolean) => void;
}) {
  const labels = copy[lang];
  const canRead = READ_ROLES.has(role);
  const canUpload = UPLOAD_ROLES.has(role);
  const [reloadVersion, setReloadVersion] = useState(0);
  const fetchKey = providerId && canRead ? `${providerId}:${reloadVersion}` : "";
  const [loadedState, setLoadedState] = useState<{
    key: string;
    documents: HotelDocument[];
    failed: boolean;
  }>({ key: "", documents: EMPTY_DOCUMENTS, failed: false });
  const [downloadFailed, setDownloadFailed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [notes, setNotes] = useState("");
  const [busy, setBusy] = useState(false);
  const [uploadError, setUploadError] = useState("");
  const [saved, setSaved] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const dirtyKey = `documents:${providerId}`;

  const loading = Boolean(fetchKey) && loadedState.key !== fetchKey;
  const documents = loadedState.key === fetchKey ? loadedState.documents : EMPTY_DOCUMENTS;
  const error = downloadFailed
    ? labels.downloadFailed
    : loadedState.key === fetchKey && loadedState.failed
      ? labels.failed
      : "";

  useEffect(() => {
    if (!providerId || !canRead || !fetchKey) return;
    const controller = new AbortController();
    void apiFetch<HotelDocument[]>(`/providers/${providerId}/documents?general_only=true`, {
      forceFresh: true,
      signal: controller.signal,
    })
      .then((rows) => {
        if (controller.signal.aborted) return;
        setLoadedState({ key: fetchKey, documents: rows, failed: false });
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        setLoadedState({ key: fetchKey, documents: EMPTY_DOCUMENTS, failed: true });
      });
    return () => {
      controller.abort();
    };
  }, [canRead, fetchKey, providerId]);

  function notifyDirty(nextFile: File | null, nextTitle: string, nextNotes: string, nextBusy: boolean) {
    onDirty(dirtyKey, Boolean(nextFile || nextTitle || nextNotes || nextBusy));
  }

  function reset() {
    setFile(null);
    setTitle("");
    setNotes("");
    setUploadError("");
    setAdding(false);
    onDirty(dirtyKey, false);
  }

  async function upload() {
    if (!file || !providerId || busy) return;
    if (!file.size || file.size > 25 * 1024 * 1024 || !ALLOWED_DOC_EXT_RE.test(file.name)) {
      setUploadError(labels.invalid);
      return;
    }
    setBusy(true);
    setUploadError("");
    setSaved(false);
    onDirty(dirtyKey, true);
    let uploadedOk = false;
    await runWithFinally(
      async () => {
        try {
          const body = new FormData();
          body.append("file", file);
          body.append("title", title.trim());
          body.append("notes", notes.trim());
          body.append("is_medical", "false");
          await apiFetch(`/providers/${providerId}/documents`, {
            method: "POST",
            body,
            timeoutMs: 90000,
          });
          uploadedOk = true;
          clearApiCache(`/providers/${providerId}/documents`);
          reset();
          setSaved(true);
          setDownloadFailed(false);
          setReloadVersion((value) => value + 1);
        } catch {
          setUploadError(labels.uploadFailed);
        }
      },
      () => {
        setBusy(false);
        if (!uploadedOk) {
          notifyDirty(file, title, notes, false);
        }
      },
    );
  }

  async function download(document: HotelDocument) {
    setDownloadFailed(false);
    const filename = document.original_filename || document.auto_name;
    try {
      await downloadApiFile(`/documents/${document.id}/download`, filename);
    } catch {
      setDownloadFailed(true);
    }
  }

  return (
    <section className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card" data-testid="hotel-documents">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-border/70 bg-card px-3 py-2">
        <h3 className="flex items-center gap-2 text-sm font-semibold">
          <SectionHeading icon={Files}>{labels.title}</SectionHeading>
          {canRead && !loading ? (
            <span className="rounded-full border border-border/70 bg-card px-2 py-0.5 font-mono text-xs font-normal text-muted-foreground">
              {documents.length}
            </span>
          ) : null}
        </h3>
        {providerId && canUpload && !adding ? (
          <Button
            size="sm"
            className="pointer-coarse:min-h-11"
            onClick={() => {
              setAdding(true);
              setSaved(false);
            }}
          >
            <Plus className="size-3.5" />
            {labels.add}
          </Button>
        ) : null}
      </header>
      <div className="space-y-2 p-3">
        {!providerId || !canRead ? (
          <p className="text-xs leading-5 text-muted-foreground">{!providerId ? labels.link : labels.permission}</p>
        ) : null}
        {saved ? (
          <p role="status" className="flex items-center gap-1.5 text-xs text-emerald-700">
            <Check className="size-3.5" />
            {labels.saved}
          </p>
        ) : null}
        {error ? (
          <div
            role="alert"
            className="flex flex-wrap items-center gap-2 rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs text-destructive"
          >
            {error}
            <Button
              size="sm"
              variant="outline"
              className="pointer-coarse:min-h-11"
              onClick={() => {
                setDownloadFailed(false);
                setReloadVersion((value) => value + 1);
              }}
            >
              {labels.retry}
            </Button>
          </div>
        ) : null}
        {adding ? (
          <form
            className="space-y-2 border-t border-border/60 pt-2"
            onSubmit={(event) => {
              event.preventDefault();
              void upload();
            }}
          >
            <input
              ref={fileInput}
              type="file"
              aria-label={labels.choose}
              accept=".pdf,.png,.jpg,.jpeg,.webp,.doc,.docx"
              className="hidden"
              disabled={busy}
              onChange={(event) => {
                const nextFile = event.target.files?.[0] ?? null;
                setFile(nextFile);
                setUploadError("");
                notifyDirty(nextFile, title, notes, busy);
              }}
            />
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              className="h-auto min-h-9 max-w-full whitespace-normal break-all text-left pointer-coarse:min-h-11"
              onClick={() => fileInput.current?.click()}
            >
              <Paperclip className="size-4 shrink-0" />
              {file?.name || labels.choose}
            </Button>
            <p className="text-xs text-muted-foreground">{labels.formats}</p>
            <label className="block space-y-1.5 text-xs font-medium text-muted-foreground">
              {labels.name}
              <Input
                className="text-base lg:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base"
                maxLength={255}
                value={title}
                placeholder={file?.name}
                disabled={busy}
                onChange={(event) => {
                  const nextTitle = event.target.value;
                  setTitle(nextTitle);
                  notifyDirty(file, nextTitle, notes, busy);
                }}
              />
            </label>
            <label className="block space-y-1.5 text-xs font-medium text-muted-foreground">
              {labels.notes}
              <textarea
                maxLength={4000}
                className="min-h-20 w-full rounded-lg border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base font-normal text-foreground outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/35"
                disabled={busy}
                value={notes}
                onChange={(event) => {
                  const nextNotes = event.target.value;
                  setNotes(nextNotes);
                  notifyDirty(file, title, nextNotes, busy);
                }}
              />
            </label>
            {uploadError ? (
              <p role="alert" className="rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs text-destructive">
                {uploadError}
              </p>
            ) : null}
            <div className="flex flex-wrap justify-end gap-2">
              <Button type="button" variant="outline" size="sm" className="pointer-coarse:min-h-11" disabled={busy} onClick={reset}>
                {labels.cancel}
              </Button>
              <Button type="submit" size="sm" className="pointer-coarse:min-h-11" disabled={busy || !file}>
                {busy ? labels.busy : labels.save}
              </Button>
            </div>
          </form>
        ) : null}
        {providerId && canRead ? (
          loading ? (
            <p role="status" className="text-xs text-muted-foreground">
              {labels.busy}
            </p>
          ) : (
            <ul className="divide-y divide-border/70 overflow-hidden rounded-lg border border-border/70">
              {documents.map((document) => (
                <li
                  key={document.id}
                  className="flex items-start gap-2 px-3 py-2 [content-visibility:auto] [contain-intrinsic-size:auto_60px]"
                >
                  <span className="flex shrink-0 items-center justify-center text-foreground">
                    <FileText className="size-5" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="break-words text-sm font-medium">{document.auto_name}</p>
                    <p className="mt-0.5 break-all text-xs text-muted-foreground">
                      {document.original_filename} · {formatAppDate(document.created_at)}
                    </p>
                    {document.notes ? (
                      <p className="mt-1 whitespace-pre-wrap break-words text-xs leading-5 text-muted-foreground">
                        {document.notes}
                      </p>
                    ) : null}
                  </div>
                  <Button
                    size="icon-sm"
                    variant="outline"
                    className="shrink-0 pointer-coarse:min-h-11 pointer-coarse:min-w-11"
                    aria-label={`${labels.download}: ${document.auto_name}`}
                    title={labels.download}
                    onClick={() => void download(document)}
                  >
                    <Download className="size-4" />
                  </Button>
                </li>
              ))}
              {!documents.length && !error ? (
                <li className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.empty}</li>
              ) : null}
            </ul>
          )
        ) : null}
      </div>
    </section>
  );
}
