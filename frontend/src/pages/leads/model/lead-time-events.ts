import type { RealtimeEvent } from "@/lib/realtime";

export const LEAD_RETENTION_WARNING_EVENT = "lead.retention_warning";
export const LEAD_PURGED_EVENT = "lead.purged";
export const LEAD_COMING_OF_AGE_SOON_EVENT = "lead.coming_of_age_soon";
export const LEAD_CAME_OF_AGE_EVENT = "lead.came_of_age";
export const LEAD_PORTAL_ACCESS_ENDED_EVENT = "lead.portal_access_ended";

export const LEAD_TIME_REFRESH_EVENTS = [
  LEAD_RETENTION_WARNING_EVENT,
  LEAD_COMING_OF_AGE_SOON_EVENT,
  LEAD_CAME_OF_AGE_EVENT,
] as const;

export function purgedLeadIds(events: readonly RealtimeEvent[]): Set<string> {
  return new Set(
    events
      .filter((event) => event.type === LEAD_PURGED_EVENT && event.entity_type === "lead" && Boolean(event.entity_id))
      .map((event) => event.entity_id),
  );
}

export function isLeadPurgedEvent(event: RealtimeEvent, leadId: string | null | undefined): boolean {
  return Boolean(leadId) && event.type === LEAD_PURGED_EVENT && event.entity_type === "lead" && event.entity_id === leadId;
}

export function touchesLeadTimeState(events: readonly RealtimeEvent[], leadId: string | null | undefined): boolean {
  if (!leadId) return false;
  return events.some(
    (event) =>
      event.entity_type === "lead" &&
      event.entity_id === leadId &&
      (LEAD_TIME_REFRESH_EVENTS as readonly string[]).includes(event.type),
  );
}

export function leadPurgedTitle(lang: "ru" | "de"): string {
  return lang === "de" ? "Lead wegen Ablauf der Aufbewahrungsfrist gelöscht" : "Лид удалён по сроку хранения";
}

export function leadPurgedText(lang: "ru" | "de"): string {
  return lang === "de"
    ? "Der Lead war nicht qualifiziert und hatte keine unterschriebene Einwilligung. Er wurde mit allen Dokumenten automatisch gelöscht; nicht gespeicherte Eingaben sind verloren."
    : "Лид не был квалифицирован и не имел подписанного согласия. Он удалён автоматически вместе со всеми документами; несохранённые изменения потеряны.";
}
