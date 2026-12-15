import { useEffect, useState } from "react";

import { appWallClockToInstant, parseDateKey } from "@/lib/app-time-zone";

import type { AppointmentVideoCallSummary } from "./api";
import { videoCallTexts, type VideoCallLang } from "./texts";

/** Online appointment calls open 15 minutes before start and stay joinable until 60 minutes after end. */
export const APPOINTMENT_CALL_OPEN_BEFORE_MS = 15 * 60_000;
export const APPOINTMENT_CALL_CLOSE_AFTER_MS = 60 * 60_000;

const TIME_RE = /^(\d{2}):(\d{2})(?::(\d{2}))?$/;

function parseTimeParts(
  value: string | null | undefined,
): { hour: number; minute: number; second: number } | null {
  const match = value ? TIME_RE.exec(value.trim()) : null;
  if (!match) return null;
  const hour = Number(match[1]);
  const minute = Number(match[2]);
  const second = match[3] ? Number(match[3]) : 0;
  if (hour > 23 || minute > 59 || second > 59) return null;
  return { hour, minute, second };
}

/** Whether an appointment form configuration allows toggling «Онлайн». */
export function isOnlineAppointmentAllowed(input: {
  appointmentType: string;
  allDay?: boolean;
  timeStart?: string | null;
  timeEnd?: string | null;
}): boolean {
  return (
    input.appointmentType !== "internal" &&
    !input.allDay &&
    Boolean(input.timeStart?.trim()) &&
    Boolean(input.timeEnd?.trim())
  );
}

/** Computes the Berlin joinable window `[start - 15 min, end + 60 min]` in UTC epoch ms. */
export function appointmentCallWindow(appointment: {
  date?: string | null;
  end_date?: string | null;
  time_start?: string | null;
  time_end?: string | null;
  all_day?: boolean;
}): { opensAt: number; closesAt: number } | null {
  if (appointment.all_day) return null;
  const startDay = parseDateKey(appointment.date?.slice(0, 10));
  const endDay = parseDateKey((appointment.end_date || appointment.date)?.slice(0, 10));
  const startTime = parseTimeParts(appointment.time_start);
  const endTime = parseTimeParts(appointment.time_end);
  if (!startDay || !endDay || !startTime || !endTime) return null;
  const startInstant = appWallClockToInstant(
    startDay.year,
    startDay.month,
    startDay.day,
    startTime.hour,
    startTime.minute,
    startTime.second,
  ).getTime();
  const endInstant = appWallClockToInstant(
    endDay.year,
    endDay.month,
    endDay.day,
    endTime.hour,
    endTime.minute,
    endTime.second,
  ).getTime();
  if (endInstant <= startInstant) return null;
  return {
    opensAt: startInstant - APPOINTMENT_CALL_OPEN_BEFORE_MS,
    closesAt: endInstant + APPOINTMENT_CALL_CLOSE_AFTER_MS,
  };
}

/** Whether `nowMs` falls inside an online, non-cancelled appointment's joinable Berlin window. */
export function isWithinAppointmentCallWindow(
  appointment: {
    date?: string | null;
    end_date?: string | null;
    time_start?: string | null;
    time_end?: string | null;
    all_day?: boolean;
    is_online?: boolean;
    status?: string;
  },
  nowMs: number = Date.now(),
): boolean {
  if (!appointment.is_online || appointment.status === "cancelled") return false;
  const window = appointmentCallWindow(appointment);
  if (!window) return false;
  return nowMs >= window.opensAt && nowMs <= window.closesAt;
}

/** Re-renders online appointment views every 30s so join buttons appear/disappear on time. */
export function useAppointmentWindowTick(active: boolean): number {
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return undefined;
    const handle = window.setInterval(() => setNowMs(Date.now()), 30_000);
    return () => window.clearInterval(handle);
  }, [active]);
  return nowMs;
}

/** Formats duration seconds as `mm:ss` (or `h:mm:ss` when >= 1 hour). */
export function formatVideoCallDurationSeconds(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const mm = String(minutes).padStart(2, "0");
  const ss = String(secs).padStart(2, "0");
  return hours > 0 ? `${hours}:${mm}:${ss}` : `${mm}:${ss}`;
}

const CALL_RUNNING: Record<VideoCallLang, string> = {
  ru: "Видеозвонок идёт",
  de: "Videoanruf läuft",
  en: "Video call in progress",
  es: "Videollamada en curso",
};

const END_REASON_LABELS: Record<VideoCallLang, Record<string, string>> = {
  ru: {
    completed: "завершён",
    ended_by_staff: "завершён",
    missed: "пропущен",
    declined: "отклонён",
    staff_left: "сотрудник вышел",
    timeout: "завершён по тайм-ауту",
    appointment_changed: "приём изменён",
  },
  de: {
    completed: "beendet",
    ended_by_staff: "beendet",
    missed: "verpasst",
    declined: "abgelehnt",
    staff_left: "GMED hat verlassen",
    timeout: "Zeitlimit erreicht",
    appointment_changed: "Termin geändert",
  },
  en: {
    completed: "ended",
    ended_by_staff: "ended",
    missed: "missed",
    declined: "declined",
    staff_left: "GMED left",
    timeout: "timed out",
    appointment_changed: "appointment changed",
  },
  es: {
    completed: "finalizada",
    ended_by_staff: "finalizada",
    missed: "perdida",
    declined: "rechazada",
    staff_left: "GMED salió",
    timeout: "tiempo agotado",
    appointment_changed: "cita modificada",
  },
};

/** Concise one-line summary of the latest video call attached to an appointment. */
export function formatAppointmentVideoCallSummary(
  summary: AppointmentVideoCallSummary,
  lang: VideoCallLang,
): string {
  if (summary.state === "ringing" || summary.state === "active") {
    return CALL_RUNNING[lang] ?? CALL_RUNNING.de;
  }
  const labels = END_REASON_LABELS[lang] ?? END_REASON_LABELS.de;
  const status = (summary.end_reason && labels[summary.end_reason]) || labels.completed;
  const parts = [`${videoCallTexts(lang).call}: ${status}`];
  if (typeof summary.duration_seconds === "number" && Number.isFinite(summary.duration_seconds) && summary.duration_seconds > 0) {
    parts.push(formatVideoCallDurationSeconds(summary.duration_seconds));
  }
  return parts.join(" · ");
}
