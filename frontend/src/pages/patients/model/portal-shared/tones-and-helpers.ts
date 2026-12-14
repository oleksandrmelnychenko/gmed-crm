import { STATUS_TONE } from "@/components/record-workspace/primitives/status-tones";
import { formatAppDate } from "@/lib/app-time-zone";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import type {
  PortalAppointmentItem,
  PortalConciergeServiceItem,
  PortalDocumentItem,
  PortalRecommendationItem,
  PortalRequestDateProblem,
  PortalUploadedDocumentItem,
} from "./types";

export function appointmentRequestStands(
  item: Pick<PortalRecommendationItem, "appointment_request_id" | "appointment_request_status">,
) {
  return Boolean(item.appointment_request_id) && !["cancelled", "rejected"].includes(item.appointment_request_status ?? "");
}

export function isOpenOwnServiceRequest(
  item: Pick<PortalConciergeServiceItem, "request_source" | "status">,
): boolean {
  return item.request_source === "patient_portal" && item.status === "planned";
}

export function portalServiceStatus(
  item: Pick<PortalConciergeServiceItem, "request_source" | "status">,
): string {
  return isOpenOwnServiceRequest(item) ? "requested" : item.status;
}

export function portalUpcomingServices<
  T extends Pick<PortalConciergeServiceItem, "status" | "starts_at">,
>(services: T[], limit = 4): T[] {
  const closed = (item: T) => item.status === "completed" || item.status === "cancelled";
  const time = (item: T) =>
    item.starts_at ? new Date(item.starts_at).getTime() : Number.POSITIVE_INFINITY;
  const open = services
    .filter((item) => !closed(item))
    .toSorted((left, right) => (time(left) === time(right) ? 0 : time(left) < time(right) ? -1 : 1));
  return [...open, ...services.filter(closed)].slice(0, Math.max(0, limit));
}

export function portalPreferredDateRange(
  from?: string | null,
  to?: string | null,
): { kind: "period" | "from" | "to"; value: string } {
  const start = from ? formatAppDate(from) || from : "";
  const end = to ? formatAppDate(to) || to : "";
  if (start && end) {
    return { kind: "period", value: start === end ? start : `${start} – ${end}` };
  }
  if (end) return { kind: "to", value: end };
  return { kind: "from", value: start };
}

export function portalRequestDateProblem(
  from: string | null | undefined,
  to: string | null | undefined,
  today: string,
): PortalRequestDateProblem | null {
  if (from && to && to < from) return "inverted";
  if ((from && from < today) || (to && to < today)) return "past";
  return null;
}

export const PORTAL_REQUEST_DATE_PROBLEM_KEYS: Record<PortalRequestDateProblem, string> = {
  inverted: "api_appointment_request_dates_inverted",
  past: "api_appointment_request_date_in_past",
};

export function portalRequestNeedsDateOrReason(
  from: string | null | undefined,
  to: string | null | undefined,
  reason: string | null | undefined,
): boolean {
  return !from?.trim() && !to?.trim() && !reason?.trim();
}

export const PORTAL_REQUEST_DATE_OR_REASON_KEY = "api_appointment_request_date_or_reason_required";

export function portalAppointmentPlaceLabel(
  item: Pick<PortalAppointmentItem, "provider_name" | "doctor_name" | "location">,
) {
  const place = [item.provider_name, item.doctor_name]
    .map((value) => value?.trim())
    .filter(Boolean)
    .join(" / ");
  return place || item.location?.trim() || "";
}

export function portalRecommendationDoctor(item: {
  source_doctor_name: string | null;
  source_doctor_title?: string | null;
}): string | null {
  return doctorNameWithTitle(item.source_doctor_title, item.source_doctor_name).trim() || null;
}

export function privacyStatusTone(status: string) {
  if (status === "executed" || status === "completed") return STATUS_TONE.success;
  if (status === "approved") return STATUS_TONE.info;
  if (status === "rejected") return STATUS_TONE.error;
  if (status === "retention_hold") return STATUS_TONE.warning;
  return STATUS_TONE.neutral;
}

export function feedbackStatusTone(status: string) {
  if (status === "reviewed") return STATUS_TONE.success;
  if (status === "archived") return STATUS_TONE.neutral;
  return STATUS_TONE.warning;
}

export function documentTone(item: PortalDocumentItem) {
  if (item.confirmed) return STATUS_TONE.success;
  if (item.requires_confirmation) return STATUS_TONE.warning;
  return STATUS_TONE.info;
}

export function uploadedDocumentTone(item: PortalUploadedDocumentItem) {
  if (item.art === "payment_proof") return STATUS_TONE.success;
  if (item.is_medical) return STATUS_TONE.error;
  return STATUS_TONE.neutral;
}

export function invoiceStatusTone(status: string) {
  if (status === "paid") return STATUS_TONE.success;
  if (status === "partially_paid") return STATUS_TONE.warning;
  if (status === "sent") return STATUS_TONE.info;
  if (status === "overdue" || status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.neutral;
}

export function recommendationStatusTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "declined" || status === "cancelled") return STATUS_TONE.error;
  if (status === "superseded") return STATUS_TONE.neutral;
  return STATUS_TONE.info;
}

export function nextActionTone(kind: string, priority?: string | null) {
  if (priority === "urgent" || priority === "high") return STATUS_TONE.error;
  if (kind === "invoice_payment" || kind === "package_approval") return STATUS_TONE.warning;
  if (kind === "document_confirmation") return STATUS_TONE.info;
  return STATUS_TONE.success;
}

export function translationRequestTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "cancelled") return STATUS_TONE.error;
  if (status === "in_progress") return STATUS_TONE.info;
  return STATUS_TONE.warning;
}

export function appointmentStatusTone(status: string) {
  if (status === "confirmed" || status === "completed") return STATUS_TONE.success;
  if (status === "planned" || status === "in_progress") return STATUS_TONE.info;
  if (status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.neutral;
}

export function appointmentRequestStatusTone(status: string) {
  if (status === "converted") return STATUS_TONE.success;
  if (status === "approved") return STATUS_TONE.info;
  if (status === "rejected" || status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.warning;
}

export function followupStatusTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "scheduled") return STATUS_TONE.info;
  if (status === "pending") return STATUS_TONE.warning;
  return STATUS_TONE.neutral;
}

export function conciergeServiceStatusTone(status: string) {
  if (status === "completed") return STATUS_TONE.success;
  if (status === "booked" || status === "confirmed" || status === "in_service") {
    return STATUS_TONE.info;
  }
  if (status === "cancelled") return STATUS_TONE.error;
  return STATUS_TONE.warning;
}
