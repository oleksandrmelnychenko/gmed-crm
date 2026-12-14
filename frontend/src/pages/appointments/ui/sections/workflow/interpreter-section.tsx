import {
  memo,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  Check,
  Languages,
  LoaderCircle,
  MessageCircle,
  MessageCircleQuestion,
  Plus,
  X,
  type LucideIcon,
} from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Banner, Section } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import {
  fetchInterpreterSuggestions,
  fetchPatientInterpreterHistory,
  setInterpreterPreference,
  type InterpreterHistoryItem,
  type InterpreterPreference,
  type InterpreterSuggestion,
} from "@/lib/api/clinical";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { InterpreterSuggestionsPanel } from "@/pages/appointments/ui/sections/interpreter-suggestions-panel";
import {
  isClosedAppointmentStatus,
  visibleInterpreterResponse,
} from "@/pages/appointments/model/completion-rules";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { interpreterResponseBadgeClassName } from "@/pages/appointments/appearance/status-appearance";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import type {
  AppointmentDetail,
  InterpreterOption,
  InterpreterResponse,
} from "@/pages/appointments/model/types";
import { assignableInterpreterOptions } from "@/pages/appointments/model/types";
import { INTERPRETER_RESPONSE_OPTIONS } from "@/pages/appointments/model/constants";
import {
  AppointmentEditorSheet,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";
import {
  selectClassName,
  textareaClassName,
  WorkflowEmptyState,
  WorkflowSheetBody,
  WorkflowSheetSection,
} from "./shared";

type InterpreterSectionState = {
  assignInterpreterId: string;
  assignmentSheetOpen: boolean;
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

export function AppointmentInterpreterSection({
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
  const localizedErrorRef = useRef({
    appointmentActionErrorMessage,
    appointmentText,
  });
  useEffect(() => {
    localizedErrorRef.current = {
      appointmentActionErrorMessage,
      appointmentText,
    };
  }, [appointmentActionErrorMessage, appointmentText]);
  const { user } = useAuth();
  const actorUserId = currentUserId ?? user?.id;
  const hasAssignedInterpreter = Boolean(detail.interpreter_id);
  const isOwnAssignment = hasAssignedInterpreter && detail.interpreter_id === actorUserId;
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
          message: localizedErrorRef.current.appointmentActionErrorMessage(
            error,
            localizedErrorRef.current.appointmentText(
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
          message: localizedErrorRef.current.appointmentActionErrorMessage(
            error,
            localizedErrorRef.current.appointmentText(
              "appointments_error_load_interpreter_history",
            ),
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
    await runWithErrorHandling(
      async () => {
        await setInterpreterPreference(detail.patient_id, {
          interpreter_id: interpreterId,
          preference,
        });
        dispatchInterpreterState({ type: "interpreter-context-bump" });
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_error_save_interpreter_preference"),
          ),
        );
      },
      () => {
        dispatchInterpreterState({
          type: "patch",
          value: { preferenceSavingId: null },
        });
      },
    );
  }

  async function handleAssignInterpreter(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!assignInterpreterId && !detail.interpreter_id) return;
    dispatchInterpreterState({
      type: "patch",
      value: { busyAction: "assign", assignError: null },
    });
    await runWithErrorHandling(
      async () => {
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
      },
      (error) => {
        dispatchInterpreterState({
          type: "patch",
          value: {
            assignError: formatScheduleConflictError(
              error,
              appointmentText("appointments_failed_to_assign_interpreter"),
            ),
          },
        });
      },
      () => {
        dispatchInterpreterState({ type: "patch", value: { busyAction: "" } });
      },
    );
  }

  async function handleInterpreterResponse(
    response: InterpreterResponse,
    comment: string,
  ) {
    dispatchInterpreterState({
      type: "patch",
      value: { busyAction: `response:${response}` },
    });
    await runWithErrorHandling(
      async () => {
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
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_submit_response"),
          ),
        );
      },
      () => {
        dispatchInterpreterState({ type: "patch", value: { busyAction: "" } });
      },
    );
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
      {showResponseControls ? (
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

const EMPTY_INTERPRETER_ROWS: AppointmentDetail[] = [];
const getInterpreterRowId = (row: AppointmentDetail) =>
  row.interpreter_id ?? "interpreter";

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
    [appointmentText, lang, responseLabel, t],
  );
  const interpreterRows = useMemo(
    () => (detail.interpreter_id ? [detail] : EMPTY_INTERPRETER_ROWS),
    [detail],
  );

  return (
    <section className="overflow-hidden rounded-lg border border-border/70 bg-card">
      <div className="relative z-30 flex flex-wrap items-center gap-1.5 border-b border-border/70 bg-card px-3 py-2">
        <span className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
          <SectionHeading icon={Languages}>{appointmentText("appointments_interpreter_assignment")}</SectionHeading>
        </span>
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
        rows={interpreterRows}
        columns={interpreterAssignmentColumns}
        rowId={getInterpreterRowId}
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
  onBehalf: onBehalfProp,
  interpreterName,
  onResponse,
}: {
  busyAction: string;
  closed: boolean;
  interpreterResponse: InterpreterResponse | null;
  savedComment: string | null;
  onBehalf?: boolean;
  interpreterName?: string | null;
  onResponse: (response: InterpreterResponse, comment: string) => void | Promise<void>;
}) {
  const onBehalf = onBehalfProp ?? false;
  const { appointmentText, responseLabel } = useAppointmentLabels();
  const { lang } = useLang();
  const de = lang === "de";
  const [commentDraft, setCommentDraft] = useState<{
    base: string | null;
    value: string;
  }>({ base: savedComment, value: savedComment ?? "" });
  const comment =
    commentDraft.base === savedComment
      ? commentDraft.value
      : (savedComment ?? "");
  const commentMissing = !comment.trim();
  const commentChanged = comment.trim() !== (savedComment ?? "").trim();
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
            {responseOptions.map((value) => {
              const Icon = actions[value].icon;
              const sameStateWithoutCommentChange =
                interpreterResponse === value && (value === "accepted" || !commentChanged);
              return (
                <Button
                  key={value}
                  type="button"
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
              onChange={(event) =>
                setCommentDraft({ base: savedComment, value: event.target.value })
              }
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

export const MemoizedAppointmentInterpreterSection = memo(
  AppointmentInterpreterSection,
);
