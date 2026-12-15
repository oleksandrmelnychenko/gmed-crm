import {
  memo,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";

import { AllDayToggle } from "../shared/all-day-toggle";
import { CalendarClock, CalendarPlus, Hospital, LoaderCircle, NotebookPen, Plus, Video } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { isOnlineAppointmentAllowed } from "@/lib/video-call/appointment-window";
import { videoCallTexts } from "@/lib/video-call/texts";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  CONFIRMED_DISMISS_REASON,
  confirmDirtyDismiss,
} from "@/components/ui/dismissal-guard";
import { Input } from "@/components/ui/input";
import {
  Banner,
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import {
  CARE_PATH_KIND_OPTIONS,
  RECURRENCE_FREQUENCY_OPTIONS,
  appointmentTypeOptionsForRole,
} from "@/pages/appointments/model/constants";
import { getProviderDoctors } from "@/pages/appointments/data/provider-doctors";
import { useDebouncedValue } from "@/pages/appointments/data/use-debounced-value";
import {
  reconcileCreateOrderId,
  usePatientOrderOptionsState,
} from "@/pages/appointments/data/use-patient-order-options";
import {
  appointmentEndDateProblem,
  hasValidAppointmentSpanTimes,
  moveAppointmentFormDate,
} from "@/pages/appointments/model/appointment-span";
import { useAppointmentEndAutofill } from "@/pages/appointments/model/time-autofill";
import {
  doctorLabel,
  patientName,
  providerLabel,
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import { buildConflictQuery } from "@/pages/appointments/model/query-builders";
import {
  useScheduleWarnings,
} from "@/pages/appointments/model/schedule-warnings";
import {
  providerSelectionFitsAppointmentScope,
} from "@/pages/appointments/model/provider-taxonomy";
import type {
  AppointmentCarePathKind,
  AppointmentFormState,
  AppointmentKind,
  AppointmentListItem,
  AppointmentRecurrenceFrequency,
  ConflictSummary,
  DoctorOption,
  InterpreterOption,
  PatientSummary,
  ProviderSummary,
  StaffOption,
} from "@/pages/appointments/model/types";
import { assignableInterpreterOptions } from "@/pages/appointments/model/types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import {
  hasAppointmentFormChanges,
  nextAppointmentForm,
} from "@/pages/appointments/model/form-factories";
import {
  buildCreateAppointmentPayload,
  validateCreateAppointmentForm,
} from "@/pages/appointments/model/create-payload";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { filterAppointmentOwnerOptions } from "@/pages/appointments/model/staff-roles";
import {
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
  Field,
} from "@/pages/appointments/ui/shared/workspace-primitives";
import {
  ConflictPanel,
  ScheduleWarningsPanel,
} from "@/pages/appointments/ui/shared/schedule-panels";
import { AdditionalDoctorsField } from "@/pages/appointments/ui/shared/additional-doctors-field";
import {
  localizePipelineAppointments,
  type OrderPipeline,
} from "@/pages/orders/model/order-pipeline";
import {
  buildPlannerEstimateItems,
  minutesToTime,
  timeToMinutes,
  visitDurationLabel,
} from "@/pages/orders/model/order-visit-planner";

const createSheetInputClassName = inputClass;
const createSheetSelectClassName = selectClass;
const createSheetTextareaClassName = textareaClass;

export type CreateAppointmentSheetProps = {
  open: boolean;
  title: string;
  seed: AppointmentFormState;
  draft?: AppointmentFormState | null;
  appointments: AppointmentListItem[];
  patients: PatientSummary[];
  providers: ProviderSummary[];
  providersError?: string;
  providersLoading?: boolean;
  taxonomyNodes: ProviderTaxonomyNode[];
  interpreters: InterpreterOption[];
  staff: StaffOption[];
  userId?: string;
  userRole?: string;
  onOpenChange: (open: boolean) => void;
  onDraftChange?: (draft: AppointmentFormState) => void;
  onDraftDiscard?: () => void;
  onCreated: (result: { id: string; notice: string }) => void;
  onPlannedNext?: () => void;
};

type CreateAppointmentSheetState = {
  form: AppointmentFormState;
  baseline: AppointmentFormState;
  doctors: DoctorOption[];
  conflicts: ConflictSummary | null;
  error: string;
  busy: boolean;
  savedCount: number;
  savedSummary: string;
  savedNotice: string;
};

function isConfirmedDismiss(
  eventDetails?: AppointmentEditorSheetOpenChangeDetails,
) {
  return (
    (eventDetails as { reason?: string } | undefined)?.reason ===
    CONFIRMED_DISMISS_REASON
  );
}

type CreateAppointmentSheetPatch =
  | Partial<CreateAppointmentSheetState>
  | ((current: CreateAppointmentSheetState) => Partial<CreateAppointmentSheetState>);

function createAppointmentSheetReducer(
  state: CreateAppointmentSheetState,
  patch: CreateAppointmentSheetPatch,
): CreateAppointmentSheetState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function resolveStateAction<T>(value: SetStateAction<T>, current: T) {
  return typeof value === "function"
    ? (value as (currentValue: T) => T)(current)
    : value;
}

function useCreateAppointmentSheetContent({
  open,
  title,
  seed,
  draft,
  appointments,
  patients,
  providers,
  providersError: providersErrorProp,
  providersLoading: providersLoadingProp,
  taxonomyNodes,
  interpreters,
  staff,
  userId,
  userRole,
  onOpenChange,
  onDraftChange,
  onDraftDiscard,
  onCreated,
  onPlannedNext,
}: CreateAppointmentSheetProps) {
  const providersError = providersErrorProp ?? "";
  const providersLoading = providersLoadingProp ?? false;
  const {
    appointmentText,
    appointmentTypeLabel,
    carePathKindLabel,
    recurrenceFrequencyLabel,
    staffLabel,
  } = useAppointmentLabels();
  const {
    buildLocalScheduleWarnings,
    buildScheduleNotice,
    formatScheduleConflictError,
  } = useScheduleWarnings();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const interpreterFieldLabel = appointmentText("appointments_interpreter");
  const orderFieldLabel = appointmentText("appointments_order");
  const [sheetState, dispatchSheetState] = useReducer(
    createAppointmentSheetReducer,
    undefined,
    () => ({
      form: draft ?? seed,
      baseline: draft ?? seed,
      doctors: [],
      conflicts: null,
      error: "",
      busy: false,
      savedCount: 0,
      savedSummary: "",
      savedNotice: "",
    }),
  );
  const {
    form,
    baseline,
    doctors,
    conflicts,
    error,
    busy,
    savedCount,
    savedSummary,
    savedNotice,
  } = sheetState;
  const savedBannerRef = useRef<HTMLDivElement | null>(null);
  const latestDraftRef = useRef<AppointmentFormState | null>(draft ?? null);
  const wasOpenRef = useRef(false);
  const endAutofill = useAppointmentEndAutofill();
  const setForm = (nextValue: SetStateAction<AppointmentFormState>) => {
    dispatchSheetState((current) => ({
      form: resolveStateAction(nextValue, current.form),
      conflicts: current.conflicts ? null : current.conflicts,
      error: current.error ? "" : current.error,
    }));
  };
  const isDirty = useMemo(
    () => hasAppointmentFormChanges(form, baseline),
    [baseline, form],
  );
  const { orders: patientOrders, loaded: patientOrdersLoaded } =
    usePatientOrderOptionsState(form.patientId);
  useEffect(() => {
    dispatchSheetState((current) => {
      const { orderId } = current.form;
      const next = reconcileCreateOrderId(orderId, patientOrders, patientOrdersLoaded);
      return orderId === next ? current : { form: { ...current.form, orderId: next } };
    });
  }, [patientOrders, patientOrdersLoaded]);
  const typeOptions = useMemo(() => appointmentTypeOptionsForRole(userRole), [userRole]);
  useEffect(() => {
    dispatchSheetState((current) => {
      if (typeOptions.includes(current.form.appointmentType)) return current;
      const nextType = typeOptions[0];
      if (!nextType) return current;
      return {
        form: {
          ...current.form,
          appointmentType: nextType,
          carePathKind: "regular",
          providerTaxonomyNodeId: "",
          additionalDoctors: nextType === "medical" ? current.form.additionalDoctors : [],
          skipMedicalProviderBinding: false,
          isOnline: nextType === "internal" ? false : current.form.isOnline,
        },
      };
    });
  }, [typeOptions]);

  useEffect(() => {
    latestDraftRef.current = draft ?? null;
  }, [draft]);

  function requestClose() {
    if (confirmDirtyDismiss(isDirty, t.common_overlay_dismiss_blocked)) {
      onDraftDiscard?.();
      onOpenChange(false);
    }
  }

  function handleEditorOpenChange(
    nextOpen: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    if (!nextOpen) {
      if (isConfirmedDismiss(eventDetails) || (savedCount > 0 && !isDirty)) {
        onDraftDiscard?.();
      } else {
        onDraftChange?.(form);
      }
    }

    onOpenChange(nextOpen);
  }

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      const nextForm = latestDraftRef.current ?? seed;
      dispatchSheetState({
        form: nextForm,
        baseline: nextForm,
        doctors: [],
        conflicts: null,
        error: "",
        busy: false,
        savedCount: 0,
        savedSummary: "",
        savedNotice: "",
      });
    }
    wasOpenRef.current = open;
  }, [open, seed]);

  useEffect(() => {
    if (savedCount > 0) {
      savedBannerRef.current?.scrollIntoView({ block: "nearest" });
    }
  }, [savedCount]);

  const scheduleWarningLabels = useMemo(
    () => ({
      patients_assign_owner: tr.patients_assign_owner,
      common_doctor: tr.common_doctor,
      common_provider: tr.common_provider,
    }),
    [tr.common_doctor, tr.common_provider, tr.patients_assign_owner],
  );
  const localWarnings = useMemo(
    () =>
      buildLocalScheduleWarnings(
        appointments,
        {
          date: form.date,
          timeStart: form.timeStart,
          timeEnd: form.timeEnd,
          endDate: form.endDate,
          ownerUserId: form.ownerUserId || userId || null,
          providerId: form.providerId || null,
          doctorId: form.doctorId || null,
          additionalDoctorIds: (form.additionalDoctors ?? []).map((item) => item.doctor_id),
        },
        scheduleWarningLabels,
      ),
    [
      appointments,
      buildLocalScheduleWarnings,
      form.date,
      form.endDate,
      form.timeStart,
      form.timeEnd,
      form.ownerUserId,
      form.providerId,
      form.doctorId,
      form.additionalDoctors,
      scheduleWarningLabels,
      userId,
    ],
  );
  const selectedProvider = useMemo(
    () => providers.find((provider) => provider.id === form.providerId) ?? null,
    [form.providerId, providers],
  );
  const ownerOptions = useMemo(
    () => {
      const filtered = filterAppointmentOwnerOptions(staff, userRole, userId);

      if (
        !form.ownerUserId ||
        filtered.some((member) => member.id === form.ownerUserId)
      ) {
        return filtered;
      }

      const currentOwner = staff.find((member) => member.id === form.ownerUserId);
      if (currentOwner) {
        return [currentOwner, ...filtered];
      }

      if (userId && form.ownerUserId === userId && userRole) {
        return [
          {
            id: userId,
            name: appointmentText("patients_current_user"),
            role: userRole,
          },
          ...filtered,
        ];
      }

      return filtered;
    },
    [appointmentText, form.ownerUserId, staff, userId, userRole],
  );
  useEffect(() => {
    if (providersLoading && providers.length === 0) {
      return;
    }
    if (
      providerSelectionFitsAppointmentScope(
        providers,
        form.providerId,
        form.appointmentType,
        form.providerTaxonomyNodeId,
      )
    ) {
      return;
    }

    setForm((current) => ({
      ...current,
      providerId: "",
      doctorId: "",
    }));
  }, [
    form.appointmentType,
    form.providerId,
    form.providerTaxonomyNodeId,
    providers,
    providersLoading,
  ]);
  const conflictQuery = useMemo(() => {
    if (!open || !form.patientId || !form.date) return "";
    return buildConflictQuery(
      form.patientId,
      "",
      form.date,
      form.timeStart,
      form.timeEnd,
      form.interpreterId,
      form.doctorId,
      form.endDate,
      (form.additionalDoctors ?? []).map((item) => item.doctor_id),
    );
  }, [
    open,
    form.patientId,
    form.date,
    form.endDate,
    form.timeStart,
    form.timeEnd,
    form.interpreterId,
    form.doctorId,
    form.additionalDoctors,
  ]);
  const debouncedConflictQuery = useDebouncedValue(conflictQuery);

  useEffect(() => {
    if (!form.providerId) {
      dispatchSheetState((current) => ({
        doctors: [],
        form: current.form.doctorId
          ? { ...current.form, doctorId: "" }
          : current.form,
      }));
      return;
    }
    let active = true;
    getProviderDoctors(form.providerId)
      .then((rows) => {
        if (active) dispatchSheetState({ doctors: rows });
      })
      .catch(() => {
        if (active) dispatchSheetState({ doctors: [] });
      });
    return () => {
      active = false;
    };
  }, [form.providerId]);

  useEffect(() => {
    if (!debouncedConflictQuery) {
      dispatchSheetState({ conflicts: null });
      return;
    }
    let active = true;
    apiFetch<ConflictSummary>(debouncedConflictQuery)
      .then((value) => {
        if (active) dispatchSheetState({ conflicts: value });
      })
      .catch(() => {
        if (active) dispatchSheetState({ conflicts: null });
      });
    return () => {
      active = false;
    };
  }, [debouncedConflictQuery]);

  const [orderPipeline, setOrderPipeline] = useState<{
    orderId: string;
    pipeline: OrderPipeline;
  } | null>(null);
  useEffect(() => {
    if (!open || !form.orderId || form.appointmentType !== "medical") return;
    let active = true;
    apiFetch<OrderPipeline>(`/orders/${encodeURIComponent(form.orderId)}/pipeline`)
      .then((pipeline) => {
        if (active) setOrderPipeline({ orderId: form.orderId, pipeline });
      })
      .catch(() => {
        if (active) setOrderPipeline(null);
      });
    return () => {
      active = false;
    };
  }, [open, form.orderId, form.appointmentType, savedCount]);

  const estimateItems = useMemo(() => {
    if (!form.orderId || form.appointmentType !== "medical") return [];
    if (!orderPipeline || orderPipeline.orderId !== form.orderId) return [];
    const { pipeline } = orderPipeline;
    if (!pipeline.medical?.visible) return [];
    return buildPlannerEstimateItems({
      workTypes: pipeline.medical.work_types ?? [],
      estimateServices: pipeline.medical.estimate_services ?? [],
      appointments: localizePipelineAppointments(pipeline).appointments,
      lang,
    });
  }, [form.orderId, form.appointmentType, orderPipeline, lang]);
  const pendingEstimateCount = useMemo(
    () => estimateItems.filter((item) => item.state === "pending").length,
    [estimateItems],
  );
  const selectedEstimateKey = useMemo(() => {
    const normalizedTitle = form.title.trim().toLowerCase().replace(/\s+/g, " ");
    if (!normalizedTitle) return "";
    return (
      estimateItems.find((item) =>
        item.matchTitles.some(
          (alias) => alias === normalizedTitle || (alias.length >= 6 && normalizedTitle.includes(alias)),
        ),
      )?.key ?? ""
    );
  }, [estimateItems, form.title]);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const submitter = (event.nativeEvent as SubmitEvent).submitter;
    const planNext = submitter?.dataset.planNext === "true";
    dispatchSheetState({
      busy: true,
      error: "",
    });
    await runWithErrorHandling(
      async () => {
        const validation = validateCreateAppointmentForm(form, {
          patientRequired: `${t.orders_patient}: ${t.cf_required}`,
          titleRequired: `${t.appointments_title_col}: ${t.cf_required}`,
          dateRequired: `${t.appointments_date}: ${t.cf_required}`,
          medicalProviderRequired: appointmentText("appointments_medical_provider_required"),
          timePairError: t.appointments_time_pair_error,
          timeRangeError: t.appointments_time_range_error,
          endDateBeforeStartError: appointmentText("appointments_end_date_before_start_error"),
          endDateTooFarError: appointmentText("appointments_end_date_too_far_error"),
          multiDayRepeatError: appointmentText("appointments_multi_day_recurrence_error"),
          repeatIntervalError: t.appointments_repeat_interval_error,
          repeatRequireEndError: t.appointments_repeat_require_end_error,
        });
        if (validation.error) {
          dispatchSheetState({ error: validation.error, busy: false });
          return;
        }
        const result = await apiFetch<{
          id: string;
          conflicts?: ConflictSummary;
          series_created_count?: number;
        }>("/appointments", {
          method: "POST",
          body: JSON.stringify(
            buildCreateAppointmentPayload(
              form,
              validation.repeatInterval,
              validation.repeatCount,
            ),
          ),
        });
        const notice = buildScheduleNotice(result.conflicts, localWarnings);
        if (planNext) {
          dispatchSheetState((current) => {
            const next = nextAppointmentForm(current.form);
            return {
              form: next,
              baseline: next,
              conflicts: null,
              error: "",
              busy: false,
              savedCount: current.savedCount + 1,
              savedSummary: t.appointments_planned_saved
                .replace("{count}", String(current.savedCount + 1))
                .replace("{title}", form.title.trim())
                .replace("{date}", formatAppDate(form.date)),
              savedNotice: notice,
            };
          });
          onPlannedNext?.();
          return;
        }
        onCreated({ id: result.id, notice });
        onOpenChange(false);
      },
      (submitError) => {
        dispatchSheetState({
          error: formatScheduleConflictError(
            submitError,
            appointmentText("appointments_failed_to_create_appointment"),
          ),
          busy: false,
        });
      },
    );
  }

  const canPlanNext = Boolean(form.orderId);

  return (
    <AppointmentEditorSheet
      icon={CalendarPlus}
      open={open}
      onOpenChange={handleEditorOpenChange}
      dirty={isDirty}
      title={title}
      maxWidthClassName="sm:max-w-[760px]"
      onSubmit={handleSubmit}
      footerError={error || undefined}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={requestClose}
          >
            {savedCount > 0 ? t.users_done : tr.common_cancel}
          </Button>
          {canPlanNext ? (
            <>
              <Button
                type="submit"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg px-3.5"
                disabled={busy}
              >
                {t.common_save}
              </Button>
              <Button
                type="submit"
                data-plan-next="true"
                size="sm"
                className="h-8 rounded-lg gap-1.5 px-3.5"
                disabled={busy}
              >
                {busy ? (
                  <LoaderCircle className="size-3.5 animate-spin" />
                ) : (
                  <Plus className="size-3.5" />
                )}
                {busy ? t.patients_creating : t.appointments_save_and_plan_next}
              </Button>
            </>
          ) : (
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg gap-1.5 px-3.5"
              disabled={busy}
            >
              {busy ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : (
                <Plus className="size-3.5" />
              )}
              {busy ? t.patients_creating : t.appointments_new}
            </Button>
          )}
        </>
      }
    >
      <div className="space-y-4">
        {savedCount > 0 ? (
          <div ref={savedBannerRef} className="space-y-2" data-testid="appointment-planned-saved">
            <div
              role="status"
              className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-200"
            >
              {savedSummary}
            </div>
            {savedNotice ? <Banner tone="warning">{savedNotice}</Banner> : null}
          </div>
        ) : null}
        <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
                <h3><SectionHeading icon={CalendarClock}>{appointmentText("appointments_appointment_and_timing")}</SectionHeading></h3>
                <div className="grid grid-cols-1 gap-4 @lg:grid-cols-3">
                  <Field compact required label={t.orders_patient}>
                    <NativeComboboxSelect
                      value={form.patientId}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          patientId: event.target.value,
                        }))
                      }
                      className={createSheetSelectClassName}
                    >
                      <option value="">{t.orders_patient}</option>
                      {patients.map((patient) => (
                        <option key={patient.id} value={patient.id}>
                          {patient.patient_id} · {patientName(patient)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field compact label={t.appointments_type}>
                    <NativeComboboxSelect
                      value={form.appointmentType}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          appointmentType:
                            event.target.value as AppointmentKind,
                          carePathKind:
                            event.target.value === "medical" ? current.carePathKind : "regular",
                          providerTaxonomyNodeId: "",
                          providerId: event.target.value === "internal" ? "" : current.providerId,
                          doctorId: event.target.value === "internal" ? "" : current.doctorId,
                          additionalDoctors:
                            event.target.value === "medical" ? current.additionalDoctors : [],
                          skipMedicalProviderBinding:
                            event.target.value === "medical"
                              ? current.skipMedicalProviderBinding
                              : false,
                          isOnline:
                            event.target.value === "internal" ? false : current.isOnline,
                        }))
                      }
                      className={createSheetSelectClassName}
                    >
                      {typeOptions.map((value) => (
                        <option key={value} value={value}>
                          {appointmentTypeLabel(value, tr)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field
                    compact
                    label={appointmentText("appointments_care_path")}
                  >
                    <NativeComboboxSelect
                      value={form.carePathKind}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          carePathKind:
                            event.target.value as AppointmentCarePathKind,
                        }))
                      }
                      disabled={form.appointmentType !== "medical"}
                      className={createSheetSelectClassName}
                    >
                      {CARE_PATH_KIND_OPTIONS.map((value) => (
                        <option key={value} value={value}>
                          {carePathKindLabel(value)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                </div>
                {estimateItems.length > 0 ? (
                  <Field
                    compact
                    label={
                      lang === "de"
                        ? pendingEstimateCount > 0
                          ? `Aus dem Kostenvoranschlag (${pendingEstimateCount} offen)`
                          : "Aus dem Kostenvoranschlag"
                        : pendingEstimateCount > 0
                          ? `Из сметы заказа (осталось ${pendingEstimateCount})`
                          : "Из сметы заказа"
                    }
                  >
                    <NativeComboboxSelect
                      data-testid="create-appointment-estimate-select"
                      value={selectedEstimateKey}
                      onChange={(event) => {
                        const picked = estimateItems.find((item) => item.key === event.target.value);
                        if (!picked) return;
                        setForm((current) => {
                          let nextTimeEnd = current.timeEnd;
                          if (picked.durationMinutes && current.timeStart && !current.endDate) {
                            const startMinutes = timeToMinutes(current.timeStart);
                            if (startMinutes !== null) {
                              const endMinutes = Math.min(24 * 60 - 1, startMinutes + picked.durationMinutes);
                              if (endMinutes > startMinutes) nextTimeEnd = minutesToTime(endMinutes);
                            }
                          }
                          const matchedProvider = picked.doctor
                            ? providers.find(
                                (provider) =>
                                  provider.id === picked.doctor!.providerId &&
                                  provider.provider_type === "medical",
                              )
                            : undefined;
                          const previousProvider = providers.find((item) => item.id === current.providerId);
                          const autoFilledLocation =
                            !current.location.trim() ||
                            (previousProvider !== undefined &&
                              current.location === providerLabel(previousProvider));
                          return {
                            ...current,
                            title: picked.visitTitle,
                            timeEnd: nextTimeEnd,
                            ...(matchedProvider
                              ? {
                                  providerTaxonomyNodeId: "",
                                  providerId: matchedProvider.id,
                                  doctorId: picked.doctor?.doctorId ?? "",
                                  additionalDoctors: (current.additionalDoctors ?? []).filter(
                                    (item) => item.doctor_id !== (picked.doctor?.doctorId ?? ""),
                                  ),
                                  skipMedicalProviderBinding: false,
                                  location: autoFilledLocation
                                    ? providerLabel(matchedProvider)
                                    : current.location,
                                }
                              : {}),
                          };
                        });
                      }}
                      className={createSheetSelectClassName}
                    >
                      <option value="">
                        {lang === "de"
                          ? "Leistung aus dem KV wählen (oder frei eingeben)…"
                          : "Выбрать услугу из сметы (или ввести вручную)…"}
                      </option>
                      {estimateItems.map((item) => {
                        const prefix = item.state === "pending" ? "" : "✓ ";
                        const base = item.subtitle ? `${item.subtitle}: ${item.label}` : item.label;
                        const dur = item.durationMinutes
                          ? ` (${visitDurationLabel(item.durationMinutes, lang === "de")})`
                          : "";
                        return (
                          <option key={item.key} value={item.key}>
                            {`${prefix}${base}${dur}`}
                          </option>
                        );
                      })}
                    </NativeComboboxSelect>
                  </Field>
                ) : null}
                <Field
                  compact
                  required
                  label={t.appointments_title_col}
                  labelAccessory={
                    <FieldAudienceBadge
                      audience={form.appointmentType === "internal" ? "internal" : "patient"}
                      lang={lang}
                    />
                  }
                >
                  <Input
                    value={form.title}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        title: event.target.value,
                      }))
                    }
                    className={cn(
                      createSheetInputClassName,
                      fieldAudienceInputClass(form.appointmentType === "internal" ? "internal" : "patient"),
                    )}
                  />
                </Field>
                <div className="grid grid-cols-1 gap-4 @lg:grid-cols-2 @2xl:grid-cols-4">
                  <Field compact required label={t.appointments_date}>
                    <Input
                      type="date"
                      value={form.date}
                      onChange={(event) =>
                        setForm((current) =>
                          moveAppointmentFormDate(current, event.target.value),
                        )
                      }
                      className={createSheetInputClassName}
                    />
                  </Field>
                  {form.allDay ? null : (
                    <>
                      <Field compact label={appointmentText("appointments_start")}>
                        <Input
                          type="time"
                          value={form.timeStart}
                          aria-invalid={
                            !hasValidAppointmentSpanTimes(
                              form.date,
                              form.endDate,
                              form.timeStart,
                              form.timeEnd,
                            )
                          }
                          onChange={(event) => {
                            const next = endAutofill.changeStart(form, event.target.value);
                            setForm((current) => {
                              const updated = { ...current, ...next };
                              return {
                                ...updated,
                                isOnline: isOnlineAppointmentAllowed(updated) ? updated.isOnline : false,
                              };
                            });
                          }}
                          className={createSheetInputClassName}
                        />
                      </Field>
                      <Field compact label={appointmentText("appointments_end")}>
                        <Input
                          type="time"
                          value={form.timeEnd}
                          aria-invalid={
                            !hasValidAppointmentSpanTimes(
                              form.date,
                              form.endDate,
                              form.timeStart,
                              form.timeEnd,
                            )
                          }
                          onChange={(event) => {
                            const next = endAutofill.changeEnd(form, event.target.value);
                            setForm((current) => {
                              const updated = { ...current, ...next };
                              return {
                                ...updated,
                                isOnline: isOnlineAppointmentAllowed(updated) ? updated.isOnline : false,
                              };
                            });
                          }}
                          className={createSheetInputClassName}
                        />
                      </Field>
                    </>
                  )}
                  <Field compact label={appointmentText("appointments_end_date")}>
                    <Input
                      type="date"
                      value={form.endDate}
                      aria-invalid={Boolean(
                        appointmentEndDateProblem(form.date, form.endDate),
                      )}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          endDate: event.target.value,
                        }))
                      }
                      className={createSheetInputClassName}
                    />
                  </Field>
                </div>
                <AllDayToggle
                  form={form}
                  onChange={(patch) => setForm((current) => ({ ...current, ...patch }))}
                />
                {endAutofill.isEndCapped(form.timeEnd, form) ? (
                  <p className="text-xs text-amber-700 dark:text-amber-300">
                    {t.appointments_time_end_capped}
                  </p>
                ) : null}
                <div className="space-y-3 rounded-lg border border-border/60 bg-card p-3">
                  <label
                    htmlFor="appointment-repeat-enabled"
                    aria-label={t.appointments_repeat_this}
                    className="flex items-start gap-3 text-sm text-foreground"
                  >
                    <input
                      id="appointment-repeat-enabled"
                      type="checkbox"
                      checked={form.repeatEnabled}
                      disabled={Boolean(form.allDay)}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          repeatEnabled: event.target.checked,
                          repeatInterval: current.repeatInterval || "1",
                          repeatCount:
                            event.target.checked &&
                            current.repeatEndMode === "count" &&
                            !current.repeatCount
                              ? "4"
                              : current.repeatCount,
                        }))
                      }
                      className={cn(checkboxClass, "mt-0.5")}
                    />
                    <span>
                      <span className="block font-medium text-foreground">
                        {t.appointments_repeat_this}
                      </span>
                    </span>
                  </label>
                  {form.repeatEnabled ? (
                    <div className="grid grid-cols-1 gap-4 @sm:grid-cols-2 @2xl:grid-cols-4">
                      <Field compact label={t.appointments_repeat_frequency}>
                        <NativeComboboxSelect
                          value={form.repeatFrequency}
                          onChange={(event) =>
                            setForm((current) => ({
                              ...current,
                              repeatFrequency:
                                event.target.value as AppointmentRecurrenceFrequency,
                            }))
                          }
                          className={createSheetSelectClassName}
                        >
                          {RECURRENCE_FREQUENCY_OPTIONS.map((value) => (
                            <option key={value} value={value}>
                              {recurrenceFrequencyLabel(value)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field compact label={t.appointments_repeat_every}>
                        <Input
                          type="number"
                          min="1"
                          step="1"
                          value={form.repeatInterval}
                          onChange={(event) =>
                            setForm((current) => ({
                              ...current,
                              repeatInterval: event.target.value,
                            }))
                          }
                          className={createSheetInputClassName}
                        />
                      </Field>
                      <Field
                        compact
                        label={t.appointments_repeat_end_mode}
                      >
                        <NativeComboboxSelect
                          value={form.repeatEndMode}
                          onChange={(event) =>
                            setForm((current) => ({
                              ...current,
                              repeatEndMode: event.target
                                .value as AppointmentFormState["repeatEndMode"],
                              repeatCount:
                                event.target.value === "count"
                                  ? current.repeatCount || "4"
                                  : "",
                              repeatUntil:
                                event.target.value === "until"
                                  ? current.repeatUntil
                                  : "",
                            }))
                          }
                          className={createSheetSelectClassName}
                        >
                          <option value="count">
                            {t.appointments_repeat_end_count}
                          </option>
                          <option value="until">
                            {t.appointments_repeat_end_until}
                          </option>
                        </NativeComboboxSelect>
                      </Field>
                      {form.repeatEndMode === "count" ? (
                        <Field
                          compact
                          label={appointmentText("appointments_total_occurrences")}
                        >
                          <Input
                            type="number"
                            min="2"
                            step="1"
                            value={form.repeatCount}
                            onChange={(event) =>
                              setForm((current) => ({
                                ...current,
                                repeatCount: event.target.value,
                                repeatUntil: "",
                              }))
                            }
                            className={createSheetInputClassName}
                          />
                        </Field>
                      ) : (
                        <Field
                          compact
                          label={appointmentText("appointments_repeat_until")}
                        >
                          <Input
                            type="date"
                            value={form.repeatUntil}
                            onChange={(event) =>
                              setForm((current) => ({
                                ...current,
                                repeatCount: "",
                                repeatUntil: event.target.value,
                              }))
                            }
                            className={createSheetInputClassName}
                          />
                        </Field>
                      )}
                    </div>
                  ) : null}
                </div>
        </section>
        <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
                <h3><SectionHeading icon={Hospital}>{appointmentText("appointments_provider_and_doctor")}</SectionHeading></h3>
                {providersError ? (
                  <Banner tone="error">{providersError}</Banner>
                ) : null}
                <div className="grid grid-cols-1 gap-4 @lg:grid-cols-3">
                  <div className="@container min-w-0 @lg:col-span-2">
                    <ProviderSelectWithTaxonomyFilter
                      containerClassName="sm:grid-cols-1 @sm:grid-cols-[repeat(auto-fit,minmax(8rem,1fr))]"
                      value={form.providerId}
                      providers={providers}
                      taxonomyNodes={taxonomyNodes}
                      providerType={
                        form.appointmentType === "medical" || form.appointmentType === "non_medical"
                          ? form.appointmentType
                          : ""
                      }
                      taxonomyValue={form.providerTaxonomyNodeId}
                      providerPlaceholder={
                        providersLoading ? t.common_loading : t.common_not_set
                      }
                      taxonomyPlaceholder={t.appointments_provider_category}
                      taxonomyAllLabel={t.providers_all}
                      noProvidersLabel={t.providers_none_in_category}
                      restrictTaxonomyToAvailable
                      showInsuranceFilter
                      insuranceLabel={t.patients_insurance_provider}
                      insurancePlaceholder={t.providers_all}
                      taxonomyLabel={t.appointments_provider_category}
                      providerSelectLabel={t.common_provider}
                      taxonomySelectClassName={createSheetSelectClassName}
                      providerSelectClassName={createSheetSelectClassName}
                      providerDisabled={providersLoading && providers.length === 0}
                      providerLabel={(provider) => providerLabel(provider)}
                      onTaxonomyChange={(providerTaxonomyNodeId) => {
                        setForm((current) => ({
                          ...current,
                          providerTaxonomyNodeId,
                        }));
                      }}
                      onChange={(providerId) => {
                        const provider = providers.find((item) => item.id === providerId);
                        setForm((current) => {
                          const previous = providers.find((item) => item.id === current.providerId);
                          const autoFilled =
                            !current.location.trim() ||
                            (previous !== undefined && current.location === providerLabel(previous));
                          return {
                            ...current,
                            providerId,
                            doctorId: "",
                            skipMedicalProviderBinding: providerId
                              ? false
                              : current.skipMedicalProviderBinding,
                            location: autoFilled
                              ? provider
                                ? providerLabel(provider)
                                : ""
                              : current.location,
                          };
                        });
                      }}
                      disabled={form.appointmentType === "internal"}
                    />
                  </div>
                  <Field compact label={t.common_doctor}>
                    <NativeComboboxSelect
                      value={form.doctorId}
                      onChange={(event) => {
                        const nextDoctorId = event.target.value;
                        setForm((current) => ({
                          ...current,
                          doctorId: nextDoctorId,
                          additionalDoctors: (current.additionalDoctors ?? []).filter(
                            (item) => item.doctor_id !== nextDoctorId,
                          ),
                        }));
                      }}
                      disabled={!form.providerId}
                      className={createSheetSelectClassName}
                    >
                      <option value="">{t.common_not_set}</option>
                      {doctors.map((doctor) => (
                        <option key={doctor.id} value={doctor.id}>
                          {doctorLabel(doctor, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    {form.providerId && doctors.length === 0 ? (
                      <p className="mt-1 text-[11px] leading-tight text-muted-foreground">
                        {t.providers_no_doctors}
                      </p>
                    ) : null}
                  </Field>
                </div>
                {form.appointmentType === "medical" ? (
                  <AdditionalDoctorsField
                    primaryProviderId={form.providerId}
                    primaryProviderName={selectedProvider?.name ?? ""}
                    primaryDoctorId={form.doctorId}
                    sameClinicDoctors={doctors}
                    providers={providers}
                    value={form.additionalDoctors ?? []}
                    onChange={(additionalDoctors) =>
                      setForm((current) => ({
                        ...current,
                        additionalDoctors,
                      }))
                    }
                    selectClassName={createSheetSelectClassName}
                  />
                ) : null}
                {form.appointmentType === "medical" ? (
                  <div className="space-y-2">
                    <div className="flex items-start gap-3 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm text-foreground">
                      <input
                        id="appointment-skip-provider-binding"
                        type="checkbox"
                        checked={form.skipMedicalProviderBinding}
                        aria-labelledby="appointment-skip-provider-binding-label"
                        aria-describedby="appointment-skip-provider-binding-hint"
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            skipMedicalProviderBinding: event.target.checked,
                          }))
                        }
                        disabled={Boolean(form.providerId)}
                        className={cn(checkboxClass, "mt-0.5")}
                      />
                      <span>
                        <span
                          id="appointment-skip-provider-binding-label"
                          className="block font-medium text-foreground"
                        >
                          {appointmentText("appointments_medical_provider_opt_out")}
                        </span>
                        <span
                          id="appointment-skip-provider-binding-hint"
                          className="block text-xs text-muted-foreground"
                        >
                          {appointmentText("appointments_medical_provider_opt_out_hint")}
                        </span>
                      </span>
                    </div>
                    {!form.providerId && !form.skipMedicalProviderBinding ? (
                      <div className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-800">
                        {appointmentText("appointments_medical_provider_required_hint")}
                      </div>
                    ) : null}
                  </div>
                ) : null}
        </section>
        <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
                <h3><SectionHeading icon={NotebookPen}>{appointmentText("appointments_coordination_and_notes")}</SectionHeading></h3>
                <div className="grid grid-cols-1 gap-4 @sm:grid-cols-2">
                  <Field compact label={t.patients_assign_owner}>
                    <NativeComboboxSelect
                      value={form.ownerUserId}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          ownerUserId: event.target.value,
                        }))
                      }
                      className={createSheetSelectClassName}
                    >
                      <option value="">{t.common_not_set}</option>
                      {ownerOptions.map((member) => (
                        <option key={member.id} value={member.id}>
                          {staffLabel(member)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field compact label={orderFieldLabel}>
                    <NativeComboboxSelect
                      value={form.orderId}
                      aria-label={orderFieldLabel}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          orderId: event.target.value,
                        }))
                      }
                      missingValueLabel={
                        patientOrdersLoaded ? undefined : t.common_loading
                      }
                      className={createSheetSelectClassName}
                    >
                      <option value="">{tr.common_not_set}</option>
                      {patientOrders.map((order) => (
                        <option key={order.id} value={order.id}>
                          {order.order_number}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field compact label={interpreterFieldLabel}>
                    <NativeComboboxSelect
                      value={form.interpreterId}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          interpreterId: event.target.value,
                        }))
                      }
                      className={createSheetSelectClassName}
                    >
                      <option value="">{tr.common_not_set}</option>
                      {assignableInterpreterOptions(interpreters, form.interpreterId).map((member) => (
                        <option key={member.id} value={member.id}>
                          {staffLabel(member)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                </div>
                {form.appointmentType === "medical" ? (
                  <label className="flex items-start gap-3 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm text-foreground">
                    <input
                      type="checkbox"
                      checked={form.interpreterNeeded === true}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          interpreterNeeded: event.target.checked ? true : undefined,
                        }))
                      }
                      className={cn(checkboxClass, "mt-0.5")}
                    />
                    <span>
                      <span className="block font-medium text-foreground">
                        {appointmentText("appointments_interpreter_needed")}
                      </span>
                    </span>
                  </label>
                ) : null}
                <div className="grid grid-cols-1 gap-4 @sm:grid-cols-2">
                  <div className="space-y-2">
                    <Field compact label={t.appointments_location}>
                      <Input
                        value={form.location}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            location: event.target.value,
                          }))
                        }
                        placeholder={
                          selectedProvider
                            ? providerLabel(selectedProvider)
                            : appointmentText("appointments_location")
                        }
                        className={createSheetInputClassName}
                      />
                    </Field>
                    <label
                      className={cn(
                        "inline-flex items-center gap-2 text-sm text-foreground",
                        !isOnlineAppointmentAllowed(form) && "opacity-50",
                      )}
                    >
                      <input
                        type="checkbox"
                        data-testid="appointment-is-online"
                        checked={Boolean(form.isOnline && isOnlineAppointmentAllowed(form))}
                        disabled={!isOnlineAppointmentAllowed(form)}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            isOnline: event.target.checked,
                          }))
                        }
                        className={checkboxClass}
                      />
                      <Video aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
                      <span className="font-medium">{videoCallTexts(lang).online}</span>
                    </label>
                  </div>
                  <Field compact label={tr.documents_category}>
                    <Input
                      value={form.category}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          category: event.target.value,
                        }))
                      }
                      className={createSheetInputClassName}
                    />
                  </Field>
                </div>
                <Field
                  compact
                  label={t.patients_notes}
                  labelAccessory={<FieldAudienceBadge audience="internal" lang={lang} />}
                >
                  <textarea
                    value={form.notes}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        notes: event.target.value,
                      }))
                    }
                    className={cn(createSheetTextareaClassName, fieldAudienceInputClass("internal"))}
                    rows={4}
                  />
                </Field>
        </section>
        <ConflictPanel conflicts={conflicts} />
        <ScheduleWarningsPanel warnings={localWarnings} />
      </div>
    </AppointmentEditorSheet>
  );
}

function CreateAppointmentSheet(...args: Parameters<typeof useCreateAppointmentSheetContent>) {
  return useCreateAppointmentSheetContent(...args);
}

export const MemoizedCreateAppointmentSheet = memo(
  CreateAppointmentSheet,
  (prev, next) =>
    prev.open === next.open &&
    prev.seed === next.seed &&
    prev.draft === next.draft &&
    prev.appointments === next.appointments &&
    prev.patients === next.patients &&
    prev.providers === next.providers &&
    prev.providersError === next.providersError &&
    prev.providersLoading === next.providersLoading &&
    prev.taxonomyNodes === next.taxonomyNodes &&
    prev.interpreters === next.interpreters &&
    prev.staff === next.staff &&
    prev.userId === next.userId &&
    prev.userRole === next.userRole &&
    prev.onDraftChange === next.onDraftChange &&
    prev.onDraftDiscard === next.onDraftDiscard &&
    prev.title === next.title &&
    prev.onOpenChange === next.onOpenChange &&
    prev.onCreated === next.onCreated &&
    prev.onPlannedNext === next.onPlannedNext,
);
