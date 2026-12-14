import {
  memo,
  useEffect,
  useMemo,
  useReducer,
  type FormEvent,
  type SetStateAction,
} from "react";
import { ListChecks, ListPlus, LoaderCircle, Plus } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Button } from "@/components/ui/button";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import { localizeTaskTitle } from "@/lib/task-labels";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { appointmentSlateInputClassName } from "@/pages/appointments/appearance/surface-appearance";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { isClosedAppointmentStatus } from "@/pages/appointments/model/completion-rules";
import {
  CLOSED_WITHOUT_COMPLETION_BADGE_CLASS,
  useClosureLabels,
} from "@/pages/appointments/model/closure";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { blankChecklistForm } from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { useAppointmentFormatters } from "@/pages/appointments/model/runtime-formatters";
import type {
  AppointmentDetail,
  ChecklistFormState,
  ChecklistItem,
} from "@/pages/appointments/model/types";
import { CHECKLIST_PHASES } from "@/pages/appointments/model/constants";
import {
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";
import {
  hasChecklistFormChanges,
  isConfirmedDismiss,
  selectClassName,
  withEllipsis,
  WorkflowEmptyState,
  WorkflowSheetBody,
  WorkflowSheetSection,
} from "./shared";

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

const getChecklistItemId = (item: ChecklistItem) => item.id;

export function AppointmentChecklistSection({
  detail,
  items,
  readOnly: readOnlyProp,
  onRefresh,
  onError,
}: {
  detail: AppointmentDetail;
  items: ChecklistItem[];
  readOnly?: boolean;
  onRefresh: () => void;
  onError: (message: string) => void;
}) {
  const readOnly = readOnlyProp ?? false;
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
  const checklistClosed = isClosedAppointmentStatus(detail.status);

  function resetChecklistForm() {
    setForm(blankChecklistForm());
    setSubmitBusy(false);
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSubmitBusy(true);
    await runWithErrorHandling(
      async () => {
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
      },
      (error) => {
        onError(
          appointmentActionErrorMessage(
            error,
            appointmentText("appointments_failed_to_add_checklist_item"),
          ),
        );
      },
      () => {
        setSubmitBusy(false);
      },
    );
  }

  async function handleComplete(itemId: string) {
    setCompletingId(itemId);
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
        setCompletingId("");
      },
    );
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
    [
      appointmentText,
      checklistPhaseLabel,
      closedWithoutCompletionLabel,
      formatDateTimeLabel,
      lang,
      t,
      tr,
    ],
  );

  return (
    <>
      <DataTableSurface
        rows={items}
        columns={workflowChecklistColumns}
        rowId={getChecklistItemId}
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

export const MemoizedAppointmentChecklistSection = memo(
  AppointmentChecklistSection,
);
