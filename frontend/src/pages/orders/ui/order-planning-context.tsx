import { useEffect, useState } from "react";
import { withoutNoKnownAllergies } from "@/pages/patients/model/allergy-categories";
import { CalendarDays, ChevronDown, NotebookText, Stethoscope } from "lucide-react";

import { HeadingMarker } from "@/components/ui/section-heading";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import {
  caveNoteLines,
  fetchPatientClinical,
  type PatientClinicalProfile,
} from "@/pages/patients/data/patient-clinical";
import { ColumnTitle, PatientOverviewCard } from "@/pages/patients/ui/sections/patient-overview-card";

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
  const allergies = withoutNoKnownAllergies(profile?.allergien ?? []);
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
          <div className="border-t border-border/60">
            <PatientOverviewCard
              patientId={patientId ?? ""}
              caveNote={profile.cave_note ?? null}
              canViewClinical
              embedded
              footer={anamnesis ? (
                <div className="border-t border-border/60 pt-3">
                  <ColumnTitle icon={NotebookText}>{tx("Актуальный анамнез", "Aktuelle Anamnese")}</ColumnTitle>
                  <p className="whitespace-pre-line text-[13px] leading-snug">{anamnesis}</p>
                </div>
              ) : null}
            />
          </div>
        </details>
      ) : null}
    </div>
  );
}

