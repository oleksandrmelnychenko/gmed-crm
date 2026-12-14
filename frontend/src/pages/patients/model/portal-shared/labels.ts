import { useMemo } from "react";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useOptionalAuthUser } from "@/lib/auth";
import {
  formatEnumLabelFromKeys,
  getLang,
  t as translateCatalog,
  type TranslationKey,
  uiText,
  useLang,
} from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import {
  getPortalLang,
  normalizePortalLang,
  usePortalLang,
  type PortalLang,
} from "@/lib/portal-i18n";
import { knownDocumentCodeLabel } from "@/lib/required-document-labels";

const PORTAL_EN_LABELS: Record<string, string> = {
  common_not_set: "Not set",
  common_unknown_value: "Unknown value",
  patients_portal_allow_pop_ups_to_preview_the_pdf: "Please allow pop-ups in your browser to preview the PDF.",
  portal_nps_band_promoter: "Promoter",
  portal_nps_band_passive: "Passive",
  portal_nps_band_detractor: "Detractor",
  portal_status_active: "Active",
  portal_status_approved: "Approved",
  portal_status_archived: "Archived",
  portal_status_booked: "Booked",
  portal_status_cancelled: "Cancelled",
  portal_status_closed: "Closed",
  portal_status_completed: "Completed",
  portal_status_confirmed: "Confirmed",
  portal_status_converted: "Converted",
  portal_status_declined: "Declined",
  portal_status_draft: "Draft",
  portal_status_executed: "Executed",
  portal_status_expired: "Expired",
  portal_status_in_progress: "In progress",
  portal_status_in_service: "In service",
  portal_status_not_required: "Not required",
  portal_status_not_started: "Not started",
  portal_status_open: "Open",
  portal_status_overdue: "Overdue",
  portal_status_paid: "Paid",
  portal_status_partially_paid: "Partially paid",
  portal_status_credited: "Credited",
  portal_status_pending: "Pending",
  portal_status_planned: "Planned",
  portal_status_ready: "Ready",
  portal_status_rejected: "Rejected",
  portal_status_released: "Released",
  portal_status_requested: "Requested",
  portal_status_retention_hold: "Retention hold",
  portal_status_reviewed: "Reviewed",
  portal_status_scheduled: "Scheduled",
  portal_status_sent: "Sent",
  portal_status_signed: "Signed",
  portal_status_superseded: "Superseded",
  portal_status_terminated: "Terminated",
  portal_document_label_administrative: "Administrative",
  portal_document_label_analyses: "Lab results",
  portal_document_label_clinical: "Clinical",
  portal_document_label_conclusions: "Findings",
  portal_document_label_contract: "Contract",
  portal_document_label_correspondence: "Correspondence",
  portal_document_label_discharge_report: "Discharge report",
  portal_document_label_general: "General",
  portal_document_label_identity: "Identity document",
  portal_document_label_imaging: "Imaging",
  portal_document_label_insurance_document: "Insurance document",
  portal_document_label_invoice: "Invoice",
  portal_document_label_lab: "Laboratory",
  portal_document_label_medical: "Medical",
  portal_document_label_medical_report: "Medical report",
  portal_document_label_payment_proof: "Payment proof",
  portal_document_label_provider_instructions: "Clinic instructions",
  portal_document_label_translation: "Translation",
  documents_source_clinical_import: "Clinical import",
  portal_document_source_patient_portal: "Uploaded by you",
  portal_document_source_portal_release: "Shared by GMED",
  portal_document_source_provider: "Clinic / provider",
  portal_document_source_staff_workspace: "GMED team",
  portal_invoice_type_advance: "Advance",
  portal_invoice_type_final: "Final",
  portal_invoice_type_interim: "Interim",
  portal_privacy_request_erasure: "Erasure",
  portal_privacy_request_restriction: "Restriction",
  portal_privacy_request_third_party_revoke: "Revoke third-party access",
  portal_privacy_request_access: "Data access",
  portal_privacy_request_rectification: "Rectification",
  portal_privacy_request_portability: "Data portability",
  portal_privacy_request_objection: "Objection",
  compliance_privacy_source_patient_request: "Patient request",
  compliance_privacy_source_legal_hold: "Legal hold",
  portal_privacy_source_patient_portal: "Patient portal",
  portal_privacy_source_staff_workspace: "GMED team",
  portal_recommendation_type_consultation: "Consultation",
  portal_recommendation_type_document: "Document",
  portal_recommendation_type_follow_up: "Follow-up",
  portal_recommendation_type_imaging: "Imaging",
  portal_recommendation_type_lab_test: "Lab test",
  portal_recommendation_type_medication_review: "Medication review",
  portal_recommendation_type_other: "Other",
  portal_recommendation_priority_high: "High",
  portal_recommendation_priority_low: "Low",
  portal_recommendation_priority_normal: "Normal",
  portal_recommendation_priority_urgent: "Urgent",
  portal_recommendation_decision_already_done: "Already completed",
  portal_recommendation_decision_declined: "Declined",
  portal_recommendation_decision_need_consultation: "Consultation requested",
  portal_recommendation_decision_schedule: "Appointment requested",
  portal_appointment_type_internal: "Internal",
  portal_appointment_type_medical: "Medical",
  portal_appointment_type_non_medical: "Non-medical",
  portal_care_path_control: "Check-up",
  portal_care_path_followup: "Follow-up",
  portal_care_path_preventive: "Preventive",
  portal_care_path_regular: "Regular",
  portal_time_of_day_afternoon: "Afternoon",
  portal_time_of_day_evening: "Evening",
  portal_time_of_day_flexible: "Flexible",
  portal_time_of_day_midday: "Midday",
  portal_time_of_day_morning: "Morning",
  portal_order_phase_closure: "Closure",
  portal_order_phase_discovery: "Discovery",
  portal_order_phase_execution: "Execution",
  portal_order_phase_followup: "Follow-up",
  portal_order_phase_intake: "Intake",
  portal_concierge_kind_chauffeur: "Chauffeur",
  portal_concierge_kind_flight: "Flight",
  portal_concierge_kind_hotel: "Hotel",
  portal_concierge_kind_other: "Other",
  portal_concierge_kind_transfer: "Transfer",
  portal_concierge_kind_translation_support: "Interpreter support",
  portal_concierge_kind_vip_terminal: "VIP terminal",
  portal_concierge_source_appointment_bootstrap: "Appointment plan",
  portal_concierge_source_patient_portal: "Patient portal",
  portal_concierge_source_staff: "GMED team",
  patient_invoice_service_type_cost_passthrough: "Pass-through cost",
  patient_invoice_service_type_medical: "Medical",
  patient_invoice_service_type_non_medical: "Non-medical",
  patient_invoice_service_type_other: "Other",
  patient_invoice_ledger_direction_expense: "Expense",
  patient_invoice_ledger_direction_income: "Income",
  patient_invoice_ledger_direction_revenue: "Revenue",
  patient_invoice_ledger_category_cost_passthrough_revenue: "Pass-through revenue",
  finance_accounting_category_patient_credit: "Patient credit",
  patient_invoice_ledger_category_provider_expense: "Provider expense",
  patient_invoice_ledger_category_service_revenue: "Service revenue",
  feedback_status_submitted: "Submitted",
  feedback_status_reviewed: "Reviewed",
  feedback_status_archived: "Archived",
};

const PORTAL_ES_LABELS: Record<string, string> = {
  common_not_set: "Sin especificar",
  common_unknown_value: "Valor desconocido",
  patients_portal_allow_pop_ups_to_preview_the_pdf: "Permita las ventanas emergentes en su navegador para ver el PDF.",
  portal_nps_band_promoter: "Promotor",
  portal_nps_band_passive: "Pasivo",
  portal_nps_band_detractor: "Detractor",
  portal_status_active: "Activo",
  portal_status_approved: "Aprobado",
  portal_status_archived: "Archivado",
  portal_status_booked: "Reservado",
  portal_status_cancelled: "Cancelado",
  portal_status_closed: "Cerrado",
  portal_status_completed: "Completado",
  portal_status_confirmed: "Confirmado",
  portal_status_converted: "Convertido",
  portal_status_declined: "Rechazado",
  portal_status_draft: "Borrador",
  portal_status_executed: "Ejecutado",
  portal_status_expired: "Caducado",
  portal_status_in_progress: "En curso",
  portal_status_in_service: "En servicio",
  portal_status_not_required: "No requerido",
  portal_status_not_started: "Sin iniciar",
  portal_status_open: "Abierto",
  portal_status_overdue: "Vencido",
  portal_status_paid: "Pagado",
  portal_status_partially_paid: "Pagado parcialmente",
  portal_status_credited: "Abonado",
  portal_status_pending: "Pendiente",
  portal_status_planned: "Planificado",
  portal_status_ready: "Listo",
  portal_status_rejected: "Rechazado",
  portal_status_released: "Publicado",
  portal_status_requested: "Solicitado",
  portal_status_retention_hold: "Retención legal",
  portal_status_reviewed: "Revisado",
  portal_status_scheduled: "Programado",
  portal_status_sent: "Enviado",
  portal_status_signed: "Firmado",
  portal_status_superseded: "Sustituido",
  portal_status_terminated: "Rescindido",
  portal_document_label_administrative: "Administrativo",
  portal_document_label_analyses: "Análisis",
  portal_document_label_clinical: "Clínico",
  portal_document_label_conclusions: "Informes",
  portal_document_label_contract: "Contrato",
  portal_document_label_correspondence: "Correspondencia",
  portal_document_label_discharge_report: "Informe de alta",
  portal_document_label_general: "General",
  portal_document_label_identity: "Documento de identidad",
  portal_document_label_imaging: "Diagnóstico por imagen",
  portal_document_label_insurance_document: "Documento del seguro",
  portal_document_label_invoice: "Factura",
  portal_document_label_lab: "Laboratorio",
  portal_document_label_medical: "Médico",
  portal_document_label_medical_report: "Informe médico",
  portal_document_label_payment_proof: "Comprobante de pago",
  portal_document_label_provider_instructions: "Indicaciones de la clínica",
  portal_document_label_translation: "Traducción",
  documents_source_clinical_import: "Importación clínica",
  portal_document_source_patient_portal: "Subido por usted",
  portal_document_source_portal_release: "Compartido por GMED",
  portal_document_source_provider: "Clínica / proveedor",
  portal_document_source_staff_workspace: "Equipo GMED",
  portal_invoice_type_advance: "Anticipo",
  portal_invoice_type_final: "Final",
  portal_invoice_type_interim: "Intermedia",
  portal_privacy_request_erasure: "Supresión",
  portal_privacy_request_restriction: "Limitación",
  portal_privacy_request_third_party_revoke: "Revocar acceso de terceros",
  portal_privacy_request_access: "Acceso a datos",
  portal_privacy_request_rectification: "Rectificación",
  portal_privacy_request_portability: "Portabilidad de datos",
  portal_privacy_request_objection: "Oposición",
  compliance_privacy_source_patient_request: "Solicitud del paciente",
  compliance_privacy_source_legal_hold: "Retención legal",
  portal_privacy_source_patient_portal: "Portal del paciente",
  portal_privacy_source_staff_workspace: "Equipo GMED",
  portal_recommendation_type_consultation: "Consulta",
  portal_recommendation_type_document: "Documento",
  portal_recommendation_type_follow_up: "Seguimiento",
  portal_recommendation_type_imaging: "Diagnóstico por imagen",
  portal_recommendation_type_lab_test: "Análisis de laboratorio",
  portal_recommendation_type_medication_review: "Revisión de medicación",
  portal_recommendation_type_other: "Otro",
  portal_recommendation_priority_high: "Alta",
  portal_recommendation_priority_low: "Baja",
  portal_recommendation_priority_normal: "Normal",
  portal_recommendation_priority_urgent: "Urgente",
  portal_recommendation_decision_already_done: "Ya realizado",
  portal_recommendation_decision_declined: "Rechazado",
  portal_recommendation_decision_need_consultation: "Consulta solicitada",
  portal_recommendation_decision_schedule: "Cita solicitada",
  portal_appointment_type_internal: "Interno",
  portal_appointment_type_medical: "Médico",
  portal_appointment_type_non_medical: "No médico",
  portal_care_path_control: "Control",
  portal_care_path_followup: "Seguimiento",
  portal_care_path_preventive: "Preventivo",
  portal_care_path_regular: "Habitual",
  portal_time_of_day_afternoon: "Tarde",
  portal_time_of_day_evening: "Noche",
  portal_time_of_day_flexible: "Flexible",
  portal_time_of_day_midday: "Mediodía",
  portal_time_of_day_morning: "Mañana",
  portal_order_phase_closure: "Cierre",
  portal_order_phase_discovery: "Aclaración",
  portal_order_phase_execution: "Ejecución",
  portal_order_phase_followup: "Seguimiento",
  portal_order_phase_intake: "Recepción",
  portal_concierge_kind_chauffeur: "Chófer",
  portal_concierge_kind_flight: "Vuelo",
  portal_concierge_kind_hotel: "Hotel",
  portal_concierge_kind_other: "Otro",
  portal_concierge_kind_transfer: "Traslado",
  portal_concierge_kind_translation_support: "Asistencia de intérprete",
  portal_concierge_kind_vip_terminal: "Terminal VIP",
  portal_concierge_source_appointment_bootstrap: "Plan de citas",
  portal_concierge_source_patient_portal: "Portal del paciente",
  portal_concierge_source_staff: "Equipo GMED",
  patient_invoice_service_type_cost_passthrough: "Gasto repercutido",
  patient_invoice_service_type_medical: "Médico",
  patient_invoice_service_type_non_medical: "No médico",
  patient_invoice_service_type_other: "Otro",
  patient_invoice_ledger_direction_expense: "Gasto",
  patient_invoice_ledger_direction_income: "Ingreso",
  patient_invoice_ledger_direction_revenue: "Facturación",
  patient_invoice_ledger_category_cost_passthrough_revenue: "Ingresos repercutidos",
  finance_accounting_category_patient_credit: "Saldo a favor del paciente",
  patient_invoice_ledger_category_provider_expense: "Gasto de proveedor",
  patient_invoice_ledger_category_service_revenue: "Ingresos por servicios",
  feedback_status_submitted: "Enviado",
  feedback_status_reviewed: "Revisado",
  feedback_status_archived: "Archivado",
};

function resolvePortalLang(lang?: PortalLang | string): PortalLang {
  return lang ? normalizePortalLang(lang, getLang()) : getPortalLang();
}

export function portalText(key: string, lang?: PortalLang | string): string {
  const resolved = resolvePortalLang(lang);
  if (resolved === "en" && PORTAL_EN_LABELS[key]) return PORTAL_EN_LABELS[key];
  if (resolved === "es" && PORTAL_ES_LABELS[key]) return PORTAL_ES_LABELS[key];
  return translateCatalog(resolved === "de" ? "de" : "ru").uiText[key] ?? key;
}

function portalTranslations(lang?: PortalLang | string) {
  const resolved = resolvePortalLang(lang);
  return translateCatalog(resolved === "de" ? "de" : "ru");
}

function portalEnumLabel(
  value: string | null | undefined,
  labelKeys: Partial<Record<string, TranslationKey>>,
  lang?: PortalLang | string,
) {
  const resolved = resolvePortalLang(lang);
  if (resolved === "en" || resolved === "es") {
    const table = resolved === "en" ? PORTAL_EN_LABELS : PORTAL_ES_LABELS;
    const normalized = value?.trim();
    if (!normalized) return table.common_not_set;
    const key = labelKeys[normalized];
    if (key && table[key]) return table[key];
    return table.common_unknown_value;
  }
  return formatEnumLabelFromKeys(value, labelKeys, portalTranslations(resolved));
}

const PORTAL_STATUS_LABEL_KEYS = {
  active: "portal_status_active",
  approved: "portal_status_approved",
  archived: "portal_status_archived",
  booked: "portal_status_booked",
  cancelled: "portal_status_cancelled",
  closed: "portal_status_closed",
  completed: "portal_status_completed",
  confirmed: "portal_status_confirmed",
  converted: "portal_status_converted",
  declined: "portal_status_declined",
  draft: "portal_status_draft",
  executed: "portal_status_executed",
  expired: "portal_status_expired",
  in_progress: "portal_status_in_progress",
  in_service: "portal_status_in_service",
  not_required: "portal_status_not_required",
  not_started: "portal_status_not_started",
  open: "portal_status_open",
  overdue: "portal_status_overdue",
  paid: "portal_status_paid",
  partially_paid: "portal_status_partially_paid",
  credited: "portal_status_credited",
  pending: "portal_status_pending",
  planned: "portal_status_planned",
  ready: "portal_status_ready",
  rejected: "portal_status_rejected",
  released: "portal_status_released",
  requested: "portal_status_requested",
  retention_hold: "portal_status_retention_hold",
  reviewed: "portal_status_reviewed",
  scheduled: "portal_status_scheduled",
  sent: "portal_status_sent",
  signed: "portal_status_signed",
  superseded: "portal_status_superseded",
  terminated: "portal_status_terminated",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_DOCUMENT_VALUE_LABEL_KEYS = {
  administrative: "portal_document_label_administrative",
  analyses: "portal_document_label_analyses",
  analysis: "portal_document_label_analyses",
  blood_results: "portal_document_label_analyses",
  clinical: "portal_document_label_clinical",
  clinic_correspondence: "portal_document_label_correspondence",
  clinic_letter: "portal_document_label_correspondence",
  conclusions: "portal_document_label_conclusions",
  contract: "portal_document_label_contract",
  correspondence: "portal_document_label_correspondence",
  discharge_report: "portal_document_label_discharge_report",
  general: "portal_document_label_general",
  identity: "portal_document_label_identity",
  imaging: "portal_document_label_imaging",
  insurance: "portal_document_label_insurance_document",
  insurance_document: "portal_document_label_insurance_document",
  invoice: "portal_document_label_invoice",
  invoice_pdf: "portal_document_label_invoice",
  invoices: "portal_document_label_invoice",
  lab: "portal_document_label_lab",
  medical: "portal_document_label_medical",
  medical_report: "portal_document_label_medical_report",
  payment_proof: "portal_document_label_payment_proof",
  provider_template: "portal_document_label_provider_instructions",
  provider_template_instruction: "portal_document_label_provider_instructions",
  report: "portal_document_label_medical_report",
  translated_letter: "portal_document_label_translation",
  translations: "portal_document_label_translation",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_DOCUMENT_SOURCE_LABEL_KEYS = {
  clinical_document_import: "documents_source_clinical_import",
  patient_portal: "portal_document_source_patient_portal",
  portal_release: "portal_document_source_portal_release",
  provider: "portal_document_source_provider",
  staff_workspace: "portal_document_source_staff_workspace",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_INVOICE_TYPE_LABEL_KEYS = {
  advance: "portal_invoice_type_advance",
  final: "portal_invoice_type_final",
  interim: "portal_invoice_type_interim",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_PRIVACY_REQUEST_LABEL_KEYS = {
  erasure: "portal_privacy_request_erasure",
  restriction: "portal_privacy_request_restriction",
  third_party_revoke: "portal_privacy_request_third_party_revoke",
  access: "portal_privacy_request_access",
  rectification: "portal_privacy_request_rectification",
  portability: "portal_privacy_request_portability",
  objection: "portal_privacy_request_objection",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_PRIVACY_SOURCE_LABEL_KEYS = {
  patient_request: "compliance_privacy_source_patient_request",
  admin_intake: "portal_privacy_source_staff_workspace",
  legal_hold: "compliance_privacy_source_legal_hold",
  patient_portal: "portal_privacy_source_patient_portal",
  staff_workspace: "portal_privacy_source_staff_workspace",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_RECOMMENDATION_TYPE_LABEL_KEYS = {
  consultation: "portal_recommendation_type_consultation",
  document: "portal_recommendation_type_document",
  follow_up: "portal_recommendation_type_follow_up",
  imaging: "portal_recommendation_type_imaging",
  lab_test: "portal_recommendation_type_lab_test",
  medication_review: "portal_recommendation_type_medication_review",
  other: "portal_recommendation_type_other",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_RECOMMENDATION_PRIORITY_LABEL_KEYS = {
  high: "portal_recommendation_priority_high",
  low: "portal_recommendation_priority_low",
  normal: "portal_recommendation_priority_normal",
  urgent: "portal_recommendation_priority_urgent",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_RECOMMENDATION_DECISION_LABEL_KEYS = {
  already_done: "portal_recommendation_decision_already_done",
  declined: "portal_recommendation_decision_declined",
  need_consultation: "portal_recommendation_decision_need_consultation",
  schedule: "portal_recommendation_decision_schedule",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_APPOINTMENT_TYPE_LABEL_KEYS = {
  internal: "portal_appointment_type_internal",
  medical: "portal_appointment_type_medical",
  non_medical: "portal_appointment_type_non_medical",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_CARE_PATH_LABEL_KEYS = {
  control: "portal_care_path_control",
  followup: "portal_care_path_followup",
  preventive: "portal_care_path_preventive",
  regular: "portal_care_path_regular",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_TIME_OF_DAY_LABEL_KEYS = {
  afternoon: "portal_time_of_day_afternoon",
  evening: "portal_time_of_day_evening",
  flexible: "portal_time_of_day_flexible",
  midday: "portal_time_of_day_midday",
  morning: "portal_time_of_day_morning",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_ORDER_PHASE_LABEL_KEYS = {
  closure: "portal_order_phase_closure",
  discovery: "portal_order_phase_discovery",
  execution: "portal_order_phase_execution",
  followup: "portal_order_phase_followup",
  intake: "portal_order_phase_intake",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_CONCIERGE_KIND_LABEL_KEYS = {
  chauffeur: "portal_concierge_kind_chauffeur",
  flight: "portal_concierge_kind_flight",
  hotel: "portal_concierge_kind_hotel",
  other: "portal_concierge_kind_other",
  transfer: "portal_concierge_kind_transfer",
  translation_support: "portal_concierge_kind_translation_support",
  vip_terminal: "portal_concierge_kind_vip_terminal",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_CONCIERGE_SOURCE_LABEL_KEYS = {
  appointment_bootstrap: "portal_concierge_source_appointment_bootstrap",
  patient_portal: "portal_concierge_source_patient_portal",
  staff: "portal_concierge_source_staff",
  staff_capture: "portal_concierge_source_staff",
  staff_workspace: "portal_concierge_source_staff",
} satisfies Partial<Record<string, TranslationKey>>;

const PATIENT_INVOICE_SERVICE_TYPE_LABEL_KEYS = {
  cost_passthrough: "patient_invoice_service_type_cost_passthrough",
  medical: "patient_invoice_service_type_medical",
  non_medical: "patient_invoice_service_type_non_medical",
  other: "patient_invoice_service_type_other",
} satisfies Partial<Record<string, TranslationKey>>;

const PATIENT_INVOICE_LEDGER_DIRECTION_LABEL_KEYS = {
  expense: "patient_invoice_ledger_direction_expense",
  income: "patient_invoice_ledger_direction_income",
  revenue: "patient_invoice_ledger_direction_revenue",
} satisfies Partial<Record<string, TranslationKey>>;

const PATIENT_INVOICE_LEDGER_CATEGORY_LABEL_KEYS = {
  cost_passthrough_revenue: "patient_invoice_ledger_category_cost_passthrough_revenue",
  patient_credit: "finance_accounting_category_patient_credit",
  provider_expense: "patient_invoice_ledger_category_provider_expense",
  service_revenue: "patient_invoice_ledger_category_service_revenue",
} satisfies Partial<Record<string, TranslationKey>>;

const PORTAL_FEEDBACK_STATUS_LABEL_KEYS = {
  submitted: "feedback_status_submitted",
  reviewed: "feedback_status_reviewed",
  archived: "feedback_status_archived",
} satisfies Partial<Record<string, TranslationKey>>;

export function portalNotSetLabel(lang?: PortalLang | string) {
  const resolved = resolvePortalLang(lang);
  if (resolved === "en") return PORTAL_EN_LABELS.common_not_set;
  if (resolved === "es") return PORTAL_ES_LABELS.common_not_set;
  return portalTranslations(resolved).common_not_set;
}

export function portalStatusLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_STATUS_LABEL_KEYS, lang);
}

export function documentCategoryLabel(value?: string | null, lang?: PortalLang | string) {
  return portalDocumentValueLabel(value, lang);
}

export function invoiceTypeLabel(value: string, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_INVOICE_TYPE_LABEL_KEYS, lang);
}

export function portalDocumentValueLabel(value?: string | null, lang?: PortalLang | string) {
  const resolved = resolvePortalLang(lang);
  if (value && !(value in PORTAL_DOCUMENT_VALUE_LABEL_KEYS)) {
    const catalogLang = resolved === "de" ? "de" : "ru";
    const known = knownDocumentCodeLabel(value, (key) => uiText(key, catalogLang));
    if (known) return known;
  }
  return portalEnumLabel(value, PORTAL_DOCUMENT_VALUE_LABEL_KEYS, resolved);
}

export function portalDocumentSourceLabel(
  source?: string | null,
  clinic?: string | null,
  lang?: PortalLang | string,
) {
  const resolved = resolvePortalLang(lang);
  if (!source || !(source in PORTAL_DOCUMENT_SOURCE_LABEL_KEYS)) {
    return clinic || portalText("portal_document_source_portal_release", resolved);
  }
  return portalEnumLabel(source, PORTAL_DOCUMENT_SOURCE_LABEL_KEYS, resolved);
}

export function portalOrderPhaseLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_ORDER_PHASE_LABEL_KEYS, lang);
}

export function privacyRequestSourceLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_PRIVACY_SOURCE_LABEL_KEYS, lang);
}

export function patientInvoiceServiceTypeLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PATIENT_INVOICE_SERVICE_TYPE_LABEL_KEYS, lang);
}

export function patientInvoiceLedgerDirectionLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PATIENT_INVOICE_LEDGER_DIRECTION_LABEL_KEYS, lang);
}

export function patientInvoiceLedgerCategoryLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PATIENT_INVOICE_LEDGER_CATEGORY_LABEL_KEYS, lang);
}

export function formatPortalDateTime(value?: string | null, lang?: PortalLang | string) {
  if (!value) return portalNotSetLabel(lang);
  return formatAppDateTime(value) || value;
}

export function formatPortalDate(value?: string | null, lang?: PortalLang | string) {
  if (!value) return portalNotSetLabel(lang);
  return formatAppDate(value) || value;
}

export function formatPortalFileSize(value?: number | null, lang?: PortalLang | string) {
  if (!value || value <= 0) return portalNotSetLabel(lang);
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatPortalCurrency(
  value: unknown,
  currency?: string | null,
  lang?: PortalLang | string,
) {
  if (value === null || value === undefined) return portalNotSetLabel(lang);
  return formatMoneyAmount(value, currency || "EUR");
}

export function privacyRequestLabel(value: string, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_PRIVACY_REQUEST_LABEL_KEYS, lang);
}

export function feedbackStatusLabel(status?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(status, PORTAL_FEEDBACK_STATUS_LABEL_KEYS, lang);
}

export function portalDocumentTypeLabels(
  art?: string | null,
  category?: string | null,
  lang?: PortalLang | string,
): string[] {
  const labels: string[] = [];
  for (const value of [art, category]) {
    if (!value?.trim()) continue;
    const label = portalDocumentValueLabel(value, lang);
    if (!labels.some((existing) => existing.toLowerCase() === label.toLowerCase())) {
      labels.push(label);
    }
  }
  return labels;
}

export function formatPortalAverage(value?: number | null, lang?: PortalLang | string) {
  if (typeof value !== "number" || Number.isNaN(value)) return portalNotSetLabel(lang);
  return value.toFixed(1).replace(".", ",");
}

export function npsBandLabel(value: number, lang?: PortalLang | string) {
  const resolved = resolvePortalLang(lang);
  if (resolved === "en" || resolved === "es") {
    const table = resolved === "en" ? PORTAL_EN_LABELS : PORTAL_ES_LABELS;
    if (value >= 9) return table.portal_nps_band_promoter;
    if (value >= 7) return table.portal_nps_band_passive;
    return table.portal_nps_band_detractor;
  }
  const translations = portalTranslations(resolved);
  if (value >= 9) return translations.portal_nps_band_promoter;
  if (value >= 7) return translations.portal_nps_band_passive;
  return translations.portal_nps_band_detractor;
}

export function recommendationTypeLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_RECOMMENDATION_TYPE_LABEL_KEYS, lang);
}

export function recommendationPriorityLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_RECOMMENDATION_PRIORITY_LABEL_KEYS, lang);
}

export function recommendationDecisionLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_RECOMMENDATION_DECISION_LABEL_KEYS, lang);
}

export function appointmentTypeLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_APPOINTMENT_TYPE_LABEL_KEYS, lang);
}

export function appointmentCarePathKindLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_CARE_PATH_LABEL_KEYS, lang);
}

export function appointmentTimeOfDayLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value || "flexible", PORTAL_TIME_OF_DAY_LABEL_KEYS, lang);
}

export function conciergeServiceKindLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_CONCIERGE_KIND_LABEL_KEYS, lang);
}

export function conciergeServiceSourceLabel(value?: string | null, lang?: PortalLang | string) {
  return portalEnumLabel(value, PORTAL_CONCIERGE_SOURCE_LABEL_KEYS, lang);
}

export const PORTAL_LANGUAGE_HELPERS = {
  appointmentCarePathKindLabel,
  appointmentTimeOfDayLabel,
  appointmentTypeLabel,
  conciergeServiceKindLabel,
  conciergeServiceSourceLabel,
  feedbackStatusLabel,
  formatPortalAverage,
  formatPortalCurrency,
  formatPortalDate,
  formatPortalDateTime,
  formatPortalFileSize,
  invoiceTypeLabel,
  npsBandLabel,
  patientInvoiceLedgerCategoryLabel,
  patientInvoiceLedgerDirectionLabel,
  portalDocumentTypeLabels,
  portalNotSetLabel,
  portalOrderPhaseLabel,
  portalStatusLabel,
  privacyRequestLabel,
  recommendationDecisionLabel,
  recommendationPriorityLabel,
  recommendationTypeLabel,
};

function buildPortalLabels(effectiveLang: PortalLang) {
  return {
    appointmentCarePathKindLabel: (value?: string | null) =>
      appointmentCarePathKindLabel(value, effectiveLang),
    appointmentTimeOfDayLabel: (value?: string | null) =>
      appointmentTimeOfDayLabel(value, effectiveLang),
    appointmentTypeLabel: (value?: string | null) => appointmentTypeLabel(value, effectiveLang),
    conciergeServiceKindLabel: (value?: string | null) =>
      conciergeServiceKindLabel(value, effectiveLang),
    conciergeServiceSourceLabel: (value?: string | null) =>
      conciergeServiceSourceLabel(value, effectiveLang),
    feedbackStatusLabel: (status?: string | null) => feedbackStatusLabel(status, effectiveLang),
    formatPortalAverage: (value?: number | null) => formatPortalAverage(value, effectiveLang),
    formatPortalCurrency: (value: unknown, currency?: string | null) =>
      formatPortalCurrency(value, currency, effectiveLang),
    formatPortalDate: (value?: string | null) => formatPortalDate(value, effectiveLang),
    formatPortalDateTime: (value?: string | null) => formatPortalDateTime(value, effectiveLang),
    formatPortalFileSize: (value?: number | null) => formatPortalFileSize(value, effectiveLang),
    invoiceTypeLabel: (value: string) => invoiceTypeLabel(value, effectiveLang),
    npsBandLabel: (value: number) => npsBandLabel(value, effectiveLang),
    patientInvoiceLedgerCategoryLabel: (value?: string | null) =>
      patientInvoiceLedgerCategoryLabel(value, effectiveLang),
    patientInvoiceLedgerDirectionLabel: (value?: string | null) =>
      patientInvoiceLedgerDirectionLabel(value, effectiveLang),
    portalDocumentTypeLabels: (art?: string | null, category?: string | null) =>
      portalDocumentTypeLabels(art, category, effectiveLang),
    portalNotSetLabel: () => portalNotSetLabel(effectiveLang),
    portalOrderPhaseLabel: (value?: string | null) =>
      portalOrderPhaseLabel(value, effectiveLang),
    portalStatusLabel: (value?: string | null) => portalStatusLabel(value, effectiveLang),
    privacyRequestLabel: (value: string) => privacyRequestLabel(value, effectiveLang),
    recommendationDecisionLabel: (value?: string | null) =>
      recommendationDecisionLabel(value, effectiveLang),
    recommendationPriorityLabel: (value?: string | null) =>
      recommendationPriorityLabel(value, effectiveLang),
    recommendationTypeLabel: (value?: string | null) =>
      recommendationTypeLabel(value, effectiveLang),
  };
}

export function usePortalLabels(explicitLang?: PortalLang | string) {
  const { lang } = useLang();
  const { portalLang } = usePortalLang();
  const user = useOptionalAuthUser();
  const effectiveLang: PortalLang = explicitLang
    ? normalizePortalLang(explicitLang, lang)
    : user?.role === "patient"
      ? portalLang
      : lang;

  return useMemo(() => buildPortalLabels(effectiveLang), [effectiveLang]);
}
