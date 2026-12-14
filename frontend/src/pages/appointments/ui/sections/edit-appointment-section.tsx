import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";
import { CalendarCog, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { isInternalOverlayInteractionEvent } from "@/components/ui/dismissal-guard";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { getProviderDoctors } from "@/pages/appointments/data/provider-doctors";
import { useDebouncedValue } from "@/pages/appointments/data/use-debounced-value";
import { usePatientOrderOptions } from "@/pages/appointments/data/use-patient-order-options";
import {
  APPOINTMENT_REPORTED_FUTURE_DATE_CODE,
  isClosedAppointmentStatus,
} from "@/pages/appointments/model/completion-rules";
import {
  buildEditAppointmentUpdatePayload,
  defaultEditAppointmentRecurrenceScope,
  validateEditAppointmentForm,
} from "@/pages/appointments/model/edit-payload";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { appointmentActionErrorMessage } from "@/pages/appointments/model/error-message";
import {
  buildEditAppointmentForm,
  hasAppointmentFormChanges,
  restoreEditAppointmentRecurrenceFields,
} from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { providerSelectionFitsAppointmentScope } from "@/pages/appointments/model/provider-taxonomy";
import { buildConflictQuery } from "@/pages/appointments/model/query-builders";
import {
  formatScheduleConflictError,
  useScheduleWarnings,
} from "@/pages/appointments/model/schedule-warnings";
import { filterAppointmentOwnerOptions } from "@/pages/appointments/model/staff-roles";
import { useAppointmentEndAutofill } from "@/pages/appointments/model/time-autofill";
import type {
  AppointmentFormState,
  AppointmentRecurringActionScope,
  ConflictSummary,
  DoctorOption,
} from "@/pages/appointments/model/types";
import {
  buildVisitDateWarnings,
  type VisitOrderPeriod,
} from "@/pages/appointments/model/visit-date-warnings";
import {
  ConflictPanel,
  ScheduleWarningsPanel,
} from "@/pages/appointments/ui/shared/schedule-panels";
import {
  AppointmentEditorSheet,
  type AppointmentEditorSheetOpenChangeDetails,
} from "@/pages/appointments/ui/shared/workspace-primitives";

import {
  EditAppointmentCoordinationSection,
  EditAppointmentPhaseSection,
  EditAppointmentProviderSection,
} from "./edit-appointment/edit-appointment-participants-sections";
import {
  EditAppointmentRecurrenceSection,
  EditAppointmentTimingSection,
} from "./edit-appointment/edit-appointment-schedule-sections";
import {
  createEditAppointmentFieldAction,
  createEditAppointmentSectionState,
  defaultProviderTaxonomyNodeId,
  editAppointmentSectionReducer,
  resolveStateAction,
  type EditAppointmentOpenSnapshot,
  type EditAppointmentSectionProps,
} from "./edit-appointment/edit-appointment-state";
import { EditAppointmentSummaryCard } from "./edit-appointment/edit-appointment-summary-card";

function formatEditAppointmentError(
  error: unknown,
  translations: { uiText: Record<string, string> },
  fallback: string,
) {
  if (
    error instanceof ApiRequestError &&
    error.body?.code === APPOINTMENT_REPORTED_FUTURE_DATE_CODE
  ) {
    return appointmentActionErrorMessage(error, fallback);
  }
  const message = error instanceof Error ? error.message : "";
  if (message.includes("recurrence rule updates require following or series scope")) {
    return translations.uiText.appointments_recurring_scope_required ?? message;
  }
  if (message === "Completed or cancelled appointments cannot be rescheduled") {
    return translations.uiText.appointments_edit_locked_closed ?? fallback;
  }
  return formatScheduleConflictError(error, fallback);
}

function cloneOpenSnapshot(
  form: AppointmentFormState,
  recurrenceScope: AppointmentRecurringActionScope,
): EditAppointmentOpenSnapshot {
  return {
    form: {
      ...form,
      additionalDoctors: (form.additionalDoctors ?? []).map((item) => ({
        ...item,
      })),
    },
    recurrenceScope,
  };
}

function EditAppointmentSection(props: EditAppointmentSectionProps) {
  const openKey =
    props.open === undefined ? "uncontrolled" : props.open ? "open" : "closed";
  return (
    <EditAppointmentSectionContent
      key={`${props.detail.id}:${openKey}`}
      {...props}
    />
  );
}

function useEditAppointmentSectionContentContent({
  detail,
  appointments,
  providers,
  providersError: providersErrorProp,
  taxonomyNodes,
  staff,
  interpreters,
  permissions,
  currentUserId,
  currentUserRole,
  orderPeriod: orderPeriodProp,
  showSummary: showSummaryProp,
  open,
  onOpenChange,
  onSaved,
}: EditAppointmentSectionProps) {
  const providersError = providersErrorProp ?? "";
  const orderPeriod = orderPeriodProp ?? null;
  const showSummary = showSummaryProp ?? true;
  const { appointmentText } = useAppointmentLabels();
  const { buildLocalScheduleWarnings, buildScheduleNotice } = useScheduleWarnings();
  const { formatEditAppointmentError } = useLanguageHelpers();
  const { t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const patientOrders = usePatientOrderOptions(detail.patient_id);
  const [{ form, recurrenceScope, doctors, conflicts, error, busy }, dispatchEditState] =
    useReducer(
      editAppointmentSectionReducer,
      detail,
      createEditAppointmentSectionState,
    );
  const [internalSheetOpen, setInternalSheetOpen] = useState(false);
  const [openSnapshot, setOpenSnapshot] =
    useState<EditAppointmentOpenSnapshot | null>(() =>
      open
        ? cloneOpenSnapshot(
            buildEditAppointmentForm(detail),
            defaultEditAppointmentRecurrenceScope(),
          )
        : null,
    );
  const hasUnsavedChangesRef = useRef(false);
  const suppressNextOutsideDismissRef = useRef(false);
  const pendingDismissConfirmActionRef = useRef<(() => void) | null>(null);
  const [dismissConfirmOpen, setDismissConfirmOpen] = useState(false);
  const sheetOpen = open ?? internalSheetOpen;
  const canManageStatus = permissions?.canManageStatus ?? false;
  const canManageChecklist = permissions?.canManageChecklist ?? false;
  const canEditAppointmentType = canManageStatus;
  const editLocked = isClosedAppointmentStatus(detail.status);
  const hasUnsavedChanges = useMemo(
    () =>
      sheetOpen &&
      openSnapshot !== null &&
      (hasAppointmentFormChanges(form, openSnapshot.form) ||
        recurrenceScope !== openSnapshot.recurrenceScope),
    [form, openSnapshot, recurrenceScope, sheetOpen],
  );
  const createOpenSnapshot = useCallback(
    () => cloneOpenSnapshot(form, recurrenceScope),
    [form, recurrenceScope],
  );
  useEffect(() => {
    hasUnsavedChangesRef.current = hasUnsavedChanges;
  }, [hasUnsavedChanges]);
  useEffect(() => {
    if (sheetOpen) {
      return;
    }
    dispatchEditState({
      type: "patch",
      value: {
        form: buildEditAppointmentForm(detail),
        recurrenceScope: defaultEditAppointmentRecurrenceScope(),
        conflicts: null,
        error: "",
        busy: false,
      },
    });
  }, [detail, sheetOpen]);
  const setForm = (value: SetStateAction<AppointmentFormState>) =>
    dispatchEditState(createEditAppointmentFieldAction("form", value));
  const updateDirtyRef = (
    nextForm: AppointmentFormState,
    nextRecurrenceScope: AppointmentRecurringActionScope,
  ) => {
    hasUnsavedChangesRef.current =
      sheetOpen &&
      openSnapshot !== null &&
      (hasAppointmentFormChanges(nextForm, openSnapshot.form) ||
        nextRecurrenceScope !== openSnapshot.recurrenceScope);
  };
  const endAutofill = useAppointmentEndAutofill();
  const setFormFromUser = (value: SetStateAction<AppointmentFormState>) => {
    dispatchEditState({
      type: "update",
      updater: (state) => {
        const next = resolveStateAction(value, state.form);

        updateDirtyRef(next, state.recurrenceScope);

        return {
          ...state,
          form: next,
          conflicts: state.conflicts ? null : state.conflicts,
          error: state.error ? "" : state.error,
        };
      },
    });
  };
  const setRecurrenceScopeFromUser = (
    value: SetStateAction<AppointmentRecurringActionScope>,
  ) => {
    dispatchEditState({
      type: "update",
      updater: (state) => {
        const next = resolveStateAction(value, state.recurrenceScope);
        const nextForm =
          next === "single"
            ? restoreEditAppointmentRecurrenceFields(state.form, detail)
            : state.form;

        updateDirtyRef(nextForm, next);

        return {
          ...state,
          form: nextForm,
          recurrenceScope: next,
          conflicts: state.conflicts ? null : state.conflicts,
          error: state.error ? "" : state.error,
        };
      },
    });
  };
  const setDoctors = (value: SetStateAction<DoctorOption[]>) =>
    dispatchEditState(createEditAppointmentFieldAction("doctors", value));
  const setConflicts = (value: SetStateAction<ConflictSummary | null>) =>
    dispatchEditState(createEditAppointmentFieldAction("conflicts", value));
  const setError = (value: SetStateAction<string>) =>
    dispatchEditState(createEditAppointmentFieldAction("error", value));
  const setBusy = (value: SetStateAction<boolean>) =>
    dispatchEditState(createEditAppointmentFieldAction("busy", value));

  useEffect(() => {
    if (!providers.length) {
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
  ]);

  useEffect(() => {
    if (!providers.length || !form.providerId || form.providerTaxonomyNodeId) {
      return;
    }

    const selectedProvider = providers.find((provider) => provider.id === form.providerId);
    const taxonomyNodeId = defaultProviderTaxonomyNodeId(selectedProvider);
    if (!taxonomyNodeId) {
      return;
    }

    setForm((current) =>
      current.providerTaxonomyNodeId || current.providerId !== form.providerId
        ? current
        : { ...current, providerTaxonomyNodeId: taxonomyNodeId },
    );
  }, [form.providerId, form.providerTaxonomyNodeId, providers]);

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
          appointmentId: detail.id,
          date: form.date,
          timeStart: form.timeStart,
          timeEnd: form.timeEnd,
          endDate: form.endDate,
          ownerUserId: form.ownerUserId || detail.owner_user_id || null,
          providerId: form.providerId || null,
          doctorId: form.doctorId || null,
          additionalDoctorIds: (form.additionalDoctors ?? []).map((item) => item.doctor_id),
        },
        scheduleWarningLabels,
      ),
    [
      appointments,
      buildLocalScheduleWarnings,
      detail.id,
      detail.owner_user_id,
      form.date,
      form.endDate,
      form.timeStart,
      form.timeEnd,
      form.ownerUserId,
      form.providerId,
      form.doctorId,
      form.additionalDoctors,
      scheduleWarningLabels,
    ],
  );
  const effectiveOrderPeriod = useMemo<VisitOrderPeriod | null>(() => {
    if (!form.orderId) return null;
    const selectedOrder = patientOrders.find((order) => order.id === form.orderId);
    if (selectedOrder && (selectedOrder.date_from || selectedOrder.date_to)) {
      return {
        dateFrom: selectedOrder.date_from ?? null,
        dateTo: selectedOrder.date_to ?? null,
      };
    }
    if (orderPeriod && form.orderId === (detail.order_id ?? "")) {
      return orderPeriod;
    }
    return null;
  }, [detail.order_id, form.orderId, orderPeriod, patientOrders]);
  const dateWarnings = useMemo(
    () =>
      buildVisitDateWarnings({
        status: detail.status,
        date: form.date,
        endDate: form.endDate || null,
        orderPeriod: effectiveOrderPeriod,
      }),
    [detail.status, effectiveOrderPeriod, form.date, form.endDate],
  );
  const ownerOptions = useMemo(() => {
    const filtered = filterAppointmentOwnerOptions(
      staff,
      currentUserRole,
      currentUserId,
    );
    if (
      !form.ownerUserId ||
      filtered.some((member) => member.id === form.ownerUserId)
    ) {
      return filtered;
    }

    const currentOwner = staff.find((member) => member.id === form.ownerUserId);
    return currentOwner ? [currentOwner, ...filtered] : filtered;
  }, [currentUserId, currentUserRole, form.ownerUserId, staff]);
  const conflictQuery = useMemo(() => {
    if (!detail.patient_id || !form.date) return "";
    return buildConflictQuery(
      detail.patient_id,
      detail.id,
      form.date,
      form.timeStart,
      form.timeEnd,
      form.interpreterId,
      form.doctorId,
      form.endDate,
      (form.additionalDoctors ?? []).map((item) => item.doctor_id),
    );
  }, [
    detail.id,
    detail.patient_id,
    form.date,
    form.endDate,
    form.timeStart,
    form.timeEnd,
    form.interpreterId,
    form.doctorId,
    form.additionalDoctors,
  ]);
  const debouncedConflictQuery = useDebouncedValue(conflictQuery);

  const clearProviderDoctors = () => {
    setDoctors([]);
    setForm((current) =>
      current.doctorId ? { ...current, doctorId: "" } : current,
    );
  };

  const applyProviderDoctors = (rows: Awaited<ReturnType<typeof getProviderDoctors>>) => {
    setDoctors(rows);
  };

  const clearDoctors = () => {
    setDoctors([]);
  };

  const clearConflicts = () => {
    setConflicts(null);
  };

  const applyConflicts = (value: ConflictSummary) => {
    setConflicts(value);
  };

  useEffect(() => {
    if (!form.providerId) {
      clearProviderDoctors();
      return;
    }
    let active = true;
    getProviderDoctors(form.providerId)
      .then((rows) => {
        if (active) applyProviderDoctors(rows);
      })
      .catch(() => {
        if (active) clearDoctors();
      });
    return () => {
      active = false;
    };
  }, [form.providerId]);

  useEffect(() => {
    if (!debouncedConflictQuery) {
      clearConflicts();
      return;
    }
    let active = true;
    apiFetch<ConflictSummary>(debouncedConflictQuery)
      .then((value) => {
        if (active) applyConflicts(value);
      })
      .catch(() => {
        if (active) clearConflicts();
      });
    return () => {
      active = false;
    };
  }, [debouncedConflictQuery]);

  function resetEditFormState() {
    setOpenSnapshot(null);
    hasUnsavedChangesRef.current = false;
    suppressNextOutsideDismissRef.current = false;
    pendingDismissConfirmActionRef.current = null;
    setDismissConfirmOpen(false);
    dispatchEditState({
      type: "patch",
      value: {
        form: buildEditAppointmentForm(detail),
        recurrenceScope: defaultEditAppointmentRecurrenceScope(),
        conflicts: null,
        error: "",
        busy: false,
      },
    });
  }

  function setSheetOpen(openValue: boolean) {
    if (onOpenChange) {
      onOpenChange(openValue);
    } else {
      setInternalSheetOpen(openValue);
    }
  }

  function openSheet() {
    setOpenSnapshot(createOpenSnapshot());
    hasUnsavedChangesRef.current = false;
    suppressNextOutsideDismissRef.current = false;
    pendingDismissConfirmActionRef.current = null;
    setDismissConfirmOpen(false);
    setError("");
    setSheetOpen(true);
  }

  function requestDismissConfirm(onConfirm: () => void) {
    pendingDismissConfirmActionRef.current = onConfirm;
    setDismissConfirmOpen(true);
  }

  function handleConfirmDismiss() {
    const action = pendingDismissConfirmActionRef.current;

    pendingDismissConfirmActionRef.current = null;
    setDismissConfirmOpen(false);
    action?.();
  }

  function handleCancelDismiss() {
    pendingDismissConfirmActionRef.current = null;
    setDismissConfirmOpen(false);
  }

  function closeSheetImmediately() {
    setSheetOpen(false);
    resetEditFormState();
  }

  function closeSheet(
    confirmBeforeClose: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    if (confirmBeforeClose && suppressNextOutsideDismissRef.current) {
      suppressNextOutsideDismissRef.current = false;
      eventDetails?.cancel?.();
      return;
    }

    if (
      confirmBeforeClose &&
      (hasUnsavedChangesRef.current || hasUnsavedChanges)
    ) {
      eventDetails?.cancel?.();
      requestDismissConfirm(closeSheetImmediately);
      return;
    }
    closeSheetImmediately();
  }

  function handleSheetOpenChange(
    openValue: boolean,
    eventDetails?: AppointmentEditorSheetOpenChangeDetails,
  ) {
    if (openValue) {
      openSheet();
      return;
    }
    closeSheet(true, eventDetails);
  }

  function requestSheetClose() {
    closeSheet(true);
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || !hasUnsavedChanges) return;
    setBusy(true);
    setError("");
    await runWithErrorHandling(
      async () => {
        const validation = validateEditAppointmentForm(
          detail,
          form,
          recurrenceScope,
          {
            titleRequired: `${t.appointments_title_col}: ${t.cf_required}`,
            dateRequired: `${t.appointments_date}: ${t.cf_required}`,
            medicalProviderRequired: appointmentText(
              "appointments_medical_provider_required",
            ),
            timePairError: t.appointments_time_pair_error,
            timeRangeError: t.appointments_time_range_error,
            endDateBeforeStartError: appointmentText(
              "appointments_end_date_before_start_error",
            ),
            endDateTooFarError: appointmentText(
              "appointments_end_date_too_far_error",
            ),
            multiDayRepeatError: appointmentText(
              "appointments_multi_day_recurrence_error",
            ),
            repeatIntervalError: t.appointments_repeat_interval_error,
            repeatRequireEndError: t.appointments_repeat_require_end_error,
          },
        );
        if (validation.error) {
          setError(validation.error);
          return;
        }
        const { payload: updatePayload } = buildEditAppointmentUpdatePayload({
          detail,
          form,
          recurrenceScope,
          canEditAppointmentType,
          canManageChecklist,
        });

        const result = await apiFetch<{
          ok: boolean;
          conflicts?: ConflictSummary;
        }>(`/appointments/${detail.id}/update`, {
          method: "POST",
          body: JSON.stringify(updatePayload),
        });
        closeSheet(false);
        onSaved(buildScheduleNotice(result.conflicts, localWarnings));
      },
      (submitError) => {
        setError(
          formatEditAppointmentError(
            submitError,
            t,
            appointmentText("appointments_failed_to_save_schedule"),
          ),
        );
      },
      () => {
        setBusy(false);
      },
    );
  }

  const outsideDismissHandlerRef = useRef(() => {
    requestDismissConfirm(() => closeSheet(false));
  });
  useEffect(() => {
    outsideDismissHandlerRef.current = () => {
      requestDismissConfirm(() => closeSheet(false));
    };
  });

  useEffect(() => {
    if (!sheetOpen) {
      return;
    }

    const handleOutsidePointerDown = (event: PointerEvent) => {
      if (event.button !== 0) {
        return;
      }

      const target = event.target;

      if (!(target instanceof Node)) {
        return;
      }

      if (isInternalOverlayInteractionEvent(event)) {
        return;
      }

      const sheetContents = Array.from(
        document.querySelectorAll<HTMLElement>('[data-slot="sheet-content"]'),
      );
      const activeSheetContent = sheetContents[sheetContents.length - 1];

      if (!activeSheetContent || activeSheetContent.contains(target)) {
        return;
      }

      if (!hasUnsavedChangesRef.current) {
        return;
      }

      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      suppressNextOutsideDismissRef.current = true;

      outsideDismissHandlerRef.current();

      window.setTimeout(() => {
        suppressNextOutsideDismissRef.current = false;
      }, 250);
    };

    document.addEventListener("pointerdown", handleOutsidePointerDown, true);

    return () => {
      document.removeEventListener("pointerdown", handleOutsidePointerDown, true);
    };
  }, [sheetOpen]);

  return (
    <>
      {showSummary ? (
        <EditAppointmentSummaryCard
          detail={detail}
          form={form}
          providers={providers}
          doctors={doctors}
          staff={staff}
          interpreters={interpreters}
          editLocked={editLocked}
          onOpenSheet={openSheet}
        />
      ) : null}

      <AppointmentEditorSheet
        icon={CalendarCog}
        open={sheetOpen}
        onOpenChange={handleSheetOpenChange}
        allowImplicitDismissal
        dirty={hasUnsavedChanges}
        title={appointmentText("appointments_appointment")}
        maxWidthClassName="sm:max-w-[760px]"
        onSubmit={handleSubmit}
        footerError={error || undefined}
        footer={
          <>
            {!hasUnsavedChanges && !busy ? (
              <span className="mr-auto text-xs text-muted-foreground" data-testid="appointment-edit-no-changes">
                {t.common_save_no_changes}
              </span>
            ) : null}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={requestSheetClose}
            >
              {t.common_cancel}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              disabled={busy || !hasUnsavedChanges}
            >
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {busy ? t.patients_saving : t.common_save}
            </Button>
          </>
        }
      >
        <div className="space-y-4 rounded-xl">
          <EditAppointmentTimingSection
            form={form}
            canEditAppointmentType={canEditAppointmentType}
            endAutofill={endAutofill}
            dateWarnings={dateWarnings}
            setFormFromUser={setFormFromUser}
          />
          <EditAppointmentPhaseSection
            form={form}
            canManageChecklist={canManageChecklist}
            setFormFromUser={setFormFromUser}
          />
          <EditAppointmentProviderSection
            detail={detail}
            form={form}
            providers={providers}
            providersError={providersError}
            taxonomyNodes={taxonomyNodes}
            doctors={doctors}
            setFormFromUser={setFormFromUser}
          />
          <EditAppointmentCoordinationSection
            detail={detail}
            form={form}
            ownerOptions={ownerOptions}
            patientOrders={patientOrders}
            interpreters={interpreters}
            setFormFromUser={setFormFromUser}
          />
          <EditAppointmentRecurrenceSection
            detail={detail}
            form={form}
            recurrenceScope={recurrenceScope}
            setFormFromUser={setFormFromUser}
            setRecurrenceScopeFromUser={setRecurrenceScopeFromUser}
          />
          <ConflictPanel conflicts={conflicts} />
          <ScheduleWarningsPanel warnings={localWarnings} />
        </div>
      </AppointmentEditorSheet>
      <DirtyDismissConfirmDialog
        open={dismissConfirmOpen}
        title={t.common_discard_unsaved_confirm}
        message={t.common_overlay_dismiss_blocked}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_ok}
        onCancel={handleCancelDismiss}
        onConfirm={handleConfirmDismiss}
      />
    </>
  );
}

function EditAppointmentSectionContent(...args: Parameters<typeof useEditAppointmentSectionContentContent>) {
  return useEditAppointmentSectionContentContent(...args);
}

export const MemoizedEditAppointmentSection = memo(EditAppointmentSection);

const LANGUAGE_HELPERS = {
  formatEditAppointmentError,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
