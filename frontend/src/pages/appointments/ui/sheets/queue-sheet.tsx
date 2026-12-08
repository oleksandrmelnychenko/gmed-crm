import { memo, useEffect, useMemo, useState, type FormEvent } from "react";

import { CheckCircle2, Clock3, Inbox, ListOrdered, LoaderCircle, Stethoscope, XCircle } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import {
  EmptyCell,
  ListItem,
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { appointmentTimeOfDayLabel } from "@/pages/patients/model/portal-shared";
import { getProviderDoctors } from "@/pages/appointments/data/provider-doctors";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { isAppointmentCompletionTooEarly } from "@/pages/appointments/model/completion-rules";
import {
  defaultAppointmentOwnerUserId,
  statusActionKey,
} from "@/pages/appointments/model/form-factories";
import { filterAppointmentOwnerOptions } from "@/pages/appointments/model/staff-roles";
import {
  useOperationalScopeLabels,
} from "@/pages/appointments/model/operational-scopes";
import {
  useAppointmentFormatters,
} from "@/pages/appointments/model/runtime-formatters";
import {
  appointmentText,
  doctorLabel,
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import {
  currentDateInput,
  hasPairedAppointmentTimes,
  hasValidAppointmentTimeRange,
} from "@/pages/appointments/model/date-time";
import { useAppointmentEndAutofill } from "@/pages/appointments/model/time-autofill";
import {
  assignableInterpreterOptions,
  type AppointmentAttentionItem,
  type AppointmentListItem,
  type AppointmentRequestItem,
  type AppointmentRequestStatus,
  type AppointmentRecurringActionScope,
  type AppointmentStatus,
  type DoctorOption,
  type InterpreterOption,
  type OperationalScope,
  type ProviderSummary,
  type StaffOption,
} from "@/pages/appointments/model/types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import {
  appointmentStatusBadgeClassName,
} from "@/pages/appointments/appearance/status-appearance";
import {
  AppointmentPreviewSheet,
} from "@/pages/appointments/ui/shared/workspace-primitives";

export type QueueSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  appointmentsLoading: boolean;
  metadataLoading: boolean;
  items: AppointmentListItem[];
  appointmentRequests: AppointmentRequestItem[];
  appointmentRequestsLoading: boolean;
  appointmentRequestsError: string;
  currentUserId?: string;
  staff: StaffOption[];
  interpreters: InterpreterOption[];
  providers: ProviderSummary[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providersError?: string;
  openDetailSheet: (appointmentId: string) => void;
  operationalScope: OperationalScope;
  userRole?: string;
  attentionIndex: Map<string, AppointmentAttentionItem>;
  canManageStatus: boolean;
  actionBusy: string;
  requestActionBusy: string;
  scheduleDraft?: QueueScheduleDraft | null;
  onScheduleDraftChange?: (draft: QueueScheduleDraft | null) => void;
  onStatusChange: (
    appointmentId: string,
    status: AppointmentStatus,
    scope?: AppointmentRecurringActionScope,
  ) => Promise<void> | void;
  onReviewRequest: (
    requestId: string,
    status: Extract<AppointmentRequestStatus, "approved" | "rejected">,
  ) => Promise<void> | void;
  onConvertRequest: (
    requestId: string,
    input: ConvertAppointmentRequestInput,
  ) => Promise<void> | void;
  /** Cancels an open (requested or approved) request with a reason. */
  onCancelRequest?: (requestId: string, reason: string) => Promise<void> | void;
};

/**
 * Cancelling an open appointment request needs a reason, which the patient
 * sees in the portal (owner decision 2026-09-28).
 */
function CancelRequestControl({
  disabled,
  onCancel,
}: {
  disabled: boolean;
  onCancel: (reason: string) => Promise<void> | void;
}) {
  const { appointmentText } = useAppointmentLabels();
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  const valid = reason.trim().length >= 3;
  if (!open) {
    return (
      <Button
        type="button"
        size="sm"
        variant="ghost"
        className="min-h-10 rounded-lg text-muted-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <XCircle className="size-3.5" />
        {appointmentText("appointments_request_cancel")}
      </Button>
    );
  }
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Input
        value={reason}
        maxLength={1000}
        placeholder={appointmentText("appointments_request_cancel_reason")}
        onChange={(event) => setReason(event.target.value)}
        className="h-10 min-w-[200px] flex-1 rounded-lg text-base lg:h-8 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
      />
      <Button
        type="button"
        size="sm"
        variant="destructive"
        className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
        disabled={disabled || !valid}
        onClick={() => void onCancel(reason.trim())}
      >
        {appointmentText("appointments_request_cancel")}
      </Button>
    </div>
  );
}

type ConvertAppointmentRequestInput = {
  providerId: string | null;
  doctorId: string | null;
  ownerUserId: string | null;
  interpreterId: string | null;
  orderId: string | null;
  title: string;
  date: string;
  timeStart: string | null;
  timeEnd: string | null;
  location: string | null;
  category: string | null;
  notes: string | null;
  skipMedicalProviderBinding: boolean;
};

export type RequestScheduleFormState = {
  title: string;
  date: string;
  timeStart: string;
  timeEnd: string;
  ownerUserId: string;
  interpreterId: string;
  providerId: string;
  providerTaxonomyNodeId: string;
  doctorId: string;
  skipMedicalProviderBinding: boolean;
  location: string;
  notes: string;
};

export type QueueScheduleDraft = {
  requestId: string;
  form: RequestScheduleFormState;
  error: string;
};

function requestActionKey(
  requestId: string,
  status: Extract<AppointmentRequestStatus, "approved" | "rejected">,
) {
  return `${requestId}:${status}`;
}

function requestConvertActionKey(requestId: string) {
  return `${requestId}:convert`;
}

/** The prefilled title of an appointment scheduled from a portal request. */
export function buildRequestScheduleTitle(
  item: Pick<AppointmentRequestItem, "specialty">,
): string {
  return item.specialty?.trim().slice(0, 200) ?? "";
}

function buildScheduleForm(
  item: AppointmentRequestItem,
  currentUserId?: string,
  currentUserRole?: string,
): RequestScheduleFormState {
  return {
    // The title is what the patient sees in the portal: start from the
    // specialty the patient asked for instead of "Медицинский · <patient>"
    // (a Russian type label with the patient's own name); staff names it.
    title: buildRequestScheduleTitle(item),
    date: item.preferred_date_from || item.preferred_date_to || currentDateInput(),
    timeStart: "",
    timeEnd: "",
    ownerUserId: defaultAppointmentOwnerUserId(currentUserId, currentUserRole),
    interpreterId: "",
    providerId: item.requested_provider_id ?? "",
    providerTaxonomyNodeId: "",
    doctorId: item.requested_provider_id
      ? item.requested_doctor_id ?? ""
      : "",
    skipMedicalProviderBinding: false,
    location: item.location ?? "",
    notes: [item.reason, item.notes].filter(Boolean).join("\n\n"),
  };
}

function requestStatusLabel(status: AppointmentRequestStatus) {
  switch (status) {
    case "requested":
      return appointmentText("appointments_requested");
    case "approved":
      return appointmentText("appointments_approved");
    case "rejected":
      return appointmentText("appointments_rejected_2");
    case "converted":
      return appointmentText("appointments_scheduled");
    case "cancelled":
      return appointmentText("appointments_cancelled_2");
  }
}

function requestStatusClassName(status: AppointmentRequestStatus) {
  switch (status) {
    // Same tones as the patient portal: approved waits for scheduling,
    // converted is done.
    case "requested":
      return "border-amber-200 bg-amber-50 text-amber-700";
    case "approved":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "rejected":
    case "cancelled":
      return "border-rose-200 bg-rose-50 text-rose-700";
    case "converted":
      return "border-emerald-200 bg-emerald-50 text-emerald-700";
  }
}

function preferredWindowLabel(item: AppointmentRequestItem) {
  // DD.MM.YYYY and the patient portal's time-of-day wording.
  const from = item.preferred_date_from ? formatAppDate(item.preferred_date_from) : "";
  const to = item.preferred_date_to ? formatAppDate(item.preferred_date_to) : "";
  const time = item.preferred_time_of_day
    ? appointmentTimeOfDayLabel(item.preferred_time_of_day)
    : "";

  let dateLabel = appointmentText("appointments_flexible_date");
  if (from && to && from !== to) {
    dateLabel = `${from} - ${to}`;
  } else if (from || to) {
    dateLabel = from || to || dateLabel;
  }

  return time ? `${dateLabel} · ${time}` : dateLabel;
}

function useQueueSheetContent({
  open,
  onOpenChange,
  appointmentsLoading,
  metadataLoading,
  items,
  appointmentRequests,
  appointmentRequestsLoading,
  appointmentRequestsError,
  currentUserId,
  staff,
  interpreters,
  providers,
  taxonomyNodes,
  providersError = "",
  openDetailSheet,
  operationalScope,
  userRole,
  attentionIndex,
  canManageStatus,
  actionBusy,
  requestActionBusy,
  scheduleDraft,
  onScheduleDraftChange,
  onStatusChange,
  onReviewRequest,
  onConvertRequest,
  onCancelRequest,
}: QueueSheetProps) {
  const {
    appointmentText,
    appointmentTypeLabel,
    carePathKindLabel,
    staffLabel,
    statusLabel,
  } = useAppointmentLabels();
  const { preferredWindowLabel, requestStatusLabel } = useLanguageHelpers();
  const { formatAppointmentSlotLabel: slotLabel } = useAppointmentFormatters();
  const { operationalScopeReason } = useOperationalScopeLabels();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const hasAppointmentRequests = appointmentRequests.length > 0;
  const hasAppointments = items.length > 0;
  const [activeScheduleRequestId, setActiveScheduleRequestId] = useState(
    scheduleDraft?.requestId ?? "",
  );
  const [scheduleForm, setScheduleForm] =
    useState<RequestScheduleFormState | null>(scheduleDraft?.form ?? null);
  const [scheduleError, setScheduleError] = useState(scheduleDraft?.error ?? "");
  const endAutofill = useAppointmentEndAutofill();
  const [doctorOptions, setDoctorOptions] = useState<{
    providerId: string;
    rows: DoctorOption[];
  }>({ providerId: "", rows: [] });
  const activeScheduleRequestExists = activeScheduleRequestId
    ? appointmentRequests.some((item) => item.id === activeScheduleRequestId)
    : true;
  const isScheduleRequestCurrent =
    !activeScheduleRequestId ||
    appointmentRequestsLoading ||
    Boolean(appointmentRequestsError) ||
    activeScheduleRequestExists;
  const visibleScheduleRequestId = isScheduleRequestCurrent
    ? activeScheduleRequestId
    : "";
  const visibleScheduleForm = isScheduleRequestCurrent ? scheduleForm : null;
  const visibleScheduleError = isScheduleRequestCurrent ? scheduleError : "";
  const visibleProviderId = visibleScheduleForm?.providerId ?? "";
  const doctors =
    doctorOptions.providerId === visibleProviderId ? doctorOptions.rows : [];
  const ownerOptions = useMemo(() => {
    const filtered = filterAppointmentOwnerOptions(staff, userRole, currentUserId);
    const ownerUserId = visibleScheduleForm?.ownerUserId;

    if (
      !ownerUserId ||
      filtered.some((member) => member.id === ownerUserId)
    ) {
      return filtered;
    }

    const currentOwner = staff.find((member) => member.id === ownerUserId);
    if (currentOwner) {
      return [currentOwner, ...filtered];
    }

    if (currentUserId && ownerUserId === currentUserId && userRole) {
      return [
        {
          id: currentUserId,
          name: appointmentText("patients_current_user"),
          role: userRole,
        },
        ...filtered,
      ];
    }

    return filtered;
  }, [currentUserId, staff, userRole, visibleScheduleForm?.ownerUserId]);

  useEffect(() => {
    if (!visibleProviderId) return;

    let active = true;
    void getProviderDoctors(visibleProviderId)
      .then((rows) => {
        if (active) {
          setDoctorOptions({ providerId: visibleProviderId, rows });
        }
      })
      .catch(() => {
        if (active) {
          setDoctorOptions({ providerId: visibleProviderId, rows: [] });
        }
      });
    return () => {
      active = false;
    };
  }, [visibleProviderId]);

  useEffect(() => {
    if (visibleScheduleRequestId && visibleScheduleForm) {
      onScheduleDraftChange?.({
        requestId: visibleScheduleRequestId,
        form: visibleScheduleForm,
        error: visibleScheduleError,
      });
      return;
    }

    onScheduleDraftChange?.(null);
  }, [
    onScheduleDraftChange,
    visibleScheduleError,
    visibleScheduleForm,
    visibleScheduleRequestId,
  ]);

  function resetScheduleForm() {
    setActiveScheduleRequestId("");
    setScheduleForm(null);
    setScheduleError("");
  }

  function handleOpenChange(nextOpen: boolean) {
    onOpenChange(nextOpen);
  }

  function openScheduleForm(item: AppointmentRequestItem) {
    setActiveScheduleRequestId(item.id);
    setScheduleForm(buildScheduleForm(item, currentUserId, userRole));
    setScheduleError("");
  }

  async function handleScheduleSubmit(
    event: FormEvent<HTMLFormElement>,
    item: AppointmentRequestItem,
  ) {
    event.preventDefault();
    if (!scheduleForm) return;
    if (!scheduleForm.title.trim()) {
      setScheduleError(appointmentText("appointments_title_is_required"));
      return;
    }
    if (!scheduleForm.date) {
      setScheduleError(appointmentText("appointments_date_is_required"));
      return;
    }
    if (!hasPairedAppointmentTimes(scheduleForm.timeStart, scheduleForm.timeEnd)) {
      setScheduleError(t.appointments_time_pair_error);
      return;
    }
    if (!hasValidAppointmentTimeRange(scheduleForm.timeStart, scheduleForm.timeEnd)) {
      setScheduleError(t.appointments_time_range_error);
      return;
    }
    if (
      item.appointment_type === "medical" &&
      !scheduleForm.providerId &&
      !scheduleForm.skipMedicalProviderBinding
    ) {
      setScheduleError(appointmentText("appointments_medical_provider_required"));
      return;
    }
    setScheduleError("");
    try {
      await onConvertRequest(item.id, {
        providerId: scheduleForm.providerId || null,
        doctorId: scheduleForm.doctorId || null,
        ownerUserId: scheduleForm.ownerUserId || null,
        interpreterId: scheduleForm.interpreterId || null,
        orderId: item.order_id,
        title: scheduleForm.title,
        date: scheduleForm.date,
        timeStart: scheduleForm.timeStart || null,
        timeEnd: scheduleForm.timeEnd || null,
        location: scheduleForm.location || null,
        category: null,
        notes: scheduleForm.notes || null,
        skipMedicalProviderBinding:
          item.appointment_type === "medical" &&
          !scheduleForm.providerId &&
          scheduleForm.skipMedicalProviderBinding,
      });
      resetScheduleForm();
    } catch {
      // The page-level handler owns the visible error banner.
    }
  }

  return (
    <AppointmentPreviewSheet
      icon={ListOrdered}
      open={open}
      onOpenChange={handleOpenChange}
      title={t.appointments_title}
      maxWidthClassName="sm:max-w-[760px]"
    >
      {appointmentsLoading || metadataLoading ? (
        <div className="flex items-center gap-2 text-xs text-muted-foreground">
          <LoaderCircle className="size-3.5 animate-spin" />
          {t.patients_syncing}
        </div>
      ) : null}
      {appointmentRequestsLoading ? (
        <div className="flex items-center gap-2 text-xs text-muted-foreground">
          <LoaderCircle className="size-3.5 animate-spin" />
          {appointmentText("appointments_loading_portal_requests")}
        </div>
      ) : null}
      {appointmentRequestsError ? (
        <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs font-medium text-rose-700">
          {appointmentRequestsError}
        </div>
      ) : null}
      {hasAppointmentRequests ? (
        <div className="space-y-2.5">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={Inbox}>{appointmentText("appointments_portal_requests")}</SectionHeading>
            </h2>
            <span className="rounded-full border border-border bg-background px-2 py-0.5 text-[11px] font-semibold text-muted-foreground">
              {appointmentRequests.length}
            </span>
          </div>
          {appointmentRequests.map((item) => (
            <ListItem key={item.id} className="space-y-2.5">
              <div className="flex items-start justify-between gap-2.5">
                <div className="min-w-0">
                  <p className="break-words text-sm font-semibold text-foreground">
                    {item.patient_pid ? `${item.patient_pid} · ` : ""}
                    {item.patient_name || appointmentText("appointments_patient")}
                  </p>
                  <p className="break-words text-xs text-muted-foreground">
                    {appointmentTypeLabel(item.appointment_type, tr)} · {carePathKindLabel(item.care_path_kind)}
                  </p>
                </div>
                <span
                  className={cn(
                    "rounded-full border px-2 py-1 text-[10px] font-semibold",
                    requestStatusClassName(item.status),
                  )}
                >
                  {requestStatusLabel(item.status)}
                </span>
              </div>
              <div className="space-y-1 text-xs text-muted-foreground">
                <p className="break-words font-medium text-foreground">
                  {preferredWindowLabel(item)}
                </p>
                {item.requested_provider_name || item.requested_doctor_name ? (
                  <p className="break-words">
                    {[item.requested_provider_name, item.requested_doctor_name]
                      .filter(Boolean)
                      .join(" · ")}
                  </p>
                ) : null}
                {item.specialty ? <p className="break-words">{item.specialty}</p> : null}
                {item.reason ? <p className="break-words">{item.reason}</p> : null}
              </div>
              {onCancelRequest
              && (item.status === "requested" || item.status === "approved") ? (
                <CancelRequestControl
                  disabled={Boolean(requestActionBusy)}
                  onCancel={(reason) => onCancelRequest(item.id, reason)}
                />
              ) : null}
              {item.status === "requested" ? (
                <div className="flex flex-wrap gap-2">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg border-emerald-200 text-emerald-700 hover:bg-emerald-50"
                    disabled={Boolean(requestActionBusy)}
                    onClick={() => void onReviewRequest(item.id, "approved")}
                  >
                    {requestActionBusy === requestActionKey(item.id, "approved") ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : (
                      <CheckCircle2 className="size-3.5" />
                    )}
                    {appointmentText("appointments_approve")}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg border-rose-200 text-rose-700 hover:bg-rose-50"
                    disabled={Boolean(requestActionBusy)}
                    onClick={() => void onReviewRequest(item.id, "rejected")}
                  >
                    {requestActionBusy === requestActionKey(item.id, "rejected") ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : (
                      <XCircle className="size-3.5" />
                    )}
                    {appointmentText("appointments_reject")}
                  </Button>
                </div>
              ) : null}
              {item.status === "approved" ? (
                <div className="space-y-3">
                  {visibleScheduleRequestId === item.id && visibleScheduleForm ? (
                    <form
                      className="space-y-3 rounded-xl border border-border/60 bg-background/70 p-3"
                      onSubmit={(event) => void handleScheduleSubmit(event, item)}
                    >
                      <div className="grid gap-3 md:grid-cols-2">
                        <label className="flex flex-col gap-1.5 md:col-span-2">
                          <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {appointmentText("appointments_title")}
                          </span>
                          <Input
                            value={visibleScheduleForm.title}
                            onChange={(event) =>
                              setScheduleForm((current) =>
                                current
                                  ? { ...current, title: event.target.value }
                                  : current,
                              )
                            }
                            className={inputClass}
                          />
                        </label>
                        <label className="flex flex-col gap-1.5">
                          <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {appointmentText("appointments_date")}
                          </span>
                          <Input
                            type="date"
                            value={visibleScheduleForm.date}
                            onChange={(event) =>
                              setScheduleForm((current) =>
                                current
                                  ? { ...current, date: event.target.value }
                                  : current,
                              )
                            }
                            className={inputClass}
                          />
                        </label>
                        <div className="grid grid-cols-2 gap-2">
                          <label className="flex flex-col gap-1.5">
                            <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                              {appointmentText("appointments_start")}
                            </span>
                            <Input
                              type="time"
                              value={visibleScheduleForm.timeStart}
                              aria-invalid={
                                !hasValidAppointmentTimeRange(
                                  visibleScheduleForm.timeStart,
                                  visibleScheduleForm.timeEnd,
                                )
                              }
                              onChange={(event) => {
                                const next = endAutofill.changeStart(
                                  visibleScheduleForm,
                                  event.target.value,
                                );
                                setScheduleForm((current) =>
                                  current ? { ...current, ...next } : current,
                                );
                              }}
                              className={inputClass}
                            />
                          </label>
                          <label className="flex flex-col gap-1.5">
                            <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                              {appointmentText("appointments_end")}
                            </span>
                            <Input
                              type="time"
                              value={visibleScheduleForm.timeEnd}
                              aria-invalid={
                                !hasValidAppointmentTimeRange(
                                  visibleScheduleForm.timeStart,
                                  visibleScheduleForm.timeEnd,
                                )
                              }
                              onChange={(event) => {
                                const next = endAutofill.changeEnd(
                                  visibleScheduleForm,
                                  event.target.value,
                                );
                                setScheduleForm((current) =>
                                  current ? { ...current, ...next } : current,
                                );
                              }}
                              className={inputClass}
                            />
                          </label>
                          {endAutofill.isEndCapped(visibleScheduleForm.timeEnd) ? (
                            <p className="col-span-2 text-xs text-amber-700 dark:text-amber-300">
                              {t.appointments_time_end_capped}
                            </p>
                          ) : null}
                        </div>
                        {item.appointment_type === "medical" ? (
                          <div className="space-y-3 md:col-span-2">
                            {providersError ? (
                              <p className="text-xs font-medium text-rose-700">
                                {providersError}
                              </p>
                            ) : null}
                            <div className="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(180px,0.55fr)]">
                              <ProviderSelectWithTaxonomyFilter
                                value={visibleScheduleForm.providerId}
                                providers={providers}
                                taxonomyNodes={taxonomyNodes}
                                providerType="medical"
                                taxonomyValue={
                                  visibleScheduleForm.providerTaxonomyNodeId
                                }
                                providerPlaceholder={t.common_not_set}
                                taxonomyPlaceholder={
                                  t.appointments_provider_category
                                }
                                taxonomyAllLabel={t.providers_all}
                                noProvidersLabel={t.providers_none_in_category}
                                restrictTaxonomyToAvailable
                                showInsuranceFilter
                                insuranceLabel={t.patients_insurance_provider}
                                insurancePlaceholder={t.providers_all}
                                taxonomyLabel={t.appointments_provider_category}
                                providerSelectLabel={t.common_provider}
                                taxonomySelectClassName={selectClass}
                                providerSelectClassName={selectClass}
                                providerLabel={(provider) => provider.name}
                                onTaxonomyChange={(providerTaxonomyNodeId) =>
                                  setScheduleForm((current) =>
                                    current
                                      ? {
                                          ...current,
                                          providerTaxonomyNodeId,
                                        }
                                      : current,
                                  )
                                }
                                onChange={(providerId) =>
                                  setScheduleForm((current) =>
                                    current
                                      ? {
                                          ...current,
                                          providerId,
                                          doctorId: "",
                                          skipMedicalProviderBinding: providerId
                                            ? false
                                            : current.skipMedicalProviderBinding,
                                        }
                                      : current,
                                  )
                                }
                              />
                              <label className="flex flex-col gap-1.5">
                                <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                  {t.common_doctor}
                                </span>
                                <NativeComboboxSelect
                                  value={visibleScheduleForm.doctorId}
                                  onChange={(event) =>
                                    setScheduleForm((current) =>
                                      current
                                        ? {
                                            ...current,
                                            doctorId: event.target.value,
                                          }
                                        : current,
                                    )
                                  }
                                  disabled={!visibleScheduleForm.providerId}
                                  className={selectClass}
                                >
                                  <option value="">{t.common_not_set}</option>
                                  {doctors.map((doctor) => (
                                    <option key={doctor.id} value={doctor.id}>
                                      {doctorLabel(doctor, lang)}
                                    </option>
                                  ))}
                                </NativeComboboxSelect>
                              </label>
                            </div>
                            <label className="flex items-start gap-3 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm text-foreground">
                              <input
                                type="checkbox"
                                checked={
                                  visibleScheduleForm.skipMedicalProviderBinding
                                }
                                onChange={(event) =>
                                  setScheduleForm((current) =>
                                    current
                                      ? {
                                          ...current,
                                          skipMedicalProviderBinding:
                                            event.target.checked,
                                        }
                                      : current,
                                  )
                                }
                                disabled={Boolean(
                                  visibleScheduleForm.providerId,
                                )}
                                className={cn(checkboxClass, "mt-0.5")}
                              />
                              <span>
                                <span className="block font-medium text-foreground">
                                  {appointmentText(
                                    "appointments_medical_provider_opt_out",
                                  )}
                                </span>
                                <span className="block text-xs text-muted-foreground">
                                  {appointmentText(
                                    "appointments_medical_provider_opt_out_hint",
                                  )}
                                </span>
                              </span>
                            </label>
                          </div>
                        ) : null}
                        <label className="flex flex-col gap-1.5">
                          <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {t.patients_assign_owner}
                          </span>
                          <NativeComboboxSelect
                            value={visibleScheduleForm.ownerUserId}
                            onChange={(event) =>
                              setScheduleForm((current) =>
                                current
                                  ? { ...current, ownerUserId: event.target.value }
                                  : current,
                              )
                            }
                            className={selectClass}
                          >
                            <option value="">{t.common_not_set}</option>
                            {ownerOptions.map((member) => (
                              <option key={member.id} value={member.id}>
                                {staffLabel(member)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </label>
                        <label className="flex flex-col gap-1.5">
                          <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {appointmentText("appointments_interpreter")}
                          </span>
                          <NativeComboboxSelect
                            value={visibleScheduleForm.interpreterId}
                            onChange={(event) =>
                              setScheduleForm((current) =>
                                current
                                  ? { ...current, interpreterId: event.target.value }
                                  : current,
                              )
                            }
                            className={selectClass}
                          >
                            <option value="">{t.common_not_set}</option>
                            {assignableInterpreterOptions(
                              interpreters,
                              visibleScheduleForm.interpreterId,
                            ).map((member) => (
                              <option key={member.id} value={member.id}>
                                {staffLabel(member)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </label>
                        <label className="flex flex-col gap-1.5 md:col-span-2">
                          <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {appointmentText("appointments_location_2")}
                          </span>
                          <Input
                            value={visibleScheduleForm.location}
                            onChange={(event) =>
                              setScheduleForm((current) =>
                                current
                                  ? { ...current, location: event.target.value }
                                  : current,
                              )
                            }
                            className={inputClass}
                          />
                        </label>
                        <label className="flex flex-col gap-1.5 md:col-span-2">
                          <span className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                            {appointmentText("appointments_notes_2")}
                          </span>
                          <textarea
                            value={visibleScheduleForm.notes}
                            onChange={(event) =>
                              setScheduleForm((current) =>
                                current
                                  ? { ...current, notes: event.target.value }
                                  : current,
                              )
                            }
                            className={textareaClass}
                            rows={3}
                          />
                        </label>
                      </div>
                      {item.requested_provider_name || item.requested_doctor_name ? (
                        <p className="text-xs text-muted-foreground">
                          {appointmentText("appointments_requested_provider")}: {[item.requested_provider_name, item.requested_doctor_name].filter(Boolean).join(" · ")}
                        </p>
                      ) : null}
                      {visibleScheduleError ? (
                        <p className="text-xs font-medium text-rose-700">
                          {visibleScheduleError}
                        </p>
                      ) : null}
                      <div className="flex flex-wrap gap-2">
                        <Button
                          type="submit"
                          size="sm"
                          className="h-8 rounded-lg"
                          disabled={Boolean(requestActionBusy)}
                        >
                          {requestActionBusy === requestConvertActionKey(item.id) ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : null}
                          {appointmentText("appointments_schedule_appointment")}
                        </Button>
                        <Button
                          type="button"
                          size="sm"
                          variant="outline"
                          className="h-8 rounded-lg"
                          disabled={Boolean(requestActionBusy)}
                          onClick={resetScheduleForm}
                        >
                          {t.common_cancel}
                        </Button>
                      </div>
                    </form>
                  ) : (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-8 rounded-lg border-sky-200 text-sky-700 hover:bg-sky-50"
                      disabled={Boolean(requestActionBusy)}
                      onClick={() => openScheduleForm(item)}
                    >
                      <Clock3 className="size-3.5" />
                      {appointmentText("appointments_schedule_appointment")}
                    </Button>
                  )}
                </div>
              ) : null}
            </ListItem>
          ))}
        </div>
      ) : null}
      {!hasAppointments && !hasAppointmentRequests ? (
        <EmptyCell>{appointmentText("appointments_queue_empty")}</EmptyCell>
      ) : hasAppointments ? (
        <div className="space-y-2.5">
          {hasAppointmentRequests ? (
            <h2 className="text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={ListOrdered}>{appointmentText("appointments_appointment_queue")}</SectionHeading>
            </h2>
          ) : null}
          {items.map((item) => (
            <ListItem key={item.id} className="space-y-2.5">
              <div className="flex items-start justify-between gap-2.5">
                <div className="min-w-0">
                  <button
                    type="button"
                    onClick={() => openDetailSheet(item.id)}
                    className="break-words max-w-full text-left text-sm font-semibold text-foreground transition-colors hover:text-[var(--brand)]"
                  >
                    {item.title}
                  </button>
                  <p className="break-words text-xs text-muted-foreground">
                    {item.patient_pid} · {item.patient_name}
                  </p>
                </div>
                <span
                  className={cn(
                    "rounded-full border px-2 py-1 text-[10px] font-semibold",
                    appointmentStatusBadgeClassName(item.status),
                  )}
                >
                  {statusLabel(item.status)}
                </span>
              </div>
              <div className="flex flex-wrap items-center gap-2.5 text-xs text-muted-foreground">
                <span className="inline-flex items-center gap-1">
                  <Clock3 className="size-3.5" />
                  {slotLabel(item)}
                </span>
                {item.provider_name ? (
                  <span className="inline-flex items-center gap-1">
                    <Stethoscope className="size-3.5" />
                    {item.provider_name}
                  </span>
                ) : null}
                {item.interpreter_needed &&
                !item.interpreter_id &&
                item.type === "medical" &&
                item.status !== "cancelled" &&
                item.status !== "completed" ? (
                  <span className="rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-800">
                    {appointmentText("appointments_interpreter_needed_unassigned")}
                  </span>
                ) : null}
              </div>
              {/* Nothing to say (no curator, no provider): no empty line. */}
              <p className="break-words text-xs font-medium text-muted-foreground empty:hidden">
                {operationalScopeReason(
                  item,
                  operationalScope,
                  userRole,
                  attentionIndex,
                  tr,
                )}
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 rounded-lg"
                  onClick={() => openDetailSheet(item.id)}
                >
                  {t.providers_open}
                </Button>
                {canManageStatus && item.status === "planned" ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg"
                    disabled={Boolean(actionBusy)}
                    onClick={() => void onStatusChange(item.id, "confirmed")}
                  >
                    {actionBusy === statusActionKey(item.id, "confirmed") ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : null}
                    {t.common_confirm}
                  </Button>
                ) : null}
                {canManageStatus &&
                item.status !== "completed" &&
                item.status !== "cancelled" ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg"
                    disabled={
                      Boolean(actionBusy) ||
                      isAppointmentCompletionTooEarly(appointmentLastDay(item))
                    }
                    title={
                      isAppointmentCompletionTooEarly(appointmentLastDay(item))
                        ? appointmentText(
                            "appointments_status_completion_not_before_date",
                          )
                        : undefined
                    }
                    onClick={() => void onStatusChange(item.id, "completed")}
                  >
                    {actionBusy === statusActionKey(item.id, "completed") ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : null}
                    {appointmentText("appointments_complete_action")}
                  </Button>
                ) : null}
                {/* A single appointment is cancelled here too: it stays in the
                    schedule as "cancelled" (the page asks before it does). */}
                {canManageStatus &&
                !item.recurrence_frequency &&
                !item.is_blocked &&
                item.can_edit !== false &&
                item.status !== "completed" &&
                item.status !== "cancelled" ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg border-rose-200 text-rose-700 hover:bg-rose-50"
                    disabled={Boolean(actionBusy)}
                    onClick={() => void onStatusChange(item.id, "cancelled")}
                  >
                    {actionBusy === statusActionKey(item.id, "cancelled") ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : null}
                    {appointmentText("appointments_cancel_confirmation_action")}
                  </Button>
                ) : null}
                {canManageStatus &&
                item.recurrence_frequency &&
                item.status !== "completed" &&
                item.status !== "cancelled" ? (
                  <>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-8 rounded-lg border-rose-200 text-rose-700 hover:bg-rose-50"
                      disabled={Boolean(actionBusy)}
                      onClick={() =>
                        void onStatusChange(item.id, "cancelled", "following")
                      }
                    >
                      {actionBusy ===
                      statusActionKey(item.id, "cancelled", "following") ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : null}
                      {t.appointments_cancel_this_and_following}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-8 rounded-lg border-rose-200 text-rose-700 hover:bg-rose-50"
                      disabled={Boolean(actionBusy)}
                      onClick={() =>
                        void onStatusChange(item.id, "cancelled", "series")
                      }
                    >
                      {actionBusy ===
                      statusActionKey(item.id, "cancelled", "series") ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : null}
                      {t.appointments_cancel_whole_series}
                    </Button>
                  </>
                ) : null}
              </div>
            </ListItem>
          ))}
        </div>
      ) : null}
    </AppointmentPreviewSheet>
  );
}

function QueueSheet(...args: Parameters<typeof useQueueSheetContent>) {
  return useQueueSheetContent(...args);
}

export const MemoizedQueueSheet = memo(QueueSheet);

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  preferredWindowLabel,
  requestStatusLabel,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
