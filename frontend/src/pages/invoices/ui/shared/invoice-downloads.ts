import {
  fetchAccountingLedgerExportBlob,
  fetchCreditNotePdfBlob,
  fetchCreditNoteZugferdXmlBlob,
  fetchDunningLetterBlob,
  fetchInvoicePdfBlob,
  fetchInvoiceZugferdXmlBlob,
} from "../../data/invoice-api";

export function isStandalonePwa(): boolean {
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

export function liveSearchParams() {
  return new URLSearchParams(window.location.search);
}

export function triggerBlobDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export async function downloadInvoicePdf(
  invoiceId: string,
  filename: string,
  fallbackFilename: string,
) {
  const blob = await fetchInvoicePdfBlob(invoiceId);
  triggerBlobDownload(blob, filename || fallbackFilename);
}

export async function downloadCreditNotePdf(
  invoiceId: string,
  creditNoteId: string,
  documentNumber: string,
) {
  const blob = await fetchCreditNotePdfBlob(invoiceId, creditNoteId);
  triggerBlobDownload(blob, `RECHNUNGSKORREKTUR-${documentNumber || creditNoteId}.pdf`);
}

export async function downloadCreditNoteZugferdXml(
  invoiceId: string,
  creditNoteId: string,
  documentNumber: string,
) {
  const blob = await fetchCreditNoteZugferdXmlBlob(invoiceId, creditNoteId);
  triggerBlobDownload(blob, `${documentNumber || creditNoteId}-factur-x.xml`);
}

export async function downloadDunningLetter(
  invoiceId: string,
  dunningEventId: string,
  filename: string,
) {
  const blob = await fetchDunningLetterBlob(invoiceId, dunningEventId);
  triggerBlobDownload(blob, filename);
}

export async function downloadInvoiceZugferdXml(invoiceId: string, invoiceNumber: string) {
  const blob = await fetchInvoiceZugferdXmlBlob(invoiceId);
  triggerBlobDownload(blob, `${invoiceNumber || "invoice"}-factur-x.xml`);
}

export async function downloadAccountingLedgerExport(year: string, currency: string) {
  const blob = await fetchAccountingLedgerExportBlob(year, currency);
  triggerBlobDownload(blob, `accounting-ledger-${year}.csv`);
}
