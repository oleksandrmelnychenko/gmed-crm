import { appointmentText } from "@/pages/appointments/model/labels";
import { useLanguageBound } from "@/lib/i18n";

export type ClosureReason =
  | "appointment_cancelled"
  | "interpreter_unbooked"
  | "concierge_workflow_closed";

const CLOSURE_REASON_KEYS: Record<ClosureReason, string> = {
  appointment_cancelled: "appointments_closed_reason_appointment_cancelled",
  interpreter_unbooked: "appointments_closed_reason_interpreter_unbooked",
  concierge_workflow_closed: "appointments_closed_reason_concierge_workflow_closed",
};

type Closable = { is_completed: boolean; closed_reason?: string | null };

export function isClosedWithoutCompletion(item: Closable): boolean {
  return item.is_completed && Boolean(item.closed_reason);
}

export function isActuallyCompleted(item: Closable): boolean {
  return item.is_completed && !item.closed_reason;
}

export function closedWithoutCompletionLabel(item: Closable): string | null {
  if (!isClosedWithoutCompletion(item)) return null;
  const reasonKey = CLOSURE_REASON_KEYS[item.closed_reason as ClosureReason];
  const label = appointmentText("appointments_closed_without_completion");
  return reasonKey ? `${label} (${appointmentText(reasonKey)})` : label;
}

export const CLOSED_WITHOUT_COMPLETION_BADGE_CLASS =
  "inline-flex rounded-full border border-slate-200 bg-slate-50 px-2 py-0.5 font-mono text-[10px] font-medium text-slate-600";

export const CLOSURE_LANGUAGE_HELPERS = {
  closedWithoutCompletionLabel,
};

export function useClosureLabels() {
  return useLanguageBound(CLOSURE_LANGUAGE_HELPERS);
}
