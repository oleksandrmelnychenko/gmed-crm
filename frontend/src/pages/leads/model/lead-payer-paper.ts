import { formatAppDate } from "@/lib/app-time-zone";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { PayerDocument } from "@/pages/payer-link/payer-link-api";

import type { Tx } from "./lead-payer";

export type PayerIdentificationStatus = {
  required: boolean;
  identified: boolean;
  statement_sent: boolean;
  self_disclosure_signed: boolean;
  identity_document: boolean;
  statement_by_staff?: boolean;
  payer_since?: string | null;
  papers_predate_payer?: boolean;
};

export const PAYER_PAPER_PATH_ID = "lead-wizard-payer-paper-path";

export const PAYER_ID_DOCUMENT_TYPES = ["passport", "id_card", "residence_permit"] as const;

export type PayerIdDocumentType = (typeof PAYER_ID_DOCUMENT_TYPES)[number];

export type PayerIdentityFields = {
  type: PayerIdDocumentType | "";
  number: string;
  issuingCountry: string;
  validUntil: string;
  holder?: string;
  registerExtract?: boolean;
};

export const EMPTY_PAYER_IDENTITY_FIELDS: PayerIdentityFields = {
  type: "",
  number: "",
  issuingCountry: "",
  validUntil: "",
  holder: "",
  registerExtract: false,
};

const ID_DOCUMENT_TYPE_DE: Record<PayerIdDocumentType, string> = {
  passport: "Reisepass",
  id_card: "Personalausweis",
  residence_permit: "Aufenthaltstitel",
};

export function payerIdDocumentTypeLabel(type: PayerIdDocumentType, tx: Tx): string {
  switch (type) {
    case "passport":
      return tx("Паспорт", "Reisepass");
    case "id_card":
      return tx("ID-карта", "Personalausweis");
    case "residence_permit":
      return tx("Вид на жительство", "Aufenthaltstitel");
  }
}

export function payerIdentityNotes(fields: PayerIdentityFields): string | null {
  const parts: string[] = [];
  const holder = fields.holder?.trim() ?? "";
  if (fields.registerExtract) return holder ? `Handelsregisterauszug, vorgelegt von ${holder}` : "Handelsregisterauszug";
  const number = fields.number.trim();
  const kind = fields.type ? ID_DOCUMENT_TYPE_DE[fields.type] : "";
  if (kind || number) parts.push([kind || "Ausweisdokument", number ? `Nr. ${number}` : ""].filter(Boolean).join(" "));
  const country = fields.issuingCountry.trim().toUpperCase();
  if (country) parts.push(`Ausstellungsstaat ${country}`);
  if (fields.validUntil) parts.push(`gültig bis ${formatAppDate(fields.validUntil)}`);
  if (holder) parts.push(`Inhaber/in ${holder}`);
  return parts.length > 0 ? parts.join(", ") : null;
}

export function payerIdentityDocumentName(payerName: string, fields: PayerIdentityFields, organisation = false): string {
  const name = payerName.trim();
  if (!organisation) return name ? `Ausweisdokument – Zahler/in ${name}` : "Ausweisdokument – Zahler/in";
  const payer = name ? ` – Zahler/in ${name}` : " – Zahler/in";
  if (fields.registerExtract) return `Handelsregisterauszug${payer}`;
  const holder = fields.holder?.trim();
  return `Ausweisdokument – vertretungsberechtigte Person${holder ? ` ${holder}` : ""}${name ? ` für Zahler/in ${name}` : ""}`;
}

export function payerIdentityUploadForm(
  leadId: string,
  file: File,
  payerName: string,
  fields: PayerIdentityFields,
  organisation = false,
): FormData {
  const form = new FormData();
  form.set("file", file);
  form.set("lead_id", leadId);
  form.set("art", "payer_identity");
  form.set("category", "identity");
  form.set("auto_name", payerIdentityDocumentName(payerName, fields, organisation));
  form.set("document_direction", "incoming");
  form.set("access_category", "internal");
  form.set("visibility", "internal");
  form.set("is_medical", "false");
  form.set("source_person", "payer");
  form.set("ursprung", "staff_paper_path");
  const notes = payerIdentityNotes(fields);
  if (notes) form.set("notes", notes);
  return form;
}

export function paperSelfDisclosurePayload(leadId: string, replaceDocumentId?: string | null) {
  return {
    template_id: "payer_self_disclosure",
    lead_id: leadId,
    paper_form: true,
    ...(replaceDocumentId ? { replace_document_id: replaceDocumentId } : {}),
    language: "de",
    document_language: "de",
    document_direction: "outgoing",
    document_variant: "original",
    status: "active",
  };
}

const usable = (document: DocumentItem) =>
  document.status !== "archived" && !document.file_deleted_at;

export function payerPaperDocuments(allDocuments: readonly DocumentItem[], payerSince?: string | null): {
  selfDisclosure: DocumentItem | null;
  identity: DocumentItem[];
  previous: DocumentItem[];
} {
  const since = payerSince ? Date.parse(payerSince) : Number.NaN;
  const ofPreviousPayer = (document: DocumentItem) =>
    Date.parse(document.signed_at ?? document.created_at ?? "") < since;
  const newestFirst = (left: DocumentItem, right: DocumentItem) => (right.created_at ?? "").localeCompare(left.created_at ?? "");
  const disclosures = allDocuments.filter((document) => usable(document) && document.is_latest_version
    && (document.generated_template_id === "payer_self_disclosure" || document.art === "payer_self_disclosure"));
  const identities = allDocuments.filter((document) => usable(document) && document.art === "payer_identity");
  const selfDisclosure = disclosures.filter((document) => !ofPreviousPayer(document)).sort(newestFirst)[0] ?? null;
  const identity = identities.filter((document) => !ofPreviousPayer(document)).sort(newestFirst);
  const previous = [...disclosures, ...identities].filter(ofPreviousPayer);
  return { selfDisclosure, identity, previous };
}

export function payerPapersPredateText(tx: Tx): string {
  return tx(
    "Эти бумаги оформлены до смены плательщика",
    "Diese Unterlagen stammen aus der Zeit vor dem Zahlerwechsel",
  );
}

export function payerPreviousPapersLine(tx: Tx): { tone: "warning"; text: string } {
  return {
    tone: "warning",
    text: tx(
      "Бумаги ниже относятся к прежнему плательщику. Следующий шаг: отправьте новому плательщику ссылку или возьмите у него Selbstauskunft и документ",
      "Die Papiere unten gehören zum früheren Zahler. Nächster Schritt: dem neuen Zahler den Link senden oder Selbstauskunft und Ausweis von ihm einholen",
    ),
  };
}

export function payerNotIdentifiedHint(tx: Tx): string {
  return tx(
    "Заполните анкету плательщика по ссылке или загрузите подписанную на бумаге Selbstauskunft и документ плательщика",
    "Fragebogen des Zahlers über den Link ausfüllen lassen oder die auf Papier unterschriebene Selbstauskunft und den Ausweis des Zahlers hochladen",
  );
}

export function payerIdentificationLine(
  identification: PayerIdentificationStatus | null | undefined,
  tx: Tx,
): { tone: "success" | "warning" | "neutral"; text: string } | null {
  if (!identification) return null;
  if (identification.identified) {
    return { tone: "success", text: tx("Плательщик идентифицирован", "Zahler/in identifiziert") };
  }
  if (identification.required) return { tone: "warning", text: payerNotIdentifiedHint(tx) };
  return {
    tone: "neutral",
    text: tx(
      "Идентификация плательщика при текущем уровне риска не требуется",
      "Identifizierung des Zahlers bei der aktuellen Risikostufe nicht erforderlich",
    ),
  };
}

export function normalizePayerIdentification(value: unknown): PayerIdentificationStatus | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  return {
    required: record.required === true,
    identified: record.identified === true,
    statement_sent: record.statement_sent === true,
    self_disclosure_signed: record.self_disclosure_signed === true,
    identity_document: record.identity_document === true,
    statement_by_staff: record.statement_by_staff === true,
    ...(typeof record.payer_since === "string" ? { payer_since: record.payer_since } : {}),
    ...(record.papers_predate_payer === true ? { papers_predate_payer: true } : {}),
  };
}

export function payerPaperPathDerived(
  identification: PayerIdentificationStatus | null | undefined,
  paperDocumentCount: number,
  linkSubmitted: boolean,
): boolean {
  if (!identification) return false;
  if (identification.statement_by_staff) return true;
  if (identification.statement_sent || linkSubmitted) return false;
  return identification.self_disclosure_signed || paperDocumentCount > 0;
}

export function payerIdentityAnswersPatch(fields: PayerIdentityFields): Record<string, string> {
  const patch: Record<string, string> = {};
  if (fields.registerExtract) return patch;
  if (fields.type) patch.id_document_type = fields.type;
  const number = fields.number.trim();
  if (number) patch.id_document_number = number;
  const country = fields.issuingCountry.trim().toUpperCase();
  if (country) patch.id_issuing_country = country;
  if (fields.validUntil) patch.id_valid_until = fields.validUntil;
  return patch;
}

export function withPaperIdentityCopies<Questionnaire extends { identity_documents: PayerDocument[] | null }>(
  questionnaire: Questionnaire,
  copies: readonly DocumentItem[],
): Questionnaire {
  const listed = questionnaire.identity_documents ?? [];
  const known = new Set(listed.map((document) => document.id));
  const added: PayerDocument[] = copies
    .filter((document) => !known.has(document.id))
    .map((document) => ({
      id: document.id,
      file_name: document.original_filename || document.auto_name || null,
      size_bytes: document.file_size ?? null,
      mime_type: document.mime_type ?? null,
      uploaded_at: document.created_at ?? null,
      reviewed: true,
      can_delete: false,
      register_extract: (document.notes ?? "").startsWith("Handelsregisterauszug"),
    }));
  if (added.length === 0) return questionnaire;
  return { ...questionnaire, identity_documents: [...listed, ...added] };
}
