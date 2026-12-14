import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { CONFIRMED_DISMISS_REASON } from "@/components/ui/dismissal-guard";
import { tokens } from "@/components/ui-shell";
import { cn } from "@/lib/utils";
import {
  appointmentSelectControlClassName,
  appointmentTextareaControlClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import {
  blankChecklistForm,
  blankReminderForm,
} from "@/pages/appointments/model/form-factories";
import type {
  AppointmentStatus,
  ChecklistFormState,
  ReminderFormState,
  TaskFormState,
} from "@/pages/appointments/model/types";
import type { AppointmentEditorSheetOpenChangeDetails } from "@/pages/appointments/ui/shared/workspace-primitives";

export const selectClassName = appointmentSelectControlClassName;
export const textareaClassName = appointmentTextareaControlClassName;

const APPOINTMENT_STATUS_RANK: Partial<Record<AppointmentStatus, number>> = {
  planned: 0,
  confirmed: 1,
  in_progress: 2,
  completed: 3,
};

export function canTransitionAppointmentStatus(
  current: AppointmentStatus,
  target: AppointmentStatus,
) {
  if (current === target) return true;
  if (current === "completed" || current === "cancelled") return false;
  if (target === "cancelled") return true;
  const currentRank = APPOINTMENT_STATUS_RANK[current];
  const targetRank = APPOINTMENT_STATUS_RANK[target];
  return (
    currentRank !== undefined &&
    targetRank !== undefined &&
    targetRank >= currentRank
  );
}

export function withEllipsis(value: string | null | undefined) {
  const normalized = String(value ?? "").trim();
  if (!normalized) return "";
  return /[.…]$/u.test(normalized) ? normalized : `${normalized}…`;
}

export function hasChecklistFormChanges(form: ChecklistFormState) {
  const initial = blankChecklistForm();
  return form.phase !== initial.phase || form.itemText !== initial.itemText;
}

export function hasReminderFormChanges(form: ReminderFormState) {
  const initial = blankReminderForm();
  return (
    form.userId !== initial.userId ||
    form.remindAt !== initial.remindAt ||
    form.title !== initial.title ||
    form.description !== initial.description
  );
}

export function hasTaskFormChanges(form: TaskFormState, initial: TaskFormState) {
  return (
    form.title !== initial.title ||
    form.description !== initial.description ||
    form.assignedTo !== initial.assignedTo ||
    form.dueDate !== initial.dueDate ||
    form.priority !== initial.priority
  );
}

export function isConfirmedDismiss(
  eventDetails?: AppointmentEditorSheetOpenChangeDetails,
) {
  return (
    (eventDetails as { reason?: string } | undefined)?.reason ===
    CONFIRMED_DISMISS_REASON
  );
}

export function WorkflowSheetBody({ children }: { children: ReactNode }) {
  return <div className="space-y-4 rounded-xl">{children}</div>;
}

export function WorkflowSheetSection({
  icon,
  title,
  children,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3 className="inline-flex items-center gap-2 text-[13px] font-semibold tracking-tight text-foreground">
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </h3>
      {children}
    </section>
  );
}

export function WorkflowEmptyState({
  title,
  description,
}: {
  title: ReactNode;
  description?: ReactNode;
}) {
  return (
    <div className={cn("rounded-xl px-6 py-10 text-center", tokens.surface.dashed)}>
      <h3 className="text-base font-semibold text-foreground">{title}</h3>
      {description ? (
        <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">
          {description}
        </p>
      ) : null}
    </div>
  );
}
