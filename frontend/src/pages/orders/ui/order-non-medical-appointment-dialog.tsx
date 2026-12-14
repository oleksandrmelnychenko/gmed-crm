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

import { runWithFinally } from "../model/async-task";
import { confirmationResetNotice, saveVisitUpdate } from "../model/order-visit-update";
import { useEndDateRefusal } from "./end-date-refusal";

const CATALOG_CACHE_TTL_MS = 120_000;
const MODE_VALUES = ["non_medical", "concierge"] as const;
const BILLING_VALUES = ["draft", "waived"] as const;

export type NonMedicalAppointmentMode = "non_medical" | "concierge";
export type ConciergeServiceKind = "transfer" | "hotel" | "other";
export type ConciergeBillingChoice = "draft" | "waived";

export type NonMedicalAppointmentSeed = {
  mode?: NonMedicalAppointmentMode;
  date?: string;
  timeStart?: string;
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

function ConciergeServiceFields({
  idPrefix,
  lang,
  tx,
  controlsDisabled,
  canWaiveBilling,
  canCreateCalendarSlot,
  createdAppointmentId,
  serviceKind,
  assignedConciergeId,
  conciergeStaff,
  effectiveBillingStatus,
  costEstimate,
  effectiveWithoutCalendarSlot,
  onServiceKindChange,
  onAssignedConciergeChange,
  onBillingStatusChange,
  onCostEstimateChange,
  onWithoutCalendarSlotChange,
}: {
  idPrefix: string;
  lang: string;
  tx: (ru: string, german: string) => string;
  controlsDisabled: boolean;
  canWaiveBilling: boolean;
  canCreateCalendarSlot: boolean;
  createdAppointmentId: string | null;
  serviceKind: ConciergeServiceKind;
  assignedConciergeId: string;
  conciergeStaff: readonly ConciergeStaffOption[];
  effectiveBillingStatus: ConciergeBillingChoice;
  costEstimate: string;
  effectiveWithoutCalendarSlot: boolean;
  onServiceKindChange: (value: ConciergeServiceKind) => void;
  onAssignedConciergeChange: (value: string) => void;
  onBillingStatusChange: (value: ConciergeBillingChoice) => void;
  onCostEstimateChange: (value: string) => void;
  onWithoutCalendarSlotChange: (checked: boolean) => void;
}) {
  return (
    <div className="space-y-2.5 rounded-lg border border-border/70 bg-muted/20 p-2.5">
      <div className="grid gap-2.5 sm:grid-cols-2">
        <Field htmlFor={`${idPrefix}-service-kind`} label={tx("Тип услуги", "Service-Art")}>
          <NativeComboboxSelect
            id={`${idPrefix}-service-kind`}
            data-testid="order-concierge-service-kind"
            value={serviceKind}
            disabled={controlsDisabled}
            onChange={(event) => onServiceKindChange(event.target.value as ConciergeServiceKind)}
            className={appointmentSelectControlClassName}
          >
            <option value="transfer">{tx("Трансфер", "Transfer")}</option>
            <option value="hotel">{tx("Отель", "Hotel")}</option>
            <option value="other">{tx("Прочее", "Sonstiges")}</option>
          </NativeComboboxSelect>
        </Field>

        <Field htmlFor={`${idPrefix}-concierge`} label={tx("Консьерж", "Concierge")}>
          <NativeComboboxSelect
            id={`${idPrefix}-concierge`}
            data-testid="order-concierge-assignee"
            value={assignedConciergeId}
            disabled={controlsDisabled}
            onChange={(event) => onAssignedConciergeChange(event.target.value)}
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
              {BILLING_VALUES.map((value) => {
                const active = effectiveBillingStatus === value;
                return (
                  <button
                    key={value}
                    type="button"
                    disabled={controlsDisabled}
                    aria-pressed={active}
                    data-testid={`order-concierge-billing-${value}`}
                    onClick={() => onBillingStatusChange(value)}
                    className={cn(
                      "rounded-md px-2 py-1 text-xs font-medium transition-colors",
                      active
                        ? "bg-foreground text-background"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                  >
                    {value === "draft"
                      ? tx("Бух (в счёт)", "In Rechnung")
                      : tx("Не бух", "Ohne Abr.")}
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
              onChange={(event) => onCostEstimateChange(event.target.value)}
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
          onChange={(event) => onWithoutCalendarSlotChange(event.target.checked)}
        />
        <span>
          {tx(
            "Без слота в календаре (только в списке консьержа)",
            "Ohne Kalender-Slot (nur in der Concierge-Liste)",
          )}
        </span>
      </label>
    </div>
  );
}

export function OrderNonMedicalAppointmentDialog(props: OrderNonMedicalAppointmentDialogProps) {
  if (!props.open) return null;
  const seedKey = [
    props.orderId,
    props.patientId,
    props.seed?.appointmentId ?? "",
    props.seed?.mode ?? "non_medical",
    props.seed?.date ?? "",
    props.seed?.timeStart ?? "",
    props.canCreateCalendarSlot === false ? "0" : "1",
  ].join(":");
  return (
    <OrderNonMedicalAppointmentDialogContent
      key={seedKey}
      orderId={props.orderId}
      patientId={props.patientId}
      seed={props.seed}
      lang={props.lang}
      orderPeriod={props.orderPeriod}
      canCreateCalendarSlot={props.canCreateCalendarSlot}
      onClose={props.onClose}
      onCreated={props.onCreated}
    />
  );
}

function OrderNonMedicalAppointmentDialogContent({
  orderId,
  patientId,
  seed,
  lang,
  orderPeriod = null,
  canCreateCalendarSlot = true,
  onClose,
  onCreated,
}: Omit<OrderNonMedicalAppointmentDialogProps, "open">) {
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

  const seedMode: NonMedicalAppointmentMode = seed?.mode ?? "non_medical";
  const seedDate = seed?.date ?? "";
  const seedTimeStart = seed?.timeStart ?? "";
  const editId = seed?.appointmentId ?? "";

  const [mode, setMode] = useState<NonMedicalAppointmentMode>(() =>
    canCreateCalendarSlot ? seedMode : "concierge",
  );
  const [title, setTitle] = useState("");
  const [date, setDate] = useState(() => seedDate || appDateKey(new Date()));
  const [endDate, setEndDate] = useState("");
  const [timeStart, setTimeStart] = useState(() => seedTimeStart);
  const [timeEnd, setTimeEnd] = useState(() =>
    seedTimeStart
      ? (addAppointmentDuration(seedTimeStart, DEFAULT_APPOINTMENT_DURATION_MINUTES)?.timeEnd ?? "")
      : "",
  );
  const [providerId, setProviderId] = useState("");
  const [interpreterId, setInterpreterId] = useState("");
  const [location, setLocation] = useState("");
  const locationTouchedRef = useRef(false);
  const [notes, setNotes] = useState("");
  const [serviceKind, setServiceKind] = useState<ConciergeServiceKind>("transfer");
  const [assignedConciergeId, setAssignedConciergeId] = useState("");
  const [billingStatus, setBillingStatus] = useState<ConciergeBillingChoice>("draft");
  const [costEstimate, setCostEstimate] = useState("");
  const [withoutCalendarSlot, setWithoutCalendarSlot] = useState(() => !canCreateCalendarSlot);

  const [providers, setProviders] = useState<ProviderSummary[]>([]);
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const [conciergeStaff, setConciergeStaff] = useState<ConciergeStaffOption[]>([]);
  const [conflictState, setConflictState] = useState<{ key: string; lines: string[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [loadingEdit, setLoadingEdit] = useState(() => Boolean(editId));
  const [createdAppointmentId, setCreatedAppointmentId] = useState<string | null>(null);
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const endAutofill = useAppointmentEndAutofill();
  const endDateRefusal = useEndDateRefusal(lang);

  const [editing, setEditing] = useState<AppointmentDetail | null>(null);
  const isConcierge = !editId && (!canCreateCalendarSlot || mode === "concierge");
  const effectiveWithoutCalendarSlot = !canCreateCalendarSlot || withoutCalendarSlot;
  const createsCalendarSlot = !isConcierge || !effectiveWithoutCalendarSlot;
  const controlsDisabled = busy || loadingEdit;
  const canWaiveBilling = user?.role === "ceo" || user?.role === "patient_manager";
  const effectiveBillingStatus: ConciergeBillingChoice = canWaiveBilling ? billingStatus : "draft";

  useEffect(() => {
    if (!editId) return;
    const controller = new AbortController();
    apiFetch<AppointmentDetail>(`/appointments/${encodeURIComponent(editId)}`, {
      forceFresh: true,
      signal: controller.signal,
    })
      .then((detail) => {
        if (controller.signal.aborted) return;
        setEditing(detail);
        setTitle(detail.title);
        setDate(detail.date);
        setEndDate(detail.end_date && detail.end_date > detail.date ? detail.end_date : "");
        setTimeStart(detail.time_start?.slice(0, 5) ?? "");
        setTimeEnd(detail.time_end?.slice(0, 5) ?? "");
        setProviderId(detail.provider_id ?? "");
        setInterpreterId(detail.interpreter_id ?? "");
        setLocation(detail.location ?? "");
        locationTouchedRef.current = true;
        setNotes(detail.notes ?? "");
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted) {
          setError(reason instanceof Error ? reason.message : String(reason));
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoadingEdit(false);
      });
    return () => {
      controller.abort();
    };
  }, [editId]);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    const signal = controller.signal;
    void Promise.all([
      apiFetch<ProviderSummary[]>("/providers", { cacheTtlMs: CATALOG_CACHE_TTL_MS, signal }).catch(
        () => null,
      ),
      apiFetch<InterpreterOption[]>("/appointments/meta/interpreters", {
        cacheTtlMs: CATALOG_CACHE_TTL_MS,
        signal,
      }).catch(() => null),
      editId
        ? Promise.resolve(null)
        : apiFetch<ConciergeStaffOption[]>("/appointments/meta/staff", {
            cacheTtlMs: CATALOG_CACHE_TTL_MS,
            signal,
          }).catch(() => null),
    ]).then(([providerRows, interpreterRows, staffRows]) => {
      if (cancelled) return;
      if (Array.isArray(providerRows)) {
        setProviders(
          providerRows
            .filter((provider) => provider.provider_type === "non_medical")
            .sort((a, b) => a.name.localeCompare(b.name)),
        );
      }
      if (Array.isArray(interpreterRows)) {
        setInterpreters(interpreterRows);
      }
      if (Array.isArray(staffRows)) {
        setConciergeStaff(
          staffRows
            .filter((member) => member.role === "concierge")
            .sort((a, b) => a.name.localeCompare(b.name)),
        );
      }
    });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [editId]);

  const providersById = useMemo(
    () => new Map(providers.map((provider) => [provider.id, provider])),
    [providers],
  );
  const assignableInterpreters = useMemo(
    () => assignableInterpreterOptions(interpreters, interpreterId),
    [interpreters, interpreterId],
  );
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

  const conflictQuery = useMemo(() => {
    if (!createsCalendarSlot || !patientId || !date || !timeStart || !timeEnd) return null;
    if (!hasValidAppointmentSpanTimes(date, endDate, timeStart, timeEnd)) return null;
    const params = new URLSearchParams({
      patient_id: patientId,
      date,
      time_start: timeStart,
      time_end: timeEnd,
    });
    const normalizedEndDate = normalizeAppointmentEndDate(date, endDate);
    if (normalizedEndDate) params.set("end_date", normalizedEndDate);
    if (interpreterId) params.set("interpreter_id", interpreterId);
    if (editId) params.set("appointment_id", editId);
    return params.toString();
  }, [createsCalendarSlot, patientId, date, endDate, timeStart, timeEnd, interpreterId, editId]);

  const conflictCacheKey = conflictQuery ? `${lang}:${conflictQuery}` : null;

  useEffect(() => {
    if (!conflictQuery || !conflictCacheKey) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      apiFetch<ConflictSummary>(`/appointments/meta/conflicts?${conflictQuery}`, {
        signal: controller.signal,
      })
        .then((conflicts) => {
          if (!controller.signal.aborted) {
            setConflictState({ key: conflictCacheKey, lines: namedConflictLines(conflicts, lang) });
          }
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setConflictState({ key: conflictCacheKey, lines: [] });
          }
        });
    }, 300);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [conflictCacheKey, conflictQuery, lang]);

  const conflictLines =
    conflictCacheKey && conflictState?.key === conflictCacheKey ? conflictState.lines : [];

  function handleProviderChange(nextProviderId: string) {
    setProviderId(nextProviderId);
    if (locationTouchedRef.current) return;
    const selected = providersById.get(nextProviderId);
    setLocation(selected?.name ?? "");
  }

  async function submitConciergeWithoutSlot(
    trimmedTitle: string,
    parsedCost: number | null,
    startsAtIso: string | null,
    endsAtIso: string | null,
  ) {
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
    await runWithFinally(
      async () => {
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
        }
      },
      () => {
        busyRef.current = false;
        setBusy(false);
      },
    );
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

    if (isConcierge && effectiveWithoutCalendarSlot) {
      await submitConciergeWithoutSlot(trimmedTitle, parsedCost, startsAtIso, endsAtIso);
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
    await runWithFinally(
      async () => {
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
        }
      },
      () => {
        busyRef.current = false;
        setBusy(false);
      },
    );
  }

  return (
    <Dialog open onOpenChange={(nextOpen) => (!nextOpen && !busy ? onClose() : undefined)}>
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
          {!editId && canCreateCalendarSlot ? (
            <div
              role="group"
              aria-label={tx("Тип записи", "Eintragstyp")}
              data-testid="order-non-medical-mode-toggle"
              className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-muted/30 p-0.5"
            >
              {MODE_VALUES.map((value) => {
                const active = mode === value;
                return (
                  <button
                    key={value}
                    type="button"
                    disabled={controlsDisabled || Boolean(createdAppointmentId)}
                    aria-pressed={active}
                    data-testid={`order-non-medical-mode-${value}`}
                    onClick={() => {
                      setMode(value);
                      setError("");
                    }}
                    className={cn(
                      "rounded-md px-2.5 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      active
                        ? "bg-background text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                  >
                    {value === "non_medical"
                      ? tx("Немед. приём (только календарь)", "Nicht-med. Termin (nur Kalender)")
                      : tx("Консьерж-услуга", "Concierge-Service")}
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
            <ConciergeServiceFields
              idPrefix={idPrefix}
              lang={lang}
              tx={tx}
              controlsDisabled={controlsDisabled}
              canWaiveBilling={canWaiveBilling}
              canCreateCalendarSlot={canCreateCalendarSlot}
              createdAppointmentId={createdAppointmentId}
              serviceKind={serviceKind}
              assignedConciergeId={assignedConciergeId}
              conciergeStaff={conciergeStaff}
              effectiveBillingStatus={effectiveBillingStatus}
              costEstimate={costEstimate}
              effectiveWithoutCalendarSlot={effectiveWithoutCalendarSlot}
              onServiceKindChange={setServiceKind}
              onAssignedConciergeChange={setAssignedConciergeId}
              onBillingStatusChange={setBillingStatus}
              onCostEstimateChange={setCostEstimate}
              onWithoutCalendarSlotChange={setWithoutCalendarSlot}
            />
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
                  locationTouchedRef.current = true;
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
