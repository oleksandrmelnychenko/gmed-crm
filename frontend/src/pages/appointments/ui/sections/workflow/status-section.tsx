import { memo, useMemo, useState } from "react";
import { CheckCircle2, LoaderCircle } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Banner, Section, tokens } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { futureCompletionTargets } from "@/pages/appointments/model/completion-rules";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { statusActionKey } from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  recurringStatusTargetsForScope,
  useRecurrenceLabels,
} from "@/pages/appointments/model/recurrence";
import type {
  AppointmentDetail,
  AppointmentRecurringActionScope,
  AppointmentStatus,
} from "@/pages/appointments/model/types";
import {
  billingReversalRequestFromError,
  requestAppointmentBillingReversal,
} from "@/pages/appointments/model/billing-reversal-request";
import { STATUS_OPTIONS } from "@/pages/appointments/model/constants";
import { canTransitionAppointmentStatus, selectClassName } from "./shared";

type AppointmentStatusToggleControlProps = {
  detail: AppointmentDetail;
  openChecklistCount: number;
  onRefresh?: () => void;
  onError: (message: string) => void;
  className?: string;
};

export function AppointmentStatusToggleControl(
  props: AppointmentStatusToggleControlProps,
) {
  return (
    <AppointmentStatusToggleControlInner
      key={`${props.detail.id}:${props.detail.recurrence_frequency ?? ""}`}
      {...props}
    />
  );
}

function AppointmentStatusToggleControlInner({
  detail,
  openChecklistCount,
  onRefresh,
  onError,
  className,
}: AppointmentStatusToggleControlProps) {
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
    detail: AppointmentDetail;
    status: AppointmentStatus;
  } | null>(null);
  const visibleStatus =
    optimisticStatus?.detail === detail ? optimisticStatus.status : detail.status;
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

  async function handleStatusChange(
    status: AppointmentStatus,
    recurrenceScopeArg?: AppointmentRecurringActionScope,
  ) {
    const recurrenceScope = recurrenceScopeArg ?? "single";
    if (status === visibleStatus && recurrenceScope === "single") return;

    const nextBusyAction = statusActionKey(detail.id, status, recurrenceScope);
    setOptimisticStatus({ detail, status });
    setBusyAction(nextBusyAction);
    await runWithErrorHandling(
      async () => {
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
      },
      (error) => {
        setOptimisticStatus(null);
        const reversal =
          status === "cancelled"
            ? billingReversalRequestFromError(
                error,
                detail.id,
                recurrenceScope,
                () => onRefresh?.(),
              )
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
      },
      () => {
        setBusyAction("");
      },
    );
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

export function AppointmentStatusSection({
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

export const MemoizedAppointmentStatusSection = memo(AppointmentStatusSection);
