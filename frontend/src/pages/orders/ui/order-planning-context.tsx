import { useEffect, useState, type ReactNode } from "react";
import { CalendarDays, ChevronDown, Stethoscope } from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";
import { HeadingMarker } from "@/components/ui/section-heading";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import {
  caveNoteLines,
  fetchPatientClinical,
  type PatientClinicalProfile,
} from "@/pages/patients/data/patient-clinical";

const OPEN_KEY = "gmed.order.planningMedicalOpen";

/**
 * What staff keep in view while they plan an order (owner 2026-11-30): the
 * programme period stays pinned at the top, the patient's medical data is a
 * collapsible read-only card. A role without access to the medical record
 * gets no card (the server refuses the read).
 */
export function OrderPlanningContext({
  patientId,
  dateFrom,
  dateTo,
  lang,
}: {
  patientId: string | null;
  dateFrom?: string | null;
  dateTo?: string | null;
  lang: Lang;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [open, setOpen] = useState(() => {
    try { return window.localStorage.getItem(OPEN_KEY) !== "0"; } catch { return true; }
  });
  useEffect(() => {
    try { window.localStorage.setItem(OPEN_KEY, open ? "1" : "0"); } catch { /* per-viewer convenience only */ }
  }, [open]);
  const [clinical, setClinical] = useState<{ patientId: string; profile: PatientClinicalProfile | null } | null>(null);
  useEffect(() => {
    if (!patientId) return;
    let cancelled = false;
    fetchPatientClinical(patientId)
      .then((profile) => { if (!cancelled) setClinical({ patientId, profile }); })
      .catch(() => { if (!cancelled) setClinical({ patientId, profile: null }); });
    return () => { cancelled = true; };
  }, [patientId]);
  const profile = clinical?.patientId === patientId ? clinical.profile : null;

  const period = dateFrom || dateTo
    ? `${dateFrom ? formatAppDate(dateFrom) : "—"} – ${dateTo ? formatAppDate(dateTo) : "—"}`
    : tx("не задан", "nicht festgelegt");

  const diagnoses = profile?.diagnoses ?? [];
  const caves = [...(profile?.cave ?? []).map((item) => item.label), ...caveNoteLines(profile?.cave_note)];
  const allergies = profile?.allergien ?? [];
  const medications = profile?.medications ?? [];
  const anamnesis = profile?.narrative?.anamnese_aktuelle?.trim() ?? "";

  return (
    <div className="space-y-2" data-testid="order-planning-context">
      <div
        className="sticky top-0 z-20 flex flex-wrap items-center gap-2 rounded-xl border border-border bg-card px-3 py-2 shadow-sm"
        data-testid="order-planning-period"
      >
        <CalendarDays aria-hidden="true" className="size-4 shrink-0" />
        <span className="text-sm font-semibold">{tx("Период программы", "Programmzeitraum")}</span>
        <HeadingMarker />
        <span className="font-mono text-sm tabular-nums">{period}</span>
      </div>

      {profile ? (
        <details
          open={open}
          onToggle={(event) => setOpen(event.currentTarget.open)}
          className="group/order-medical rounded-xl border border-border bg-card"
          data-testid="order-planning-medical"
        >
          <summary className="flex cursor-pointer list-none flex-wrap items-center gap-x-2 gap-y-1 px-3 py-2.5 text-sm font-semibold [&::-webkit-details-marker]:hidden">
            <ChevronDown aria-hidden="true" className="size-4 shrink-0 transition-transform group-open/order-medical:rotate-180" />
            <Stethoscope aria-hidden="true" className="size-4 shrink-0" />
            <span>{tx("Медицинские данные", "Medizinische Angaben")}</span>
            <HeadingMarker />
            <span className="ml-auto text-xs font-normal text-muted-foreground tabular-nums">
              {tx("Диагнозы", "Diagnosen")} {diagnoses.length} · CAVE {caves.length} · {tx("Аллергии", "Allergien")} {allergies.length} · {tx("Медикаменты", "Medikamente")} {medications.length}
            </span>
          </summary>
          <dl className="divide-y divide-border/60 border-t border-border/60 text-sm">
            <Row label={tx("Диагнозы", "Diagnosen")}>
              {diagnoses.length ? diagnoses.map((item, index) => (
                <span key={item.id ?? item.cid ?? index} className="block">
                  {item.label}{item.icd_code ? <span className="ml-1.5 font-mono text-xs text-muted-foreground">{item.icd_code}</span> : null}
                </span>
              )) : <Empty tx={tx} />}
            </Row>
            <Row label="CAVE">
              {caves.length ? (
                <span className="flex flex-wrap gap-1.5">
                  {caves.map((label, index) => <StatusChip key={`${label}-${index}`} tone="error">{label}</StatusChip>)}
                </span>
              ) : <Empty tx={tx} />}
            </Row>
            <Row label={tx("Аллергии", "Allergien")}>
              {allergies.length ? (
                <span className="flex flex-wrap gap-1.5">
                  {allergies.map((item, index) => <StatusChip key={`${item.label}-${index}`} tone="warning">{item.label}</StatusChip>)}
                </span>
              ) : <Empty tx={tx} />}
            </Row>
            <Row label={tx("Медикаменты", "Medikamente")}>
              {medications.length ? medications.map((item, index) => (
                <span key={item.id ?? index} className="block">
                  {[item.handelsname, item.wirkstoff].filter(Boolean).join(" · ") || "—"}
                </span>
              )) : <Empty tx={tx} />}
            </Row>
            <Row label={tx("Актуальный анамнез", "Aktuelle Anamnese")}>
              {anamnesis ? <span className="whitespace-pre-line">{anamnesis}</span> : <Empty tx={tx} />}
            </Row>
          </dl>
        </details>
      ) : null}
    </div>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid gap-1 px-3 py-2 sm:grid-cols-[12rem_minmax(0,1fr)] sm:gap-3">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0">{children}</dd>
    </div>
  );
}

function Empty({ tx }: { tx: (ru: string, de: string) => string }) {
  return <span className="text-muted-foreground">{tx("Нет записей", "Keine Einträge")}</span>;
}
