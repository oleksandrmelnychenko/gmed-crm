import { doctorNameWithTitle } from "@/lib/doctor-name";
import { mainDiagnosesFirst } from "@/pages/patients/model/diagnosis-order";
import {
  ClipboardCheck,
  Flower2,
  Pill,
  Stethoscope,
  TriangleAlert,
  UsersRound,
  type LucideIcon,
} from "lucide-react";
import { NO_KNOWN_ALLERGIES_TEXT, withoutNoKnownAllergies } from "@/pages/patients/model/allergy-categories";
import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useState, type ReactNode } from "react";

import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import {
  appDateKey,
  appDateKeyOf,
  appWallClock,
  formatAppDate,
  parseDateKey,
} from "@/lib/app-time-zone";
import { useLang, type Lang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";

const AGE_YEARS: PluralWords = { ru: ["год", "года", "лет"], de: ["Jahr", "Jahre"] };
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";

import { darreichungsformLabel } from "../../data/medication-options";
import {
  caveNoteLines,
  fetchPatientClinical,
  fetchPatientRecommendations,
  type ClinicalDiagnosis,
  type ClinicalExamination,
  type ClinicalMedication,
  type ClinicalProcedure,
  type ClinicalWarning,
  type DiagnosisStatus,
  type PatientRecommendation,
} from "../../data/patient-clinical";
import { ClinicalRecordSource } from "./clinical-record-source";

type Bilingual = (ru: string, de: string) => string;

const datePillClass =
  "inline-flex items-center rounded-full border border-sky-300 bg-sky-50 px-2 py-0.5 text-[10px] font-semibold text-sky-700";

function recommendationDoctorLabel(
  rec: PatientRecommendation,
  lang: "de" | "ru",
  tx: Bilingual,
): string | null {
  const doctor = doctorNameWithTitle(rec.source_doctor_title, rec.source_doctor_name).trim();
  if (!doctor && !rec.source_doctor_fachbereich) return null;
  const fachbereich = rec.source_doctor_fachbereich
    ? `(${specializationLabelForValue(rec.source_doctor_fachbereich, [], lang)})`
    : null;
  return `${tx("Назначил", "Verordnet von")}: ${[doctor || null, fachbereich].filter(Boolean).join(" ")}`;
}

function diagnosisStatusLabel(status: DiagnosisStatus | undefined, tx: Bilingual) {
  if (status === "chronic") return tx("хрон.", "chron.");
  if (status === "resolved") return tx("разрешено", "abgeheilt");
  return tx("активн.", "aktiv");
}

function diagnosisStatusClass(status: DiagnosisStatus | undefined) {
  if (status === "chronic") return "text-amber-700";
  if (status === "resolved") return "text-muted-foreground";
  return "text-rose-700";
}

function lateralityLabel(value: ClinicalDiagnosis["laterality"], tx: Bilingual) {
  if (value === "left") return tx("слева", "links");
  if (value === "right") return tx("справа", "rechts");
  if (value === "bilateral") return tx("двусторонне", "beidseits");
  return null;
}

/** Certainty prefix shown in front of the label: V.a. / Z.n. (bestätigt has none). */
function certaintyPrefix(certainty: ClinicalDiagnosis["certainty"]): string {
  if (certainty === "verdacht") return "V.a. ";
  if (certainty === "zustand_nach") return "Z.n. ";
  return "";
}

export function medicationHasEndedForProfile(
  item: Pick<ClinicalMedication, "einnahme_bis">,
  today = appDateKey(),
): boolean {
  const endDate = item.einnahme_bis?.trim().slice(0, 10);
  return Boolean(endDate && endDate < today);
}

/** Notes/descriptions → one sub-bullet per line (commas are kept intact). */
function splitLines(value: string | null): string[] {
  if (!value) return [];
  return value
    .split(/\r?\n/)
    .map((part) => part.trim())
    .filter(Boolean);
}

const internalClinicalImportLinePattern = /^(?:Import:\s*.+|\[clinical-import:[^\]]+\])$/i;

export function clinicalOverviewNoteLines(
  value: string | null,
  hasDocumentSource: boolean,
): string[] {
  const lines = splitLines(value);
  return hasDocumentSource
    ? lines.filter((line) => !internalClinicalImportLinePattern.test(line))
    : lines;
}

/** A doctor surfaced in the patient overview. */
type OverviewDoctor = {
  key: string;
  name: string;
  title: string | null;
  fachbereich: string | null;
  provider: string | null;
  isTreating: boolean;
  isInClinicalHistory: boolean;
};

export function deriveDoctors(
  sources: {
    doctor_name: string | null;
    doctor_title: string | null;
    doctor_fachbereich: string | null;
    provider_name: string | null;
  }[],
): OverviewDoctor[] {
  const seen = new Map<string, OverviewDoctor>();
  for (const source of sources) {
    const name = source.doctor_name?.trim();
    if (!name) continue;
    const key = name.toLowerCase();
    const existing = seen.get(key);
    if (existing) {
      if (!existing.fachbereich && source.doctor_fachbereich) existing.fachbereich = source.doctor_fachbereich;
      if (!existing.provider && source.provider_name) existing.provider = source.provider_name;
      continue;
    }
    seen.set(key, {
      key,
      name,
      title: source.doctor_title,
      fachbereich: source.doctor_fachbereich,
      provider: source.provider_name,
      isTreating: false,
      isInClinicalHistory: true,
    });
  }
  return [...seen.values()].sort((a, b) =>
    (a.fachbereich ?? "￿").localeCompare(b.fachbereich ?? "￿"),
  );
}

type TreatingDoctorSource = {
  treating_doctor_id: string | null;
  treating_doctor_name: string | null;
  treating_doctor_title: string | null;
  treating_doctor_fachbereich?: string | null;
  treating_none: boolean;
};

/**
 * Derive the explicitly assigned treating doctors. Clinical-history doctors
 * are merged separately so both roles remain visible without duplicate rows.
 */
export function deriveTreatingDoctors(sources: TreatingDoctorSource[]): OverviewDoctor[] {
  const seen = new Map<string, OverviewDoctor>();

  for (const source of sources) {
    if (source.treating_none) continue;
    const name = source.treating_doctor_name?.trim();
    if (!name) continue;

    const normalizedName = doctorNameWithTitle(source.treating_doctor_title, name)
      .toLocaleLowerCase();
    const key = source.treating_doctor_id
      ? `id:${source.treating_doctor_id}`
      : `name:${normalizedName}`;
    const existing = seen.get(key);

    if (existing) {
      if (!existing.title && source.treating_doctor_title) {
        existing.title = source.treating_doctor_title;
      }
      if (!existing.fachbereich && source.treating_doctor_fachbereich) {
        existing.fachbereich = source.treating_doctor_fachbereich;
      }
      continue;
    }

    seen.set(key, {
      key,
      name,
      title: source.treating_doctor_title,
      fachbereich: source.treating_doctor_fachbereich ?? null,
      provider: null,
      isTreating: true,
      isInClinicalHistory: false,
    });
  }

  return [...seen.values()].sort((a, b) => {
    const specialtyOrder = (a.fachbereich ?? "￿").localeCompare(b.fachbereich ?? "￿");
    if (specialtyOrder !== 0) return specialtyOrder;
    return a.name.localeCompare(b.name);
  });
}

export function mergePatientDoctors(
  treatingDoctors: OverviewDoctor[],
  clinicalHistoryDoctors: OverviewDoctor[],
): OverviewDoctor[] {
  const seen = new Map<string, OverviewDoctor>();

  for (const doctor of [...treatingDoctors, ...clinicalHistoryDoctors]) {
    const key = doctor.name.trim().toLocaleLowerCase();
    const existing = seen.get(key);
    if (existing) {
      if (!existing.title && doctor.title) existing.title = doctor.title;
      if (!existing.fachbereich && doctor.fachbereich) existing.fachbereich = doctor.fachbereich;
      if (!existing.provider && doctor.provider) existing.provider = doctor.provider;
      existing.isTreating ||= doctor.isTreating;
      existing.isInClinicalHistory ||= doctor.isInClinicalHistory;
      continue;
    }

    seen.set(key, {
      ...doctor,
      key: `doctor:${key}`,
    });
  }

  return [...seen.values()].sort((a, b) => {
    const specialtyOrder = (a.fachbereich ?? "￿").localeCompare(b.fachbereich ?? "￿");
    if (specialtyOrder !== 0) return specialtyOrder;
    return a.name.localeCompare(b.name);
  });
}

export function ColumnTitle({ icon, children, count }: { icon: LucideIcon; children: ReactNode; count?: number }) {
  return (
    <div className="mb-1.5 flex items-baseline gap-1.5">
      <h3 className="text-[11px] font-semibold text-muted-foreground"><SectionHeading icon={icon}>{children}</SectionHeading></h3>
      {typeof count === "number" && count > 0 ? (
        <span className="text-[10px] font-medium text-muted-foreground/60">{count}</span>
      ) : null}
    </div>
  );
}

const dash = <span className="text-xs text-muted-foreground">—</span>;

/** Nested sub-bullets shared by diagnoses and recommendations. */
function SubBullets({ items }: { items: string[] }) {
  if (items.length === 0) return null;
  return (
    <ul className="mt-0.5 ml-3.5 list-disc space-y-0 text-[11px] leading-snug text-muted-foreground marker:text-muted-foreground/40">
      {items.map((item, index) => (
        <li key={`${item}-${index}`}>{item}</li>
      ))}
    </ul>
  );
}

function SubLines({ items }: { items: string[] }) {
  if (items.length === 0) return null;
  return (
    <div className="mt-0.5 space-y-0 text-[11px] leading-snug text-muted-foreground">
      {items.map((item, index) => (
        <div key={`${item}-${index}`}>{item}</div>
      ))}
    </div>
  );
}

export function PatientRecommendationOverviewItem({
  rec,
  lang,
  tx,
}: {
  rec: PatientRecommendation;
  lang: "de" | "ru";
  tx: Bilingual;
}) {
  const sub: string[] = [];
  const doctor = recommendationDoctorLabel(rec, lang, tx);
  if (doctor) sub.push(doctor);
  sub.push(...splitLines(rec.description));
  // Dates as DD.MM.YYYY, like everywhere else on the card.
  if (rec.due_at) sub.push(formatAppDate(appDateKeyOf(rec.due_at)) || rec.due_at);

  return (
    <li className="leading-snug">
      <span className="text-[13px] font-medium text-foreground">{rec.title}</span>
      {rec.recommended_on ? (
        <span className={cn(datePillClass, "ml-1.5")}>
          {formatAppDate(rec.recommended_on) || rec.recommended_on}
        </span>
      ) : null}
      {rec.lifecycle_status === "nicht_erfolgt" ? (
        <span className="ml-1 text-[10px] font-medium text-rose-600">
          ({tx("не выполнено", "nicht erfolgt")})
        </span>
      ) : rec.lifecycle_status === "unbekannt" ? (
        <span className="ml-1 text-[10px] text-muted-foreground">
          ({tx("статус неизвестен", "unbekannt")})
        </span>
      ) : null}
      {rec.source_document_id || rec.source_document_name ? (
        <ClinicalRecordSource item={rec} tx={tx} className="mt-1" />
      ) : null}
      <SubBullets items={sub} />
    </li>
  );
}

function diagnosisKindTextClass(kind: ClinicalDiagnosis["kind"]): string {
  if (kind === "main") return "text-sky-700";
  if (kind === "secondary") return "text-violet-700";
  if (kind === "prozedur") return "text-emerald-700";
  return "text-foreground";
}

function certaintyPrefixTextClass(certainty: ClinicalDiagnosis["certainty"]): string {
  if (certainty === "verdacht") return "text-amber-700";
  return "text-foreground";
}

function computeAge(birthDate: string | null | undefined): number | null {
  if (!birthDate) return null;
  const born = parseDateKey(appDateKeyOf(birthDate));
  if (!born) return null;
  const now = appWallClock();
  let age = now.year - born.year;
  const monthDiff = now.month - born.month;
  if (monthDiff < 0 || (monthDiff === 0 && now.day < born.day)) age -= 1;
  return age >= 0 && age < 200 ? age : null;
}

function genderText(gender: string | null | undefined, tx: Bilingual): string {
  if (gender === "male") return tx("Мужской", "Männlich");
  if (gender === "female") return tx("Женский", "Weiblich");
  if (gender === "diverse") return tx("Другое", "Divers");
  return "";
}

function formatBirthDate(value: string | null | undefined): string {
  if (!value) return "";
  return formatAppDate(value) || value;
}

/** One labelled demographic field in the card header. */
function DemoItem({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="min-w-0">
      <p className="text-[10px] text-muted-foreground">{label}</p>
      <p className="min-w-0 max-w-full break-words text-[13px] font-semibold text-foreground">
        {value && String(value).trim() ? value : <span className="text-muted-foreground">—</span>}
      </p>
    </div>
  );
}

export function PatientOverviewCard({
  patientId,
  caveNote,
  canViewClinical,
  version = 0,
  birthDate,
  gender,
  phone,
  email,
  embedded = false,
  footer,
}: {
  patientId: string;
  /** The profile's «Предупреждения CAVE» text: CAVE, not an allergy (QA F-2). */
  caveNote: string | null;
  canViewClinical: boolean;
  version?: number;
  birthDate?: string | null;
  gender?: string | null;
  phone?: string | null;
  email?: string | null;
  /** Inside another card (the order's «Медицинские данные»): no own frame. */
  embedded?: boolean;
  footer?: ReactNode;
}) {
  const { lang } = useLang();
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);

  const [allergien, setAllergien] = useState<ClinicalWarning[]>([]);
  const [cave, setCave] = useState<ClinicalWarning[]>([]);
  const [diagnoses, setDiagnoses] = useState<ClinicalDiagnosis[]>([]);
  const [medications, setMedications] = useState<ClinicalMedication[]>([]);
  const [examinations, setExaminations] = useState<ClinicalExamination[]>([]);
  const [procedures, setProcedures] = useState<ClinicalProcedure[]>([]);
  const [recommendations, setRecommendations] = useState<PatientRecommendation[]>([]);

  useEffect(() => {
    if (!patientId || !canViewClinical) return;
    let active = true;
    void Promise.all([
      fetchPatientClinical(patientId).catch(() => null),
      fetchPatientRecommendations(patientId).catch(() => [] as PatientRecommendation[]),
    ]).then(([clinical, recs]) => {
      if (!active) return;
      setAllergien(clinical?.allergien ?? []);
      setCave(clinical?.cave ?? []);
      setDiagnoses(mainDiagnosesFirst(clinical?.diagnoses ?? []));
      setMedications(clinical?.medications ?? []);
      setExaminations(clinical?.examinations ?? []);
      setProcedures(clinical?.procedures ?? []);
      setRecommendations(recs ?? []);
    });
    return () => {
      active = false;
    };
  }, [patientId, canViewClinical, version]);

  if (!canViewClinical) return null;

  const caveNoteItems = caveNoteLines(caveNote);
  const caveCount = cave.length + caveNoteItems.length;
  // Rebuild the tree from the flat list. A node's identity is cid (falling back
  // to the server id); its parent is parent_cid (falling back to parent_id).
  const nodeKey = (d: ClinicalDiagnosis): string | null => d.cid ?? d.id ?? null;
  const parentKey = (d: ClinicalDiagnosis): string | null => d.parent_cid ?? d.parent_id ?? null;
  const childrenByParent = new Map<string, ClinicalDiagnosis[]>();
  for (const d of diagnoses) {
    const pk = parentKey(d);
    if (pk == null) continue;
    const bucket = childrenByParent.get(pk);
    if (bucket) bucket.push(d);
    else childrenByParent.set(pk, [d]);
  }
  const childrenOf = (d: ClinicalDiagnosis): ClinicalDiagnosis[] => {
    const k = nodeKey(d);
    return k == null ? [] : (childrenByParent.get(k) ?? []);
  };
  // Roots are nodes with no resolvable parent in this list (typically the "main"
  // diagnoses). Anything orphaned still surfaces here so nothing is hidden.
  const known = new Set(diagnoses.map(nodeKey).filter((k): k is string => k != null));
  const rootDiagnoses = diagnoses.filter((d) => {
    const pk = parentKey(d);
    return pk == null || !known.has(pk);
  });
  const doctors = mergePatientDoctors(
    deriveTreatingDoctors(diagnoses),
    deriveDoctors([...diagnoses, ...medications, ...examinations, ...procedures]),
  );
  const doctorSpecializationLabel = (value: string) => specializationLabelForValue(value, [], lang);
  const age = computeAge(birthDate);
  const showDemographics = Boolean(birthDate || gender || phone || email);
  const profileMedications = medications.filter((item) => !medicationHasEndedForProfile(item));
  // Completed ("erfolg") recommendations drop off the overview list.
  const activeRecommendations = recommendations.filter((rec) => rec.lifecycle_status !== "erfolg");

  const renderDiagnosis = (item: ClinicalDiagnosis, depth = 0) => {
    const isProzedur = item.kind === "prozedur";
    const laterality = lateralityLabel(item.laterality, tx);
    const code = isProzedur ? item.ops_code : item.icd_code;
    const sub: string[] = [];
    // "ED" is the German abbreviation of Erstdiagnose: written out, and in
    // Russian in the Russian UI (QA 2026-10-12 B3-03).
    if (item.diagnosed_on) {
      const prefix = isProzedur ? "" : `${tx("Впервые выявлен", "Erstdiagnose")} `;
      sub.push(`${prefix}${formatAppDate(item.diagnosed_on) || item.diagnosed_on}`);
    }
    if (item.grade) sub.push(item.grade);
    const hasDocumentSource = Boolean(
      item.source_document_id || item.source_document_name || item.source_import_id,
    );
    sub.push(...clinicalOverviewNoteLines(item.note, hasDocumentSource));
    const children = childrenOf(item);
    const prefix = certaintyPrefix(item.certainty);
    return (
      <li key={nodeKey(item) ?? item.label} className="relative leading-snug">
        {depth >= 0 ? (
          <span
            aria-hidden="true"
            className="absolute -left-3 top-2.5 h-px w-2.5 bg-border/70"
          />
        ) : null}
        <div className="py-0.5">
          <span className="flex flex-wrap items-baseline gap-x-1.5">
            {prefix ? (
              <span className={cn("text-[13px] font-medium", certaintyPrefixTextClass(item.certainty))}>
                {prefix.trim()}
              </span>
            ) : null}
            <span className={cn("text-[13px] font-medium", diagnosisKindTextClass(item.kind))}>
              {item.label}
              {laterality ? ` ${laterality}` : ""}
            </span>
            {code ? (
              <span className="font-mono text-[10px] text-muted-foreground">{code}</span>
            ) : null}
            {item.status && item.status !== "active" ? (
              <span className={cn("text-[10px] font-medium", diagnosisStatusClass(item.status))}>
                {diagnosisStatusLabel(item.status, tx)}
              </span>
            ) : null}
          </span>
          {hasDocumentSource ? (
            <ClinicalRecordSource item={item} tx={tx} className="mt-1" />
          ) : null}
          <SubLines items={sub} />
        </div>
        {children.length > 0 ? (
          <ul className="relative mt-1 ml-3 space-y-1 border-l border-border/70 pl-3">
            {children.map((child) => renderDiagnosis(child, depth + 1))}
          </ul>
        ) : null}
      </li>
    );
  };

  const medicationDose = (value: string | null) => value?.trim() ?? "";
  const medicationRows = profileMedications.map((item, index) => ({
    id: item.id ?? `${item.category}-${index}`,
    item,
    specialTime: item.category === "besondere",
  }));
  type MedicationOverviewRow = (typeof medicationRows)[number];
  const medicationColumns: ColumnDef<MedicationOverviewRow>[] = [
    {
      id: "substance",
      label: tx("ACT-значение", "ACT-Bedeutung"),
      accessor: (row) => row.item.wirkstoff,
      width: 180,
      cellClassName: "whitespace-normal",
      render: (row) => (
        <div className="min-w-0">
          <span className="block truncate font-medium" title={row.item.wirkstoff ?? undefined}>
            {row.item.wirkstoff || "—"}
          </span>
          {row.specialTime ? (
            <span className="mt-1 inline-flex rounded-full border border-violet-200 bg-violet-50 px-2 py-0.5 text-[10px] font-semibold text-violet-700">
              {tx("В особое время", "Zu besonderen Zeiten")}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: "trade_name",
      label: tx("Торговое название", "Handelsname"),
      accessor: (row) => row.item.handelsname,
      width: 170,
      cellClassName: "whitespace-normal",
      render: (row) => (
        <div className="min-w-0">
          <span className="block truncate font-medium" title={row.item.handelsname ?? undefined}>
            {row.item.handelsname || tx("Без названия", "Ohne Namen")}
          </span>
          {row.item.einnahme_bis ? (
            <span className="mt-0.5 block truncate text-[10px] font-semibold text-emerald-700">
              {tx("Приём до", "Einnahme bis")} {formatAppDate(row.item.einnahme_bis) || row.item.einnahme_bis.slice(0, 10)}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: "strength",
      label: tx("Дозировка", "Stärke"),
      accessor: (row) => row.item.staerke,
      width: 110,
      render: (row) => <span className="font-mono tabular-nums">{row.item.staerke || "—"}</span>,
    },
    {
      id: "form",
      label: tx("Форма", "Form"),
      accessor: (row) => darreichungsformLabel(row.item.form, lang === "de" ? "de" : "ru"),
      width: 210,
      cellClassName: "whitespace-normal",
      render: (row) => {
        const label = darreichungsformLabel(row.item.form, lang === "de" ? "de" : "ru");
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
      accessor: (row: MedicationOverviewRow) => medicationDose(row.item[field]),
      align: "right" as const,
      width: 72,
      render: (row: MedicationOverviewRow) => (
        <span className="font-mono tabular-nums">{medicationDose(row.item[field]) || "—"}</span>
      ),
    })),
    {
      id: "unit",
      label: tx("Ед.", "Einheit"),
      accessor: (row) => row.item.einheit,
      width: 90,
      render: (row) => row.item.einheit || "—",
    },
    {
      id: "instructions",
      label: tx("Указания", "Hinweise"),
      accessor: (row) => [row.item.hold_note, row.item.hinweis].filter(Boolean).join(" "),
      width: 300,
      cellClassName: "whitespace-normal",
      render: (row) => {
        const holdPeriod = [
          row.item.hold_from ? `${tx("с", "seit")} ${formatAppDate(row.item.hold_from) || row.item.hold_from.slice(0, 10)}` : "",
          row.item.hold_until ? `${tx("до", "bis")} ${formatAppDate(row.item.hold_until) || row.item.hold_until.slice(0, 10)}` : "",
        ].filter(Boolean).join(" ");
        const details = [row.item.hold_note, row.item.hinweis].filter(Boolean).join(" · ");
        return (
          <div className="min-w-0" title={[holdPeriod, details].filter(Boolean).join(" · ") || undefined}>
            {row.item.on_hold ? (
              <span className="mb-0.5 inline-flex rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-800">
                {tx("На холд", "Auf Hold")}{holdPeriod ? ` ${holdPeriod}` : ""}
              </span>
            ) : null}
            <span className="block line-clamp-2 text-muted-foreground">{details || "—"}</span>
          </div>
        );
      },
    },
    {
      id: "indication",
      label: tx("Показание", "Grund"),
      accessor: (row) => row.item.grund,
      width: 220,
      cellClassName: "whitespace-normal",
      render: (row) => (
        <span className="line-clamp-2" title={row.item.grund ?? undefined}>{row.item.grund || "—"}</span>
      ),
    },
  ];

  const renderMedicationTable = () => (
    <DataTable
      rows={medicationRows}
      columns={medicationColumns}
      rowId={(row) => row.id}
      density="compact"
      rowHeightOverrides={{ compact: 64 }}
      disableRowHover
      rowBackground={(row) => row.item.on_hold
        ? "color-mix(in oklch, var(--color-amber-500) 9%, var(--card))"
        : null}
      storageKey="patient-overview-medications"
      footer={(
        <span className="tabular-nums text-muted-foreground">
          {formatCount(tx("ru", "de") as Lang, profileMedications.length, {
            ru: ["препарат", "препарата", "препаратов"],
            de: ["Medikament", "Medikamente"],
          })}
        </span>
      )}
      className="w-full min-w-0 shadow-none"
    />
  );

  return (
    <section className={embedded ? "space-y-2.5 p-3" : "space-y-2.5 rounded-2xl border border-border/70 bg-card p-3 shadow-sm"}>
      {showDemographics ? (
        <div className="grid gap-x-5 gap-y-1.5 border-b border-border/60 pb-3 text-xs sm:grid-cols-3 lg:grid-cols-5">
          <DemoItem label={tx("Дата рождения", "Geburtsdatum")} value={formatBirthDate(birthDate)} />
          <DemoItem
            label={tx("Возраст", "Alter")}
            // "41 год", "42 года", "45 лет" (QA C2-04: "41 лет").
            value={age != null ? formatCount(lang, age, AGE_YEARS) : ""}
          />
          <DemoItem label={tx("Пол", "Geschlecht")} value={genderText(gender, tx)} />
          <DemoItem label={tx("Телефон", "Telefon")} value={phone ?? ""} />
          <DemoItem label={tx("Электронная почта", "E-Mail")} value={email ?? ""} />
        </div>
      ) : null}
      <div className="grid gap-x-5 gap-y-3 lg:grid-cols-[minmax(0,1fr)_14rem]">
        <div className="min-w-0 space-y-4">
          <div className="grid gap-x-5 gap-y-3 sm:grid-cols-2 lg:grid-cols-[0.8fr_1.3fr_1.3fr]">
            <div className="min-w-0">
              <ColumnTitle icon={Flower2} count={withoutNoKnownAllergies(allergien).length || undefined}>{tx("Аллергии", "Allergien")}</ColumnTitle>
              {allergien.length > 0 && withoutNoKnownAllergies(allergien).length === 0 ? (
                <p data-testid="overview-no-known-allergies" className="text-[13px] leading-snug text-muted-foreground">
                  {tx(NO_KNOWN_ALLERGIES_TEXT.ru, NO_KNOWN_ALLERGIES_TEXT.de)}
                </p>
              ) : allergien.length > 0 ? (
                <ul className="space-y-0.5 text-[13px] font-medium leading-snug text-orange-700">
                  {withoutNoKnownAllergies(allergien).map((item, index) => (
                    <li key={item.id ?? index}>
                      <span>{item.label}</span>
                      {item.reaction ? (
                        <span className="font-normal text-muted-foreground"> · {item.reaction}</span>
                      ) : null}
                    </li>
                  ))}
                </ul>
              ) : (
                dash
              )}

              {caveCount > 0 ? (
                <div className="mt-2.5">
                  <ColumnTitle icon={TriangleAlert} count={caveCount}>CAVE</ColumnTitle>
                  <ul className="space-y-0.5 text-[13px] font-medium leading-snug text-rose-700">
                    {caveNoteItems.map((item, index) => (
                      <li key={`note-${index}`} data-testid="overview-cave-note">
                        <span className="whitespace-pre-line">{item}</span>
                      </li>
                    ))}
                    {cave.map((item, index) => (
                      <li key={item.id ?? index}>
                        <span>{item.label}</span>
                        {item.note ? (
                          <span className="font-normal text-muted-foreground"> · {item.note}</span>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                </div>
              ) : null}
            </div>

            <div className="min-w-0">
              <ColumnTitle icon={Stethoscope} count={diagnoses.length || undefined}>{tx("Диагнозы", "Diagnosen")}</ColumnTitle>
              {diagnoses.length === 0 ? (
                dash
              ) : (
                <ul className="relative space-y-1 border-l border-border/70 pl-3">
                  {rootDiagnoses.map((d) => renderDiagnosis(d))}
                </ul>
              )}
            </div>

            <div className="min-w-0">
              <ColumnTitle icon={ClipboardCheck} count={activeRecommendations.length || undefined}>{tx("Рекомендации", "Empfehlungen")}</ColumnTitle>
              {activeRecommendations.length === 0 ? (
                dash
              ) : (
                <ul className="list-disc space-y-1 pl-3.5 marker:text-muted-foreground/50">
                  {activeRecommendations.map((rec) => (
                    <PatientRecommendationOverviewItem key={rec.id} rec={rec} lang={lang} tx={tx} />
                  ))}
                </ul>
              )}
            </div>
          </div>

          <div>
            <ColumnTitle icon={Pill} count={profileMedications.length || undefined}>
              {tx("Назначенные препараты", "Verordnete Medikamente")}
            </ColumnTitle>
            {profileMedications.length === 0 ? (
              dash
            ) : (
              renderMedicationTable()
            )}
          </div>
        </div>

        <aside className="min-w-0 border-t border-border/60 pt-3 lg:-my-3 lg:-mr-3 lg:self-stretch lg:rounded-r-2xl lg:border-l lg:border-t-0 lg:border-border/60 lg:bg-muted/30 lg:p-3">
          <ColumnTitle icon={UsersRound} count={doctors.length || undefined}>{tx("Лечащие врачи", "Behandelnde Ärzte")}</ColumnTitle>
          {doctors.length === 0 ? (
            dash
          ) : (
            <ul className="space-y-1.5">
              {doctors.map((doctor) => (
                <li key={doctor.key} className="leading-tight">
                  {doctor.fachbereich ? (
                    <p className="text-[11px] font-semibold text-sky-700">
                      {doctorSpecializationLabel(doctor.fachbereich)}
                    </p>
                  ) : null}
                  <p className="text-[13px] text-foreground">
                    {doctorNameWithTitle(doctor.title, doctor.name)}
                  </p>
                  <div className="mt-1 flex flex-wrap gap-1">
                    {doctor.isTreating ? (
                      <span className="rounded-full border border-emerald-200 bg-emerald-50 px-1.5 py-0.5 text-[9px] font-semibold text-emerald-700">
                        {tx("Лечащий", "Behandelnd")}
                      </span>
                    ) : null}
                    {doctor.isInClinicalHistory ? (
                      <span className="rounded-full border border-sky-200 bg-sky-50 px-1.5 py-0.5 text-[9px] font-semibold text-sky-700">
                        {tx("В клинической истории", "In der Krankengeschichte")}
                      </span>
                    ) : null}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </aside>
      </div>
      {footer}
    </section>
  );
}
