import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  memo,
  useCallback,
  useState,
  type FormEvent,
} from "react";

import { LoaderCircle, PackageCheck, Plus, Stethoscope } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { checkboxClass } from "@/components/ui-shell";
import {
  AppointmentRemindersTable,
  AppointmentTasksTable,
} from "@/pages/appointments/ui/shared/follow-up-tables";
import { useLang } from "@/lib/i18n";
import { apiFetch } from "@/lib/api";
import { cn } from "@/lib/utils";
import {
  appointmentElevatedSectionCardClassName,
  appointmentMetaPillClassName,
  appointmentSelectControlClassName,
  appointmentSlateInputClassName,
  appointmentSoftPanelClassName,
  appointmentSoftRowClassName,
  appointmentTextareaControlClassName,
  appointmentToggleCardClassName,
  appointmentWhiteInputClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import { shiftLocalDateTime } from "@/pages/appointments/model/date-time";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  useAppointmentFormatters,
} from "@/pages/appointments/model/runtime-formatters";
import {
  blankDoctorFollowUpForm,
  blankPackageEndFollowUpForm,
} from "@/pages/appointments/model/form-factories";
import {
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import {
  appointmentAnchorDateTime,
  toRfc3339,
} from "@/pages/appointments/model/workflow-helpers";
import type {
  AppointmentDetail,
  DoctorFollowUpFormState,
  PackageEndFollowUpFormState,
  ReminderEntry,
  StaffOption,
  TaskEntry,
} from "@/pages/appointments/model/types";
import {
  DOCTOR_FOLLOW_UP_PREFIX,
  PACKAGE_END_FOLLOW_UP_PREFIX,
  TASK_PRIORITY_OPTIONS,
} from "@/pages/appointments/model/constants";
import {
  AppointmentEditorSheet,
  AppointmentSectionHeading,
  EmptyState,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";

type AppointmentDoctorFollowUpSectionProps = {
  detail: AppointmentDetail;
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  assignees: StaffOption[];
  defaultAssigneeId: string;
  canManageReminders: boolean;
  canCreateTasks: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
};

type AppointmentPackageEndSectionProps = {
  detail: AppointmentDetail;
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  assignees: StaffOption[];
  defaultAssigneeId: string;
  defaultTitle: string;
  canManageReminders: boolean;
  canCreateTasks: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
};

const sectionCardClass = appointmentElevatedSectionCardClassName;
const selectClassName = appointmentSelectControlClassName;
const textareaClassName = appointmentTextareaControlClassName;

type DoctorFollowUpFormSetter = (
  value:
    | DoctorFollowUpFormState
    | ((current: DoctorFollowUpFormState) => DoctorFollowUpFormState),
) => void;

function withEllipsis(text: string) {
  return text.trim().endsWith("...") ? text : `${text.trim()}...`;
}

function AppointmentDoctorFollowUpSection(props: AppointmentDoctorFollowUpSectionProps) {
  return (
    <AppointmentDoctorFollowUpSectionContent
      key={[
        props.detail.id,
        props.defaultAssigneeId,
        appointmentAnchorDateTime(props.detail),
      ].join(":")}
      {...props}
    />
  );
}

function AppointmentDoctorFollowUpSectionContent({
  detail,
  reminders,
  tasks,
  assignees,
  defaultAssigneeId,
  canManageReminders,
  canCreateTasks,
  onRefresh,
  onError,
}: AppointmentDoctorFollowUpSectionProps) {
  const { appointmentText } = useAppointmentLabels();
  const { formatAppointmentSlotLabel: slotLabel } = useAppointmentFormatters();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const buildDefaultForm = useCallback(
    (
      assigneeId = defaultAssigneeId,
      dueAt = shiftLocalDateTime(appointmentAnchorDateTime(detail), {
        days: 7,
      }),
    ) => blankDoctorFollowUpForm(assigneeId, dueAt),
    [defaultAssigneeId, detail],
  );
  const [form, setForm] = useState<DoctorFollowUpFormState>(() =>
    buildDefaultForm(),
  );
  const [submitBusy, setSubmitBusy] = useState(false);
  const [sheetOpen, setSheetOpen] = useState(false);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!form.assigneeId || !form.dueAt) return;

    const followUpTitle = `${DOCTOR_FOLLOW_UP_PREFIX} ${form.title.trim()}`;
    const description = [
      detail.doctor_name
        ? appointmentText("appointments_description_doctor", {
            doctor: detail.doctor_name,
          })
        : "",
      detail.provider_name
        ? appointmentText("appointments_description_clinic", {
            clinic: detail.provider_name,
          })
        : "",
      appointmentText("appointments_description_appointment", {
        patientPid: detail.patient_pid,
        title: detail.title,
        slot: slotLabel(detail),
      }),
      form.notes.trim() || "",
    ]
      .filter(Boolean)
      .join("\n");

    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
        const requests: Array<Promise<unknown>> = [
          apiFetch<{ id: string }>(`/appointments/${detail.id}/reminders`, {
            method: "POST",
            body: JSON.stringify({
              user_id: form.assigneeId,
              remind_at: toRfc3339(form.dueAt),
              title: followUpTitle,
              description,
            }),
          }),
        ];

        if (form.createTask && canCreateTasks) {
          requests.push(
            apiFetch<{ id: string }>("/tasks", {
              method: "POST",
              body: JSON.stringify({
                title: followUpTitle,
                description,
                assigned_to: form.assigneeId,
                patient_id: detail.patient_id,
                order_id: detail.order_id,
                appointment_id: detail.id,
                due_date: toRfc3339(form.dueAt),
                priority: form.taskPriority,
              }),
            }),
          );
        }

        await Promise.all(requests);
        setForm(
          buildDefaultForm(
            form.assigneeId,
            shiftLocalDateTime(form.dueAt, { days: 7 }),
          ),
        );
        setSheetOpen(false);
        onRefresh();
      },
      (error) => {
        onError(appointmentActionErrorMessage(error, tr.common_failed_create));
      },
      () => {
        setSubmitBusy(false);
      },
    );
  }

  return (
    <section className="overflow-hidden rounded-lg border border-border/70 bg-card">
      <div className="relative z-30 flex flex-wrap items-center gap-1.5 border-b border-border/70 bg-card px-3 py-2">
        <span className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={Stethoscope}>{t.appointments_doctor_directed_followup_title}</SectionHeading>
        </span>
        {canManageReminders ? (
          <>
            <span aria-hidden className="mx-1 h-4 w-px shrink-0 bg-border" />
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 rounded-lg gap-1.5"
              onClick={() => setSheetOpen(true)}
            >
              <Plus className="size-3.5" />
              {t.appointments_doctor_follow_up_create}
            </Button>
          </>
        ) : null}
      </div>
      <div className="space-y-4 p-4">
        <DoctorFollowUpTrailColumn
          reminders={reminders}
          tasks={tasks}
          emptyText={tr.common_not_set}
        />
      </div>
      {canManageReminders ? (
        <AppointmentEditorSheet
          icon={Stethoscope}
          open={sheetOpen}
          onOpenChange={setSheetOpen}
          title={t.appointments_doctor_directed_followup_title}
          footer={
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={() => setSheetOpen(false)}
            >
              {tr.common_cancel}
            </Button>
          }
        >
          <DoctorFollowUpCreateForm
            assignees={assignees}
            form={form}
            submitBusy={submitBusy}
            setForm={setForm}
            onSubmit={handleSubmit}
          />
        </AppointmentEditorSheet>
      ) : null}
    </section>
  );
}

function DoctorFollowUpTrailColumn({
  reminders,
  tasks,
  emptyText,
}: {
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  emptyText: string;
}) {
  const { t } = useLang();

  return (
    <div className="space-y-4">
      <AppointmentRemindersTable
        reminders={reminders}
        title={t.appointments_reminder_trail}
        emptyText={emptyText}
      />
      <AppointmentTasksTable
        tasks={tasks}
        title={t.appointments_task_trail}
        emptyText={emptyText}
      />
    </div>
  );
}

function DoctorFollowUpCreateForm({
  assignees,
  form,
  submitBusy,
  setForm,
  onSubmit,
}: {
  assignees: StaffOption[];
  form: DoctorFollowUpFormState;
  submitBusy: boolean;
  setForm: DoctorFollowUpFormSetter;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  const { appointmentText, roleLabel, taskPriorityLabel } = useAppointmentLabels();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;

  return (
    <form
      onSubmit={onSubmit}
      className={`min-w-0 space-y-4 ${appointmentSoftPanelClassName}`}
    >
      <Field label={tr.appointments_title_col}>
        <Input
          value={form.title}
          onChange={(event) =>
            setForm((current) => ({ ...current, title: event.target.value }))
          }
          placeholder={withEllipsis(tr.appointments_title_col)}
          className={appointmentSlateInputClassName}
          required
        />
      </Field>
      <Field label={t.patients_assign_owner}>
        <NativeComboboxSelect
          value={form.assigneeId}
          onChange={(event) =>
            setForm((current) => ({
              ...current,
              assigneeId: event.target.value,
            }))
          }
          className={selectClassName}
          required
        >
          <option value="">{tr.common_not_set}</option>
          {assignees.map((member) => (
            <option key={member.id} value={member.id}>
              {member.name} · {roleLabel(member.role)}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
      <Field label={tr.appointments_common_due_at}>
        <Input
          type="datetime-local"
          value={form.dueAt}
          onChange={(event) =>
            setForm((current) => ({ ...current, dueAt: event.target.value }))
          }
          className={appointmentSlateInputClassName}
          required
        />
      </Field>
      <Field label={tr.patients_notes}>
        <textarea
          value={form.notes}
          onChange={(event) =>
            setForm((current) => ({ ...current, notes: event.target.value }))
          }
          className={textareaClassName}
          rows={5}
          placeholder={withEllipsis(tr.patients_notes)}
        />
      </Field>
      <div className="flex flex-wrap gap-4 [&>*:first-child]:min-w-0 [&>*:first-child]:flex-[1_1_16rem] [&>*:last-child]:flex-[0_1_180px]">
        <label className={appointmentToggleCardClassName}>
          <input
            type="checkbox"
            checked={form.createTask}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                createTask: event.target.checked,
              }))
            }
            className={cn(checkboxClass, "mt-0.5")}
          />
          <span>{t.appointments_doctor_follow_up_mirror_task}</span>
        </label>
        <Field label={appointmentText("appointments_task_priority")}>
          <NativeComboboxSelect
            value={form.taskPriority}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                taskPriority: event.target.value,
              }))
            }
            className={selectClassName}
            disabled={!form.createTask}
          >
            {TASK_PRIORITY_OPTIONS.map((value) => (
              <option key={value} value={value}>
                {taskPriorityLabel(value)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      </div>
      <div className="flex justify-end">
        <Button
          type="submit"
          disabled={submitBusy || !form.title.trim() || !form.assigneeId || !form.dueAt}
        >
          {submitBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
          {t.appointments_doctor_follow_up_create}
        </Button>
      </div>
    </form>
  );
}

function AppointmentPackageEndSection(props: AppointmentPackageEndSectionProps) {
  return (
    <AppointmentPackageEndSectionContent
      key={[
        props.detail.id,
        props.defaultAssigneeId,
        props.defaultTitle,
      ].join(":")}
      {...props}
    />
  );
}

function AppointmentPackageEndSectionContent({
  detail,
  reminders,
  tasks,
  assignees,
  defaultAssigneeId,
  defaultTitle,
  canManageReminders,
  canCreateTasks,
  onRefresh,
  onError,
}: AppointmentPackageEndSectionProps) {
  const { appointmentPluralText, appointmentText, roleLabel, taskPriorityLabel, taskStatusLabel } = useAppointmentLabels();
  const {
    formatAppointmentDateLabel: formatDateLabel,
    formatAppointmentDateTimeLabel: formatDateTimeLabel,
    formatAppointmentSlotLabel: slotLabel,
  } = useAppointmentFormatters();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const buildDefaultForm = useCallback(
    (assigneeId = defaultAssigneeId, title = defaultTitle) =>
      blankPackageEndFollowUpForm(assigneeId, title),
    [defaultAssigneeId, defaultTitle],
  );
  const [form, setForm] = useState<PackageEndFollowUpFormState>(() =>
    buildDefaultForm(),
  );
  const [submitBusy, setSubmitBusy] = useState(false);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!form.assigneeId || !form.packageEndDate) return;

    const remindAt = shiftLocalDateTime(`${form.packageEndDate}T09:00`, {
      months: -1,
    });
    if (!remindAt) return;

    const followUpTitle = `${PACKAGE_END_FOLLOW_UP_PREFIX} ${form.title.trim()}`;
    const description = [
      appointmentText("appointments_description_package_target_end_date", {
        date: formatDateLabel(form.packageEndDate),
      }),
      detail.order_id
        ? appointmentText("appointments_description_order", {
            order: detail.order_id,
          })
        : "",
      detail.provider_name
        ? appointmentText("appointments_description_clinic", {
            clinic: detail.provider_name,
          })
        : "",
      detail.doctor_name
        ? appointmentText("appointments_description_doctor", {
            doctor: detail.doctor_name,
          })
        : "",
      appointmentText("appointments_description_appointment", {
        patientPid: detail.patient_pid,
        title: detail.title,
        slot: slotLabel(detail),
      }),
      form.notes.trim() || "",
    ]
      .filter(Boolean)
      .join("\n");

    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
        const requests: Array<Promise<unknown>> = [
          apiFetch<{ id: string }>(`/appointments/${detail.id}/reminders`, {
            method: "POST",
            body: JSON.stringify({
              user_id: form.assigneeId,
              remind_at: toRfc3339(remindAt),
              title: followUpTitle,
              description,
            }),
          }),
        ];

        if (form.createTask && canCreateTasks) {
          requests.push(
            apiFetch<{ id: string }>("/tasks", {
              method: "POST",
              body: JSON.stringify({
                title: followUpTitle,
                description,
                assigned_to: form.assigneeId,
                patient_id: detail.patient_id,
                order_id: detail.order_id,
                appointment_id: detail.id,
                due_date: toRfc3339(remindAt),
                priority: form.taskPriority,
              }),
            }),
          );
        }

        await Promise.all(requests);
        setForm(buildDefaultForm(form.assigneeId, defaultTitle));
        onRefresh();
      },
      (error) => {
        onError(appointmentActionErrorMessage(error, tr.common_failed_create));
      },
      () => {
        setSubmitBusy(false);
      },
    );
  }

  const scheduledReminder = form.packageEndDate
    ? shiftLocalDateTime(`${form.packageEndDate}T09:00`, { months: -1 })
    : "";

  return (
    <section className={sectionCardClass}>
      <div className="flex flex-col gap-2 md:flex-row md:items-center md:justify-between">
        <AppointmentSectionHeading
          icon={PackageCheck}
          title={t.appointments_package_follow_up_title}
          description={t.appointments_package_follow_up_description}
        />
        <span className={appointmentMetaPillClassName}>
          {appointmentPluralText("appointments_package_items_count", reminders.length + tasks.length)}
        </span>
      </div>
      <div className="mt-4 grid grid-cols-1 gap-4 xl:grid-cols-2">
        <div className="min-w-0 space-y-3">
          {reminders.length === 0 && tasks.length === 0 ? (
            <EmptyState text={tr.common_not_set} />
          ) : (
            <>
              {reminders.map((item) => (
                <div
                  key={item.id}
                  className={appointmentSoftRowClassName}
                >
                  <p className="text-sm font-medium text-foreground">
                    {item.title.replace(`${PACKAGE_END_FOLLOW_UP_PREFIX} `, "")}
                  </p>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {item.user_name} · {formatDateTimeLabel(item.remind_at)}
                  </p>
                  {item.description ? (
                    <p className="mt-3 whitespace-pre-line text-sm text-muted-foreground">
                      {item.description}
                    </p>
                  ) : null}
                </div>
              ))}
              {tasks.map((task) => (
                <div
                  key={task.id}
                  className={appointmentSoftRowClassName}
                >
                  <div className="flex flex-col gap-2 md:flex-row md:items-center md:justify-between">
                    <p className="text-sm font-medium text-foreground">
                      {task.title.replace(`${PACKAGE_END_FOLLOW_UP_PREFIX} `, "")}
                    </p>
                    <span className="text-xs text-muted-foreground">
                      {taskStatusLabel(task.status)} · {taskPriorityLabel(task.priority)}
                    </span>
                  </div>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {task.assigned_to_name}
                    {task.due_date ? ` · ${formatDateTimeLabel(task.due_date)}` : ""}
                  </p>
                  {task.description ? (
                    <p className="mt-3 whitespace-pre-line text-sm text-muted-foreground">
                      {task.description}
                    </p>
                  ) : null}
                </div>
              ))}
            </>
          )}
        </div>
        {canManageReminders ? (
          <form
            onSubmit={handleSubmit}
            className={`min-w-0 space-y-4 ${appointmentSoftPanelClassName}`}
          >
            <Field label={t.appointments_date}>
              <Input
                type="date"
                value={form.packageEndDate}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    packageEndDate: event.target.value,
                  }))
                }
                className={appointmentSlateInputClassName}
                required
              />
            </Field>
            <Field label={tr.appointments_title_col}>
              <Input
                value={form.title}
                onChange={(event) =>
                  setForm((current) => ({ ...current, title: event.target.value }))
                }
                className={appointmentWhiteInputClassName}
                required
              />
            </Field>
            <Field label={t.patients_assign_owner}>
              <NativeComboboxSelect
                value={form.assigneeId}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    assigneeId: event.target.value,
                  }))
                }
                className={selectClassName}
                required
              >
                <option value="">{tr.common_not_set}</option>
                {assignees.map((member) => (
                  <option key={member.id} value={member.id}>
                    {member.name} · {roleLabel(member.role)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            {scheduledReminder ? (
              <div className="rounded-2xl border border-sky-200 bg-sky-50 px-4 py-3 text-sm text-sky-700">
                {t.appointments_package_follow_up_reminder_scheduled_for}{" "}
                {formatDateTimeLabel(toRfc3339(scheduledReminder))}.
              </div>
            ) : null}
            <Field label={t.patients_notes}>
              <textarea
                value={form.notes}
                onChange={(event) =>
                  setForm((current) => ({ ...current, notes: event.target.value }))
                }
                className={textareaClassName}
                rows={4}
                placeholder={withEllipsis(tr.patients_notes)}
              />
            </Field>
            <div className="flex flex-wrap gap-4 [&>*:first-child]:min-w-0 [&>*:first-child]:flex-[1_1_16rem] [&>*:last-child]:flex-[0_1_180px]">
              <label className={appointmentToggleCardClassName}>
                <input
                  type="checkbox"
                  checked={form.createTask}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      createTask: event.target.checked,
                    }))
                  }
                  className={cn(checkboxClass, "mt-0.5")}
                />
                <span>{t.appointments_package_follow_up_create_task}</span>
              </label>
              <Field label={appointmentText("appointments_task_priority")}>
                <NativeComboboxSelect
                  value={form.taskPriority}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      taskPriority: event.target.value,
                    }))
                  }
                  className={selectClassName}
                  disabled={!form.createTask}
                >
                  {TASK_PRIORITY_OPTIONS.map((value) => (
                    <option key={value} value={value}>
                      {taskPriorityLabel(value)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            </div>
            <div className="flex justify-end">
              <Button
                type="submit"
                disabled={
                  submitBusy ||
                  !form.title.trim() ||
                  !form.assigneeId ||
                  !form.packageEndDate
                }
              >
                {submitBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {t.appointments_package_follow_up_schedule}
              </Button>
            </div>
          </form>
        ) : null}
      </div>
    </section>
  );
}

const MemoizedAppointmentDoctorFollowUpSection = memo(
  AppointmentDoctorFollowUpSection,
);
const MemoizedAppointmentPackageEndSection = memo(
  AppointmentPackageEndSection,
);

export {
  MemoizedAppointmentDoctorFollowUpSection,
  MemoizedAppointmentPackageEndSection,
};
