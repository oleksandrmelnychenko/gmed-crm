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

function formatSize(value: number | null) {
  if (!value) return "—";
  if (value < 1024 * 1024) return `${Math.round(value / 1024)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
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
  const fileRef = useRef<HTMLInputElement>(null);
  const loadSeqRef = useRef(0);
  const loadAbortRef = useRef<AbortController | null>(null);
  const submittingRef = useRef(false);
  const [documents, setDocuments] = useState<ProviderDocument[]>([]);
  const [patientFilter, setPatientFilter] = useState("");
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [file, setFile] = useState<File | null>(null);
  const [title, setTitle] = useState("");
  const [notes, setNotes] = useState("");
  const [patientId, setPatientId] = useState("");
  // Off by default: most uploads are contracts and price lists; a medical
  // document is ticked on purpose and then needs a patient (QA C-09).
  const [isMedical, setIsMedical] = useState(false);
  const linkedPatientOptions = useMemo(
    () => detail.linked_patients.map((patient) => ({
      id: patient.id,
      patientNumber: patient.patient_id,
      name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
    })),
    [detail.linked_patients],
  );
  const [patientOptions, setPatientOptions] = useState(linkedPatientOptions);

  useEffect(() => {
    setPatientOptions(linkedPatientOptions);
    if (!canManage) return;
    let cancelled = false;
    void apiFetch<PatientSummary[]>("/patients?active_only=true", { cacheTtlMs: 30_000 })
      .then((patients) => {
        if (cancelled) return;
        setPatientOptions(patients.map((patient) => ({
          id: patient.id,
          patientNumber: patient.patient_id,
          name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
        })).sort((left, right) => left.name.localeCompare(right.name)));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [canManage, linkedPatientOptions]);

  const loadDocuments = useCallback(async () => {
    loadAbortRef.current?.abort();
    const controller = new AbortController();
    loadAbortRef.current = controller;
    const seq = ++loadSeqRef.current;
    setLoading(true);
    setError("");
    try {
      const params = new URLSearchParams();
      if (patientFilter) params.set("patient_id", patientFilter);
      if (query.trim()) params.set("q", query.trim());
      const path = `/providers/${detail.id}/documents${params.size ? `?${params.toString()}` : ""}`;
      const rows = await apiFetch<ProviderDocument[]>(path, {
        forceFresh: true,
        signal: controller.signal,
      });
      if (controller.signal.aborted || loadSeqRef.current !== seq) return;
      setDocuments(rows);
    } catch (loadError) {
      if (controller.signal.aborted || loadSeqRef.current !== seq) return;
      setError(loadError instanceof Error ? loadError.message : labels.error);
    } finally {
      if (!controller.signal.aborted && loadSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, [detail.id, labels.error, patientFilter, query]);

  useEffect(() => {
    const timer = window.setTimeout(() => void loadDocuments(), 200);
    return () => {
      window.clearTimeout(timer);
      loadAbortRef.current?.abort();
    };
  }, [loadDocuments]);

  function openUpload() {
    setFile(null);
    setTitle("");
    setNotes("");
    setPatientId("");
    setIsMedical(false);
    setError("");
    setDialogOpen(true);
  }

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting || submittingRef.current || !file || (isMedical && !patientId)) return;
    submittingRef.current = true;
    setSubmitting(true);
    setError("");
    try {
      const body = new FormData();
      body.append("file", file);
      body.append("title", title.trim());
      body.append("notes", notes.trim());
      body.append("patient_id", patientId);
      body.append("is_medical", String(isMedical));
      await apiFetch(`/providers/${detail.id}/documents`, {
        method: "POST",
        body,
        timeoutMs: 90_000,
      });
      clearApiCache(`/providers/${detail.id}/documents`);
      setDialogOpen(false);
      await loadDocuments();
    } catch (uploadError) {
      setError(uploadError instanceof Error ? uploadError.message : labels.error);
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  }

  return (
    <section className="space-y-0 overflow-hidden rounded-lg bg-card">
      <div className="relative z-30 flex flex-wrap items-center gap-2 border-b border-border/70 bg-card p-2.5 sm:gap-1.5 sm:px-3 sm:py-2">
        <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
          <SectionHeading icon={FolderOpen}>{labels.title}</SectionHeading>
        </span>
        {canManage ? <Button type="button" size="sm" className="h-8 shrink-0 self-center rounded-lg" onClick={openUpload}><Plus className="size-3.5" />{labels.upload}</Button> : null}
        <span aria-hidden className="mx-1 hidden h-4 w-px shrink-0 self-center bg-border sm:inline-block" />
        <div className="relative w-full min-w-0 sm:min-w-[240px] sm:flex-1"><Search className="absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" /><Input data-readonly="exempt" className="h-8 bg-field pl-8 text-base lg:text-xs pointer-coarse:text-base" value={query} placeholder={labels.search} onChange={(event) => setQuery(event.target.value)} /></div>
        <NativeComboboxSelect className="h-8 w-full shrink-0 rounded-md border border-input bg-field px-3 text-base sm:w-[220px] lg:text-xs pointer-coarse:text-base" value={patientFilter} onChange={(event) => setPatientFilter(event.target.value)}>
          <option value="">{labels.allPatients}</option>
          {patientOptions.map((patient) => <option key={patient.id} value={patient.id}>{patient.name}</option>)}
        </NativeComboboxSelect>
      </div>

      {error && !dialogOpen ? <p className="border-b border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{error}</p> : null}
      <div className="divide-y md:hidden">
        {documents.map((document) => (
          <div key={document.id} className="space-y-2 p-3 text-sm">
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
                    setError("");
                    void downloadApiFile(`/documents/${document.id}/download`, document.original_filename || document.auto_name).catch((downloadError: unknown) => {
                      setError(downloadError instanceof Error ? downloadError.message : labels.error);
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
                <td className="px-1 py-2.5"><div className="flex items-center justify-end gap-1"><DocumentSignatureAction documentId={document.id} title={document.original_filename || document.auto_name} iconOnly onDone={() => void loadDocuments()} /><Button type="button" size="icon-sm" variant="ghost" className="pointer-coarse:min-h-11 pointer-coarse:min-w-11" title={document.original_filename || document.auto_name} onClick={() => { setError(""); void downloadApiFile(`/documents/${document.id}/download`, document.original_filename || document.auto_name).catch((downloadError: unknown) => { setError(downloadError instanceof Error ? downloadError.message : labels.error); }); }}><Download /></Button></div></td>
              </tr>
            ))}
            {!loading && documents.length === 0 ? <tr><td colSpan={5} className="px-3 py-5 text-center text-muted-foreground">{labels.empty}</td></tr> : null}
            {loading ? <tr><td colSpan={5} className="px-3 py-5 text-center"><LoaderCircle className="mx-auto size-5 animate-spin text-muted-foreground" /></td></tr> : null}
          </tbody>
        </table>
      </div>

      <Dialog open={dialogOpen} onOpenChange={setDialogOpen}>
        <AdminDialogScaffold
          icon={FileUp}
          title={labels.upload}
          maxWidthClassName="sm:max-w-[640px]"
          onSubmit={(event) => void submit(event)}
          footer={
            <SheetActionsFooter>
              <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={submitting} onClick={() => setDialogOpen(false)}>{labels.cancel}</Button>
              <Button type="submit" size="sm" className="h-8 gap-1.5 rounded-lg" disabled={submitting || !file || (isMedical && !patientId)}>{submitting ? <LoaderCircle className="size-3.5 animate-spin" /> : <FileText className="size-3.5" />}{submitting ? labels.saving : labels.save}</Button>
            </SheetActionsFooter>
          }
        >
            {error ? <p role="alert" className="rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{error}</p> : null}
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
    </section>
  );
}
