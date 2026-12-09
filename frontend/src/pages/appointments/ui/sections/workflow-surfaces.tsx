import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  memo,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type FormEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import {
  BellRing,
  Check,
  CheckCircle2,
  ClipboardCheck,
  ClipboardPlus,
  Languages,
  ListChecks,
  ListPlus,
  LoaderCircle,
  MessageCircle,
  MessageCircleQuestion,
  Plus,
  X,
  type LucideIcon,
} from "lucide-react";

import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import {
  AppointmentRemindersTable,
  AppointmentTasksTable,
} from "@/pages/appointments/ui/shared/follow-up-tables";
import { CONFIRMED_DISMISS_REASON } from "@/components/ui/dismissal-guard";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import {
  Banner,
  Section,
  tokens,
} from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import {
  followUpReminderStoredNote,
  followUpReminderStoredTitle,
  localizeTaskTitle,
} from "@/lib/task-labels";
import { canRemindAboutAppointment } from "@/pages/appointments/model/staff-roles";
import {
  fetchPatientInterpreterHistory,
  fetchInterpreterSuggestions,
  setInterpreterPreference,
  type InterpreterHistoryItem,
  type InterpreterPreference,
  type InterpreterSuggestion,
} from "@/lib/api/clinical";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  buildAppointmentWorkflowSummary,
  canCompleteAppointmentReminder,
} from "@/pages/appointments/model/selectors";
import { InterpreterSuggestionsPanel } from "@/pages/appointments/ui/sections/interpreter-suggestions-panel";
import {
  appointmentSelectControlClassName,
  appointmentSlateInputClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import {
  futureCompletionTargets,
  isAppointmentCompletionTooEarly,
  isClosedAppointmentStatus,
  visibleInterpreterResponse,
} from "@/pages/appointments/model/completion-rules";
import {
  CLOSED_WITHOUT_COMPLETION_BADGE_CLASS,
  useClosureLabels,
} from "@/pages/appointments/model/closure";
import { shiftLocalDateTime } from "@/pages/appointments/model/date-time";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  interpreterResponseBadgeClassName,
} from "@/pages/appointments/appearance/status-appearance";
import {
  blankChecklistForm,
  blankReminderForm,
  blankTaskForm,
  defaultCompletionPlan,
  statusActionKey,
} from "@/pages/appointments/model/form-factories";
import {
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import {
  useAppointmentFormatters,
} from "@/pages/appointments/model/runtime-formatters";
import {
  recurringStatusTargetsForScope,
  useRecurrenceLabels,
} from "@/pages/appointments/model/recurrence";
import {
  appointmentAnchorDateTime,
  buildTaskDefaultDueDate,
  toRfc3339,
} from "@/pages/appointments/model/workflow-helpers";
import type {
  AppointmentDetail,
  AppointmentPermissions,
  AppointmentRecurringActionScope,
  AppointmentStatus,
  ChecklistFormState,
  ChecklistItem,
  HandoffStakeholder,
  InterpreterOption,
  InterpreterResponse,
  ReminderEntry,
  ReminderFormState,
  ReportSummary,
  StaffOption,
  TaskEntry,
  TaskFormState,
} from "@/pages/appointments/model/types";
import { assignableInterpreterOptions } from "@/pages/appointments/model/types";
import {
  billingReversalRequestFromError,
  requestAppointmentBillingReversal,
} from "@/pages/appointments/model/billing-reversal-request";
import {
  CHECKLIST_PHASES,
  FOLLOW_UP_PRESETS,
  INTERPRETER_RESPONSE_OPTIONS,
  STATUS_OPTIONS,
  TASK_PRIORITY_OPTIONS,
} from "@/pages/appointments/model/constants";
import {
  appointmentTaskStatusOptions,
  appointmentTaskStatusRequest,
} from "@/pages/appointments/model/task-status";
import {
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";

const selectClassName = appointmentSelectControlClassName;
const textareaClassName = appointmentTextareaControlClassName;

const APPOINTMENT_STATUS_RANK: Partial<Record<AppointmentStatus, number>> = {
  planned: 0,
  confirmed: 1,
  in_progress: 2,
  completed: 3,
};

function canTransitionAppointmentStatus(
  current: AppointmentStatus,
  target: AppointmentStatus,
) {
  if (current === target) return true;
  if (current === "completed" || current === "cancelled") return false;
  if (target === "cancelled") return true;
  const currentRank = APPOINTMENT_STATUS_RANK[current];
  const targetRank = APPOINTMENT_STATUS_RANK[target];
  return currentRank !== undefined && targetRank !== undefined && targetRank >= currentRank;
}

function withEllipsis(value: string | null | undefined) {
  const normalized = String(value ?? "").trim();
  if (!normalized) return "";
  return /[.…]$/u.test(normalized) ? normalized : `${normalized}…`;
}

function hasChecklistFormChanges(form: ChecklistFormState) {
  const initial = blankChecklistForm();
  return form.phase !== initial.phase || form.itemText !== initial.itemText;
}

function hasReminderFormChanges(form: ReminderFormState) {
  const initial = blankReminderForm();
  return (
    form.userId !== initial.userId ||
    form.remindAt !== initial.remindAt ||
    form.title !== initial.title ||
    form.description !== initial.description
  );
}

function hasTaskFormChanges(form: TaskFormState, initial: TaskFormState) {
  return (
    form.title !== initial.title ||
    form.description !== initial.description ||
    form.assignedTo !== initial.assignedTo ||
    form.dueDate !== initial.dueDate ||
    form.priority !== initial.priority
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

function WorkflowSheetBody({ children }: { children: ReactNode }) {
  return <div className="space-y-4 rounded-xl">{children}</div>;
}

function WorkflowSheetSection({
  icon,
  title,
  children,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3 className="inline-flex items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </h3>
      {children}
    </section>
  );
}

function WorkflowEmptyState({
  title,
  description,
}: {
  title: ReactNode;
  description?: ReactNode;
}) {
  return (
    <div className={cn("rounded-xl px-6 py-10 text-center", tokens.surface.dashed)}>
      <h3 className="text-base font-semibold text-foreground">{title}</h3>
      {description ? (
        <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">
          {description}
        </p>
      ) : null}
    </div>
  );
}

type AppointmentWorkflowTabProps = {
  detail: AppointmentDetail;
  detailReport: ReportSummary | null;
  staff: StaffOption[];
  patientAssigneeIds: ReadonlySet<string>;
  interpreters: InterpreterOption[];
  currentUserId?: string;
  permissions: AppointmentPermissions;
  handoffStakeholders: HandoffStakeholder[];
  followUpAssigneeId: string;
  setFollowUpAssigneeId: (value: string) => void;
  openChecklistCount: number;
  openTaskCount: number;
  pendingReminderCount: number;
  interpreterReportReady: boolean;
  completionWarnings: string[];
  checklistItems: ChecklistItem[];
  reminders: ReminderEntry[];
  tasks: TaskEntry[];
  taskAssignableStaff: StaffOption[];
  editAppointmentSection?: ReactNode;
  onRefresh: () => void;
  onError: (message: string) => void;
  onNotice: (message: string) => void;
  /** The status buttons stand in the page header: the tab does not repeat them. */
  statusInHeader?: boolean;
  /** The response card already stands at the top of the overview tab for an assigned interpreter. */
  interpreterInOverview?: boolean;
};

type AppointmentWorkflowOverviewSectionProps = {
  checklistProgressValue: string;
  completionWarnings: string[];
  interpreterGateDescription: string;
  interpreterGateValue: string;
  workflowSummary: ReturnType<typeof buildAppointmentWorkflowSummary>;
};

function AppointmentWorkflowOverviewSection({
  completionWarnings,
}: AppointmentWorkflowOverviewSectionProps) {
  const { appointmentText } = useAppointmentLabels();
  if (completionWarnings.length === 0) return null;
  return (
    <Banner tone="warning" withIcon>
      <div className="space-y-1">
        <p className="font-medium">
          {appointmentText("appointments_operational_blockers_remain_before_closure")}
        </p>
        {completionWarnings.map((warning) => (
          <p key={warning}>{warning}</p>
        ))}
      </div>
    </Banner>
  );
}

function AppointmentWorkflowTab({
  detail,
  detailReport,
  staff,
  patientAssigneeIds,
  interpreters,
  currentUserId,
  permissions,
  handoffStakeholders,
  followUpAssigneeId,
  setFollowUpAssigneeId,
  openChecklistCount,
  openTaskCount,
  pendingReminderCount,
  interpreterReportReady,
  completionWarnings,
  checklistItems,
  reminders,
  tasks,
  taskAssignableStaff,
  editAppointmentSection,
  onRefresh,
  onError,
  onNotice,
  statusInHeader = false,
  interpreterInOverview = false,
}: AppointmentWorkflowTabProps) {
  const { appointmentText, reportApprovalLabel } = useAppointmentLabels();
  const { user } = useAuth();
  const actorUserId = currentUserId ?? user?.id;
  const isOwnInterpreterAssignment =
    Boolean(detail.interpreter_id) && detail.interpreter_id === actorUserId;
  const isCeoOnBehalfAssignment =
    user?.role === "ceo" &&
    Boolean(detail.interpreter_id) &&
    !isOwnInterpreterAssignment;
  const showCompletionSection = permissions.canManageStatus;
  const showStatusSection = permissions.canManageStatus && !statusInHeader;
  const showScheduleSection = permissions.canEditSchedule;
  const showInterpreterSection =
    permissions.canAssignInterpreter ||
    (!interpreterInOverview &&
      permissions.canRespondToAssignment &&
      (isOwnInterpreterAssignment || isCeoOnBehalfAssignment));
  const showChecklistSection = permissions.canViewChecklist;
  const showReminderSection = permissions.canViewReminders;
  const showTaskSection = permissions.canViewTasks;

  const workflowSummary = useMemo(
    () =>
      buildAppointmentWorkflowSummary({
        showCompletionSection,
        showStatusSection,
        showScheduleSection,
        showInterpreterSection,
        showChecklistSection,
        showReminderSection,
        showTaskSection,
        checklistTotalCount: checklistItems.length,
        openChecklistCount,
        openTaskCount,
        pendingReminderCount,
        interpreterRequired: Boolean(detail.interpreter_id),
        interpreterReady: interpreterReportReady,
      }),
    [
      checklistItems.length,
      detail.interpreter_id,
      interpreterReportReady,
      openChecklistCount,
      openTaskCount,
      pendingReminderCount,
      showChecklistSection,
      showCompletionSection,
      showInterpreterSection,
      showReminderSection,
      showScheduleSection,
      showStatusSection,
      showTaskSection,
    ],
  );

  const showTransitionLane = workflowSummary.transitionSurfaceCount > 0;
  const showLogisticsLane = workflowSummary.logisticsSurfaceCount > 0;
  const showBacklogLane = workflowSummary.backlogSurfaceCount > 0;

  const checklistProgressValue = checklistItems.length
    ? `${workflowSummary.checklistCompletedCount}/${checklistItems.length}`
    : appointmentText("appointments_none");
  const interpreterGateValue =
    workflowSummary.interpreterGate === "not_required"
      ? appointmentText("appointments_not_required")
      : workflowSummary.interpreterGate === "ready"
        ? appointmentText("appointments_approved")
        : appointmentText("appointments_pending_2");
  const interpreterGateDescription =
    workflowSummary.interpreterGate === "not_required"
      ? appointmentText("appointments_no_interpreter_linked_to_this_appointment")
      : detailReport
        ? reportApprovalLabel(detailReport.approval_status)
        : appointmentText("appointments_report_or_approval_is_still_pending");

  return (
    <>
      <AppointmentWorkflowOverviewSection
        checklistProgressValue={checklistProgressValue}
        completionWarnings={completionWarnings}
        interpreterGateDescription={interpreterGateDescription}
        interpreterGateValue={interpreterGateValue}
        workflowSummary={workflowSummary}
      />
      {showTransitionLane ? (
        <div>
          <div className="grid gap-3 xl:grid-cols-2">
            {showCompletionSection ? (
              <div className="xl:col-span-2">
                <MemoizedAppointmentCompletionSection
                  detail={detail}
                  detailReport={detailReport}
                  handoffStakeholders={handoffStakeholders}
                  openChecklistCount={openChecklistCount}
                  openTaskCount={openTaskCount}
                  pendingReminderCount={pendingReminderCount}
                  interpreterReportReady={interpreterReportReady}
                  followUpAssigneeId={followUpAssigneeId}
                  setFollowUpAssigneeId={setFollowUpAssigneeId}
                  showStatusToggle={showStatusSection}
                  statusInHeader={statusInHeader}
                  onRefresh={onRefresh}
                  onError={onError}
                  onNotice={onNotice}
                />
              </div>
            ) : null}
            {showStatusSection && !showCompletionSection ? (
              <div className="xl:col-span-2">
                <MemoizedAppointmentStatusSection
                  detail={detail}
                  openChecklistCount={openChecklistCount}
                  onError={onError}
                />
              </div>
            ) : null}
          </div>
        </div>
      ) : null}

      {showLogisticsLane ? (
        <div>
          <div className="grid gap-3">
            {showScheduleSection ? editAppointmentSection : null}
            {showInterpreterSection ? (
              <MemoizedAppointmentInterpreterSection
                detail={detail}
                interpreters={interpreters}
                currentUserId={currentUserId}
                canAssign={permissions.canAssignInterpreter}
                canRespond={permissions.canRespondToAssignment}
                onRefresh={onRefresh}
                onError={onError}
              />
            ) : null}
          </div>
        </div>
      ) : null}

      {showBacklogLane ? (
        <div>
          <div className="space-y-4">
            {showChecklistSection ? (
              <MemoizedAppointmentChecklistSection
                detail={detail}
                items={checklistItems}
                readOnly={!permissions.canManageChecklist}
                onRefresh={onRefresh}
                onError={onError}
              />
            ) : null}

            {showReminderSection || showTaskSection ? (
              <div className="grid gap-3">
                {showReminderSection ? (
                  <MemoizedAppointmentRemindersSection
                    detail={detail}
                    reminders={reminders}
                    staff={staff}
                    patientAssigneeIds={patientAssigneeIds}
                    canManageReminders={permissions.canManageReminders}
                    currentUserId={currentUserId}
                    onRefresh={onRefresh}
                    onError={onError}
                  />
                ) : null}
                {showTaskSection ? (
                  <MemoizedAppointmentTasksSection
                    detail={detail}
                    tasks={tasks}
                    assignableStaff={taskAssignableStaff}
                    canCreateTasks={permissions.canCreateTasks}
                    onRefresh={onRefresh}
                    onError={onError}
                  />
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
      ) : null}
    </>
  );
}

type InterpreterSectionState = {
  assignInterpreterId: string;
  assignmentSheetOpen: boolean;
  /** Why the last assignment failed, shown inside the dialog. */
  assignError: string | null;
  busyAction: string;
  suggestions: InterpreterSuggestion[];
  suggestionsLoading: boolean;
  suggestionsError: string | null;
  history: InterpreterHistoryItem[];
  historyLoading: boolean;
  historyError: string | null;
  preferenceSavingId: string | null;
  interpreterContextNonce: number;
};

type InterpreterSectionAction =
  | { type: "patch"; value: Partial<InterpreterSectionState> }
  | { type: "suggestions-start" }
  | { type: "suggestions-disabled" }
  | { type: "suggestions-success"; items: InterpreterSuggestion[] }
  | { type: "suggestions-error"; message: string }
  | { type: "history-start" }
  | { type: "history-disabled" }
  | { type: "history-success"; items: InterpreterHistoryItem[] }
  | { type: "history-error"; message: string }
  | { type: "interpreter-context-bump" };

function createInterpreterSectionState(detail: AppointmentDetail): InterpreterSectionState {
  return {
    assignInterpreterId: detail.interpreter_id ?? "",
    assignmentSheetOpen: false,
    assignError: null,
    busyAction: "",
    suggestions: [],
    suggestionsLoading: false,
    suggestionsError: null,
    history: [],
    historyLoading: false,
    historyError: null,
    preferenceSavingId: null,
    interpreterContextNonce: 0,
  };
}

function interpreterSectionReducer(
  state: InterpreterSectionState,
  action: InterpreterSectionAction,
): InterpreterSectionState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "suggestions-start":
      return { ...state, suggestionsLoading: true, suggestionsError: null };
    case "suggestions-disabled":
      return { ...state, suggestions: [], suggestionsLoading: false, suggestionsError: null };
    case "suggestions-success":
      return { ...state, suggestions: action.items, suggestionsLoading: false };
    case "suggestions-error":
      return {
        ...state,
        suggestions: [],
        suggestionsError: action.message,
        suggestionsLoading: false,
      };
    case "history-start":
      return { ...state, historyLoading: true, historyError: null };
    case "history-disabled":
      return { ...state, history: [], historyLoading: false, historyError: null };
    case "history-success":
      return { ...state, history: action.items, historyLoading: false };
    case "history-error":
      return {
        ...state,
        history: [],
        historyError: action.message,
        historyLoading: false,
      };
    case "interpreter-context-bump":
      return {
        ...state,
        interpreterContextNonce: state.interpreterContextNonce + 1,
      };
    default:
      return state;
  }
}

function AppointmentInterpreterSection({
  detail,
  interpreters,
  currentUserId,
  canAssign,
  canRespond,
  onRefresh,
  onError,
}: {
  detail: AppointmentDetail;
  interpreters: InterpreterOption[];
  currentUserId?: string;
  canAssign: boolean;
  canRespond: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
}) {
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { formatScheduleConflictError } = useScheduleWarnings();
  const { appointmentText } = useAppointmentLabels();
  const { user } = useAuth();
  const actorUserId = currentUserId ?? user?.id;
  const hasAssignedInterpreter = Boolean(detail.interpreter_id);
  const isOwnAssignment = hasAssignedInterpreter && detail.interpreter_id === actorUserId;
  // The CEO may accept or decline in another assigned interpreter's place
  // (matching OrderInterpretersByDay and POST /appointments/:id/interpreter-response).
  const isOnBehalf =
    user?.role === "ceo" && hasAssignedInterpreter && !isOwnAssignment;
  const showResponseControls =
    canRespond &&
    detail.status !== "cancelled" &&
    (isOwnAssignment || isOnBehalf);
  const [
    {
      assignInterpreterId,
      busyAction,
      suggestions,
      suggestionsLoading,
      suggestionsError,
      history,
      historyLoading,
      historyError,
      preferenceSavingId,
      interpreterContextNonce,
      assignmentSheetOpen,
      assignError,
    },
    dispatchInterpreterState,
  ] = useReducer(interpreterSectionReducer, detail, createInterpreterSectionState);

  useEffect(() => {
    dispatchInterpreterState({
      type: "patch",
      value: {
        assignInterpreterId: detail.interpreter_id ?? "",
        assignmentSheetOpen: false,
        assignError: null,
        busyAction: "",
      },
    });
  }, [detail.id, detail.interpreter_id]);

  useEffect(() => {
    if (!canAssign || detail.is_blocked) {
      dispatchInterpreterState({ type: "suggestions-disabled" });
      return;
    }

    let cancelled = false;
    dispatchInterpreterState({ type: "suggestions-start" });

    fetchInterpreterSuggestions(detail.id)
      .then((items) => {
        if (cancelled) return;
        dispatchInterpreterState({ type: "suggestions-success", items });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        dispatchInterpreterState({
          type: "suggestions-error",
          message: appointmentActionErrorMessage(
            error,
            appointmentText(
              "appointments_failed_to_load_interpreter_suggestions",
            ),
          ),
        });
      });

    return () => {
      cancelled = true;
    };
  }, [canAssign, detail.id, detail.is_blocked, interpreterContextNonce]);

  useEffect(() => {
    if (!canAssign || detail.is_blocked || !detail.patient_id) {
      dispatchInterpreterState({ type: "history-disabled" });
      return;
    }

    let cancelled = false;
    dispatchInterpreterState({ type: "history-start" });

    fetchPatientInterpreterHistory(detail.patient_id)
      .then((items) => {
        if (cancelled) return;
        dispatchInterpreterState({ type: "history-success", items });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        dispatchInterpreterState({
          type: "history-error",
          message: appointmentActionErrorMessage(
            error,
            appointmentText("appointments_error_load_interpreter_history"),
          ),
        });
      });

    return () => {
      cancelled = true;
    };
  }, [canAssign, detail.is_blocked, detail.patient_id, interpreterContextNonce]);

  async function handleSetInterpreterPreference(
    interpreterId: string,
    preference: InterpreterPreference,
  ) {
    if (!detail.patient_id) return;
    dispatchInterpreterState({
      type: "patch",
      value: { preferenceSavingId: interpreterId },
    });
    try {
      await setInterpreterPreference(detail.patient_id, {
        interpreter_id: interpreterId,
        preference,
      });
      dispatchInterpreterState({ type: "interpreter-context-bump" });
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_error_save_interpreter_preference"),
        ),
      );
    } finally {
      dispatchInterpreterState({
        type: "patch",
        value: { preferenceSavingId: null },
      });
    }
  }

  async function handleAssignInterpreter(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!assignInterpreterId && !detail.interpreter_id) return;
    dispatchInterpreterState({
      type: "patch",
      value: { busyAction: "assign", assignError: null },
    });
    try {
      await apiFetch<{ ok: boolean }>(
        `/appointments/${detail.id}/assign-interpreter`,
        {
          method: "POST",
          body: JSON.stringify({ interpreter_id: assignInterpreterId || null }),
        },
      );
      dispatchInterpreterState({
        type: "patch",
        value: { assignmentSheetOpen: false },
      });
      onRefresh();
    } catch (error) {
      // Shown inside the still-open dialog, with the clashing visit of a 409
      // (concierge QA 2026-11-12, E F2), not on the page behind it.
      dispatchInterpreterState({
        type: "patch",
        value: {
          assignError: formatScheduleConflictError(
            error,
            appointmentText("appointments_failed_to_assign_interpreter"),
          ),
        },
      });
    } finally {
      dispatchInterpreterState({ type: "patch", value: { busyAction: "" } });
    }
  }

  async function handleInterpreterResponse(response: InterpreterResponse, comment: string) {
    dispatchInterpreterState({
      type: "patch",
      value: { busyAction: `response:${response}` },
    });
    try {
      await apiFetch<{ ok: boolean }>(
        `/appointments/${detail.id}/interpreter-response`,
        {
          method: "POST",
          body: JSON.stringify({
            response,
            ...(response === "accepted" || !comment ? {} : { comment }),
          }),
        },
      );
      onRefresh();
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_submit_response"),
        ),
      );
    } finally {
      dispatchInterpreterState({ type: "patch", value: { busyAction: "" } });
    }
  }

  return (
    <>
      {canAssign && !detail.is_blocked ? (
        <InterpreterAssignmentManagement
          assignInterpreterId={assignInterpreterId}
          assignmentSheetOpen={assignmentSheetOpen}
          assignError={assignError}
          busyAction={busyAction}
          detail={detail}
          history={history}
          historyError={historyError}
          historyLoading={historyLoading}
          interpreters={interpreters}
          preferenceSavingId={preferenceSavingId}
          suggestions={suggestions}
          suggestionsError={suggestionsError}
          suggestionsLoading={suggestionsLoading}
          onAssign={handleAssignInterpreter}
          onOpenChange={(open) =>
            dispatchInterpreterState({
              type: "patch",
              value: { assignmentSheetOpen: open, assignError: null },
            })
          }
          onSelect={(value) =>
            dispatchInterpreterState({
              type: "patch",
              value: { assignInterpreterId: value },
            })
          }
          onSetPreference={handleSetInterpreterPreference}
        />
      ) : null}
      {/* A cancelled visit asks for no answer (concierge QA 2026-11-12, E F6). */}
      {showResponseControls ? (
        // The assignee answers on a page that is otherwise read-only for them.
        <WritableScope>
          <InterpreterResponseControls
            key={`${detail.id}:${detail.interpreter_id ?? ""}`}
            busyAction={busyAction}
            closed={isClosedAppointmentStatus(detail.status)}
            interpreterResponse={detail.interpreter_response}
            savedComment={detail.interpreter_response_comment ?? null}
            onBehalf={isOnBehalf}
            interpreterName={detail.interpreter_name}
            onResponse={handleInterpreterResponse}
          />
        </WritableScope>
      ) : null}
    </>
  );
}

function InterpreterAssignmentManagement({
  assignInterpreterId,
  assignmentSheetOpen,
  assignError,
  busyAction,
  detail,
  history,
  historyError,
  historyLoading,
  interpreters,
  preferenceSavingId,
  suggestions,
  suggestionsError,
  suggestionsLoading,
  onAssign,
  onOpenChange,
  onSelect,
  onSetPreference,
}: {
  assignInterpreterId: string;
  assignmentSheetOpen: boolean;
  assignError: string | null;
  busyAction: string;
  detail: AppointmentDetail;
  history: InterpreterHistoryItem[];
  historyError: string | null;
  historyLoading: boolean;
  interpreters: InterpreterOption[];
  preferenceSavingId: string | null;
  suggestions: InterpreterSuggestion[];
  suggestionsError: string | null;
  suggestionsLoading: boolean;
  onAssign: (event: FormEvent<HTMLFormElement>) => void;
  onOpenChange: (open: boolean) => void;
  onSelect: (value: string) => void;
  onSetPreference: (
    interpreterId: string,
    preference: InterpreterPreference,
  ) => void | Promise<void>;
}) {
  const { appointmentText, responseLabel, roleLabel } = useAppointmentLabels();
  const { t, lang } = useLang();

  const interpreterAssignmentColumns = useMemo<ColumnDef<AppointmentDetail>[]>(
    () => [
      {
        id: "interpreter",
        label: appointmentText("appointments_interpreter"),
        accessor: (row) => row.interpreter_name ?? "",
        required: true,
        width: 260,
        render: (row) => (
          <span className="block truncate font-mono text-xs font-medium text-foreground">
            {row.interpreter_name ?? t.common_not_set}
          </span>
        ),
      },
      {
        id: "role",
        label: t.users_role,
        accessor: () => appointmentText("appointments_interpreter"),
        width: 170,
        render: () => (
          <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] font-medium text-foreground">
            {appointmentText("appointments_interpreter")}
          </span>
        ),
      },
      {
        id: "response",
        label: t.users_status,
        accessor: (row) => {
          const response = visibleInterpreterResponse(
            row.status,
            row.interpreter_response ?? "pending",
          );
          return response ? responseLabel(response) : "";
        },
        width: 190,
        render: (row) => {
          const response = visibleInterpreterResponse(
            row.status,
            row.interpreter_response ?? "pending",
          );
          return response ? (
            <span
              className={cn(
                "inline-flex rounded-full border px-2 py-0.5 font-mono text-[10px] font-medium",
                interpreterResponseBadgeClassName(row.interpreter_response),
              )}
            >
              {responseLabel(response)}
            </span>
          ) : null;
        },
      },
      {
        // A column of its own: under the badge the row's fixed height cut one
        // of the two (owner 2026-11-28: the manager did not see the comment).
        id: "comment",
        label: lang === "de" ? "Kommentar des Dolmetschers" : "Комментарий переводчика",
        accessor: (row) => row.interpreter_response_comment ?? "",
        minWidth: 320,
        render: (row) => row.interpreter_response_comment ? (
          <span
            data-testid="interpreter-response-comment"
            className="line-clamp-2 whitespace-normal break-words text-xs leading-snug text-foreground"
            title={row.interpreter_response_comment}
          >
            {row.interpreter_response_comment}
          </span>
        ) : null,
      },
    ],
    [t, lang],
  );

  return (
    <section className="overflow-hidden rounded-lg border border-border/70 bg-card">
      <div className="relative z-30 flex flex-wrap items-center gap-1.5 border-b border-border/70 bg-card px-3 py-2">
        <span className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={Languages}>{appointmentText("appointments_interpreter_assignment")}</SectionHeading>
        </span>
        {/* A completed or cancelled appointment takes no new interpreter. */}
        {isClosedAppointmentStatus(detail.status) ? null : (
          <>
            <span aria-hidden className="mx-1 h-4 w-px shrink-0 bg-border" />
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 rounded-lg gap-1.5"
              onClick={() => onOpenChange(true)}
            >
              <Plus className="size-3.5" />
              {appointmentText("appointments_assign_interpreter")}
            </Button>
          </>
        )}
      </div>
      <DataTableSurface
        rows={detail.interpreter_id ? [detail] : []}
        columns={interpreterAssignmentColumns}
        rowId={(row) => row.interpreter_id ?? "interpreter"}
        dictionary={t as unknown as Record<string, string>}
        emptyState={
          <WorkflowEmptyState
            title={appointmentText("appointments_no_interpreter_linked_to_this_appointment")}
          />
        }
        surfaceClassName="rounded-none border-0 shadow-none"
      />

      <AppointmentEditorSheet
        icon={Languages}
        open={assignmentSheetOpen}
        onOpenChange={onOpenChange}
        title={appointmentText("appointments_interpreter_assignment")}
        maxWidthClassName="sm:max-w-[760px]"
        onSubmit={onAssign}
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
              disabled={(!assignInterpreterId && !detail.interpreter_id) || busyAction === "assign"}
            >
              {busyAction === "assign" ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : null}
              {!assignInterpreterId && detail.interpreter_id
                ? (t.common_remove ?? t.common_save)
                : appointmentText("appointments_assign_interpreter")}
            </Button>
          </>
        }
      >
        <WorkflowSheetBody>
          {assignError ? (
            <Banner tone="error" withIcon>
              {assignError}
            </Banner>
          ) : null}
          <WorkflowSheetSection
            icon={Languages}
            title={appointmentText("appointments_interpreter_assignment")}
          >
            <Field compact label={appointmentText("appointments_interpreter")}>
              <NativeComboboxSelect
                value={assignInterpreterId}
                onChange={(event) => onSelect(event.target.value)}
                className={selectClassName}
              >
                <option value="">{t.common_not_set}</option>
                {assignableInterpreterOptions(interpreters, assignInterpreterId).map((member) => (
                  <option key={member.id} value={member.id}>
                    {member.name} · {roleLabel(member.role)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
          </WorkflowSheetSection>
          <InterpreterSuggestionsPanel
            suggestions={suggestions}
            selectedInterpreterId={assignInterpreterId}
            loading={suggestionsLoading}
            error={suggestionsError ?? undefined}
            history={history}
            historyLoading={historyLoading}
            historyError={historyError ?? undefined}
            preferenceSavingId={preferenceSavingId}
            onSelect={onSelect}
            onSetPreference={(interpreterId, preference) =>
              void onSetPreference(interpreterId, preference)
            }
          />
        </WorkflowSheetBody>
      </AppointmentEditorSheet>
    </section>
  );
}

function InterpreterResponseControls({
  busyAction,
  closed,
  interpreterResponse,
  savedComment,
  onBehalf = false,
  interpreterName,
  onResponse,
}: {
  busyAction: string;
  /** Completed or cancelled: the server keeps the last answer. */
  closed: boolean;
  interpreterResponse: InterpreterResponse | null;
  savedComment: string | null;
  /** CEO answering in another assigned interpreter's place (accept/decline only). */
  onBehalf?: boolean;
  interpreterName?: string | null;
  onResponse: (response: InterpreterResponse, comment: string) => void | Promise<void>;
}) {
  const { appointmentText, responseLabel } = useAppointmentLabels();
  const { lang } = useLang();
  const de = lang === "de";
  const [comment, setComment] = useState(savedComment ?? "");
  useEffect(() => setComment(savedComment ?? ""), [savedComment]);
  const commentMissing = !comment.trim();
  const commentChanged = comment.trim() !== (savedComment ?? "").trim();
  // What the button does, not the state it leaves: «Подтверждено» beside
  // «Отклонено» read like two tabs, not like an answer to give (owner
  // 2026-11-28).
  const actions: Record<Exclude<InterpreterResponse, "pending">, { label: string; icon: LucideIcon }> = {
    accepted: { label: de ? "Annehmen" : "Принять", icon: Check },
    declined: { label: de ? "Ablehnen" : "Отклонить", icon: X },
    discussion_requested: { label: de ? "Rückfrage" : "Нужно обсудить", icon: MessageCircleQuestion },
  };
  const responseOptions = INTERPRETER_RESPONSE_OPTIONS.filter(
    (value): value is Exclude<InterpreterResponse, "pending"> =>
      value !== "pending" && (!onBehalf || value !== "discussion_requested"),
  );
  const answered = interpreterResponse && interpreterResponse !== "pending" ? interpreterResponse : null;
  // A completed visit waits for no answer any more (QA T2-29): it keeps the
  // last answer, or none, and offers no controls that can never work.
  const pendingStateLabel = closed
    ? de
      ? "Keine Antwort"
      : "Без ответа"
    : onBehalf
      ? de
        ? "Antwort steht aus"
        : "Ждёт ответа"
      : de
        ? "Antwort steht aus"
        : "Ждёт вашего ответа";
  const onBehalfLabel = interpreterName
    ? de
      ? `Im Namen von ${interpreterName} antworten`
      : `Ответить за переводчика: ${interpreterName}`
    : de
      ? "Im Namen des Dolmetschers antworten"
      : "Ответить за переводчика";
  return (
    <Section icon={MessageCircle} title={appointmentText("appointments_interpreter_response")}>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <StatusChip
          data-testid="interpreter-response-state"
          tone={
            answered === "accepted"
              ? "success"
              : answered === "declined"
                ? "error"
                : closed && !answered
                  ? "neutral"
                  : "warning"
          }
        >
          {answered ? responseLabel(answered) : pendingStateLabel}
        </StatusChip>
        {onBehalf && !closed ? (
          <span
            data-testid="interpreter-response-on-behalf"
            className="text-xs text-muted-foreground"
          >
            {onBehalfLabel}
          </span>
        ) : null}
      </div>
      {closed ? (
        savedComment?.trim() ? (
          <p
            data-testid="interpreter-response-saved-comment"
            className="whitespace-pre-wrap break-words text-sm text-muted-foreground"
          >
            {savedComment}
          </p>
        ) : null
      ) : (
        <>
          <div className="flex flex-wrap gap-2">
            {/* "pending" is the state before an answer, not an answer; on-behalf
                CEO answers only accept or decline (server rejects discussion_requested). */}
            {responseOptions.map((value) => {
              const Icon = actions[value].icon;
              const sameStateWithoutCommentChange =
                interpreterResponse === value && (value === "accepted" || !commentChanged);
              return (
                <Button
                  key={value}
                  type="button"
                  // The staff theme paints "default" and "outline" itself: the green
                  // button rides on "secondary".
                  variant={value === "accepted" ? "secondary" : value === "declined" ? "destructive" : "outline"}
                  className={value === "accepted" ? "bg-emerald-600 text-white hover:bg-emerald-700 focus-visible:ring-emerald-600/30" : undefined}
                  data-testid={`interpreter-response-${value}`}
                  aria-pressed={interpreterResponse === value}
                  disabled={
                    Boolean(busyAction)
                    || sameStateWithoutCommentChange
                    || (value === "discussion_requested" && commentMissing)
                  }
                  onClick={() => void onResponse(value, comment.trim())}
                >
                  {busyAction === `response:${value}` ? (
                    <LoaderCircle className="size-4 animate-spin" />
                  ) : (
                    <Icon aria-hidden="true" className="size-4" />
                  )}
                  {actions[value].label}
                </Button>
              );
            })}
          </div>
          <label className="mt-3 block space-y-1.5">
            <span className="text-xs font-medium text-muted-foreground">
              {onBehalf
                ? de
                  ? "Kommentar (bei Ablehnung)"
                  : "Комментарий (при отказе)"
                : appointmentText("appointments_interpreter_response_comment")}
            </span>
            <textarea
              value={comment}
              maxLength={1000}
              rows={3}
              className={textareaClassName}
              disabled={Boolean(busyAction)}
              onChange={(event) => setComment(event.target.value)}
              placeholder={
                onBehalf
                  ? de
                    ? "Grund für die Ablehnung (optional)"
                    : "Причина отказа (необязательно)"
                  : appointmentText("appointments_interpreter_response_comment_placeholder")
              }
            />
          </label>
        </>
      )}
    </Section>
  );
}

type ChecklistSectionState = {
  form: ChecklistFormState;
  sheetOpen: boolean;
  submitBusy: boolean;
  completingId: string;
};

type ChecklistSectionAction =
  | { type: "patch"; value: Partial<ChecklistSectionState> }
  | { type: "update"; updater: (state: ChecklistSectionState) => ChecklistSectionState };

const CHECKLIST_SECTION_INITIAL_STATE: ChecklistSectionState = {
  form: blankChecklistForm(),
  sheetOpen: false,
  submitBusy: false,
  completingId: "",
};

function checklistSectionReducer(
  state: ChecklistSectionState,
  action: ChecklistSectionAction,
): ChecklistSectionState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    default:
      return state;
  }
}

function createChecklistFieldAction<K extends keyof ChecklistSectionState>(
  field: K,
  value: SetStateAction<ChecklistSectionState[K]>,
): ChecklistSectionAction {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (current: ChecklistSectionState[K]) => ChecklistSectionState[K])(
              currentValue,
            )
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}

function AppointmentChecklistSection({
  detail,
  items,
  readOnly = false,
  onRefresh,
  onError,
}: {
  detail: AppointmentDetail;
  items: ChecklistItem[];
  /** Read without acting on it: the CEO assistant. */
  readOnly?: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
}) {
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { appointmentText, checklistPhaseLabel } = useAppointmentLabels();
  const { closedWithoutCompletionLabel } = useClosureLabels();
  const { formatAppointmentDateTimeLabel: formatDateTimeLabel } = useAppointmentFormatters();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const [{ form, sheetOpen, submitBusy, completingId }, dispatchChecklistState] =
    useReducer(checklistSectionReducer, CHECKLIST_SECTION_INITIAL_STATE);
  const setForm = (value: SetStateAction<ChecklistFormState>) =>
    dispatchChecklistState(createChecklistFieldAction("form", value));
  const setSheetOpen = (value: SetStateAction<boolean>) =>
    dispatchChecklistState(createChecklistFieldAction("sheetOpen", value));
  const setSubmitBusy = (value: SetStateAction<boolean>) =>
    dispatchChecklistState(createChecklistFieldAction("submitBusy", value));
  const setCompletingId = (value: SetStateAction<string>) =>
    dispatchChecklistState(createChecklistFieldAction("completingId", value));

  useEffect(() => {
    dispatchChecklistState({
      type: "patch",
      value: {
        form: blankChecklistForm(),
        sheetOpen: false,
        submitBusy: false,
        completingId: "",
      },
    });
  }, [detail.id]);
  const checklistFormDirty = hasChecklistFormChanges(form);
  // The server keeps the checklist of a completed or cancelled appointment
  // as it is: nothing is added or ticked off there.
  const checklistClosed = isClosedAppointmentStatus(detail.status);

  function resetChecklistForm() {
    setForm(blankChecklistForm());
    setSubmitBusy(false);
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSubmitBusy(true);
    try {
      await apiFetch<{ id: string }>(`/appointments/${detail.id}/checklist`, {
        method: "POST",
        body: JSON.stringify({
          phase: form.phase,
          item_text: form.itemText.trim(),
        }),
      });
      setForm(blankChecklistForm());
      setSheetOpen(false);
      onRefresh();
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_add_checklist_item"),
        ),
      );
    } finally {
      setSubmitBusy(false);
    }
  }

  async function handleComplete(itemId: string) {
    setCompletingId(itemId);
    try {
      await apiFetch<{ ok: boolean }>(
        `/appointments/${detail.id}/checklist/${itemId}/complete`,
        { method: "POST" },
      );
      onRefresh();
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_complete_item"),
        ),
      );
    } finally {
      setCompletingId("");
    }
  }

  function discardChecklistForm() {
    resetChecklistForm();
    setSheetOpen(false);
  }

  function handleChecklistSheetOpenChange(
    open: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    setSheetOpen(open);
    if (
      !open &&
      (!checklistFormDirty ||
        !eventDetails ||
        isConfirmedDismiss(eventDetails))
    ) {
      resetChecklistForm();
    }
  }

  const workflowChecklistColumns = useMemo<ColumnDef<ChecklistItem>[]>(
    () => [
      {
        id: "item",
        label: appointmentText("appointments_checklist"),
        accessor: (item) => localizeTaskTitle(item.item_text, lang),
        filterType: "text",
        sortable: true,
        required: true,
        width: 420,
        render: (item) => (
          <span
            className={cn(
              "block truncate text-xs font-medium",
              item.is_completed
                ? "text-muted-foreground line-through"
                : "text-foreground",
            )}
            title={localizeTaskTitle(item.item_text, lang)}
          >
            {localizeTaskTitle(item.item_text, lang)}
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
        width: 150,
        render: (item) => (
          <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] font-medium text-foreground">
            {checklistPhaseLabel(item.phase)}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        // "Offen" / "Открыто" as a state, not the "open" action verb.
        accessor: (item) =>
          closedWithoutCompletionLabel(item)
          ?? (item.is_completed ? t.common_completed : t.appointment_task_status_open),
        filterType: "enum",
        filterOptions: (rows) =>
          [
            ...new Set(
              rows.map((item) =>
                closedWithoutCompletionLabel(item)
                ?? (item.is_completed ? t.common_completed : t.appointment_task_status_open),
              ),
            ),
          ].map((label) => ({ value: label, label })),
        sortable: true,
        width: 220,
        render: (item) =>
          closedWithoutCompletionLabel(item) ? (
            <span className={CLOSED_WITHOUT_COMPLETION_BADGE_CLASS}>
              {closedWithoutCompletionLabel(item)}
            </span>
          ) : item.is_completed ? (
            <span className="inline-flex rounded-full border border-emerald-200 bg-emerald-50 px-2 py-0.5 font-mono text-[10px] font-medium text-emerald-700">
              {t.common_completed} {formatDateTimeLabel(item.completed_at)}
            </span>
          ) : (
            <span className="inline-flex rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 font-mono text-[10px] font-medium text-amber-700">
              {t.appointment_task_status_open}
            </span>
          ),
      },
    ],
    [lang, t, tr],
  );

  return (
    <>
    <DataTableSurface
      rows={items}
      columns={workflowChecklistColumns}
      rowId={(item) => item.id}
      dictionary={tr}
      emptyState={
        <WorkflowEmptyState
          title={appointmentText("appointments_no_workflow_steps_exist_for_this_appointment_yet")}
        />
      }
      toolbarStart={
        <>
          <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={ListChecks}>{appointmentText("appointments_checklist")}</SectionHeading>
          </span>
          {checklistClosed || readOnly ? null : (
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 rounded-lg gap-1.5"
              onClick={() => setSheetOpen(true)}
            >
              <Plus className="size-3.5" />
              {appointmentText("appointments_add_checklist_item")}
            </Button>
          )}
          <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
        </>
      }
      rowActions={(item) =>
        item.is_completed || checklistClosed || readOnly ? null : (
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
            {appointmentText("appointments_mark_complete").replace(/\s+\S+$/u, "")}
          </Button>
        )
      }
      rowActionsWidth={120}
    />

    <AppointmentEditorSheet
      icon={ListPlus}
      open={sheetOpen}
      onOpenChange={handleChecklistSheetOpenChange}
      dirty={checklistFormDirty}
      title={appointmentText("appointments_add_checklist_item")}
      maxWidthClassName="sm:max-w-[760px]"
      onSubmit={handleSubmit}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={discardChecklistForm}
          >
            {t.common_cancel}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 rounded-lg gap-1.5"
            disabled={submitBusy || !form.itemText.trim()}
          >
            {submitBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {appointmentText("appointments_add_checklist_item")}
          </Button>
        </>
      }
    >
      <WorkflowSheetBody>
        <WorkflowSheetSection
          icon={ListPlus}
          title={appointmentText("appointments_add_checklist_item")}
        >
          <div className="grid gap-4 md:grid-cols-[180px_minmax(0,1fr)]">
            <Field compact label={t.orders_phase}>
              <NativeComboboxSelect
                value={form.phase}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    phase: event.target.value,
                  }))
                }
                className={selectClassName}
              >
                {CHECKLIST_PHASES.map((phase) => (
                  <option key={phase} value={phase}>
                    {checklistPhaseLabel(phase)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            <Field compact label={tr.appointments_title_col}>
              <Input
                value={form.itemText}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    itemText: event.target.value,
                  }))
                }
                placeholder={withEllipsis(tr.appointments_title_col)}
                className={appointmentSlateInputClassName}
                required
              />
            </Field>
          </div>
        </WorkflowSheetSection>
      </WorkflowSheetBody>
    </AppointmentEditorSheet>
    </>
  );
}

function AppointmentRemindersSection({
  detail,
  reminders,
  staff,
  patientAssigneeIds,
  canManageReminders,
  currentUserId,
  onRefresh,
  onError,
}: {
  detail: AppointmentDetail;
  reminders: ReminderEntry[];
  staff: StaffOption[];
  patientAssigneeIds: ReadonlySet<string>;
  canManageReminders: boolean;
  currentUserId?: string;
  onRefresh: () => void;
  onError: (message: string) => void;
}) {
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

  const resetReminderState = () => {
    setForm(blankReminderForm());
    setSheetOpen(false);
    setSubmitBusy(false);
    setCompletingId("");
  };

  useEffect(() => {
    resetReminderState();
  }, [detail.id]);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSubmitBusy(true);
    try {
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
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_add_reminder"),
        ),
      );
    } finally {
      setSubmitBusy(false);
    }
  }

  async function handleComplete(reminderId: string) {
    setCompletingId(reminderId);
    try {
      await apiFetch<{ ok: boolean }>(
        `/appointments/${detail.id}/reminders/${reminderId}/complete`,
        { method: "POST" },
      );
      onRefresh();
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_complete_reminder"),
        ),
      );
    } finally {
      setCompletingId("");
    }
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

type AppointmentCompletionSectionProps = {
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
  /** The header's status row already says why completing is closed. */
  statusInHeader?: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
  onNotice: (notice: string) => void;
};

function AppointmentCompletionSection(props: AppointmentCompletionSectionProps) {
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
  showStatusToggle = false,
  statusInHeader = false,
  onRefresh,
  onError,
  onNotice,
}: AppointmentCompletionSectionProps) {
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
    try {
      await apiFetch<{ ok: boolean }>(`/appointments/${detail.id}/status`, {
        method: "POST",
        body: JSON.stringify({ status: "completed" }),
      });
      setCompletionSheetOpen(false);
      onRefresh();
    } catch (error) {
      onError(appointmentActionErrorMessage(error, tr.common_failed_update));
    } finally {
      setBusyAction("");
    }
  }

  async function handleCompleteWithFollowUp() {
    const selectedPresets = FOLLOW_UP_PRESETS.filter(
      (preset) => completionPlan[preset.id],
    );
    if (selectedPresets.length > 0 && !followUpAssigneeId) return;

    setBusyAction("follow-up");
    let completed = false;
    try {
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
            return apiFetch<{ id: string }>(`/appointments/${detail.id}/reminders`, {
              method: "POST",
              body: JSON.stringify({
                user_id: followUpAssigneeId,
                remind_at: toRfc3339(remindAt),
                // Stored language-neutral; every reader sees it in their UI language.
                title: followUpReminderStoredTitle(preset.id) ?? followUpPresetTitle(preset.id),
                description: followUpReminderStoredNote(
                  "completion",
                  detail.patient_pid,
                  detail.title,
                ),
              }),
            });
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
    } catch (error) {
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
    } finally {
      setBusyAction("");
    }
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
            {/* The embedded status toggle shows the same hint under its buttons. */}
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

export function AppointmentStatusToggleControl({
  detail,
  openChecklistCount,
  onRefresh,
  onError,
  className,
}: {
  detail: AppointmentDetail;
  openChecklistCount: number;
  onRefresh?: () => void;
  onError: (message: string) => void;
  className?: string;
}) {
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { appointmentText, statusLabel } = useAppointmentLabels();
  const { recurringOccurrenceLabel } = useRecurrenceLabels();
  const { t } = useLang();
  const [statusRecurrenceScope, setStatusRecurrenceScope] =
    useState<AppointmentRecurringActionScope>("single");
  const [busyAction, setBusyAction] = useState("");
  const [pendingCancellation, setPendingCancellation] = useState<{
    scope: AppointmentRecurringActionScope;
    targetCount: number;
  } | null>(null);
  const [optimisticStatus, setOptimisticStatus] = useState<{
    appointmentId: string;
    status: AppointmentStatus;
  } | null>(null);
  const visibleStatus =
    optimisticStatus?.appointmentId === detail.id
      ? optimisticStatus.status
      : detail.status;
  const selectedRecurringStatusTargets = useMemo(
    () =>
      detail.recurrence_frequency
        ? recurringStatusTargetsForScope(detail, statusRecurrenceScope)
        : [
            {
              id: detail.id,
              date: detail.date,
              end_date: detail.end_date,
              status: visibleStatus,
              recurrence_index: detail.recurrence_index,
              open_checklist_count: openChecklistCount,
            },
          ],
    [detail, openChecklistCount, statusRecurrenceScope, visibleStatus],
  );
  const completionScopeBlockers = useMemo(
    () =>
      selectedRecurringStatusTargets.filter(
        (item) =>
          !["completed", "cancelled"].includes(item.status) &&
          item.open_checklist_count > 0,
      ),
    [selectedRecurringStatusTargets],
  );
  const completionDateBlockers = useMemo(
    () => futureCompletionTargets(selectedRecurringStatusTargets),
    [selectedRecurringStatusTargets],
  );

  useEffect(() => {
    setStatusRecurrenceScope("single");
    setBusyAction("");
    setOptimisticStatus(null);
  }, [detail.id, detail.recurrence_frequency]);

  // Clear optimistic override once the server detail reloads (including
  // cancellation via the menu or realtime WS).
  useEffect(() => {
    setOptimisticStatus(null);
  }, [detail]);

  async function handleStatusChange(
    status: AppointmentStatus,
    recurrenceScope: AppointmentRecurringActionScope = "single",
  ) {
    if (status === visibleStatus && recurrenceScope === "single") return;

    const nextBusyAction = statusActionKey(detail.id, status, recurrenceScope);
    setOptimisticStatus({ appointmentId: detail.id, status });
    setBusyAction(nextBusyAction);
    try {
      await apiFetch<{ ok: boolean }>(`/appointments/${detail.id}/status`, {
        method: "POST",
        body: JSON.stringify({
          status,
          recurrence_scope: recurrenceScope,
        }),
      });
      if (!onRefresh) {
        setOptimisticStatus(null);
      } else {
        onRefresh();
      }
    } catch (error) {
      setOptimisticStatus(null);
      // A visit with a billed interpreter report: offer the cancellation with
      // billing reversal instead of an error (decision 2026-09-29).
      const reversal =
        status === "cancelled"
          ? billingReversalRequestFromError(error, detail.id, recurrenceScope, () => onRefresh?.())
          : null;
      if (reversal) {
        requestAppointmentBillingReversal(reversal);
        return;
      }
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_change_status"),
        ),
      );
    } finally {
      setBusyAction("");
    }
  }

  const recurring = Boolean(detail.recurrence_frequency);
  const recurrenceScope: AppointmentRecurringActionScope = recurring
    ? statusRecurrenceScope
    : "single";
  const statusOptions = STATUS_OPTIONS.map((status) => {
    const active = visibleStatus === status;
    const isNoop = selectedRecurringStatusTargets.every((item) => item.status === status);
    const transitionAllowed = selectedRecurringStatusTargets.every((item) =>
      canTransitionAppointmentStatus(item.status as AppointmentStatus, status),
    );
    const completionBlocked = status === "completed" && completionScopeBlockers.length > 0;
    const completionTooEarly = status === "completed" && completionDateBlockers.length > 0;
    // The current status names the state; "cancel" names the action and how
    // far it reaches in a series.
    const label =
      recurring && status === "cancelled" && !active
        ? statusRecurrenceScope === "following"
          ? t.appointments_cancel_this_and_following
          : statusRecurrenceScope === "series"
            ? t.appointments_cancel_whole_series
            : appointmentText("appointments_cancel_this_occurrence")
        : statusLabel(status);
    return {
      status,
      label,
      disabled: !active && (isNoop || !transitionAllowed || completionBlocked || completionTooEarly),
    };
  });
  // One combobox instead of a row of chips (owner 2026-11-28).
  const statusSelect = (
    <NativeComboboxSelect
      value={visibleStatus}
      aria-label={t.users_status}
      data-testid="appointment-status-select"
      disabled={Boolean(busyAction)}
      onChange={(event) => {
        const status = event.target.value as AppointmentStatus;
        if (status === "cancelled") {
          setPendingCancellation({
            scope: recurrenceScope,
            targetCount: selectedRecurringStatusTargets.length,
          });
          return;
        }
        void handleStatusChange(status, recurrenceScope);
      }}
      className={selectClassName}
    >
      {statusOptions.map((option) => (
        <option key={option.status} value={option.status} disabled={option.disabled}>
          {option.label}
        </option>
      ))}
    </NativeComboboxSelect>
  );

  return (
    <div className={cn("space-y-3", className)}>
      {/* Two comboboxes in one line, no labels of their own: the place that
          shows the control names it «Статус»; in a series the second one says
          how far the change reaches. */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="w-full sm:w-[240px]">{statusSelect}</div>
        {recurring ? (
          <div className="w-full sm:w-[240px]">
            <NativeComboboxSelect
              value={statusRecurrenceScope}
              aria-label={t.appointments_scope_apply_status}
              onChange={(event) =>
                setStatusRecurrenceScope(
                  event.target.value as AppointmentRecurringActionScope,
                )
              }
              className={selectClassName}
            >
              <option value="single">{t.appointments_scope_single}</option>
              <option value="following">{t.appointments_scope_following}</option>
              <option value="series">{t.appointments_scope_series}</option>
            </NativeComboboxSelect>
          </div>
        ) : null}
        {busyAction ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin text-muted-foreground" />
        ) : null}
      </div>
      {completionDateBlockers.length > 0 ? (
        <p className={tokens.text.muted} data-testid="appointment-status-completion-date-hint">
          {appointmentText("appointments_status_completion_not_before_date")}
        </p>
      ) : null}
      {recurring ? (
        <div className="space-y-3">
          {completionScopeBlockers.length > 0 ? (
            <Banner tone="warning" withIcon>
              {t.appointments_workflow_completion_scope_blocked}{" "}
              {completionScopeBlockers.length}{" "}
              {completionScopeBlockers.length === 1
                ? t.appointments_workflow_occurrence
                : t.appointments_workflow_occurrences}
              :{" "}
              {completionScopeBlockers
                .map((item) => recurringOccurrenceLabel(item, t))
                .join("; ")}
            </Banner>
          ) : null}
        </div>
      ) : null}
      <DirtyDismissConfirmDialog
        open={pendingCancellation !== null}
        title={appointmentText("appointments_cancel_confirmation_title")}
        message={appointmentText("appointments_cancel_confirmation_message", {
          count: pendingCancellation?.targetCount ?? 0,
        })}
        cancelLabel={t.common_cancel}
        confirmLabel={appointmentText("appointments_cancel_confirmation_action")}
        destructive
        confirmDisabled={Boolean(busyAction)}
        onCancel={() => setPendingCancellation(null)}
        onConfirm={() => {
          const scope = pendingCancellation?.scope;
          setPendingCancellation(null);
          if (scope) {
            void handleStatusChange("cancelled", scope);
          }
        }}
      />
    </div>
  );
}

function AppointmentStatusSection({
  detail,
  openChecklistCount,
  onRefresh,
  onError,
}: {
  detail: AppointmentDetail;
  openChecklistCount: number;
  onRefresh?: () => void;
  onError: (message: string) => void;
}) {
  const { t } = useLang();

  return (
    <Section icon={CheckCircle2} title={t.users_status}>
      <AppointmentStatusToggleControl
        detail={detail}
        openChecklistCount={openChecklistCount}
        onRefresh={onRefresh}
        onError={onError}
      />
    </Section>
  );
}

type AppointmentTasksSectionProps = {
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

function AppointmentTasksSection(props: AppointmentTasksSectionProps) {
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
  const defaultTaskForm = buildDefaultTaskForm();
  const taskFormDirty = hasTaskFormChanges(form, defaultTaskForm);

  function buildDefaultTaskForm() {
    return blankTaskForm(
      resolveDefaultTaskAssignee(),
      buildTaskDefaultDueDate(detail),
    );
  }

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
    try {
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
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_create_task"),
        ),
      );
    } finally {
      setSubmitBusy(false);
    }
  }

  async function handleTaskStatus(task: TaskEntry, status: string) {
    setActionBusy(`task:${task.id}:${status}`);
    try {
      // Appointment tasks follow the work-center rules: review step,
      // optimistic lock, archive check, history and creator notification.
      const request = appointmentTaskStatusRequest(task, status);
      await apiFetch<unknown>(request.path, {
        method: "POST",
        body: JSON.stringify(request.body),
      });
      onRefresh();
    } catch (error) {
      onError(
        appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_update_task"),
        ),
      );
    } finally {
      setActionBusy("");
    }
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

export const MemoizedAppointmentWorkflowTab = memo(AppointmentWorkflowTab);
export const MemoizedAppointmentInterpreterSection = memo(
  AppointmentInterpreterSection,
);
export const MemoizedAppointmentChecklistSection = memo(
  AppointmentChecklistSection,
);
export const MemoizedAppointmentRemindersSection = memo(
  AppointmentRemindersSection,
);
export const MemoizedAppointmentCompletionSection = memo(
  AppointmentCompletionSection,
);
export const MemoizedAppointmentStatusSection = memo(AppointmentStatusSection);
export const MemoizedAppointmentTasksSection = memo(AppointmentTasksSection);
