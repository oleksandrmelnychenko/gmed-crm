import type { StatusTone } from "@/components/ui-shell";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";

export function daysInStatus(
  statusChangedAt?: string | null,
  now: Date = new Date(),
): number | null {
  if (!statusChangedAt) return null;
  const then = new Date(statusChangedAt);
  if (Number.isNaN(then.getTime())) return null;
  const ms = now.getTime() - then.getTime();
  return ms < 0 ? 0 : Math.floor(ms / 86_400_000);
}

export function daysInStatusLabel(days: number, lang: string): string {
  return lang === "de" ? `${days} T.` : `${days} дн`;
}

export function daysUntilRetentionDeadline(
  deadline?: string | null,
  now: Date = new Date(),
): number | null {
  if (!deadline) return null;
  const due = new Date(deadline);
  if (Number.isNaN(due.getTime())) return null;
  const dayNumber = (key: string) => {
    const [year, month, day] = key.split("-").map(Number);
    return Date.UTC(year, month - 1, day) / 86_400_000;
  };
  return Math.max(0, dayNumber(appDateKey(due)) - dayNumber(appDateKey(now)));
}

export function retentionCountdownLabel(days: number, lang: string): string {
  if (days <= 0) return lang === "de" ? "Löschung heute" : "Удаление сегодня";
  return lang === "de" ? `Löschung in ${days} T.` : `Удаление через ${days} дн`;
}

export function withFinalPeriod(label: string): string {
  return label.endsWith(".") ? label : `${label}.`;
}

export function retentionDeadlineNotice(
  deadline: string,
  days: number,
  lang: string,
): string {
  const date = formatAppDate(deadline);
  if (lang === "de") {
    const when = days <= 0 ? "heute" : `in ${days} T.`;
    return `Lead wird am ${date} gelöscht (${when}), solange kein Dokument unterschrieben ist`;
  }
  const when = days <= 0 ? "сегодня" : `через ${days} дн.`;
  return `Лид будет удалён ${date} (${when}), пока не подписан ни один документ`;
}

export function retentionCountdownHint(lang: string): string {
  return lang === "de"
    ? "Ein nicht qualifizierter Lead, der kein Dokument unterschrieben hat, wird 14 Tage nach der Anlage mit allen Dokumenten automatisch gelöscht. Jedes unterschriebene Dokument stoppt die Löschung; die im Portal gesetzten Häkchen (auch die Einwilligung zur Bearbeitung der Anfrage) reichen dafür nicht."
    : "Неквалифицированный лид, не подписавший ни одного документа, автоматически удаляется вместе со всеми документами через 14 дней после создания. Удаление останавливает любой подписанный документ; отметок в кабинете (в том числе согласия на обработку запроса) для этого недостаточно.";
}

export function leadStatusTone(status: string): StatusTone {
  switch (status) {
    case "new":
      return "info";
    case "in_progress":
      return "warning";
    case "qualified":
      return "success";
    case "not_qualified":
      return "error";
    case "converted":
      return "brand";
    case "archived":
    case "deleted":
      return "neutral";
    default:
      return "neutral";
  }
}

export function complianceTone(status?: string | null): StatusTone {
  switch (status) {
    case "signed":
      return "success";
    case "documents_sent":
      return "warning";
    case "rejected":
      return "error";
    case "pending":
      return "neutral";
    default:
      return "neutral";
  }
}

export function failedOutcomeTone(status?: string | null): StatusTone {
  if (!status || status === "none") return "neutral";
  if (status === "delete_anonymized") return "error";
  return "warning";
}

export function leadSourceTone(source?: string | null): StatusTone {
  const normalized = source?.trim().toLowerCase().replace(/[-\s]+/g, "_") ?? "";

  switch (normalized) {
    case "apply":
    case "website":
    case "website_wizard":
      return "warning";
    case "existing_patient":
      return "success";
    case "website_contact":
    case "website_contact_form":
    case "website_form":
    case "contact_form":
    case "visitor_facade":
    case "phone":
    case "email":
    case "whatsapp":
      return "info";
    case "agent":
    case "referral":
    case "partner":
    case "social_media":
    case "google_ads":
    case "facebook":
    case "instagram":
      return "brand";
    case "manual":
    case "walk_in":
    case "other":
    case "":
      return "neutral";
    default:
      return "error";
  }
}

export function leadRowAccent(status: string): string {
  switch (status) {
    case "new":
      return "bg-sky-500";
    case "in_progress":
      return "bg-amber-500";
    case "qualified":
      return "bg-emerald-500";
    case "not_qualified":
      return "bg-rose-500";
    case "converted":
      return "bg-violet-500";
    case "archived":
    case "deleted":
      return "bg-slate-300";
    default:
      return "bg-slate-300";
  }
}
