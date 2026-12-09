import { apiFetch } from "@/lib/api";
import type { InvoiceImportFields, InvoiceImportPreview, InvoiceImportScope } from "../model/import-model";
import { importMoneyCents } from "../model/import-model";

export function parseInvoiceFile(file: File, signal: AbortSignal) {
  return apiFetch<InvoiceImportPreview>("/invoices/import-preview", {
    method: "POST", headers: { "Content-Type": file.type }, body: file,
    signal, timeoutMs: 225_000,
  });
}

export function uploadInvoiceSource(
  file: File,
  scope: InvoiceImportScope,
  patientId: string,
  orderId: string,
  fields: InvoiceImportFields,
) {
  const body = new FormData();
  body.set("file", file);
  body.set("invoice_scope", scope);
  if (scope === "patient_order") {
    body.set("patient_id", patientId);
    if (orderId) body.set("order_id", orderId);
  }
  body.set("auto_name", fields.external_invoice_number.trim());
  body.set("source_institution", fields.supplier_name.trim());
  if (fields.invoice_date) body.set("document_date", fields.invoice_date);
  if (fields.due_date) body.set("payment_due_date", fields.due_date);
  return apiFetch<{ id: string }>("/invoices/import-document", { method: "POST", body, timeoutMs: 120_000 });
}

export function discardInvoiceImportSource(documentId: string) {
  return apiFetch<{ ok: boolean }>(`/documents/${documentId}/delete`, {
    method: "POST",
    body: JSON.stringify({ reason: "Replaced before invoice import completion" }),
  });
}

export function confirmCompanyInvoiceImport(
  documentId: string,
  fields: InvoiceImportFields,
  notes: string,
  providerId?: string,
) {
  return apiFetch<{ id: string }>("/external-invoices/company", {
    method: "POST",
    body: JSON.stringify({
      source_document_id: documentId,
      supplier_name: fields.supplier_name.trim(),
      provider_id: providerId || null,
      external_invoice_number: fields.external_invoice_number.trim(),
      invoice_date: fields.invoice_date || null,
      due_date: fields.due_date || null,
      amount_net: importMoneyCents(fields.amount_net)! / 100,
      amount_vat: importMoneyCents(fields.amount_vat)! / 100,
      amount_gross: importMoneyCents(fields.amount_gross)! / 100,
      currency: fields.currency.trim().toUpperCase(),
      notes: notes.trim() || null,
    }),
  });
}

export function confirmInvoiceImport(
  documentId: string, patientId: string, orderId: string, fields: InvoiceImportFields, notes: string,
  providerId?: string, orderServiceId?: string,
) {
  const path = orderId ? `/orders/${orderId}/external-invoices` : `/patients/${patientId}/external-invoices`;
  return apiFetch<{ id: string }>(path, {
    method: "POST", body: JSON.stringify({
      patient_id: patientId, source_document_id: documentId,
      // The order service the supplier cost belongs to: a cost of a service
      // billed to the patient is GMED's cost only, never a second patient
      // receivable (owner 2026-09-25 #10, QA E-3 2026-11-30).
      order_leistung_id: (orderId && orderServiceId) || null,
      provider_id: providerId || null, supplier_name: fields.supplier_name.trim() || null,
      external_invoice_number: fields.external_invoice_number.trim(),
      invoice_date: fields.invoice_date || null, due_date: fields.due_date || null,
      amount_net: importMoneyCents(fields.amount_net)! / 100,
      amount_vat: importMoneyCents(fields.amount_vat)! / 100,
      amount_gross: importMoneyCents(fields.amount_gross)! / 100,
      currency: fields.currency.trim().toUpperCase(), status: "received", paid_by: "unpaid",
      service_delivered: false,
      // The supplier travels in supplier_name; the note holds only what staff
      // typed (QA 2026-12-08 T5-34: the supplier name was repeated in it).
      notes: notes.trim() || null,
    }),
  });
}
