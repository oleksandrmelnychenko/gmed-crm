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

export const PORTAL_REQUEST_HANDLER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "patient_manager",
]);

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
