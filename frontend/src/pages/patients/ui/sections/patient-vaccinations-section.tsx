import { useCallback, useEffect, useId, useMemo, useState, type FormEvent, type ReactNode } from "react";
import { FileText, LoaderCircle, Pencil, Plus, Syringe, Trash2, Upload, X } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect, countryLabel } from "@/components/ui/country-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import {
  createPatientVaccination,
  deletePatientVaccination,
  fetchPatientVaccinations,
  setPatientVaccinationStatus,
  updatePatientVaccination,
  uploadVaccinationProof,
  type PatientVaccination,
  type PatientVaccinations,
  type VaccinationDoseType,
  type VaccinationInput,
  type VaccinationOverviewRow,
  type VaccinationSource,
  type VaccinationStatus,
} from "@/pages/patients/data/patient-vaccinations";
import {
  VACCINATION_DISEASES,
  VACCINATION_DOSE_TYPES,
  VACCINATION_SOURCES,
  VACCINATION_STATUSES,
  cleanVaccinationInput,
  emptyVaccinationInput,
  sameVaccinationInput,
  vaccinationDiseaseLabel,
  vaccinationDoseLabel,
  vaccinationInputOf,
  vaccinationInputProblems,
  vaccinationSourceLabel,
  vaccinationStatusLabel,
  vaccinationDoseProgress,
  vaccineSuggestions,
  type VaccinationInputProblem,
} from "@/pages/patients/model/vaccinations";

type Tx = (ru: string, de: string) => string;
type Editor = { id: string | null; initial: VaccinationInput; draft: VaccinationInput; proofName: string | null };

const inputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-[13px] text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";

const STATUS_TONES: Record<VaccinationStatus, StatusChipTone> = {
  vaccinated: "success",
  incomplete: "warning",
  not_vaccinated: "error",
  unknown: "neutral",
};

const MAX_PROOF_SIZE = 25 * 1024 * 1024;

function Field({ label, children, className }: { label: ReactNode; children: ReactNode; className?: string }) {
  return (
    <label className={cn("block min-w-0", className)}>
      <span className="mb-1 block text-[12px] font-medium text-muted-foreground">{label}</span>
      {children}
    </label>
  );
}

function problemText(problem: VaccinationInputProblem, tx: Tx) {
  switch (problem) {
    case "disease": return tx("Выберите заболевание.", "Wählen Sie die Erkrankung aus.");
    case "disease_other": return tx("Укажите заболевание.", "Geben Sie die Erkrankung an.");
    case "date": return tx("Укажите дату прививки.", "Geben Sie das Impfdatum an.");
    case "future": return tx("Дата прививки не может быть в будущем.", "Das Impfdatum darf nicht in der Zukunft liegen.");
    case "dose": return tx("Выберите дозу.", "Wählen Sie die Dosis aus.");
    case "booster_before_date": return tx(
      "Ревакцинация не может быть раньше даты прививки.",
      "Die Auffrischung darf nicht vor dem Impfdatum liegen.",
    );
  }
}

export function PatientVaccinationsSection({
  patientId,
  canManage,
  lang,
  reloadKey = 0,
  onOpenDocument,
}: {
  patientId: string;
  canManage: boolean;
  lang: string;
  /** Changes when the card hears of a clinical change elsewhere. */
  reloadKey?: number;
  onOpenDocument?: (documentId: string) => void;
}) {
  const tx: Tx = (ru, de) => (lang === "de" ? de : ru);
  const [data, setData] = useState<PatientVaccinations>({ items: [], overview: [], updated_at: null });
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [localVersion, setLocalVersion] = useState(0);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [saving, setSaving] = useState(false);
  const [discardOpen, setDiscardOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<PatientVaccination | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [statusBusy, setStatusBusy] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    fetchPatientVaccinations(patientId)
      .then((next) => {
        if (!active) return;
        setData(next);
        setLoadError("");
      })
      .catch((cause: unknown) => {
        if (!active) return;
        setLoadError(cause instanceof Error && cause.message ? cause.message : tx("Не удалось загрузить", "Laden fehlgeschlagen"));
      })
      .finally(() => {
        if (active) setLoaded(true);
      });
    return () => {
      active = false;
    };
  }, [patientId, reloadKey, localVersion]);

  const reload = useCallback(() => setLocalVersion((value) => value + 1), []);

  const dirty = editor ? !sameVaccinationInput(editor.draft, editor.initial) : false;

  function requestClose() {
    if (saving) return;
    if (dirty) setDiscardOpen(true);
    else setEditor(null);
  }

  async function save() {
    if (!editor) return;
    const payload = cleanVaccinationInput(editor.draft);
    setSaving(true);
    try {
      if (editor.id) await updatePatientVaccination(patientId, editor.id, payload);
      else await createPatientVaccination(patientId, payload);
      setEditor(null);
      reload();
    } catch (cause: unknown) {
      toast.error(cause instanceof Error && cause.message ? cause.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    } finally {
      setSaving(false);
    }
  }

  async function confirmDelete() {
    if (!deleteTarget) return;
    setDeleting(true);
    try {
      await deletePatientVaccination(patientId, deleteTarget.id);
      setDeleteTarget(null);
      reload();
    } catch (cause: unknown) {
      toast.error(cause instanceof Error && cause.message ? cause.message : tx("Не удалось удалить", "Löschen fehlgeschlagen"));
    } finally {
      setDeleting(false);
    }
  }

  async function changeStatus(row: VaccinationOverviewRow, value: string) {
    const key = `${row.disease}:${row.disease_other ?? ""}`;
    setStatusBusy(key);
    try {
      await setPatientVaccinationStatus(
        patientId,
        row.disease,
        row.disease_other,
        value ? (value as VaccinationStatus) : null,
      );
      reload();
    } catch (cause: unknown) {
      toast.error(cause instanceof Error && cause.message ? cause.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    } finally {
      setStatusBusy(null);
    }
  }

  const items = data.items;

  return (
    <section data-testid="patient-vaccinations" className="rounded-xl border border-border/70 bg-card">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={Syringe}>{tx("Прививки", "Impfungen")}</SectionHeading>
          </h3>
          <Badge variant="outline" className="rounded-full border-border/60 bg-muted/25 text-foreground">{items.length}</Badge>
          {data.updated_at ? (
            <span data-testid="vaccinations-updated-at" className="text-[11px] text-muted-foreground">
              {tx("Обновлено", "Aktualisiert")} {formatAppDate(data.updated_at)}
            </span>
          ) : null}
        </div>
        {canManage ? (
          <Button
            type="button"
            size="sm"
            className="h-8 rounded-lg"
            onClick={() => setEditor({ id: null, initial: emptyVaccinationInput(), draft: emptyVaccinationInput(), proofName: null })}
          >
            <Plus aria-hidden="true" className="size-3.5" />
            {tx("Добавить прививку", "Impfung hinzufügen")}
          </Button>
        ) : null}
      </header>

      <div className="space-y-4 p-4">
        {loadError ? <p role="alert" className="text-xs text-destructive">{loadError}</p> : null}

        <div data-testid="vaccination-overview" className="overflow-x-auto">
          <table className="w-full min-w-[560px] text-[13px]">
            <thead>
              <tr className="text-left text-[11px] uppercase tracking-wide text-muted-foreground">
                <th className="py-1.5 pr-3 font-medium">{tx("Заболевание", "Erkrankung")}</th>
                <th className="py-1.5 pr-3 font-medium">{tx("Статус", "Status")}</th>
                <th className="py-1.5 pr-3 font-medium">{tx("Дозы", "Dosen")}</th>
                <th className="py-1.5 pr-3 font-medium">{tx("Последняя прививка", "Letzte Impfung")}</th>
                <th className="py-1.5 font-medium">{tx("Следующая ревакцинация", "Nächste Auffrischung")}</th>
              </tr>
            </thead>
            <tbody>
              {data.overview.map((row) => {
                const key = `${row.disease}:${row.disease_other ?? ""}`;
                const name = vaccinationDiseaseLabel(row.disease, row.disease_other, lang);
                return (
                  <tr key={key} data-disease={row.disease} className="border-t border-border/50">
                    <td className="py-1.5 pr-3 font-medium text-foreground">{name}</td>
                    <td className="py-1.5 pr-3">
                      <div className="flex flex-wrap items-center gap-2">
                        <StatusChip tone={STATUS_TONES[row.status] ?? "neutral"} data-testid="vaccination-status">
                          {vaccinationStatusLabel(row.status, lang)}
                        </StatusChip>
                        {canManage ? (
                          <NativeComboboxSelect
                            aria-label={`${tx("Статус", "Status")}: ${name}`}
                            className="h-7 w-auto min-w-[10rem] text-[12px]"
                            value={row.manual_status ?? ""}
                            disabled={statusBusy === key}
                            onChange={(event) => void changeStatus(row, event.target.value)}
                          >
                            <option value="">
                              {tx("По записям", "Aus den Einträgen")}: {vaccinationStatusLabel(row.computed_status, lang)}
                            </option>
                            {VACCINATION_STATUSES.map((status) => (
                              <option key={status.value} value={status.value}>{lang === "de" ? status.de : status.ru}</option>
                            ))}
                          </NativeComboboxSelect>
                        ) : null}
                      </div>
                    </td>
                    <td className="py-1.5 pr-3 tabular-nums" data-testid="vaccination-dose-progress">{vaccinationDoseProgress(row, lang)}</td>
                    <td className="py-1.5 pr-3 tabular-nums">{row.last_vaccinated_on ? formatAppDate(row.last_vaccinated_on) : "—"}</td>
                    <td className="py-1.5 tabular-nums">{row.next_booster_due ? formatAppDate(row.next_booster_due) : "—"}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>

        {items.length > 0 ? (
          <div className="overflow-x-auto">
            <table data-testid="vaccination-entries" className="w-full min-w-[860px] text-[13px]">
              <thead>
                <tr className="text-left text-[11px] uppercase tracking-wide text-muted-foreground">
                  <th className="py-1.5 pr-3 font-medium">{tx("Дата", "Datum")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Заболевание", "Erkrankung")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Препарат", "Impfstoff")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Доза", "Dosis")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Партия", "Charge")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Где", "Impfstelle")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Источник", "Quelle")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Ревакцинация", "Auffrischung")}</th>
                  <th className="py-1.5 pr-3 font-medium">{tx("Примечание", "Bemerkung")}</th>
                  {canManage ? <th className="py-1.5 font-medium"><span className="sr-only">{tx("Действия", "Aktionen")}</span></th> : null}
                </tr>
              </thead>
              <tbody>
                {items.map((item) => {
                  const place = [
                    item.administered_by,
                    item.administered_country ? countryLabel(item.administered_country, lang) : null,
                  ].filter(Boolean).join(", ");
                  return (
                    <tr key={item.id} data-testid="vaccination-entry" className="border-t border-border/50 align-top">
                      <td className="py-1.5 pr-3 tabular-nums">{formatAppDate(item.vaccinated_on)}</td>
                      <td className="py-1.5 pr-3 font-medium text-foreground">{vaccinationDiseaseLabel(item.disease, item.disease_other, lang)}</td>
                      <td className="py-1.5 pr-3">{item.vaccine_name ?? "—"}</td>
                      <td className="py-1.5 pr-3">{vaccinationDoseLabel(item.dose_type, lang)}</td>
                      <td className="py-1.5 pr-3 font-mono text-[12px]">{item.lot_number ?? "—"}</td>
                      <td className="py-1.5 pr-3">{place || "—"}</td>
                      <td className="py-1.5 pr-3">
                        <div className="flex flex-col gap-1">
                          <span>{vaccinationSourceLabel(item.source, lang) ?? "—"}</span>
                          {item.proof_document_id ? (
                            <button
                              type="button"
                              className="inline-flex max-w-[14rem] items-center gap-1 text-left text-[12px] text-primary hover:underline disabled:text-muted-foreground disabled:no-underline"
                              disabled={!onOpenDocument}
                              onClick={() => item.proof_document_id && onOpenDocument?.(item.proof_document_id)}
                            >
                              <FileText aria-hidden="true" className="size-3.5 shrink-0" />
                              <span className="truncate">{item.proof_document_name ?? tx("Документ", "Dokument")}</span>
                            </button>
                          ) : null}
                        </div>
                      </td>
                      <td className="py-1.5 pr-3 tabular-nums">{item.next_booster_due ? formatAppDate(item.next_booster_due) : "—"}</td>
                      <td className="max-w-[16rem] whitespace-pre-wrap break-words py-1.5 pr-3">{item.note ?? "—"}</td>
                      {canManage ? (
                        <td className="py-1 text-right">
                          <div className="flex justify-end gap-1">
                            <Button
                              type="button"
                              size="icon"
                              variant="ghost"
                              className="size-7"
                              aria-label={tx("Редактировать", "Bearbeiten")}
                              onClick={() => setEditor({
                                id: item.id,
                                initial: vaccinationInputOf(item),
                                draft: vaccinationInputOf(item),
                                proofName: item.proof_document_name,
                              })}
                            >
                              <Pencil aria-hidden="true" className="size-3.5" />
                            </Button>
                            <Button
                              type="button"
                              size="icon"
                              variant="ghost"
                              className="size-7 text-destructive"
                              aria-label={tx("Удалить", "Löschen")}
                              onClick={() => setDeleteTarget(item)}
                            >
                              <Trash2 aria-hidden="true" className="size-3.5" />
                            </Button>
                          </div>
                        </td>
                      ) : null}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        ) : loaded && !loadError ? (
          <p className="text-[13px] text-muted-foreground">{tx("Прививок нет", "Keine Impfungen")}</p>
        ) : null}
      </div>

      <VaccinationDialog
        patientId={patientId}
        editor={editor}
        saving={saving}
        lang={lang}
        tx={tx}
        onChange={(patch, proofName) => setEditor((current) => current ? {
          ...current,
          draft: { ...current.draft, ...patch },
          proofName: proofName === undefined ? current.proofName : proofName,
        } : current)}
        onRequestClose={requestClose}
        onSubmit={() => void save()}
      />

      <DirtyDismissConfirmDialog
        open={discardOpen}
        title={tx("Отменить изменения?", "Änderungen verwerfen?")}
        message={tx("Введённые данные прививки не будут сохранены.", "Die eingegebenen Impfdaten werden nicht gespeichert.")}
        cancelLabel={tx("Продолжить редактирование", "Weiter bearbeiten")}
        confirmLabel={tx("Отменить изменения", "Verwerfen")}
        destructive
        onCancel={() => setDiscardOpen(false)}
        onConfirm={() => {
          setDiscardOpen(false);
          setEditor(null);
        }}
      />

      <DirtyDismissConfirmDialog
        open={Boolean(deleteTarget)}
        title={tx("Удалить прививку?", "Impfung löschen?")}
        message={deleteTarget ? `${vaccinationDiseaseLabel(deleteTarget.disease, deleteTarget.disease_other, lang)} · ${formatAppDate(deleteTarget.vaccinated_on)}` : ""}
        cancelLabel={tx("Отмена", "Abbrechen")}
        confirmLabel={deleting ? tx("Удаление…", "Löschen…") : tx("Удалить", "Löschen")}
        confirmDisabled={deleting}
        destructive
        onCancel={() => {
          if (!deleting) setDeleteTarget(null);
        }}
        onConfirm={() => void confirmDelete()}
      />
    </section>
  );
}

function VaccinationDialog({
  patientId,
  editor,
  saving,
  lang,
  tx,
  onChange,
  onRequestClose,
  onSubmit,
}: {
  patientId: string;
  editor: Editor | null;
  saving: boolean;
  lang: string;
  tx: Tx;
  onChange: (patch: Partial<VaccinationInput>, proofName?: string | null) => void;
  onRequestClose: () => void;
  onSubmit: () => void;
}) {
  const fileInputId = useId();
  const vaccineListId = useId();
  const [uploading, setUploading] = useState(false);
  const [uploadError, setUploadError] = useState("");
  const [touched, setTouched] = useState(false);
  const draft = editor?.draft ?? null;
  const today = appDateKey();
  const problems = useMemo(() => (draft ? vaccinationInputProblems(draft, today) : []), [draft, today]);
  const suggestions = draft ? vaccineSuggestions(draft.disease) : [];

  useEffect(() => {
    // A new dialog starts without the previous one's messages.
    setTouched(false);
    setUploadError("");
  }, [editor?.id, editor === null]);

  async function upload(file: File | undefined) {
    if (!file) return;
    setUploadError("");
    if (file.size > MAX_PROOF_SIZE) {
      setUploadError(tx("Размер файла не должен превышать 25 МБ", "Die Datei darf höchstens 25 MB groß sein"));
      return;
    }
    setUploading(true);
    try {
      const uploaded = await uploadVaccinationProof(patientId, file);
      onChange({ proof_document_id: uploaded.id }, file.name);
    } catch (cause: unknown) {
      setUploadError(cause instanceof Error && cause.message ? cause.message : tx("Не удалось загрузить файл", "Datei konnte nicht hochgeladen werden"));
    } finally {
      setUploading(false);
    }
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setTouched(true);
    if (problems.length === 0 && !uploading) onSubmit();
  }

  return (
    <Dialog
      allowImplicitDismissal
      open={Boolean(editor)}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onRequestClose();
      }}
    >
      <DialogContent className="sm:max-w-2xl">
        <form onSubmit={handleSubmit} className="space-y-4" noValidate>
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={Syringe}>
                {editor?.id ? tx("Прививка", "Impfung") : tx("Новая прививка", "Neue Impfung")}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>
          {draft ? (
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label={tx("Прививка против", "Impfung gegen")}>
                <NativeComboboxSelect
                  aria-label={tx("Прививка против", "Impfung gegen")}
                  className={inputClass}
                  value={draft.disease}
                  onChange={(event) => onChange({ disease: event.target.value })}
                >
                  <option value="">—</option>
                  {VACCINATION_DISEASES.map((disease) => (
                    <option key={disease.value} value={disease.value}>{lang === "de" ? disease.de : disease.ru}</option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              {draft.disease === "other" ? (
                <Field label={tx("Заболевание", "Erkrankung")}>
                  <Input
                    className={inputClass}
                    maxLength={120}
                    value={draft.disease_other ?? ""}
                    onChange={(event) => onChange({ disease_other: event.target.value })}
                  />
                </Field>
              ) : <div className="hidden sm:block" />}
              <Field label={tx("Вакцина / торговое название", "Impfstoff / Handelsname")}>
                <Input
                  className={inputClass}
                  list={vaccineListId}
                  maxLength={200}
                  value={draft.vaccine_name ?? ""}
                  onChange={(event) => onChange({ vaccine_name: event.target.value })}
                />
                <datalist id={vaccineListId}>
                  {suggestions.map((name) => <option key={name} value={name} />)}
                </datalist>
              </Field>
              <Field label={tx("Дата прививки", "Impfdatum")}>
                <Input
                  type="date"
                  className={inputClass}
                  max={today}
                  value={draft.vaccinated_on}
                  onChange={(event) => onChange({ vaccinated_on: event.target.value })}
                />
              </Field>
              <Field label={tx("Доза / тип", "Dosis / Typ")}>
                <NativeComboboxSelect
                  aria-label={tx("Доза / тип", "Dosis / Typ")}
                  className={inputClass}
                  value={draft.dose_type}
                  onChange={(event) => onChange({ dose_type: event.target.value as VaccinationDoseType | "" })}
                >
                  <option value="">—</option>
                  {VACCINATION_DOSE_TYPES.map((dose) => (
                    <option key={dose.value} value={dose.value}>{lang === "de" ? dose.de : dose.ru}</option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={tx("Номер партии", "Chargennummer")}>
                <Input
                  className={cn(inputClass, "font-mono")}
                  maxLength={60}
                  value={draft.lot_number ?? ""}
                  onChange={(event) => onChange({ lot_number: event.target.value })}
                />
              </Field>
              <Field label={tx("Место вакцинации (практика или клиника)", "Impfende Stelle (Praxis oder Klinik)")}>
                <Input
                  className={inputClass}
                  maxLength={200}
                  value={draft.administered_by ?? ""}
                  onChange={(event) => onChange({ administered_by: event.target.value })}
                />
              </Field>
              <Field label={tx("Страна", "Land")}>
                <CountrySelect
                  aria-label={tx("Страна", "Land")}
                  className={inputClass}
                  lang={lang}
                  value={draft.administered_country}
                  onChange={(code) => onChange({ administered_country: code })}
                />
              </Field>
              <Field label={tx("Источник", "Quelle")}>
                <NativeComboboxSelect
                  aria-label={tx("Источник", "Quelle")}
                  className={inputClass}
                  value={draft.source ?? ""}
                  onChange={(event) => onChange({ source: (event.target.value || null) as VaccinationSource | null })}
                >
                  <option value="">—</option>
                  {VACCINATION_SOURCES.map((source) => (
                    <option key={source.value} value={source.value}>{lang === "de" ? source.de : source.ru}</option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={tx("Следующая ревакцинация до", "Nächste Auffrischung fällig am")}>
                <Input
                  type="date"
                  className={inputClass}
                  min={draft.vaccinated_on || undefined}
                  value={draft.next_booster_due ?? ""}
                  onChange={(event) => onChange({ next_booster_due: event.target.value || null })}
                />
              </Field>
              <div className="sm:col-span-2">
                <span className="mb-1 block text-[12px] font-medium text-muted-foreground">
                  {tx("Подтверждающий документ", "Nachweis-Dokument")}
                </span>
                <div className="flex flex-wrap items-center gap-2">
                  {draft.proof_document_id ? (
                    <span data-testid="vaccination-proof" className="inline-flex max-w-full items-center gap-1.5 rounded-lg border border-border/60 bg-muted/25 px-2 py-1 text-[12px]">
                      <FileText aria-hidden="true" className="size-3.5 shrink-0" />
                      <span className="truncate">{editor?.proofName ?? tx("Документ", "Dokument")}</span>
                      <button
                        type="button"
                        className="rounded p-0.5 text-muted-foreground hover:text-foreground"
                        aria-label={tx("Убрать документ", "Dokument entfernen")}
                        onClick={() => onChange({ proof_document_id: null }, null)}
                      >
                        <X aria-hidden="true" className="size-3.5" />
                      </button>
                    </span>
                  ) : null}
                  <span className="inline-flex">
                    <input
                      id={fileInputId}
                      type="file"
                      className="peer sr-only"
                      accept=".pdf,.jpg,.jpeg,.png"
                      disabled={uploading || saving}
                      onChange={(event) => {
                        const file = event.currentTarget.files?.[0];
                        event.currentTarget.value = "";
                        void upload(file);
                      }}
                    />
                    <label
                      htmlFor={fileInputId}
                      className={cn(
                        buttonVariants({ variant: "outline", size: "sm" }),
                        "h-8 cursor-pointer rounded-lg peer-focus-visible:ring-2 peer-focus-visible:ring-ring",
                        (uploading || saving) && "pointer-events-none opacity-50",
                      )}
                    >
                      {uploading
                        ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                        : <Upload aria-hidden="true" className="size-3.5" />}
                      {uploading
                        ? tx("Загрузка…", "Wird hochgeladen…")
                        : draft.proof_document_id
                          ? tx("Заменить файл", "Datei ersetzen")
                          : tx("Загрузить файл", "Datei hochladen")}
                    </label>
                  </span>
                </div>
                {uploadError ? <p role="alert" className="mt-1 text-xs text-destructive">{uploadError}</p> : null}
              </div>
              <Field label={tx("Примечание", "Bemerkung")} className="sm:col-span-2">
                <textarea
                  className={cn(inputClass, "h-20 resize-y py-2")}
                  maxLength={2000}
                  value={draft.note ?? ""}
                  onChange={(event) => onChange({ note: event.target.value })}
                />
              </Field>
              {touched && problems.length > 0 ? (
                <div role="alert" className="space-y-0.5 text-xs text-destructive sm:col-span-2">
                  {problems.map((problem) => <p key={problem}>{problemText(problem, tx)}</p>)}
                </div>
              ) : null}
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={saving} onClick={onRequestClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button type="submit" size="sm" className="h-8 rounded-lg" disabled={saving || uploading || !draft}>
              {saving ? tx("Сохранение…", "Speichern…") : tx("Сохранить", "Speichern")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
