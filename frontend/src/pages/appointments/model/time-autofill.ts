import { useState } from "react";

import { normalizeAppointmentEndDate } from "./appointment-span";

export const DEFAULT_APPOINTMENT_DURATION_MINUTES = 60;

const MINUTES_PER_DAY = 24 * 60;
const LAST_MINUTE_OF_DAY = MINUTES_PER_DAY - 1;
const HH_MM = /^(\d{2}):(\d{2})/;

export type AppointmentTimePair = {
  timeStart: string;
  timeEnd: string;
  date?: string;
  endDate?: string;
};

function endsOnLaterDay(pair: AppointmentTimePair): boolean {
  return Boolean(normalizeAppointmentEndDate(pair.date, pair.endDate));
}

export type AppointmentEndAutofillState = {
  endManual: boolean;
  durationMinutes: number | null;
  endCapped: boolean;
  lastEnd: string | null;
};

export const INITIAL_APPOINTMENT_END_AUTOFILL: AppointmentEndAutofillState = {
  endManual: false,
  durationMinutes: null,
  endCapped: false,
  lastEnd: null,
};

export type AppointmentTimeChange = AppointmentTimePair & {
  state: AppointmentEndAutofillState;
};

export function appointmentTimeToMinutes(value: string | null | undefined): number | null {
  const match = HH_MM.exec(value ?? "");
  if (!match) return null;
  const hours = Number(match[1]);
  const minutes = Number(match[2]);
  if (hours > 23 || minutes > 59) return null;
  return hours * 60 + minutes;
}

function minutesToAppointmentTime(total: number): string {
  const hours = Math.floor(total / 60);
  const minutes = total % 60;
  return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}`;
}

export function addAppointmentDuration(
  timeStart: string,
  durationMinutes: number,
): { timeEnd: string; capped: boolean } | null {
  const start = appointmentTimeToMinutes(timeStart);
  if (start === null) return null;
  const end = start + Math.max(1, Math.round(durationMinutes));
  if (end > LAST_MINUTE_OF_DAY) {
    return { timeEnd: minutesToAppointmentTime(LAST_MINUTE_OF_DAY), capped: true };
  }
  return { timeEnd: minutesToAppointmentTime(end), capped: false };
}

function pairDurationMinutes(timeStart: string, timeEnd: string): number | null {
  const start = appointmentTimeToMinutes(timeStart);
  const end = appointmentTimeToMinutes(timeEnd);
  if (start === null || end === null || end <= start) return null;
  return end - start;
}

function currentState(
  state: AppointmentEndAutofillState,
  timeEnd: string,
): AppointmentEndAutofillState {
  return state.lastEnd === timeEnd ? state : INITIAL_APPOINTMENT_END_AUTOFILL;
}

export function applyAppointmentStartChange(
  pair: AppointmentTimePair,
  state: AppointmentEndAutofillState,
  nextStart: string,
  defaultDurationMinutes = DEFAULT_APPOINTMENT_DURATION_MINUTES,
): AppointmentTimeChange {
  const current = currentState(state, pair.timeEnd);
  const knownDuration =
    current.durationMinutes ?? pairDurationMinutes(pair.timeStart, pair.timeEnd);
  const keepsManualEnd = current.endManual && Boolean(pair.timeEnd);
  const laterDay = endsOnLaterDay(pair);

  if (laterDay && pair.timeEnd) {
    return {
      timeStart: nextStart,
      timeEnd: pair.timeEnd,
      state: { ...current, endCapped: false, lastEnd: pair.timeEnd },
    };
  }

  if (appointmentTimeToMinutes(nextStart) === null) {
    if (keepsManualEnd) {
      return {
        timeStart: nextStart,
        timeEnd: pair.timeEnd,
        state: { ...current, endCapped: false, lastEnd: pair.timeEnd },
      };
    }
    return {
      timeStart: nextStart,
      timeEnd: "",
      state: {
        endManual: false,
        durationMinutes: knownDuration,
        endCapped: false,
        lastEnd: "",
      },
    };
  }

  if (keepsManualEnd) {
    return {
      timeStart: nextStart,
      timeEnd: pair.timeEnd,
      state: { ...current, endCapped: false, lastEnd: pair.timeEnd },
    };
  }

  const durationMinutes = knownDuration ?? defaultDurationMinutes;
  const filled = laterDay
    ? {
        timeEnd: minutesToAppointmentTime(
          ((appointmentTimeToMinutes(nextStart) ?? 0) +
            Math.max(1, Math.round(durationMinutes))) %
            MINUTES_PER_DAY,
        ),
        capped: false,
      }
    : addAppointmentDuration(nextStart, durationMinutes);
  const timeEnd = filled?.timeEnd ?? pair.timeEnd;
  return {
    timeStart: nextStart,
    timeEnd,
    state: {
      endManual: false,
      durationMinutes,
      endCapped: filled?.capped ?? false,
      lastEnd: timeEnd,
    },
  };
}

export function applyAppointmentEndChange(
  pair: AppointmentTimePair,
  state: AppointmentEndAutofillState,
  nextEnd: string,
): AppointmentTimeChange {
  const current = currentState(state, pair.timeEnd);
  const durationMinutes =
    pairDurationMinutes(pair.timeStart, nextEnd) ??
    current.durationMinutes ??
    pairDurationMinutes(pair.timeStart, pair.timeEnd);
  return {
    timeStart: pair.timeStart,
    timeEnd: nextEnd,
    state: {
      endManual: true,
      durationMinutes,
      endCapped: false,
      lastEnd: nextEnd,
    },
  };
}

export function isAppointmentEndCapped(
  state: AppointmentEndAutofillState,
  timeEnd: string,
): boolean {
  return state.endCapped && state.lastEnd === timeEnd && Boolean(timeEnd);
}

export function useAppointmentEndAutofill(
  defaultDurationMinutes = DEFAULT_APPOINTMENT_DURATION_MINUTES,
) {
  const [state, setState] = useState(INITIAL_APPOINTMENT_END_AUTOFILL);
  return {
    changeStart(pair: AppointmentTimePair, nextStart: string): AppointmentTimePair {
      const next = applyAppointmentStartChange(pair, state, nextStart, defaultDurationMinutes);
      setState(next.state);
      return { timeStart: next.timeStart, timeEnd: next.timeEnd };
    },
    changeEnd(pair: AppointmentTimePair, nextEnd: string): AppointmentTimePair {
      const next = applyAppointmentEndChange(pair, state, nextEnd);
      setState(next.state);
      return { timeStart: next.timeStart, timeEnd: next.timeEnd };
    },
    isEndCapped(timeEnd: string, span?: { date?: string; endDate?: string }) {
      return (
        isAppointmentEndCapped(state, timeEnd) &&
        !normalizeAppointmentEndDate(span?.date, span?.endDate)
      );
    },
  };
}
