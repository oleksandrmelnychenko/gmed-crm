import type { ReactNode } from "react";
import { CalendarDays, CircleAlert, MapPin, Pencil, Video } from "lucide-react";

import { tokens } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { videoCallTexts } from "@/lib/video-call/texts";
import {
  isMultiDayAppointment,
  multiDayAppointmentLabel,
} from "@/pages/appointments/model/appointment-span";
import { doctorLabel, useAppointmentLabels } from "@/pages/appointments/model/labels";
import type {
  AppointmentDetail,
  AppointmentFormState,
  DoctorOption,
  InterpreterOption,
  ProviderSummary,
  StaffOption,
} from "@/pages/appointments/model/types";

function EditOverviewLine({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) {
  return (
    <div className="flex items-center gap-3 rounded-lg py-2">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 bg-border/70" />
      <span className="max-w-[48%] text-right text-sm font-semibold leading-tight text-foreground">
        {value}
      </span>
    </div>
  );
}

export function EditAppointmentSummaryCard({
  detail,
  form,
  providers,
  doctors,
  staff,
  interpreters,
  editLocked,
  onOpenSheet,
}: {
  detail: AppointmentDetail;
  form: AppointmentFormState;
  providers: ProviderSummary[];
  doctors: DoctorOption[];
  staff: StaffOption[];
  interpreters: InterpreterOption[];
  editLocked: boolean;
  onOpenSheet: () => void;
}) {
  const {
    appointmentText,
    appointmentTypeLabel,
    carePathKindLabel,
    checklistPhaseLabel,
    statusLabel,
  } = useAppointmentLabels();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const interpreterFieldLabel = appointmentText("appointments_interpreter");

  const selectedProvider = providers.find((provider) => provider.id === form.providerId);
  const providerSummary =
    selectedProvider?.name ??
    detail.provider_name ??
    t.common_not_set;
  const selectedDoctor = doctors.find((doctor) => doctor.id === form.doctorId);
  const primaryDoctorSummary = selectedDoctor
    ? doctorLabel(selectedDoctor, lang)
    : form.doctorId
      ? (detail.primary_doctor_name ?? (form.additionalDoctors?.length ? "" : detail.doctor_name) ?? "")
      : "";
  const additionalDoctorSummary = (form.additionalDoctors ?? [])
    .map((item) => item.doctor_name)
    .filter(Boolean);
  const doctorSummary =
    [primaryDoctorSummary, ...additionalDoctorSummary].filter(Boolean).join(", ") ||
    (form.doctorId || additionalDoctorSummary.length ? detail.doctor_name : null) ||
    t.common_not_set;
  const ownerSummary =
    staff.find((member) => member.id === form.ownerUserId)?.name ??
    detail.owner_name ??
    t.common_not_set;
  const interpreterSummary =
    interpreters.find((member) => member.id === form.interpreterId)?.name ??
    detail.interpreter_name ??
    t.common_not_set;
  const timeSummary =
    [form.timeStart, form.timeEnd].filter(Boolean).join(" - ") ||
    t.common_not_set;
  const formDays = { date: form.date, end_date: form.endDate || null };
  const dateSummary = !form.date
    ? t.common_not_set
    : isMultiDayAppointment(formDays)
      ? multiDayAppointmentLabel(formDays, (day) => formatAppDate(day) || day)
      : formatAppDate(form.date) || form.date;

  return (
    <section className="rounded-lg border border-border/70 bg-card p-6">
      <div className="flex items-start justify-between gap-4">
        <h2 className={tokens.text.sectionTitle}>
          <SectionHeading icon={CalendarDays}>{appointmentText("appointments_appointment")}</SectionHeading>
        </h2>
        {editLocked ? null : (
          <Button
            type="button"
            variant="outline"
            size="icon"
            className="size-8 rounded-lg"
            onClick={onOpenSheet}
            aria-label={t.common_edit}
          >
            <Pencil className="size-3.5" />
          </Button>
        )}
      </div>
      {editLocked ? (
        <StatusChip role="status" tone="warning" className="flex items-start mt-2">
          <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" />
          <span>{t.uiText.appointments_edit_locked_closed}</span>
        </StatusChip>
      ) : null}

      <div className="mt-5 space-y-5">
        <div className="grid gap-x-8 gap-y-1 md:grid-cols-2">
          <EditOverviewLine
            label={t.appointments_title_col}
            value={form.title || detail.title}
          />
          <EditOverviewLine
            label={appointmentText("appointments_care_path")}
            value={carePathKindLabel(form.carePathKind)}
          />
          <EditOverviewLine
            label={appointmentText("appointments_status")}
            value={statusLabel(form.status)}
          />
          <EditOverviewLine
            label={t.appointments_type}
            value={appointmentTypeLabel(form.appointmentType, tr)}
          />
          <EditOverviewLine
            label={t.orders_phase}
            value={checklistPhaseLabel(form.checklistPhase)}
          />
          <EditOverviewLine
            label={t.appointments_date}
            value={dateSummary}
          />
          <EditOverviewLine label={t.appointments_time} value={timeSummary} />
          <EditOverviewLine label={t.common_provider} value={providerSummary} />
          <EditOverviewLine label={t.common_doctor} value={doctorSummary} />
          <EditOverviewLine
            label={t.patients_assign_owner}
            value={ownerSummary}
          />
          <EditOverviewLine
            label={interpreterFieldLabel}
            value={interpreterSummary}
          />
        </div>

        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className={tokens.text.sectionTitle}>
              <SectionHeading icon={MapPin}>{t.appointments_location}</SectionHeading>
            </h3>
            {form.isOnline || detail.is_online ? (
              <StatusChip tone="info" data-testid="edit-appointment-online-badge">
                <Video aria-hidden="true" className="size-3.5" />
                {videoCallTexts(lang).online}
              </StatusChip>
            ) : null}
          </div>
          <div className="rounded-xl border border-border bg-background/60 p-4 text-sm font-medium leading-snug text-foreground">
            {form.location.trim() || t.common_not_set}
          </div>
        </div>
      </div>
    </section>
  );
}
