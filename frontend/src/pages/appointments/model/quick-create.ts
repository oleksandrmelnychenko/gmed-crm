import { formatAppDate } from "@/lib/app-time-zone";

import { isMultiDayAppointment, multiDayAppointmentLabel } from "./appointment-span";
import { isMaskedAppointment } from "./selectors";
import type { ConflictSummary } from "./types";

export function namedConflictLines(conflicts: ConflictSummary | null | undefined, lang: string): string[] {
  if (!conflicts?.has_conflicts) return [];
  const de = lang === "de";
  type Item = ConflictSummary["patient_conflicts"][number];
  const describe = (item: Item) => {
    const time = isMultiDayAppointment(item)
      ? multiDayAppointmentLabel(item, (day) => formatAppDate(day) || day)
      : item.time_start
        ? `${item.time_start.slice(0, 5)}${item.time_end ? `–${item.time_end.slice(0, 5)}` : ""}`
        : "";
    const who = item.doctor_name || item.provider_name;
    return [time, isMaskedAppointment(item) ? "" : item.title, who ? `(${who})` : ""].filter(Boolean).join(" ");
  };
  return [
    ...(conflicts.patient_conflicts ?? []).map((item) =>
      `${de ? "Patient schon gebucht" : "пациент уже записан"}: ${describe(item)}`,
    ),
    ...(conflicts.doctor_conflicts ?? []).map((item) =>
      `${de ? "Arzt belegt" : "врач занят"}: ${describe(item)}`,
    ),
    ...(conflicts.interpreter_conflicts ?? []).map((item) =>
      `${de ? "Dolmetscher belegt" : "переводчик занят"}: ${describe(item)}`,
    ),
  ];
}

export const QUICK_DURATIONS = [30, 45, 60, 90, 120] as const;

const DEFAULT_MINUTES = 60;

function toMinutes(value: string): number | null {
  const match = /^(\d{1,2}):(\d{2})/.exec(value);
  if (!match) return null;
  return Number(match[1]) * 60 + Number(match[2]);
}

export function quickCreateDuration(timeStart: string, timeEnd: string): number {
  const start = toMinutes(timeStart);
  const end = toMinutes(timeEnd);
  if (start === null || end === null || end <= start) return DEFAULT_MINUTES;
  return end - start;
}

export function quickCreateEnd(timeStart: string, minutes: number): string {
  const start = toMinutes(timeStart) ?? 0;
  const end = Math.min(start + minutes, 23 * 60 + 59);
  return `${String(Math.floor(end / 60)).padStart(2, "0")}:${String(end % 60).padStart(2, "0")}`;
}

const POPOVER_WIDTH = 320;
const POPOVER_HEIGHT = 520;
const MARGIN = 8;

export function quickCreatePopoverPosition(
  anchor: { x: number; y: number },
  viewport: { width: number; height: number },
): { left: number; top: number } {
  const fitsRight = anchor.x + MARGIN + POPOVER_WIDTH <= viewport.width - MARGIN;
  const left = fitsRight ? anchor.x + MARGIN : anchor.x - MARGIN - POPOVER_WIDTH;
  const top = Math.min(anchor.y, viewport.height - POPOVER_HEIGHT - MARGIN);
  return {
    left: Math.max(MARGIN, Math.min(left, viewport.width - POPOVER_WIDTH - MARGIN)),
    top: Math.max(MARGIN, top),
  };
}
