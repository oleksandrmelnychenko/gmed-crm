import { useEffect, useId, useMemo, useRef, useState, type FormEvent } from "react";
import { CalendarPlus, LoaderCircle, TriangleAlert } from "lucide-react";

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
import { apiFetch } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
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

import { confirmationResetNotice, saveVisitUpdate } from "../model/order-visit-update";
import { useEndDateRefusal } from "./end-date-refusal";

const CATALOG_CACHE_TTL_MS = 120_000;

export type NonMedicalAppointmentSeed = {
  date?: string;
  timeStart?: string;
  /** An existing non-medical visit of the order: the form changes it (owner 2026-11-30). */
  appointmentId?: string;
};

type OrderNonMedicalAppointmentDialogProps = {
  open: boolean;
  orderId: string;
  patientId: string;
  seed: NonMedicalAppointmentSeed | null;
  lang: string;
  onClose: () => void;
  onCreated: (notice: string) => void;
};

/**
 * Creates a non-medical appointment (`appointment_type: "non_medical"`) right
 * inside the order planning workspace so the coordinator never gets redirected
 * away to `/appointments` and never loses unsaved grid drafts.
 */
export function OrderNonMedicalAppointmentDialog({
  open,
  orderId,
  patientId,
  seed,
  lang,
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
  const [providers, setProviders] = useState<ProviderSummary[]>([]);
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const [conflictLines, setConflictLines] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const endAutofill = useAppointmentEndAutofill();
  const endDateRefusal = useEndDateRefusal(lang);
  const resetEndDateRefusalRef = useRef(endDateRefusal.reset);
  resetEndDateRefusalRef.current = endDateRefusal.reset;

  const seedDate = seed?.date ?? "";
  const seedTimeStart = seed?.timeStart ?? "";
  const editId = seed?.appointmentId ?? "";
  // The visit being changed, as stored; null while creating or loading.
  const [editing, setEditing] = useState<AppointmentDetail | null>(null);

  useEffect(() => {
    if (!open || !editId) {
      setEditing(null);
      return;
    }
    let cancelled = false;
    setEditing(null);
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
      });
    return () => {
      cancelled = true;
    };
  }, [open, editId]);

  useEffect(() => {
    if (!open) return;
    const nextDate = seedDate || appDateKey(new Date());
    const nextStart = seedTimeStart;
    const nextEnd = nextStart
      ? (addAppointmentDuration(nextStart, DEFAULT_APPOINTMENT_DURATION_MINUTES)?.timeEnd ?? "")
      : "";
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
    setConflictLines([]);
    setError("");
    resetEndDateRefusalRef.current();
  }, [open, orderId, patientId, seedDate, seedTimeStart]);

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
    return () => {
      cancelled = true;
    };
  }, [open]);

  const assignableInterpreters = useMemo(
    () => assignableInterpreterOptions(interpreters, interpreterId),
    [interpreters, interpreterId],
  );

  // Live conflict check for patient and selected interpreter before saving.
  useEffect(() => {
    if (!open || !patientId || !date || !timeStart || !timeEnd) {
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
  }, [open, patientId, date, endDate, timeStart, timeEnd, interpreterId, lang, editId]);

  function handleProviderChange(nextProviderId: string) {
    setProviderId(nextProviderId);
    if (locationTouched) return;
    const selected = providers.find((provider) => provider.id === nextProviderId);
    setLocation(selected?.name ?? "");
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busyRef.current) return;

    if (endDateRefusal.refused) {
      endDateRefusal.show();
      setError(endDateRefusal.text ?? "");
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
          }),
        },
      );
      onCreated(buildScheduleNotice(result.conflicts, []));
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
            <SectionHeading icon={CalendarPlus}>
              {editId
                ? tx("Немедицинский приём", "Nicht-medizinischer Termin")
                : tx("Новый немедицинский приём", "Neuer nicht-medizinischer Termin")}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-3">
          <Field
            htmlFor={`${idPrefix}-title`}
            label={`${t.appointments_title_col} *`}
          >
            <Input
              id={`${idPrefix}-title`}
              data-testid="order-non-medical-title"
              autoFocus
              value={title}
              disabled={busy}
              placeholder={tx(
                "Трансфер, отель, сопровождение…",
                "Transfer, Hotel, Begleitung…",
              )}
              onChange={(event) => setTitle(event.target.value)}
            />
          </Field>

          <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
            <Field htmlFor={`${idPrefix}-date`} label={`${t.appointments_date} *`}>
              <Input
                id={`${idPrefix}-date`}
                data-testid="order-non-medical-date"
                type="date"
                value={date}
                disabled={busy}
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
                disabled={busy}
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
                disabled={busy}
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
                  disabled={busy}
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

          <div className="grid gap-2.5 sm:grid-cols-2">
            <Field
              htmlFor={`${idPrefix}-provider`}
              label={tx("Провайдер", "Anbieter")}
            >
              <NativeComboboxSelect
                id={`${idPrefix}-provider`}
                data-testid="order-non-medical-provider"
                value={providerId}
                disabled={busy}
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

            <Field
              htmlFor={`${idPrefix}-interpreter`}
              label={tx("Переводчик", "Dolmetscher")}
            >
              <NativeComboboxSelect
                id={`${idPrefix}-interpreter`}
                data-testid="order-non-medical-interpreter"
                value={interpreterId}
                disabled={busy}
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
          </div>

          <Field
            htmlFor={`${idPrefix}-location`}
            label={tx("Место", "Ort")}
          >
            <Input
              id={`${idPrefix}-location`}
              data-testid="order-non-medical-location"
              value={location}
              disabled={busy}
              placeholder={tx("Локация или адрес", "Ort oder Adresse")}
              onChange={(event) => {
                setLocationTouched(true);
                setLocation(event.target.value);
              }}
            />
          </Field>

          <Field
            htmlFor={`${idPrefix}-notes`}
            label={tx("Заметки", "Notizen")}
          >
            <textarea
              id={`${idPrefix}-notes`}
              data-testid="order-non-medical-notes"
              rows={2}
              value={notes}
              disabled={busy}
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
              disabled={busy}
              data-testid="order-non-medical-submit"
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {tx("Сохранить", "Speichern")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
