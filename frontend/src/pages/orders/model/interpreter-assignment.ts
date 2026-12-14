import type { OrderPipelineAppointment } from "./order-pipeline";
import type { OrderPlanningPreparation } from "./types";

export type InterpreterAssignmentState =
  | "not_required"
  | "unassigned"
  | "awaiting_acceptance"
  | "accepted";

export type InterpreterAssignmentCounters = Pick<
  OrderPlanningPreparation,
  | "interpreter_required"
  | "interpreter_assigned"
  | "interpreter_confirmed"
  | "interpreter_missing"
  | "interpreter_unconfirmed"
> &
  Partial<Pick<OrderPlanningPreparation, "interpreter_needed">>;

export function interpreterAssignmentState(
  planning: InterpreterAssignmentCounters,
): InterpreterAssignmentState {
  if (!planning.interpreter_required) return "not_required";
  if (
    planning.interpreter_needed === 0 &&
    (planning.interpreter_missing ?? 0) === 0 &&
    (planning.interpreter_unconfirmed ?? 0) === 0
  ) {
    return planning.interpreter_assigned > 0 ? "accepted" : "not_required";
  }
  if (planning.interpreter_assigned <= 0 || (planning.interpreter_missing ?? 0) > 0) {
    return "unassigned";
  }
  if (typeof planning.interpreter_unconfirmed === "number") {
    return planning.interpreter_unconfirmed === 0 ? "accepted" : "awaiting_acceptance";
  }
  return planning.interpreter_confirmed >= planning.interpreter_assigned
    ? "accepted"
    : "awaiting_acceptance";
}

export function interpreterPlanningSummary(
  planning: InterpreterAssignmentCounters &
    Pick<OrderPlanningPreparation, "interpreter_needed">,
  text: (key: string, values?: Record<string, string | number>) => string,
): string {
  const needed = planning.interpreter_needed;
  if (typeof needed !== "number" || needed <= 0) {
    return text("orders_planning_interpreter_summary", {
      assigned: planning.interpreter_assigned,
      confirmed: planning.interpreter_confirmed,
    });
  }
  const missing = Math.max(0, planning.interpreter_missing ?? 0);
  const unconfirmed = Math.max(0, planning.interpreter_unconfirmed ?? 0);
  const covered = Math.max(0, needed - missing);
  return text("orders_planning_interpreter_of_summary", {
    assigned: covered,
    needed,
    confirmed: Math.max(0, covered - unconfirmed),
  });
}

export function interpreterPlanningLine(
  planning: InterpreterAssignmentCounters &
    Pick<OrderPlanningPreparation, "interpreter_needed">,
  text: (key: string, values?: Record<string, string | number>) => string,
): string {
  if (planning.interpreter_required) return interpreterPlanningSummary(planning, text);
  if (planning.interpreter_assigned > 0) {
    return text("orders_planning_interpreter_summary", {
      assigned: planning.interpreter_assigned,
      confirmed: planning.interpreter_confirmed,
    });
  }
  return text("orders_nicht_erforderlich");
}

export function interpreterAppointmentToReview(
  appointments: readonly OrderPipelineAppointment[],
): OrderPipelineAppointment | null {
  const assigned = appointments.filter(
    (appointment) => appointment.status !== "cancelled" && Boolean(appointment.interpreter_name),
  );
  return (
    assigned.find((appointment) => appointment.interpreter_response !== "accepted") ??
    assigned[0] ??
    null
  );
}

export function appointmentWorkflowHref(appointmentId: string, patientId?: string | null) {
  const params = new URLSearchParams();
  if (patientId) params.set("patient", patientId);
  params.set("appointment", appointmentId);
  params.set("detailTab", "workflow");
  return `/appointments?${params.toString()}`;
}
