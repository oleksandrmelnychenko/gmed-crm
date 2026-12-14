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

export function indexAfterVisitDocuments<T extends AfterVisitDocument>(documents: readonly T[]) {
  const byAppointmentId = new Map<string, T[]>();
  const unsorted: T[] = [];
  for (const document of documents) {
    if (!document.is_medical || document.status === "archived" || isGmedOwnPaper(document)) {
      continue;
    }
    if (!document.appointment_id) {
      unsorted.push(document);
      continue;
    }
    const list = byAppointmentId.get(document.appointment_id);
    if (list) list.push(document);
    else byAppointmentId.set(document.appointment_id, [document]);
  }
  return { byAppointmentId, unsorted };
}

export function indexAfterVisitInvoices(invoices: readonly VisitInvoice[]) {
  const byAppointmentId = new Map<string, VisitInvoice[]>();
  const unsorted: VisitInvoice[] = [];
  const active: Array<{ invoice: VisitInvoice; appointmentIdSet: Set<string> }> = [];
  for (const invoice of invoices) {
    if (invoice.status === "cancelled") continue;
    const appointmentIdSet = new Set(invoice.appointment_ids);
    active.push({ invoice, appointmentIdSet });
    if (invoice.appointment_ids.length === 0) {
      unsorted.push(invoice);
      continue;
    }
    for (const appointmentId of appointmentIdSet) {
      const list = byAppointmentId.get(appointmentId);
      if (list) list.push(invoice);
      else byAppointmentId.set(appointmentId, [invoice]);
    }
  }
  return { byAppointmentId, unsorted, active };
}

export function buildNextVisitById(
  appointments: readonly OrderPipelineAppointment[],
): Map<string, OrderPipelineAppointment> {
  const key = (item: OrderPipelineAppointment) => `${item.date} ${item.time_start ?? ""}`;
  const activeSorted = appointments
    .filter((item) => item.status !== "cancelled")
    .sort((a, b) => key(a).localeCompare(key(b)));
  const byDoctor = new Map<string, OrderPipelineAppointment[]>();
  const byProvider = new Map<string, OrderPipelineAppointment[]>();
  for (const item of activeSorted) {
    if (item.doctor_id) {
      const list = byDoctor.get(item.doctor_id);
      if (list) list.push(item);
      else byDoctor.set(item.doctor_id, [item]);
    }
    if (item.provider_id) {
      const list = byProvider.get(item.provider_id);
      if (list) list.push(item);
      else byProvider.set(item.provider_id, [item]);
    }
  }
  const nextById = new Map<string, OrderPipelineAppointment>();
  for (const appointment of appointments) {
    const bucket = appointment.doctor_id
      ? byDoctor.get(appointment.doctor_id)
      : appointment.provider_id
        ? byProvider.get(appointment.provider_id)
        : undefined;
    if (!bucket || bucket.length === 0) continue;
    const targetKey = key(appointment);
    for (const candidate of bucket) {
      if (candidate.id !== appointment.id && key(candidate) > targetKey) {
        nextById.set(appointment.id, candidate);
        break;
      }
    }
  }
  return nextById;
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
