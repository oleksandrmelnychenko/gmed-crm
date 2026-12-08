import { SectionHeading } from "@/components/ui/section-heading";
import { type FormEvent, useEffect, useMemo, useRef, useState } from "react";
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
import { InterpreterSuggestionsPanel } from "@/pages/appointments/ui/sections/interpreter-suggestions-panel";
import { InterpreterComment } from "@/pages/appointments/ui/shared/interpreter-comment";
import { AppointmentEditorSheet, Field } from "@/pages/appointments/ui/shared/workspace-primitives";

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

const INTERPRETER_META_TTL_MS = 60_000;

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
  /** Order still locked (lead order etc.): the table is shown, nothing is assigned. */
  locked?: boolean;
  /** Called after a batch was saved, so the planning readiness reloads. */
  onChanged?: () => void;
  /**
   * Whether the block hides itself because the order has no appointment yet;
   * the page then keeps its older interpreter hint in its place.
   */
  onEmptyChange?: (empty: boolean) => void;
};

type DaySheet = {
  key: string;
  date: string | null;
  selected: string[];
  interpreterId: string;
};

/**
 * «Переводчики по дням»: the order's appointments by day with the booked
 * interpreter, and one step to book an interpreter for a whole day (planning
 * stage 5). Only for users who may assign interpreters today.
 */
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
  const [loaded, setLoaded] = useState<{ orderId: string; items: OrderPipelineAppointment[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [interpreters, setInterpreters] = useState<InterpreterOption[]>([]);
  const [sheet, setSheet] = useState<DaySheet | null>(null);
  const { conflictItemTitle, formatScheduleConflictError } = useScheduleWarnings();
  const [busy, setBusy] = useState(false);
  // Set synchronously, so a double click cannot send the batch twice before
  // the disabled button renders.
  const savingRef = useRef(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  // The CEO answers a booking in the interpreter's place (owner 2026-11-28).
  const canAnswerForInterpreter = user?.role === "ceo";
  const [answerBusy, setAnswerBusy] = useState("");
  const [answerError, setAnswerError] = useState<string | null>(null);
  const answerForInterpreter = async (appointmentId: string, response: "accepted" | "declined") => {
    if (answerBusy) return;
    setAnswerBusy(`${appointmentId}:${response}`);
    setAnswerError(null);
    try {
      await apiFetch(`/appointments/${appointmentId}/interpreter-response`, {
        method: "POST",
        body: JSON.stringify({ response }),
      });
      setLocalNonce((value) => value + 1);
      onChanged?.();
    } catch (reason) {
      setAnswerError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setAnswerBusy("");
    }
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
    let cancelled = false;
    setError(null);
    apiFetch<OrderPipeline>(`/orders/${orderId}/pipeline`)
      .then((pipeline) => {
        if (!cancelled) setLoaded({ orderId, items: localizePipelineAppointments(pipeline).appointments });
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [enabled, orderId, reloadNonce, localNonce]);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    apiFetch<InterpreterOption[]>("/appointments/meta/interpreters", {
      cacheTtlMs: INTERPRETER_META_TTL_MS,
    })
      .then((rows) => {
        if (!cancelled) setInterpreters(rows);
      })
      .catch(() => {
        // The suggestions below still offer interpreters.
      });
    return () => {
      cancelled = true;
    };
  }, [enabled]);

  const appointments = useMemo(
    () => (loaded?.orderId === orderId ? loaded.items : null),
    [loaded, orderId],
  );
  const days = useMemo(() => (appointments ? interpreterDays(appointments) : []), [appointments]);
  const noDays = Boolean(appointments) && days.length === 0;
  useEffect(() => {
    onEmptyChange?.(noDays);
  }, [noDays, onEmptyChange]);
  const sheetDay = sheet ? days.find((day) => day.key === sheet.key) ?? null : null;
  const selectedDayAppointments = useMemo(
    () =>
      sheetDay && sheet
        ? sheetDay.appointments.filter((appointment) => sheet.selected.includes(appointment.id))
        : [],
    [sheet, sheetDay],
  );
  const suggestionKey = selectedDayAppointments.map((appointment) => appointment.id).join(",");

  // Ranked interpreters (language, history with the patient) across ALL
  // selected visits of the day so busy status reflects any overlap on the day.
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
        // Who declined any selected visit of the day comes last (QA T2-05).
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

  // Overlaps of the chosen interpreter, shown beside each row of the day.
  const conflictTargets = useMemo(() => {
    if (!sheet?.interpreterId || !patientId) return [];
    return selectedDayAppointments;
  }, [patientId, selectedDayAppointments, sheet?.interpreterId]);
  const conflictKey = sheet?.interpreterId
    ? `${sheet.interpreterId}:${conflictTargets.map((item) => item.id).join(",")}`
    : "";
  useEffect(() => {
    if (!sheet?.interpreterId || !patientId || conflictTargets.length === 0) {
      setConflicts(null);
      return;
    }
    let cancelled = false;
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
            // A visit that ends on a later day is checked over all its days.
            appointment.end_date ?? "",
          ),
        )
          .then((summary) => [appointment.id, conflictHint(summary, conflictItemTitle)] as const)
          .catch(() => [appointment.id, ""] as const),
      ),
    ).then((entries) => {
      if (cancelled) return;
      setConflicts({
        key,
        hints: Object.fromEntries(entries.filter(([, hint]) => hint)),
      });
    });
    return () => {
      cancelled = true;
    };
  }, [conflictItemTitle, conflictKey, conflictTargets, patientId, sheet?.interpreterId]);

  // Nothing to staff yet: the appointment list above already says so.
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

  // A refusal belongs to the interpreter and rows it was sent with: changing
  // either clears it, so an old conflict is not shown for a new choice.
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
    } finally {
      savingRef.current = false;
      setBusy(false);
    }
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (sheet?.interpreterId) void save(sheet.interpreterId);
  };

  // Hints of a previously chosen interpreter or selection are not shown for another one.
  const conflicts =
    conflictKey && conflictState?.key === conflictKey
      ? conflictState.hints
      : {};
  const suggestionItems =
    suggestions && suggestionKey && suggestions.key === suggestionKey ? suggestions : null;
  const hasAssignedSelected = selectedDayAppointments.some(
    (appointment) => Boolean(appointment.interpreter_id),
  );
  const sheetInterpreterOptions = (() => {
    const base = assignableInterpreterOptions(interpreters, sheet?.interpreterId);
    if (!sheet?.interpreterId || base.some((member) => member.id === sheet.interpreterId)) {
      return base;
    }
    const booked = sheetDay?.appointments.find(
      (appointment) =>
        appointment.interpreter_id === sheet.interpreterId && appointment.interpreter_name,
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
  })();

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

      <AppointmentEditorSheet
        icon={Languages}
        open={sheet !== null}
        onOpenChange={(open) => {
          if (!open && !busy) setSheet(null);
        }}
        allowImplicitDismissal
        title={tx("Назначить переводчика на день", "Dolmetscher für den Tag zuweisen")}
        description={sheet?.date ? plannedDayLabel(sheet.date, lang) : undefined}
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
              disabled={busy || !sheet || sheet.selected.length === 0 || !hasAssignedSelected}
              onClick={() => setConfirmRemove(true)}
            >
              {tx("Снять переводчика", "Dolmetscher entfernen")}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 gap-1.5 rounded-lg"
              disabled={busy || !sheet?.interpreterId || sheet.selected.length === 0}
            >
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {tx("Назначить", "Zuweisen")}
            </Button>
          </>
        }
      >
        {sheet && sheetDay ? (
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
                      checked={sheet.selected.includes(appointment.id)}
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

            <InterpreterSuggestionsPanel
              suggestions={suggestionItems?.items ?? []}
              selectedInterpreterId={sheet.interpreterId}
              loading={Boolean(suggestionKey) && !suggestionItems}
              error={suggestionItems?.error}
              onSelect={chooseInterpreter}
            />
          </div>
        ) : null}
      </AppointmentEditorSheet>

      <DirtyDismissConfirmDialog
        open={confirmRemove && sheet !== null}
        title={tx("Снять переводчика?", "Dolmetscher entfernen?")}
        message={tx(
          `Переводчик будет снят с отмеченных приёмов (${sheet?.selected.length ?? 0}); он получит уведомление.`,
          `Der Dolmetscher wird von den markierten Terminen (${sheet?.selected.length ?? 0}) entfernt und benachrichtigt.`,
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
  /**
   * The CEO answers in the interpreter's place (owner 2026-11-28); absent for
   * everybody else.
   */
  onAnswer?: (appointmentId: string, response: "accepted" | "declined") => void;
  /** `<appointment id>:<response>` while an answer is being saved. */
  answerBusy?: string;
};

/** The day table itself, without data loading (rendered by tests as is). */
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
                  {/* Who and the answer in one line, the CEO's buttons under it,
                      then the interpreter's words (owner 2026-11-28). */}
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
                    {/* The interpreter's question or reason, in full (owner 2026-11-28). */}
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
