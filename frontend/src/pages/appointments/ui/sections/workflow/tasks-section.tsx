import { memo, useState, type FormEvent } from "react";
import { ClipboardPlus, LoaderCircle, Plus } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { AppointmentTasksTable } from "@/pages/appointments/ui/shared/follow-up-tables";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { appointmentSlateInputClassName } from "@/pages/appointments/appearance/surface-appearance";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { blankTaskForm } from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  buildTaskDefaultDueDate,
  toRfc3339,
} from "@/pages/appointments/model/workflow-helpers";
import type {
  AppointmentDetail,
  StaffOption,
  TaskEntry,
  TaskFormState,
} from "@/pages/appointments/model/types";
import { TASK_PRIORITY_OPTIONS } from "@/pages/appointments/model/constants";
import {
  appointmentTaskStatusOptions,
  appointmentTaskStatusRequest,
} from "@/pages/appointments/model/task-status";
import {
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";
import {
  hasTaskFormChanges,
  isConfirmedDismiss,
  selectClassName,
  textareaClassName,
  withEllipsis,
  WorkflowSheetBody,
  WorkflowSheetSection,
} from "./shared";

export type AppointmentTasksSectionProps = {
  detail: AppointmentDetail;
  tasks: TaskEntry[];
  assignableStaff: StaffOption[];
  canCreateTasks: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
};

type TaskFormSetter = (
  value: TaskFormState | ((current: TaskFormState) => TaskFormState),
) => void;

export function AppointmentTasksSection(props: AppointmentTasksSectionProps) {
  const resetKey = [
    props.detail.id,
    props.detail.interpreter_id ?? "",
    props.detail.owner_user_id ?? "",
    props.assignableStaff[0]?.id ?? "",
    buildTaskDefaultDueDate(props.detail),
  ].join("|");

  return <AppointmentTasksSectionContent key={resetKey} {...props} />;
}

function AppointmentTasksSectionContent({
  detail,
  tasks,
  assignableStaff,
  canCreateTasks,
  onRefresh,
  onError,
}: AppointmentTasksSectionProps) {
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { appointmentText, taskStatusLabel } = useAppointmentLabels();
  const { t } = useLang();
  const { user } = useAuth();
  const resolveDefaultTaskAssignee = () => {
    const candidates = [detail.interpreter_id, detail.owner_user_id];
    for (const candidate of candidates) {
      if (candidate && assignableStaff.some((member) => member.id === candidate)) {
        return candidate;
      }
    }
    return assignableStaff[0]?.id ?? "";
  };
  const [form, setForm] = useState<TaskFormState>(() =>
    blankTaskForm(resolveDefaultTaskAssignee(), buildTaskDefaultDueDate(detail)),
  );
  const [sheetOpen, setSheetOpen] = useState(false);
  const [submitBusy, setSubmitBusy] = useState(false);
  const [actionBusy, setActionBusy] = useState("");
  function buildDefaultTaskForm() {
    return blankTaskForm(
      resolveDefaultTaskAssignee(),
      buildTaskDefaultDueDate(detail),
    );
  }

  const defaultTaskForm = buildDefaultTaskForm();
  const taskFormDirty = hasTaskFormChanges(form, defaultTaskForm);

  function resetTaskForm() {
    setForm(buildDefaultTaskForm());
  }

  function handleTaskSheetOpenChange(
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    setSheetOpen(open);
    if (
      !open &&
      (!taskFormDirty ||
        !eventDetails ||
        isConfirmedDismiss(eventDetails))
    ) {
      resetTaskForm();
      setSubmitBusy(false);
    }
  }

  async function handleTaskSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ id: string }>("/tasks", {
          method: "POST",
          body: JSON.stringify({
            title: form.title.trim(),
            description: form.description.trim() || null,
            assigned_to: form.assignedTo,
            patient_id: detail.patient_id,
            order_id: detail.order_id,
            appointment_id: detail.id,
            due_date: form.dueDate ? toRfc3339(form.dueDate) : null,
            priority: form.priority,
          }),
        });
        resetTaskForm();
        setSheetOpen(false);
        onRefresh();
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_create_task"),
          ),
        );
      },
      () => {
        setSubmitBusy(false);
      },
    );
  }

  async function handleTaskStatus(task: TaskEntry, status: string) {
    setActionBusy(`task:${task.id}:${status}`);
    await runWithErrorHandling(
      async () => {
        const request = appointmentTaskStatusRequest(task, status);
        await apiFetch<unknown>(request.path, {
          method: "POST",
          body: JSON.stringify(request.body),
        });
        onRefresh();
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_update_task"),
          ),
        );
      },
      () => {
        setActionBusy("");
      },
    );
  }

  return (
    <>
      <AppointmentTasksTable
        tasks={tasks}
        title={appointmentText("appointments_operational_tasks")}
        emptyText={appointmentText("appointments_no_operational_tasks_exist_for_this_appointment_yet")}
        toolbarExtra={
          canCreateTasks ? (
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 rounded-lg gap-1.5"
              onClick={() => setSheetOpen(true)}
            >
              <Plus className="size-3.5" />
              {t.appointments_workflow_add_task}
            </Button>
          ) : undefined
        }
        rowActions={(task) => {
          const statusOptions = appointmentTaskStatusOptions(task, user?.id, user?.role);
          return (
            <NativeComboboxSelect
              value={task.status}
              aria-label={t.users_status}
              disabled={Boolean(actionBusy) || statusOptions.length <= 1}
              onClick={(event) => event.stopPropagation()}
              onChange={(event) => {
                const nextStatus = event.target.value;
                if (nextStatus && nextStatus !== task.status) {
                  void handleTaskStatus(task, nextStatus);
                }
              }}
              className="h-7 w-[150px] rounded-md bg-field text-xs"
            >
              {statusOptions.map((status) => (
                <option key={status} value={status}>
                  {taskStatusLabel(status)}
                </option>
              ))}
            </NativeComboboxSelect>
          );
        }}
        rowActionsWidth={170}
      />

      {canCreateTasks ? (
        <AppointmentTaskEditorSheet
          assignableStaff={assignableStaff}
          form={form}
          open={sheetOpen}
          dirty={taskFormDirty}
          submitBusy={submitBusy}
          setForm={setForm}
          onOpenChange={handleTaskSheetOpenChange}
          onSubmit={handleTaskSubmit}
        />
      ) : null}
    </>
  );
}

function AppointmentTaskEditorSheet({
  assignableStaff,
  dirty,
  form,
  open,
  submitBusy,
  setForm,
  onOpenChange,
  onSubmit,
}: {
  assignableStaff: StaffOption[];
  dirty: boolean;
  form: TaskFormState;
  open: boolean;
  submitBusy: boolean;
  setForm: TaskFormSetter;
  onOpenChange: (
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  const { appointmentText, roleLabel, taskPriorityLabel } = useAppointmentLabels();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;

  return (
    <AppointmentEditorSheet
      icon={ClipboardPlus}
      open={open}
      onOpenChange={onOpenChange}
      dirty={dirty}
      title={t.appointments_workflow_add_task}
      maxWidthClassName="sm:max-w-[760px]"
      onSubmit={onSubmit}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={() => onOpenChange(false)}
          >
            {t.common_cancel}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 rounded-lg gap-1.5"
            disabled={submitBusy || !form.title.trim() || !form.assignedTo}
          >
            {submitBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {t.appointments_workflow_add_task}
          </Button>
        </>
      }
    >
      <WorkflowSheetBody>
        <WorkflowSheetSection icon={ClipboardPlus} title={t.appointments_workflow_add_task}>
          <div className="grid gap-4 md:grid-cols-2">
            <Field compact label={tr.appointments_title_col}>
              <Input
                value={form.title}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    title: event.target.value,
                  }))
                }
                placeholder={withEllipsis(tr.appointments_title_col)}
                className={appointmentSlateInputClassName}
                required
              />
            </Field>
            <Field compact label={appointmentText("patients_owner")}>
              <NativeComboboxSelect
                value={form.assignedTo}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    assignedTo: event.target.value,
                  }))
                }
                className={selectClassName}
                required
              >
                <option value="">{tr.common_not_set}</option>
                {assignableStaff.map((member) => (
                  <option key={member.id} value={member.id}>
                    {member.name} · {roleLabel(member.role)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            <Field compact label={appointmentText("patients_due_date")}>
              <Input
                type="datetime-local"
                value={form.dueDate}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    dueDate: event.target.value,
                  }))
                }
                className={appointmentSlateInputClassName}
              />
            </Field>
            <Field compact label={appointmentText("patients_priority")}>
              <NativeComboboxSelect
                value={form.priority}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    priority: event.target.value,
                  }))
                }
                className={selectClassName}
              >
                {TASK_PRIORITY_OPTIONS.map((priority) => (
                  <option key={priority} value={priority}>
                    {taskPriorityLabel(priority)}
                  </option>
                ))}
              </NativeComboboxSelect>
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
                placeholder={withEllipsis(tr.patients_notes)}
              />
            </Field>
          </div>
        </WorkflowSheetSection>
      </WorkflowSheetBody>
    </AppointmentEditorSheet>
  );
}

export const MemoizedAppointmentTasksSection = memo(AppointmentTasksSection);
