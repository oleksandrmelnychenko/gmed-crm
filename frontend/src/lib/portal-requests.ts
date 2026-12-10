/**
 * Open requests patients and leads sent from their portal (owner 2026-12-10):
 * `open_portal_requests` on the patients and leads list rows and
 * `GET /portal-requests/summary` for the header count
 * (crates/server/src/routes/portal_requests.rs).
 */
export type OpenPortalRequestKind =
  | "medical"
  | "visit"
  | "service"
  | "translation"
  | "privacy"
  | "plan";

export type OpenPortalRequest = {
  kind: OpenPortalRequestKind | string;
  id: string;
  requested_at: string;
};

export type PortalRequestSummary = {
  patients: { subjects: number; requests: number };
  leads: { subjects: number; requests: number };
};

/**
 * The roles that handle portal requests and see the header count: the holders
 * of `patients.edit`, which the server checks on `/portal-requests/summary`.
 */
export const PORTAL_REQUEST_HANDLER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "patient_manager",
]);

/** Realtime event the server publishes when an open request appears or closes. */
export const PORTAL_REQUEST_CHANGED_EVENT = "portal_request.changed";

const KIND_LABELS: Record<string, { ru: string; de: string }> = {
  medical: { ru: "Медицинский запрос", de: "Medizinische Anfrage" },
  visit: { ru: "Запрос на визит", de: "Terminanfrage" },
  service: { ru: "Запрос услуги", de: "Serviceanfrage" },
  translation: { ru: "Запрос перевода", de: "Übersetzungsanfrage" },
  privacy: { ru: "Запрос по данным", de: "Datenschutzanfrage" },
  plan: { ru: "Запрос тарифа", de: "Tarifanfrage" },
};

export function portalRequestKindLabel(kind: string, lang: "ru" | "de"): string {
  return KIND_LABELS[kind]?.[lang] ?? (lang === "de" ? "Anfrage" : "Запрос");
}

/**
 * Where staff handle a request: the appointment requests queue, the service,
 * the translation queue, the DSGVO register (CEO), the lead card.
 */
export function portalRequestHref(
  request: OpenPortalRequest,
  subject: { kind: "patient" | "lead"; id: string },
  role: string | undefined,
): string {
  switch (request.kind) {
    case "medical":
    case "visit":
      return "/appointments?queue=requests";
    case "service":
      return `/services?service=${encodeURIComponent(request.id)}`;
    case "translation":
      return "/documents/translation-requests";
    case "privacy":
      return role === "ceo" ? "/admin/compliance" : `/patients/${encodeURIComponent(subject.id)}`;
    case "plan":
      return `/leads?lead=${encodeURIComponent(subject.id)}&view=wizard`;
    default:
      return subject.kind === "lead"
        ? `/leads?lead=${encodeURIComponent(subject.id)}`
        : `/patients/${encodeURIComponent(subject.id)}`;
  }
}
