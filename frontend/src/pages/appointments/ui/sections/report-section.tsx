import {
  memo,
  useEffect,
  useReducer,
  type FormEvent,
  type ReactNode,
} from "react";

import { FilePenLine, Languages, LoaderCircle } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Banner,
  CountBadge,
  EmptyCell,
  StatusBadge,
  tokens,
} from "@/components/ui-shell";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  appointmentFilterControlClassName,
  appointmentPreviewInfoCardClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import {
  INTERPRETER_REPORT_CHANGED_CODE,
  isInterpreterReportStatusOpen,
  isInterpreterReportTooEarly,
} from "@/pages/appointments/model/completion-rules";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import {
  blankReportForm,
} from "@/pages/appointments/model/form-factories";
import {
  interpreterReportBillingSyncLabel,
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import {
  useAppointmentFormatters,
} from "@/pages/appointments/model/runtime-formatters";
import {
  parseValidInterpreterReportHours,
  reportReviewBody,
} from "@/pages/appointments/model/report-validation";
import type {
  AppointmentDetail,
  ReportFormState,
  ReportSummary,
} from "@/pages/appointments/model/types";
import {
  interpreterReportBillingSyncBadgeClassName,
} from "@/pages/appointments/appearance/status-appearance";
import {
  AppointmentEditorSheet,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";

function withEllipsis(value: string) {
  return value.endsWith("...") || value.endsWith("…") ? value : `${value}…`;
}

/**
 * Interpreters see the appointments page read-only (no `appointments.edit`),
 * but submitting the visit report is the assigned interpreter's own action,
 * so the report sheet's hours field and submit button stay enabled for them.
 */
function ReportSubmissionScope({
  writable,
  children,
}: {
  writable: boolean;
  children: ReactNode;
}) {
  return writable ? <WritableScope>{children}</WritableScope> : children;
}

type AppointmentReportActions = {
  canSubmitInterpreterReport: boolean;
  canResubmitRejectedReport: boolean;
  showReportReviewActions: boolean;
  canApproveReport: boolean;
  canRejectReport: boolean;
};

type AppointmentReportSectionProps = {
  detail: AppointmentDetail;
  detailReport: ReportSummary | null;
  reportReviewMeta: string;
  reportActions: AppointmentReportActions;
  onRefresh: () => void;
  onError: (message: string) => void;
};

type ReportSectionState = {
  syncedAppointmentId: string;
  form: ReportFormState;
  rejectReason: string;
  busyAction: string;
  editorOpen: boolean;
  formError: string;
};

type ReportSectionPatch =
  | Partial<ReportSectionState>
  | ((current: ReportSectionState) => Partial<ReportSectionState>);

/** A pending or returned report opens prefilled only for its own interpreter so a newly assigned interpreter never inherits a previous interpreter's draft. */
function createReportSectionState(
  detailReport: ReportSummary | null,
  assignedInterpreterId?: string | null,
  appointmentId = "",
): ReportSectionState {
  const isOwnEditableReport =
    detailReport !== null &&
    (detailReport.approval_status === "rejected" ||
      detailReport.approval_status === "pending") &&
    (!detailReport.interpreter_id ||
      !assignedInterpreterId ||
      detailReport.interpreter_id === assignedInterpreterId);
  return {
    syncedAppointmentId: appointmentId,
    form: isOwnEditableReport
      ? {
          hours: detailReport.hours,
          reportText: detailReport.report_text ?? "",
        }
      : blankReportForm(),
    rejectReason: "",
    busyAction: "",
    editorOpen: false,
    formError: "",
  };
}

function reportSectionReducer(
  state: ReportSectionState,
  patch: ReportSectionPatch,
): ReportSectionState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function useAppointmentReportSectionContent({
  detail,
  detailReport,
  reportReviewMeta,
  reportActions,
  onRefresh,
}: AppointmentReportSectionProps) {
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const { appointmentText, reportApprovalLabel, reportHoursText } = useAppointmentLabels();
  const { formatAppointmentDateTimeLabel: formatDateTimeLabel } = useAppointmentFormatters();
  const { t, lang } = useLang();
  const de = lang === "de";
  const [reportState, dispatchReportState] = useReducer(
    reportSectionReducer,
    { detailReport, interpreterId: detail.interpreter_id, appointmentId: detail.id },
    (init) => createReportSectionState(init.detailReport, init.interpreterId, init.appointmentId),
  );
  const { form, rejectReason, busyAction, editorOpen, formError } = reportState;
  const {
    canSubmitInterpreterReport,
    canResubmitRejectedReport,
    showReportReviewActions,
    canApproveReport,
    canRejectReport,
  } = reportActions;

  const detailReportId = detailReport?.id ?? null;
  const detailReportStatus = detailReport?.approval_status ?? null;
  const detailReportHours = detailReport?.hours ?? null;
  const detailReportText = detailReport?.report_text ?? null;

  useEffect(() => {
    dispatchReportState((current) => {
      if (current.editorOpen && current.syncedAppointmentId === detail.id) {
        return {};
      }
      return createReportSectionState(detailReport, detail.interpreter_id, detail.id);
    });
  }, [
    detail.id,
    detail.interpreter_id,
    detailReportId,
    detailReportStatus,
    detailReportHours,
    detailReportText,
  ]);

  async function handleReportSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const hours = parseValidInterpreterReportHours(form.hours);
    if (hours === null) {
      dispatchReportState({ formError: t.appointments_report_hours_validation });
      return;
    }

    dispatchReportState({ busyAction: "report-submit", formError: "" });
    try {
      await apiFetch<{ id: string }>(`/appointments/${detail.id}/report`, {
        method: "POST",
        body: JSON.stringify({
          hours,
          report_text: form.reportText.trim() || null,
        }),
      });
      dispatchReportState({
        editorOpen: false,
        formError: "",
      });
      onRefresh();
    } catch (error) {
      dispatchReportState({
        formError: appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_submit_report"),
        ),
      });
    } finally {
      dispatchReportState({ busyAction: "" });
    }
  }

  async function handleApproveReport() {
    const canEditCurrentPending =
      canSubmitInterpreterReport && detailReport?.approval_status === "pending";
    const pendingEdited =
      canEditCurrentPending &&
      (form.hours.trim() !== detailReport.hours.trim() ||
        form.reportText.trim() !== (detailReport.report_text ?? "").trim());
    let editedHours: number | null = null;
    if (pendingEdited) {
      editedHours = parseValidInterpreterReportHours(form.hours);
      if (editedHours === null) {
        dispatchReportState({ formError: t.appointments_report_hours_validation });
        return;
      }
    }

    dispatchReportState({ busyAction: "report-approve", formError: "" });
    try {
      // Save unsaved edits to the own pending report before approving it so the
      // approved hours and text always match what is shown in the sheet.
      if (pendingEdited && editedHours !== null) {
        await apiFetch<{ id: string }>(`/appointments/${detail.id}/report`, {
          method: "POST",
          body: JSON.stringify({
            hours: editedHours,
            report_text: form.reportText.trim() || null,
          }),
        });
      }
      // The hours on the screen go along: the interpreter may change a pending
      // report, and an approval of other hours is refused instead of billed.
      const shownHours = editedHours ?? Number(detailReport?.hours);
      // The review note belongs to the decision either way: an approval keeps it too.
      await apiFetch<{ ok: boolean }>(`/appointments/${detail.id}/report/approve`, {
        method: "POST",
        body: JSON.stringify({
          ...reportReviewBody(rejectReason),
          ...(Number.isFinite(shownHours) ? { expected_hours: shownHours } : {}),
        }),
      });
      dispatchReportState({ rejectReason: "", editorOpen: false, formError: "" });
      onRefresh();
    } catch (error) {
      if (
        error instanceof ApiRequestError &&
        (error.body as { code?: unknown } | null)?.code === INTERPRETER_REPORT_CHANGED_CODE
      ) {
        // Show the changed report next to the message.
        onRefresh();
      }
      dispatchReportState({
        formError: appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_approve_report"),
        ),
      });
    } finally {
      dispatchReportState({ busyAction: "" });
    }
  }

  async function handleRejectReport() {
    // The interpreter has to know what to change (QA 2026-11-10, D-18); the
    // server refuses a return without a reason as well.
    if (!rejectReason.trim()) {
      dispatchReportState({
        formError: appointmentText("appointments_report_rejection_reason_required"),
      });
      return;
    }
    dispatchReportState({ busyAction: "report-reject", formError: "" });
    try {
      await apiFetch<{ ok: boolean }>(`/appointments/${detail.id}/report/reject`, {
        method: "POST",
        body: JSON.stringify(reportReviewBody(rejectReason)),
      });
      dispatchReportState({
        rejectReason: "",
        editorOpen: false,
        formError: "",
      });
      onRefresh();
    } catch (error) {
      dispatchReportState({
        formError: appointmentActionErrorMessage(
          error,
          appointmentText("appointments_failed_to_reject_report"),
        ),
      });
    } finally {
      dispatchReportState({ busyAction: "" });
    }
  }

  const reportStatusTone =
    detailReport?.approval_status === "approved"
      ? "success"
      : detailReport?.approval_status === "rejected"
        ? "error"
        : "warning";

  const canOpenReportEditor = canSubmitInterpreterReport || showReportReviewActions;
  // Approval bills the reported hours, so submitting and approving a report
  // open on the appointment date (Europe/Berlin); returning it stays possible.
  // Reports also wait for the coordinator to confirm the appointment; the
  // interpreter cannot change the status, so say who has to act.
  const reportStatusClosed = !isInterpreterReportStatusOpen(detail.status);
  const reportTooEarly =
    isInterpreterReportTooEarly(appointmentLastDay(detail)) || reportStatusClosed;
  const reportTooEarlyHint = reportStatusClosed
    ? appointmentText("appointments_report_requires_confirmed_appointment")
    : appointmentText("appointments_report_not_before_date");
  const showReportDateHint =
    reportTooEarly &&
    (canSubmitInterpreterReport || (showReportReviewActions && canApproveReport));
  const disableOpenNewReportEditor =
    !detailReport && canSubmitInterpreterReport && !showReportReviewActions && reportStatusClosed;
  const canEditPendingReport =
    canSubmitInterpreterReport && detailReport?.approval_status === "pending";
  const reportEditorTitle = showReportReviewActions
    ? appointmentText("appointments_review_decision")
    : canResubmitRejectedReport
      ? appointmentText("appointments_revise_report")
      : canEditPendingReport
        ? de
          ? "Bericht bearbeiten"
          : "Редактировать отчёт"
        : appointmentText("appointments_submit_report");
  const reportOpenButtonLabel = showReportReviewActions
    ? appointmentText("appointments_open_review")
    : canEditPendingReport
      ? de
        ? "Bericht bearbeiten"
        : "Редактировать отчёт"
      : appointmentText("appointments_open_report");
  const reportTextLabel = de ? "Berichtstext" : "Текст отчёта";
  const reportTextPlaceholder = withEllipsis(
    de ? "Kurze Beschreibung des Einsatzes" : "Краткое описание приёма и сопровождения",
  );
  const reviewCommentLabel = de
    ? "Prüfkommentar / Rückgabegrund"
    : "Комментарий проверяющего / причина возврата";
  const reviewCommentPlaceholder = withEllipsis(
    de
      ? "Kommentar zur Prüfung oder Grund für die Rückgabe"
      : "Комментарий к проверке или причина возврата на доработку",
  );
  const reviewCommentHint = de
    ? "Bei einer Rückgabe zur Überarbeitung ist eine Begründung erforderlich."
    : "При возврате отчёта на доработку указание причины обязательно.";

  const reviewerDisplayValue = detailReport
    ? detailReport.approved_by_name ??
      (detailReport.approval_status === "pending"
        ? t.common_pending
        : t.appointments_report_no_reviewer_recorded)
    : "";
  const reviewerMetaDisplay =
    reportReviewMeta || appointmentText("appointments_no_review_metadata_recorded_yet");

  return (
    <div className="space-y-4">
        {detailReport ? (
          <>
            <div className="overflow-hidden rounded-lg border border-border/70 bg-card">
              <div className="flex flex-wrap items-center gap-2 border-b border-border/70 bg-card px-4 py-2.5">
                <span className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={Languages}>{t.appointments_interpreter_report_title}</SectionHeading>
                </span>
                <StatusBadge tone={reportStatusTone}>
                  {reportApprovalLabel(detailReport.approval_status)}
                </StatusBadge>
                {canOpenReportEditor ? (
                  <Button
                    type="button"
                    size="sm"
                    className="ml-auto min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    onClick={() => dispatchReportState({ editorOpen: true, formError: "" })}
                  >
                    {reportOpenButtonLabel}
                  </Button>
                ) : null}
              </div>
              <dl className="grid gap-3 px-4 py-3 sm:grid-cols-2 lg:grid-cols-4">
                <div className="min-w-0">
                  <dt className="text-[11px] font-medium text-muted-foreground">
                    {appointmentText("appointments_interpreter")}
                  </dt>
                  <dd className="mt-1 truncate text-xs font-medium text-foreground">
                    {detailReport.interpreter_name || appointmentText("appointments_not_set")}
                  </dd>
                </div>
                <div className="min-w-0">
                  <dt className="text-[11px] font-medium text-muted-foreground">
                    {appointmentText("appointments_report_hours")}
                  </dt>
                  <dd className="mt-1 font-mono text-xs font-semibold tabular-nums text-foreground">
                    {reportHoursText(detailReport.hours)}
                  </dd>
                </div>
                <div className="min-w-0">
                  <dt className="text-[11px] font-medium text-muted-foreground">
                    {t.appointments_report_submitted_prefix}
                  </dt>
                  <dd className="mt-1 font-mono text-xs tabular-nums text-foreground">
                    {formatDateTimeLabel(detailReport.created_at)}
                  </dd>
                </div>
                <div className="min-w-0">
                  <dt className="text-[11px] font-medium text-muted-foreground">
                    {de ? "Prüfung" : "Проверка"}
                  </dt>
                  <dd
                    className="mt-1 truncate text-xs text-foreground"
                    title={`${reviewerDisplayValue} · ${reviewerMetaDisplay}`}
                  >
                    {reviewerDisplayValue} · {reviewerMetaDisplay}
                  </dd>
                </div>
              </dl>
            </div>

            {detailReport.notes ? (
              <Banner
                tone={detailReport.approval_status === "rejected" ? "error" : "warning"}
                withIcon
              >
                <span className="font-medium">
                  {t.appointments_report_reviewer_notes}:
                </span>{" "}
                {detailReport.notes}
              </Banner>
            ) : null}

            {detailReport.approval_status === "approved" ? (
              <div
                className={cn(
                  "rounded-xl border px-4 py-3 text-sm",
                  interpreterReportBillingSyncBadgeClassName(
                    detailReport.billing_sync_status,
                  ),
                )}
              >
                <p className="font-medium">{t.appointments_report_billing_sync}</p>
                <p className="mt-1">
                  {interpreterReportBillingSyncLabel(
                    detailReport.billing_sync_status,
                    t,
                  )}
                </p>
                {/* The catalogue service by name and whether the order line exists – no keys or ids. */}
                <div className="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-xs opacity-80">
                  {detailReport.billing_service_key ? (
                    <span>
                      {t.uiText.appointments_report_billing_service}:{" "}
                      {agencyServiceNameLabel(detailReport.billing_service_key, null, t)}
                    </span>
                  ) : null}
                  {detailReport.billing_leistung_id ? (
                    <span>{t.uiText.appointments_report_order_line_linked}</span>
                  ) : null}
                </div>
              </div>
            ) : null}

            <div className={cn("py-4", appointmentPreviewInfoCardClassName)}>
              <p className={tokens.text.label}>
                {reportTextLabel}
              </p>
              {detailReport.report_text ? (
                <p className="mt-2 whitespace-pre-wrap text-sm leading-6 text-foreground">
                  {detailReport.report_text}
                </p>
              ) : (
                <p className="mt-2 text-sm text-muted-foreground">
                  {appointmentText("appointments_no_free_text_report_submitted")}
                </p>
              )}
            </div>
          </>
        ) : (
          <div className="overflow-hidden rounded-lg border border-border/70 bg-card">
            <div className="relative z-30 flex flex-wrap items-center gap-1.5 border-b border-border/70 bg-card px-3 py-2">
              <span className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
                <SectionHeading icon={Languages}>{t.appointments_interpreter_report_title}</SectionHeading>
              </span>
              <CountBadge>{appointmentText("appointments_not_submitted")}</CountBadge>
              {canOpenReportEditor ? (
                <>
                  <span aria-hidden className="mx-1 h-4 w-px shrink-0 bg-border" />
                  <Button
                    type="button"
                    size="sm"
                    className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    disabled={disableOpenNewReportEditor}
                    title={disableOpenNewReportEditor ? reportTooEarlyHint : undefined}
                    onClick={() => dispatchReportState({ editorOpen: true, formError: "" })}
                  >
                    {reportOpenButtonLabel}
                  </Button>
                </>
              ) : null}
            </div>
            <div className="space-y-3 px-4 py-5">
              <EmptyCell>
                {appointmentText("appointments_no_interpreter_report_has_been_submitted_for_this_appoin")}
              </EmptyCell>
              {disableOpenNewReportEditor ? (
                <Banner tone="warning" withIcon>
                  {reportTooEarlyHint}
                </Banner>
              ) : null}
            </div>
          </div>
        )}

      {canOpenReportEditor ? (
        <ReportSubmissionScope writable={canSubmitInterpreterReport}>
          <AppointmentEditorSheet
            icon={FilePenLine}
            open={editorOpen}
            onOpenChange={(open) =>
              dispatchReportState({ editorOpen: open, ...(open ? {} : { formError: "" }) })
            }
            title={reportEditorTitle}
            description={
              showReportReviewActions
                ? appointmentText("appointments_review_the_hours_and_report_directly_in_the_context_of_t")
                : appointmentText("appointments_manage_hours_and_free_text_report_directly_in_this_appoi")
            }
            onSubmit={
              canSubmitInterpreterReport ? handleReportSubmit : (event) => event.preventDefault()
            }
            noValidate
            footerError={formError || undefined}
            footer={
              <>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() => dispatchReportState({ editorOpen: false, formError: "" })}
                >
                  {t.common_cancel}
                </Button>
                {showReportReviewActions && canRejectReport ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="min-h-10 gap-1.5 rounded-lg border-rose-200 text-rose-700 hover:bg-rose-50 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    disabled={busyAction === "report-reject"}
                    onClick={handleRejectReport}
                  >
                    {busyAction === "report-reject" ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : null}
                    {appointmentText("appointments_return_for_revision")}
                  </Button>
                ) : null}
                {showReportReviewActions && canApproveReport ? (
                  <Button
                    type="button"
                    size="sm"
                    className="min-h-10 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    disabled={busyAction === "report-approve" || reportTooEarly}
                    title={reportTooEarly ? reportTooEarlyHint : undefined}
                    onClick={handleApproveReport}
                  >
                    {busyAction === "report-approve" ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : null}
                    {appointmentText("appointments_approve_hours_and_report")}
                  </Button>
                ) : null}
                {canSubmitInterpreterReport ? (
                  // Invalid hours keep the button live: the submit handler says
                  // why, a disabled button said nothing (QA 2026-11-01, U-1).
                  <Button
                    type="submit"
                    size="sm"
                    className="min-h-10 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    disabled={busyAction === "report-submit" || reportTooEarly}
                    title={reportTooEarly ? reportTooEarlyHint : undefined}
                  >
                    {busyAction === "report-submit" ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : null}
                    {canResubmitRejectedReport
                      ? appointmentText("appointments_resubmit_report")
                      : t.common_save}
                  </Button>
                ) : null}
              </>
            }
          >
            {showReportDateHint ? (
              <Banner tone="warning" withIcon>
                <span data-testid="appointment-report-date-hint">
                  {reportTooEarlyHint}
                </span>
              </Banner>
            ) : null}

            {canResubmitRejectedReport ? (
              <Banner tone="warning" withIcon>
                {appointmentText("appointments_the_latest_report_was_returned_update_the_hours_or_text")}
                {/* The reviewer's reason is what the revision has to address. */}
                {detailReport?.notes ? (
                  <span className="mt-1 block" data-testid="appointment-report-revision-note">
                    <span className="font-medium">
                      {t.appointments_report_reviewer_notes}:
                    </span>{" "}
                    {detailReport.notes}
                  </span>
                ) : null}
              </Banner>
            ) : null}

            {canSubmitInterpreterReport ? (
              <div className="grid gap-4 md:grid-cols-[180px_minmax(0,1fr)]">
                <Field label={appointmentText("appointments_report_hours")}>
                  {/* Quarter-hour arrow step, the rule of the report (QA
                      T2-29), with form noValidate: the browser never silently
                      blocks a value such as 120 (QA 2026-11-01, W2 N4); the
                      submit handler validates and explains any error. */}
                  <Input
                    type="number"
                    step="0.25"
                    value={form.hours}
                    onChange={(event) =>
                      dispatchReportState((current) => ({
                        form: {
                          ...current.form,
                          hours: event.target.value,
                        },
                        formError: "",
                      }))
                    }
                    className={cn(
                      appointmentFilterControlClassName,
                      "text-base lg:text-sm pointer-coarse:text-base",
                    )}
                  />
                </Field>
                <Field label={reportTextLabel}>
                  <textarea
                    value={form.reportText}
                    onChange={(event) =>
                      dispatchReportState((current) => ({
                        form: {
                          ...current.form,
                          reportText: event.target.value,
                        },
                      }))
                    }
                    className={cn(
                      appointmentTextareaControlClassName,
                      "text-base lg:text-sm pointer-coarse:text-base",
                    )}
                    rows={5}
                    placeholder={reportTextPlaceholder}
                  />
                </Field>
              </div>
            ) : null}

            {showReportReviewActions && detailReport ? (
              <>
                {!canSubmitInterpreterReport ? (
                  <div className={cn("rounded-xl px-4 py-3", tokens.surface.mutedCard)}>
                    <p className={tokens.text.label}>
                      {appointmentText("appointments_report_hours")}
                    </p>
                    <p
                      data-testid="report-review-hours"
                      className="mt-2 font-mono text-sm tabular-nums text-foreground"
                    >
                      {reportHoursText(detailReport.hours)}
                    </p>
                    <p className={cn(tokens.text.label, "mt-4")}>
                      {reportTextLabel}
                    </p>
                    <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                      {detailReport.report_text ||
                        appointmentText("appointments_no_free_text_report_submitted")}
                    </p>
                  </div>
                ) : null}
                <Field label={reviewCommentLabel}>
                  <textarea
                    value={rejectReason}
                    onChange={(event) =>
                      dispatchReportState({ rejectReason: event.target.value, formError: "" })
                    }
                    className={cn(
                      appointmentTextareaControlClassName,
                      "text-base lg:text-sm pointer-coarse:text-base",
                    )}
                    rows={4}
                    placeholder={reviewCommentPlaceholder}
                    data-testid="report-review-note"
                  />
                  <p className="mt-1.5 text-xs text-muted-foreground">
                    {reviewCommentHint}
                  </p>
                </Field>
              </>
            ) : null}
          </AppointmentEditorSheet>
        </ReportSubmissionScope>
      ) : null}
    </div>
  );
}

function AppointmentReportSection(...args: Parameters<typeof useAppointmentReportSectionContent>) {
  return useAppointmentReportSectionContent(...args);
}

export const MemoizedAppointmentReportSection = memo(AppointmentReportSection);
