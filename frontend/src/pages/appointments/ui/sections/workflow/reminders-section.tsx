import { memo, useMemo, useState, type FormEvent } from "react";
import { BellRing, LoaderCircle, Plus } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { AppointmentRemindersTable } from "@/pages/appointments/ui/shared/follow-up-tables";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { canRemindAboutAppointment } from "@/pages/appointments/model/staff-roles";
import { canCompleteAppointmentReminder } from "@/pages/appointments/model/selectors";
import { appointmentSlateInputClassName } from "@/pages/appointments/appearance/surface-appearance";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { blankReminderForm } from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { toRfc3339 } from "@/pages/appointments/model/workflow-helpers";
import type {
  AppointmentDetail,
  ReminderEntry,
  ReminderFormState,
  StaffOption,
} from "@/pages/appointments/model/types";
import {
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";
import {
  hasReminderFormChanges,
  isConfirmedDismiss,
  selectClassName,
  textareaClassName,
  WorkflowSheetBody,
  WorkflowSheetSection,
} from "./shared";

type AppointmentRemindersSectionProps = {
  detail: AppointmentDetail;
  reminders: ReminderEntry[];
  staff: StaffOption[];
  patientAssigneeIds: ReadonlySet<string>;
  canManageReminders: boolean;
  currentUserId?: string;
  onRefresh: () => void;
  onError: (message: string) => void;
};

export function AppointmentRemindersSection(
  props: AppointmentRemindersSectionProps,
) {
  return (
    <AppointmentRemindersSectionContent key={props.detail.id} {...props} />
  );
}

function AppointmentRemindersSectionContent({
  detail,
  reminders,
  staff,
  patientAssigneeIds,
  canManageReminders,
  currentUserId,
  onRefresh,
  onError,
}: AppointmentRemindersSectionProps) {
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { appointmentText, roleLabel } = useAppointmentLabels();
  const { t } = useLang();
  const recipients = useMemo(
    () =>
      staff.filter((member) =>
        canRemindAboutAppointment(member, detail, patientAssigneeIds),
      ),
    [detail, patientAssigneeIds, staff],
  );
  const [form, setForm] = useState<ReminderFormState>(() => blankReminderForm());
  const [sheetOpen, setSheetOpen] = useState(false);
  const [submitBusy, setSubmitBusy] = useState(false);
  const [completingId, setCompletingId] = useState("");
  const reminderFormDirty = hasReminderFormChanges(form);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ id: string }>(`/appointments/${detail.id}/reminders`, {
          method: "POST",
          body: JSON.stringify({
            user_id: form.userId,
            remind_at: toRfc3339(form.remindAt),
            title: form.title.trim(),
            description: form.description.trim() || null,
          }),
        });
        setForm(blankReminderForm());
        setSheetOpen(false);
        onRefresh();
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_add_reminder"),
          ),
        );
      },
      () => {
        setSubmitBusy(false);
      },
    );
  }

  async function handleComplete(reminderId: string) {
    setCompletingId(reminderId);
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ ok: boolean }>(
          `/appointments/${detail.id}/reminders/${reminderId}/complete`,
          { method: "POST" },
        );
        onRefresh();
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_complete_reminder"),
          ),
        );
      },
      () => {
        setCompletingId("");
      },
    );
  }

  function discardReminderForm() {
    setForm(blankReminderForm());
    setSubmitBusy(false);
    setSheetOpen(false);
  }

  function handleReminderSheetOpenChange(
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    setSheetOpen(open);
    if (
      !open &&
      (!reminderFormDirty ||
        !eventDetails ||
        isConfirmedDismiss(eventDetails))
    ) {
      setForm(blankReminderForm());
      setSubmitBusy(false);
    }
  }

  return (
    <>
      <AppointmentRemindersTable
        reminders={reminders}
        title={appointmentText("appointments_reminders_2")}
        emptyText={appointmentText("appointments_no_reminders_exist_for_this_appointment_yet")}
        toolbarExtra={
          canManageReminders ? (
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 rounded-lg gap-1.5"
              onClick={() => setSheetOpen(true)}
            >
              <Plus className="size-3.5" />
              {t.appointments_add_reminder}
            </Button>
          ) : undefined
        }
        rowActions={(item) =>
          !canCompleteAppointmentReminder(item, canManageReminders, currentUserId) ? null : (
            <Button
              variant="outline"
              size="xs"
              className="shrink-0"
              disabled={Boolean(completingId)}
              onClick={() => void handleComplete(item.id)}
            >
              {completingId === item.id ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : null}
              {appointmentText("appointments_mark_complete")}
            </Button>
          )
        }
        rowActionsWidth={120}
      />

      {canManageReminders ? (
        <AppointmentEditorSheet
          icon={BellRing}
          open={sheetOpen}
          onOpenChange={handleReminderSheetOpenChange}
          dirty={reminderFormDirty}
          title={t.appointments_add_reminder}
          maxWidthClassName="sm:max-w-[760px]"
          onSubmit={handleSubmit}
          footer={
            <>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg"
                onClick={discardReminderForm}
              >
                {t.common_cancel}
              </Button>
              <Button
                type="submit"
                size="sm"
                className="h-8 rounded-lg gap-1.5"
                disabled={
                  submitBusy ||
                  !form.userId ||
                  !form.remindAt ||
                  !form.title.trim()
                }
              >
                {submitBusy ? (
                  <LoaderCircle className="size-3.5 animate-spin" />
                ) : null}
                {t.appointments_add_reminder}
              </Button>
            </>
          }
        >
          <WorkflowSheetBody>
            <WorkflowSheetSection icon={BellRing} title={t.appointments_add_reminder}>
              <div className="grid gap-4 md:grid-cols-2">
                <Field compact label={appointmentText("patients_owner")}>
                  <NativeComboboxSelect
                    value={form.userId}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        userId: event.target.value,
                      }))
                    }
                    className={selectClassName}
                    required
                  >
                    <option value="">{t.common_not_set}</option>
                    {recipients.map((member) => (
                      <option key={member.id} value={member.id}>
                        {member.name} · {roleLabel(member.role)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
                <Field compact label={t.appointments_date}>
                  <Input
                    type="datetime-local"
                    value={form.remindAt}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        remindAt: event.target.value,
                      }))
                    }
                    className={appointmentSlateInputClassName}
                    required
                  />
                </Field>
                <Field compact label={t.appointments_title_col}>
                  <Input
                    value={form.title}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        title: event.target.value,
                      }))
                    }
                    className={appointmentSlateInputClassName}
                    required
                  />
                </Field>
                <Field compact label={t.providers_service_desc}>
                  <textarea
                    value={form.description}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        description: event.target.value,
                      }))
                    }
                    className={textareaClassName}
                    rows={3}
                  />
                </Field>
              </div>
            </WorkflowSheetSection>
          </WorkflowSheetBody>
        </AppointmentEditorSheet>
      ) : null}
    </>
  );
}

export const MemoizedAppointmentRemindersSection = memo(
  AppointmentRemindersSection,
);
