import { useEffect, useId, useMemo, useRef, useState, type FormEvent } from "react";
import { CalendarPlus, ConciergeBell, LoaderCircle, TriangleAlert } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Field } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { numberValidityProps } from "@/lib/number-validity";
import { cn } from "@/lib/utils";
import {
  appointmentSelectControlClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import {
  appointmentEndDateBounds,
  appointmentEndDateProblem,
  hasValidAppointmentSpanTimes,
  normalizeAppointmentEndDate,
} from "@/pages/appointments/model/appointment-span";
import {
  buildCreateAppointmentPayload,
  validateCreateAppointmentForm,
} from "@/pages/appointments/model/create-payload";
import { blankAppointmentFormForCurrentUser } from "@/pages/appointments/model/form-factories";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { namedConflictLines } from "@/pages/appointments/model/quick-create";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import {
  buildVisitDateWarnings,
  visitDateWarningText,
  type VisitOrderPeriod,
} from "@/pages/appointments/model/visit-date-warnings";
import {
  addAppointmentDuration,
  DEFAULT_APPOINTMENT_DURATION_MINUTES,
  useAppointmentEndAutofill,
} from "@/pages/appointments/model/time-autofill";
import {
  assignableInterpreterOptions,
  type AppointmentDetail,
  type ConflictSummary,
  type InterpreterOption,
  type ProviderSummary,
} from "@/pages/appointments/model/types";
import { serializeAppointmentTimes } from "@/pages/appointments/model/date-time";
import { toRfc3339 } from "@/pages/appointments/model/workflow-helpers";

import { confirmationResetNotice, saveVisitUpdate } from "../model/order-visit-update";
import { useEndDateRefusal } from "./end-date-refusal";

const CATALOG_CACHE_TTL_MS = 120_000;

export type NonMedicalAppointmentMode = "non_medical" | "concierge";
export type ConciergeServiceKind = "transfer" | "hotel" | "other";
export type ConciergeBillingChoice = "draft" | "waived";

export type NonMedicalAppointmentSeed = {
  mode?: NonMedicalAppointmentMode;
  date?: string;
  timeStart?: string;
  /** An existing non-medical visit of the order: the form changes it (owner 2026-11-30). */
  appointmentId?: string;
};

type ConciergeStaffOption = {
  id: string;
  name: string;
  role: string;
};

type OrderNonMedicalAppointmentDialogProps = {
  open: boolean;
  orderId: string;
  patientId: string;
  seed: NonMedicalAppointmentSeed | null;
  lang: string;
  /** The order's programme period: a date outside it is warned (QA T2-12). */
  orderPeriod?: VisitOrderPeriod | null;
  canCreateCalendarSlot?: boolean;
  onClose: () => void;
  onCreated: (notice: string) => void;
};

function parseCostEstimate(raw: string): number | null | "invalid" {
  const normalized = raw.trim().replace(",", ".");
  if (!normalized) return null;
  const value = Number(normalized);
  if (!Number.isFinite(value) || value < 0) return "invalid";
  return value;
}

/**
 * Creates a calendar-only non-medical appointment OR a concierge service
 * (optionally linked to a non-medical calendar slot) right inside the order
 * planning workspace so the coordinator never gets redirected away to
 * `/appointments` or `/services` and never loses unsaved grid drafts.
 */
export function OrderNonMedicalAppointmentDialog({
  open,
  orderId,
  patientId,
  seed,
  lang,
  orderPeriod = null,
  canCreateCalendarSlot = true,
  onClose,
  onCreated,
}: OrderNonMedicalAppointmentDialogProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { t } = useLang();
  const { user } = useAuth();
  const { appointmentText } = useAppointmentLabels();
  const { buildScheduleNotice, formatScheduleConflictError } = useScheduleWarnings();
  const idPrefix = useId();
  const blank = useMemo(
    () => blankAppointmentFormForCurrentUser(user?.id, user?.role),
    [user?.id, user?.role],
  );

  const [mode, setMode] = useState<NonMedicalAppointmentMode>("non_medical");
  const [title, setTitle] = useState("");
  const [date, setDate] = useState(() => appDateKey(new Date()));
  const [endDate, setEndDate] = useState("");
  const [timeStart, setTimeStart] = useState("");
  const [timeEnd, setTimeEnd] = useState("");
  const [providerId, setProviderId] = useState("");
  const [interpreterId, setInterpreterId] = useState("");
  const [location, setLocation] = useState("");
  const [locationTouched, setLocationTouched] = useState(false);
  const [notes, setNotes] = useState("");
  // Concierge-specific fields
  const [serviceKind, setServiceKind] = useState<ConciergeServiceKind>("transfer");
  const [assignedConciergeId, setAssignedConciergeId] = useState("");
  const [billingStatus, setBillingStatus] = useState<ConciergeBillingChoice>("draft");
  const [costEstimate, setCostEstimate] = useState("");
  const [withoutCalendarSlot, setWithoutCalendarSlot] = useState(false);

  const [providers, setProviders] = useState<ProviderSummary[]>([]);
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const [conciergeStaff, setConciergeStaff] = useState<ConciergeStaffOption[]>([]);
  const [conflictLines, setConflictLines] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [loadingEdit, setLoadingEdit] = useState(false);
  const [createdAppointmentId, setCreatedAppointmentId] = useState<string | null>(null);
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const endAutofill = useAppointmentEndAutofill();
  const endDateRefusal = useEndDateRefusal(lang);
  const resetEndDateRefusalRef = useRef(endDateRefusal.reset);
  resetEndDateRefusalRef.current = endDateRefusal.reset;

  const seedMode: NonMedicalAppointmentMode = seed?.mode ?? "non_medical";
  const seedDate = seed?.date ?? "";
  const seedTimeStart = seed?.timeStart ?? "";
  const editId = seed?.appointmentId ?? "";
  // The visit being changed, as stored; null while creating or loading.
  const [editing, setEditing] = useState<AppointmentDetail | null>(null);
  const isConcierge = !editId && (!canCreateCalendarSlot || mode === "concierge");
  const effectiveWithoutCalendarSlot = !canCreateCalendarSlot || withoutCalendarSlot;
  const createsCalendarSlot = !isConcierge || !effectiveWithoutCalendarSlot;
  const controlsDisabled = busy || loadingEdit;
  const canWaiveBilling = user?.role === "ceo" || user?.role === "patient_manager";
  const effectiveBillingStatus: ConciergeBillingChoice = canWaiveBilling ? billingStatus : "draft";

  useEffect(() => {
    if (!open) return;
    const nextDate = seedDate || appDateKey(new Date());
    const nextStart = seedTimeStart;
    const nextEnd = nextStart
      ? (addAppointmentDuration(nextStart, DEFAULT_APPOINTMENT_DURATION_MINUTES)?.timeEnd ?? "")
      : "";
    setMode(canCreateCalendarSlot ? seedMode : "concierge");
    setTitle("");
    setDate(nextDate);
    setEndDate("");
    setTimeStart(nextStart);
    setTimeEnd(nextEnd);
    setProviderId("");
    setInterpreterId("");
    setLocation("");
    setLocationTouched(false);
    setNotes("");
    setServiceKind("transfer");
    setAssignedConciergeId("");
    setBillingStatus("draft");
    setCostEstimate("");
    setWithoutCalendarSlot(!canCreateCalendarSlot);
    setCreatedAppointmentId(null);
    setConflictLines([]);
    setError("");
    resetEndDateRefusalRef.current();
  }, [open, orderId, patientId, seedMode, seedDate, seedTimeStart, editId, canCreateCalendarSlot]);

  useEffect(() => {
    if (!open || !editId) {
      setEditing(null);
      setLoadingEdit(false);
      return;
    }
    let cancelled = false;
    setEditing(null);
    setLoadingEdit(true);
    apiFetch<AppointmentDetail>(`/appointments/${encodeURIComponent(editId)}`, { forceFresh: true })
      .then((detail) => {
        if (cancelled) return;
        setEditing(detail);
        setTitle(detail.title);
        setDate(detail.date);
        setEndDate(detail.end_date && detail.end_date > detail.date ? detail.end_date : "");
        setTimeStart(detail.time_start?.slice(0, 5) ?? "");
        setTimeEnd(detail.time_end?.slice(0, 5) ?? "");
        setProviderId(detail.provider_id ?? "");
        setInterpreterId(detail.interpreter_id ?? "");
        setLocation(detail.location ?? "");
        setLocationTouched(true);
        setNotes(detail.notes ?? "");
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        if (!cancelled) setLoadingEdit(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, editId]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    apiFetch<ProviderSummary[]>("/providers", { cacheTtlMs: CATALOG_CACHE_TTL_MS })
      .then((rows) => {
        if (cancelled || !Array.isArray(rows)) return;
        setProviders(
          rows
            .filter((provider) => provider.provider_type === "non_medical")
            .sort((a, b) => a.name.localeCompare(b.name)),
        );
      })
      .catch(() => {
        // Non-medical appointments do not require a provider.
      });
    apiFetch<InterpreterOption[]>("/appointments/meta/interpreters", {
      cacheTtlMs: CATALOG_CACHE_TTL_MS,
    })
      .then((rows) => {
        if (cancelled || !Array.isArray(rows)) return;
        setInterpreters(rows);
      })
      .catch(() => {
        // Interpreter is optional.
      });
    apiFetch<ConciergeStaffOption[]>("/appointments/meta/staff", {
      cacheTtlMs: CATALOG_CACHE_TTL_MS,
    })
      .then((rows) => {
        if (cancelled || !Array.isArray(rows)) return;
        setConciergeStaff(
          rows
            .filter((member) => member.role === "concierge")
            .sort((a, b) => a.name.localeCompare(b.name)),
        );
      })
      .catch(() => {
        // Concierge assignee is optional; backend falls back to patient's concierge.
      });
    return () => {
      cancelled = true;
    };
  }, [open]);

  const assignableInterpreters = useMemo(
    () => assignableInterpreterOptions(interpreters, interpreterId),
    [interpreters, interpreterId],
  );
  // A date in the past or outside the order's period is warned, still saved
  // (QA T2-12); a stored visit whose date and end date are unchanged is not warned again.
  const editDateWarnings = useMemo(() => {
    if (editing && editing.date === date && (editing.end_date ?? "") === (endDate || "")) {
      return [];
    }
    return buildVisitDateWarnings({
      status: editing ? editing.status : "planned",
      date,
      endDate: endDate || null,
      orderPeriod,
    });
  }, [date, editing, endDate, orderPeriod]);

  // Live conflict check for patient and selected interpreter before saving.
  useEffect(() => {
    if (!open || !createsCalendarSlot || !patientId || !date || !timeStart || !timeEnd) {
      setConflictLines([]);
      return;
    }
    if (!hasValidAppointmentSpanTimes(date, endDate, timeStart, timeEnd)) {
      setConflictLines([]);
      return;
    }
    let cancelled = false;
    const params = new URLSearchParams({
      patient_id: patientId,
      date,
      time_start: timeStart,
      time_end: timeEnd,
    });
    const normalizedEndDate = normalizeAppointmentEndDate(date, endDate);
    if (normalizedEndDate) params.set("end_date", normalizedEndDate);
    if (interpreterId) params.set("interpreter_id", interpreterId);
    // A visit being changed is no conflict with itself.
    if (editId) params.set("appointment_id", editId);
    const timer = window.setTimeout(() => {
      apiFetch<ConflictSummary>(`/appointments/meta/conflicts?${params.toString()}`)
        .then((conflicts) => {
          if (!cancelled) setConflictLines(namedConflictLines(conflicts, lang));
        })
        .catch(() => {
          if (!cancelled) setConflictLines([]);
        });
    }, 300);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, createsCalendarSlot, patientId, date, endDate, timeStart, timeEnd, interpreterId, lang, editId]);

  function handleProviderChange(nextProviderId: string) {
    setProviderId(nextProviderId);
    if (locationTouched) return;
    const selected = providers.find((provider) => provider.id === nextProviderId);
    setLocation(selected?.name ?? "");
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busyRef.current || loadingEdit) return;

    const trimmedTitle = title.trim();
    const parsedCost =
      isConcierge && effectiveBillingStatus === "draft" ? parseCostEstimate(costEstimate) : null;
    if (parsedCost === "invalid") {
      setError(
        tx(
          "Укажите корректную цену (число ≥ 0).",
          "Bitte einen gültigen Preis (Zahl ≥ 0) angeben.",
        ),
      );
      return;
    }

    if (endDateRefusal.refused) {
      endDateRefusal.show();
      setError(endDateRefusal.text ?? "");
      return;
    }

    const startsAtIso =
      date && (timeStart || !createsCalendarSlot)
        ? toRfc3339(`${date}T${timeStart || "09:00"}`) || null
        : date
          ? toRfc3339(`${date}T09:00`) || null
          : null;
    const normalizedEndDate = normalizeAppointmentEndDate(date, endDate);
    const effectiveEndDate = normalizedEndDate ?? date;
    const endsAtIso =
      date && timeStart && timeEnd && effectiveEndDate
        ? toRfc3339(`${effectiveEndDate}T${timeEnd}`) || null
        : date && normalizedEndDate
          ? toRfc3339(`${normalizedEndDate}T23:59`) || null
          : null;

    // Concierge service WITHOUT a calendar slot: POST /concierge-services directly with order_id.
    if (isConcierge && effectiveWithoutCalendarSlot) {
      if (!trimmedTitle) {
        setError(`${t.appointments_title_col}: ${t.cf_required}`);
        return;
      }
      if (date && endDate) {
        const endProblem = appointmentEndDateProblem(date, endDate);
        if (endProblem) {
          setError(
            appointmentText(
              endProblem === "span_too_long"
                ? "appointments_end_date_too_far_error"
                : "appointments_end_date_before_start_error",
            ),
          );
          return;
        }
      }
      if (Boolean(timeStart) !== Boolean(timeEnd)) {
        setError(t.appointments_time_pair_error);
        return;
      }
      if (date && timeStart && timeEnd && !hasValidAppointmentSpanTimes(date, endDate, timeStart, timeEnd)) {
        setError(t.appointments_time_range_error);
        return;
      }
      busyRef.current = true;
      setBusy(true);
      setError("");
      try {
        await apiFetch("/concierge-services", {
          method: "POST",
          body: JSON.stringify({
            patient_id: patientId,
            order_id: orderId,
            provider_id: providerId || null,
            assigned_concierge_id: assignedConciergeId || null,
            service_kind: serviceKind,
            title: trimmedTitle,
            billing_status: effectiveBillingStatus,
            cost_estimate: parsedCost,
            unit_price: effectiveBillingStatus === "draft" ? parsedCost : null,
            starts_at: startsAtIso,
            ends_at: endsAtIso,
            service_notes: notes.trim() || null,
          }),
        });
        clearApiCache("/concierge-services");
        onCreated("");
        onClose();
      } catch (submitError) {
        setError(
          submitError instanceof Error
            ? submitError.message
            : tx("Не удалось создать консьерж-услугу.", "Concierge-Service konnte nicht erstellt werden."),
        );
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
      return;
    }

    const endDateProblem = appointmentEndDateProblem(date, endDate);
    if (endDateProblem) {
      setError(
        appointmentText(
          endDateProblem === "span_too_long"
            ? "appointments_end_date_too_far_error"
            : "appointments_end_date_before_start_error",
        ),
      );
      return;
    }

    const form = {
      ...blank,
      patientId,
      orderId,
      providerId,
      doctorId: "",
      interpreterId,
      interpreterNeeded: false,
      appointmentType: "non_medical" as const,
      carePathKind: "regular" as const,
      title,
      date,
      endDate,
      timeStart,
      timeEnd,
      location,
      notes,
    };

    const validation = validateCreateAppointmentForm(form, {
      patientRequired: `${t.orders_patient}: ${t.cf_required}`,
      titleRequired: `${t.appointments_title_col}: ${t.cf_required}`,
      dateRequired: `${t.appointments_date}: ${t.cf_required}`,
      medicalProviderRequired: appointmentText("appointments_medical_provider_required"),
      timePairError: t.appointments_time_pair_error,
      timeRangeError: t.appointments_time_range_error,
      endDateBeforeStartError: appointmentText("appointments_end_date_before_start_error"),
      endDateTooFarError: appointmentText("appointments_end_date_too_far_error"),
      repeatIntervalError: t.appointments_repeat_interval_error,
      repeatRequireEndError: t.appointments_repeat_require_end_error,
    });
    if (validation.error) {
      setError(validation.error);
      return;
    }

    if (editId && !editing) return;
    busyRef.current = true;
    setBusy(true);
    setError("");
    try {
      if (editing) {
        const times = serializeAppointmentTimes(timeStart, timeEnd);
        const { conflicts, confirmationReset } = await saveVisitUpdate(editing, {
          provider_id: providerId || null,
          doctor_id: null,
          owner_user_id: editing.owner_user_id ?? null,
          interpreter_id: interpreterId || null,
          title: title.trim(),
          date,
          end_date: normalizeAppointmentEndDate(date, endDate),
          time_start: times.timeStart,
          time_end: times.timeEnd,
          location: location.trim() || null,
          category: editing.category ?? null,
          notes: notes.trim() || null,
          recurrence_scope: "single",
        });
        onCreated(
          [confirmationReset ? confirmationResetNotice(lang) : "", buildScheduleNotice(conflicts, [])]
            .filter(Boolean)
            .join(" "),
        );
        onClose();
        return;
      }
      let appointmentId = createdAppointmentId;
      let createdConflicts: ConflictSummary | undefined;
      if (!appointmentId) {
        const result = await apiFetch<{ id: string; conflicts?: ConflictSummary }>(
          "/appointments",
          {
            method: "POST",
            body: JSON.stringify({
              ...buildCreateAppointmentPayload(
                form,
                validation.repeatInterval,
                validation.repeatCount,
              ),
              end_date: normalizeAppointmentEndDate(date, endDate),
              skip_concierge_bootstrap: true,
            }),
          },
        );
        appointmentId = result.id;
        createdConflicts = result.conflicts;
      }

      if (isConcierge) {
        try {
          await apiFetch("/concierge-services", {
            method: "POST",
            body: JSON.stringify({
              patient_id: patientId,
              appointment_id: appointmentId,
              provider_id: providerId || null,
              assigned_concierge_id: assignedConciergeId || null,
              service_kind: serviceKind,
              title: trimmedTitle,
              billing_status: effectiveBillingStatus,
              cost_estimate: parsedCost,
              unit_price: effectiveBillingStatus === "draft" ? parsedCost : null,
              starts_at: startsAtIso,
              ends_at: endsAtIso,
              service_notes: notes.trim() || null,
            }),
          });
          clearApiCache("/concierge-services");
          setCreatedAppointmentId(null);
        } catch (conciergeError) {
          setCreatedAppointmentId(appointmentId);
          const detail =
            conciergeError instanceof Error ? conciergeError.message : String(conciergeError);
          setError(
            tx(
              `Слот в календаре создан, но консьерж-услуга не сохранилась: ${detail}`,
              `Kalender-Slot wurde angelegt, aber der Concierge-Service konnte nicht gespeichert werden: ${detail}`,
            ),
          );
          if (!createdAppointmentId) {
            onCreated(buildScheduleNotice(createdConflicts, []));
          }
          return;
        }
      }

      onCreated(buildScheduleNotice(createdConflicts, []));
      onClose();
    } catch (submitError) {
      setError(
        formatScheduleConflictError(
          submitError,
          appointmentText("appointments_failed_to_create_appointment"),
        ),
      );
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => (!nextOpen && !busy ? onClose() : undefined)}>
      <DialogContent
        className="sm:max-w-lg"
        data-testid="order-non-medical-appointment-dialog"
      >
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={isConcierge ? ConciergeBell : CalendarPlus}>
              {editId
                ? tx("Немедицинский приём", "Nicht-medizinischer Termin")
                : isConcierge
                  ? tx("Новая консьерж-услуга", "Neuer Concierge-Service")
                  : tx("Новый немедицинский приём", "Neuer nicht-medizinischer Termin")}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-3">
          {/* 2-mode switcher: calendar-only non-medical vs concierge service */}
          {!editId && canCreateCalendarSlot ? (
          <div
            role="group"
            aria-label={tx("Тип записи", "Eintragstyp")}
            data-testid="order-non-medical-mode-toggle"
            className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-muted/30 p-0.5"
          >
            {(
              [
                {
                  value: "non_medical" as const,
                  label: tx("Немед. приём (только календарь)", "Nicht-med. Termin (nur Kalender)"),
                },
                {
                  value: "concierge" as const,
                  label: tx("Консьерж-услуга", "Concierge-Service"),
                },
              ] as const
            ).map((option) => {
              const active = mode === option.value;
              return (
                <button
                  key={option.value}
                  type="button"
                  disabled={controlsDisabled || Boolean(createdAppointmentId)}
                  aria-pressed={active}
                  data-testid={`order-non-medical-mode-${option.value}`}
                  onClick={() => {
                    setMode(option.value);
                    setError("");
                  }}
                  className={cn(
                    "rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    active
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground",
                  )}
                >
                  {option.label}
                </button>
              );
            })}
          </div>
          ) : null}

          <Field
            htmlFor={`${idPrefix}-title`}
            label={`${t.appointments_title_col} *`}
          >
            <Input
              id={`${idPrefix}-title`}
              data-testid="order-non-medical-title"
              autoFocus
              value={title}
              disabled={controlsDisabled}
              placeholder={tx(
                "Трансфер, отель, сопровождение…",
                "Transfer, Hotel, Begleitung…",
              )}
              onChange={(event) => setTitle(event.target.value)}
            />
          </Field>

          {isConcierge ? (
            <div className="space-y-2.5 rounded-lg border border-border/70 bg-muted/20 p-2.5">
              <div className="grid gap-2.5 sm:grid-cols-2">
                <Field
                  htmlFor={`${idPrefix}-service-kind`}
                  label={tx("Тип услуги", "Service-Art")}
                >
                  <NativeComboboxSelect
                    id={`${idPrefix}-service-kind`}
                    data-testid="order-concierge-service-kind"
                    value={serviceKind}
                    disabled={controlsDisabled}
                    onChange={(event) =>
                      setServiceKind(event.target.value as ConciergeServiceKind)
                    }
                    className={appointmentSelectControlClassName}
                  >
                    <option value="transfer">{tx("Трансфер", "Transfer")}</option>
                    <option value="hotel">{tx("Отель", "Hotel")}</option>
                    <option value="other">{tx("Прочее", "Sonstiges")}</option>
                  </NativeComboboxSelect>
                </Field>

                <Field
                  htmlFor={`${idPrefix}-concierge`}
                  label={tx("Консьерж", "Concierge")}
                >
                  <NativeComboboxSelect
                    id={`${idPrefix}-concierge`}
                    data-testid="order-concierge-assignee"
                    value={assignedConciergeId}
                    disabled={controlsDisabled}
                    onChange={(event) => setAssignedConciergeId(event.target.value)}
                    className={appointmentSelectControlClassName}
                  >
                    <option value="">
                      {tx("По умолчанию (консьерж пациента)", "Standard (Patienten-Concierge)")}
                    </option>
                    {conciergeStaff.map((member) => (
                      <option key={member.id} value={member.id}>
                        {member.name}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              </div>

              <div className={cn("grid items-end gap-2.5", canWaiveBilling && "sm:grid-cols-2")}>
                {canWaiveBilling ? (
                  <div className="space-y-1">
                    <span className="block text-xs font-medium text-muted-foreground">
                      {tx("Учёт", "Abrechnung")}
                    </span>
                    <div
                      role="group"
                      aria-label={tx("Учёт", "Abrechnung")}
                      data-testid="order-concierge-billing-toggle"
                      className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-background p-0.5"
                    >
                      {(
                        [
                          { value: "draft" as const, label: tx("Бух (в счёт)", "In Rechnung") },
                          { value: "waived" as const, label: tx("Не бух", "Ohne Abr.") },
                        ] as const
                      ).map((option) => {
                        const active = effectiveBillingStatus === option.value;
                        return (
                          <button
                            key={option.value}
                            type="button"
                            disabled={controlsDisabled}
                            aria-pressed={active}
                            data-testid={`order-concierge-billing-${option.value}`}
                            onClick={() => setBillingStatus(option.value)}
                            className={cn(
                              "rounded-md px-2 py-1 text-xs font-medium transition-colors",
                              active
                                ? "bg-foreground text-background"
                                : "text-muted-foreground hover:text-foreground",
                            )}
                          >
                            {option.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                ) : null}

                {effectiveBillingStatus === "draft" ? (
                  <Field
                    htmlFor={`${idPrefix}-cost-estimate`}
                    label={tx("Цена (EUR, для счёта)", "Preis (EUR, für Rechnung)")}
                  >
                    <Input
                      id={`${idPrefix}-cost-estimate`}
                      data-testid="order-concierge-cost-estimate"
                      type="number"
                      min="0"
                      step="0.01"
                      {...numberValidityProps(lang)}
                      value={costEstimate}
                      disabled={controlsDisabled}
                      placeholder={tx("Необязательно", "Optional")}
                      onChange={(event) => setCostEstimate(event.target.value)}
                    />
                  </Field>
                ) : (
                  <div className="pb-1.5 text-[11px] text-muted-foreground">
                    {tx("Не попадёт в счёт и очередь бухгалтерии.", "Wird nicht in Rechnung gestellt.")}
                  </div>
                )}
              </div>

              <label className="flex cursor-pointer items-center gap-2 text-xs text-foreground select-none">
                <input
                  type="checkbox"
                  data-testid="order-concierge-without-slot"
                  checked={effectiveWithoutCalendarSlot}
                  disabled={controlsDisabled || !canCreateCalendarSlot || Boolean(createdAppointmentId)}
                  onChange={(event) => setWithoutCalendarSlot(event.target.checked)}
                />
                <span>
                  {tx("Без слота в календаре (только в списке консьержа)", "Ohne Kalender-Slot (nur in der Concierge-Liste)")}
                </span>
              </label>
            </div>
          ) : null}

          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-4">
            <Field
              htmlFor={`${idPrefix}-date`}
              label={createsCalendarSlot ? `${t.appointments_date} *` : t.appointments_date}
            >
              <Input
                id={`${idPrefix}-date`}
                data-testid="order-non-medical-date"
                type="date"
                value={date}
                disabled={controlsDisabled}
                onChange={(event) => {
                  const next = event.target.value;
                  setDate(next);
                  if (next && endDate && endDate <= next) setEndDate("");
                }}
              />
            </Field>
            <Field htmlFor={`${idPrefix}-start`} label={appointmentText("appointments_start")}>
              <Input
                id={`${idPrefix}-start`}
                data-testid="order-non-medical-time-start"
                type="time"
                value={timeStart}
                disabled={controlsDisabled}
                onChange={(event) => {
                  const next = endAutofill.changeStart(
                    { timeStart, timeEnd, date, endDate },
                    event.target.value,
                  );
                  setTimeStart(next.timeStart);
                  setTimeEnd(next.timeEnd);
                }}
              />
            </Field>
            <Field htmlFor={`${idPrefix}-end`} label={appointmentText("appointments_end")}>
              <Input
                id={`${idPrefix}-end`}
                data-testid="order-non-medical-time-end"
                type="time"
                value={timeEnd}
                disabled={controlsDisabled}
                onChange={(event) => {
                  setTimeEnd(
                    endAutofill.changeEnd(
                      { timeStart, timeEnd, date, endDate },
                      event.target.value,
                    ).timeEnd,
                  );
                }}
              />
            </Field>
            <Field
              htmlFor={`${idPrefix}-end-date`}
              label={appointmentText("appointments_end_date")}
            >
              {endDateRefusal.wrap(
                <Input
                  id={`${idPrefix}-end-date`}
                  data-testid="order-non-medical-end-date"
                  type="date"
                  value={endDate}
                  disabled={controlsDisabled}
                  {...appointmentEndDateBounds(date)}
                  aria-invalid={
                    endDateRefusal.message || appointmentEndDateProblem(date, endDate)
                      ? true
                      : undefined
                  }
                  onPickerValidation={endDateRefusal.onPickerValidation}
                  onChange={(event) => setEndDate(event.target.value)}
                />,
              )}
            </Field>
          </div>

          {endDateRefusal.message ? (
            <p role="alert" className="text-xs text-destructive">
              {endDateRefusal.message}
            </p>
          ) : null}
          {editDateWarnings.length > 0 ? (
            <div
              role="status"
              data-testid="order-non-medical-date-warnings"
              className="space-y-1.5"
            >
              {editDateWarnings.map((warning) => (
                <p
                  key={warning.kind}
                  data-testid={`order-non-medical-date-warning-${warning.kind}`}
                  className="flex items-start gap-1.5 rounded-md border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-xs text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
                >
                  <TriangleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                  <span>{visitDateWarningText(warning, lang)}</span>
                </p>
              ))}
            </div>
          ) : null}

          <div className={cn("grid gap-2.5", createsCalendarSlot && "sm:grid-cols-2")}>
            <Field
              htmlFor={`${idPrefix}-provider`}
              label={tx("Провайдер", "Anbieter")}
            >
              <NativeComboboxSelect
                id={`${idPrefix}-provider`}
                data-testid="order-non-medical-provider"
                value={providerId}
                disabled={controlsDisabled}
                onChange={(event) => handleProviderChange(event.target.value)}
                className={appointmentSelectControlClassName}
              >
                <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                {providers.map((provider) => (
                  <option key={provider.id} value={provider.id}>
                    {provider.address_city
                      ? `${provider.name} · ${provider.address_city}`
                      : provider.name}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>

            {createsCalendarSlot ? (
              <Field
                htmlFor={`${idPrefix}-interpreter`}
                label={tx("Переводчик", "Dolmetscher")}
              >
                <NativeComboboxSelect
                  id={`${idPrefix}-interpreter`}
                  data-testid="order-non-medical-interpreter"
                  value={interpreterId}
                  disabled={controlsDisabled}
                  onChange={(event) => setInterpreterId(event.target.value)}
                  className={appointmentSelectControlClassName}
                >
                  <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                  {assignableInterpreters.map((interpreter) => (
                    <option key={interpreter.id} value={interpreter.id}>
                      {interpreter.name}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            ) : null}
          </div>

          {createsCalendarSlot ? (
            <Field
              htmlFor={`${idPrefix}-location`}
              label={tx("Место", "Ort")}
            >
              <Input
                id={`${idPrefix}-location`}
                data-testid="order-non-medical-location"
                value={location}
                disabled={controlsDisabled}
                placeholder={tx("Локация или адрес", "Ort oder Adresse")}
                onChange={(event) => {
                  setLocationTouched(true);
                  setLocation(event.target.value);
                }}
              />
            </Field>
          ) : null}

          <Field
            htmlFor={`${idPrefix}-notes`}
            label={tx("Заметки", "Notizen")}
          >
            <textarea
              id={`${idPrefix}-notes`}
              data-testid="order-non-medical-notes"
              rows={2}
              value={notes}
              disabled={controlsDisabled}
              onChange={(event) => setNotes(event.target.value)}
              className={appointmentTextareaControlClassName}
            />
          </Field>

          {conflictLines.length > 0 ? (
            <div
              role="status"
              data-testid="order-non-medical-conflicts"
              className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 text-xs text-amber-900 dark:border-amber-800/70 dark:bg-amber-950/30 dark:text-amber-200"
            >
              <TriangleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
              <div className="space-y-0.5">
                {conflictLines.map((line) => (
                  <p key={line}>{line}</p>
                ))}
              </div>
            </div>
          ) : null}

          {error ? (
            <p role="alert" data-testid="order-non-medical-error" className="text-xs text-destructive">
              {error}
            </p>
          ) : null}

          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="submit"
              disabled={busy || loadingEdit || (Boolean(editId) && !editing)}
              data-testid="order-non-medical-submit"
            >
              {busy || loadingEdit ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {tx("Сохранить", "Speichern")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
