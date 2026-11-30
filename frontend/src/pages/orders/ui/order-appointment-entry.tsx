import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { LoaderCircle, Plus } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import { cn } from "@/lib/utils";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { appointmentSelectControlClassName } from "@/pages/appointments/appearance/surface-appearance";
import { getProviderDoctors } from "@/pages/appointments/data/provider-doctors";
import {
  appointmentEndDateBounds,
  appointmentEndDateProblem,
  hasValidAppointmentSpanTimes,
  normalizeAppointmentEndDate,
} from "@/pages/appointments/model/appointment-span";
import { fetchSpecializations } from "@/pages/providers/data/provider-api";
import type { SpecializationItem } from "@/pages/providers/model/types";
import { fetchProvidersBySpecializations } from "@/pages/specializations/data/specialization-work-types-api";
import {
  buildCreateAppointmentPayload,
  validateCreateAppointmentForm,
} from "@/pages/appointments/model/create-payload";
import { blankAppointmentFormForCurrentUser } from "@/pages/appointments/model/form-factories";
import { doctorLabel, useAppointmentLabels } from "@/pages/appointments/model/labels";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import { useAppointmentEndAutofill } from "@/pages/appointments/model/time-autofill";
import type {
  ConflictSummary,
  DoctorOption,
  ProviderSummary,
} from "@/pages/appointments/model/types";

import type { PlanningDoctor } from "../model/order-planned-appointments";
import { useEndDateRefusal } from "./end-date-refusal";

const PROVIDERS_CACHE_TTL_MS = 120_000;

type AppointmentEntryRowProps = {
  orderId: string;
  patientId: string;
  doctor: PlanningDoctor;
  lang: string;
  /** Day the row starts with: the doctor's last visit, else today. */
  defaultDate?: string;
  onCreated: (notice: string) => void;
  /** Closes the row («Отмена» or Escape); without it the row stays open. */
  onCancel?: () => void;
};

/**
 * One line under a doctor to add the next visit (plan stage 3): the same
 * `POST /appointments` and checks as the appointment form, with the doctor,
 * patient and order taken from the plan. The day stays for the next line.
 */
export function AppointmentEntryRow({
  orderId,
  patientId,
  doctor,
  lang,
  defaultDate,
  onCreated,
  onCancel,
}: AppointmentEntryRowProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { t } = useLang();
  const { user } = useAuth();
  const { appointmentText } = useAppointmentLabels();
  const { buildScheduleNotice, formatScheduleConflictError } = useScheduleWarnings();
  const blank = useMemo(
    () => blankAppointmentFormForCurrentUser(user?.id, user?.role),
    [user?.id, user?.role],
  );
  const [date, setDate] = useState(defaultDate ?? blank.date);
  // The day the visit ends when it is a later one; empty = it ends on its day.
  const [endDate, setEndDate] = useState("");
  const [timeStart, setTimeStart] = useState("");
  const [timeEnd, setTimeEnd] = useState("");
  const endAutofill = useAppointmentEndAutofill();
  const endDateRefusal = useEndDateRefusal(lang);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const titleRef = useRef<HTMLInputElement | null>(null);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busyRef.current) return;
    const form = {
      ...blank,
      patientId,
      orderId,
      providerId: doctor.providerId,
      doctorId: doctor.doctorId ?? "",
      appointmentType: "medical" as const,
      title,
      date,
      endDate,
      timeStart,
      timeEnd,
      // The appointment form fills the place from the provider the same way.
      location: doctor.providerName,
    };
    // The end date field shows a day it did not take (before the start, too
    // far away): saving now would book the visit without it.
    if (endDateRefusal.refused) {
      setError(endDateRefusal.text ?? "");
      return;
    }
    // The end day is checked here as well, so the row refuses a wrong one
    // whatever the shared form check covers.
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
    if (timeStart && timeEnd && !hasValidAppointmentSpanTimes(date, endDate, timeStart, timeEnd)) {
      setError(t.appointments_time_range_error);
      return;
    }
    const validation = validateCreateAppointmentForm(form, {
      patientRequired: `${t.orders_patient}: ${t.cf_required}`,
      titleRequired: `${t.appointments_title_col}: ${t.cf_required}`,
      dateRequired: `${t.appointments_date}: ${t.cf_required}`,
      medicalProviderRequired: appointmentText("appointments_medical_provider_required"),
      timePairError: t.appointments_time_pair_error,
      timeRangeError: t.appointments_time_range_error,
      repeatIntervalError: t.appointments_repeat_interval_error,
      repeatRequireEndError: t.appointments_repeat_require_end_error,
    });
    if (validation.error) {
      setError(validation.error);
      return;
    }
    busyRef.current = true;
    setBusy(true);
    setError("");
    try {
      const result = await apiFetch<{ id: string; conflicts?: ConflictSummary }>(
        "/appointments",
        {
          method: "POST",
          body: JSON.stringify({
            ...buildCreateAppointmentPayload(form, validation.repeatInterval, validation.repeatCount),
            // Sent explicitly: null for a visit that ends on its day.
            end_date: normalizeAppointmentEndDate(date, endDate),
          }),
        },
      );
      setTitle("");
      setEndDate("");
      setTimeStart("");
      setTimeEnd("");
      onCreated(buildScheduleNotice(result.conflicts, []));
      titleRef.current?.focus();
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
    <form
      onSubmit={handleSubmit}
      onKeyDownCapture={(event) => {
        // An open calendar or time list closes first, as in the planner.
        const pickerOpen =
          document.querySelector(".gmed-picker-paper") ||
          event.currentTarget.querySelector('[aria-expanded="true"]');
        if (event.key === "Escape" && onCancel && !event.defaultPrevented && !pickerOpen) {
          event.preventDefault();
          onCancel();
        }
      }}
      data-testid="order-appointment-entry"
      className="@container bg-orange-50/50 px-3 py-2 dark:bg-orange-950/20"
    >
      {/* By the row's own width: one line when it fits, else the days and
          times above the title, stacked on a phone. */}
      <div
        className={cn(
          "grid gap-2 @min-[34rem]:grid-cols-[9.5rem_6rem_6rem_minmax(9.5rem,1fr)]",
          onCancel
            ? "@min-[56rem]:grid-cols-[9.5rem_6rem_6rem_9.5rem_minmax(0,1fr)_auto_auto]"
            : "@min-[56rem]:grid-cols-[9.5rem_6rem_6rem_9.5rem_minmax(0,1fr)_auto]",
        )}
      >
        <Input
          type="date"
          autoFocus={Boolean(onCancel)}
          aria-label={t.appointments_date}
          value={date}
          onChange={(event) => {
            const next = event.target.value;
            setDate(next);
            // An end day the visit's day reached or passed is dropped.
            if (next && endDate && endDate <= next) setEndDate("");
          }}
          className="h-8 text-[13px]"
        />
        <Input
          type="time"
          aria-label={appointmentText("appointments_start")}
          value={timeStart}
          onChange={(event) => {
            const next = endAutofill.changeStart({ timeStart, timeEnd, date, endDate }, event.target.value);
            setTimeStart(next.timeStart);
            setTimeEnd(next.timeEnd);
          }}
          className="h-8 text-[13px]"
        />
        <Input
          type="time"
          aria-label={appointmentText("appointments_end")}
          value={timeEnd}
          onChange={(event) => {
            setTimeEnd(
              endAutofill.changeEnd({ timeStart, timeEnd, date, endDate }, event.target.value).timeEnd,
            );
          }}
          className="h-8 text-[13px]"
        />
        {endDateRefusal.wrap(
          <Input
            type="date"
            data-testid="order-appointment-entry-end-date"
            aria-label={appointmentText("appointments_end_date")}
            value={endDate}
            {...appointmentEndDateBounds(date)}
            aria-invalid={endDateRefusal.message || appointmentEndDateProblem(date, endDate) ? true : undefined}
            onPickerValidation={endDateRefusal.onPickerValidation}
            onChange={(event) => setEndDate(event.target.value)}
            className="h-8 text-[13px]"
          />,
        )}
        <Input
          ref={titleRef}
          aria-label={t.appointments_title_col}
          placeholder={tx("Название приёма", "Bezeichnung des Termins")}
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          className="h-8 text-[13px] @min-[34rem]:col-span-3 @min-[56rem]:col-span-1"
        />
        <Button type="submit" size="sm" className="h-8 gap-1.5 rounded-lg" disabled={busy}>
          {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
          {tx("Добавить", "Hinzufügen")}
        </Button>
        {onCancel ? (
          <Button type="button" variant="ghost" size="sm" className="h-8 rounded-lg" onClick={onCancel}>
            {tx("Отмена", "Abbrechen")}
          </Button>
        ) : null}
      </div>
      {endAutofill.isEndCapped(timeEnd, { date, endDate }) ? (
        <p className="mt-1.5 text-xs text-amber-700 dark:text-amber-300">
          {t.appointments_time_end_capped}
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="mt-1.5 text-xs text-rose-700">
          {error}
        </p>
      ) : null}
    </form>
  );
}

type PlanningDoctorPickerProps = {
  lang: string;
  onAdd?: (doctor: PlanningDoctor) => void;
  /**
   * Built into a form (the calendar's quick create): always open, no
   * «Добавить / Отмена»; every choice is reported through onChange.
   */
  inline?: boolean;
  onChange?: (doctor: PlanningDoctor | null) => void;
  /** In the planning grid's narrow doctor column: fields stacked, one per line. */
  stacked?: boolean;
  /**
   * Specialization codes the request asked for (a lead's «Специализации»):
   * the picker starts on the first of them and lists them first.
   */
  preferredSpecialtyCodes?: readonly string[];
  /** The closed picker as a quiet text button (the planned visits list). */
  quiet?: boolean;
};

type PickerProvider = Pick<ProviderSummary, "id" | "name" | "address_city">;

/** Specializations with the requested ones first, the rest by the directory's order. */
export function orderSpecializations(
  items: readonly SpecializationItem[],
  preferredCodes: readonly string[],
): SpecializationItem[] {
  const rank = (item: SpecializationItem) => {
    // The lead wizard stores the code, or the English name when a code is missing.
    const index = preferredCodes.findIndex((code) => code === item.code || code === item.name_en);
    return index < 0 ? preferredCodes.length : index;
  };
  return items
    .filter((item) => item.is_active)
    .slice()
    .sort((a, b) => rank(a) - rank(b) || a.sort_order - b.sort_order);
}

export function specializationName(item: SpecializationItem, lang: string) {
  return (lang === "de" ? item.name_de : item.name_ru) || item.name_de || item.name_en || item.code;
}

/** «Добавить врача»: a medical provider and, if it has them, one of its doctors. */
export function PlanningDoctorPicker({
  lang,
  onAdd,
  stacked = false,
  preferredSpecialtyCodes = [],
  inline = false,
  onChange,
  quiet = false,
}: PlanningDoctorPickerProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [open, setOpen] = useState(inline);
  const [providers, setProviders] = useState<ProviderSummary[] | null>(null);
  const [specializations, setSpecializations] = useState<SpecializationItem[] | null>(null);
  const [specializationId, setSpecializationId] = useState("");
  const [specializationProviders, setSpecializationProviders] = useState<{
    specializationId: string;
    items: PickerProvider[];
  } | null>(null);
  const preferredKey = preferredSpecialtyCodes.join(",");
  const [providerId, setProviderId] = useState("");
  const [doctors, setDoctors] = useState<DoctorOption[]>([]);
  const [doctorId, setDoctorId] = useState("");
  const [error, setError] = useState("");
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  useEffect(() => {
    if (!open || providers) return;
    let cancelled = false;
    apiFetch<ProviderSummary[]>("/providers", { cacheTtlMs: PROVIDERS_CACHE_TTL_MS })
      .then((rows) => {
        if (!cancelled) {
          setProviders(rows.filter((provider) => provider.provider_type !== "non_medical"));
        }
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [open, providers]);

  useEffect(() => {
    if (!open || specializations) return;
    let cancelled = false;
    fetchSpecializations()
      .then((items) => {
        if (cancelled) return;
        const preferred = preferredKey ? preferredKey.split(",") : [];
        const ordered = orderSpecializations(items, preferred);
        setSpecializations(ordered);
        const first = ordered.find(
          (item) => preferred.includes(item.code) || preferred.includes(item.name_en),
        );
        if (first) setSpecializationId(first.id);
      })
      .catch(() => {
        if (!cancelled) setSpecializations([]);
      });
    return () => {
      cancelled = true;
    };
  }, [open, specializations, preferredKey]);

  useEffect(() => {
    setProviderId("");
    if (inline) onChangeRef.current?.(null);
    if (!specializationId) return;
    let cancelled = false;
    fetchProvidersBySpecializations([specializationId])
      .then((items) => {
        if (cancelled) return;
        setSpecializationProviders({
          specializationId,
          items: items
            .filter((item) => item.provider_type !== "non_medical" && item.is_active)
            .map((item) => ({ id: item.id, name: item.name, address_city: item.address_city })),
        });
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [specializationId]);

  useEffect(() => {
    setDoctorId("");
    if (!providerId) {
      setDoctors([]);
      return;
    }
    let cancelled = false;
    getProviderDoctors(providerId)
      .then((rows) => {
        if (!cancelled) setDoctors(rows);
      })
      .catch(() => {
        if (!cancelled) setDoctors([]);
      });
    return () => {
      cancelled = true;
    };
  }, [providerId]);

  if (!open && !inline) {
    return (
      <Button
        type="button"
        variant={quiet ? "ghost" : "outline"}
        size="sm"
        className={cn("h-8 gap-1.5 rounded-lg", quiet && "text-muted-foreground hover:text-foreground")}
        onClick={() => setOpen(true)}
      >
        <Plus className="size-3.5" />
        {tx("Добавить врача", "Arzt hinzufügen")}
      </Button>
    );
  }

  // A chosen specialization narrows the clinics to the ones that offer it.
  const shownProviders: PickerProvider[] | null = specializationId
    ? specializationProviders?.specializationId === specializationId
      ? specializationProviders.items
      : null
    : providers;
  const provider = shownProviders?.find((item) => item.id === providerId) ?? null;
  const specializationLabel = tx("Специализация", "Fachrichtung");
  const doctor = doctors.find((item) => item.id === doctorId) ?? null;
  const providerLabel = tx("Клиника / провайдер", "Klinik / Anbieter");
  const doctorFieldLabel = tx("Врач", "Arzt");
  const report = (nextProviderId: string, nextDoctorId: string) => {
    if (!inline || !onChange) return;
    const chosen = shownProviders?.find((item) => item.id === nextProviderId) ?? null;
    const chosenDoctor = doctors.find((item) => item.id === nextDoctorId) ?? null;
    onChange(
      chosen
        ? {
            providerId: chosen.id,
            providerName: chosen.name,
            doctorId: chosenDoctor?.id ?? null,
            doctorName: chosenDoctor?.name ?? null,
          }
        : null,
    );
  };

  return (
    <div
      data-testid="order-planning-doctor-picker"
      className={cn(
        "space-y-2 rounded-lg border border-border/70 bg-muted/20",
        stacked ? "p-2" : "p-3",
      )}
    >
      <div
        className={cn(
          "grid gap-2",
          stacked
            ? "grid-cols-1"
            : "sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)_auto_auto]",
        )}
      >
        <NativeComboboxSelect
          aria-label={specializationLabel}
          value={specializationId}
          onChange={(event) => setSpecializationId(event.target.value)}
          missingValueLabel={specializations ? undefined : tx("Загрузка…", "Wird geladen…")}
          className={appointmentSelectControlClassName}
        >
          <option value="">{tx("Все специализации", "Alle Fachrichtungen")}</option>
          {(specializations ?? []).map((item) => (
            <option key={item.id} value={item.id}>
              {preferredSpecialtyCodes.some((code) => code === item.code || code === item.name_en)
                ? `${specializationName(item, lang)} · ${tx("в запросе", "angefragt")}`
                : specializationName(item, lang)}
            </option>
          ))}
        </NativeComboboxSelect>
        <NativeComboboxSelect
          aria-label={providerLabel}
          value={providerId}
          onChange={(event) => {
            setProviderId(event.target.value);
            report(event.target.value, "");
          }}
          missingValueLabel={shownProviders ? undefined : tx("Загрузка…", "Wird geladen…")}
          className={appointmentSelectControlClassName}
        >
          <option value="">
            {shownProviders && shownProviders.length === 0
              ? tx("Нет клиник с этой специализацией", "Keine Klinik mit dieser Fachrichtung")
              : providerLabel}
          </option>
          {(shownProviders ?? []).map((item) => (
            <option key={item.id} value={item.id}>
              {item.address_city ? `${item.name} · ${item.address_city}` : item.name}
            </option>
          ))}
        </NativeComboboxSelect>
        <NativeComboboxSelect
          aria-label={doctorFieldLabel}
          value={doctorId}
          disabled={!providerId || doctors.length === 0}
          onChange={(event) => {
            setDoctorId(event.target.value);
            report(providerId, event.target.value);
          }}
          className={appointmentSelectControlClassName}
        >
          <option value="">
            {providerId && doctors.length === 0
              ? tx("Без врача", "Ohne Arzt")
              : doctorFieldLabel}
          </option>
          {doctors.map((item) => (
            <option key={item.id} value={item.id}>
              {doctorLabel(item, de ? "de" : "ru")}
            </option>
          ))}
        </NativeComboboxSelect>
        {inline ? null : (
        <>
        <Button
          type="button"
          size="sm"
          className="h-8 rounded-lg"
          disabled={!provider}
          onClick={() => {
            if (!provider) return;
            onAdd?.({
              providerId: provider.id,
              providerName: provider.name,
              doctorId: doctor?.id ?? null,
              doctorName: doctor?.name ?? null,
            });
            setOpen(false);
            setProviderId("");
          }}
        >
          {tx("Добавить", "Hinzufügen")}
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-8 rounded-lg"
          onClick={() => setOpen(false)}
        >
          {tx("Отмена", "Abbrechen")}
        </Button>
        </>
        )}
      </div>
      {error ? <p className="text-xs text-rose-700">{error}</p> : null}
    </div>
  );
}
