import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";

import {
  CONCIERGE_TASK_SERVICE_TYPES,
  conciergeTaskServiceTypeLabel,
  type ConciergeTaskChecklistItem,
  type ConciergeTaskHistoryEvent,
} from "./model";
import { formatSpentMinutes } from "./task-work-log-model";

const STATUS_LABELS: Record<Lang, Record<string, string>> = {
  de: {
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
    cancelled: "Storniert",
  },
  ru: {
    open: "Открыто",
    in_progress: "В работе",
    on_hold: "На паузе",
    review: "На проверке",
    completed: "Выполнено",
    cancelled: "Отменено",
  },
};

const copy = {
  de: {
    title: "Titel",
    due: "Frist",
    starts: "Beginn",
    ends: "Ende",
    reminder: "Erinnerung",
    ticked: "erledigt",
    unticked: "wieder offen",
    withParent: "mit der übergeordneten Aufgabe",
    system: "automatisch angelegt",
    limit: "Limit",
    noLimit: "ohne Limit",
    fromService: "aus dem Concierge-Service",
    fromOrder: "aus der Auftrags-Checkliste",
    serviceType: "Art der Leistung",
    workDone: "Was erledigt wurde",
    workDate: "Wann erledigt",
    workFrom: "Von (Uhrzeit)",
    workTo: "Bis (Uhrzeit)",
    spentTime: "Aufgewendete Zeit",
    mileage: "Kilometer",
    km: "km",
  },
  ru: {
    title: "Название",
    due: "Срок",
    starts: "Начало",
    ends: "Окончание",
    reminder: "Напоминание",
    ticked: "выполнен",
    unticked: "снова открыт",
    withParent: "вместе с основной задачей",
    limit: "Лимит",
    noLimit: "без лимита",
    system: "создана автоматически",
    fromService: "из консьерж-сервиса",
    fromOrder: "из чек-листа заказа",
    serviceType: "Тип услуги",
    workDone: "Что сделано",
    workDate: "Когда сделано",
    workFrom: "С",
    workTo: "До",
    spentTime: "Затрачено времени",
    mileage: "Километраж",
    km: "км",
  },
} as const;

const EVENT_LABELS: Record<Lang, Record<string, string>> = {
  de: { work_log_updated: "Leistungsangaben aktualisiert" },
  ru: { work_log_updated: "Обновлены данные об услуге" },
};

/** Titles of the history events the task card has no own label for. */
export function conciergeTaskHistoryEventLabel(eventType: string, lang: Lang): string | null {
  return EVENT_LABELS[lang][eventType] ?? null;
}

export function conciergeTaskStatusLabel(status: string, lang: Lang) {
  return STATUS_LABELS[lang][status] ?? status;
}

function text(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value : null;
}

function has(payload: Record<string, unknown>, key: string) {
  return Object.prototype.hasOwnProperty.call(payload, key);
}

function sameInstant(left: string | null, right: string | null) {
  if (!left || !right) return left === right;
  const leftTime = Date.parse(left);
  const rightTime = Date.parse(right);
  return Number.isFinite(leftTime) && Number.isFinite(rightTime) ? leftTime === rightTime : left === right;
}

function when(value: string | null) {
  return value ? formatAppDateTime(value) || value : "—";
}

function dateMove(payload: Record<string, unknown>, key: string, label: string): string | null {
  const previousKey = `previous_${key}`;
  if (!has(payload, previousKey)) return null;
  const previous = text(payload[previousKey]);
  const current = text(payload[key]);
  if (sameInstant(previous, current)) return null;
  return `${label}: ${when(previous)} → ${when(current)}`;
}

function statusMove(payload: Record<string, unknown>, lang: Lang): string | null {
  const previous = text(payload.previous_status);
  const current = text(payload.status);
  if (!previous || !current || previous === current) return null;
  return `${conciergeTaskStatusLabel(previous, lang)} → ${conciergeTaskStatusLabel(current, lang)}`;
}

/** Events written before the old values were kept say only that something changed. */
function workLogMoves(payload: Record<string, unknown>, lang: Lang): string | null {
  const labels = copy[lang];
  const parts: string[] = [];
  const move = (key: string, label: string, shown: (value: unknown) => string | null) => {
    const previousKey = `previous_${key}`;
    if (!has(payload, previousKey)) return;
    const [before, after] = [shown(payload[previousKey]) ?? "—", shown(payload[key]) ?? "—"];
    if (before !== after) parts.push(`${label}: ${before} → ${after}`);
  };
  move("service_type", labels.serviceType, (value) => {
    const type = CONCIERGE_TASK_SERVICE_TYPES.find((known) => known === value);
    return type ? conciergeTaskServiceTypeLabel(type, lang) : text(value);
  });
  move("work_summary", labels.workDone, (value) => (text(value) ? `«${text(value)}»` : null));
  move("work_date", labels.workDate, (value) => (text(value) ? formatAppDate(String(value)) || String(value) : null));
  move("work_from", labels.workFrom, text);
  move("work_to", labels.workTo, text);
  move("spent_minutes", labels.spentTime, (value) => (typeof value === "number" ? formatSpentMinutes(value, lang) : null));
  move("mileage_km", labels.mileage, (value) => (typeof value === "number" ? `${value} ${labels.km}` : null));
  return parts.length > 0 ? parts.join(" · ") : null;
}

function checklistLabel(
  payload: Record<string, unknown>,
  checklist: Pick<ConciergeTaskChecklistItem, "id" | "label">[],
): string | null {
  const stored = text(payload.label) ?? text(payload.previous_label);
  if (stored) return stored;
  const id = text(payload.checklist_id);
  return id ? checklist.find((item) => item.id === id)?.label ?? null : null;
}

export function conciergeTaskHistoryDetail(
  event: Pick<ConciergeTaskHistoryEvent, "event_type" | "payload">,
  lang: Lang,
  checklist: Pick<ConciergeTaskChecklistItem, "id" | "label">[] = [],
): string | null {
  const payload = (event.payload ?? {}) as Record<string, unknown>;
  const labels = copy[lang];
  switch (event.event_type) {
    case "status_changed":
    case "updated":
    case "reassigned":
    case "reminder_changed": {
      const parts: string[] = [];
      const status = statusMove(payload, lang);
      if (status) {
        parts.push(payload.reason === "parent_closed" ? `${status} (${labels.withParent})` : status);
      }
      const previousTitle = text(payload.previous_title);
      const title = text(payload.title);
      if (previousTitle && title && previousTitle !== title) {
        parts.push(`${labels.title}: «${previousTitle}» → «${title}»`);
      }
      for (const [key, label] of [
        ["due_at", labels.due],
        ["starts_at", labels.starts],
        ["ends_at", labels.ends],
        ["reminder_at", labels.reminder],
      ] as const) {
        const moved = dateMove(payload, key, label);
        if (moved) parts.push(moved);
      }
      if (has(payload, "purchase_limit")) {
        const [before, after] = [text(payload.previous_purchase_limit), text(payload.purchase_limit)];
        if (before !== after) {
          const amount = (value: string | null) => (value ? formatMoneyAmount(value) : labels.noLimit);
          parts.push(`${labels.limit}: ${amount(before)} → ${amount(after)}`);
        }
      }
      return parts.length > 0 ? parts.join(" · ") : null;
    }
    case "work_log_updated":
      return workLogMoves(payload, lang);
    case "checklist_item_added":
    case "checklist_item_deleted": {
      const label = checklistLabel(payload, checklist);
      return label ? `«${label}»` : null;
    }
    case "checklist_item_edited": {
      const previous = text(payload.previous_label);
      const current = text(payload.label);
      if (previous && current) return `«${previous}» → «${current}»`;
      return current ? `«${current}»` : null;
    }
    case "checklist_item_toggled": {
      const label = checklistLabel(payload, checklist);
      const state = payload.completed === true ? labels.ticked : payload.completed === false ? labels.unticked : null;
      return [label ? `«${label}»` : null, state].filter(Boolean).join(" — ") || null;
    }
    case "attachment_added":
    case "attachment_deleted":
      return text(payload.file_name);
    case "expense_submitted":
      return text(payload.vendor_name);
    case "created": {
      if (payload.system !== true) return null;
      const source = payload.concierge_service_id ? labels.fromService : payload.order_id ? labels.fromOrder : null;
      return [labels.system, source].filter(Boolean).join(" ");
    }
    default:
      return null;
  }
}
