import { appDateKey, formatAppDate, parseDateKey } from "@/lib/app-time-zone";
import { normalizeAppointmentEndDate } from "@/pages/appointments/model/appointment-span";

export type VisitDateWarningKind = "past_date" | "outside_order_period";

export type VisitDateWarning = {
  kind: VisitDateWarningKind;
  ru: string;
  de: string;
};

export type VisitOrderPeriod = {
  dateFrom?: string | null;
  dateTo?: string | null;
};

export type VisitDateWarningInput = {
  /** Visit status: only open (`planned` / `confirmed`) visits warn on past dates. */
  status?: string | null;
  /** Visit start date (`YYYY-MM-DD`). */
  date: string | null | undefined;
  /** Optional multi-day end date (`YYYY-MM-DD`). */
  endDate?: string | null;
  /** Optional linked order period (`date_from..date_to`). */
  orderPeriod?: VisitOrderPeriod | null;
  /** Reference "today" in Europe/Berlin (`YYYY-MM-DD`); defaults to `appDateKey()`. */
  today?: string;
};

const PAST_DATE_WARNING_STATUSES = new Set(["planned", "confirmed"]);

function validDateKey(value: string | null | undefined): string | null {
  const trimmed = typeof value === "string" ? value.trim() : "";
  if (!trimmed || !parseDateKey(trimmed)) return null;
  return trimmed;
}

/**
 * Soft, non-blocking warnings shown while editing a visit's date (QA T2-12):
 * - Past date: open (`planned` / `confirmed`) visits dated before today in Europe/Berlin.
 * - Outside order period: visit start or end date falls outside the linked order's `date_from..date_to`.
 */
export function buildVisitDateWarnings({
  status,
  date,
  endDate,
  orderPeriod,
  today = appDateKey(),
}: VisitDateWarningInput): VisitDateWarning[] {
  const startDay = validDateKey(date);
  if (!startDay) return [];

  const normalizedEnd = normalizeAppointmentEndDate(startDay, validDateKey(endDate));
  const lastDay = normalizedEnd ?? startDay;
  const warnings: VisitDateWarning[] = [];

  if (status && PAST_DATE_WARNING_STATUSES.has(status) && validDateKey(today) && startDay < today) {
    const formattedDate = formatAppDate(startDay) || startDay;
    warnings.push({
      kind: "past_date",
      ru: `Дата приёма в прошлом (${formattedDate}).`,
      de: `Das Termindatum liegt in der Vergangenheit (${formattedDate}).`,
    });
  }

  const periodFrom = validDateKey(orderPeriod?.dateFrom);
  const periodTo = validDateKey(orderPeriod?.dateTo);
  if (periodFrom && periodTo) {
    if (startDay < periodFrom || lastDay > periodTo) {
      const fromText = formatAppDate(periodFrom) || periodFrom;
      const toText = formatAppDate(periodTo) || periodTo;
      warnings.push({
        kind: "outside_order_period",
        ru: `Дата приёма вне периода заказа (${fromText} – ${toText}).`,
        de: `Das Termindatum liegt außerhalb des Auftragszeitraums (${fromText} – ${toText}).`,
      });
    }
  } else if (periodFrom && startDay < periodFrom) {
    const fromText = formatAppDate(periodFrom) || periodFrom;
    warnings.push({
      kind: "outside_order_period",
      ru: `Дата приёма раньше начала периода заказа (с ${fromText}).`,
      de: `Das Termindatum liegt vor dem Beginn des Auftragszeitraums (ab ${fromText}).`,
    });
  } else if (periodTo && lastDay > periodTo) {
    const toText = formatAppDate(periodTo) || periodTo;
    warnings.push({
      kind: "outside_order_period",
      ru: `Дата приёма позже окончания периода заказа (до ${toText}).`,
      de: `Das Termindatum liegt nach dem Ende des Auftragszeitraums (bis ${toText}).`,
    });
  }

  return warnings;
}

export function visitDateWarningText(warning: VisitDateWarning, lang: string): string {
  return lang === "de" ? warning.de : warning.ru;
}
