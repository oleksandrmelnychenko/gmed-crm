import { memo, useMemo, useState } from "react";
import { ClipboardCheck, LoaderCircle, Plus } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Button } from "@/components/ui/button";
import { apiFetch } from "@/lib/api";
import {
  followUpReminderStoredNote,
  followUpReminderStoredTitle,
} from "@/lib/task-labels";
import { useLang } from "@/lib/i18n";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { isAppointmentCompletionTooEarly } from "@/pages/appointments/model/completion-rules";
import { shiftLocalDateTime } from "@/pages/appointments/model/date-time";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { defaultCompletionPlan } from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  appointmentAnchorDateTime,
  toRfc3339,
} from "@/pages/appointments/model/workflow-helpers";
import type {
  AppointmentDetail,
  HandoffStakeholder,
  ReportSummary,
} from "@/pages/appointments/model/types";
import { FOLLOW_UP_PRESETS } from "@/pages/appointments/model/constants";
import {
  AppointmentEditorSheet,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";
import { selectClassName } from "./shared";
import { AppointmentStatusToggleControl } from "./status-section";

export type AppointmentCompletionSectionProps = {
  detail: AppointmentDetail;
  detailReport: ReportSummary | null;
  handoffStakeholders: HandoffStakeholder[];
  openChecklistCount: number;
  openTaskCount: number;
  pendingReminderCount: number;
  interpreterReportReady: boolean;
  followUpAssigneeId: string;
  setFollowUpAssigneeId: (value: string) => void;
  showStatusToggle?: boolean;
  statusInHeader?: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
  onNotice: (notice: string) => void;
};

export function AppointmentCompletionSection(props: AppointmentCompletionSectionProps) {
  return (
    <AppointmentCompletionSectionContent
      key={`${props.detail.id}:${props.detail.status}`}
      {...props}
    />
  );
}

function AppointmentCompletionSectionContent({
  detail,
  handoffStakeholders,
  openChecklistCount,
  followUpAssigneeId,
  setFollowUpAssigneeId,
  showStatusToggle: showStatusToggleProp,
  statusInHeader: statusInHeaderProp,
  onRefresh,
  onError,
  onNotice,
}: AppointmentCompletionSectionProps) {
  const showStatusToggle = showStatusToggleProp ?? false;
  const statusInHeader = statusInHeaderProp ?? false;
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const {
    appointmentPluralText,
    appointmentText,
    followUpPresetLabel,
    followUpPresetTitle,
    roleLabel,
  } = useAppointmentLabels();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const [completionPlan, setCompletionPlan] = useState<Record<string, boolean>>(
    () => defaultCompletionPlan(),
  );
  const [completionSheetOpen, setCompletionSheetOpen] = useState(false);
  const [busyAction, setBusyAction] = useState<"" | "complete" | "follow-up">("");
  const selectedCompletionPresetCount = useMemo(() => {
    let count = 0;
    for (const preset of FOLLOW_UP_PRESETS) {
      if (completionPlan[preset.id]) {
        count += 1;
      }
    }
    return count;
  }, [completionPlan]);

  async function handleCompleteOnly() {
    setBusyAction("complete");
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ ok: boolean }>(`/appointments/${detail.id}/status`, {
          method: "POST",
          body: JSON.stringify({ status: "completed" }),
        });
        setCompletionSheetOpen(false);
        onRefresh();
      },
      (error) => {
        onError(appointmentActionErrorMessage(error, tr.common_failed_update));
      },
      () => {
        setBusyAction("");
      },
    );
  }

  async function handleCompleteWithFollowUp() {
    const selectedPresets = FOLLOW_UP_PRESETS.filter(
      (preset) => completionPlan[preset.id],
    );
    if (selectedPresets.length > 0 && !followUpAssigneeId) return;

    setBusyAction("follow-up");
    let completed = false;
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ ok: boolean }>(`/appointments/${detail.id}/status`, {
          method: "POST",
          body: JSON.stringify({ status: "completed" }),
        });
        completed = true;

        if (selectedPresets.length > 0) {
          const anchor = appointmentAnchorDateTime(detail);
          await Promise.all(
            selectedPresets.map((preset) => {
              const remindAt = shiftLocalDateTime(anchor, {
                days: "offsetDays" in preset ? preset.offsetDays : undefined,
                months:
                  "offsetMonths" in preset ? preset.offsetMonths : undefined,
              });
              return apiFetch<{ id: string }>(
                `/appointments/${detail.id}/reminders`,
                {
                  method: "POST",
                  body: JSON.stringify({
                    user_id: followUpAssigneeId,
                    remind_at: toRfc3339(remindAt),
                    title:
                      followUpReminderStoredTitle(preset.id) ??
                      followUpPresetTitle(preset.id),
                    description: followUpReminderStoredNote(
                      "completion",
                      detail.patient_pid,
                      detail.title,
                    ),
                  }),
                },
              );
            }),
          );
        }

        onNotice(
          selectedPresets.length > 0
            ? appointmentPluralText(
                "appointments_follow_up_reminders_scheduled_notice",
                selectedPresets.length,
              )
            : appointmentText("appointments_appointment_completed"),
        );
        setCompletionSheetOpen(false);
        onRefresh();
      },
      (error) => {
        if (completed) {
          onError(
            appointmentText("appointments_follow_up_scheduling_failed_notice", {
              message: appointmentActionErrorMessage(error, tr.common_error),
            }),
          );
          onRefresh();
        } else {
          onError(appointmentActionErrorMessage(error, tr.common_failed_update));
        }
      },
      () => {
        setBusyAction("");
      },
    );
  }

  const canCompleteAppointment =
    detail.status !== "completed" && detail.status !== "cancelled";
  const completionTooEarly = isAppointmentCompletionTooEarly(appointmentLastDay(detail));
  const completionBlocked = openChecklistCount > 0 || completionTooEarly;
  const completionTooEarlyHint = appointmentText(
    "appointments_status_completion_not_before_date",
  );

  return (
    <>
      <section className="overflow-hidden rounded-lg border border-border/70 bg-card">
        <div className="relative z-30 flex flex-wrap items-center gap-1.5 border-b border-border/70 bg-card px-3 py-2">
          <span className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
            <SectionHeading icon={ClipboardCheck}>{appointmentText("appointments_completion_readiness")}</SectionHeading>
          </span>
          {canCompleteAppointment ? (
            <>
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 bg-border" />
              <Button
                type="button"
                size="sm"
                className="h-8 shrink-0 rounded-lg gap-1.5"
                disabled={Boolean(busyAction) || completionBlocked}
                title={completionTooEarly ? completionTooEarlyHint : undefined}
                onClick={() => setCompletionSheetOpen(true)}
              >
                <Plus className="size-3.5" />
                {t.appointments_complete_and_schedule}
              </Button>
              {completionTooEarly && !showStatusToggle && !statusInHeader ? (
                <span
                  className="min-w-0 truncate text-xs text-muted-foreground"
                  title={completionTooEarlyHint}
                  data-testid="appointment-completion-date-hint"
                >
                  {completionTooEarlyHint}
                </span>
              ) : null}
            </>
          ) : null}
        </div>
        {showStatusToggle ? (
          <div className="p-3">
            <AppointmentStatusToggleControl
              detail={detail}
              openChecklistCount={openChecklistCount}
              onRefresh={onRefresh}
              onError={onError}
            />
          </div>
        ) : null}
        {canCompleteAppointment ? (
          <AppointmentEditorSheet
            icon={ClipboardCheck}
            open={completionSheetOpen}
            onOpenChange={setCompletionSheetOpen}
            title={appointmentText("appointments_completion_readiness")}
            footer={
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg"
                onClick={() => setCompletionSheetOpen(false)}
              >
                {t.common_cancel}
              </Button>
            }
          >
            <Field compact label={appointmentText("patients_owner")}>
              <NativeComboboxSelect
                value={followUpAssigneeId}
                onChange={(event) => setFollowUpAssigneeId(event.target.value)}
                className={selectClassName}
              >
                <option value="">{tr.common_not_set}</option>
                {handoffStakeholders
                  .filter((peer) => peer.canReceiveReminder)
                  .map((peer) => (
                    <option key={peer.id} value={peer.id}>
                      {peer.name} · {roleLabel(peer.role)}
                    </option>
                  ))}
              </NativeComboboxSelect>
            </Field>
            <div className="flex flex-wrap gap-2">
              {FOLLOW_UP_PRESETS.map((preset) => (
                <Button
                  key={preset.id}
                  type="button"
                  variant="ghost"
                  data-workspace-tab
                  aria-pressed={completionPlan[preset.id]}
                  size="sm"
                  onClick={() =>
                    setCompletionPlan((current) => ({
                      ...current,
                      [preset.id]: !current[preset.id],
                    }))
                  }
                >
                  {followUpPresetLabel(preset.id)}
                </Button>
              ))}
            </div>
            <div className="flex flex-wrap justify-end gap-3">
              <Button
                type="button"
                variant="outline"
                disabled={Boolean(busyAction) || completionBlocked}
                onClick={handleCompleteOnly}
              >
                {t.appointments_complete_only}
              </Button>
              <Button
                type="button"
                disabled={
                  Boolean(busyAction) ||
                  completionBlocked ||
                  (selectedCompletionPresetCount > 0 && !followUpAssigneeId)
                }
                onClick={handleCompleteWithFollowUp}
              >
                {busyAction === "follow-up" ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : null}
                {t.appointments_complete_and_schedule}
              </Button>
            </div>
          </AppointmentEditorSheet>
        ) : null}
      </section>
    </>
  );
}

export const MemoizedAppointmentCompletionSection = memo(
  AppointmentCompletionSection,
);
