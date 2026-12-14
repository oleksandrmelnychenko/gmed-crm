import type { OrderPipelineAppointment } from "./order-pipeline";

export type AfterVisitDocument = {
  id: string;
  appointment_id: string | null;
  auto_name: string | null;
  original_filename: string | null;
  is_medical: boolean;
  status: string;
  created_at: string;
  document_direction?: string | null;
  ursprung?: string | null;
};

function isGmedOwnPaper(document: AfterVisitDocument) {
  return document.document_direction === "outgoing" || (document.ursprung ?? "").startsWith("template:");
}

export type VisitInvoice = {
  id: string;
  external_invoice_number: string;
  invoice_date: string | null;
  amount_gross: string | number;
  currency: string;
  status: string;
  source_document_id: string | null;
  provider_name: string | null;
  appointment_ids: string[];
};

export type InterpreterState =
  | { kind: "approved" | "pending" | "rejected"; hours: number }
  | { kind: "waiting" }
  | { kind: "unassigned" }
  | { kind: "not_needed" };

export function visitsToCollect(
  appointments: readonly OrderPipelineAppointment[],
  today: string,
): OrderPipelineAppointment[] {
  return appointments
    .filter((appointment) => appointment.status !== "cancelled")
    .filter((appointment) => appointment.status === "completed" || appointment.date <= today)
    .sort((a, b) =>
      `${a.date} ${a.time_start ?? ""}`.localeCompare(`${b.date} ${b.time_start ?? ""}`),
    );
}

export function interpreterState(
  appointment: OrderPipelineAppointment,
  orderRequiresInterpreter = false,
): InterpreterState {
  if (appointment.report_status && appointment.report_hours != null) {
    return { kind: appointment.report_status, hours: appointment.report_hours };
  }
  if (appointment.interpreter_id && appointment.interpreter_response !== "declined") {
    return { kind: "waiting" };
  }
  const needed =
    appointment.interpreter_needed ??
    (appointment.appointment_type === "medical" && orderRequiresInterpreter);
  return needed ? { kind: "unassigned" } : { kind: "not_needed" };
}

export function nextVisitAfter(
  appointment: OrderPipelineAppointment,
  appointments: readonly OrderPipelineAppointment[],
): OrderPipelineAppointment | null {
  const key = (item: OrderPipelineAppointment) => `${item.date} ${item.time_start ?? ""}`;
  const sameDoctor = (item: OrderPipelineAppointment) =>
    appointment.doctor_id
      ? item.doctor_id === appointment.doctor_id
      : Boolean(appointment.provider_id) && item.provider_id === appointment.provider_id;
  return (
    appointments
      .filter(
        (item) =>
          item.id !== appointment.id &&
          item.status !== "cancelled" &&
          sameDoctor(item) &&
          key(item) > key(appointment),
      )
      .sort((a, b) => key(a).localeCompare(key(b)))[0] ?? null
  );
}

export function missingAfterVisit(
  documents: readonly AfterVisitDocument[],
  interpreter: InterpreterState,
  appointmentType: string = "medical",
): Array<"documents" | "report"> {
  const missing: Array<"documents" | "report"> = [];
  if (appointmentType === "medical" && documents.length === 0) missing.push("documents");
  if (interpreter.kind !== "approved" && interpreter.kind !== "not_needed") missing.push("report");
  return missing;
}

export function unsortedDocuments(documents: readonly AfterVisitDocument[]) {
  return documents.filter(
    (document) =>
      !document.appointment_id &&
      document.is_medical &&
      document.status !== "archived" &&
      !isGmedOwnPaper(document),
  );
}

export function documentsOf(documents: readonly AfterVisitDocument[], appointmentId: string) {
  return documents.filter(
    (document) =>
      document.appointment_id === appointmentId &&
      document.is_medical &&
      document.status !== "archived" &&
      !isGmedOwnPaper(document),
  );
}

export function invoicesOf(invoices: readonly VisitInvoice[], appointmentId: string) {
  return invoices.filter(
    (invoice) => invoice.status !== "cancelled" && invoice.appointment_ids.includes(appointmentId),
  );
}

export function unsortedInvoices(invoices: readonly VisitInvoice[]) {
  return invoices.filter((invoice) => invoice.appointment_ids.length === 0 && invoice.status !== "cancelled");
}

export function hoursLabel(hours: number, lang: string) {
  const value = hours.toLocaleString("de-DE", { maximumFractionDigits: 2 });
  return lang === "de" ? `${value} Std.` : `${value} ч`;
}

export function interpreterReportsTile(flow: {
  interpreter_required: boolean;
  interpreter_completed: number;
  interpreter_open?: number;
  approved_interpreter_reports: number;
}): { kind: "not_required" } | { kind: "count"; approved: number; visits: number | null } {
  const completed = flow.interpreter_completed ?? 0;
  const involved =
    flow.interpreter_required ||
    completed > 0 ||
    (flow.interpreter_open ?? 0) > 0 ||
    flow.approved_interpreter_reports > 0;
  if (!involved) return { kind: "not_required" };
  return {
    kind: "count",
    approved: flow.approved_interpreter_reports,
    visits: completed > 0 ? completed : null,
  };
}
