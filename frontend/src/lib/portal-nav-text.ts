import type { PortalLang } from "@/lib/portal-i18n";

/** The menu of the patient's cabinet in the languages the staff side does not speak. */
const NAV_TEXT: Partial<Record<PortalLang, Record<string, string>>> = {
  en: {
    nav_portal_group_patient: "Patient",
    nav_medicine: "Medicine",
    nav_portal_group_coordination: "Support",
    nav_portal_group_finance: "Finances",
    nav_portal_overview: "Overview",
    nav_my_documents: "My documents",
    nav_my_privacy: "Data protection",
    nav_account: "Account",
    nav_my_medical_record: "Medical record",
    nav_my_lab_results: "Lab results",
    nav_my_imaging: "Images",
    nav_my_appointments: "My appointments",
    nav_my_recommendations: "My recommendations",
    nav_my_services: "Service catalogue",
    nav_my_subscriptions: "My subscriptions",
    nav_chat: "Chat",
    nav_my_notifications: "My notifications",
    nav_my_feedback: "My feedback",
    nav_my_invoices: "My invoices",
    nav_legal_notice: "Legal notice & privacy",
    nav_my_request: "My request",
    nav_portal_menu: "Menu",
    nav_portal_locked: "Locked",
    nav_logout: "Sign out",
    portal_dashboard_patient_portal: "Patient portal",
    common_close: "Close",
    role_patient: "Patient",
  },
  es: {
    nav_portal_group_patient: "Paciente",
    nav_medicine: "Medicina",
    nav_portal_group_coordination: "Asistencia",
    nav_portal_group_finance: "Finanzas",
    nav_portal_overview: "Resumen",
    nav_my_documents: "Mis documentos",
    nav_my_privacy: "Protección de datos",
    nav_account: "Cuenta",
    nav_my_medical_record: "Historia clínica",
    nav_my_lab_results: "Análisis",
    nav_my_imaging: "Imágenes",
    nav_my_appointments: "Mis citas",
    nav_my_recommendations: "Mis recomendaciones",
    nav_my_services: "Catálogo de servicios",
    nav_my_subscriptions: "Mis suscripciones",
    nav_chat: "Chat",
    nav_my_notifications: "Mis notificaciones",
    nav_my_feedback: "Mis opiniones",
    nav_my_invoices: "Mis facturas",
    nav_legal_notice: "Aviso legal y privacidad",
    nav_my_request: "Mi solicitud",
    nav_portal_menu: "Menú",
    nav_portal_locked: "Bloqueado",
    nav_logout: "Cerrar sesión",
    portal_dashboard_patient_portal: "Portal del paciente",
    common_close: "Cerrar",
    role_patient: "Paciente",
  },
};

/** `texts` with the menu of the cabinet in its own language where that is neither German nor Russian. */
export function portalNavText(texts: Record<string, string>, lang: PortalLang): Record<string, string> {
  const own = NAV_TEXT[lang];
  return own ? { ...texts, ...own } : texts;
}
