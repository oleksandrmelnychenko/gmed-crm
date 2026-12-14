import { useCallback, useEffect, useId, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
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
import type { AllDoctorOption } from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";
import {
  createPatientVaccination,
  deletePatientVaccination,
  fetchPatientVaccinations,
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
  cleanVaccinationInput,
  emptyVaccinationInput,
  sameVaccinationInput,
  vaccinationDiseaseLabel,
  vaccinationDoseLabel,
  vaccinationInputOf,
  vaccinationInputProblems,
  vaccinationSiteLabel,
  vaccinationSourceLabel,
  vaccinationStatusLabel,
  vaccinationDoseProgress,
  vaccineSuggestions,
  type VaccinationInputProblem,
} from "@/pages/patients/model/vaccinations";
import { runWithFinally } from "../../model/async-task";
import { ProviderDoctorFields } from "./provider-doctor-fields";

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

const EMPTY_PROVIDERS: ProviderSummary[] = [];
const EMPTY_DOCTORS: AllDoctorOption[] = [];

export function PatientVaccinationsSection(props: {
  patientId: string;
  canManage: boolean;
  providers?: ProviderSummary[];
  allDoctors?: AllDoctorOption[];
  lang: string;
  reloadKey?: number;
  onOpenDocument?: (documentId: string) => void;
}) {
  const { patientId, canManage, lang, onOpenDocument } = props;
  const reloadKey = props.reloadKey ?? 0;
  const providers = props.providers ?? EMPTY_PROVIDERS;
  const allDoctors = props.allDoctors ?? EMPTY_DOCTORS;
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
  const langRef = useRef(lang);
  useEffect(() => {
    langRef.current = lang;
  }, [lang]);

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
        const loadFailedLabel = langRef.current === "de" ? "Laden fehlgeschlagen" : "Не удалось загрузить";
        setLoadError(cause instanceof Error && cause.message ? cause.message : loadFailedLabel);
      })
      .finally(() => {
        if (active) setLoaded(true);
      });
    return () => {
      active = false;
    };
  }, [localVersion, patientId, reloadKey]);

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
    await runWithFinally(
      async () => {
        try {
          if (editor.id) await updatePatientVaccination(patientId, editor.id, payload);
          else await createPatientVaccination(patientId, payload);
          setEditor(null);
          reload();
        } catch (cause: unknown) {
          toast.error(cause instanceof Error && cause.message ? cause.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
        }
      },
      () => {
        setSaving(false);
      },
    );
  }

  async function confirmDelete() {
    if (!deleteTarget) return;
    setDeleting(true);
    await runWithFinally(
      async () => {
        try {
          await deletePatientVaccination(patientId, deleteTarget.id);
          setDeleteTarget(null);
          reload();
        } catch (cause: unknown) {
          toast.error(cause instanceof Error && cause.message ? cause.message : tx("Не удалось удалить", "Löschen fehlgeschlagen"));
        }
      },
      () => {
        setDeleting(false);
      },
    );
  }

  const items = data.items;
  const entriesByDiseaseKey = useMemo(() => {
    const grouped = new Map<string, PatientVaccination[]>();
    for (const item of items) {
      const key = `${item.disease}:${(item.disease_other ?? "").trim().toLowerCase()}`;
      const list = grouped.get(key);
      if (list) list.push(item);
      else grouped.set(key, [item]);
    }
    return grouped;
  }, [items]);
  const entriesOf = (row: VaccinationOverviewRow) =>
    entriesByDiseaseKey.get(
      `${row.disease}:${(row.disease_other ?? "").trim().toLowerCase()}`,
    ) ?? [];

  return (
    <section data-testid="patient-vaccinations" className="overflow-hidden rounded-xl border border-border/70 bg-card">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h3 className="min-w-0 break-words text-sm font-semibold tracking-tight text-foreground">
            <SectionHeading icon={Syringe}>{tx("Прививки", "Impfungen")}</SectionHeading>
          </h3>
          <Badge variant="outline" className="rounded-full bg-background text-[11px] tabular-nums">{items.length}</Badge>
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
            {tx("Добавить", "Hinzufügen")}
          </Button>
        ) : null}
      </header>

      <div className="space-y-2 p-3">
        {loadError ? <p role="alert" className="text-xs text-destructive">{loadError}</p> : null}
        {items.length === 0 ? (
          loaded && !loadError ? (
            <p className="px-1 py-4 text-center text-xs text-muted-foreground">{tx("Пока нет записей", "Noch keine Einträge")}</p>
          ) : null
        ) : (
          <div data-testid="vaccination-overview" className="space-y-2">
            {data.overview.map((row) => {
              const key = `${row.disease}:${row.disease_other ?? ""}`;
              const name = vaccinationDiseaseLabel(row.disease, row.disease_other, lang);
              return (
                <div
                  key={key}
                  data-testid="vaccination-disease"
                  data-disease={row.disease}
                  className="min-w-0 space-y-1.5 rounded-lg border border-border/60 bg-background px-3 py-2"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                    <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">{name}</span>
                    <StatusChip tone={STATUS_TONES[row.status] ?? "neutral"} data-testid="vaccination-status">
                      {vaccinationStatusLabel(row.status, lang)}
                    </StatusChip>
                    <span className="rounded-full bg-muted px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground tabular-nums">
                      {tx("Дозы", "Dosen")} <span data-testid="vaccination-dose-progress">{vaccinationDoseProgress(row, lang)}</span>
                    </span>
                    {row.next_booster_due ? (
                      <span className="text-[11px] text-muted-foreground tabular-nums">
                        {tx("Следующая прививка", "Nächste Impfung")} {formatAppDate(row.next_booster_due)}
                      </span>
                    ) : null}
                  </div>
                  <ul className="space-y-1">
                    {entriesOf(row).map((item) => {
                      const place = [
                        vaccinationSiteLabel(item),
                        item.administered_country ? countryLabel(item.administered_country, lang) : null,
                      ].filter(Boolean).join(", ");
                      const facts = [
                        vaccinationDoseLabel(item.dose_type, lang),
                        item.vaccine_name,
                        item.lot_number ? `${tx("Партия", "Charge")} ${item.lot_number}` : null,
                        place || null,
                        vaccinationSourceLabel(item.source, lang),
                      ].filter(Boolean);
                      return (
                        <li
                          key={item.id}
                          data-testid="vaccination-entry"
                          className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2 border-t border-border/40 pt-1.5"
                        >
                          <div className="min-w-0 space-y-0.5 text-xs">
                            <p className="min-w-0 break-words text-foreground/90">
                              <span className="font-medium tabular-nums text-foreground">{formatAppDate(item.vaccinated_on)}</span>
                              {facts.length > 0 ? ` · ${facts.join(" · ")}` : null}
                            </p>
                            {item.proof_document_id ? (
                              <button
                                type="button"
                                className="inline-flex max-w-full items-center gap-1 text-left text-[11px] text-primary hover:underline disabled:text-muted-foreground disabled:no-underline"
                                disabled={!onOpenDocument}
                                onClick={() => item.proof_document_id && onOpenDocument?.(item.proof_document_id)}
                              >
                                <FileText aria-hidden="true" className="size-3.5 shrink-0" />
                                <span className="truncate">{item.proof_document_name ?? tx("Документ", "Dokument")}</span>
                              </button>
                            ) : null}
                            {item.note ? (
                              <p className="min-w-0 whitespace-pre-wrap break-words text-[11px] text-muted-foreground">{item.note}</p>
                            ) : null}
                          </div>
                          {canManage ? (
                            <div className="flex shrink-0 gap-1">
                              <Button
                                type="button"
                                size="icon-sm"
                                variant="ghost"
                                className="size-7 rounded-md p-0"
                                aria-label={tx("Редактировать", "Bearbeiten")}
                                title={tx("Редактировать", "Bearbeiten")}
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
                                size="icon-sm"
                                variant="ghost"
                                className="size-7 rounded-md p-0 text-destructive"
                                aria-label={tx("Удалить", "Löschen")}
                                title={tx("Удалить", "Löschen")}
                                onClick={() => setDeleteTarget(item)}
                              >
                                <Trash2 aria-hidden="true" className="size-3.5" />
                              </Button>
                            </div>
                          ) : null}
                        </li>
                      );
                    })}
                  </ul>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {editor ? (
        <VaccinationDialog
          key={editor.id ?? "new"}
          patientId={patientId}
          providers={providers}
          allDoctors={allDoctors}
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
      ) : null}

      {discardOpen ? (
        <DirtyDismissConfirmDialog
          open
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
      ) : null}

      {deleteTarget ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Удалить прививку?", "Impfung löschen?")}
          message={`${vaccinationDiseaseLabel(deleteTarget.disease, deleteTarget.disease_other, lang)} · ${formatAppDate(deleteTarget.vaccinated_on)}`}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={deleting ? tx("Удаление…", "Löschen…") : tx("Удалить", "Löschen")}
          confirmDisabled={deleting}
          destructive
          onCancel={() => {
            if (!deleting) setDeleteTarget(null);
          }}
          onConfirm={() => void confirmDelete()}
        />
      ) : null}
    </section>
  );
}

function VaccinationDialog({
  patientId,
  providers,
  allDoctors,
  editor,
  saving,
  lang,
  tx,
  onChange,
  onRequestClose,
  onSubmit,
}: {
  patientId: string;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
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

  async function upload(file: File | undefined) {
    if (!file) return;
    setUploadError("");
    if (file.size > MAX_PROOF_SIZE) {
      setUploadError(tx("Размер файла не должен превышать 25 МБ", "Die Datei darf höchstens 25 MB groß sein"));
      return;
    }
    setUploading(true);
    await runWithFinally(
      async () => {
        try {
          const uploaded = await uploadVaccinationProof(patientId, file);
          onChange({ proof_document_id: uploaded.id }, file.name);
        } catch (cause: unknown) {
          setUploadError(cause instanceof Error && cause.message ? cause.message : tx("Не удалось загрузить файл", "Datei konnte nicht hochgeladen werden"));
        }
      },
      () => {
        setUploading(false);
      },
    );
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
              <div data-testid="vaccination-site" className="space-y-2 rounded-xl border border-border/50 p-3 sm:col-span-2">
                <span className="block text-[12px] font-medium text-muted-foreground">{tx("Кто провёл прививку", "Impfende Stelle")}</span>
                <label className="flex cursor-pointer items-center gap-2 text-[13px] text-foreground">
                  <input
                    type="checkbox"
                    className="size-3.5 rounded border-border accent-[var(--brand)]"
                    checked={draft.from_directory}
                    onChange={(event) => onChange(event.target.checked
                      ? { from_directory: true, administered_by: null, administered_doctor: null }
                      : {
                          from_directory: false,
                          provider_id: null,
                          provider_name: null,
                          doctor_id: null,
                          doctor_name: null,
                          doctor_title: null,
                          doctor_fachbereich: null,
                        })}
                  />
                  {tx("Из нашей базы", "Aus unserer Basis")}
                </label>
                {draft.from_directory ? (
                  <ProviderDoctorFields
                    value={draft}
                    providers={providers}
                    allDoctors={allDoctors}
                    tx={tx}
                    onChange={(attribution) => onChange(attribution)}
                  />
                ) : (
                  <div className="grid gap-2 md:grid-cols-2">
                    <Field label={tx("Клиника", "Klinik")}>
                      <Input
                        className={inputClass}
                        maxLength={200}
                        value={draft.administered_by ?? ""}
                        onChange={(event) => onChange({ administered_by: event.target.value })}
                      />
                    </Field>
                    <Field label={tx("Врач", "Arzt")}>
                      <Input
                        className={inputClass}
                        maxLength={200}
                        value={draft.administered_doctor ?? ""}
                        onChange={(event) => onChange({ administered_doctor: event.target.value })}
                      />
                    </Field>
                  </div>
                )}
              </div>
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
