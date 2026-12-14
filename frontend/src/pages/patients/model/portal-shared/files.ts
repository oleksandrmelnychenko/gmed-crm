import { apiFetchFile } from "@/lib/api";
import { trackSessionWindow } from "@/lib/session-bound-resources";
import {
  createPreviewObjectUrlFromFile,
  type DocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";
import { portalText } from "./labels";
import type { PortalDunningLetter } from "./types";

async function fetchPortalBlob(path: string) {
  const { blob } = await apiFetchFile(path);
  return blob;
}

const BLOB_REVOKE_DELAY_MS = 60_000;

function isStandalonePwa(): boolean {
  return (
    (typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(display-mode: standalone)").matches) ||
    Boolean(
      typeof window !== "undefined" &&
        (window.navigator as Navigator & { standalone?: boolean }).standalone,
    )
  );
}

function downloadBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename || "document";
  link.rel = "noopener noreferrer";
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), BLOB_REVOKE_DELAY_MS);
}

function openBlobPreview(blob: Blob, previewWindow?: Window | null) {
  const pdfBlob = new Blob([blob], { type: "application/pdf" });
  const targetWindow =
    previewWindow !== undefined ? previewWindow : window.open("", "_blank");
  if (!targetWindow || targetWindow.closed) {
    throw new Error(portalText("patients_portal_allow_pop_ups_to_preview_the_pdf"));
  }
  try {
    targetWindow.opener = null;
  } catch {
    void 0;
  }
  trackSessionWindow(targetWindow);
  const url = URL.createObjectURL(pdfBlob);
  targetWindow.location.href = url;
  window.setTimeout(() => URL.revokeObjectURL(url), BLOB_REVOKE_DELAY_MS);
}

export async function createPortalDocumentPreview(
  id: string,
): Promise<DocumentPreviewObjectUrl> {
  const file = await apiFetchFile(`/me/documents/${id}/download`, { cache: "no-store" });
  return createPreviewObjectUrlFromFile(file);
}

export async function createPortalUploadPreview(
  id: string,
): Promise<DocumentPreviewObjectUrl> {
  const file = await apiFetchFile(`/me/documents/uploads/${id}/download`, { cache: "no-store" });
  return createPreviewObjectUrlFromFile(file);
}

export async function downloadPortalDocument(id: string, filename: string) {
  const blob = await fetchPortalBlob(`/me/documents/${id}/download`);
  downloadBlob(blob, filename);
}

export async function downloadPortalUpload(id: string, filename: string) {
  const blob = await fetchPortalBlob(`/me/documents/uploads/${id}/download`);
  downloadBlob(blob, filename);
}

export async function downloadPortalInvoicePdf(id: string, filename: string) {
  const blob = await fetchPortalBlob(`/me/invoices/${id}/pdf`);
  downloadBlob(blob, filename || "invoice.pdf");
}

export async function downloadPortalStornoPdf(invoiceId: string, invoiceNumber: string) {
  const blob = await fetchPortalBlob(`/me/invoices/${invoiceId}/storno/pdf`);
  downloadBlob(blob, `STORNORECHNUNG-${invoiceNumber || invoiceId}.pdf`);
}

export async function downloadPortalCreditNotePdf(
  invoiceId: string,
  creditNoteId: string,
  documentNumber: string,
) {
  const blob = await fetchPortalBlob(`/me/invoices/${invoiceId}/credit-notes/${creditNoteId}/pdf`);
  downloadBlob(blob, `RECHNUNGSKORREKTUR-${documentNumber || creditNoteId}.pdf`);
}

export async function openPortalInvoicePdf(id: string, filename = "invoice.pdf") {
  if (isStandalonePwa()) {
    const blob = await fetchPortalBlob(`/me/invoices/${id}/pdf`);
    downloadBlob(new Blob([blob], { type: "application/pdf" }), filename);
    return;
  }
  const previewWindow = window.open("", "_blank");
  if (!previewWindow) {
    throw new Error(portalText("patients_portal_allow_pop_ups_to_preview_the_pdf"));
  }
  try {
    previewWindow.opener = null;
  } catch {
    void 0;
  }
  let blob: Blob;
  try {
    blob = await fetchPortalBlob(`/me/invoices/${id}/pdf`);
  } catch (error) {
    if (!previewWindow.closed) {
      previewWindow.close();
    }
    throw error;
  }
  openBlobPreview(blob, previewWindow);
}

export async function downloadPortalDunningLetter(
  invoiceId: string,
  letter: Pick<PortalDunningLetter, "id" | "file_name">,
) {
  const blob = await fetchPortalBlob(`/me/invoices/${invoiceId}/dunning/${letter.id}/pdf`);
  downloadBlob(blob, letter.file_name || "mahnung.pdf");
}
