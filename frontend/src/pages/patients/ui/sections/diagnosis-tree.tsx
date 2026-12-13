import { doctorNameWithTitle } from "@/lib/doctor-name";
import { diagnosisKindRank } from "@/pages/patients/model/diagnosis-order";
import { useEffect, useMemo, useState, type ReactNode } from "react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect, countryLabel } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { ClipboardList, GitFork, LoaderCircle, Pencil, Plus, Signature, Stethoscope, Trash2, X } from "lucide-react";
import type {
  AllDoctorOption,
  ClinicalDiagnosis,
} from "@/pages/patients/data/patient-clinical";
import { specializationLabelForItem } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary, SpecializationItem } from "@/pages/providers/model/types";

import { ClinicalRecordSource, clinicalNoteWithoutImportLine } from "./clinical-record-source";
import { doctorsForProviderBranch } from "./provider-doctor-selection";

type Bilingual = (ru: string, de: string) => string;

type DiagnosisKind = "main" | "secondary" | "prozedur";

const inputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-[13px] text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";
const childAddActionClass =
  "border border-border/70 bg-transparent text-muted-foreground hover:bg-transparent hover:text-foreground";

/**
 * A working node mirrors `ClinicalDiagnosis` but always carries a stable client
 * id (`cid`) and a client parent reference (`parent_cid`) — the tree is rebuilt
 * from these so newly added nodes (without a server uuid) can still be nested.
 */
type WorkingNode = ClinicalDiagnosis & {
  cid: string;
  parent_cid: string | null;
};

let cidCounter = 0;
function nextCid(): string {
  cidCounter += 1;
  return `new-${cidCounter}`;
}

/**
 * Empty string -> null. Does NOT trim, so spaces stay typeable in controlled
 * inputs (trimming on every keystroke strips the just-typed trailing space).
 * Trimming happens once, on save, via {@link trimDraftStrings}.
 */
function blankToNull(value: string): string | null {
  return value === "" ? null : value;
}

/** Trim every top-level string field at save time (empty -> null). */
function trimDraftStrings<T>(draft: T): T {
  if (!draft || typeof draft !== "object") return draft;
  const out = { ...(draft as Record<string, unknown>) };
  for (const key of Object.keys(out)) {
    const value = out[key];
    if (typeof value === "string") {
      const trimmed = value.trim();
      out[key] = trimmed === "" ? null : trimmed;
    }
  }
  return out as T;
}

/** Allowed child kinds for a given parent kind, per the nesting rules. */
function allowedChildKinds(kind: DiagnosisKind): DiagnosisKind[] {
  switch (kind) {
    case "main":
      return ["secondary", "prozedur"];
    case "secondary":
      return ["prozedur"];
    case "prozedur":
      return ["prozedur"];
    default:
      return [];
  }
}

function kindLabel(kind: DiagnosisKind, tx: Bilingual): string {
  switch (kind) {
    case "main":
      return tx("Основной", "Hauptdiagnose");
    case "secondary":
      return tx("Сопутствующий", "Nebendiagnose");
    case "prozedur":
      return tx("Процедура", "Prozedur");
    default:
      return kind;
  }
}

function kindPillClass(kind: DiagnosisKind): string {
  switch (kind) {
    case "main":
      return "border-sky-300 bg-sky-50 text-sky-700";
    case "secondary":
      return "border-violet-300 bg-violet-50 text-violet-700";
    case "prozedur":
      return "border-emerald-300 bg-emerald-50 text-emerald-700";
    default:
      return "border-border bg-transparent text-muted-foreground";
  }
}

function diagnosisRowClass(): string {
  return "border-border/40 bg-card";
}

function childActionLabel(kind: DiagnosisKind, tx: Bilingual): string {
  switch (kind) {
    case "secondary":
      return tx("Поддиагноз", "Unterdiagnose");
    case "prozedur":
      return tx("Процедура к этому", "Prozedur dazu");
    default:
      return kindLabel(kind, tx);
  }
}

function certaintyLabel(
  certainty: ClinicalDiagnosis["certainty"],
  tx: Bilingual,
): string | null {
  switch (certainty) {
    case "verdacht":
      return "V.a.";
    case "bestaetigt":
      return tx("Подтверждён", "Bestätigt");
    case "zustand_nach":
      return "Z.n.";
    default:
      return null;
  }
}

function certaintyPillClass(certainty: ClinicalDiagnosis["certainty"]): string {
  switch (certainty) {
    case "verdacht":
      return "border-amber-300 bg-amber-50 text-amber-800";
    case "bestaetigt":
      return "border-teal-300 bg-teal-50 text-teal-800";
    default:
      return "border-border bg-transparent text-muted-foreground";
  }
}

function chronifizierungLabel(
  value: ClinicalDiagnosis["chronifizierung"],
  tx: Bilingual,
): string | null {
  switch (value) {
    case "akut":
      return tx("Острый", "Akut");
    case "chronisch":
      return tx("Хронический", "Chronisch");
    case "rezidivierend":
      return tx("Рецидивирующий", "Rezidivierend");
    default:
      return null;
  }
}

/** Certainty prefix shown in front of the label (V.a. / Z.n. / none). */
function certaintyPrefix(certainty: ClinicalDiagnosis["certainty"]): string {
  switch (certainty) {
    case "verdacht":
      return "V.a. ";
    case "zustand_nach":
      return "Z.n. ";
    default:
      return "";
  }
}

function displayLabel(node: WorkingNode): string {
  return `${certaintyPrefix(node.certainty)}${node.label}`.trim();
}

/** Build a working node carrying a blank `ClinicalDiagnosis` of the given kind. */
function blankNode(kind: DiagnosisKind, parentCid: string | null): WorkingNode {
  return {
    cid: nextCid(),
    parent_cid: parentCid,
    id: null,
    parent_id: null,
    kind,
    label: "",
    specialization_ids: [],
    specializations: [],
    certainty: kind === "prozedur" ? null : "bestaetigt",
    chronifizierung: null,
    icd_code: null,
    ops_code: null,
    diagnosed_on: null,
    note: null,
    red_flags: null,
    source_mode: "intern",
    provider_id: null,
    provider_name: null,
    doctor_id: null,
    doctor_name: null,
    doctor_title: null,
    doctor_fachbereich: null,
    external_clinic: null,
    external_doctor: null,
    external_country: null,
    treating_doctor_id: null,
    treating_doctor_name: null,
    treating_doctor_title: null,
    treating_none: false,
  };
}

/** Map server rows and unsaved lead-draft rows into stable working nodes. */
function nodesFromItems(items: ClinicalDiagnosis[]): WorkingNode[] {
  return items.map((item) => ({
    ...item,
    cid: item.id ?? item.cid ?? nextCid(),
    parent_cid: item.parent_id ?? item.parent_cid ?? null,
    id: item.id ?? null,
    parent_id: item.parent_id ?? null,
    specialization_ids: item.specialization_ids ?? [],
    specializations: item.specializations ?? [],
  }));
}

/** Flatten the tree depth-first, parents strictly before their children. */
function flattenDepthFirst(nodes: WorkingNode[]): ClinicalDiagnosis[] {
  const childrenByParent = new Map<string | null, WorkingNode[]>();
  for (const node of nodes) {
    const list = childrenByParent.get(node.parent_cid) ?? [];
    list.push(node);
    childrenByParent.set(node.parent_cid, list);
  }

  const ordered: ClinicalDiagnosis[] = [];
  const visit = (parentCid: string | null) => {
    for (const node of childrenByParent.get(parentCid) ?? []) {
      // The contract's ClinicalDiagnosis carries cid/parent_cid, so each working
      // node is wire-ready as-is; the backend maps cid -> uuid on save.
      ordered.push(node);
      visit(node.cid);
    }
  };
  visit(null);
  return ordered;
}

/** Collect a node and all of its descendants (used by delete). */
function descendantCids(nodes: WorkingNode[], rootCid: string): Set<string> {
  const childrenByParent = new Map<string | null, WorkingNode[]>();
  for (const node of nodes) {
    const list = childrenByParent.get(node.parent_cid) ?? [];
    list.push(node);
    childrenByParent.set(node.parent_cid, list);
  }
  const collected = new Set<string>([rootCid]);
  const visit = (cid: string) => {
    for (const child of childrenByParent.get(cid) ?? []) {
      collected.add(child.cid);
      visit(child.cid);
    }
  };
  visit(rootCid);
  return collected;
}

// A label that wraps its control, so the visible caption is also the control's
// accessible name (implicit association — no id juggling).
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
      <span className="mb-1.5 block text-[11.5px] font-medium leading-snug text-muted-foreground">
        {label}
        {required ? <span aria-hidden="true" className="ml-0.5 text-destructive">*</span> : null}
      </span>
      {children}
    </label>
  );
}

/** Provider-scoped doctor attribution (mirrors ProviderDoctorFields in the clinical tab). */
function ProviderDoctorFields({
  draft,
  providers,
  allDoctors,
  onChange,
  tx,
}: {
  draft: WorkingNode;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  onChange: (patch: Partial<WorkingNode>) => void;
  tx: Bilingual;
}) {
  const doctors = doctorsForProviderBranch(providers, allDoctors, draft.provider_id);

  return (
    <div className="grid gap-2 md:grid-cols-2">
      <Field label={tx("Провайдер", "Anbieter")}>
        <NativeComboboxSelect
          value={draft.provider_id ?? ""}
          aria-label={tx("Провайдер", "Anbieter")}
          className={inputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            const name = providers.find((p) => p.id === id)?.name ?? null;
            onChange({
              provider_id: id,
              provider_name: name,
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
          value={draft.doctor_id ?? ""}
          disabled={!draft.provider_id}
          aria-label={tx("Врач", "Arzt")}
          className={inputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            const doctor = doctors.find((d) => d.id === id);
            // The chosen provider stays as chosen; the list is only filtered to its branch.
            onChange({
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

/** Read-only "Verordnet von" attribution line for a node row. */
function attributionLine(node: WorkingNode, lang: string): string | null {
  if (node.source_mode === "extern") {
    const country = countryLabel(node.external_country, lang);
    const parts = [node.external_doctor, node.external_clinic, country || null].filter(Boolean);
    return parts.length > 0 ? parts.join(" · ") : null;
  }
  const doctor = doctorNameWithTitle(node.doctor_title, node.doctor_name).trim();
  const parts = [doctor || null, node.provider_name].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : null;
}

type EditingState = { mode: "add" | "edit"; draft: WorkingNode };

function DiagnosisSpecializationsField({
  draft,
  options,
  lang,
  tx,
  set,
}: {
  draft: WorkingNode;
  options: SpecializationItem[];
  lang: string;
  tx: Bilingual;
  set: (patch: Partial<WorkingNode>) => void;
}) {
  const labelLang = lang === "de" ? "de" : "ru";
  const selectedIds = draft.specialization_ids ?? [];
  const selectedItems = draft.specializations ?? [];
  const availableItems = useMemo(() => {
    const byId = new Map<string, SpecializationItem>();
    for (const item of [...options, ...selectedItems]) byId.set(item.id, item);
    return Array.from(byId.values());
  }, [options, selectedItems]);

  function addSpecialization(id: string) {
    if (!id || selectedIds.includes(id)) return;
    const selected = availableItems.find((item) => item.id === id);
    if (!selected) return;
    set({
      specialization_ids: [...selectedIds, id],
      specializations: [...selectedItems, selected],
    });
  }

  function removeSpecialization(id: string) {
    set({
      specialization_ids: selectedIds.filter((value) => value !== id),
      specializations: selectedItems.filter((item) => item.id !== id),
    });
  }

  return (
    <Field label={tx("Специализации", "Spezialisierungen")}>
      <div className="space-y-2">
        <NativeComboboxSelect
          value=""
          aria-label={tx("Добавить специализацию", "Spezialisierung hinzufügen")}
          className={inputClass}
          onChange={(event) => addSpecialization(event.target.value)}
        >
          <option value="">
            {tx("Добавить специализацию…", "Spezialisierung hinzufügen…")}
          </option>
          {availableItems.map((item) => (
            <option key={item.id} value={item.id} disabled={selectedIds.includes(item.id)}>
              {specializationLabelForItem(item, labelLang)}
            </option>
          ))}
        </NativeComboboxSelect>
        {selectedIds.length > 0 ? (
          <div className="flex flex-wrap gap-1.5">
            {selectedIds.map((id) => {
              const item = availableItems.find((candidate) => candidate.id === id);
              if (!item) return null;
              return (
                <Badge
                  key={id}
                  variant="outline"
                  className="gap-1 border-amber-300 bg-amber-50 py-1 pr-1 font-semibold text-amber-700"
                >
                  {specializationLabelForItem(item, labelLang)}
                  <button
                    type="button"
                    className="rounded p-0.5 hover:bg-foreground/10"
                    aria-label={`${tx("Удалить", "Entfernen")}: ${specializationLabelForItem(item, labelLang)}`}
                    onClick={() => removeSpecialization(id)}
                  >
                    <X className="size-3" />
                  </button>
                </Badge>
              );
            })}
          </div>
        ) : (
          <p className="px-1 text-xs text-muted-foreground">
            {tx("Специализации не выбраны", "Keine Spezialisierungen ausgewählt")}
          </p>
        )}
      </div>
    </Field>
  );
}

function DiagnosisRow({
  node,
  depth,
  childrenByParent,
  canManage,
  lang,
  tx,
  onAddChild,
  onEdit,
  onDelete,
}: {
  node: WorkingNode;
  depth: number;
  childrenByParent: Map<string | null, WorkingNode[]>;
  canManage: boolean;
  lang: string;
  tx: Bilingual;
  onAddChild: (parent: WorkingNode, kind: DiagnosisKind) => void;
  onEdit: (node: WorkingNode) => void;
  onDelete: (node: WorkingNode) => void;
}) {
  const children = childrenByParent.get(node.cid) ?? [];
  const chron = chronifizierungLabel(node.chronifizierung, tx);
  const confirmed = node.kind === "prozedur" || node.certainty !== "bestaetigt"
    ? null
    : certaintyLabel(node.certainty, tx);
  const attribution = attributionLine(node, lang);
  const childKinds = allowedChildKinds(node.kind);
  const code = node.kind === "prozedur" ? node.ops_code : node.icd_code;

  return (
    <div className="relative">
      {depth > 0 ? (
        <span
          aria-hidden="true"
          className="absolute -left-4 top-5 h-px w-4 bg-border/70"
        />
      ) : null}
      <div
        className={cn(
          "grid grid-cols-1 items-start gap-3 rounded-lg border px-3 py-2 lg:grid-cols-[minmax(0,1fr)_minmax(8rem,max-content)_auto]",
          diagnosisRowClass(),
        )}
      >
        <div className="min-w-0 space-y-1">
          <div className="min-w-0">
            <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 gap-y-0.5">
              {node.certainty === "verdacht" ? (
                <span className="shrink-0 text-sm font-medium text-amber-700">V.a.</span>
              ) : null}
              {node.certainty === "zustand_nach" ? (
                <span className="shrink-0 text-sm font-medium text-foreground">Z.n.</span>
              ) : null}
              <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">
                {node.label}
              </span>
              {code ? (
                <span className="min-w-0 max-w-full break-words font-mono text-[11px] text-muted-foreground">
                  ({code})
                </span>
              ) : null}
            </div>
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
            <span
              className={cn("rounded-full border px-2 py-0.5 text-[10px] font-medium", kindPillClass(node.kind))}
            >
              {kindLabel(node.kind, tx)}
            </span>
            {confirmed ? (
              <span
                className={cn(
                  "rounded-full border px-2 py-0.5 text-[10px] font-medium",
                  certaintyPillClass(node.certainty),
                )}
              >
                {confirmed}
              </span>
            ) : null}
            {chron ? (
              <span className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
                {chron}
              </span>
            ) : null}
            {node.diagnosed_on ? (
              <span className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
                {formatAppDate(node.diagnosed_on) || node.diagnosed_on}
              </span>
            ) : null}
          </div>
          {clinicalNoteWithoutImportLine(node.note, node) ? (
            <p className="min-w-0 max-w-full whitespace-pre-line break-words text-[11px] text-muted-foreground">
              {clinicalNoteWithoutImportLine(node.note, node)}
              {node.note_visible_to_patient ? (
                <span className="ml-1.5 text-[10px] font-medium">
                  · {tx("видно пациенту", "für Patienten sichtbar")}
                </span>
              ) : null}
            </p>
          ) : null}
          {node.red_flags ? (
            <p className="min-w-0 max-w-full break-words rounded-md border border-rose-200 bg-rose-50 px-2 py-1 text-[11px] text-rose-800">
              <span className="font-semibold">
                {tx("Тревожные признаки", "Warnzeichen")}:
              </span>{" "}
              {node.red_flags}
            </p>
          ) : null}
          {attribution ? (
            <p className="mt-0.5 min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
              {tx("Назначил", "Verordnet von")}: {attribution}
            </p>
          ) : null}
          <ClinicalRecordSource item={node} tx={tx} />
        </div>
        {(node.specializations ?? []).length > 0 ? (
          <div
            className="flex min-w-0 flex-col items-start gap-1 lg:pt-0.5"
            data-slot="diagnosis-specializations"
          >
            {(node.specializations ?? []).map((specialization) => (
              <span
                key={specialization.id}
                className="inline-flex max-w-full rounded-full border border-amber-300 bg-amber-50 px-2 py-0.5 text-[10px] font-semibold leading-tight text-amber-700"
              >
                {specializationLabelForItem(specialization, lang === "de" ? "de" : "ru")}
              </span>
            ))}
          </div>
        ) : (
          <div aria-hidden="true" className="hidden lg:block" />
        )}
        {canManage ? (
          <div className="flex shrink-0 flex-wrap items-center justify-end gap-1">
            {childKinds.map((childKind) => (
              <Button
                key={childKind}
                type="button"
                size="sm"
                variant="ghost"
                className={cn("h-7 rounded-md px-2 text-[11px]", childAddActionClass)}
                title={`${childActionLabel(childKind, tx)} ${tx("под", "unter")}: ${displayLabel(node)}`}
                onClick={() => onAddChild(node, childKind)}
              >
                <Plus className="size-3.5" />
                {childActionLabel(childKind, tx)}
              </Button>
            ))}
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              className="size-7 rounded-md p-0"
              aria-label={tx("Редактировать", "Bearbeiten")}
              title={tx("Редактировать", "Bearbeiten")}
              onClick={() => onEdit(node)}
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
              onClick={() => onDelete(node)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        ) : null}
      </div>
      {children.length > 0 ? (
        <div className="relative mt-2 ml-4 space-y-2 border-l border-border/70 pl-4">
          {children.map((child) => (
            <DiagnosisRow
              key={child.cid}
              node={child}
              depth={depth + 1}
              childrenByParent={childrenByParent}
              canManage={canManage}
              lang={lang}
              tx={tx}
              onAddChild={onAddChild}
              onEdit={onEdit}
              onDelete={onDelete}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}

function DiagnosisForm({
  draft,
  nodes,
  providers,
  allDoctors,
  specializations,
  lang,
  tx,
  parentLabel,
  set,
}: {
  draft: WorkingNode;
  nodes: WorkingNode[];
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  specializations: SpecializationItem[];
  lang: string;
  tx: Bilingual;
  parentLabel: string | null;
  set: (patch: Partial<WorkingNode>) => void;
}) {
  const isDiagnosis = draft.kind === "main" || draft.kind === "secondary";
  const mainParentOptions = nodes.filter(
    (node) => node.kind === "main" && node.cid !== draft.cid,
  );
  const selectedMainParentCid =
    draft.parent_cid && mainParentOptions.some((node) => node.cid === draft.parent_cid)
      ? draft.parent_cid
      : "";

  function setDiagnosisKind(kind: Extract<DiagnosisKind, "main" | "secondary">) {
    if (kind === "main") {
      set({ kind, parent_cid: null, parent_id: null });
      return;
    }
    const nextParentCid =
      selectedMainParentCid || (mainParentOptions.length === 1 ? mainParentOptions[0].cid : null);
    set({ kind, parent_cid: nextParentCid, parent_id: null });
  }

  return (
    <div className="space-y-3">
      {parentLabel ? (
        <StatusChip tone="warning" className="w-full rounded-xl px-3 py-2">
          {tx("Запись будет вложена под", "Eintrag wird untergeordnet zu")}:{" "}
          <span className="font-medium">{parentLabel}</span>
        </StatusChip>
      ) : null}

      <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
        <AdminSectionTitle icon={ClipboardList}>{tx("Общие сведения", "Allgemeine Angaben")}</AdminSectionTitle>
      {isDiagnosis ? (
        <div className="space-y-2.5">
          <span className="block text-[11.5px] font-medium leading-tight text-muted-foreground">
            {tx("Тип диагноза", "Diagnosetyp")}
          </span>
          <div role="radiogroup" aria-label={tx("Тип диагноза", "Diagnosetyp")} className="grid gap-2 sm:grid-cols-2">
            <label
              className={cn(
                "flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-[13px] transition-colors",
                draft.kind === "main"
                  ? "border-[var(--brand)] bg-[var(--brand)]/5 text-foreground"
                  : "border-border/60 bg-field text-muted-foreground hover:text-foreground",
              )}
            >
              <input
                type="radio"
                name={`diagnosis-kind-${draft.cid}`}
                className="size-3.5 shrink-0 accent-[var(--brand)]"
                checked={draft.kind === "main"}
                onChange={() => setDiagnosisKind("main")}
              />
              {tx("Основной", "Hauptdiagnose")}
            </label>
            <label
              className={cn(
                "flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-[13px] transition-colors",
                draft.kind === "secondary"
                  ? "border-[var(--brand)] bg-[var(--brand)]/5 text-foreground"
                  : "border-border/60 bg-field text-muted-foreground hover:text-foreground",
              )}
            >
              <input
                type="radio"
                name={`diagnosis-kind-${draft.cid}`}
                className="size-3.5 shrink-0 accent-[var(--brand)]"
                checked={draft.kind === "secondary"}
                onChange={() => setDiagnosisKind("secondary")}
              />
              {tx("Сопутствующий", "Nebendiagnose")}
            </label>
          </div>
          {draft.kind === "secondary" ? (
            <Field label={tx("Под основным диагнозом", "Unter Hauptdiagnose")}>
              <NativeComboboxSelect
                value={selectedMainParentCid}
                aria-label={tx("Под основным диагнозом", "Unter Hauptdiagnose")}
                className={inputClass}
                onChange={(event) => set({ parent_cid: event.target.value || null, parent_id: null })}
              >
                <option value="">{tx("Без привязки", "Ohne Zuordnung")}</option>
                {mainParentOptions.map((node) => (
                  <option key={node.cid} value={node.cid}>
                    {displayLabel(node)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
          ) : null}
        </div>
      ) : null}

      <Field required label={tx("Диагноз", "Diagnose")}>
        <Input
          required
          value={draft.label}
          onChange={(e) => set({ label: e.target.value })}
          className={inputClass}
          placeholder={
            draft.kind === "prozedur"
              ? tx("напр. Appendektomie", "z. B. Appendektomie")
              : tx("напр. Akute Appendizitis", "z. B. Akute Appendizitis")
          }
        />
      </Field>

      {isDiagnosis ? (
        <DiagnosisSpecializationsField
          draft={draft}
          options={specializations}
          lang={lang}
          tx={tx}
          set={set}
        />
      ) : null}

      {isDiagnosis ? (
        <div className="grid gap-2 md:grid-cols-2">
          <Field label={tx("Достоверность", "Sicherheit")}>
            <NativeComboboxSelect
              value={draft.certainty ?? ""}
              aria-label={tx("Достоверность", "Sicherheit")}
              className={inputClass}
              onChange={(e) =>
                set({ certainty: (e.target.value || null) as ClinicalDiagnosis["certainty"] })
              }
            >
              <option value="verdacht">V.a. ({tx("подозрение", "Verdacht")})</option>
              <option value="bestaetigt">{tx("Подтверждён", "Bestätigt")}</option>
              <option value="zustand_nach">Z.n. ({tx("состояние после", "Zustand nach")})</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={tx("Хронификация", "Chronifizierung")}>
            <NativeComboboxSelect
              value={draft.chronifizierung ?? ""}
              aria-label={tx("Хронификация", "Chronifizierung")}
              className={inputClass}
              onChange={(e) =>
                set({
                  chronifizierung: (e.target.value || null) as ClinicalDiagnosis["chronifizierung"],
                })
              }
            >
              <option value="">—</option>
              <option value="akut">{tx("Острый", "Akut")}</option>
              <option value="chronisch">{tx("Хронический", "Chronisch")}</option>
              <option value="rezidivierend">{tx("Рецидивирующий", "Rezidivierend")}</option>
            </NativeComboboxSelect>
          </Field>
        </div>
      ) : null}

      <div className="grid gap-2 md:grid-cols-2">
        {isDiagnosis ? (
          <Field label="ICD-10">
            <Input
              value={draft.icd_code ?? ""}
              onChange={(e) => set({ icd_code: blankToNull(e.target.value) })}
              className={inputClass}
              placeholder="K35.8"
            />
          </Field>
        ) : null}
        {draft.kind === "prozedur" ? (
          <Field label="OPS">
            <Input
              value={draft.ops_code ?? ""}
              onChange={(e) => set({ ops_code: blankToNull(e.target.value) })}
              className={inputClass}
              placeholder="5-470.10"
            />
          </Field>
        ) : null}
        <Field label={tx("Дата", "Datum")}>
          <Input
            type="date"
            value={draft.diagnosed_on ?? ""}
            onChange={(e) => set({ diagnosed_on: blankToNull(e.target.value) })}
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
      <label className="flex cursor-pointer items-center gap-2 text-[13px] text-foreground">
        <input
          type="checkbox"
          data-testid="diagnosis-note-visible-to-patient"
          className="size-3.5 rounded border-border accent-[var(--brand)]"
          checked={Boolean(draft.note_visible_to_patient)}
          onChange={(e) => set({ note_visible_to_patient: e.target.checked })}
        />
        {tx("Примечание видно пациенту", "Notiz für Patienten sichtbar")}
      </label>

      {isDiagnosis ? (
        <Field label={tx("Тревожные признаки", "Warnzeichen")}>
          <textarea
            value={draft.red_flags ?? ""}
            onChange={(e) => set({ red_flags: blankToNull(e.target.value) })}
            className={cn(inputClass, "h-20 resize-y py-2")}
            placeholder={tx(
              "Тревожные признаки и особые риски",
              "Warnzeichen und besondere Risiken",
            )}
          />
        </Field>
      ) : null}
      </section>

      {isDiagnosis ? (
        <div className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
          <AdminSectionTitle icon={Stethoscope}>
            {tx("Лечащий врач", "Behandelnder Arzt")}
          </AdminSectionTitle>
          <label className="flex cursor-pointer items-center gap-2 text-[13px] text-foreground">
            <input
              type="checkbox"
              className="size-3.5 rounded border-border accent-[var(--brand)]"
              checked={draft.treating_none}
              onChange={(e) =>
                set(
                  e.target.checked
                    ? {
                        treating_none: true,
                        treating_doctor_id: null,
                        treating_doctor_name: null,
                        treating_doctor_title: null,
                      }
                    : { treating_none: false },
                )
              }
            />
            {tx("Лечение не у нас", "keine Behandlung hier")}
          </label>
          {!draft.treating_none ? (
            <Field label={tx("Лечащий врач", "Behandelnder Arzt")}>
              <NativeComboboxSelect
                value={draft.treating_doctor_id ?? ""}
                aria-label={tx("Лечащий врач", "Behandelnder Arzt")}
                className={inputClass}
                onChange={(e) => {
                  const id = e.target.value || null;
                  const doctor = allDoctors.find((d) => d.id === id);
                  set({
                    treating_doctor_id: id,
                    treating_doctor_name: doctor?.name ?? null,
                    treating_doctor_title: doctor?.title ?? null,
                  });
                }}
              >
                <option value="">—</option>
                {allDoctors.map((doctor) => (
                  <option key={doctor.id} value={doctor.id}>
                    {[
                      doctorNameWithTitle(doctor.title, doctor.name),
                      doctor.provider_name,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
          ) : null}
        </div>
      ) : null}

      <div className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
        <AdminSectionTitle icon={Signature}>
          {tx("Кто поставил/провёл", "Wer gestellt/durchgeführt")}
        </AdminSectionTitle>
        <label className="flex cursor-pointer items-center gap-2 text-[13px] text-foreground">
          <input
            type="checkbox"
            className="size-3.5 rounded border-border accent-[var(--brand)]"
            checked={draft.source_mode === "intern"}
            onChange={(e) =>
              set(
                e.target.checked
                  ? {
                      source_mode: "intern",
                      external_clinic: null,
                      external_doctor: null,
                      external_country: null,
                    }
                  : {
                      source_mode: "extern",
                      provider_id: null,
                      provider_name: null,
                      doctor_id: null,
                      doctor_name: null,
                      doctor_title: null,
                      doctor_fachbereich: null,
                    },
              )
            }
          />
          {tx("Из нашей базы", "Aus unserer Basis")}
        </label>
        {draft.source_mode === "intern" ? (
          <ProviderDoctorFields draft={draft} providers={providers} allDoctors={allDoctors} tx={tx} onChange={set} />
        ) : (
          <div className="space-y-2">
            <div className="grid gap-2 md:grid-cols-2">
              <Field label={tx("Клиника", "Klinik")}>
                <Input
                  value={draft.external_clinic ?? ""}
                  onChange={(e) => set({ external_clinic: blankToNull(e.target.value) })}
                  className={inputClass}
                />
              </Field>
              <Field label={tx("Врач", "Arzt")}>
                <Input
                  value={draft.external_doctor ?? ""}
                  onChange={(e) => set({ external_doctor: blankToNull(e.target.value) })}
                  className={inputClass}
                />
              </Field>
            </div>
            <Field required label={tx("Страна", "Land")}>
              <CountrySelect
                value={draft.external_country}
                lang={lang}
                aria-label={tx("Страна", "Land")}
                className={inputClass}
                onChange={(code) => set({ external_country: code })}
              />
            </Field>
          </div>
        )}
      </div>
    </div>
  );
}

export function DiagnosisTreeSection({
  items,
  providers,
  allDoctors,
  specializations = [],
  canManage,
  lang,
  onSave,
  className,
}: {
  items: ClinicalDiagnosis[];
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  specializations?: SpecializationItem[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalDiagnosis[]) => Promise<unknown>;
  className?: string;
}) {
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);

  const [nodes, setNodes] = useState<WorkingNode[]>(() => nodesFromItems(items));
  const [editing, setEditing] = useState<EditingState | null>(null);
  const [busy, setBusy] = useState(false);

  // Re-derive from props when they change, but never mid-edit: a realtime
  // refresh landing while the sheet is open would otherwise swap the baseline.
  useEffect(() => {
    if (!editing) setNodes(nodesFromItems(items));
  }, [items, editing]);

  const childrenByParent = useMemo(() => {
    const map = new Map<string | null, WorkingNode[]>();
    for (const node of nodes) {
      const list = map.get(node.parent_cid) ?? [];
      list.push(node);
      map.set(node.parent_cid, list);
    }
    // Main diagnoses first, secondary ones below (owner 2026-12-13); the
    // entered order stays within each kind.
    for (const list of map.values()) list.sort((a, b) => diagnosisKindRank(a.kind) - diagnosisKindRank(b.kind));
    return map;
  }, [nodes]);

  const roots = childrenByParent.get(null) ?? [];

  const set = (patch: Partial<WorkingNode>) =>
    setEditing((current) => (current ? { ...current, draft: { ...current.draft, ...patch } } : current));

  function openAddRoot(kind: Extract<DiagnosisKind, "main" | "secondary">) {
    const mainRoots = roots.filter((node) => node.kind === "main");
    const parentCid = kind === "secondary" && mainRoots.length === 1 ? mainRoots[0].cid : null;
    setEditing({ mode: "add", draft: blankNode(kind, parentCid) });
  }

  function openAddChild(parent: WorkingNode, kind: DiagnosisKind) {
    setEditing({ mode: "add", draft: blankNode(kind, parent.cid) });
  }

  function openEdit(node: WorkingNode) {
    setEditing({ mode: "edit", draft: { ...node } });
  }

  async function persist(next: WorkingNode[]) {
    setBusy(true);
    try {
      const flat = flattenDepthFirst(next);
      await onSave(flat);
      setNodes(next);
      setEditing(null);
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"),
      );
    } finally {
      setBusy(false);
    }
  }

  function deleteNode(node: WorkingNode) {
    const toRemove = descendantCids(nodes, node.cid);
    void persist(nodes.filter((n) => !toRemove.has(n.cid)));
  }

  function submitDraft() {
    if (!editing) return;
    const draft = trimDraftStrings(editing.draft);
    if (draft.label.trim() === "") return;
    if (draft.source_mode === "extern" && !draft.external_country) return;

    const exists = nodes.some((n) => n.cid === draft.cid);
    const next = exists
      ? nodes.map((n) => (n.cid === draft.cid ? draft : n))
      : [...nodes, draft];
    void persist(next);
  }

  const canSave = editing
    ? editing.draft.label.trim() !== "" &&
      (editing.draft.source_mode !== "extern" || Boolean(editing.draft.external_country))
    : false;
  const editingParent =
    editing?.draft.parent_cid != null
      ? nodes.find((node) => node.cid === editing.draft.parent_cid) ?? null
      : null;
  const editingParentLabel = editingParent ? displayLabel(editingParent) : null;

  return (
    <section className={cn("rounded-xl border border-border/70 bg-card", className)}>
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-3 py-2">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={GitFork}>{tx("Диагнозы", "Diagnosen")}</SectionHeading></h3>
        </div>
        {canManage ? (
          <div className="flex flex-wrap items-center justify-end gap-2">
            <Button
              type="button"
              size="sm"
              variant="default"
              className="rounded-lg"
              onClick={() => openAddRoot("main")}
            >
              <Plus className="size-3.5" />
              {tx("Добавить основной", "Hauptdiagnose hinzufügen")}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="default"
              className="rounded-lg"
              onClick={() => openAddRoot("secondary")}
            >
              <Plus className="size-3.5" />
              {tx("Добавить сопутствующий", "Nebendiagnose hinzufügen")}
            </Button>
          </div>
        ) : null}
      </header>

      <div className="space-y-2 p-3">
        {roots.length === 0 ? (
          <p className="px-1 py-2 text-center text-xs text-muted-foreground">
            {tx("Пока нет диагнозов", "Noch keine Diagnosen")}
          </p>
        ) : (
          roots.map((node) => (
            <DiagnosisRow
              key={node.cid}
              node={node}
              depth={0}
              childrenByParent={childrenByParent}
              canManage={canManage}
              lang={lang}
              tx={tx}
              onAddChild={openAddChild}
              onEdit={openEdit}
              onDelete={deleteNode}
            />
          ))
        )}

        <Dialog
          open={Boolean(editing)}
          onOpenChange={(open) => {
            if (!open) setEditing(null);
          }}
        >
          <DialogContent overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]" className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0" data-testid="diagnosis-editor-dialog">
            <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
              <DialogTitle className="text-[15px] font-semibold">
                <SectionHeading icon={GitFork}>{editing?.mode === "add"
                  ? editingParentLabel
                    ? `${tx("Добавить вложенный", "Untergeordnet hinzufügen")}: ${editing ? kindLabel(editing.draft.kind, tx) : ""}`
                    : `${tx("Добавить", "Hinzufügen")}: ${editing ? kindLabel(editing.draft.kind, tx) : ""}`
                  : `${tx("Редактировать", "Bearbeiten")}: ${editing ? kindLabel(editing.draft.kind, tx) : ""}`}</SectionHeading>
              </DialogTitle>
            </DialogHeader>
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
              {editing ? (
                <DiagnosisForm
                  draft={editing.draft}
                  nodes={nodes}
                  providers={providers}
                  allDoctors={allDoctors}
                  specializations={specializations}
                  lang={lang}
                  tx={tx}
                  parentLabel={editingParentLabel}
                  set={set}
                />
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
                disabled={busy || !canSave}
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
