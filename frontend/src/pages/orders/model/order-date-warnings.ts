import { formatAppDate } from "@/lib/app-time-zone";

/**
 * Warnings, never refusals, for dates of an order that are probably typos
 * (QA T2-12): a programme that already ended, a prepayment already due, a
 * visit in the past or outside the order's period. `today` is the Berlin
 * calendar date ("YYYY-MM-DD", `appDateKey()`).
 */

const DATE_KEY = /^\d{4}-\d{2}-\d{2}$/;

function dateKey(value: string | null | undefined): string | null {
  const key = (value ?? "").slice(0, 10);
  return DATE_KEY.test(key) ? key : null;
}

/** The order period ends before today. */
export function orderPeriodPastWarning(
  period: { date_from?: string | null; date_to?: string | null },
  today: string,
  lang: string,
): string | null {
  const end = dateKey(period.date_to);
  const start = dateKey(period.date_from);
  if (!end || (start && end < start) || end >= today) return null;
  return lang === "de"
    ? "Das Programmende liegt in der Vergangenheit."
    : "Окончание программы уже в прошлом.";
}

/** The prepayment falls due before today. */
export function prepaymentDuePastWarning(dueDate: string | null | undefined, today: string, lang: string): string | null {
  const due = dateKey(dueDate);
  if (!due || due >= today) return null;
  return lang === "de"
    ? "Die Zahlungsfrist liegt in der Vergangenheit."
    : "Срок оплаты уже в прошлом.";
}

/** A visit before today, or outside the order's period when it has one. */
export function appointmentDateWarning(
  date: string | null | undefined,
  period: { date_from?: string | null; date_to?: string | null },
  today: string,
  lang: string,
): string | null {
  const day = dateKey(date);
  if (!day) return null;
  const de = lang === "de";
  if (day < today) {
    return de ? "Das Datum liegt in der Vergangenheit." : "Дата уже в прошлом.";
  }
  const start = dateKey(period.date_from);
  const end = dateKey(period.date_to);
  if (start && end && start <= end && (day < start || day > end)) {
    const range = `${formatAppDate(start)} – ${formatAppDate(end)}`;
    return de
      ? `Das Datum liegt außerhalb des Auftragszeitraums (${range}).`
      : `Дата вне периода заказа (${range}).`;
  }
  return null;
}
