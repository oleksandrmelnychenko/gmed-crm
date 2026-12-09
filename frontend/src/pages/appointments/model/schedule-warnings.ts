import { appointmentActionErrorMessage } from "@/pages/appointments/model/error-message";
import { appointmentText } from "@/pages/appointments/model/labels";
import { formatAppointmentSlotLabel } from "@/pages/appointments/model/runtime-formatters";
import type {
  AppointmentListItem,
  ConflictSummary,
  LocalScheduleWarning,
  LocalScheduleWarningScope,
} from "@/pages/appointments/model/types";
import { useLanguageBound } from "@/lib/i18n";

type ScheduleWarningPayload = {
  appointmentId?: string;
  date: string;
  timeStart: string;
  timeEnd: string;
  /** The visit's last day when it ends on a later day than `date`. */
  endDate?: string | null;
  ownerUserId?: string | null;
  providerId?: string | null;
  doctorId?: string | null;
  additionalDoctorIds?: readonly string[];
};

function slotWindow(
  date: string,
  timeStart: string | null,
  timeEnd: string | null,
  endDate?: string | null,
) {
  if (!date) return null;
  if (Boolean(timeStart) !== Boolean(timeEnd)) return null;
  // Naive Berlin wall times compared with each other: read them on a UTC
  // time line so the browser zone and its DST changes play no part.
  const start = new Date(`${date}T${timeStart || "00:00"}:00Z`);
  // A visit over several days ends on its last day; without times it takes
  // every one of its days in full.
  const lastDay = endDate && endDate > date ? endDate : date;
  const end = new Date(`${lastDay}T${timeEnd || "00:00"}:00Z`);
  if (!timeEnd) {
    end.setUTCDate(end.getUTCDate() + 1);
  }
  if (Number.isNaN(start.getTime()) || Number.isNaN(end.getTime())) return null;
  return {
    startMs: start.getTime(),
    endMs: Math.max(end.getTime(), start.getTime() + 60_000),
  };
}

function overlaps(
  left: { startMs: number; endMs: number } | null,
  right: { startMs: number; endMs: number } | null,
) {
  if (!left || !right) return false;
  return left.startMs < right.endMs && right.startMs < left.endMs;
}

export function buildLocalScheduleWarnings(
  items: AppointmentListItem[],
  payload: ScheduleWarningPayload,
  tr?: Record<string, string>,
): LocalScheduleWarning[] {
  if (!payload.date) return [];

  const targetWindow = slotWindow(
    payload.date,
    payload.timeStart || null,
    payload.timeEnd || null,
    payload.endDate,
  );

  const scopes: Array<{
    scope: LocalScheduleWarningScope;
    label: string;
    match: (item: AppointmentListItem) => boolean;
  }> = [
    {
      scope: "owner",
      label: tr?.patients_assign_owner ?? appointmentText("appointments_schedule_scope_owner"),
      match: (item) =>
        Boolean(payload.ownerUserId) &&
        item.owner_user_id === payload.ownerUserId,
    },
    {
      scope: "doctor",
      label: tr?.common_doctor ?? appointmentText("appointments_schedule_scope_doctor"),
      match: (item) => {
        const targetIds = new Set(
          [payload.doctorId ?? "", ...(payload.additionalDoctorIds ?? [])].filter(Boolean),
        );
        if (targetIds.size === 0) return false;
        if (item.doctor_id && targetIds.has(item.doctor_id)) return true;
        return (item.additional_doctors ?? []).some((extra) =>
          targetIds.has(extra.doctor_id),
        );
      },
    },
    {
      scope: "clinic",
      label: tr?.common_provider ?? appointmentText("appointments_schedule_scope_clinic"),
      match: (item) =>
        Boolean(payload.providerId) && item.provider_id === payload.providerId,
    },
  ];

  const warnings: LocalScheduleWarning[] = [];
  for (const scope of scopes) {
    const scopeItems = items.filter((item) => {
        if (item.id === payload.appointmentId || item.status === "cancelled") {
          return false;
        }
        if (!scope.match(item)) return false;
        return overlaps(
          slotWindow(item.date, item.time_start, item.time_end, item.end_date),
          targetWindow,
        );
      });
    if (scopeItems.length > 0) {
      warnings.push({
        scope: scope.scope,
        label: scope.label,
        items: scopeItems,
      });
    }
  }
  return warnings;
}

export function buildScheduleNotice(
  conflicts: ConflictSummary | null | undefined,
  warnings: LocalScheduleWarning[],
) {
  const parts: string[] = [];
  if (conflicts?.patient_conflict_count) {
    parts.push(
      appointmentText("appointments_patient_overlap_count", {
        count: conflicts.patient_conflict_count,
      }),
    );
  }
  if (conflicts?.interpreter_conflict_count) {
    parts.push(
      appointmentText("appointments_interpreter_overlap_count", {
        count: conflicts.interpreter_conflict_count,
      }),
    );
  }
  if (conflicts?.doctor_conflict_count) {
    parts.push(
      appointmentText("appointments_scope_overlap_count", {
        count: conflicts.doctor_conflict_count,
        scope: appointmentText("appointments_doctor").toLowerCase(),
      }),
    );
  }
  for (const warning of warnings) {
    const itemCount = warning.items.length;
    parts.push(
      appointmentText("appointments_scope_overlap_count", {
        count: itemCount,
        scope: warning.label.toLowerCase(),
      }),
    );
  }
  return parts.length
    ? appointmentText("appointments_scheduling_warning", {
        parts: parts.join(", "),
      })
    : "";
}

/**
 * The title of an overlapping appointment. A booking the user may not see
 * comes back redacted (no id, English placeholder title); it is named in the
 * UI language instead.
 */
export function conflictItemTitle(item: {
  id?: string | null;
  title?: string | null;
  is_redacted?: boolean | null;
}) {
  if (!item.id || item.is_redacted === true || !item.title?.trim()) {
    return appointmentText("appointments_conflict_resource_unavailable");
  }
  return item.title;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isConflictItem(value: unknown): value is ConflictSummary["patient_conflicts"][number] {
  if (!isRecord(value)) return false;
  return (
    typeof value.id === "string" &&
    typeof value.title === "string" &&
    typeof value.date === "string" &&
    (typeof value.time_start === "string" || value.time_start === null) &&
    (typeof value.time_end === "string" || value.time_end === null)
  );
}

function conflictItemArray(value: unknown) {
  return Array.isArray(value) ? value.filter(isConflictItem) : [];
}

function conflictCount(value: unknown, fallback: number) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function conflictSummaryFromUnknown(value: unknown): ConflictSummary | null {
  if (!isRecord(value)) return null;
  const patientConflicts = conflictItemArray(value.patient_conflicts);
  const interpreterConflicts = conflictItemArray(value.interpreter_conflicts);
  const doctorConflicts = conflictItemArray(value.doctor_conflicts);
  const patientCount = conflictCount(
    value.patient_conflict_count,
    patientConflicts.length,
  );
  const interpreterCount = conflictCount(
    value.interpreter_conflict_count,
    interpreterConflicts.length,
  );
  const doctorCount = conflictCount(
    value.doctor_conflict_count,
    doctorConflicts.length,
  );
  const hasConflicts =
    value.has_conflicts === true ||
    patientCount > 0 ||
    interpreterCount > 0 ||
    doctorCount > 0;

  if (!hasConflicts) return null;

  return {
    patient_conflict_count: patientCount,
    interpreter_conflict_count: interpreterCount,
    doctor_conflict_count: doctorCount,
    has_conflicts: true,
    patient_conflicts: patientConflicts,
    interpreter_conflicts: interpreterConflicts,
    doctor_conflicts: doctorConflicts,
  };
}

function conflictSummaryFromError(error: unknown) {
  if (!isRecord(error) || !isRecord(error.body)) return null;
  return conflictSummaryFromUnknown(error.body.conflicts);
}

type ScopedConflictItem = ConflictSummary["patient_conflicts"][number] & {
  scopes: string[];
};

function scopedConflictItems(conflicts: ConflictSummary) {
  const byId = new Map<string, ScopedConflictItem>();
  const add = (
    item: ConflictSummary["patient_conflicts"][number],
    scope: string,
  ) => {
    const existing = byId.get(item.id);
    if (existing) {
      if (!existing.scopes.includes(scope)) existing.scopes.push(scope);
      return;
    }
    byId.set(item.id, { ...item, scopes: [scope] });
  };

  for (const item of conflicts.patient_conflicts) {
    add(item, appointmentText("appointments_patient"));
  }
  for (const item of conflicts.interpreter_conflicts) {
    add(item, appointmentText("appointments_interpreter"));
  }
  for (const item of conflicts.doctor_conflicts ?? []) {
    add(item, appointmentText("appointments_doctor"));
  }

  return [...byId.values()];
}

function formatConflictDetail(item: ScopedConflictItem) {
  const patient = [item.patient_pid, item.patient_name].filter(Boolean).join(" · ");
  return [
    item.scopes.join("/"),
    item.title,
    formatAppointmentSlotLabel(item),
    patient,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function formatScheduleConflictError(error: unknown, fallback: string) {
  if (
    isRecord(error) &&
    isRecord(error.body) &&
    error.body.retryable === true
  ) {
    return appointmentText("appointments_schedule_retry");
  }

  const conflicts = conflictSummaryFromError(error);
  if (conflicts) {
    const details = scopedConflictItems(conflicts)
      .slice(0, 3)
      .map(formatConflictDetail)
      .join("; ");
    if (details) {
      return appointmentText("appointments_schedule_conflict_error", {
        details,
      });
    }
  }

  const message = error instanceof Error ? error.message : "";
  const lowered = message.toLowerCase();
  if (lowered.includes("appointment conflict")) {
    // Conflicts without structured details (e.g. the DB exclusion-constraint
    // fallback) still name the scope — surface a typed message instead of a
    // fully generic one.
    if (lowered.includes("interpreter")) {
      return appointmentText("appointments_schedule_conflict_interpreter");
    }
    if (lowered.includes("doctor")) {
      return appointmentText("appointments_schedule_conflict_doctor");
    }
    if (lowered.includes("patient")) {
      return appointmentText("appointments_schedule_conflict_patient");
    }
    return appointmentText("appointments_schedule_conflict_generic");
  }
  return appointmentActionErrorMessage(error, fallback);
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useScheduleWarnings()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const SCHEDULE_WARNING_LANGUAGE_HELPERS = {
  buildLocalScheduleWarnings,
  buildScheduleNotice,
  conflictItemTitle,
  formatScheduleConflictError,
};

export function useScheduleWarnings() {
  return useLanguageBound(SCHEDULE_WARNING_LANGUAGE_HELPERS);
}
