import type { OrderPipelineAppointment } from "./order-pipeline";
import { groupAppointmentsByDay, type PlannedAppointmentGroup } from "./order-planned-appointments";

export function canTakeInterpreter(appointment: OrderPipelineAppointment) {
  return appointment.status !== "completed" && appointment.status !== "cancelled";
}

export function needsInterpreter(appointment: OrderPipelineAppointment) {
  if (
    appointment.appointment_type !== "medical"
    || !canTakeInterpreter(appointment)
    || appointment.interpreter_needed === false
  ) {
    return false;
  }
  return !appointment.interpreter_name || appointment.interpreter_response === "declined";
}

export type InterpreterDay = PlannedAppointmentGroup & {
  assignableIds: string[];
  missingCount: number;
};

export function interpreterDays(
  appointments: readonly OrderPipelineAppointment[],
): InterpreterDay[] {
  return groupAppointmentsByDay(appointments).map((group) => ({
    ...group,
    assignableIds: group.appointments.filter(canTakeInterpreter).map((item) => item.id),
    missingCount: group.appointments.filter(needsInterpreter).length,
  }));
}

export function defaultDaySelection(day: InterpreterDay): string[] {
  const open = day.appointments.filter(canTakeInterpreter);
  const uncovered = open.filter(
    (item) =>
      item.interpreter_needed !== false
      && (!item.interpreter_name || item.interpreter_response === "declined"),
  );
  return (uncovered.length > 0 ? uncovered : open).map((item) => item.id);
}

export type BatchFailure = {
  appointment_id: string;
  code?: string;
  message?: string;
  conflicts?: unknown;
};

const BATCH_FAILURE_TEXT: Record<string, { ru: string; de: string }> = {
  not_in_order: {
    ru: "Приём не относится к этому заказу.",
    de: "Der Termin gehört nicht zu diesem Auftrag.",
  },
  appointment_closed: {
    ru: "Приём завершён или отменён: переводчика не изменить.",
    de: "Der Termin ist abgeschlossen oder abgesagt: Dolmetscher nicht änderbar.",
  },
  interpreter_report_exists: {
    ru: "Переводчик уже сдал отчёт: измените приём в самом приёме.",
    de: "Der Dolmetscher hat bereits berichtet: im Termin selbst ändern.",
  },
  forbidden: {
    ru: "Нет прав изменить этот приём.",
    de: "Keine Berechtigung für diesen Termin.",
  },
  ceo_interpreter_self_only: {
    ru: "CEO записывает себя переводчиком только сам.",
    de: "Der CEO trägt sich nur selbst als Dolmetscher ein.",
  },
};

export function batchFailureMessage(
  failure: BatchFailure,
  lang: string,
  formatConflict: (error: unknown, fallback: string) => string,
): string {
  const de = lang === "de";
  if (failure.code === "schedule_conflict") {
    const error = Object.assign(new Error(failure.message ?? "Appointment conflict"), {
      status: 409,
      body: failure,
    });
    return formatConflict(
      error,
      de ? "Zeitkonflikt mit einem anderen Termin." : "Конфликт по времени с другим приёмом.",
    );
  }
  const known = failure.code ? BATCH_FAILURE_TEXT[failure.code] : undefined;
  if (known) return de ? known.de : known.ru;
  return failure.message ?? failure.code ?? "";
}

export function batchFailures(body: unknown): BatchFailure[] {
  if (!body || typeof body !== "object") return [];
  const failures = (body as { failures?: unknown }).failures;
  if (!Array.isArray(failures)) return [];
  return failures.filter(
    (item): item is BatchFailure =>
      !!item && typeof item === "object" && typeof (item as BatchFailure).appointment_id === "string",
  );
}
