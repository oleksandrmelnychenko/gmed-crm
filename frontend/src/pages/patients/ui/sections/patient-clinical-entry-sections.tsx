import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { CircleSlash, ClipboardList, FileCheck, Flower2, LoaderCircle, PauseCircle, Pencil, Pill, PlayCircle, Plus, ShieldAlert, Trash2, TriangleAlert, Upload, X, type LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { DataTable } from "@/components/data-table/data-table";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { appDateKey, appDateKeyOf, formatAppDate } from "@/lib/app-time-zone";
import { downloadDocumentFile } from "@/pages/documents/data/document-api";
import { uploadPatientDocument } from "@/pages/patients/data/patient-detail-mutations";
import { blankDocumentUploadForm, buildPatientDocumentUploadFormData } from "@/pages/patients/model/sheet-forms";
import { cn } from "@/lib/utils";
import {
  darreichungsformLabel,
} from "@/pages/patients/data/medication-options";
import {
  ALLERGY_CATEGORY_META,
  CRITICAL_ALLERGY_CATEGORIES,
  allergyCategoryLabel,
  buildAllergyWarningsFromChecklist,
  createEmptyAllergyChecklistDraft,
  defaultAllergyLabelForCategory,
  isAllergyChecklistDraftValid,
  isCriticalAllergyCategory,
  isNoKnownAllergies,
  NO_KNOWN_ALLERGIES,
  NO_KNOWN_ALLERGIES_TEXT,
  normalizeAllergyCategory,
  sortAllergiesCriticalFirst,
  withoutNoKnownAllergies,
  splitAllergiesByPriority,
  type AllergyCategory,
  type AllergyChecklistDraft,
  type AllergyChecklistEntry,
  type AllergyLang,
} from "@/pages/patients/model/allergy-categories";
import { allergySeverityLabel } from "@/pages/patients/model/allergy-severity";
import { AllergySeveritySelect } from "./allergy-severity-select";
import {
  updateClinicalMedicationLifecycle,
  type AllDoctorOption,
  type ClinicalAttribution,
  type ClinicalMedication,
  type ClinicalWarning,
  type ClinicalWarningKind,
} from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";

import { MedicationEditorFields, MEDICATION_EDITOR_CLASS_NAME } from "./medication-editor-fields";
import { doctorsForProviderBranch } from "./provider-doctor-selection";

type Bilingual = (ru: string, de: string) => string;
type SectionTone = "neutral" | "danger" | "warning";
type IndexedItem<T> = { item: T; index: number };
type SectionGroup = { key: string; label: string };
type HoldDraft = Pick<
  ClinicalMedication,
  "on_hold" | "hold_from" | "hold_until" | "hold_note"
>;
type HoldEditor = {
  index: number;
  medication: ClinicalMedication;
  medications: ClinicalMedication[];
  draft: HoldDraft;
};

const inputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-[13px] text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";

function blankToNull(value: string): string | null {
  return value === "" ? null : value;
}

function medicationHasEnded(item: ClinicalMedication): boolean {
  const endDate = item.einnahme_bis?.slice(0, 10);
  return Boolean(endDate && /^\d{4}-\d{2}-\d{2}$/.test(endDate) && endDate < appDateKey());
}

function medicationDateRangeValid(item: ClinicalMedication): boolean {
  const intakeStart = item.einnahme_von?.slice(0, 10);
  const intakeEnd = item.einnahme_bis?.slice(0, 10);
  const holdStart = item.hold_from?.slice(0, 10);
  const holdEnd = item.hold_until?.slice(0, 10);
  return !(
    (intakeStart && intakeEnd && intakeEnd < intakeStart)
    || (holdStart && holdEnd && holdEnd < holdStart)
  );
}

function trimDraftStrings<T>(draft: T): T {
  if (!draft || typeof draft !== "object") return draft;
  const out = { ...(draft as Record<string, unknown>) };
  Object.keys(out).forEach((key) => {
    const value = out[key];
    if (typeof value !== "string") return;
    const trimmed = value.trim();
    out[key] = trimmed === "" ? null : trimmed;
  });
  return out as T;
}

function blankAttribution(): ClinicalAttribution {
  return {
    provider_id: null,
    provider_name: null,
    doctor_id: null,
    doctor_name: null,
    doctor_title: null,
    doctor_fachbereich: null,
  };
}

function blankMedication(): ClinicalMedication {
  return {
    ...blankAttribution(),
    category: "dauer",
    wirkstoff: null,
    handelsname: "",
    staerke: null,
    form: null,
    einnahmeform: null,
    dose_morgens: null,
    dose_mittags: null,
    dose_abends: null,
    dose_nachts: null,
    einheit: null,
    hinweis: null,
    grund: null,
    verordnet_am: null,
    einnahme_von: null,
    einnahme_bis: null,
    status: "aktiv",
    apothekenpflichtig: false,
    rezeptpflichtig: false,
    btm: false,
    aut_idem_sperre: false,
    abgabebeschraenkung: false,
    sonstige_vermerke: null,
    on_hold: false,
    hold_from: null,
    hold_until: null,
    hold_note: null,
  };
}

function blankWarning(kind: ClinicalWarningKind): ClinicalWarning {
  return {
    kind,
    allergy_category: null,
    label: "",
    reaction: null,
    severity: null,
    note: null,
  };
}

function fieldToneClasses(tone: SectionTone) {
  if (tone === "danger") {
    return {
      section: "border-border/70 bg-card",
      header: "border-border/60",
      row: "border-rose-300 bg-rose-50/40",
    };
  }
  if (tone === "warning") {
    return {
      section: "border-border/70 bg-card",
      header: "border-border/60",
      row: "border-orange-300 bg-orange-50/40",
    };
  }
  return {
    section: "border-border/70 bg-card",
    header: "border-border/60 bg-muted/20",
    row: "border-border/50 bg-background",
  };
}

function Field({
  label,
  children,
  required = false,
}: {
  label: ReactNode;
  children: ReactNode;
  required?: boolean;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-[11.5px] font-medium leading-tight text-muted-foreground">
        {label}
        {required ? <span aria-hidden="true" className="ml-0.5 text-destructive">*</span> : null}
      </span>
      {children}
    </label>
  );
}

function CheckboxField({
  label,
  checked,
  onChange,
}: {
  label: ReactNode;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-sm text-foreground">
      <input
        type="checkbox"
        className="size-4 rounded border-border"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      {label}
    </label>
  );
}

function ProviderDoctorFields({
  value,
  providers,
  allDoctors,
  onChange,
  tx,
}: {
  value: ClinicalAttribution;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  onChange: (next: ClinicalAttribution) => void;
  tx: Bilingual;
}) {
  const doctors = doctorsForProviderBranch(providers, allDoctors, value.provider_id);
  return (
    <div className="grid gap-2 md:grid-cols-2">
      <Field label={tx("Провайдер", "Anbieter")}>
        <NativeComboboxSelect
          value={value.provider_id ?? ""}
          aria-label={tx("Провайдер", "Anbieter")}
          className={inputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            onChange({
              ...value,
              provider_id: id,
              provider_name: providers.find((provider) => provider.id === id)?.name ?? null,
              doctor_id: null,
              doctor_name: null,
              doctor_title: null,
              doctor_fachbereich: null,
            });
          }}
        >
          <option value="">{tx("Провайдер", "Anbieter")}</option>
          {providers.map((provider) => (
            <option key={provider.id} value={provider.id}>
              {provider.name}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
      <Field label={tx("Врач", "Arzt")}>
        <NativeComboboxSelect
          value={value.doctor_id ?? ""}
          disabled={!value.provider_id}
          aria-label={tx("Врач", "Arzt")}
          className={inputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            const doctor = doctors.find((item) => item.id === id);
            // The chosen provider stays as chosen; the list is only filtered to its branch.
            onChange({
              ...value,
              doctor_id: id,
              doctor_name: doctor?.name ?? null,
              doctor_title: doctor?.title ?? null,
              doctor_fachbereich: doctor?.fachbereich ?? null,
            });
          }}
        >
          <option value="">{tx("Врач", "Arzt")}</option>
          {doctors.map((doctor) => (
            <option key={doctor.id} value={doctor.id}>
              {[
                doctorNameWithTitle(doctor.title, doctor.name),
                doctor.selected_provider_name,
              ].filter(Boolean).join(" · ")}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
    </div>
  );
}

type ListViewArgs<T extends { id?: string | null }> = {
  indexed: IndexedItem<T>[];
  groups?: SectionGroup[];
  groupOf?: (item: T) => string;
  renderActions: (item: T, index: number) => ReactNode;
};

function ClinicalListSection<T extends { id?: string | null }>({
  icon,
  title,
  items,
  blank,
  isValid,
  rowView,
  listView,
  form,
  onSave,
  canManage,
  tx,
  groups,
  groupOf,
  tone = "neutral",
  headerAction,
  editorClassName,
}: {
  icon?: LucideIcon;
  title: string;
  items: T[];
  blank: () => T;
  isValid: (draft: T) => boolean;
  rowView?: (item: T) => ReactNode;
  listView?: (args: ListViewArgs<T>) => ReactNode;
  form: (draft: T, set: (patch: Partial<T>) => void) => ReactNode;
  onSave: (next: T[]) => Promise<unknown>;
  canManage: boolean;
  tx: Bilingual;
  groups?: SectionGroup[];
  groupOf?: (item: T) => string;
  tone?: SectionTone;
  headerAction?: ReactNode;
  editorClassName?: string;
}) {
  const [list, setList] = useState(items);
  const [editing, setEditing] = useState<{ index: number | null; draft: T } | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!editing) setList(items);
  }, [items, editing]);

  const set = (patch: Partial<T>) =>
    setEditing((current) =>
      current ? { ...current, draft: { ...current.draft, ...patch } } : current,
    );

  async function persist(next: T[]) {
    setBusy(true);
    try {
      const saved = await onSave(next);
      setList(Array.isArray(saved) ? (saved as T[]) : next);
      setEditing(null);
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"),
      );
    } finally {
      setBusy(false);
    }
  }

  function submitDraft() {
    if (!editing || !isValid(editing.draft)) return;
    const next = [...list];
    const cleaned = trimDraftStrings(editing.draft);
    if (editing.index === null) next.push(cleaned);
    else next[editing.index] = cleaned;
    void persist(next);
  }

  const renderActions = (item: T, index: number) =>
    canManage ? (
      <div className="flex shrink-0 gap-1">
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0"
          aria-label={tx("Редактировать", "Bearbeiten")}
          title={tx("Редактировать", "Bearbeiten")}
          onClick={() => setEditing({ index, draft: { ...item } })}
        >
          <Pencil className="size-3.5" />
        </Button>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0 text-destructive"
          aria-label={tx("Удалить", "Löschen")}
          title={tx("Удалить", "Löschen")}
          disabled={busy}
          onClick={() => void persist(list.filter((_, itemIndex) => itemIndex !== index))}
        >
          <Trash2 className="size-3.5" />
        </Button>
      </div>
    ) : null;

  const toneClasses = fieldToneClasses(tone);
  const indexed = list.map((item, index) => ({ item, index }));
  return (
    <section className={cn("overflow-hidden rounded-lg border", toneClasses.section)}>
      <header className={cn("flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2", toneClasses.header)}>
        <div className="flex min-w-0 items-center gap-2">
          <h3 className="min-w-0 break-words text-[13px] font-semibold tracking-tight text-foreground"><SectionHeading icon={icon}>{title}</SectionHeading></h3>
          <Badge variant="outline" className="h-5 rounded-full bg-background px-2 text-[10px] font-medium tabular-nums">
            {list.length}
          </Badge>
        </div>
        <div className={cn("flex flex-wrap items-center justify-end gap-2", headerAction && "w-full sm:w-auto")}>
          {headerAction}
          {canManage ? (
            <Button
              type="button"
              size="sm"
              variant="default"
              className="rounded-lg px-3"
              onClick={() => setEditing({ index: null, draft: blank() })}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          ) : null}
        </div>
      </header>

      <div className={cn(listView && list.length > 0 ? "min-w-0" : "space-y-1.5 p-3")}>
        {list.length === 0 ? (
          <p className="px-1 py-2 text-center text-xs text-muted-foreground">
            {tx("Пока нет записей", "Noch keine Einträge")}
          </p>
        ) : listView ? (
          listView({ indexed, groups, groupOf, renderActions })
        ) : (
          indexed.map(({ item, index }) => (
            <div
              key={item.id ?? index}
              className={cn(
                "grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border px-3 py-2",
                toneClasses.row,
              )}
            >
              <div className="min-w-0">{rowView?.(item)}</div>
              {renderActions(item, index)}
            </div>
          ))
        )}

        <Dialog
          open={Boolean(editing)}
          onOpenChange={(nextOpen) => {
            if (!nextOpen) setEditing(null);
          }}
        >
          <DialogContent overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]" className={cn("flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0", editorClassName)} data-testid="clinical-entry-editor-dialog">
            <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
              <DialogTitle className="text-[15px] font-semibold">
                <SectionHeading icon={icon}>{editing?.index === null
                  ? `${tx("Добавить", "Hinzufügen")}: ${title}`
                  : `${tx("Редактировать", "Bearbeiten")}: ${title}`}</SectionHeading>
              </DialogTitle>
            </DialogHeader>
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
              {editing ? form(editing.draft, set) : null}
            </div>
            <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-9 rounded-lg text-xs"
                onClick={() => setEditing(null)}
              >
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button
                type="button"
                size="sm"
                className="h-9 rounded-lg text-xs"
                disabled={busy || !editing || !isValid(editing.draft)}
                onClick={submitDraft}
              >
                {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
                {busy ? tx("Сохранение…", "Wird gespeichert…") : tx("Сохранить", "Speichern")}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </div>
    </section>
  );
}

function AllergyCategoryChecklistRow({
  category,
  entry,
  lang,
  tx,
  onChange,
}: {
  category: AllergyCategory;
  entry: AllergyChecklistEntry;
  lang: AllergyLang;
  tx: Bilingual;
  onChange: (patch: Partial<AllergyChecklistEntry>) => void;
}) {
  const meta = ALLERGY_CATEGORY_META[category];

  return (
    <div
      data-testid={`allergy-checklist-item-${category}`}
      className={cn(
        "rounded-lg border px-3 py-2 transition-colors",
        entry.checked
          ? meta.critical
            ? "border-destructive/45 bg-background shadow-xs"
            : "border-primary/40 bg-background shadow-xs"
          : meta.critical
            ? "border-destructive/20 bg-background/70"
            : "border-border/60 bg-background/70",
      )}
    >
      <label className="flex cursor-pointer items-center gap-2.5 text-sm font-medium text-foreground">
        <input
          type="checkbox"
          data-testid={`allergy-checklist-checkbox-${category}`}
          className={cn(
            "size-4 rounded border-border",
            meta.critical ? "accent-destructive" : "accent-primary",
          )}
          checked={entry.checked}
          onChange={(event) => onChange({ checked: event.target.checked })}
        />
        <span className={cn(meta.critical && entry.checked && "text-destructive")}>
          {meta.label[lang]}
        </span>
      </label>

      {entry.checked ? (
        <div className="mt-2.5 space-y-2 border-t border-border/50 pt-2.5">
          <Field label={meta.detailLabel[lang]} required={meta.detailRequired}>
            <Input
              data-testid={`allergy-checklist-detail-${category}`}
              required={meta.detailRequired}
              value={entry.detail}
              onChange={(event) => onChange({ detail: event.target.value })}
              className={inputClass}
              placeholder={meta.placeholder[lang]}
            />
          </Field>
          <div className="grid gap-2 sm:grid-cols-2">
            <Field label={tx("Реакция", "Reaktion")}>
              <Input
                value={entry.reaction}
                onChange={(event) => onChange({ reaction: event.target.value })}
                className={inputClass}
                placeholder={tx("Сыпь, отёк", "Hautausschlag, Schwellung")}
              />
            </Field>
            <Field label={tx("Тяжесть", "Schweregrad")}>
              <AllergySeveritySelect
                value={entry.severity}
                lang={lang}
                className={inputClass}
                onChange={(severity) => onChange({ severity })}
              />
            </Field>
          </div>
          <Field label={tx("Примечание", "Notiz")}>
            <Input
              value={entry.note}
              onChange={(event) => onChange({ note: event.target.value })}
              className={inputClass}
            />
          </Field>
        </div>
      ) : null}
    </div>
  );
}

/** The category an edited allergy keeps: «no known allergies» stays itself. */
function editedAllergyCategory(warning: ClinicalWarning): ClinicalWarning["allergy_category"] {
  return isNoKnownAllergies(warning) ? NO_KNOWN_ALLERGIES : normalizeAllergyCategory(warning.allergy_category);
}

function AllergyEntryMeta({ warning, tx }: { warning: ClinicalWarning; tx: Bilingual }) {
  const updated = warning.updated_at ?? warning.created_at ?? null;
  if (!updated && !warning.proof_document_id) return null;
  const changed = Boolean(
    warning.created_at && warning.updated_at
      && appDateKeyOf(warning.created_at) !== appDateKeyOf(warning.updated_at),
  );
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-muted-foreground">
      {updated ? (
        <span data-testid="allergy-entry-date">
          {changed ? tx("Обновлено", "Aktualisiert") : tx("Внесено", "Erfasst")} {formatAppDate(updated)}
        </span>
      ) : null}
      {warning.proof_document_id ? (
        <button
          type="button"
          data-testid="allergy-proof-open"
          className="inline-flex min-w-0 max-w-full items-center gap-1 font-medium text-foreground underline-offset-2 hover:underline"
          onClick={() => {
            void downloadDocumentFile(
              warning.proof_document_id as string,
              warning.proof_document_name || "Nachweis",
            ).catch(() => toast.error(tx("Не удалось открыть документ", "Dokument konnte nicht geöffnet werden")));
          }}
        >
          <FileCheck aria-hidden="true" className="size-3 shrink-0" />
          <span className="truncate">
            {tx("Подтверждение", "Nachweis")}
            {warning.proof_document_name ? `: ${warning.proof_document_name}` : ""}
          </span>
        </button>
      ) : null}
    </div>
  );
}

export function PatientAllergySection({
  items,
  canManage,
  lang,
  onSave,
  variant = "compact",
  patientId,
}: {
  items: ClinicalWarning[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalWarning[]) => Promise<unknown>;
  variant?: "compact" | "card";
  /** Enables the proof upload; without it a proof is only shown. */
  patientId?: string;
}) {
  const uiLang: AllergyLang = lang === "de" ? "de" : "ru";
  const tx: Bilingual = (ru, de) => (uiLang === "de" ? de : ru);

  const [list, setList] = useState<ClinicalWarning[]>(items);
  const [addOpen, setAddOpen] = useState(false);
  const [checklist, setChecklist] = useState<AllergyChecklistDraft>(createEmptyAllergyChecklistDraft);
  const [editing, setEditing] = useState<{ index: number; draft: ClinicalWarning } | null>(null);
  const [busy, setBusy] = useState(false);
  const [proofBusy, setProofBusy] = useState(false);

  useEffect(() => {
    if (!addOpen && !editing) setList(items);
  }, [items, addOpen, editing]);

  const indexed = list.map((item, index) => ({
    item,
    index,
    allergy_category: item.allergy_category ?? null,
  }));
  const { critical, other } = splitAllergiesByPriority(indexed);
  const noneEntry = indexed.find(({ item }) => isNoKnownAllergies(item)) ?? null;
  const allergyCount = list.length - (noneEntry ? 1 : 0);
  const checklistValid = isAllergyChecklistDraftValid(checklist, uiLang);
  const editingNone = editing ? isNoKnownAllergies(editing.draft) : false;

  async function uploadProof(file: File) {
    if (!patientId) return;
    setProofBusy(true);
    try {
      const created = await uploadPatientDocument(
        buildPatientDocumentUploadFormData(
          {
            ...blankDocumentUploadForm(),
            autoName: "Allergienachweis",
            art: "befund",
            category: "medical",
            isMedical: true,
            status: "active",
            visibility: "internal",
          },
          patientId,
          file,
        ),
      );
      setEditing((current) =>
        current
          ? {
              ...current,
              draft: { ...current.draft, proof_document_id: created.id, proof_document_name: file.name },
            }
          : current,
      );
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : tx("Не удалось загрузить файл", "Datei konnte nicht hochgeladen werden"),
      );
    } finally {
      setProofBusy(false);
    }
  }

  function updateChecklistCategory(
    category: AllergyCategory,
    patch: Partial<AllergyChecklistEntry>,
  ) {
    setChecklist((current) => ({
      ...current,
      [category]: { ...current[category], ...patch },
    }));
  }

  async function persist(next: ClinicalWarning[]) {
    const sorted = sortAllergiesCriticalFirst(next);
    setBusy(true);
    try {
      const saved = await onSave(sorted);
      setList(Array.isArray(saved) ? sortAllergiesCriticalFirst(saved as ClinicalWarning[]) : sorted);
      setAddOpen(false);
      setEditing(null);
    } catch (error) {
      toast.error(
        error instanceof Error
          ? error.message
          : tx("Не удалось сохранить", "Speichern fehlgeschlagen"),
      );
    } finally {
      setBusy(false);
    }
  }

  function submitChecklist() {
    if (!checklistValid) return;
    const additions = buildAllergyWarningsFromChecklist(checklist, uiLang);
    if (additions.length === 0) return;
    // A documented allergy replaces «no known allergies».
    void persist([...withoutNoKnownAllergies(list), ...additions]);
  }

  function submitEdit() {
    if (!editing || editing.draft.label.trim() === "") return;
    const cleaned = trimDraftStrings({
      ...editing.draft,
      kind: "allergie" as const,
      allergy_category: editedAllergyCategory(editing.draft),
    });
    const next = [...list];
    next[editing.index] = cleaned;
    void persist(next);
  }

  const renderActions = (warning: ClinicalWarning, index: number) =>
    canManage ? (
      <div className="flex shrink-0 gap-1">
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0"
          aria-label={tx("Редактировать", "Bearbeiten")}
          title={tx("Редактировать", "Bearbeiten")}
          onClick={() =>
            setEditing({
              index,
              draft: {
                ...warning,
                allergy_category: editedAllergyCategory(warning),
              },
            })
          }
        >
          <Pencil className="size-3.5" />
        </Button>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0 text-destructive"
          aria-label={tx("Удалить", "Löschen")}
          title={tx("Удалить", "Löschen")}
          disabled={busy}
          onClick={() => void persist(list.filter((_, itemIndex) => itemIndex !== index))}
        >
          <Trash2 className="size-3.5" />
        </Button>
      </div>
    ) : null;

  const renderRow = (warning: ClinicalWarning, index: number, isCritical: boolean) => {
    const categoryText = allergyCategoryLabel(warning.allergy_category, uiLang);
    const severityText = warning.severity ? allergySeverityLabel(warning.severity, uiLang) : null;
    return (
      <div
        key={warning.id ?? `${warning.label}-${index}`}
        data-testid={isCritical ? "allergy-row-critical" : "allergy-row-other"}
        className={cn(
          "grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border px-3 py-2",
          isCritical
            ? "border-destructive/35 bg-background/95 dark:bg-card"
            : "border-border/60 bg-background",
        )}
      >
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {categoryText ? (
              <Badge
                variant="outline"
                className={cn(
                  "h-5 rounded-full px-2 text-[10px] font-semibold",
                  isCritical
                    ? "border-destructive/40 bg-destructive/10 text-destructive"
                    : "border-border bg-muted/60 text-muted-foreground",
                )}
              >
                {categoryText}
              </Badge>
            ) : null}
            <span
              className={cn(
                "min-w-0 max-w-full break-words text-sm",
                isCritical
                  ? "font-semibold text-destructive dark:text-red-300"
                  : "font-medium text-foreground",
              )}
            >
              {warning.label}
            </span>
            {severityText ? (
              <span
                className={cn(
                  "min-w-0 max-w-full break-words rounded-full px-1.5 py-0.5 text-[11px] font-medium",
                  isCritical
                    ? "bg-destructive/10 text-destructive"
                    : "bg-muted text-muted-foreground",
                )}
              >
                {severityText}
              </span>
            ) : null}
          </div>
          {warning.reaction ? (
            <p className="min-w-0 max-w-full break-words text-xs text-foreground/85">
              {warning.reaction}
            </p>
          ) : null}
          {warning.note ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
              {warning.note}
            </p>
          ) : null}
          <AllergyEntryMeta warning={warning} tx={tx} />
        </div>
        {renderActions(warning, index)}
      </div>
    );
  };

  const isCard = variant === "card";
  const headerIcon = critical.length > 0 ? ShieldAlert : Flower2;

  return (
    <section
      data-testid="patient-allergy-section"
      className={cn(
        "overflow-hidden border bg-card",
        isCard ? "rounded-xl" : "rounded-lg",
        critical.length > 0 ? "border-destructive/40" : "border-border/70",
      )}
    >
      <header
        className={cn(
          "flex flex-wrap items-center justify-between gap-2 border-b",
          isCard ? "px-4 py-3" : "px-3 py-2",
          critical.length > 0
            ? "border-destructive/25 bg-destructive/[0.04]"
            : "border-border/60",
        )}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h3
            className={cn(
              "min-w-0 break-words font-semibold tracking-tight",
              isCard ? "text-sm" : "text-[13px]",
              critical.length > 0 ? "text-destructive" : "text-foreground",
            )}
          >
            <SectionHeading icon={headerIcon}>{tx("Аллергии", "Allergien")}</SectionHeading>
          </h3>
          <Badge
            variant="outline"
            className={cn(
              "rounded-full bg-background tabular-nums",
              isCard ? "text-[11px]" : "h-5 px-2 text-[10px] font-medium",
            )}
          >
            {allergyCount}
          </Badge>
          {critical.length > 0 ? (
            <Badge
              variant="outline"
              data-testid="allergy-critical-count-badge"
              className="rounded-full border-destructive/40 bg-destructive/10 px-2 text-[10px] font-semibold text-destructive"
            >
              {tx(
                `${critical.length} мед. значим.`,
                `${critical.length} med. relevant`,
              )}
            </Badge>
          ) : null}
        </div>
        {canManage ? (
          <div className="flex flex-wrap items-center gap-1.5">
            {allergyCount === 0 && !noneEntry ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                data-testid="allergy-none-add"
                className={cn("rounded-lg", isCard ? "h-8" : "px-3")}
                onClick={() =>
                  setEditing({
                    index: list.length,
                    draft: {
                      kind: "allergie",
                      allergy_category: NO_KNOWN_ALLERGIES,
                      label: NO_KNOWN_ALLERGIES_TEXT.de,
                      reaction: null,
                      severity: null,
                      note: null,
                    },
                  })
                }
              >
                <CircleSlash className="size-3.5" />
                {tx("Аллергий нет", "Keine Allergien")}
              </Button>
            ) : null}
            <Button
              type="button"
              size="sm"
              variant={isCard ? "outline" : "default"}
              className={cn("rounded-lg", isCard ? "h-8" : "px-3")}
              onClick={() => {
                setChecklist(createEmptyAllergyChecklistDraft());
                setAddOpen(true);
              }}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          </div>
        ) : null}
      </header>

      <div className="space-y-3 p-3">
        {noneEntry ? (
          <div
            data-testid="allergy-row-none"
            className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border border-border/60 bg-background px-3 py-2"
          >
            <div className="min-w-0 space-y-1">
              <span className="flex min-w-0 items-center gap-1.5 text-sm font-medium text-foreground">
                <CircleSlash aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
                {NO_KNOWN_ALLERGIES_TEXT[uiLang]}
              </span>
              {noneEntry.item.note ? (
                <p className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
                  {noneEntry.item.note}
                </p>
              ) : null}
              <AllergyEntryMeta warning={noneEntry.item} tx={tx} />
            </div>
            {renderActions(noneEntry.item, noneEntry.index)}
          </div>
        ) : null}
        {list.length === 0 ? (
          <p className={cn("px-1 text-center text-xs text-muted-foreground", isCard ? "py-4" : "py-2")}>
            {tx("Пока нет записей", "Noch keine Einträge")}
          </p>
        ) : (
          <>
            {critical.length > 0 ? (
              <div
                data-testid="allergy-group-critical"
                className="space-y-1.5 rounded-xl border-2 border-destructive/40 bg-destructive/[0.06] p-2.5 dark:border-destructive/50 dark:bg-destructive/15"
              >
                <div className="flex items-center gap-1.5 px-0.5 text-xs font-semibold text-destructive">
                  <ShieldAlert aria-hidden="true" className="size-3.5 shrink-0" />
                  <span>
                    {tx(
                      "Медицински значимые аллергии",
                      "Medizinisch relevante Allergien",
                    )}
                  </span>
                </div>
                <div className="space-y-1.5">
                  {critical.map(({ item, index }) => renderRow(item, index, true))}
                </div>
              </div>
            ) : null}

            {other.length > 0 ? (
              <div
                data-testid="allergy-group-other"
                className="space-y-1.5 rounded-xl border border-border/70 bg-muted/25 p-2.5"
              >
                <p className="px-0.5 text-xs font-medium text-muted-foreground">
                  {tx("Другие аллергии", "Sonstige Allergien")}
                </p>
                <div className="space-y-1.5">
                  {other.map(({ item, index }) => renderRow(item, index, false))}
                </div>
              </div>
            ) : null}
          </>
        )}
      </div>

      {/* Multi-category checklist dialog for adding allergies */}
      <Dialog
        open={addOpen}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setAddOpen(false);
        }}
      >
        <DialogContent
          overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
          className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0"
          data-testid="allergy-checklist-dialog"
        >
          <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
            <DialogTitle className="text-[15px] font-semibold">
              <SectionHeading icon={ShieldAlert}>
                {tx("Добавить: Аллергии", "Hinzufügen: Allergien")}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
            <div className="space-y-2 rounded-xl border border-destructive/35 bg-destructive/[0.04] p-3">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-destructive">
                <ShieldAlert aria-hidden="true" className="size-3.5 shrink-0" />
                <span>
                  {tx(
                    "Медицински значимые аллергии",
                    "Medizinisch relevante Allergien",
                  )}
                </span>
              </div>
              <div className="space-y-2">
                {CRITICAL_ALLERGY_CATEGORIES.map((category) => (
                  <AllergyCategoryChecklistRow
                    key={category}
                    category={category}
                    entry={checklist[category]}
                    lang={uiLang}
                    tx={tx}
                    onChange={(patch) => updateChecklistCategory(category, patch)}
                  />
                ))}
              </div>
            </div>

            <div className="space-y-2 rounded-xl border border-border/60 bg-card p-3">
              <p className="text-xs font-semibold text-muted-foreground">
                {tx("Другие аллергии", "Sonstige Allergien")}
              </p>
              <AllergyCategoryChecklistRow
                category="other"
                entry={checklist.other}
                lang={uiLang}
                tx={tx}
                onChange={(patch) => updateChecklistCategory("other", patch)}
              />
            </div>
          </div>
          <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-9 rounded-lg text-xs"
              onClick={() => setAddOpen(false)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              size="sm"
              className="h-9 rounded-lg text-xs"
              disabled={busy || !checklistValid}
              onClick={submitChecklist}
            >
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {busy ? tx("Сохранение…", "Wird gespeichert…") : tx("Сохранить", "Speichern")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Edit dialog for a single existing allergy (including legacy uncategorized rows) */}
      <Dialog
        open={Boolean(editing)}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setEditing(null);
        }}
      >
        <DialogContent
          overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
          className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0"
          data-testid="allergy-edit-dialog"
        >
          <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
            <DialogTitle className="text-[15px] font-semibold">
              <SectionHeading
                icon={
                  editing && isCriticalAllergyCategory(editing.draft.allergy_category)
                    ? ShieldAlert
                    : Flower2
                }
              >
                {tx("Редактировать: Аллергии", "Bearbeiten: Allergien")}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
            {editing ? (
              <div className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                <AdminSectionTitle icon={ClipboardList}>
                  {editingNone ? NO_KNOWN_ALLERGIES_TEXT[uiLang] : tx("Общие сведения", "Allgemeine Angaben")}
                </AdminSectionTitle>
                {editingNone ? null : (<>
                <Field label={tx("Категория", "Kategorie")}>
                  <NativeComboboxSelect
                    data-testid="allergy-edit-category-select"
                    aria-label={tx("Категория", "Kategorie")}
                    className={inputClass}
                    value={normalizeAllergyCategory(editing.draft.allergy_category) ?? ""}
                    onChange={(event) => {
                      const nextCategory = normalizeAllergyCategory(event.target.value);
                      const fallback = nextCategory
                        ? defaultAllergyLabelForCategory(nextCategory, uiLang)
                        : null;
                      setEditing((current) =>
                        current
                          ? {
                              ...current,
                              draft: {
                                ...current.draft,
                                allergy_category: nextCategory,
                                label:
                                  current.draft.label.trim() === "" && fallback
                                    ? fallback
                                    : current.draft.label,
                              },
                            }
                          : current,
                      );
                    }}
                  >
                    <option value="">
                      {tx("— не указана —", "— nicht angegeben —")}
                    </option>
                    <optgroup
                      label={tx(
                        "Медицински значимые аллергии",
                        "Medizinisch relevante Allergien",
                      )}
                    >
                      {CRITICAL_ALLERGY_CATEGORIES.map((category) => (
                        <option key={category} value={category}>
                          {ALLERGY_CATEGORY_META[category].label[uiLang]}
                        </option>
                      ))}
                    </optgroup>
                    <optgroup label={tx("Другие аллергии", "Sonstige Allergien")}>
                      <option value="other">{ALLERGY_CATEGORY_META.other.label[uiLang]}</option>
                    </optgroup>
                  </NativeComboboxSelect>
                </Field>
                <Field required label={tx("Аллерген", "Allergen")}>
                  <Input
                    required
                    value={editing.draft.label}
                    onChange={(event) =>
                      setEditing((current) =>
                        current
                          ? { ...current, draft: { ...current.draft, label: event.target.value } }
                          : current,
                      )
                    }
                    className={inputClass}
                    placeholder={tx("Пенициллин", "Penicillin")}
                  />
                </Field>
                <Field label={tx("Реакция", "Reaktion")}>
                  <Input
                    value={editing.draft.reaction ?? ""}
                    onChange={(event) =>
                      setEditing((current) =>
                        current
                          ? {
                              ...current,
                              draft: {
                                ...current.draft,
                                reaction: blankToNull(event.target.value),
                              },
                            }
                          : current,
                      )
                    }
                    className={inputClass}
                    placeholder={tx("Сыпь, отёк", "Hautausschlag, Schwellung")}
                  />
                </Field>
                <Field label={tx("Тяжесть", "Schweregrad")}>
                  <AllergySeveritySelect
                    value={editing.draft.severity}
                    lang={uiLang}
                    className={inputClass}
                    onChange={(severity) =>
                      setEditing((current) =>
                        current ? { ...current, draft: { ...current.draft, severity } } : current,
                      )
                    }
                  />
                </Field>
                </>)}
                <Field label={tx("Примечание", "Notiz")}>
                  <Input
                    data-testid="allergy-edit-note"
                    value={editing.draft.note ?? ""}
                    onChange={(event) =>
                      setEditing((current) =>
                        current
                          ? {
                              ...current,
                              draft: { ...current.draft, note: blankToNull(event.target.value) },
                            }
                          : current,
                      )
                    }
                    className={inputClass}
                  />
                </Field>
                {patientId || editing.draft.proof_document_id ? (
                  <Field label={tx("Подтверждающий документ", "Nachweis")}>
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      {editing.draft.proof_document_id ? (
                        <span
                          data-testid="allergy-edit-proof-name"
                          className="inline-flex min-w-0 max-w-full items-center gap-1 rounded-md border border-border/70 bg-background px-2 py-1 text-xs"
                        >
                          <FileCheck aria-hidden="true" className="size-3.5 shrink-0" />
                          <span className="truncate">
                            {editing.draft.proof_document_name || tx("Документ", "Dokument")}
                          </span>
                          <button
                            type="button"
                            aria-label={tx("Убрать", "Entfernen")}
                            title={tx("Убрать", "Entfernen")}
                            className="shrink-0 rounded p-0.5 text-muted-foreground hover:text-foreground"
                            onClick={() =>
                              setEditing((current) =>
                                current
                                  ? {
                                      ...current,
                                      draft: { ...current.draft, proof_document_id: null, proof_document_name: null },
                                    }
                                  : current,
                              )
                            }
                          >
                            <X className="size-3" />
                          </button>
                        </span>
                      ) : null}
                      {patientId ? (
                        <label
                          className={cn(
                            "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-background px-2.5 text-xs font-medium hover:bg-muted",
                            proofBusy && "pointer-events-none opacity-60",
                          )}
                        >
                          {proofBusy ? (
                            <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                          ) : (
                            <Upload aria-hidden="true" className="size-3.5" />
                          )}
                          {tx("Загрузить", "Hochladen")}
                          <input
                            type="file"
                            data-testid="allergy-edit-proof-input"
                            className="sr-only"
                            accept="application/pdf,image/*"
                            onChange={(event) => {
                              const file = event.target.files?.[0];
                              event.target.value = "";
                              if (file) void uploadProof(file);
                            }}
                          />
                        </label>
                      ) : null}
                    </div>
                  </Field>
                ) : null}
              </div>
            ) : null}
          </div>
          <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-9 rounded-lg text-xs"
              onClick={() => setEditing(null)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              size="sm"
              className="h-9 rounded-lg text-xs"
              disabled={busy || proofBusy || !editing || editing.draft.label.trim() === ""}
              onClick={submitEdit}
            >
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {busy ? tx("Сохранение…", "Wird gespeichert…") : tx("Сохранить", "Speichern")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}

export function PatientClinicalWarningSection({
  kind,
  items,
  canManage,
  lang,
  onSave,
  patientId,
}: {
  kind: ClinicalWarningKind;
  items: ClinicalWarning[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalWarning[]) => Promise<unknown>;
  patientId?: string;
}) {
  if (kind === "allergie") {
    return (
      <PatientAllergySection
        items={items}
        canManage={canManage}
        lang={lang}
        onSave={onSave}
        variant="compact"
        patientId={patientId}
      />
    );
  }

  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  return (
    <ClinicalListSection<ClinicalWarning>
      icon={TriangleAlert}
      title="CAVE"
      items={items}
      blank={() => blankWarning("cave")}
      isValid={(warning) => warning.label.trim() !== ""}
      canManage={canManage}
      tone="danger"
      tx={tx}
      onSave={onSave}
      rowView={(warning) => (
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            <span className="min-w-0 max-w-full break-words text-sm font-medium text-rose-950">
              {warning.label}
            </span>
          </div>
          {warning.note ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-rose-800">
              {warning.note}
            </p>
          ) : null}
        </div>
      )}
      form={(draft, set) => (
        <div className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
          <AdminSectionTitle icon={ClipboardList}>{tx("Общие сведения", "Allgemeine Angaben")}</AdminSectionTitle>
          <Field required label="CAVE">
            <Input
              required
              value={draft.label}
              onChange={(event) => set({ label: event.target.value })}
              className={inputClass}
              placeholder={tx("Антикоагуляция", "Antikoagulation")}
            />
          </Field>
          <Field label={tx("Примечание", "Notiz")}>
            <Input
              value={draft.note ?? ""}
              onChange={(event) => set({ note: blankToNull(event.target.value) })}
              className={inputClass}
            />
          </Field>
        </div>
      )}
    />
  );
}

function attributionLabel(item: ClinicalAttribution, lang: "de" | "ru"): string | null {
  const doctor = doctorNameWithTitle(item.doctor_title, item.doctor_name).trim();
  const doctorWithSpecialty = [
    doctor || null,
    item.doctor_fachbereich?.trim() ? `(${specializationLabelForValue(item.doctor_fachbereich.trim(), [], lang)})` : null,
  ].filter(Boolean).join(" ");
  return [doctorWithSpecialty || null, item.provider_name].filter(Boolean).join(" · ") || null;
}

function groupedMedicationItems(
  indexed: IndexedItem<ClinicalMedication>[],
  groups: SectionGroup[] | undefined,
  groupOf: ((item: ClinicalMedication) => string) | undefined,
  fallbackLabel: string,
) {
  if (!groups || !groupOf) return [{ key: "all", label: null as string | null, rows: indexed }];
  const groupedIndexes = new Set<number>();
  const sections = groups.flatMap((group) => {
    const rows = indexed.filter(({ item, index }) => {
      const matches = groupOf(item) === group.key;
      if (matches) groupedIndexes.add(index);
      return matches;
    });
    return rows.length ? [{ key: group.key, label: group.label, rows }] : [];
  });
  const remaining = indexed.filter(({ index }) => !groupedIndexes.has(index));
  return remaining.length
    ? [...sections, { key: "other", label: fallbackLabel, rows: remaining }]
    : sections;
}

export function PatientMedicationTable({
  canManage,
  groupOf,
  groups,
  indexed,
  renderActions,
  tx,
}: {
  canManage: boolean;
  groupOf?: (item: ClinicalMedication) => string;
  groups?: SectionGroup[];
  indexed: IndexedItem<ClinicalMedication>[];
  renderActions: (item: ClinicalMedication, index: number) => ReactNode;
  tx: Bilingual;
}) {
  const sections = groupedMedicationItems(indexed, groups, groupOf, tx("Другое", "Weitere"));
  // The form's name in the UI language (QA 2026-10-12 B3-03).
  const formLang = tx("ru", "de") === "de" ? "de" : "ru";
  const dose = (value: string | null) => value?.trim() ?? "";
  const rows = sections.flatMap((section) => section.rows.map((row, sectionIndex) => ({
    ...row,
    groupLabel: sectionIndex === 0 && section.label && section.key !== "dauer" ? section.label : null,
  })));
  type MedicationTableRow = (typeof rows)[number];

  const columns: ColumnDef<MedicationTableRow>[] = [
    {
      id: "substance",
      label: tx("ACT-значение", "ACT-Bedeutung"),
      accessor: (row) => row.item.wirkstoff,
      width: 180,
      cellClassName: "whitespace-normal",
      render: (row) => (
        <div className="min-w-0">
          {row.groupLabel ? (
            <Badge variant="outline" className="mb-1 max-w-full truncate border-violet-200 bg-violet-50 text-[10px] text-violet-700">
              {row.groupLabel}
            </Badge>
          ) : null}
          <span className="block line-clamp-2 font-medium" title={row.item.wirkstoff ?? undefined}>
            {row.item.wirkstoff || "—"}
          </span>
        </div>
      ),
    },
    {
      id: "trade_name",
      label: tx("Торговое название", "Handelsname"),
      accessor: (row) => row.item.handelsname,
      width: 180,
      cellClassName: "whitespace-normal",
      render: (row) => {
        const ended = medicationHasEnded(row.item);
        return (
          <div className="min-w-0">
            <span className="block line-clamp-2 font-medium" title={row.item.handelsname ?? undefined}>
              {row.item.handelsname || tx("Без названия", "Ohne Namen")}
            </span>
            {row.item.einnahme_bis ? (
              <span className={cn(
                "mt-0.5 block truncate text-[10px] font-semibold",
                ended ? "text-rose-700" : "text-emerald-700",
              )}>
                {ended ? tx("Приём завершён", "Einnahme beendet") : tx("Приём до", "Einnahme bis")}{" "}
                {formatAppDate(row.item.einnahme_bis) || row.item.einnahme_bis.slice(0, 10)}
              </span>
            ) : null}
          </div>
        );
      },
    },
    {
      id: "strength",
      label: tx("Дозировка", "Stärke"),
      accessor: (row) => row.item.staerke,
      width: 100,
      render: (row) => <span className="font-mono tabular-nums">{row.item.staerke || "—"}</span>,
    },
    {
      id: "form",
      label: tx("Форма", "Form"),
      accessor: (row) => darreichungsformLabel(row.item.form, formLang),
      width: 140,
      cellClassName: "whitespace-normal",
      render: (row) => {
        const label = darreichungsformLabel(row.item.form, formLang);
        return <span className="line-clamp-2" title={label}>{label || "—"}</span>;
      },
    },
    ...([
      ["morning", tx("Утро", "Morgens"), "dose_morgens"],
      ["noon", tx("День", "Mittags"), "dose_mittags"],
      ["evening", tx("Вечер", "Abends"), "dose_abends"],
      ["night", tx("Ночь", "Zur Nacht"), "dose_nachts"],
    ] as const).map(([id, label, field]) => ({
      id,
      label,
      accessor: (row: MedicationTableRow) => dose(row.item[field]),
      align: "right" as const,
      width: 72,
      render: (row: MedicationTableRow) => (
        <span className="font-mono tabular-nums">
          {row.item.on_hold ? <span aria-hidden className="text-muted-foreground/35">—</span> : dose(row.item[field]) || "—"}
        </span>
      ),
    })),
    {
      id: "unit",
      label: tx("Ед.", "Einheit"),
      accessor: (row) => row.item.einheit,
      width: 86,
      render: (row) => row.item.einheit || "—",
    },
    {
      id: "instructions",
      label: tx("Указания", "Hinweise"),
      accessor: (row) => [row.item.hold_note, row.item.hinweis, attributionLabel(row.item, formLang)].filter(Boolean).join(" "),
      width: 320,
      cellClassName: "whitespace-normal",
      render: (row) => {
        const attribution = attributionLabel(row.item, formLang);
        const instructions = [row.item.hold_note, row.item.hinweis].filter(Boolean).join(" · ");
        const holdPeriod = [
          row.item.hold_from ? `${tx("с", "seit")} ${formatAppDate(row.item.hold_from) || row.item.hold_from.slice(0, 10)}` : "",
          row.item.hold_until ? `${tx("до", "bis")} ${formatAppDate(row.item.hold_until) || row.item.hold_until.slice(0, 10)}` : "",
        ].filter(Boolean).join(" ");
        return (
          <div className="min-w-0">
            {row.item.on_hold ? (
              <Badge variant="outline" className="mb-1 max-w-full truncate border-amber-200 bg-amber-50 text-[10px] text-amber-800">
                {tx("На холд", "Auf Hold")}{holdPeriod ? ` ${holdPeriod}` : ""}
              </Badge>
            ) : null}
            <span className={cn("block", row.item.on_hold ? "line-clamp-1" : "line-clamp-2")} title={instructions || undefined}>
              {instructions || "—"}
            </span>
            {attribution ? (
              <span className="mt-0.5 block line-clamp-1 text-[10px] leading-snug text-muted-foreground" title={attribution}>
                {attribution}
              </span>
            ) : null}
          </div>
        );
      },
    },
    {
      id: "indication",
      label: tx("Показание", "Grund"),
      accessor: (row) => row.item.grund,
      width: 180,
      cellClassName: "whitespace-normal",
      render: (row) => <span className="line-clamp-2" title={row.item.grund ?? undefined}>{row.item.grund || "—"}</span>,
    },
  ];

  return (
    <DataTable
      rows={rows}
      columns={columns}
      rowId={(row) => row.item.id ?? `medication-${row.index}`}
      density="compact"
      rowHeightOverrides={{ compact: 76 }}
      disableRowHover
      rowAccent={(row) => medicationHasEnded(row.item)
        ? "bg-rose-500"
        : row.item.on_hold
          ? "bg-amber-500"
          : null}
      rowBackground={(row) => medicationHasEnded(row.item)
        ? "color-mix(in oklch, var(--color-rose-500) 7%, var(--card))"
        : row.item.on_hold
          ? "color-mix(in oklch, var(--color-amber-500) 9%, var(--card))"
          : null}
      rowActions={canManage ? (row) => renderActions(row.item, row.index) : undefined}
      rowActionsLabel={tx("Действия", "Aktionen")}
      rowActionsWidth={104}
      mobilePrimaryColumnId="trade_name"
      mobileDetailColumnIds={["substance", "strength", "form", "instructions", "indication"]}
      storageKey="patient-clinical-medications"
      className="w-full min-w-0 rounded-none border-0 shadow-none"
    />
  );
}

function MedicationHoldDialog({
  editor,
  busy,
  onChange,
  onClose,
  onSubmit,
  tx,
}: {
  editor: HoldEditor | null;
  busy: boolean;
  onChange: (patch: Partial<HoldDraft>) => void;
  onClose: () => void;
  onSubmit: () => void;
  tx: Bilingual;
}) {
  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmit();
  }
  const draft = editor?.draft;
  const holdRangeValid = Boolean(
    editor
    && draft
    && medicationDateRangeValid({ ...editor.medication, ...draft }),
  );
  return (
    <Dialog allowImplicitDismissal open={Boolean(editor)} onOpenChange={(nextOpen) => {
      if (!nextOpen && !busy) onClose();
    }}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={handleSubmit} className="space-y-4">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={PauseCircle}>{tx("На холд", "Auf Hold")}</SectionHeading></DialogTitle>
            <DialogDescription>{editor?.medication.handelsname || editor?.medication.wirkstoff || tx("Медикамент", "Medikament")}</DialogDescription>
          </DialogHeader>
          {draft ? (
            <div className="space-y-3">
              <CheckboxField
                label={tx("Пациент не принимает препарат", "Patient nimmt das Medikament nicht")}
                checked={draft.on_hold}
                onChange={(checked) => onChange({
                  on_hold: checked,
                  hold_from: checked ? (draft.hold_from ?? appDateKey()) : null,
                  hold_until: checked ? draft.hold_until : null,
                  hold_note: checked ? draft.hold_note : null,
                })}
              />
              {draft.on_hold ? (
                <div className="grid gap-3">
                  <Field label={tx("Не принимает с", "Pausiert seit")}>
                    <Input type="date" value={draft.hold_from ?? ""} onChange={(event) => onChange({ hold_from: event.target.value || null })} className={inputClass} />
                  </Field>
                  <Field label={tx("До какого числа", "Bis wann")}>
                    <Input type="date" min={draft.hold_from ?? undefined} value={draft.hold_until ?? ""} onChange={(event) => onChange({ hold_until: event.target.value || null })} className={inputClass} />
                  </Field>
                  <Field label={tx("Заметка", "Notiz")}>
                    <textarea value={draft.hold_note ?? ""} onChange={(event) => onChange({ hold_note: blankToNull(event.target.value) })} className={cn(inputClass, "h-24 resize-y py-2")} />
                  </Field>
                  {!holdRangeValid ? (
                    <p role="alert" className="text-xs text-destructive">
                      {tx(
                        "Дата окончания холда не может быть раньше даты начала.",
                        "Das Hold-Ende darf nicht vor dem Beginn liegen.",
                      )}
                    </p>
                  ) : null}
                </div>
              ) : null}
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={busy} onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
            <Button type="submit" size="sm" className="h-8 rounded-lg" disabled={busy || !draft || !holdRangeValid}>
              {draft?.on_hold ? tx("Сохранить холд", "Hold speichern") : tx("Снять холд", "Hold entfernen")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function PatientMedicationSection({
  items,
  providers,
  allDoctors,
  canManage,
  lang,
  onSave,
  headerAction,
}: {
  items: ClinicalMedication[];
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalMedication[]) => Promise<unknown>;
  headerAction?: ReactNode;
}) {
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  const [holdEditor, setHoldEditor] = useState<HoldEditor | null>(null);
  const [holdBusy, setHoldBusy] = useState(false);

  async function submitHold() {
    if (!holdEditor) return;
    const next = holdEditor.medications.map((item, index) =>
      index === holdEditor.index
        ? trimDraftStrings({
            ...updateClinicalMedicationLifecycle(item, { onHold: holdEditor.draft.on_hold }),
            hold_from: holdEditor.draft.on_hold ? holdEditor.draft.hold_from : null,
            hold_until: holdEditor.draft.on_hold ? holdEditor.draft.hold_until : null,
            hold_note: holdEditor.draft.on_hold ? holdEditor.draft.hold_note : null,
          })
        : item,
    );
    setHoldBusy(true);
    try {
      await onSave(next);
      setHoldEditor(null);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    } finally {
      setHoldBusy(false);
    }
  }

  return (
    <>
      <ClinicalListSection<ClinicalMedication>
        icon={Pill}
        title={tx("Медикаменты", "Medikation")}
        editorClassName={MEDICATION_EDITOR_CLASS_NAME}
        headerAction={headerAction}
        items={items}
        blank={blankMedication}
        isValid={(medication) =>
          Boolean(
            medication.wirkstoff?.trim()
            && medication.einnahmeform
            && medication.form
            && medicationDateRangeValid(medication),
          )
        }
        canManage={canManage}
        tx={tx}
        groups={[
          { key: "dauer", label: tx("Постоянная", "Dauermedikation") },
          { key: "besondere", label: tx("В особое время", "Zu besonderen Zeiten anzuwendende Medikamente") },
          { key: "selbst", label: tx("Самолечение", "Selbstmedikation") },
        ]}
        groupOf={(medication) => medication.category}
        onSave={onSave}
        listView={({ indexed, groups, groupOf, renderActions }) => (
          <PatientMedicationTable
            indexed={indexed}
            groups={groups}
            groupOf={groupOf}
            canManage={canManage}
            tx={tx}
            renderActions={(item, index) => (
              <div className="flex shrink-0 gap-1">
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className={cn("size-7 rounded-md p-0", item.on_hold ? "text-emerald-700" : "text-amber-700")}
                  aria-label={item.on_hold ? tx("Снять с холда", "Hold entfernen") : tx("Поставить на холд", "Auf Hold setzen")}
                  title={item.on_hold ? tx("Снять с холда", "Hold entfernen") : tx("Поставить на холд", "Auf Hold setzen")}
                  disabled={holdBusy}
                  onClick={() => setHoldEditor({
                    index,
                    medication: item,
                    medications: indexed.map((entry) => entry.item),
                    draft: {
                      on_hold: Boolean(item.on_hold),
                      hold_from: item.hold_from ?? null,
                      hold_until: item.hold_until ?? null,
                      hold_note: item.hold_note ?? null,
                    },
                  })}
                >
                  {item.on_hold ? <PlayCircle className="size-3.5" /> : <PauseCircle className="size-3.5" />}
                </Button>
                {renderActions(item, index)}
              </div>
            )}
          />
        )}
        form={(draft, set) => (
          <MedicationEditorFields
            draft={draft}
            onChange={set}
            lang={lang}
            dateRangeValid={medicationDateRangeValid(draft)}
            attribution={<ProviderDoctorFields value={draft} providers={providers} allDoctors={allDoctors} tx={tx} onChange={(attribution) => set(attribution as Partial<ClinicalMedication>)} />}
          />
        )}
      />
      <MedicationHoldDialog
        editor={holdEditor}
        busy={holdBusy}
        tx={tx}
        onChange={(patch) => setHoldEditor((current) => current ? { ...current, draft: { ...current.draft, ...patch } } : current)}
        onClose={() => {
          if (!holdBusy) setHoldEditor(null);
        }}
        onSubmit={() => void submitHold()}
      />
    </>
  );
}
