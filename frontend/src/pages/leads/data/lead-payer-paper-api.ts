import { fetchDocuments, generateDocument, uploadDocument } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";

import {
  paperSelfDisclosurePayload,
  payerIdentityUploadForm,
  type PayerIdentityFields,
} from "../model/lead-payer-paper";

export function fetchPayerPaperDocuments(leadId: string): Promise<DocumentItem[]> {
  return fetchDocuments(`/documents?lead_id=${encodeURIComponent(leadId)}`);
}

export function uploadPayerIdentity(leadId: string, file: File, payerName: string, fields: PayerIdentityFields, organisation = false) {
  return uploadDocument(payerIdentityUploadForm(leadId, file, payerName, fields, organisation));
}

export function generatePaperSelfDisclosure(leadId: string, replaceDocumentId?: string | null) {
  return generateDocument(paperSelfDisclosurePayload(leadId, replaceDocumentId));
}
