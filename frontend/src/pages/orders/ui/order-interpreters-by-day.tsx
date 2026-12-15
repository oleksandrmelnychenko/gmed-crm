import { SectionHeading } from "@/components/ui/section-heading";
import { Suspense, type FormEvent, lazy, useEffect, useMemo, useRef, useState } from "react";
import { Check, Clock3, LoaderCircle, Languages, UserRoundPlus, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { fetchInterpreterSuggestions, type InterpreterSuggestion } from "@/lib/api/clinical";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import { appointmentSelectControlClassName } from "@/pages/appointments/appearance/surface-appearance";
import { buildConflictQuery } from "@/pages/appointments/model/query-builders";
import { useScheduleWarnings } from "@/pages/appointments/model/schedule-warnings";
import {
  assignableInterpreterOptions,
  type ConflictSummary,
  type InterpreterOption,
} from "@/pages/appointments/model/types";
import { InterpreterComment } from "@/pages/appointments/ui/shared/interpreter-comment";
import { AppointmentEditorSheet, Field } from "@/pages/appointments/ui/shared/workspace-primitives";

import { runWithFinally } from "../model/async-task";
import {
  batchFailureMessage,
  batchFailures,
  canTakeInterpreter,
  defaultDaySelection,
  interpreterDays,
  needsInterpreter,
  type InterpreterDay,
} from "../model/order-interpreters-by-day";
import { localizePipelineAppointments, type OrderPipeline, type OrderPipelineAppointment } from "../model/order-pipeline";
import { plannedDayLabel, plannedTimeLabel } from "../model/order-planned-appointments";
import { multiDaySpanLabel } from "../model/visit-span-label";

const InterpreterSuggestionsPanel = lazy(() =>
  import("@/pages/appointments/ui/sections/interpreter-suggestions-panel").then((module) => ({
    default: module.InterpreterSuggestionsPanel,
  })),
);

const INTERPRETER_META_TTL_MS = 60_000;
const EMPTY_CONFLICT_HINTS: Record<string, string> = {};

const RESPONSE_LABELS: Record<string, { ru: string; de: string; tone: "neutral" | "info" | "warning" | "success" }> = {
  pending: { ru: "Ждёт ответа", de: "Antwort offen", tone: "warning" },
  accepted: { ru: "Принял", de: "Zugesagt", tone: "success" },
  declined: { ru: "Отказался", de: "Abgelehnt", tone: "neutral" },
  discussion_requested: { ru: "Уточнение", de: "Rückfrage", tone: "info" },
};

type OrderInterpretersByDayProps = {
  orderId: string;
  patientId: string | null;
  lang: string;
  reloadNonce: number;
  locked?: boolean;
  onChanged?: () => void;
  onEmptyChange?: (empty: boolean) => void;
};

type DaySheet = {
  key: string;
  date: string | null;
  selected: string[];
  interpreterId: string;
};

export function OrderInterpretersByDay({
  orderId,
  patientId,
  lang,
  reloadNonce,
  locked = false,
  onChanged,
  onEmptyChange,
}: OrderInterpretersByDayProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { user } = useAuth();
  const canAssign = hasCapability(user, "appointments.assign_interpreter");
  const enabled = canAssign && Boolean(patientId);

  const [localNonce, setLocalNonce] = useState(0);
  const loadKey = `${orderId}:${reloadNonce}:${localNonce}`;
  const [loaded, setLoaded] = useState<{ orderId: string; items: OrderPipelineAppointment[] } | null>(null);
  const [errorState, setErrorState] = useState<{ key: string; message: string } | null>(null);
  const error = errorState?.key === loadKey ? errorState.message : null;
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const interpretersLoadedRef = useRef(false);
  const [sheet, setSheet] = useState<DaySheet | null>(null);
  const { conflictItemTitle, formatScheduleConflictError } = useScheduleWarnings();
  const [busy, setBusy] = useState(false);
  const savingRef = useRef(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const canAnswerForInterpreter = user?.role === "ceo";
  const [answerBusy, setAnswerBusy] = useState("");
  const [answerError, setAnswerError] = useState<string | null>(null);
  const onEmptyChangeRef = useRef(onEmptyChange);
  useEffect(() => {
    onEmptyChangeRef.current = onEmptyChange;
  }, [onEmptyChange]);
  const answerForInterpreter = async (appointmentId: string, response: "accepted" | "declined") => {
    if (answerBusy) return;
    setAnswerBusy(`${appointmentId}:${response}`);
    setAnswerError(null);
    await runWithFinally(
      async () => {
        try {
          await apiFetch(`/appointments/${appointmentId}/interpreter-response`, {
            method: "POST",
            body: JSON.stringify({ response }),
          });
          setLocalNonce((value) => value + 1);
          onChanged?.();
        } catch (reason) {
          setAnswerError(reason instanceof Error ? reason.message : String(reason));
        }
      },
      () => {
        setAnswerBusy("");
      },
    );
  };
  const [failures, setFailures] = useState<Record<string, string>>({});
  const [conflictState, setConflicts] = useState<{
    key: string;
    hints: Record<string, string>;
  } | null>(null);
  const [suggestions, setSuggestions] = useState<{
    key: string;
    items: InterpreterSuggestion[];
    error?: string;
  } | null>(null);

  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    apiFetch<OrderPipeline>(`/orders/${orderId}/pipeline`, { signal: controller.signal })
      .then((pipeline) => {
        if (controller.signal.aborted) return;
        const items = localizePipelineAppointments(pipeline).appointments;
        setLoaded({ orderId, items });
        onEmptyChangeRef.current?.(interpreterDays(items).length === 0);
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted) {
          setErrorState({
            key: loadKey,
            message: reason instanceof Error ? reason.message : String(reason),
          });
        }
      });
    return () => {
      controller.abort();
    };
  }, [enabled, loadKey, orderId]);

  const sheetOpen = sheet !== null;
  useEffect(() => {
    if (!enabled || !sheetOpen || interpretersLoadedRef.current) return;
    const controller = new AbortController();
    apiFetch<InterpreterOption[]>("/appointments/meta/interpreters", {
      cacheTtlMs: INTERPRETER_META_TTL_MS,
      signal: controller.signal,
    })
      .then((rows) => {
        if (controller.signal.aborted) return;
        interpretersLoadedRef.current = true;
        setInterpreters(rows);
      })
      .catch(() => {
      });
    return () => {
      controller.abort();
    };
  }, [enabled, sheetOpen]);

  const appointments = useMemo(
    () => (loaded?.orderId === orderId ? loaded.items : null),
    [loaded, orderId],
  );
  const days = useMemo(() => (appointments ? interpreterDays(appointments) : []), [appointments]);
  const noDays = Boolean(appointments) && days.length === 0;
  const sheetDay = sheet ? days.find((day) => day.key === sheet.key) ?? null : null;
  const selectedAppointmentIds = useMemo(() => new Set(sheet?.selected ?? []), [sheet]);
  const selectedDayAppointments = useMemo(
    () =>
      sheetDay && sheet
        ? sheetDay.appointments.filter((appointment) => selectedAppointmentIds.has(appointment.id))
        : [],
    [selectedAppointmentIds, sheet, sheetDay],
  );
  const suggestionKey = selectedDayAppointments.map((appointment) => appointment.id).join(",");

  useEffect(() => {
    if (selectedDayAppointments.length === 0) return;
    let cancelled = false;
    const key = suggestionKey;
    Promise.all(
      selectedDayAppointments.map((appointment) => fetchInterpreterSuggestions(appointment.id)),
    )
      .then((lists) => {
        if (cancelled) return;
        const primary = lists[0] ?? [];
        const busyIds = new Set<string>();
        const declinedIds = new Set<string>();
        for (const list of lists) {
          for (const item of list) {
            if (item.is_busy) busyIds.add(item.interpreter_id);
            if (item.declined) declinedIds.add(item.interpreter_id);
          }
        }
        const merged = primary
          .map((item) => ({
            ...item,
            is_busy: Boolean(item.is_busy) || busyIds.has(item.interpreter_id),
            declined: Boolean(item.declined) || declinedIds.has(item.interpreter_id),
          }))
          .sort(
            (left, right) =>
              Number(left.declined) - Number(right.declined) ||
              Number(left.is_busy) - Number(right.is_busy) ||
              right.score - left.score ||
              left.interpreter_name.localeCompare(right.interpreter_name),
          );
        setSuggestions({ key, items: merged });
      })
      .catch((reason: unknown) => {
        if (!cancelled) {
          setSuggestions({
            key,
            items: [],
            error: reason instanceof Error ? reason.message : String(reason),
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [selectedDayAppointments, suggestionKey]);

  const conflictTargets = useMemo(() => {
    if (!sheet?.interpreterId || !patientId) return [];
    return selectedDayAppointments;
  }, [patientId, selectedDayAppointments, sheet?.interpreterId]);
  const conflictKey = sheet?.interpreterId
    ? `${sheet.interpreterId}:${conflictTargets.map((item) => item.id).join(",")}`
    : "";
  useEffect(() => {
    if (!sheet?.interpreterId || !patientId || conflictTargets.length === 0) {
      return;
    }
    let cancelled = false;
    const controller = new AbortController();
    const key = conflictKey;
    const interpreterId = sheet.interpreterId;
    Promise.all(
      conflictTargets.map((appointment) =>
        apiFetch<ConflictSummary>(
          buildConflictQuery(
            patientId,
            appointment.id,
            appointment.date,
            appointment.time_start ?? "",
            appointment.time_end ?? "",
            interpreterId,
            "",
            appointment.end_date ?? "",
          ),
          { signal: controller.signal },
        )
          .then((summary) => [appointment.id, conflictHint(summary, conflictItemTitle)] as const)
          .catch(() => [appointment.id, ""] as const),
      ),
    ).then((entries) => {
      if (cancelled) return;
      if (controller.signal.aborted) return;
      setConflicts({
        key,
        hints: Object.fromEntries(entries.filter(([, hint]) => hint)),
      });
    });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [conflictItemTitle, conflictKey, conflictTargets, patientId, sheet?.interpreterId]);

  const sheetInterpreterId = sheet?.interpreterId;
  const sheetInterpreterOptions = useMemo(() => {
    const base = assignableInterpreterOptions(interpreters, sheetInterpreterId);
    if (!sheetInterpreterId || base.some((member) => member.id === sheetInterpreterId)) {
      return base;
    }
    const booked = sheetDay?.appointments.find(
      (appointment) =>
        appointment.interpreter_id === sheetInterpreterId && appointment.interpreter_name,
    );
    if (!booked?.interpreter_id || !booked.interpreter_name) return base;
    return [
      ...base,
      {
        id: booked.interpreter_id,
        name: booked.interpreter_name,
        role: "ceo",
        assignable: false,
      },
    ];
  }, [interpreters, sheetDay, sheetInterpreterId]);

  if (!enabled || noDays) return null;

  const openDay = (day: InterpreterDay) => {
    setSaveError(null);
    setFailures({});
    setConflicts(null);
    setSuggestions(null);
    const booked = day.appointments.find(
      (appointment) =>
        canTakeInterpreter(appointment) &&
        appointment.interpreter_id &&
        appointment.interpreter_response !== "declined",
    );
    setSheet({
      key: day.key,
      date: day.date,
      selected: defaultDaySelection(day),
      interpreterId: booked?.interpreter_id ?? "",
    });
  };

  const clearRefusal = () => {
    setFailures({});
    setSaveError(null);
  };

  const toggle = (appointmentId: string) => {
    clearRefusal();
    setSheet((current) =>
      current
        ? {
            ...current,
            selected: current.selected.includes(appointmentId)
              ? current.selected.filter((id) => id !== appointmentId)
              : [...current.selected, appointmentId],
          }
        : current,
    );
  };

  const chooseInterpreter = (interpreterId: string) => {
    clearRefusal();
    setSheet((current) => (current ? { ...current, interpreterId } : current));
  };

  const save = async (interpreterId: string | null) => {
    if (!sheet || sheet.selected.length === 0 || savingRef.current) return;
    savingRef.current = true;
    setBusy(true);
    setSaveError(null);
    setFailures({});
    await runWithFinally(
      async () => {
        try {
          await apiFetch(`/orders/${orderId}/appointments/assign-interpreter`, {
            method: "POST",
            body: JSON.stringify({ interpreter_id: interpreterId, appointment_ids: sheet.selected }),
          });
          setSheet(null);
          setLocalNonce((value) => value + 1);
          onChanged?.();
        } catch (reason) {
          const body = reason instanceof ApiRequestError ? reason.body : null;
          const listed = batchFailures(body);
          setFailures(
            Object.fromEntries(
              listed.map((item) => [
                item.appointment_id,
                batchFailureMessage(item, lang, formatScheduleConflictError),
              ]),
            ),
          );
          setSaveError(
            listed.length > 0
              ? tx(
                  "Ни один приём не изменён: исправьте отмеченные строки или снимите их.",
                  "Kein Termin geändert: markierte Zeilen korrigieren oder abwählen.",
                )
              : reason instanceof Error
                ? reason.message
                : String(reason),
          );
        }
      },
      () => {
        savingRef.current = false;
        setBusy(false);
      },
    );
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (sheet?.interpreterId) void save(sheet.interpreterId);
  };

  const conflicts =
    conflictKey && conflictState?.key === conflictKey
      ? conflictState.hints
      : EMPTY_CONFLICT_HINTS;
  const suggestionItems =
    suggestions && suggestionKey && suggestions.key === suggestionKey ? suggestions : null;
  const hasAssignedSelected = selectedDayAppointments.some(
    (appointment) => Boolean(appointment.interpreter_id),
  );

  return (
    <div data-testid="order-interpreters-by-day" className="overflow-hidden rounded-xl border border-border bg-card">
      <h3 className="border-b border-border px-3 py-2.5"><SectionHeading icon={Languages}>{tx("Переводчики по дням", "Dolmetscher nach Tagen")}</SectionHeading></h3>
      <div className="@container space-y-3 p-3">
        {error ? <Banner tone="error">{error}</Banner> : null}
        {!error && !appointments ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <LoaderCircle className="size-4 animate-spin" />
            {tx("Загружаем приёмы…", "Termine werden geladen…")}
          </div>
        ) : null}
        {answerError ? <Banner tone="error">{answerError}</Banner> : null}
        {appointments ? (
          <InterpreterDaysTable
            days={days}
            lang={lang}
            locked={locked}
            onAssignDay={openDay}
            onAnswer={canAnswerForInterpreter && !locked ? (id, response) => void answerForInterpreter(id, response) : undefined}
            answerBusy={answerBusy}
          />
        ) : null}
      </div>

      {sheet !== null ? (
        <AppointmentEditorSheet
          icon={Languages}
          open
          onOpenChange={(open) => {
            if (!open && !busy) setSheet(null);
          }}
          allowImplicitDismissal
          title={tx("Назначить переводчика на день", "Dolmetscher für den Tag zuweisen")}
          description={sheet.date ? plannedDayLabel(sheet.date, lang) : undefined}
          maxWidthClassName="sm:max-w-[760px]"
          onSubmit={onSubmit}
          footerError={saveError}
          footer={
            <>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg"
                disabled={busy || sheet.selected.length === 0 || !hasAssignedSelected}
                onClick={() => setConfirmRemove(true)}
              >
                {tx("Снять переводчика", "Dolmetscher entfernen")}
              </Button>
              <Button
                type="submit"
                size="sm"
                className="h-8 gap-1.5 rounded-lg"
                disabled={busy || !sheet.interpreterId || sheet.selected.length === 0}
              >
                {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                {tx("Назначить", "Zuweisen")}
              </Button>
            </>
          }
        >
          {sheetDay ? (
            <div className="space-y-4">
              <Field compact label={tx("Переводчик", "Dolmetscher")}>
                <NativeComboboxSelect
                  value={sheet.interpreterId}
                  onChange={(event) => chooseInterpreter(event.target.value)}
                  className={appointmentSelectControlClassName}
                >
                  <option value="">{tx("Не выбран", "Nicht gewählt")}</option>
                  {sheetInterpreterOptions.map((member) => (
                    <option key={member.id} value={member.id}>
                      {member.name}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>

              <ul className="divide-y divide-border/60 rounded-md border border-border/60">
                {sheetDay.appointments.map((appointment) => {
                  const open = canTakeInterpreter(appointment);
                  const hint = failures[appointment.id] || conflicts[appointment.id];
                  return (
                    <li key={appointment.id} className="flex items-start gap-2 px-3 py-2 text-sm">
                      <input
                        type="checkbox"
                        className="mt-1"
                        aria-label={appointment.title}
                        disabled={!open || busy}
                        checked={selectedAppointmentIds.has(appointment.id)}
                        onChange={() => toggle(appointment.id)}
                      />
                      <div className="min-w-0 flex-1">
                        <div className="font-medium text-foreground">
                          {[plannedTimeLabel(appointment), appointment.title].filter(Boolean).join(" · ")}
                        </div>
                        <div className="text-xs text-muted-foreground">
                          {appointment.interpreter_name
                            ? `${tx("Сейчас", "Jetzt")}: ${appointment.interpreter_name}`
                            : tx("Без переводчика", "Ohne Dolmetscher")}
                        </div>
                      </div>
                      {hint ? (
                        <span
                          data-testid="order-interpreter-row-hint"
                          className={cn(
                            "max-w-[45%] text-xs",
                            failures[appointment.id] ? "text-destructive" : "text-amber-700",
                          )}
                        >
                          {failures[appointment.id]
                            ? hint
                            : `${tx("Конфликт", "Konflikt")}: ${hint}`}
                        </span>
                      ) : null}
                    </li>
                  );
                })}
              </ul>

              <Suspense fallback={null}>
                <InterpreterSuggestionsPanel
                  suggestions={suggestionItems?.items ?? []}
                  selectedInterpreterId={sheet.interpreterId}
                  loading={Boolean(suggestionKey) && !suggestionItems}
                  error={suggestionItems?.error}
                  onSelect={chooseInterpreter}
                />
              </Suspense>
            </div>
          ) : null}
        </AppointmentEditorSheet>
      ) : null}

      {confirmRemove && sheet !== null ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Снять переводчика?", "Dolmetscher entfernen?")}
          message={tx(
            `Переводчик будет снят с отмеченных приёмов (${sheet.selected.length}); он получит уведомление.`,
            `Der Dolmetscher wird von den markierten Terminen (${sheet.selected.length}) entfernt und benachrichtigt.`,
          )}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={tx("Снять", "Entfernen")}
          destructive
          confirmDisabled={busy}
          onCancel={() => setConfirmRemove(false)}
          onConfirm={() => {
            setConfirmRemove(false);
            void save(null);
          }}
        />
      ) : null}
    </div>
  );
}

function conflictHint(
  summary: ConflictSummary,
  titleOf: (item: ConflictSummary["interpreter_conflicts"][number]) => string,
): string {
  const first = summary.interpreter_conflicts?.[0];
  if (!first) return "";
  const time =
    multiDaySpanLabel(first) ??
    [first.time_start?.slice(0, 5), first.time_end?.slice(0, 5)].filter(Boolean).join("–");
  return [titleOf(first), time].filter(Boolean).join(" ");
}

type InterpreterDaysTableProps = {
  days: InterpreterDay[];
  lang: string;
  locked: boolean;
  onAssignDay: (day: InterpreterDay) => void;
  onAnswer?: (appointmentId: string, response: "accepted" | "declined") => void;
  answerBusy?: string;
};

export function InterpreterDaysTable({ days, lang, locked, onAssignDay, onAnswer, answerBusy = "" }: InterpreterDaysTableProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  if (days.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        {tx("В плане ещё нет приёмов.", "Im Plan sind noch keine Termine.")}
      </p>
    );
  }
  return (
    <>
      {days.map((day) => (
        <section key={day.key} data-testid="order-interpreter-day" data-date={day.date ?? ""} className="overflow-hidden rounded-lg border border-border/70">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 bg-muted/20 px-3 py-2">
            <h4 className="flex flex-wrap items-center gap-2 text-xs font-semibold text-foreground">
              {day.date ? <PortalDateChip>{plannedDayLabel(day.date, lang)}</PortalDateChip> : null}
              {day.missingCount > 0 ? (
                <StatusBadge tone="warning" className="h-auto whitespace-normal">
                  {tx(
                    `Без переводчика: ${day.missingCount}`,
                    `Ohne Dolmetscher: ${day.missingCount}`,
                  )}
                </StatusBadge>
              ) : null}
            </h4>
            {!locked && day.assignableIds.length > 0 ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-auto min-h-7 max-w-full gap-1.5 whitespace-normal rounded-lg px-2.5 py-1 text-xs"
                onClick={() => onAssignDay(day)}
              >
                <UserRoundPlus aria-hidden="true" className="size-3.5" />
                {tx("Назначить переводчика на день", "Dolmetscher für den Tag")}
              </Button>
            ) : null}
          </div>
          <ul className="divide-y divide-border/60">
            {day.appointments.map((appointment) => {
              const response = appointment.interpreter_response
                ? RESPONSE_LABELS[appointment.interpreter_response]
                : null;
              const missing = needsInterpreter(appointment);
              const answerable =
                Boolean(onAnswer)
                && appointment.status !== "completed"
                && appointment.status !== "cancelled"
                && Boolean(appointment.interpreter_name)
                && (appointment.interpreter_response == null
                  || appointment.interpreter_response === "pending"
                  || appointment.interpreter_response === "discussion_requested");
              const timeLabel = plannedTimeLabel(appointment);
              return (
                <li
                  key={appointment.id}
                  data-testid="order-interpreter-row"
                  className="grid min-w-0 grid-cols-1 items-start gap-2 px-3 py-2.5 text-sm @min-[600px]:grid-cols-[minmax(0,1fr)_minmax(0,20rem)]"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 break-words">
                    {timeLabel ? <PortalDateChip icon={Clock3}>{timeLabel}</PortalDateChip> : null}
                    <span className="font-medium text-foreground">
                      {appointment.title}
                    </span>
                    {appointment.doctor_name && appointment.doctor_name.trim() !== appointment.title.trim() ? (
                      <span className="text-xs text-muted-foreground">{appointment.doctor_name}</span>
                    ) : null}
                  </div>
                  <div className="flex min-w-0 max-w-full flex-col gap-1.5 text-xs">
                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                    {appointment.interpreter_name ? (
                      <span className="min-w-0 break-words text-foreground">
                        {appointment.interpreter_name}
                      </span>
                    ) : (
                      <span className={missing ? "text-amber-700" : "text-muted-foreground"}>
                        {missing
                          ? tx("Нужен переводчик", "Dolmetscher nötig")
                          : tx("Без переводчика", "Ohne Dolmetscher")}
                      </span>
                    )}
                    {response && appointment.interpreter_name ? (
                      <StatusBadge
                        tone={response.tone}
                        className="h-auto max-w-full shrink whitespace-normal text-left"
                      >
                        {de ? response.de : response.ru}
                      </StatusBadge>
                    ) : null}
                    </div>
                    {answerable ? (
                      <div className="flex flex-wrap items-center gap-2">
                        <Button
                          type="button"
                          size="sm"
                          variant="secondary"
                          className="h-7 gap-1 rounded-lg px-2.5 text-xs bg-emerald-600 text-white hover:bg-emerald-700 focus-visible:ring-emerald-600/30"
                          data-testid="order-interpreter-accept"
                          disabled={Boolean(answerBusy)}
                          onClick={() => onAnswer?.(appointment.id, "accepted")}
                        >
                          {answerBusy === `${appointment.id}:accepted` ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : (
                            <Check aria-hidden="true" className="size-3.5" />
                          )}
                          {tx("Принять", "Zusagen")}
                        </Button>
                        <Button
                          type="button"
                          size="sm"
                          variant="destructive"
                          className="h-7 gap-1 rounded-lg px-2.5 text-xs"
                          data-testid="order-interpreter-decline"
                          disabled={Boolean(answerBusy)}
                          onClick={() => onAnswer?.(appointment.id, "declined")}
                        >
                          {answerBusy === `${appointment.id}:declined` ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : (
                            <X aria-hidden="true" className="size-3.5" />
                          )}
                          {tx("Отклонить", "Ablehnen")}
                        </Button>
                      </div>
                    ) : null}
                    {appointment.interpreter_name && appointment.interpreter_response_comment ? (
                      <InterpreterComment testId="order-interpreter-comment" className="basis-full">
                        {appointment.interpreter_response_comment}
                      </InterpreterComment>
                    ) : null}
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
    </>
  );
}
