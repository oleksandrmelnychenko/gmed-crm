import { Activity, BriefcaseMedical, TriangleAlert } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import {
  fetchPatientClinical,
  savePatientClinicalWarnings,
  savePatientProcedures,
  savePatientVerlauf,
  type AllDoctorOption,
  type ClinicalAttribution,
  type ClinicalProcedure,
  type ClinicalVerlaufEntry,
  type ClinicalWarning,
} from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";
import { ClinicalRecordSource } from "../clinical-record-source";
import { ProviderDoctorFields } from "../provider-doctor-fields";

import { ClinicalSection, Field } from "./clinical-primitives";
import {
  attributionLabel,
  blankProcedure,
  blankToNull,
  blankVerlaufEntry,
  blankWarning,
  inputClass,
  mergeVerlaufDoctorAttribution,
  type Bilingual,
} from "./helpers";

export function PatientCaveSection({
  patientId,
  cave,
  caveNote,
  canManage,
  tx,
  onCaveChange,
}: {
  patientId: string;
  cave: ClinicalWarning[];
  caveNote: string[];
  canManage: boolean;
  tx: Bilingual;
  onCaveChange: (next: ClinicalWarning[]) => void;
}) {
  return (
    <ClinicalSection<ClinicalWarning>
      icon={TriangleAlert}
      title={tx("CAVE", "CAVE")}
      items={cave}
      count={caveNote.length > 0 ? (
        <Badge variant="outline" className="rounded-full text-[11px]">{cave.length + caveNote.length}</Badge>
      ) : undefined}
      lead={caveNote.length > 0 ? (
        <div
          data-testid="clinical-cave-note"
          className="min-w-0 space-y-1 rounded-lg border border-rose-200 bg-rose-50/60 px-3 py-2 dark:border-rose-500/30 dark:bg-rose-500/10"
        >
          {caveNote.map((line, index) => (
            <p key={`${line}-${index}`} className="min-w-0 max-w-full break-words text-sm font-medium text-rose-950 dark:text-rose-200">
              {line}
            </p>
          ))}
        </div>
      ) : undefined}
      blank={() => blankWarning("cave")}
      isValid={(w) => w.label.trim() !== ""}
      canManage={canManage}
      tone="danger"
      tx={tx}
      onSave={async (next) => {
        await savePatientClinicalWarnings(patientId, "cave", next);
        onCaveChange(next);
      }}
      rowView={(w) => (
        <div className="min-w-0 space-y-1">
          <span className="block min-w-0 max-w-full break-words text-sm font-medium text-rose-950">
            {w.label}
          </span>
          {w.note ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-rose-800">{w.note}</p>
          ) : null}
        </div>
      )}
      form={(draft, set) => (
        <div className="space-y-2">
          <Field label="CAVE">
            <Input
              value={draft.label}
              onChange={(e) => set({ label: e.target.value })}
              className={inputClass}
              placeholder={tx("Антикоагуляция", "Antikoagulation")}
            />
          </Field>
          <Field label={tx("Примечание", "Notiz")}>
            <Input
              value={draft.note ?? ""}
              onChange={(e) => set({ note: blankToNull(e.target.value) })}
              className={inputClass}
            />
          </Field>
        </div>
      )}
    />
  );
}

export function PatientProceduresSection({
  patientId,
  procedures,
  providers,
  allDoctors,
  canManage,
  lang,
  tx,
  onProceduresChange,
}: {
  patientId: string;
  procedures: ClinicalProcedure[];
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  canManage: boolean;
  lang: "de" | "ru";
  tx: Bilingual;
  onProceduresChange: (next: ClinicalProcedure[]) => void;
}) {
  const attributionRow = (item: ClinicalAttribution) => {
    const label = attributionLabel(item, lang);
    return label ? (
      <p className="mt-0.5 min-w-0 max-w-full break-words text-[11px] text-foreground">
        {tx("Назначил", "Verordnet von")}: {label}
      </p>
    ) : null;
  };

  return (
    <ClinicalSection<ClinicalProcedure>
      icon={BriefcaseMedical}
      title={tx("Терапия / Процедуры", "Therapie / Eingriffe")}
      items={procedures}
      sectionClassName="bg-card"
      rowClassName="border-border/40 bg-card"
      blank={blankProcedure}
      isValid={(p) => p.label.trim() !== ""}
      canManage={canManage}
      tx={tx}
      onSave={async (next) => {
        await savePatientProcedures(patientId, next);
        onProceduresChange(next);
      }}
      rowView={(p) => (
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {p.performed_on ? (
              <span className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
                {p.performed_on}
              </span>
            ) : null}
            <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">{p.label}</span>
            {p.ops_code ? (
              <span className="min-w-0 max-w-full break-words font-mono text-[11px] text-muted-foreground">
                ({p.ops_code})
              </span>
            ) : null}
          </div>
          {p.note ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">{p.note}</p>
          ) : null}
          {attributionRow(p)}
        </div>
      )}
      form={(draft, set) => (
        <div className="space-y-2">
          <Field label={tx("Терапия / Вмешательство", "Therapie / Eingriff")}>
            <Input
              value={draft.label}
              onChange={(e) => set({ label: e.target.value })}
              className={inputClass}
              placeholder="Appendektomie, laparoskopisch"
            />
          </Field>
          <div className="grid gap-2 md:grid-cols-2">
            <Field label="OPS">
              <Input
                value={draft.ops_code ?? ""}
                onChange={(e) => set({ ops_code: blankToNull(e.target.value) })}
                className={inputClass}
                placeholder="5-470.10"
              />
            </Field>
            <Field label={tx("Дата", "Datum")}>
              <Input
                type="date"
                value={draft.performed_on ?? ""}
                onChange={(e) => set({ performed_on: blankToNull(e.target.value) })}
                className={inputClass}
              />
            </Field>
          </div>
          <Field label={tx("Примечание", "Notiz")}>
            <Input
              value={draft.note ?? ""}
              onChange={(e) => set({ note: blankToNull(e.target.value) })}
              className={inputClass}
            />
          </Field>
          <ProviderDoctorFields
            value={draft}
            providers={providers}
            allDoctors={allDoctors}
            tx={tx}
            onChange={(attr) => set(attr as Partial<ClinicalProcedure>)}
          />
        </div>
      )}
    />
  );
}

export function PatientVerlaufSection({
  patientId,
  verlauf,
  providers,
  allDoctors,
  canManage,
  lang,
  tx,
  onVerlaufChange,
  onReload,
}: {
  patientId: string;
  verlauf: ClinicalVerlaufEntry[];
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  canManage: boolean;
  lang: "de" | "ru";
  tx: Bilingual;
  onVerlaufChange: (next: ClinicalVerlaufEntry[]) => void;
  onReload: () => void;
}) {
  const verlaufAttributionRow = (item: ClinicalVerlaufEntry) => {
    const hasDoctor = Boolean(item.doctor_id || item.doctor_name || item.doctor_title || item.doctor_fachbereich);
    const label = hasDoctor ? attributionLabel(item, lang) : null;
    if (label) {
      return (
        <p className="mt-0.5 min-w-0 max-w-full break-words text-[11px] text-foreground">
          {tx("Назначил", "Verordnet von")}: {label}
        </p>
      );
    }
    return item.provider_name ? (
      <p className="mt-0.5 min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
        {tx("Провайдер", "Anbieter")}: {item.provider_name}
      </p>
    ) : null;
  };

  return (
    <ClinicalSection<ClinicalVerlaufEntry>
      icon={Activity}
      title={tx("Течение", "Verlauf")}
      sectionClassName="bg-card"
      rowClassName="border-border/40 bg-card"
      items={verlauf}
      blank={blankVerlaufEntry}
      isValid={(item) => item.note.trim() !== ""}
      canManage={canManage}
      tx={tx}
      onSave={async (next) => {
        await savePatientVerlauf(patientId, next);
        try {
          const clinical = await fetchPatientClinical(patientId);
          let serverVerlauf: ClinicalVerlaufEntry[] = [];
          if (clinical.verlauf) {
            serverVerlauf = clinical.verlauf;
          }
          const saved = mergeVerlaufDoctorAttribution(serverVerlauf, next);
          onVerlaufChange(saved);
          return saved;
        } catch {
          onVerlaufChange(next);
          onReload();
          return next;
        }
      }}
      rowView={(item) => (
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {item.occurred_on ? (
              <span className="rounded-full border border-sky-300 bg-sky-50 px-2 py-0.5 text-[10px] font-semibold text-sky-700">
                {item.occurred_on}
              </span>
            ) : null}
          </div>
          <p className="min-w-0 max-w-full whitespace-pre-line break-words text-sm text-foreground">
            {item.note}
          </p>
          <ClinicalRecordSource item={item} tx={tx} />
          {verlaufAttributionRow(item)}
        </div>
      )}
      form={(draft, set) => (
        <div className="space-y-2">
          <div className="grid gap-2 md:grid-cols-2">
            <Field label={tx("Дата", "Datum")}>
              <Input
                type="date"
                value={draft.occurred_on ?? ""}
                onChange={(e) => set({ occurred_on: blankToNull(e.target.value) })}
                className={inputClass}
              />
            </Field>
          </div>
          <ProviderDoctorFields
            value={draft}
            providers={providers}
            allDoctors={allDoctors}
            tx={tx}
            onChange={(attr) => set(attr as Partial<ClinicalVerlaufEntry>)}
          />
          <Field label={tx("Заметки", "Notizen")}>
            <textarea
              value={draft.note}
              onChange={(e) => set({ note: e.target.value })}
              className={cn(inputClass, "h-28 py-2")}
            />
          </Field>
        </div>
      )}
    />
  );
}
