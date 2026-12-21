import { useEffect, useMemo, useRef, useState } from "react";
import { LoaderCircle, TriangleAlert, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { PlanningDoctorPicker } from "@/pages/orders/ui/order-appointment-entry";
import type { PlanningDoctor } from "@/pages/orders/model/order-planned-appointments";

import { appointmentSelectControlClassName } from "../../appearance/surface-appearance";
import { usePatientOrderOptionsState } from "../../data/use-patient-order-options";
import {
  buildCreateAppointmentPayload,
  validateCreateAppointmentForm,
} from "../../model/create-payload";
import { useAppointmentLabels } from "../../model/labels";
import {
  QUICK_DURATIONS,
  namedConflictLines,
  quickCreateDuration,
  quickCreateEnd,
  quickCreatePopoverPosition,
} from "../../model/quick-create";
import { useScheduleWarnings } from "../../model/schedule-warnings";
import type { AppointmentFormState, ConflictSummary, PatientSummary } from "../../model/types";

type AppointmentQuickCreateProps = {
  seed: AppointmentFormState;
  anchor: { x: number; y: number };
  patients: PatientSummary[];
  lang: string;
  onClose: () => void;
  onCreated: (notice: string) => void;
  onMore: (form: AppointmentFormState) => void;
  /** A role that plans its own tasks on the calendar puts a task on the slot instead. */
  onTask?: (form: AppointmentFormState) => void;
};

function patientLabel(patient: PatientSummary) {
  const name = [patient.first_name, patient.last_name].filter(Boolean).join(" ");
  return name ? `${patient.patient_id} · ${name}` : patient.patient_id;
}

export function AppointmentQuickCreate({
  seed,
  anchor,
  patients,
  lang,
  onClose,
  onCreated,
  onMore,
  onTask,
}: AppointmentQuickCreateProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { t } = useLang();
  const { appointmentText } = useAppointmentLabels();
  const { buildScheduleNotice, formatScheduleConflictError } = useScheduleWarnings();
  const [patientId, setPatientId] = useState(seed.patientId);
  const [orderChoice, setOrderChoice] = useState<{
    patientId: string;
    orderId: string;
    touched: boolean;
  }>({ patientId: seed.patientId, orderId: seed.orderId, touched: false });
  const [doctor, setDoctor] = useState<PlanningDoctor | null>(null);
  const [title, setTitle] = useState("");
  const [titleTouched, setTitleTouched] = useState(false);
  const [duration, setDuration] = useState(() => quickCreateDuration(seed.timeStart, seed.timeEnd));
  const [interpreterNeeded, setInterpreterNeeded] = useState(false);
  const [conflictState, setConflictState] = useState<{
    key: string;
    conflicts: ConflictSummary | null;
  }>({ key: "", conflicts: null });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const { orders, loaded: ordersLoaded } = usePatientOrderOptionsState(patientId);

  const orderId = useMemo(() => {
    const choiceOrderId =
      orderChoice.patientId === patientId ? orderChoice.orderId : "";
    const choiceTouched =
      orderChoice.patientId === patientId && orderChoice.touched;
    if (!ordersLoaded) return choiceOrderId;
    if (choiceOrderId && orders.some((order) => order.id === choiceOrderId)) {
      return choiceOrderId;
    }
    if (choiceTouched && choiceOrderId === "") {
      return "";
    }
    return orders.length === 1 ? orders[0].id : "";
  }, [orderChoice.orderId, orderChoice.patientId, orderChoice.touched, orders, ordersLoaded, patientId]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const isMedical = seed.appointmentType === "medical";
  const timeEnd = seed.timeStart ? quickCreateEnd(seed.timeStart, duration) : "";
  const effectiveTitle = titleTouched
    ? title
    : isMedical
      ? (doctor?.doctorName ?? doctor?.providerName ?? "")
      : title;
  const form: AppointmentFormState = useMemo(
    () => ({
      ...seed,
      patientId,
      orderId,
      providerId: isMedical ? (doctor?.providerId ?? "") : seed.providerId,
      doctorId: isMedical ? (doctor?.doctorId ?? "") : "",
      appointmentType: seed.appointmentType,
      title: effectiveTitle,
      timeEnd,
      location: isMedical ? (doctor?.providerName ?? seed.location) : seed.location,
      interpreterNeeded: isMedical && interpreterNeeded ? true : null,
    }),
    [seed, isMedical, patientId, orderId, doctor, effectiveTitle, timeEnd, interpreterNeeded],
  );

  const doctorId = doctor?.doctorId ?? "";
  const conflictQueryKey =
    patientId && seed.date && seed.timeStart && timeEnd
      ? `${patientId}|${seed.date}|${seed.timeStart}|${timeEnd}|${doctorId}`
      : "";

  useEffect(() => {
    if (!conflictQueryKey) {
      return;
    }
    let cancelled = false;
    const params = new URLSearchParams({
      patient_id: patientId,
      date: seed.date,
      time_start: seed.timeStart,
      time_end: timeEnd,
    });
    if (doctorId) params.set("doctor_id", doctorId);
    const timer = window.setTimeout(() => {
      apiFetch<ConflictSummary>(`/appointments/meta/conflicts?${params.toString()}`)
        .then((conflicts) => {
          if (!cancelled) {
            setConflictState({ key: conflictQueryKey, conflicts });
          }
        })
        .catch(() => {
          if (!cancelled) {
            setConflictState({ key: conflictQueryKey, conflicts: null });
          }
        });
    }, 300);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [conflictQueryKey, doctorId, patientId, seed.date, seed.timeStart, timeEnd]);

  const conflictLines = useMemo(() => {
    if (!conflictQueryKey || conflictState.key !== conflictQueryKey || !conflictState.conflicts) {
      return [];
    }
    return namedConflictLines(conflictState.conflicts, lang);
  }, [conflictQueryKey, conflictState.conflicts, conflictState.key, lang]);

  const save = () => {
    if (busyRef.current) return;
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
    apiFetch<{ id: string; conflicts?: ConflictSummary }>("/appointments", {
      method: "POST",
      body: JSON.stringify(
        buildCreateAppointmentPayload(form, validation.repeatInterval, validation.repeatCount),
      ),
    })
      .then((result) => onCreated(buildScheduleNotice(result.conflicts, [])))
      .catch((reason: unknown) =>
        setError(
          formatScheduleConflictError(reason, appointmentText("appointments_failed_to_create_appointment")),
        ),
      )
      .finally(() => {
        busyRef.current = false;
        setBusy(false);
      });
  };

  const position = quickCreatePopoverPosition(anchor, {
    width: typeof window === "undefined" ? 1280 : window.innerWidth,
    height: typeof window === "undefined" ? 800 : window.innerHeight,
  });

  return (
    <dialog
      open
      aria-label={tx("Новый приём", "Neuer Termin")}
      data-testid="appointment-quick-create"
      className="fixed inset-auto z-50 m-0 max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-80 max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] space-y-2 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-xl border border-border bg-card p-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] text-[13px] text-foreground shadow-2xl"
      style={{ left: position.left, top: position.top }}
    >
      <div className="flex items-start justify-between gap-2">
        <div>
          <div className="font-semibold">{tx("Новый приём", "Neuer Termin")}</div>
          <div className="text-xs text-muted-foreground tabular-nums">
            {seed.date.split("-").reverse().join(".")}
            {seed.timeStart ? `, ${seed.timeStart}–${timeEnd}` : ""}
          </div>
        </div>
        <button
          type="button"
          aria-label={tx("Закрыть", "Schließen")}
          className="inline-flex size-10 shrink-0 items-center justify-center rounded p-1 text-muted-foreground hover:bg-muted pointer-coarse:size-11 lg:pointer-fine:size-7"
          onClick={onClose}
        >
          <X className="size-4" />
        </button>
      </div>

      <NativeComboboxSelect
        aria-label={t.orders_patient}
        value={patientId}
        onChange={(event) => {
          const nextPatientId = event.target.value;
          setPatientId(nextPatientId);
          setOrderChoice({
            patientId: nextPatientId,
            orderId: "",
            touched: false,
          });
        }}
        className={appointmentSelectControlClassName}
      >
        <option value="">{t.orders_patient}</option>
        {patients.map((patient) => (
          <option key={patient.id} value={patient.id}>
            {patientLabel(patient)}
          </option>
        ))}
      </NativeComboboxSelect>

      {isMedical ? (
        <PlanningDoctorPicker lang={lang} inline stacked onChange={setDoctor} />
      ) : null}

      <Input
        value={effectiveTitle}
        aria-label={tx("Название приёма", "Bezeichnung des Termins")}
        placeholder={
          isMedical
            ? tx("Название приёма", "Bezeichnung des Termins")
            : tx("Трансфер, отель, сопровождение…", "Transfer, Hotel, Begleitung…")
        }
        onChange={(event) => {
          setTitleTouched(true);
          setTitle(event.target.value);
        }}
        className="h-10 text-base lg:h-8 lg:text-[13px] pointer-coarse:h-11 pointer-coarse:text-base"
      />

      {seed.timeStart ? (
        <div className="flex flex-wrap gap-1" role="group" aria-label={tx("Длительность", "Dauer")}>
          {QUICK_DURATIONS.map((minutes) => (
            <Button
              key={minutes}
              type="button"
              size="sm"
              variant={duration === minutes ? "default" : "outline"}
              aria-pressed={duration === minutes}
              className="min-h-10 px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
              onClick={() => setDuration(minutes)}
            >
              {minutes} {tx("мин", "Min.")}
            </Button>
          ))}
        </div>
      ) : null}

      {isMedical ? (
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={interpreterNeeded}
            onChange={(event) => setInterpreterNeeded(event.target.checked)}
          />
          {tx("Нужен переводчик", "Dolmetscher benötigt")}
        </label>
      ) : null}

      {patientId && orders.length > 0 ? (
        <NativeComboboxSelect
          aria-label={tx("Заказ", "Auftrag")}
          value={orderId}
          onChange={(event) =>
            setOrderChoice({
              patientId,
              orderId: event.target.value,
              touched: true,
            })
          }
          className={appointmentSelectControlClassName}
        >
          <option value="">{tx("Без заказа", "Ohne Auftrag")}</option>
          {orders.map((order) => (
            <option key={order.id} value={order.id}>
              {order.order_number}
            </option>
          ))}
        </NativeComboboxSelect>
      ) : null}

      {conflictLines.length > 0 ? (
        <p
          data-testid="appointment-quick-create-conflict"
          className="flex items-start gap-1.5 rounded-md border border-amber-200 bg-amber-50 px-2 py-1.5 text-xs text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
        >
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          <span>
            {conflictLines.map((line) => (
              <span key={line} className="block">
                {line}
              </span>
            ))}
          </span>
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="text-xs text-rose-700 dark:text-rose-400">
          {error}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        <button
          type="button"
          className="inline-flex min-h-10 items-center text-xs font-medium text-orange-600 hover:underline pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
          onClick={() => onMore(form)}
        >
          {tx("Больше полей…", "Mehr Felder…")}
        </button>
        {onTask ? (
          <button
            type="button"
            className="inline-flex min-h-10 items-center text-xs font-medium text-orange-600 hover:underline pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
            data-testid="quick-create-task"
            onClick={() => onTask(form)}
          >
            {tx("Задача", "Aufgabe")}
          </button>
        ) : null}
        <div className="flex gap-1.5">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
            onClick={onClose}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="button"
            size="sm"
            className={cn(
              "min-h-10 gap-1.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
            )}
            data-testid="appointment-quick-create-save"
            disabled={busy}
            onClick={save}
          >
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {tx("Сохранить", "Speichern")}
          </Button>
        </div>
      </div>
    </dialog>
  );
}
