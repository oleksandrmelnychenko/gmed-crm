import type { EventDisplayInfo } from "@fullcalendar/react";

import {
  appointmentText,
  appointmentTypeLabel,
  statusLabel,
} from "@/pages/appointments/model/labels";
import type {
  AppointmentKind,
  CalendarEventExtendedProps,
} from "@/pages/appointments/model/types";
import { formatAppDate } from "@/lib/app-time-zone";
import { getLang, t as translateCatalog, useLanguageBound } from "@/lib/i18n";
import { videoCallTexts } from "@/lib/video-call/texts";
import { toDateInput, toTimeInput } from "@/pages/appointments/model/date-time";

type CalendarEventContentDictionary = Record<string, string>;
type CalendarEventRuntimeProps = Partial<CalendarEventExtendedProps>;

function calendarText(value: unknown): string {
  return typeof value === "string"
    ? value
    : value == null
      ? ""
      : String(value);
}

export function escapeCalendarEventHtml(value: unknown): string {
  return calendarText(value)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function resolveCalendarEventDurationMinutes(arg: EventDisplayInfo): number {
  const { start, end } = arg.event;
  if (!start || !end) return 30;

  const diffMinutes = Math.round((end.getTime() - start.getTime()) / 60_000);
  return diffMinutes > 0 ? diffMinutes : 30;
}

function resolveMultiDayCalendarEventTimeText(arg: EventDisplayInfo): string | null {
  const { start, end, allDay } = arg.event;
  if (allDay || !(start instanceof Date) || !(end instanceof Date)) return null;
  const lastDay = toDateInput(end);
  if (lastDay <= toDateInput(start)) return null;
  const endText = `${formatAppDate(lastDay) || lastDay} ${toTimeInput(end)}`;
  return arg.isStart === false
    ? `${translateCatalog(getLang()).appointments_until} ${endText}`
    : `${toTimeInput(start)} – ${endText}`;
}

function resolveCalendarEventPrimaryTitle(
  rawTitle: unknown,
  props: CalendarEventRuntimeProps,
) {
  const title = calendarText(rawTitle).trim();
  if (title) return title;

  const patientPid = calendarText(props.patientPid).trim();
  const patientName = calendarText(props.patientName).trim();
  if (patientPid && patientName) return `${patientPid} · ${patientName}`;
  if (patientName) return patientName;
  if (patientPid) return patientPid;
  return appointmentText("appointments_appointment_2");
}

function resolveCalendarEventStatusOrTypeLabel(
  props: CalendarEventRuntimeProps,
  dictionary: CalendarEventContentDictionary,
) {
  if (props.isBlocked) return appointmentText("appointments_blocked");
  if (props.appointmentStatus === "completed") return statusLabel("completed");
  if (props.appointmentStatus === "cancelled") return statusLabel("cancelled");
  if (props.appointmentType) {
    return appointmentTypeLabel(props.appointmentType as AppointmentKind, dictionary);
  }
  return appointmentText("appointments_appointment_2");
}

export const CALENDAR_EVENT_MENU_BUTTON_ATTRIBUTE = "data-appointment-menu";

export type CalendarEventContentOptions = {
  quickActionsLabel?: string;
};

export function renderStaticCalendarEventContent(
  arg: EventDisplayInfo,
  dictionary: CalendarEventContentDictionary,
  options: CalendarEventContentOptions = {},
) {
  const props = arg.event.extendedProps as CalendarEventRuntimeProps;
  const statusOrTypeLabel = resolveCalendarEventStatusOrTypeLabel(props, dictionary);
  const interpreterName = calendarText(props.interpreterName).trim();
  const quickActionsLabel = calendarText(options.quickActionsLabel).trim();
  const isListView = Boolean(arg.view?.type?.startsWith("list"));
  const timeText = resolveMultiDayCalendarEventTimeText(arg) ?? arg.timeText;
  const secondaryLine = [
    isListView ? "" : timeText,
    props.patientName,
    props.doctorName || props.providerName || props.location || props.ownerName || "",
    interpreterName
      ? `${appointmentText("appointments_interpreter_2")}: ${interpreterName}`
      : "",
  ]
    .map(calendarText)
    .filter((value) => value.trim())
    .join(" - ");

  const durationMinutes = resolveCalendarEventDurationMinutes(arg);
  const compact = durationMinutes <= 15;
  const onlineTag = props.isOnline
    ? `<div class="fc-apt-event-tag">${escapeCalendarEventHtml(videoCallTexts(getLang()).online)}</div>`
    : "";
  const card = [
      `<div class="fc-apt-event-card group relative${compact ? " fc-apt-event-card-compact" : ""}" data-event-duration-minutes="${durationMinutes}">`,
      `<div class="fc-apt-event-row-primary"${compact && timeText ? ` data-event-time="${escapeCalendarEventHtml(timeText)}"` : ""}>${escapeCalendarEventHtml(resolveCalendarEventPrimaryTitle(arg.event.title, props))}</div>`,
      secondaryLine
        ? `<div class="fc-apt-event-row-secondary">${escapeCalendarEventHtml(secondaryLine)}</div>`
        : "",
      `<div class="mt-auto flex flex-wrap items-center gap-1 pt-1"><div class="fc-apt-event-tag">${escapeCalendarEventHtml(statusOrTypeLabel)}</div>${onlineTag}</div>`,
      quickActionsLabel
        ? `<button type="button" class="fc-apt-event-menu-button" ${CALENDAR_EVENT_MENU_BUTTON_ATTRIBUTE} aria-haspopup="menu" aria-label="${escapeCalendarEventHtml(quickActionsLabel)}" title="${escapeCalendarEventHtml(quickActionsLabel)}"><span aria-hidden="true">⋯</span></button>`
        : "",
      "</div>",
    ].join("");
  if (!isListView) return { html: card };
  return {
    html: `<div class="fc-apt-event-list-row"><div class="fc-apt-event-list-time">${escapeCalendarEventHtml(timeText)}</div>${card}</div>`,
  };
}

export const CALENDAR_EVENT_LANGUAGE_HELPERS = {
  renderStaticCalendarEventContent,
};

export function useCalendarEventContent() {
  return useLanguageBound(CALENDAR_EVENT_LANGUAGE_HELPERS);
}
