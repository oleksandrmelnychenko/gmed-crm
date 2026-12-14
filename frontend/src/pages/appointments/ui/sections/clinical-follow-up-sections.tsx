import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  type FormEvent,
  type SetStateAction,
} from "react";

import { ClipboardList, ClipboardPenLine, FileHeart, ListChecks, LoaderCircle, Plus } from "lucide-react";

import { Button } from "@/components/ui/button";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import type { ColumnDef } from "@/components/data-table/types";
import {
  AppointmentRemindersTable,
  AppointmentTasksTable,
} from "@/pages/appointments/ui/shared/follow-up-tables";
import { CONFIRMED_DISMISS_REASON } from "@/components/ui/dismissal-guard";
import { Input } from "@/components/ui/input";
import {
  CountBadge,
  EmptyCell,
  Section,
} from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import {
  appointmentFilterControlClassName,
  appointmentSelectControlClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import {
  CLOSED_WITHOUT_COMPLETION_BADGE_CLASS,
  useClosureLabels,
} from "@/pages/appointments/model/closure";
import { shiftLocalDateTime } from "@/pages/appointments/model/date-time";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  blankFindingsFollowUpForm,
  blankIncomingDataForm,
} from "@/pages/appointments/model/form-factories";
import {
  FINDINGS_CHECKLIST_PREFIX,
  FINDINGS_FOLLOW_UP_PREFIX,
  INCOMING_DATA_CHECKLIST_PREFIX,
  INCOMING_DATA_PREFIX,
  TASK_PRIORITY_OPTIONS,
} from "@/pages/appointments/model/constants";
import {
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import {
  useAppointmentFormatters,
} from "@/pages/appointments/model/runtime-formatters";
import {
  appointmentAnchorDateTime,
  toRfc3339,
} from "@/pages/appointments/model/workflow-helpers";
import type {
  AppointmentDetail,
  ChecklistItem,
  FindingsFollowUpArtifact,
  FindingsFollowUpFormState,
  IncomingDataCategory,
  IncomingDataFormState,
  IncomingDataSource,
  ReminderEntry,
  StaffOption,
  TaskEntry,
} from "@/pages/appointments/model/types";
import {
  AppointmentClinicalToggleCard,
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";

const clinicalInputClassName = appointmentFilterControlClassName;
const clinicalSelectClassName = appointmentSelectControlClassName;
const clinicalTextareaClassName = appointmentTextareaControlClassName;

function withEllipsis(value: string) {
  return value.endsWith("...") || value.endsWith("…") ? value : `${value}…`;
}

function hasIncomingDataFormChanges(
  form: IncomingDataFormState,
  initial: IncomingDataFormState,
) {
  return (
    form.source !== initial.source ||
    form.category !== initial.category ||
    form.assigneeId !== initial.assigneeId ||
    form.dueAt !== initial.dueAt ||
    form.notes !== initial.notes ||
    form.requiresCaseUpdate !== initial.requiresCaseUpdate ||
    form.requiresPatientFollowUp !== initial.requiresPatientFollowUp ||
    form.createTask !== initial.createTask ||
    form.taskPriority !== initial.taskPriority
  );
}

function hasFindingsFollowUpFormChanges(
  form: FindingsFollowUpFormState,
  initial: FindingsFollowUpFormState,
) {
  return (
    form.artifact !== initial.artifact ||
    form.assigneeId !== initial.assigneeId ||
    form.dueAt !== initial.dueAt ||
    form.notes !== initial.notes ||
    form.translationRequired !== initial.translationRequired ||
    form.sendToPatient !== initial.sendToPatient ||
    form.createTask !== initial.createTask ||
    form.taskPriority !== initial.taskPriority
  );
}

function isConfirmedDismiss(
  eventDetails?: AppointmentEditorSheetOpenChangeDetails,
) {
  return (
    (eventDetails as { reason?: string } | undefined)?.reason ===
    CONFIRMED_DISMISS_REASON
  );
}

type AppointmentIncomingDataSectionProps = {
  detail: AppointmentDetail;
  checklist: ChecklistItem[];
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  assignees: StaffOption[];
  defaultAssigneeId: string;
  canCreateTasks: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
};

type SectionStateAction<TState> =
  | { type: "patch"; value: Partial<TState> }
  | { type: "update"; updater: (state: TState) => TState };

function sectionStateReducer<TState>(
  state: TState,
  action: SectionStateAction<TState>,
): TState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    default:
      return state;
  }
}

function createSectionFieldAction<TState, K extends keyof TState>(
  field: K,
  value: SetStateAction<TState[K]>,
): SectionStateAction<TState> {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (current: TState[K]) => TState[K])(currentValue)
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}

type IncomingDataSectionState = {
  form: IncomingDataFormState;
  submitBusy: boolean;
  actionBusy: string;
  composerOpen: boolean;
};

type FindingsFollowUpSectionState = {
  form: FindingsFollowUpFormState;
  submitBusy: boolean;
  actionBusy: string;
  composerOpen: boolean;
};

const getChecklistItemId = (item: ChecklistItem) => item.id;

function useAppointmentIncomingDataSectionContent({
  detail,
  checklist,
  reminders,
  tasks,
  assignees,
  defaultAssigneeId,
  canCreateTasks,
  onRefresh,
  onError,
}: AppointmentIncomingDataSectionProps) {
  const {
    appointmentText,
    checklistPhaseLabel,
    incomingDataCategoryLabel,
    incomingDataSourceLabel,
    roleLabel,
    taskPriorityLabel,
  } = useAppointmentLabels();
  const { closedWithoutCompletionLabel } = useClosureLabels();
  const {
    formatAppointmentDateTimeLabel: formatDateTimeLabel,
    formatAppointmentSlotLabel: slotLabel,
  } = useAppointmentFormatters();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const { staffGo } = useStaffNavigate();
  const buildDefaultForm = useCallback(
    (
      assigneeIdArg?: string,
      dueAtArg?: string,
      sourceArg?: IncomingDataSource,
    ) => {
      const assigneeId = assigneeIdArg ?? defaultAssigneeId;
      const dueAt =
        dueAtArg ??
        shiftLocalDateTime(appointmentAnchorDateTime(detail), {
          days: 2,
        });
      const source: IncomingDataSource =
        sourceArg ?? (detail.interpreter_id ? "interpreter" : "doctor");
      return blankIncomingDataForm(assigneeId, dueAt, source);
    },
    [defaultAssigneeId, detail],
  );
  const [{ form, submitBusy, actionBusy, composerOpen }, dispatchIncomingState] =
    useReducer(
      sectionStateReducer<IncomingDataSectionState>,
      undefined,
      () => ({
        form: buildDefaultForm(),
        submitBusy: false,
        actionBusy: "",
        composerOpen: false,
      }),
    );
  const setForm = (value: SetStateAction<IncomingDataFormState>) =>
    dispatchIncomingState(
      createSectionFieldAction<IncomingDataSectionState, "form">("form", value),
    );
  const setSubmitBusy = (value: SetStateAction<boolean>) =>
    dispatchIncomingState(
      createSectionFieldAction<IncomingDataSectionState, "submitBusy">(
        "submitBusy",
        value,
      ),
    );
  const setActionBusy = (value: SetStateAction<string>) =>
    dispatchIncomingState(
      createSectionFieldAction<IncomingDataSectionState, "actionBusy">(
        "actionBusy",
        value,
      ),
    );
  const setComposerOpen = (value: SetStateAction<boolean>) =>
    dispatchIncomingState(
      createSectionFieldAction<IncomingDataSectionState, "composerOpen">(
        "composerOpen",
        value,
      ),
    );
  const openChecklistCount = checklist.filter((item) => !item.is_completed).length;
  const intakeStateLabel =
    openChecklistCount === 0 && checklist.length > 0
      ? appointmentText("appointments_intake_clear")
      : appointmentText("appointments_open_count", {
          count: openChecklistCount,
        });
  const caseUpdateLabel = appointmentText("appointments_case_update_required");
  const patientFollowUpLabel = appointmentText("appointments_patient_follow_up_required");
  const intakeComposerTitle = appointmentText("appointments_create_intake_follow_up");
  const defaultIncomingForm = buildDefaultForm();
  const incomingComposerDirty = hasIncomingDataFormChanges(
    form,
    defaultIncomingForm,
  );

  useEffect(() => {
    dispatchIncomingState({
      type: "patch",
      value: {
        form: buildDefaultForm(),
        submitBusy: false,
        actionBusy: "",
        composerOpen: false,
      },
    });
  }, [buildDefaultForm]);

  function resetIncomingComposerForm() {
    setForm(buildDefaultForm());
    setSubmitBusy(false);
  }

  function discardIncomingComposerForm() {
    resetIncomingComposerForm();
    setComposerOpen(false);
  }

  function handleIncomingComposerOpenChange(
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    setComposerOpen(open);
    if (
      !open &&
      (!incomingComposerDirty ||
        !eventDetails ||
        isConfirmedDismiss(eventDetails))
    ) {
      resetIncomingComposerForm();
    }
  }

  const intakeChecklistPagination = useDataTablePagination(
    checklist,
    checklist.map((item) => item.id).join(":"),
  );

  const intakeChecklistColumns = useMemo<ColumnDef<ChecklistItem>[]>(
    () => [
      {
        id: "item",
        label: appointmentText("appointments_checklist"),
        accessor: (item) =>
          item.item_text.replace(`${INCOMING_DATA_CHECKLIST_PREFIX} `, ""),
        filterType: "text",
        sortable: true,
        required: true,
        width: 380,
        render: (item) => (
          <span
            className={cn(
              "block truncate text-xs font-medium text-foreground",
              item.is_completed && "text-muted-foreground line-through",
            )}
            title={item.item_text.replace(`${INCOMING_DATA_CHECKLIST_PREFIX} `, "")}
          >
            {item.item_text.replace(`${INCOMING_DATA_CHECKLIST_PREFIX} `, "")}
          </span>
        ),
      },
      {
        id: "phase",
        label: tr.orders_phase,
        accessor: (item) => checklistPhaseLabel(item.phase),
        filterType: "enum",
        filterOptions: (rows) =>
          [...new Set(rows.map((item) => checklistPhaseLabel(item.phase)))].map(
            (label) => ({ value: label, label }),
          ),
        sortable: true,
        width: 160,
        render: (item) => (
          <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] text-foreground">
            {checklistPhaseLabel(item.phase)}
          </span>
        ),
      },
      {
        id: "status",
        label: tr.users_status,
        accessor: (item) =>
          closedWithoutCompletionLabel(item)
          ?? (item.is_completed ? tr.common_completed : tr.common_pending),
        filterType: "enum",
        filterOptions: [
          { value: tr.common_completed, label: tr.common_completed },
          { value: tr.common_pending, label: tr.common_pending },
        ],
        sortable: true,
        width: 220,
        render: (item) => closedWithoutCompletionLabel(item) ? (
          <span className={CLOSED_WITHOUT_COMPLETION_BADGE_CLASS}>
            {closedWithoutCompletionLabel(item)}
          </span>
        ) : (
          <span
            className={cn(
              "inline-flex rounded-full border px-2 py-0.5 font-mono text-[10px] font-medium",
              item.is_completed
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-amber-200 bg-amber-50 text-amber-700",
            )}
          >
            {item.is_completed
              ? `${tr.common_completed} ${formatDateTimeLabel(item.completed_at)}`
              : tr.common_pending}
          </span>
        ),
      },
    ],
    [
      appointmentText,
      checklistPhaseLabel,
      closedWithoutCompletionLabel,
      formatDateTimeLabel,
      tr,
    ],
  );

  async function completeChecklistItem(itemId: string) {
    setActionBusy(`check:${itemId}`);
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ ok: boolean }>(
          `/appointments/${detail.id}/checklist/${itemId}/complete`,
          { method: "POST" },
        );
        onRefresh();
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_complete_item"),
          ),
        );
      },
      () => {
        setActionBusy("");
      },
    );
  }

  function openChatDraft() {
    if (!form.assigneeId) return;
    const assignee = assignees.find((item) => item.id === form.assigneeId);
    if (!assignee) return;

    const draftParts = [
      appointmentText("appointments_incoming_data_chat_title", {
        patientPid: detail.patient_pid,
        title: detail.title,
      }),
      appointmentText("appointments_description_source", {
        source: incomingDataSourceLabel(form.source),
      }),
      appointmentText("appointments_description_category", {
        category: incomingDataCategoryLabel(form.category),
      }),
      form.requiresCaseUpdate ? caseUpdateLabel : "",
      form.requiresPatientFollowUp ? patientFollowUpLabel : "",
      form.notes.trim() || "",
    ].filter(Boolean);

    const params = new URLSearchParams({
      peer: assignee.id,
      name: assignee.name,
      role: assignee.role,
    });
    staffGo(`/chat?${params.toString()}`, {
      state: { chatDraft: draftParts.join("\n"), chatDraftPeerId: assignee.id },
    });
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!form.assigneeId || !form.dueAt) return;

    const title = `${INCOMING_DATA_PREFIX} ${appointmentText(
      "appointments_incoming_data_followup_title",
      {
        category: incomingDataCategoryLabel(form.category),
        source: incomingDataSourceLabel(form.source),
      },
    )}`;
    const description = [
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
      appointmentText("appointments_description_source", {
        source: incomingDataSourceLabel(form.source),
      }),
      appointmentText("appointments_description_category", {
        category: incomingDataCategoryLabel(form.category),
      }),
      form.requiresCaseUpdate ? caseUpdateLabel : "",
      form.requiresPatientFollowUp ? patientFollowUpLabel : "",
      form.notes.trim() || "",
    ]
      .filter(Boolean)
      .join("\n");
    const checklistItems = [
      `${INCOMING_DATA_CHECKLIST_PREFIX} ${appointmentText("appointments_incoming_data_checklist_review")}`,
      form.requiresCaseUpdate
        ? `${INCOMING_DATA_CHECKLIST_PREFIX} ${appointmentText("appointments_incoming_data_checklist_apply_update")}`
        : "",
      form.requiresPatientFollowUp
        ? `${INCOMING_DATA_CHECKLIST_PREFIX} ${appointmentText("appointments_incoming_data_checklist_patient_followup")}`
        : "",
    ].filter(Boolean);

    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
        const requests: Array<Promise<unknown>> = [
          apiFetch<{ id: string }>(`/appointments/${detail.id}/reminders`, {
            method: "POST",
            body: JSON.stringify({
              user_id: form.assigneeId,
              remind_at: toRfc3339(form.dueAt),
              title,
              description,
            }),
          }),
          ...checklistItems.map((item) =>
            apiFetch<{ id: string }>(`/appointments/${detail.id}/checklist`, {
              method: "POST",
              body: JSON.stringify({
                phase: "followup",
                item_text: item,
              }),
            }),
          ),
        ];

        if (form.createTask && canCreateTasks) {
          requests.push(
            apiFetch<{ id: string }>("/tasks", {
              method: "POST",
              body: JSON.stringify({
                title,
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
            shiftLocalDateTime(form.dueAt, { days: 2 }),
            form.source,
          ),
        );
        setComposerOpen(false);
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
    <div className="space-y-4">
      <Section
        icon={FileHeart}
        title={appointmentText("appointments_incoming_medical_data")}
        accessory={<CountBadge>{intakeStateLabel}</CountBadge>}
      >
        {null}
      </Section>

      <div className="space-y-4">
        <DataTableSurface
          rows={intakeChecklistPagination.pagedRows}
          columns={intakeChecklistColumns}
          rowId={getChecklistItemId}
          dictionary={tr}
          emptyState={
            <EmptyCell>
              {appointmentText("appointments_no_intake_checklist_has_been_created_for_this_appointmen")}
            </EmptyCell>
          }
          toolbarStart={
            <>
              <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={ClipboardList}>{appointmentText("appointments_intake_checklist")}</SectionHeading>
              </span>
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
            </>
          }
          toolbarAfter={
            <DataTablePager
              pageIndex={intakeChecklistPagination.pageIndex}
              pageSize={intakeChecklistPagination.pageSize}
              totalPages={intakeChecklistPagination.totalPages}
              totalRows={intakeChecklistPagination.totalRows}
              previousLabel={t.pagination_previous}
              nextLabel={t.pagination_next}
              onPageChange={intakeChecklistPagination.onPageChange}
            />
          }
          rowActions={(item) =>
            item.is_completed ? null : (
              <Button
                type="button"
                variant="outline"
                size="xs"
                className="shrink-0"
                disabled={Boolean(actionBusy)}
                onClick={() => void completeChecklistItem(item.id)}
              >
                {actionBusy === `check:${item.id}` ? (
                  <LoaderCircle className="size-3.5 animate-spin" />
                ) : null}
                {appointmentText("appointments_complete")}
              </Button>
            )
          }
          rowActionsWidth={130}
        />

        <div className="space-y-4">
          <AppointmentRemindersTable
            reminders={reminders}
            title={appointmentText("appointments_reminders")}
            emptyText={appointmentText("appointments_no_reminders_or_tasks_exist_in_this_intake_flow_yet")}
            toolbarExtra={
              <Button
                type="button"
                size="sm"
                className="h-8 shrink-0 rounded-lg gap-1.5"
                onClick={() => setComposerOpen(true)}
              >
                <Plus className="size-3.5" />
                {intakeComposerTitle}
              </Button>
            }
          />
          <AppointmentTasksTable
            tasks={tasks}
            title={appointmentText("appointments_tasks")}
            emptyText={appointmentText("appointments_no_reminders_or_tasks_exist_in_this_intake_flow_yet")}
          />
        </div>
      </div>

      <AppointmentEditorSheet
        icon={ClipboardPenLine}
        open={composerOpen}
        onOpenChange={handleIncomingComposerOpenChange}
        dirty={incomingComposerDirty}
        title={intakeComposerTitle}
        description={appointmentText("appointments_create_reminders_checklist_items_and_if_needed_a_linked")}
        onSubmit={handleSubmit}
        footer={
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={discardIncomingComposerForm}
            >
              {t.common_cancel}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              disabled={submitBusy || !form.assigneeId || !form.dueAt}
            >
              {submitBusy ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : null}
              {appointmentText("appointments_start_intake_flow")}
            </Button>
          </>
        }
      >
        <div className="grid gap-4 md:grid-cols-2">
          <Field label={tr.documents_source}>
            <NativeComboboxSelect
              value={form.source}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  source: event.target.value as IncomingDataSource,
                }))
              }
              className={clinicalSelectClassName}
            >
              <option value="patient">{incomingDataSourceLabel("patient")}</option>
              <option value="doctor">{incomingDataSourceLabel("doctor")}</option>
              <option value="clinic">{incomingDataSourceLabel("clinic")}</option>
              <option value="interpreter">
                {incomingDataSourceLabel("interpreter")}
              </option>
              <option value="external_lab">
                {incomingDataSourceLabel("external_lab")}
              </option>
              <option value="other">{incomingDataSourceLabel("other")}</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={tr.documents_category}>
            <NativeComboboxSelect
              value={form.category}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  category: event.target.value as IncomingDataCategory,
                }))
              }
              className={clinicalSelectClassName}
            >
              <option value="medical_update">
                {incomingDataCategoryLabel("medical_update")}
              </option>
              <option value="diagnosis">{incomingDataCategoryLabel("diagnosis")}</option>
              <option value="medication">
                {incomingDataCategoryLabel("medication")}
              </option>
              <option value="symptom">{incomingDataCategoryLabel("symptom")}</option>
              <option value="lab_result">
                {incomingDataCategoryLabel("lab_result")}
              </option>
              <option value="imaging">{incomingDataCategoryLabel("imaging")}</option>
              <option value="recommendation">
                {incomingDataCategoryLabel("recommendation")}
              </option>
              <option value="risk_flag">
                {incomingDataCategoryLabel("risk_flag")}
              </option>
              <option value="other">{incomingDataCategoryLabel("other")}</option>
            </NativeComboboxSelect>
          </Field>
        </div>

        <div className="grid gap-4 md:grid-cols-2">
          <Field label={t.patients_assign_owner}>
            <NativeComboboxSelect
              value={form.assigneeId}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  assigneeId: event.target.value,
                }))
              }
              className={clinicalSelectClassName}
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
          <Field label={appointmentText("appointments_due_at")}>
            <Input
              type="datetime-local"
              value={form.dueAt}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  dueAt: event.target.value,
                }))
              }
              className={clinicalInputClassName}
              required
            />
          </Field>
        </div>

        <Field label={tr.patients_notes}>
          <textarea
            value={form.notes}
            onChange={(event) =>
              setForm((current) => ({ ...current, notes: event.target.value }))
            }
            className={clinicalTextareaClassName}
            rows={5}
            placeholder={withEllipsis(tr.patients_notes)}
          />
        </Field>

        <div className="grid gap-3 md:grid-cols-2">
          <AppointmentClinicalToggleCard
            checked={form.requiresCaseUpdate}
            title={caseUpdateLabel}
            onChange={(checked) =>
              setForm((current) => ({
                ...current,
                requiresCaseUpdate: checked,
              }))
            }
          />
          <AppointmentClinicalToggleCard
            checked={form.requiresPatientFollowUp}
            title={patientFollowUpLabel}
            onChange={(checked) =>
              setForm((current) => ({
                ...current,
                requiresPatientFollowUp: checked,
              }))
            }
          />
        </div>

        <div className="grid gap-4 md:grid-cols-[minmax(0,1fr)_180px]">
          <AppointmentClinicalToggleCard
            checked={form.createTask}
            title={appointmentText("appointments_create_linked_task")}
            onChange={(checked) =>
              setForm((current) => ({
                ...current,
                createTask: checked,
              }))
            }
          />
          <Field
            label={appointmentText("appointments_task_priority")}
          >
            <NativeComboboxSelect
              value={form.taskPriority}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  taskPriority: event.target.value,
                }))
              }
              className={clinicalSelectClassName}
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
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            disabled={!form.assigneeId}
            onClick={openChatDraft}
          >
            {appointmentText("appointments_open_chat_draft")}
          </Button>
        </div>
      </AppointmentEditorSheet>
    </div>
  );
}

function AppointmentIncomingDataSection(...args: Parameters<typeof useAppointmentIncomingDataSectionContent>) {
  return useAppointmentIncomingDataSectionContent(...args);
}

type AppointmentFindingsSectionProps = {
  detail: AppointmentDetail;
  checklist: ChecklistItem[];
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  assignees: StaffOption[];
  defaultAssigneeId: string;
  canCreateTasks: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
};

function useAppointmentFindingsSectionContent({
  detail,
  checklist,
  reminders,
  tasks,
  assignees,
  defaultAssigneeId,
  canCreateTasks,
  onRefresh,
  onError,
}: AppointmentFindingsSectionProps) {
  const {
    appointmentText,
    checklistPhaseLabel,
    findingsArtifactLabel,
    roleLabel,
    taskPriorityLabel,
  } = useAppointmentLabels();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { closedWithoutCompletionLabel } = useClosureLabels();
  const {
    formatAppointmentDateTimeLabel: formatDateTimeLabel,
    formatAppointmentSlotLabel: slotLabel,
  } = useAppointmentFormatters();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const { staffGo } = useStaffNavigate();
  const buildDefaultForm = useCallback(
    (
      assigneeIdArg?: string,
      dueAtArg?: string,
      artifactArg?: FindingsFollowUpArtifact,
    ) => {
      const assigneeId = assigneeIdArg ?? defaultAssigneeId;
      const dueAt =
        dueAtArg ??
        shiftLocalDateTime(appointmentAnchorDateTime(detail), {
          days: 3,
        });
      const artifact: FindingsFollowUpArtifact =
        artifactArg ?? (detail.doctor_id ? "arztbrief" : "written_findings");
      return blankFindingsFollowUpForm(assigneeId, dueAt, artifact);
    },
    [defaultAssigneeId, detail],
  );
  const [{ form, submitBusy, actionBusy, composerOpen }, dispatchFindingsState] =
    useReducer(
      sectionStateReducer<FindingsFollowUpSectionState>,
      undefined,
      () => ({
        form: buildDefaultForm(),
        submitBusy: false,
        actionBusy: "",
        composerOpen: false,
      }),
    );
  const setForm = (value: SetStateAction<FindingsFollowUpFormState>) =>
    dispatchFindingsState(
      createSectionFieldAction<FindingsFollowUpSectionState, "form">("form", value),
    );
  const setSubmitBusy = (value: SetStateAction<boolean>) =>
    dispatchFindingsState(
      createSectionFieldAction<FindingsFollowUpSectionState, "submitBusy">(
        "submitBusy",
        value,
      ),
    );
  const setActionBusy = (value: SetStateAction<string>) =>
    dispatchFindingsState(
      createSectionFieldAction<FindingsFollowUpSectionState, "actionBusy">(
        "actionBusy",
        value,
      ),
    );
  const setComposerOpen = (value: SetStateAction<boolean>) =>
    dispatchFindingsState(
      createSectionFieldAction<FindingsFollowUpSectionState, "composerOpen">(
        "composerOpen",
        value,
      ),
    );
  const translationRequiredLabel = appointmentText("appointments_written_translation_required");
  const sendToPatientLabel = appointmentText("appointments_send_package_to_patient");
  const findingsComposerTitle = appointmentText("appointments_create_findings_follow_up");
  const defaultFindingsForm = buildDefaultForm();
  const findingsComposerDirty = hasFindingsFollowUpFormChanges(
    form,
    defaultFindingsForm,
  );

  useEffect(() => {
    dispatchFindingsState({
      type: "patch",
      value: {
        form: buildDefaultForm(),
        submitBusy: false,
        actionBusy: "",
        composerOpen: false,
      },
    });
  }, [buildDefaultForm]);

  function resetFindingsComposerForm() {
    setForm(buildDefaultForm());
    setSubmitBusy(false);
  }

  function discardFindingsComposerForm() {
    resetFindingsComposerForm();
    setComposerOpen(false);
  }

  function handleFindingsComposerOpenChange(
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    setComposerOpen(open);
    if (
      !open &&
      (!findingsComposerDirty ||
        !eventDetails ||
        isConfirmedDismiss(eventDetails))
    ) {
      resetFindingsComposerForm();
    }
  }

  async function completeChecklistItem(itemId: string) {
    setActionBusy(`check:${itemId}`);
    await runWithErrorHandling(
      async () => {
        await apiFetch<{ ok: boolean }>(
          `/appointments/${detail.id}/checklist/${itemId}/complete`,
          { method: "POST" },
        );
        onRefresh();
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_complete_item"),
          ),
        );
      },
      () => {
        setActionBusy("");
      },
    );
  }

  const findingsChecklistPagination = useDataTablePagination(
    checklist,
    checklist.map((item) => item.id).join(":"),
  );

  const findingsChecklistColumns = useMemo<ColumnDef<ChecklistItem>[]>(
    () => [
      {
        id: "item",
        label: appointmentText("appointments_checklist"),
        accessor: (item) =>
          item.item_text.replace(`${FINDINGS_CHECKLIST_PREFIX} `, ""),
        filterType: "text",
        sortable: true,
        required: true,
        width: 380,
        render: (item) => (
          <span
            className={cn(
              "block truncate text-xs font-medium text-foreground",
              item.is_completed && "text-muted-foreground line-through",
            )}
            title={item.item_text.replace(`${FINDINGS_CHECKLIST_PREFIX} `, "")}
          >
            {item.item_text.replace(`${FINDINGS_CHECKLIST_PREFIX} `, "")}
          </span>
        ),
      },
      {
        id: "phase",
        label: tr.orders_phase,
        accessor: (item) => checklistPhaseLabel(item.phase),
        filterType: "enum",
        filterOptions: (rows) =>
          [...new Set(rows.map((item) => checklistPhaseLabel(item.phase)))].map(
            (label) => ({ value: label, label }),
          ),
        sortable: true,
        width: 160,
        render: (item) => (
          <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] text-foreground">
            {checklistPhaseLabel(item.phase)}
          </span>
        ),
      },
      {
        id: "status",
        label: tr.users_status,
        accessor: (item) =>
          closedWithoutCompletionLabel(item)
          ?? (item.is_completed ? tr.common_completed : tr.common_pending),
        filterType: "enum",
        filterOptions: [
          { value: tr.common_completed, label: tr.common_completed },
          { value: tr.common_pending, label: tr.common_pending },
        ],
        sortable: true,
        width: 220,
        render: (item) => closedWithoutCompletionLabel(item) ? (
          <span className={CLOSED_WITHOUT_COMPLETION_BADGE_CLASS}>
            {closedWithoutCompletionLabel(item)}
          </span>
        ) : (
          <span
            className={cn(
              "inline-flex rounded-full border px-2 py-0.5 font-mono text-[10px] font-medium",
              item.is_completed
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-amber-200 bg-amber-50 text-amber-700",
            )}
          >
            {item.is_completed
              ? `${tr.common_completed} ${formatDateTimeLabel(item.completed_at)}`
              : tr.common_pending}
          </span>
        ),
      },
    ],
    [
      appointmentText,
      checklistPhaseLabel,
      closedWithoutCompletionLabel,
      formatDateTimeLabel,
      tr,
    ],
  );

  function openChatDraft() {
    if (!form.assigneeId) return;
    const assignee = assignees.find((item) => item.id === form.assigneeId);
    if (!assignee) return;

    const draftParts = [
      appointmentText("appointments_findings_chat_title", {
        patientPid: detail.patient_pid,
        title: detail.title,
      }),
      appointmentText("appointments_findings_chat_expected", {
        artifact: findingsArtifactLabel(form.artifact),
      }),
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
      form.translationRequired ? translationRequiredLabel : "",
      form.sendToPatient ? sendToPatientLabel : "",
      form.notes.trim() || "",
    ].filter(Boolean);

    const params = new URLSearchParams({
      peer: assignee.id,
      name: assignee.name,
      role: assignee.role,
    });
    staffGo(`/chat?${params.toString()}`, {
      state: { chatDraft: draftParts.join("\n"), chatDraftPeerId: assignee.id },
    });
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!form.assigneeId || !form.dueAt) return;

    const artifactLabel = findingsArtifactLabel(form.artifact);
    const title = `${FINDINGS_FOLLOW_UP_PREFIX} ${artifactLabel}`;
    const description = [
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
      form.translationRequired ? translationRequiredLabel : "",
      form.sendToPatient ? sendToPatientLabel : "",
      form.notes.trim() || "",
    ]
      .filter(Boolean)
      .join("\n");
    const checklistItems = [
      `${FINDINGS_CHECKLIST_PREFIX} ${appointmentText("appointments_findings_checklist_await", {
        artifact: artifactLabel,
      })}`,
      `${FINDINGS_CHECKLIST_PREFIX} ${appointmentText("appointments_findings_checklist_review", {
        artifact: artifactLabel,
      })}`,
      form.translationRequired
        ? `${FINDINGS_CHECKLIST_PREFIX} ${appointmentText("appointments_findings_checklist_translation_completed")}`
        : "",
      form.sendToPatient
        ? `${FINDINGS_CHECKLIST_PREFIX} ${appointmentText("appointments_findings_checklist_sent_to_patient")}`
        : "",
    ].filter(Boolean);

    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
        const requests: Array<Promise<unknown>> = [
          apiFetch<{ id: string }>(`/appointments/${detail.id}/reminders`, {
            method: "POST",
            body: JSON.stringify({
              user_id: form.assigneeId,
              remind_at: toRfc3339(form.dueAt),
              title,
              description,
            }),
          }),
          ...checklistItems.map((item) =>
            apiFetch<{ id: string }>(`/appointments/${detail.id}/checklist`, {
              method: "POST",
              body: JSON.stringify({
                phase: "followup",
                item_text: item,
              }),
            }),
          ),
        ];

        if (form.createTask && canCreateTasks) {
          requests.push(
            apiFetch<{ id: string }>("/tasks", {
              method: "POST",
              body: JSON.stringify({
                title,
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
            form.artifact,
          ),
        );
        setComposerOpen(false);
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
    <div className="space-y-4">
      <div className="space-y-4">
        <DataTableSurface
          rows={findingsChecklistPagination.pagedRows}
          columns={findingsChecklistColumns}
          rowId={getChecklistItemId}
          dictionary={tr}
          emptyState={
            <EmptyCell>
              {appointmentText("appointments_no_findings_checklist_has_been_created_for_this_appointm")}
            </EmptyCell>
          }
          toolbarStart={
            <>
              <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={ListChecks}>{appointmentText("appointments_follow_up_checklist")}</SectionHeading>
              </span>
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
            </>
          }
          toolbarAfter={
            <DataTablePager
              pageIndex={findingsChecklistPagination.pageIndex}
              pageSize={findingsChecklistPagination.pageSize}
              totalPages={findingsChecklistPagination.totalPages}
              totalRows={findingsChecklistPagination.totalRows}
              previousLabel={t.pagination_previous}
              nextLabel={t.pagination_next}
              onPageChange={findingsChecklistPagination.onPageChange}
            />
          }
          rowActions={(item) =>
            item.is_completed ? null : (
              <Button
                type="button"
                variant="outline"
                size="xs"
                className="shrink-0"
                disabled={Boolean(actionBusy)}
                onClick={() => void completeChecklistItem(item.id)}
              >
                {actionBusy === `check:${item.id}` ? (
                  <LoaderCircle className="size-3.5 animate-spin" />
                ) : null}
                {appointmentText("appointments_complete")}
              </Button>
            )
          }
          rowActionsWidth={130}
        />

        <AppointmentRemindersTable
          reminders={reminders}
          title={appointmentText("appointments_reminders")}
          emptyText={appointmentText("appointments_no_reminders_or_tasks_exist_in_this_findings_follow_up_y")}
          toolbarExtra={
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 rounded-lg gap-1.5"
              onClick={() => setComposerOpen(true)}
            >
              <Plus className="size-3.5" />
              {findingsComposerTitle}
            </Button>
          }
        />
        <AppointmentTasksTable
          tasks={tasks}
          title={appointmentText("appointments_tasks")}
          emptyText={appointmentText("appointments_no_reminders_or_tasks_exist_in_this_findings_follow_up_y")}
        />
      </div>

      <AppointmentEditorSheet
        icon={FileHeart}
        open={composerOpen}
        onOpenChange={handleFindingsComposerOpenChange}
        dirty={findingsComposerDirty}
        title={findingsComposerTitle}
        description={appointmentText("appointments_control_the_request_translation_and_delivery_of_findings")}
        onSubmit={handleSubmit}
        footer={
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={discardFindingsComposerForm}
            >
              {t.common_cancel}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              disabled={submitBusy || !form.assigneeId || !form.dueAt}
            >
              {submitBusy ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : null}
              {appointmentText("appointments_start_follow_up")}
            </Button>
          </>
        }
      >
        <Field
          label={appointmentText("appointments_expected_document")}
        >
          <NativeComboboxSelect
            value={form.artifact}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                artifact: event.target.value as FindingsFollowUpArtifact,
              }))
            }
            className={clinicalSelectClassName}
          >
            <option value="arztbrief">{findingsArtifactLabel("arztbrief")}</option>
            <option value="written_findings">
              {findingsArtifactLabel("written_findings")}
            </option>
            <option value="both">{findingsArtifactLabel("both")}</option>
          </NativeComboboxSelect>
        </Field>

        <div className="grid gap-4 md:grid-cols-2">
          <Field label={t.patients_assign_owner}>
            <NativeComboboxSelect
              value={form.assigneeId}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  assigneeId: event.target.value,
                }))
              }
              className={clinicalSelectClassName}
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
          <Field label={appointmentText("appointments_due_at")}>
            <Input
              type="datetime-local"
              value={form.dueAt}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  dueAt: event.target.value,
                }))
              }
              className={clinicalInputClassName}
              required
            />
          </Field>
        </div>

        <Field label={tr.patients_notes}>
          <textarea
            value={form.notes}
            onChange={(event) =>
              setForm((current) => ({ ...current, notes: event.target.value }))
            }
            className={clinicalTextareaClassName}
            rows={5}
            placeholder={withEllipsis(tr.patients_notes)}
          />
        </Field>

        <div className="grid gap-3 md:grid-cols-2">
          <AppointmentClinicalToggleCard
            checked={form.translationRequired}
            title={translationRequiredLabel}
            onChange={(checked) =>
              setForm((current) => ({
                ...current,
                translationRequired: checked,
              }))
            }
          />
          <AppointmentClinicalToggleCard
            checked={form.sendToPatient}
            title={sendToPatientLabel}
            onChange={(checked) =>
              setForm((current) => ({
                ...current,
                sendToPatient: checked,
              }))
            }
          />
        </div>

        <div className="grid gap-4 md:grid-cols-[minmax(0,1fr)_180px]">
          <AppointmentClinicalToggleCard
            checked={form.createTask}
            title={appointmentText("appointments_create_linked_task")}
            onChange={(checked) =>
              setForm((current) => ({
                ...current,
                createTask: checked,
              }))
            }
          />
          <Field
            label={appointmentText("appointments_task_priority")}
          >
            <NativeComboboxSelect
              value={form.taskPriority}
              onChange={(event) =>
                setForm((current) => ({
                  ...current,
                  taskPriority: event.target.value,
                }))
              }
              className={clinicalSelectClassName}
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
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            disabled={!form.assigneeId}
            onClick={openChatDraft}
          >
            {appointmentText("appointments_open_chat_draft")}
          </Button>
        </div>
      </AppointmentEditorSheet>
    </div>
  );
}

function AppointmentFindingsSection(...args: Parameters<typeof useAppointmentFindingsSectionContent>) {
  return useAppointmentFindingsSectionContent(...args);
}

export const MemoizedAppointmentIncomingDataSection = memo(
  AppointmentIncomingDataSection,
);
export const MemoizedAppointmentFindingsSection = memo(
  AppointmentFindingsSection,
);
