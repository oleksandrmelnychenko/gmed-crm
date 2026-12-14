import { formatAppDate } from "@/lib/app-time-zone";

const DATE_KEY = /^\d{4}-\d{2}-\d{2}$/;

function dateKey(value: string | null | undefined): string | null {
  const key = (value ?? "").slice(0, 10);
  return DATE_KEY.test(key) ? key : null;
}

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

export function prepaymentDuePastWarning(dueDate: string | null | undefined, today: string, lang: string): string | null {
  const due = dateKey(dueDate);
  if (!due || due >= today) return null;
  return lang === "de"
    ? "Die Zahlungsfrist liegt in der Vergangenheit."
    : "Срок оплаты уже в прошлом.";
}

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
