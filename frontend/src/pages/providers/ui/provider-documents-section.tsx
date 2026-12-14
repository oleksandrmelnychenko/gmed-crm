import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { ContactRound, NotebookPen, Download, FileText, FileUp, FolderOpen, LoaderCircle, Paperclip, Plus, Search } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetActionsFooter } from "@/components/admin-page-patterns";
import { Field, checkboxClass, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { Input } from "@/components/ui/input";
import { apiFetch, clearApiCache, downloadApiFile } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import type { PatientSummary } from "@/pages/patients/model/list-model";
import { runWithErrorHandling } from "../model/async-helpers";
import type { ProviderDetail } from "../model/types";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";

type ProviderDocument = {
  id: string;
  patient_id: string | null;
  patient_name: string | null;
  patient_number: string | null;
  auto_name: string;
  original_filename: string | null;
  is_medical: boolean;
  mime_type: string | null;
  file_size: number | null;
  uploaded_by_name: string;
  created_at: string;
};

type PatientOption = {
  id: string;
  patientNumber: string;
  name: string;
};

type ErrorState = {
  message: string;
  isFallback: boolean;
};

const EMPTY_ERROR: ErrorState = { message: "", isFallback: false };

const copy = {
  de: {
    title: "Dokumente",
    upload: "Dokument hochladen",
    search: "Dokument oder Patient suchen",
    allPatients: "Alle Patienten",
    name: "Bezeichnung",
    patient: "Patient",
    type: "Typ",
    uploaded: "Hochgeladen",
    actions: "Aktionen",
    medical: "Medizinisch",
    provider: "Provider-Dokument",
    noPatient: "Ohne Patient",
    empty: "Noch keine Dokumente mit diesem Provider verknüpft",
    file: "Datei",
    titleField: "Bezeichnung",
    notes: "Notiz",
    linkPatient: "Patient zuordnen",
    medicalToggle: "Medizinisches Dokument",
    cancel: "Abbrechen",
    save: "Hochladen",
    saving: "Wird hochgeladen",
    chooseFile: "PDF, Bild oder Word-Datei auswählen",
    error: "Dokument konnte nicht verarbeitet werden",
  },
  ru: {
    title: "Документы",
    upload: "Загрузить документ",
    search: "Поиск по документу или пациенту",
    allPatients: "Все пациенты",
    name: "Название",
    patient: "Пациент",
    type: "Тип",
    uploaded: "Загружено",
    actions: "Действия",
    medical: "Медицинский",
    provider: "Документ провайдера",
    noPatient: "Без пациента",
    empty: "У этого провайдера пока нет документов",
    file: "Файл",
    titleField: "Название",
    notes: "Примечание",
    linkPatient: "Привязать пациента",
    medicalToggle: "Медицинский документ",
    cancel: "Отмена",
    save: "Загрузить",
    saving: "Загрузка",
    chooseFile: "Выберите PDF, изображение или файл Word",
    error: "Не удалось обработать документ",
  },
} as const;

type ProviderDocumentsCopy = (typeof copy)[keyof typeof copy];

function formatSize(value: number | null) {
  if (!value) return "—";
  if (value < 1024 * 1024) return `${Math.round(value / 1024)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

function toErrorState(err: unknown): ErrorState {
  if (err instanceof Error && err.message) {
    return { message: err.message, isFallback: false };
  }
  return { message: "", isFallback: true };
}

function ProviderDocumentUploadDialog({
  providerId,
  patientOptions,
  labels,
  onClose,
  onUploaded,
}: {
  providerId: string;
  patientOptions: PatientOption[];
  labels: ProviderDocumentsCopy;
  onClose: () => void;
  onUploaded: () => void;
}) {
  const fileRef = useRef<HTMLInputElement>(null);
  const submittingRef = useRef(false);
  const [submitting, setSubmitting] = useState(false);
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [notes, setNotes] = useState("");
  const [patientId, setPatientId] = useState("");
  const [isMedical, setIsMedical] = useState(false);
  const [uploadError, setUploadError] = useState<ErrorState>(EMPTY_ERROR);
  const errorMessage = uploadError.isFallback ? labels.error : uploadError.message;

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting || submittingRef.current || !file || (isMedical && !patientId)) return;
    submittingRef.current = true;
    setSubmitting(true);
    setUploadError(EMPTY_ERROR);
    const selectedFile = file;
    const trimmedTitle = title.trim();
    const trimmedNotes = notes.trim();
    const selectedPatientId = patientId;
    const medicalFlag = String(isMedical);
    const targetPath = `/providers/${providerId}/documents`;

    await runWithErrorHandling(
      async () => {
        const body = new FormData();
        body.append("file", selectedFile);
        body.append("title", trimmedTitle);
        body.append("notes", trimmedNotes);
        body.append("patient_id", selectedPatientId);
        body.append("is_medical", medicalFlag);
        await apiFetch(targetPath, {
          method: "POST",
          body,
          timeoutMs: 90_000,
        });
        clearApiCache(targetPath);
        onUploaded();
      },
      (err) => {
        setUploadError(toErrorState(err));
      },
      () => {
        submittingRef.current = false;
        setSubmitting(false);
      },
    );
  }

  return (
    <Dialog open onOpenChange={(nextOpen) => { if (!nextOpen) onClose(); }}>
      <AdminDialogScaffold
        icon={FileUp}
        title={labels.upload}
        maxWidthClassName="sm:max-w-[640px]"
        onSubmit={(event) => void submit(event)}
        footer={
          <SheetActionsFooter>
            <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={submitting} onClick={onClose}>{labels.cancel}</Button>
            <Button type="submit" size="sm" className="h-8 gap-1.5 rounded-lg" disabled={submitting || !file || (isMedical && !patientId)}>{submitting ? <LoaderCircle className="size-3.5 animate-spin" /> : <FileText className="size-3.5" />}{submitting ? labels.saving : labels.save}</Button>
          </SheetActionsFooter>
        }
      >
        {errorMessage ? <p role="alert" className="rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{errorMessage}</p> : null}
        <AdminFormSection icon={Paperclip} title={labels.file}>
          <input ref={fileRef} aria-label={labels.file} type="file" required accept=".pdf,.png,.jpg,.jpeg,.webp,.doc,.docx" className="hidden" onChange={(event) => setFile(event.target.files?.[0] ?? null)} />
          <Button type="button" variant="outline" className="h-auto min-h-10 w-full justify-start gap-2 rounded-lg bg-muted/40 py-2 text-left text-xs whitespace-normal" onClick={() => fileRef.current?.click()}><Paperclip className="size-4 shrink-0 text-primary" /><span className="min-w-0 break-all">{file?.name || labels.chooseFile}</span></Button>
          <Field label={labels.titleField} htmlFor="provider-document-title"><Input id="provider-document-title" className={inputClass} value={title} maxLength={255} placeholder={file?.name || ""} onChange={(event) => setTitle(event.target.value)} /></Field>
        </AdminFormSection>
        <AdminFormSection icon={ContactRound} title={labels.linkPatient}>
          <Field label={labels.patient} htmlFor="provider-document-patient"><NativeComboboxSelect id="provider-document-patient" className={selectClass} value={patientId} required={isMedical} onChange={(event) => setPatientId(event.target.value)}><option value="">{labels.noPatient}</option>{patientOptions.map((patient) => <option key={patient.id} value={patient.id}>{patient.name} · {patient.patientNumber}</option>)}</NativeComboboxSelect></Field>
          <label className="flex items-start gap-2 py-1 text-xs"><input type="checkbox" className={checkboxClass} checked={isMedical} onChange={(event) => setIsMedical(event.target.checked)} /><span className="font-medium">{labels.medicalToggle}</span></label>
        </AdminFormSection>
        <AdminFormSection icon={NotebookPen} title={labels.notes}>
          <textarea aria-label={labels.notes} className={textareaClass} value={notes} maxLength={4000} onChange={(event) => setNotes(event.target.value)} />
        </AdminFormSection>
      </AdminDialogScaffold>
    </Dialog>
  );
}

export function ProviderDocumentsSection({
  detail,
  canManage,
}: {
  detail: ProviderDetail;
  canManage: boolean;
}) {
  const { lang } = useLang();
  const labels = copy[lang];
  const loadSeqRef = useRef(0);
  const loadAbortRef = useRef<AbortController | null>(null);
  const [documents, setDocuments] = useState<ProviderDocument[]>([]);
  const [patientFilter, setPatientFilter] = useState("");
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [errorState, setErrorState] = useState<ErrorState>(EMPTY_ERROR);
  const [dialogOpen, setDialogOpen] = useState(false);
  const linkedPatientOptions = useMemo<PatientOption[]>(
    () => detail.linked_patients.map((patient) => ({
      id: patient.id,
      patientNumber: patient.patient_id,
      name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
    })),
    [detail.linked_patients],
  );
  const [fetchedPatients, setFetchedPatients] = useState<PatientOption[] | null>(null);
  const patientOptions = canManage && fetchedPatients ? fetchedPatients : linkedPatientOptions;
  const errorMessage = errorState.isFallback ? labels.error : errorState.message;

  useEffect(() => {
    if (!canManage) return;
    let cancelled = false;
    const controller = new AbortController();
    void apiFetch<PatientSummary[]>("/patients?active_only=true", {
      cacheTtlMs: 30_000,
      signal: controller.signal,
    })
      .then((patients) => {
        if (cancelled) return;
        setFetchedPatients(patients.map((patient) => ({
          id: patient.id,
          patientNumber: patient.patient_id,
          name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
        })).sort((left, right) => left.name.localeCompare(right.name)));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [canManage]);

  const loadDocuments = useCallback(async () => {
    loadAbortRef.current?.abort();
    const controller = new AbortController();
    loadAbortRef.current = controller;
    const seq = ++loadSeqRef.current;
    setLoading(true);
    setErrorState(EMPTY_ERROR);
    const params = new URLSearchParams();
    if (patientFilter) params.set("patient_id", patientFilter);
    const trimmedQuery = query.trim();
    if (trimmedQuery) params.set("q", trimmedQuery);
    const path = `/providers/${detail.id}/documents${params.size ? `?${params.toString()}` : ""}`;

    await runWithErrorHandling(
      async () => {
        const rows = await apiFetch<ProviderDocument[]>(path, {
          forceFresh: true,
          signal: controller.signal,
        });
        if (controller.signal.aborted || loadSeqRef.current !== seq) return;
        setDocuments(rows);
      },
      (loadError) => {
        if (controller.signal.aborted || loadSeqRef.current !== seq) return;
        setErrorState(toErrorState(loadError));
      },
      () => {
        if (!controller.signal.aborted && loadSeqRef.current === seq) {
          setLoading(false);
        }
      },
    );
  }, [detail.id, patientFilter, query]);

  useEffect(() => {
    const timer = window.setTimeout(() => void loadDocuments(), 200);
    return () => {
      window.clearTimeout(timer);
      loadAbortRef.current?.abort();
    };
  }, [loadDocuments]);

  const handleOpenUpload = useCallback(() => {
    setErrorState(EMPTY_ERROR);
    setDialogOpen(true);
  }, []);

  const handleCloseUpload = useCallback(() => {
    setDialogOpen(false);
  }, []);

  const handleUploaded = useCallback(() => {
    setDialogOpen(false);
    void loadDocuments();
  }, [loadDocuments]);

  return (
    <section className="space-y-0 overflow-hidden rounded-lg bg-card">
      <div className="relative z-30 flex flex-wrap items-center gap-2 border-b border-border/70 bg-card p-2.5 sm:gap-1.5 sm:px-3 sm:py-2">
        <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
          <SectionHeading icon={FolderOpen}>{labels.title}</SectionHeading>
        </span>
        {canManage ? <Button type="button" size="sm" className="h-8 shrink-0 self-center rounded-lg" onClick={handleOpenUpload}><Plus className="size-3.5" />{labels.upload}</Button> : null}
        <span aria-hidden className="mx-1 hidden h-4 w-px shrink-0 self-center bg-border sm:inline-block" />
        <div className="relative w-full min-w-0 sm:min-w-[240px] sm:flex-1"><Search className="absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" /><Input data-readonly="exempt" className="h-8 bg-field pl-8 text-base lg:text-xs pointer-coarse:text-base" value={query} placeholder={labels.search} onChange={(event) => setQuery(event.target.value)} /></div>
        <NativeComboboxSelect className="h-8 w-full shrink-0 rounded-md border border-input bg-field px-3 text-base sm:w-[220px] lg:text-xs pointer-coarse:text-base" value={patientFilter} onChange={(event) => setPatientFilter(event.target.value)}>
          <option value="">{labels.allPatients}</option>
          {patientOptions.map((patient) => <option key={patient.id} value={patient.id}>{patient.name}</option>)}
        </NativeComboboxSelect>
      </div>

      {errorMessage && !dialogOpen ? <p className="border-b border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{errorMessage}</p> : null}
      <div className="divide-y md:hidden">
        {documents.map((document) => (
          <div key={document.id} className="space-y-2 p-3 text-sm [content-visibility:auto] [contain-intrinsic-size:auto_120px]">
            <div className="flex items-start justify-between gap-2">
              <div className="min-w-0 flex-1">
                <p className="break-words font-medium">{document.auto_name}</p>
                <p className="mt-0.5 break-all text-xs text-muted-foreground">{document.original_filename} · {formatSize(document.file_size)}</p>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <DocumentSignatureAction documentId={document.id} title={document.original_filename || document.auto_name} iconOnly onDone={() => void loadDocuments()} />
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
                  aria-label={document.original_filename || document.auto_name}
                  title={document.original_filename || document.auto_name}
                  onClick={() => {
                    setErrorState(EMPTY_ERROR);
                    void downloadApiFile(`/documents/${document.id}/download`, document.original_filename || document.auto_name).catch((downloadError: unknown) => {
                      setErrorState(toErrorState(downloadError));
                    });
                  }}
                >
                  <Download />
                </Button>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Badge variant="outline" className={document.is_medical ? "border-sky-200 bg-sky-50 text-sky-700" : ""}>{document.is_medical ? labels.medical : labels.provider}</Badge>
            </div>
            <dl className="grid grid-cols-2 gap-x-3 gap-y-1.5 text-xs">
              <div className="min-w-0">
                <dt className="text-muted-foreground">{labels.patient}</dt>
                <dd className="mt-0.5 break-words text-foreground">
                  <span>{document.patient_name || labels.noPatient}</span>
                  {document.patient_number ? <span className="block text-muted-foreground">{document.patient_number}</span> : null}
                </dd>
              </div>
              <div className="min-w-0">
                <dt className="text-muted-foreground">{labels.uploaded}</dt>
                <dd className="mt-0.5 break-words text-foreground">
                  <span>{formatAppDate(document.created_at)}</span>
                  <span className="block text-muted-foreground">{document.uploaded_by_name}</span>
                </dd>
              </div>
            </dl>
          </div>
        ))}
        {!loading && documents.length === 0 ? <p className="px-3 py-5 text-center text-sm text-muted-foreground">{labels.empty}</p> : null}
        {loading ? <div className="px-3 py-5 text-center"><LoaderCircle className="mx-auto size-5 animate-spin text-muted-foreground" /></div> : null}
      </div>
      <div className="hidden overflow-x-auto md:block">
        <table className="w-full min-w-[720px] text-left text-sm">
          <thead className="bg-muted/50 text-xs text-muted-foreground"><tr><th className="px-3 py-2">{labels.name}</th><th className="px-3 py-2">{labels.patient}</th><th className="px-3 py-2">{labels.type}</th><th className="px-3 py-2">{labels.uploaded}</th><th className="w-11 px-1 py-2 text-right"><span className="sr-only">{labels.actions}</span></th></tr></thead>
          <tbody className="divide-y">
            {documents.map((document) => (
              <tr key={document.id} className="hover:bg-muted/20">
                <td className="px-3 py-2.5"><p className="font-medium">{document.auto_name}</p><p className="mt-0.5 text-xs text-muted-foreground">{document.original_filename} · {formatSize(document.file_size)}</p></td>
                <td className="px-3 py-2.5"><p>{document.patient_name || labels.noPatient}</p>{document.patient_number ? <p className="text-xs text-muted-foreground">{document.patient_number}</p> : null}</td>
                <td className="px-3 py-2.5"><Badge variant="outline" className={document.is_medical ? "border-sky-200 bg-sky-50 text-sky-700" : ""}>{document.is_medical ? labels.medical : labels.provider}</Badge></td>
                <td className="px-3 py-2.5"><p>{formatAppDate(document.created_at)}</p><p className="text-xs text-muted-foreground">{document.uploaded_by_name}</p></td>
                <td className="px-1 py-2.5"><div className="flex items-center justify-end gap-1"><DocumentSignatureAction documentId={document.id} title={document.original_filename || document.auto_name} iconOnly onDone={() => void loadDocuments()} /><Button type="button" size="icon-sm" variant="ghost" className="pointer-coarse:min-h-11 pointer-coarse:min-w-11" aria-label={document.original_filename || document.auto_name} title={document.original_filename || document.auto_name} onClick={() => { setErrorState(EMPTY_ERROR); void downloadApiFile(`/documents/${document.id}/download`, document.original_filename || document.auto_name).catch((downloadError: unknown) => { setErrorState(toErrorState(downloadError)); }); }}><Download /></Button></div></td>
              </tr>
            ))}
            {!loading && documents.length === 0 ? <tr><td colSpan={5} className="px-3 py-5 text-center text-muted-foreground">{labels.empty}</td></tr> : null}
            {loading ? <tr><td colSpan={5} className="px-3 py-5 text-center"><LoaderCircle className="mx-auto size-5 animate-spin text-muted-foreground" /></td></tr> : null}
          </tbody>
        </table>
      </div>

      {dialogOpen ? (
        <ProviderDocumentUploadDialog
          providerId={detail.id}
          patientOptions={patientOptions}
          labels={labels}
          onClose={handleCloseUpload}
          onUploaded={handleUploaded}
        />
      ) : null}
    </section>
  );
}
