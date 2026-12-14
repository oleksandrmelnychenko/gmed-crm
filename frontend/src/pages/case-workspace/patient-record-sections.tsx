import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Activity, ClipboardList, FileHeart, LoaderCircle, Scissors } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import type { ColumnDef } from "@/components/data-table/types";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  type ClinicalDiagnosis,
  type ClinicalExamination,
  type ClinicalMedication,
  type ClinicalProcedure,
  type ClinicalVerlaufEntry,
  type ClinicalWarning,
  type AllDoctorOption,
  type PatientClinicalProfile,
  deletePatientNarrative,
  fetchAllDoctors,
  fetchNarrativeHistory,
  fetchPatientClinical,
  savePatientClinicalWarnings,
  savePatientDiagnoses,
  savePatientExaminations,
  savePatientMedications,
  savePatientNarrative,
  savePatientProcedures,
  savePatientVerlauf,
} from "@/pages/patients/data/patient-clinical";
import { AnamneseSection } from "@/pages/patients/ui/sections/anamnese-section";
import { DiagnosisTreeSection } from "@/pages/patients/ui/sections/diagnosis-tree";
import {
  PatientClinicalWarningSection,
  PatientMedicationSection,
} from "@/pages/patients/ui/sections/patient-clinical-entry-sections";
import {
  CLINICAL_PROVIDER_QUERY,
  clinicalMedicalProviderRows,
} from "@/pages/patients/ui/sections/patient-clinical-tab";
import { MedicationEvidenceReviewPanel } from "@/pages/patients/ui/sections/medication-evidence-review-panel";
import { MedicationBmpImportAction } from "@/pages/patients/ui/sections/medication-bmp-import-sheet";
import { MedicationIntelligencePanel } from "@/pages/patients/ui/sections/medication-intelligence-panel";
import { fetchProviders } from "@/pages/providers/data/provider-api";
import type { ProviderSummary } from "@/pages/providers/model/types";

import { runWithErrorHandling, throwError } from "./async-runner";
import { CaseItemList } from "./case-item-list";
import { useCaseWorkspace } from "./context";
import { Field, Panel, inputBaseClassName, nativeSelectClassName, textareaBaseClassName } from "./primitives";

type RecordScope = "episode" | "all";

type EpisodeEntry = { id?: string | null; case_id?: string | null };

function stampEpisode<T extends EpisodeEntry>(items: T[], caseUuid: string): T[] {
  return items.map((item) =>
    item.id ? item : { ...item, case_id: item.case_id ?? caseUuid },
  );
}

function inEpisode(item: EpisodeEntry, caseUuid: string): boolean {
  return item.case_id === caseUuid;
}

function mergeScoped<T extends EpisodeEntry>(
  full: readonly T[],
  nextScoped: T[],
  caseUuid: string,
): T[] {
  const hidden: T[] = [];
  for (const item of full) {
    if (!inEpisode(item, caseUuid)) {
      hidden.push(item);
    }
  }
  return [...hidden, ...nextScoped];
}

type PatientRecordState = {
  loadedPatientId: string | null;
  profile: PatientClinicalProfile | null;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  error: string;
  busy: boolean;
};

function usePatientRecord(patientId: string | null) {
  const [state, setState] = useState<PatientRecordState>({
    loadedPatientId: null,
    profile: null,
    providers: [],
    allDoctors: [],
    error: "",
    busy: false,
  });
  const [version, setVersion] = useState(0);

  useEffect(() => {
    if (!patientId) return;
    let active = true;
    Promise.all([
      fetchPatientClinical(patientId),
      fetchProviders(CLINICAL_PROVIDER_QUERY).catch(() => [] as ProviderSummary[]),
      fetchAllDoctors().catch(() => [] as AllDoctorOption[]),
    ])
      .then(([profile, providers, allDoctors]) => {
        if (!active) return;
        setState((current) => ({
          ...current,
          loadedPatientId: patientId,
          profile,
          providers: clinicalMedicalProviderRows(providers),
          allDoctors,
          error: "",
        }));
      })
      .catch((err: unknown) => {
        if (!active) return;
        setState((current) => ({
          ...current,
          loadedPatientId: patientId,
          error: err instanceof Error ? err.message : String(err),
        }));
      });
    return () => {
      active = false;
    };
  }, [patientId, version]);

  async function runSave(action: () => Promise<unknown>): Promise<boolean> {
    setState((current) => ({ ...current, busy: true, error: "" }));
    return runWithErrorHandling(
      async () => {
        await action();
        setVersion((current) => current + 1);
        return true;
      },
      (err: unknown) => {
        setState((current) => ({
          ...current,
          error: err instanceof Error ? err.message : String(err),
        }));
        return false;
      },
      () => {
        setState((current) => ({ ...current, busy: false }));
      },
    );
  }

  async function runSaveOrThrow(action: () => Promise<unknown>): Promise<void> {
    setState((current) => ({ ...current, busy: true, error: "" }));
    await runWithErrorHandling(
      async () => {
        await action();
        setVersion((current) => current + 1);
      },
      (err: unknown) => {
        setState((current) => ({
          ...current,
          error: err instanceof Error ? err.message : String(err),
        }));
        return throwError(err);
      },
      () => {
        setState((current) => ({ ...current, busy: false }));
      },
    );
  }

  const samePatient = Boolean(patientId) && state.loadedPatientId === patientId;

  return {
    profile: samePatient ? state.profile : null,
    providers: samePatient ? state.providers : [],
    allDoctors: samePatient ? state.allDoctors : [],
    loading: Boolean(patientId) && !samePatient,
    error: samePatient ? state.error : "",
    busy: state.busy,
    runSave,
    runSaveOrThrow,
    reload: () => setVersion((current) => current + 1),
  };
}

function RecordBadge() {
  const { t } = useLang();
  return (
    <Badge
      variant="outline"
      className="rounded-full border-sky-200 bg-sky-50 text-[11px] font-medium text-sky-700"
    >
      {t.cases_workspace_record_badge}
    </Badge>
  );
}

function ScopeToggle({
  scope,
  onChange,
}: {
  scope: RecordScope;
  onChange: (next: RecordScope) => void;
}) {
  const { t } = useLang();
  const options: Array<{ key: RecordScope; label: string }> = [
    { key: "episode", label: t.cases_workspace_scope_episode },
    { key: "all", label: t.cases_workspace_scope_all },
  ];
  return (
    <div className="inline-flex overflow-hidden rounded-lg border border-border/70 bg-muted/30">
      {options.map((option) => (
        <button
          key={option.key}
          type="button"
          onClick={() => onChange(option.key)}
          aria-pressed={scope === option.key}
          className={cn(
            "px-3 py-1.5 text-xs font-medium transition-colors",
            scope === option.key
              ? "bg-card text-foreground shadow-sm"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

function RecordLoading() {
  const { t } = useLang();
  return (
    <div className="flex min-h-[200px] items-center justify-center rounded-xl border border-border/50 bg-card text-sm text-muted-foreground">
      <LoaderCircle className="mr-2 size-4 animate-spin" />
      {t.common_loading}
    </div>
  );
}

function useRecordContext() {
  const { detail, permissions } = useCaseWorkspace();
  const { lang } = useLang();
  const caseUuid = detail?.case_uuid ?? detail?.id ?? "";
  return {
    patientId: detail?.patient_id ?? null,
    caseUuid,
    caseCode: detail?.case_id ?? "",
    canEdit: permissions.canEdit,
    lang,
  };
}

export function CaseRecordAnamneseSection() {
  const { patientId, caseUuid, canEdit, lang } = useRecordContext();
  const record = usePatientRecord(patientId);
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <RecordBadge />
      </div>
      {record.error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {record.error}
        </div>
      ) : null}
      <AnamneseSection
        active={record.profile?.narrative ?? null}
        canManage={canEdit}
        lang={lang}
        onSave={(narrative) =>
          record.runSaveOrThrow(() =>
            savePatientNarrative(patientId, {
              ...narrative,
              case_id: narrative.case_id ?? caseUuid,
            }),
          )
        }
        onDelete={(id) => record.runSaveOrThrow(() => deletePatientNarrative(patientId, id))}
        loadHistory={() => fetchNarrativeHistory(patientId)}
      />
    </div>
  );
}

export function CaseRecordDiagnosesSection() {
  const { patientId, caseUuid, canEdit, lang } = useRecordContext();
  const { t } = useLang();
  const record = usePatientRecord(patientId);
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  const items = record.profile?.diagnoses ?? [];
  const episodeCount = items.filter((item) => inEpisode(item, caseUuid)).length;
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <RecordBadge />
        <span className="text-xs text-muted-foreground">
          {t.cases_workspace_scope_episode}: {episodeCount} · {t.cases_workspace_scope_all}: {items.length}
        </span>
      </div>
      {record.error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {record.error}
        </div>
      ) : null}
      <DiagnosisTreeSection
        items={items}
        providers={record.providers}
        allDoctors={record.allDoctors}
        canManage={canEdit}
        lang={lang}
        onSave={(next: ClinicalDiagnosis[]) =>
          record.runSaveOrThrow(() =>
            savePatientDiagnoses(patientId, stampEpisode(next, caseUuid)),
          )
        }
      />
    </div>
  );
}

export function CaseRecordMedicationsSection() {
  const { patientId, caseUuid, canEdit, lang } = useRecordContext();
  const { user } = useAuth();
  const isCeo = user?.role === "ceo";
  const record = usePatientRecord(patientId);
  const [bmpImportVersion, setBmpImportVersion] = useState(0);
  void caseUuid;
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  const medications = record.profile?.medications ?? [];
  const medicationRefreshKey = medications
    .map((medication) => [
      medication.id,
      medication.handelsname,
      medication.wirkstoff,
      medication.status,
    ].join(":"))
    .join("|");
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <RecordBadge />
      </div>
      {record.error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {record.error}
        </div>
      ) : null}
      <PatientMedicationSection
        items={medications}
        providers={record.providers}
        allDoctors={record.allDoctors}
        canManage={canEdit}
        lang={lang}
        headerAction={canEdit && isCeo ? (
          <MedicationBmpImportAction
            patientId={patientId}
            onImported={() => {
              setBmpImportVersion((current) => current + 1);
              record.reload();
            }}
          />
        ) : null}
        onSave={(next: ClinicalMedication[]) =>
          record.runSaveOrThrow(() => savePatientMedications(patientId, next))
        }
      />
      {isCeo ? (
        <>
          <MedicationIntelligencePanel
            patientId={patientId}
            refreshKey={`${bmpImportVersion}:${medicationRefreshKey}`}
          />
          <MedicationEvidenceReviewPanel
            patientId={patientId}
            refreshKey={`${bmpImportVersion}:${medicationRefreshKey}`}
          />
        </>
      ) : null}
    </div>
  );
}

export function CaseRecordAllergiesSection() {
  const { patientId, canEdit, lang } = useRecordContext();
  const record = usePatientRecord(patientId);
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  const saveKind = (kind: "allergie" | "cave") => (next: ClinicalWarning[]) =>
    record.runSaveOrThrow(() => savePatientClinicalWarnings(patientId, kind, next));
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <RecordBadge />
      </div>
      {record.error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {record.error}
        </div>
      ) : null}
      <PatientClinicalWarningSection
        kind="allergie"
        items={record.profile?.allergien ?? []}
        canManage={canEdit}
        lang={lang}
        onSave={saveKind("allergie")}
        patientId={patientId}
      />
      <PatientClinicalWarningSection
        kind="cave"
        items={record.profile?.cave ?? []}
        canManage={canEdit}
        lang={lang}
        onSave={saveKind("cave")}
      />
    </div>
  );
}

const EXAMINATION_KINDS = [
  "sonography",
  "lab",
  "histology",
  "ecg",
  "microbiology",
  "radiology",
  "exam",
  "other",
] as const;

function examinationKindLabel(kind: string, tx: (ru: string, de: string) => string) {
  const labels: Record<string, [string, string]> = {
    sonography: ["Сонография", "Sonographie"],
    lab: ["Лаборатория", "Labor"],
    histology: ["Гистология", "Histologie"],
    ecg: ["ЭКГ", "EKG"],
    microbiology: ["Микробиология", "Mikrobiologie"],
    radiology: ["Радиология", "Radiologie"],
    exam: ["Осмотр", "Untersuchung"],
    other: ["Другое", "Sonstiges"],
  };
  const label = labels[kind];
  return label ? tx(label[0], label[1]) : kind;
}

type ScopedListSectionProps<T extends EpisodeEntry> = {
  title: string;
  full: readonly T[];
  save: (next: T[]) => Promise<boolean>;
  busy: boolean;
  error: string;
  canEdit: boolean;
  caseUuid: string;
  caseCode: string;
  blankItem: T;
  isValid: (form: T) => boolean;
  missingPrimaryMessage: string;
  sheetTitle: { create: string; edit: string };
  emptyTitle: string;
  addFirstLabel: string;
  columns: ColumnDef<T>[];
  formContent: (args: {
    form: T;
    updateField: <K extends keyof T>(field: K, value: T[K]) => void;
    disabled: boolean;
  }) => ReactNode;
};

function ScopedListSection<T extends EpisodeEntry>({
  title,
  full,
  save,
  busy,
  error,
  canEdit,
  caseUuid,
  caseCode,
  blankItem,
  isValid,
  missingPrimaryMessage,
  sheetTitle,
  emptyTitle,
  addFirstLabel,
  columns,
  formContent,
}: ScopedListSectionProps<T>) {
  const { t } = useLang();
  const [scope, setScope] = useState<RecordScope>("episode");
  const visible = useMemo(
    () =>
      scope === "episode"
        ? full.filter((item) => inEpisode(item, caseUuid))
        : [...full],
    [caseUuid, full, scope],
  );

  const effectiveColumns = useMemo<ColumnDef<T>[]>(
    () =>
      scope === "all"
        ? [
            ...columns,
            {
              id: "episode",
              label: t.cases_clinical_case_id,
              accessor: (item) => (inEpisode(item, caseUuid) ? caseCode : ""),
              filterType: "enum",
              filterOptions: () => [{ value: caseCode, label: caseCode }],
              sortable: true,
              width: 150,
              render: (item) =>
                inEpisode(item, caseUuid) ? (
                  <span className="inline-flex rounded-full border border-sky-200 bg-sky-50 px-2 py-0.5 font-mono text-[10px] font-medium text-sky-700">
                    {caseCode}
                  </span>
                ) : (
                  <span className="text-xs text-muted-foreground">—</span>
                ),
            },
          ]
        : columns,
    [caseCode, caseUuid, columns, scope, t.cases_clinical_case_id],
  );

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <RecordBadge />
        <ScopeToggle scope={scope} onChange={setScope} />
      </div>
      <CaseItemList<T>
        icon={ClipboardList}
        title={title}
        items={visible}
        blankItem={{ ...blankItem, case_id: caseUuid }}
        cloneItem={(item) => ({ ...item })}
        isValid={isValid}
        save={(nextVisible) => {
          const next = scope === "episode"
            ? mergeScoped(full, nextVisible, caseUuid)
            : nextVisible;
          return save(stampEpisode(next, caseUuid));
        }}
        busy={busy}
        sectionError={error}
        canEdit={canEdit}
        sheetTitle={sheetTitle}
        emptyTitle={scope === "episode" ? t.cases_workspace_scope_empty_episode : emptyTitle}
        addFirstLabel={addFirstLabel}
        missingPrimaryMessage={missingPrimaryMessage}
        columns={effectiveColumns}
        formContent={formContent}
      />
    </div>
  );
}

const BLANK_EXAMINATION: ClinicalExamination = {
  kind: null,
  title: "",
  performed_on: null,
  status: "final",
  result: null,
  note: null,
  provider_id: null,
  provider_name: null,
  doctor_id: null,
  doctor_name: null,
  doctor_title: null,
  doctor_fachbereich: null,
};

export function CaseRecordBefundeSection() {
  const { patientId, caseUuid, caseCode, canEdit, lang } = useRecordContext();
  const { t } = useLang();
  const record = usePatientRecord(patientId);
  const columns = useMemo<ColumnDef<ClinicalExamination>[]>(() => {
    const label = (ru: string, de: string) => (lang === "de" ? de : ru);
    return [
      {
        id: "title",
        label: label("Название", "Titel"),
        accessor: (item) => item.title,
        filterType: "text",
        searchable: true,
        sortable: true,
        required: true,
        width: 300,
        render: (item) => (
          <span className="block max-w-[300px] truncate text-xs font-medium text-foreground">
            {item.title}
          </span>
        ),
      },
      {
        id: "kind",
        label: label("Вид", "Art"),
        accessor: (item) => (item.kind ? examinationKindLabel(item.kind, label) : ""),
        filterType: "enum",
        filterOptions: () =>
          EXAMINATION_KINDS.map((kind) => ({
            value: examinationKindLabel(kind, label),
            label: examinationKindLabel(kind, label),
          })),
        sortable: true,
        width: 160,
        render: (item) =>
          item.kind ? (
            <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] font-medium text-foreground">
              {examinationKindLabel(item.kind, label)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">—</span>
          ),
      },
      {
        id: "performed_on",
        label: label("Дата", "Datum"),
        accessor: (item) => item.performed_on ?? "",
        filterType: "date",
        sortable: true,
        width: 130,
        render: (item) => (
          <span className="whitespace-nowrap font-mono text-xs text-foreground">
            {item.performed_on ?? "—"}
          </span>
        ),
      },
      {
        id: "status",
        label: label("Статус", "Status"),
        accessor: (item) =>
          item.status === "pending"
            ? label("Ожидается", "Ausstehend")
            : label("Финальный", "Final"),
        filterType: "enum",
        filterOptions: () => [
          { value: label("Финальный", "Final"), label: label("Финальный", "Final") },
          { value: label("Ожидается", "Ausstehend"), label: label("Ожидается", "Ausstehend") },
        ],
        sortable: true,
        width: 130,
        render: (item) => (
          <span
            className={cn(
              "inline-flex rounded-full border px-2 py-0.5 font-mono text-[10px] font-medium",
              item.status === "pending"
                ? "border-amber-200 bg-amber-50 text-amber-700"
                : "border-emerald-200 bg-emerald-50 text-emerald-700",
            )}
          >
            {item.status === "pending"
              ? label("Ожидается", "Ausstehend")
              : label("Финальный", "Final")}
          </span>
        ),
      },
      {
        id: "result",
        label: label("Результат", "Ergebnis"),
        accessor: (item) => item.result ?? "",
        filterType: "text",
        searchable: true,
        width: 320,
        render: (item) => (
          <span className="block max-w-[320px] truncate text-xs text-foreground">
            {item.result?.trim() || "—"}
          </span>
        ),
      },
    ];
  }, [lang]);
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  return (
    <ScopedListSection<ClinicalExamination>
      title={t.cases_workspace_section_befunde}
      full={record.profile?.examinations ?? []}
      save={(next) => record.runSave(() => savePatientExaminations(patientId, next))}
      busy={record.busy}
      error={record.error}
      canEdit={canEdit}
      caseUuid={caseUuid}
      caseCode={caseCode}
      blankItem={BLANK_EXAMINATION}
      isValid={(form) => form.title.trim().length > 0}
      missingPrimaryMessage={tx("Укажите название", "Bitte Titel angeben")}
      sheetTitle={{
        create: tx("Новое обследование", "Neuer Befund"),
        edit: tx("Изменить обследование", "Befund bearbeiten"),
      }}
      emptyTitle={tx("Обследований пока нет.", "Noch keine Befunde.")}
      addFirstLabel={t.cases_workspace_item_add}
      columns={columns}
      formContent={({ form, updateField, disabled }) => (
        <Panel icon={FileHeart} title={t.cases_workspace_section_befunde}>
          <Field label={tx("Название", "Titel")} required>
            <Input
              value={form.title}
              onChange={(event) => updateField("title", event.target.value)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Вид", "Art")}>
            <NativeComboboxSelect
              value={form.kind ?? ""}
              onChange={(event) =>
                updateField(
                  "kind",
                  (event.target.value || null) as ClinicalExamination["kind"],
                )
              }
              className={nativeSelectClassName}
              disabled={disabled}
            >
              <option value="">{t.common_not_set}</option>
              {EXAMINATION_KINDS.map((kind) => (
                <option key={kind} value={kind}>
                  {examinationKindLabel(kind, tx)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field label={tx("Дата", "Datum")}>
            <Input
              type="date"
              value={form.performed_on ?? ""}
              onChange={(event) => updateField("performed_on", event.target.value || null)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Статус", "Status")}>
            <NativeComboboxSelect
              value={form.status}
              onChange={(event) =>
                updateField("status", event.target.value as ClinicalExamination["status"])
              }
              className={nativeSelectClassName}
              disabled={disabled}
            >
              <option value="final">{tx("Финальный", "Final")}</option>
              <option value="pending">{tx("Ожидается", "Ausstehend")}</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={tx("Результат", "Ergebnis")}>
            <textarea
              value={form.result ?? ""}
              onChange={(event) => updateField("result", event.target.value || null)}
              className={cn(textareaBaseClassName, "min-h-32 resize-y")}
              rows={6}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Заметка", "Notiz")}>
            <Input
              value={form.note ?? ""}
              onChange={(event) => updateField("note", event.target.value || null)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
        </Panel>
      )}
    />
  );
}

const BLANK_PROCEDURE: ClinicalProcedure = {
  label: "",
  ops_code: null,
  performed_on: null,
  note: null,
  provider_id: null,
  provider_name: null,
  doctor_id: null,
  doctor_name: null,
  doctor_title: null,
  doctor_fachbereich: null,
};

export function CaseRecordProceduresSection() {
  const { patientId, caseUuid, caseCode, canEdit, lang } = useRecordContext();
  const { t } = useLang();
  const record = usePatientRecord(patientId);
  const columns = useMemo<ColumnDef<ClinicalProcedure>[]>(() => {
    const label = (ru: string, de: string) => (lang === "de" ? de : ru);
    return [
      {
        id: "label",
        label: label("Описание", "Beschreibung"),
        accessor: (item) => item.label,
        filterType: "text",
        searchable: true,
        sortable: true,
        required: true,
        width: 360,
        render: (item) => (
          <span className="block max-w-[360px] truncate text-xs font-medium text-foreground">
            {item.label}
          </span>
        ),
      },
      {
        id: "ops_code",
        label: label("Код OPS", "OPS-Code"),
        accessor: (item) => item.ops_code ?? "",
        filterType: "text",
        sortable: true,
        width: 140,
        render: (item) => (
          <span className="whitespace-nowrap font-mono text-xs text-foreground">
            {item.ops_code?.trim() || "—"}
          </span>
        ),
      },
      {
        id: "performed_on",
        label: label("Дата", "Datum"),
        accessor: (item) => item.performed_on ?? "",
        filterType: "date",
        sortable: true,
        width: 130,
        render: (item) => (
          <span className="whitespace-nowrap font-mono text-xs text-foreground">
            {item.performed_on ?? "—"}
          </span>
        ),
      },
      {
        id: "note",
        label: label("Заметка", "Notiz"),
        accessor: (item) => item.note ?? "",
        filterType: "text",
        searchable: true,
        width: 320,
        render: (item) => (
          <span className="block max-w-[320px] truncate text-xs text-foreground">
            {item.note?.trim() || "—"}
          </span>
        ),
      },
    ];
  }, [lang]);
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  return (
    <ScopedListSection<ClinicalProcedure>
      title={t.cases_workspace_section_procedures}
      full={record.profile?.procedures ?? []}
      save={(next) => record.runSave(() => savePatientProcedures(patientId, next))}
      busy={record.busy}
      error={record.error}
      canEdit={canEdit}
      caseUuid={caseUuid}
      caseCode={caseCode}
      blankItem={BLANK_PROCEDURE}
      isValid={(form) => form.label.trim().length > 0}
      missingPrimaryMessage={tx("Укажите описание", "Bitte Beschreibung angeben")}
      sheetTitle={{
        create: tx("Новая процедура", "Neuer Eingriff"),
        edit: tx("Изменить процедуру", "Eingriff bearbeiten"),
      }}
      emptyTitle={tx("Процедур пока нет.", "Noch keine Eingriffe.")}
      addFirstLabel={t.cases_workspace_item_add}
      columns={columns}
      formContent={({ form, updateField, disabled }) => (
        <Panel icon={Scissors} title={t.cases_workspace_section_procedures}>
          <Field label={tx("Описание", "Beschreibung")} required>
            <Input
              value={form.label}
              onChange={(event) => updateField("label", event.target.value)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Код OPS", "OPS-Code")}>
            <Input
              value={form.ops_code ?? ""}
              onChange={(event) => updateField("ops_code", event.target.value || null)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Дата", "Datum")}>
            <Input
              type="date"
              value={form.performed_on ?? ""}
              onChange={(event) => updateField("performed_on", event.target.value || null)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Заметка", "Notiz")}>
            <Input
              value={form.note ?? ""}
              onChange={(event) => updateField("note", event.target.value || null)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
        </Panel>
      )}
    />
  );
}

const BLANK_VERLAUF: ClinicalVerlaufEntry = {
  occurred_on: null,
  note: "",
  provider_id: null,
  provider_name: null,
  doctor_id: null,
  doctor_name: null,
  doctor_title: null,
  doctor_fachbereich: null,
};

export function CaseRecordVerlaufSection() {
  const { patientId, caseUuid, caseCode, canEdit, lang } = useRecordContext();
  const { t } = useLang();
  const record = usePatientRecord(patientId);
  const columns = useMemo<ColumnDef<ClinicalVerlaufEntry>[]>(() => {
    const label = (ru: string, de: string) => (lang === "de" ? de : ru);
    return [
      {
        id: "occurred_on",
        label: label("Дата", "Datum"),
        accessor: (item) => item.occurred_on ?? "",
        filterType: "date",
        sortable: true,
        width: 130,
        render: (item) => (
          <span className="whitespace-nowrap font-mono text-xs text-foreground">
            {item.occurred_on ?? "—"}
          </span>
        ),
      },
      {
        id: "note",
        label: label("Запись", "Eintrag"),
        accessor: (item) => item.note,
        filterType: "text",
        searchable: true,
        sortable: true,
        required: true,
        width: 560,
        render: (item) => (
          <span className="block max-w-[560px] truncate text-xs text-foreground">
            {item.note}
          </span>
        ),
      },
    ];
  }, [lang]);
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  if (!patientId) return null;
  if (record.loading) return <RecordLoading />;
  return (
    <ScopedListSection<ClinicalVerlaufEntry>
      title={t.cases_workspace_section_verlauf}
      full={record.profile?.verlauf ?? []}
      save={(next) => record.runSave(() => savePatientVerlauf(patientId, next))}
      busy={record.busy}
      error={record.error}
      canEdit={canEdit}
      caseUuid={caseUuid}
      caseCode={caseCode}
      blankItem={BLANK_VERLAUF}
      isValid={(form) => form.note.trim().length > 0}
      missingPrimaryMessage={tx("Укажите запись", "Bitte Eintrag angeben")}
      sheetTitle={{
        create: tx("Новая запись", "Neuer Eintrag"),
        edit: tx("Изменить запись", "Eintrag bearbeiten"),
      }}
      emptyTitle={tx("Записей пока нет.", "Noch keine Einträge.")}
      addFirstLabel={t.cases_workspace_item_add}
      columns={columns}
      formContent={({ form, updateField, disabled }) => (
        <Panel icon={Activity} title={t.cases_workspace_section_verlauf}>
          <Field label={tx("Дата", "Datum")}>
            <Input
              type="date"
              value={form.occurred_on ?? ""}
              onChange={(event) => updateField("occurred_on", event.target.value || null)}
              className={inputBaseClassName}
              disabled={disabled}
            />
          </Field>
          <Field label={tx("Запись", "Eintrag")} required>
            <textarea
              value={form.note}
              onChange={(event) => updateField("note", event.target.value)}
              className={cn(inputBaseClassName, "min-h-24")}
              rows={4}
              disabled={disabled}
            />
          </Field>
        </Panel>
      )}
    />
  );
}
