import { countryNameForDisplay } from "@/components/ui/country-select";
import { ApiRequestError } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";

import {
  identificationPersons,
  normalizeLeadIdentificationStatus,
  ownAccountPaymentLabel,
  qualifiedSignatureLabel,
  type IdentificationLabel,
  type IdentificationSubject,
  type LeadIdentificationStatus,
} from "@/pages/leads/model/lead-identification";
import {
  INVOICE_TO_VALUES,
  PAYER_RELATIONSHIP_KINDS,
  PAYER_TYPES,
  invoiceTaxLine,
  invoiceToLabel,
  payerRelationshipKindLabel,
  payerTypeLabel,
  type InvoiceTo,
  type PayerKind,
  type PayerRelationshipKind,
  type PayerType,
  type Tx,
} from "@/pages/leads/model/lead-payer";

export type { InvoiceTo, Tx };

export type PatientPayerSource = {
  lead_id: string;
  converted_at: string | null;
  declared_at: string | null;
};

export type PatientPayerDeclaration = {
  payer_kind: PayerKind;
  payer_type: PayerType | null;
  name: string | null;
  organisation_name: string | null;
  first_name: string | null;
  last_name: string | null;
  relationship_kind: PayerRelationshipKind | null;
  relationship: string | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  email: string | null;
  phone: string | null;
  contact_consent_at: string | null;
  payer_informed_at: string | null;
  payer_informed_via?: "link" | null;
  invoice_to?: InvoiceTo | null;
  invoice_name: string | null;
  invoice_address_supplement?: string | null;
  invoice_street: string | null;
  invoice_zip: string | null;
  invoice_city: string | null;
  invoice_country: string | null;
  invoice_email: string | null;
  invoice_vat_id: string | null;
  invoice_tax_number: string | null;
};

export type ContractingPartyRepresentative = {
  relation_id: string | null;
  related_patient_id: string | null;
  relation_type: string | null;
  name: string;
  email: string | null;
  address: string | null;
  is_default_payer: boolean;
};

export type PatientContractingParty = {
  kind: string;
  explicit: boolean;
  patient_id: string | null;
  patient_name: string | null;
  patient_is_minor: boolean;
  debtor_name: string | null;
  representatives: ContractingPartyRepresentative[];
};

export const INVOICE_RECIPIENT_SOURCES = [
  "head_order",
  "order",
  "default_payer",
  "payer_declaration",
  "invoice_address",
  "contracting_party",
  "none",
] as const;

export type InvoiceRecipientSource = (typeof INVOICE_RECIPIENT_SOURCES)[number];

export type PatientInvoiceRecipient = {
  source: InvoiceRecipientSource;
  entered_by?: "self" | "guardian" | "staff" | null;
  role: string | null;
  kind: string | null;
  name: string | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  email: string | null;
  payer_patient_relation_id: string | null;
  payer_patient_id: string | null;
  missing: string[];
  minor_without_payer: boolean;
};

export type PatientPayerOpenRequest = {
  lead_id: string;
  has_declaration: boolean;
};

export type PatientPayerSummary = {
  patient_id: string;
  patient_is_minor: boolean;
  source: PatientPayerSource | null;
  declaration: PatientPayerDeclaration | null;
  contracting_party: PatientContractingParty | null;
  invoice_recipient: PatientInvoiceRecipient | null;
  identification: LeadIdentificationStatus | null;
  open_request: PatientPayerOpenRequest | null;
};

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

const text = (value: unknown) => (typeof value === "string" && value.trim() ? value.trim() : null);

const stringList = (value: unknown) =>
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string" && item.trim() !== "")
    : [];

const PAYER_TYPE_SET = new Set<unknown>(PAYER_TYPES);
const PAYER_RELATIONSHIP_KIND_SET = new Set<unknown>(PAYER_RELATIONSHIP_KINDS);
const INVOICE_RECIPIENT_SOURCE_SET = new Set<unknown>(INVOICE_RECIPIENT_SOURCES);
const INVOICE_TO_VALUE_SET = new Set<unknown>(INVOICE_TO_VALUES);
const NORMALIZE_WHITESPACE_RE = /\s+/g;

function isPayerType(value: unknown): value is PayerType {
  return PAYER_TYPE_SET.has(value);
}

function isRelationshipKind(value: unknown): value is PayerRelationshipKind {
  return PAYER_RELATIONSHIP_KIND_SET.has(value);
}

function isRecipientSource(value: unknown): value is InvoiceRecipientSource {
  return INVOICE_RECIPIENT_SOURCE_SET.has(value);
}

function isInvoiceTo(value: unknown): value is InvoiceTo {
  return INVOICE_TO_VALUE_SET.has(value);
}

function normalizeSource(value: unknown): PatientPayerSource | null {
  const record = asRecord(value);
  const leadId = text(record?.lead_id);
  if (!record || !leadId) return null;
  return {
    lead_id: leadId,
    converted_at: text(record.converted_at),
    declared_at: text(record.declared_at),
  };
}

function normalizeDeclaration(value: unknown): PatientPayerDeclaration | null {
  const record = asRecord(value);
  if (!record) return null;
  const thirdParty = record.payer_kind === "third_party";
  const representative = record.payer_kind === "representative";
  const named = thirdParty || representative;
  const organisationName = thirdParty ? text(record.organisation_name) : null;
  const firstName = named ? text(record.first_name) : null;
  const lastName = named ? text(record.last_name) : null;
  const personName = [firstName, lastName].filter(Boolean).join(" ");
  return {
    payer_kind: thirdParty ? "third_party" : representative ? "representative" : "self",
    payer_type: thirdParty ? (isPayerType(record.payer_type) ? record.payer_type : "person") : null,
    name: named ? text(record.name) ?? organisationName ?? (personName || null) : null,
    organisation_name: organisationName,
    first_name: firstName,
    last_name: lastName,
    relationship_kind: named && isRelationshipKind(record.relationship_kind) ? record.relationship_kind : null,
    relationship: thirdParty ? text(record.relationship) : null,
    address_supplement: named ? text(record.address_supplement) : null,
    street: named ? text(record.street) : null,
    zip: named ? text(record.zip) : null,
    city: named ? text(record.city) : null,
    country: named ? text(record.country) : null,
    email: named ? text(record.email) : null,
    phone: named ? text(record.phone) : null,
    contact_consent_at: thirdParty ? text(record.contact_consent_at) : null,
    payer_informed_at: thirdParty ? text(record.payer_informed_at) : null,
    payer_informed_via: thirdParty && record.payer_informed_via === "link" ? "link" : null,
    ...(Object.hasOwn(record, "invoice_to") ? { invoice_to: isInvoiceTo(record.invoice_to) ? record.invoice_to : null } : {}),
    invoice_name: text(record.invoice_name),
    invoice_address_supplement: text(record.invoice_address_supplement),
    invoice_street: text(record.invoice_street),
    invoice_zip: text(record.invoice_zip),
    invoice_city: text(record.invoice_city),
    invoice_country: text(record.invoice_country),
    invoice_email: text(record.invoice_email),
    invoice_vat_id: text(record.invoice_vat_id),
    invoice_tax_number: text(record.invoice_tax_number),
  };
}

function normalizeRepresentatives(value: unknown): ContractingPartyRepresentative[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    const record = asRecord(item);
    if (!record) return [];
    const name = text(record.name) ?? "";
    const relationId = text(record.relation_id);
    if (!name && !relationId) return [];
    return [
      {
        relation_id: relationId,
        related_patient_id: text(record.related_patient_id),
        relation_type: text(record.relation_type),
        name,
        email: text(record.email),
        address: text(record.address),
        is_default_payer: record.is_default_payer === true,
      },
    ];
  });
}

function normalizeContractingParty(value: unknown): PatientContractingParty | null {
  const record = asRecord(value);
  if (!record) return null;
  return {
    kind: text(record.kind) ?? "patient",
    explicit: record.explicit === true,
    patient_id: text(record.patient_id),
    patient_name: text(record.patient_name),
    patient_is_minor: record.patient_is_minor === true,
    debtor_name: text(record.debtor_name),
    representatives: normalizeRepresentatives(record.representatives),
  };
}

function normalizeInvoiceRecipient(value: unknown): PatientInvoiceRecipient | null {
  const record = asRecord(value);
  if (!record) return null;
  return {
    source: isRecipientSource(record.source) ? record.source : "none",
    ...(record.entered_by === "self" || record.entered_by === "guardian" || record.entered_by === "staff"
      ? { entered_by: record.entered_by }
      : {}),
    role: text(record.role),
    kind: text(record.kind),
    name: text(record.name),
    address_supplement: text(record.address_supplement),
    street: text(record.street),
    zip: text(record.zip),
    city: text(record.city),
    country: text(record.country),
    email: text(record.email),
    payer_patient_relation_id: text(record.payer_patient_relation_id),
    payer_patient_id: text(record.payer_patient_id),
    missing: stringList(record.missing),
    minor_without_payer: record.minor_without_payer === true,
  };
}

function normalizeOpenRequest(value: unknown): PatientPayerOpenRequest | null {
  const record = asRecord(value);
  const leadId = text(record?.lead_id);
  if (!record || !leadId) return null;
  return { lead_id: leadId, has_declaration: record.has_declaration === true };
}

export function normalizePatientPayerSummary(value: unknown): PatientPayerSummary | null {
  const record = asRecord(value);
  if (!record) return null;
  return {
    patient_id: text(record.patient_id) ?? "",
    patient_is_minor: record.patient_is_minor === true,
    source: normalizeSource(record.source),
    declaration: normalizeDeclaration(record.declaration),
    contracting_party: normalizeContractingParty(record.contracting_party),
    invoice_recipient: normalizeInvoiceRecipient(record.invoice_recipient),
    identification: normalizeLeadIdentificationStatus(record.identification),
    open_request: normalizeOpenRequest(record.open_request),
  };
}

export function payerSummaryLoadFailure(error: unknown): "forbidden" | "error" {
  return error instanceof ApiRequestError && error.status === 403 ? "forbidden" : "error";
}

export function isThirdPartyPayer(
  declaration: PatientPayerDeclaration | null | undefined,
): declaration is PatientPayerDeclaration & { payer_kind: "third_party" } {
  return declaration?.payer_kind === "third_party";
}

export function isRepresentativePayer(declaration: PatientPayerDeclaration | null | undefined): boolean {
  return declaration?.payer_kind === "representative";
}

export function legacyPayingParent(summary: Pick<PatientPayerSummary, "patient_is_minor" | "declaration" | "contracting_party">): boolean {
  const declaration = summary.declaration;
  if (!summary.patient_is_minor || !isThirdPartyPayer(declaration) || declaration.payer_type !== "person") return false;
  const key = (value: string | null | undefined) => (value ?? "").trim().replace(NORMALIZE_WHITESPACE_RE, " ").toLowerCase();
  const email = key(declaration.email);
  const name = key(payerDisplayName(declaration));
  return (summary.contracting_party?.representatives ?? []).some((person) =>
    (email !== "" && key(person.email) === email) || (name !== "" && name !== "—" && key(person.name) === name));
}

export function payingParentOfParty(
  summary: Pick<PatientPayerSummary, "patient_is_minor" | "declaration" | "contracting_party">,
): ContractingPartyRepresentative | null {
  if (!summary.patient_is_minor || isThirdPartyPayer(summary.declaration)) return null;
  if (summary.declaration && payerDisplayName(summary.declaration) !== "—") return null;
  const representatives = summary.contracting_party?.representatives ?? [];
  return representatives.find((person) => person.is_default_payer)
    ?? (representatives.length === 1 ? representatives[0] : null);
}

export function whoPaysLabel(declaration: PatientPayerDeclaration | null, tx: Tx): string {
  if (!declaration) {
    return tx(
      "Декларация плательщика отсутствует (пациент создан без обращения)",
      "Keine Zahlererklärung (Patient ohne Anfrage angelegt)",
    );
  }
  if (isRepresentativePayer(declaration)) {
    return tx("Родитель / законный представитель", "Elternteil / gesetzlicher Vertreter");
  }
  if (!isThirdPartyPayer(declaration)) return tx("Пациент сам", "Patient selbst");
  return `${tx("Третье лицо", "Dritte/r")} — ${payerTypeLabel(declaration.payer_type ?? "person", tx)}`;
}

export function payerDisplayName(declaration: PatientPayerDeclaration): string {
  return declaration.name
    ?? declaration.organisation_name
    ?? ([declaration.first_name, declaration.last_name].filter(Boolean).join(" ") || "—");
}

export function payerRelationshipLabel(declaration: PatientPayerDeclaration, tx: Tx): string {
  const kind = declaration.relationship_kind;
  if (kind && kind !== "other") return payerRelationshipKindLabel(kind, tx);
  if (declaration.relationship) return declaration.relationship;
  return kind ? payerRelationshipKindLabel(kind, tx) : "—";
}

export type PostalAddressParts = {
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
};

export function postalAddressLine(parts: PostalAddressParts, lang: string): string {
  const locality = [parts.zip, parts.city].filter(Boolean).join(" ");
  const country = parts.country ? countryNameForDisplay(parts.country, lang) || parts.country : "";
  return [parts.address_supplement, parts.street, locality, country].filter(Boolean).join(", ") || "—";
}

export function contactLine(contact: { email: string | null; phone: string | null }): string {
  return [contact.email, contact.phone].filter(Boolean).join(" · ") || "—";
}

export function contactConsentLabel(declaration: PatientPayerDeclaration, tx: Tx): string {
  const day = declaration.contact_consent_at ? formatAppDate(declaration.contact_consent_at) : "";
  return day ? `${tx("дано", "erteilt am")} ${day}` : tx("не дано", "nicht erteilt");
}

export function payerInformedLabel(declaration: PatientPayerDeclaration, tx: Tx): string {
  const day = declaration.payer_informed_at ? formatAppDate(declaration.payer_informed_at) : "";
  if (!day) return tx("нет", "nein");
  if (declaration.payer_informed_via === "link") {
    return `${tx("да", "ja")}, ${day} · ${tx("принято плательщиком по ссылке", "vom Zahler im Link bestätigt")}`;
  }
  return `${tx("да", "ja")}, ${day}`;
}

export type InvoiceToStatement = {
  label: string;
  name: string | null;
  address: string | null;
  email: string | null;
};

export function invoiceToStatement(
  declaration: PatientPayerDeclaration | null | undefined,
  tx: Tx,
  lang: string,
  minor = false,
): InvoiceToStatement | null {
  if (!declaration || declaration.invoice_to === undefined) return null;
  const other = declaration.invoice_to === "other";
  const address = other
    ? postalAddressLine(
        {
          address_supplement: declaration.invoice_address_supplement,
          street: declaration.invoice_street,
          zip: declaration.invoice_zip,
          city: declaration.invoice_city,
          country: declaration.invoice_country,
        },
        lang,
      )
    : "—";
  return {
    label: invoiceToLabel(declaration.invoice_to, tx, minor),
    name: other ? declaration.invoice_name : null,
    address: address === "—" ? null : address,
    email: declaration.invoice_to === "payer" ? null : declaration.invoice_email,
  };
}

export function invoiceTaxStatement(declaration: PatientPayerDeclaration | null | undefined): string | null {
  return invoiceTaxLine(declaration) || null;
}

export function contractingPartyIsRepresentatives(party: PatientContractingParty): boolean {
  return party.kind === "legal_representatives";
}

export function contractingPartyLabel(party: PatientContractingParty, tx: Tx): string {
  if (!contractingPartyIsRepresentatives(party)) return tx("Пациент", "Patient");
  const named = party.representatives.map((person) => person.name).filter(Boolean);
  const names = party.representatives.length > 0
    ? (named.length > 1
        ? `${named.slice(0, -1).join(", ")}${tx(" и ", " und ")}${named[named.length - 1]}`
        : named[0] ?? party.debtor_name ?? "—")
    : tx("не указаны", "nicht erfasst");
  const label = party.representatives.length === 1
    ? tx("Законный представитель: ", "Gesetzliche Vertretung: ")
    : tx("Законные представители: ", "Gesetzliche Vertreter: ");
  return `${label}${names}`;
}

export function invoiceRecipientSourceNote(
  source: InvoiceRecipientSource,
  tx: Tx,
  enteredBy?: PatientInvoiceRecipient["entered_by"],
): string {
  const byStaff = enteredBy === "staff";
  switch (source) {
    case "payer_declaration":
      return byStaff
        ? tx("По данным обращения · внёс сотрудник", "Laut Anfrage · von Mitarbeitenden erfasst")
        : tx("По декларации плательщика", "Laut Zahlererklärung");
    case "invoice_address":
      return byStaff
        ? tx("Адрес для счетов по данным обращения · внёс сотрудник", "Rechnungsanschrift laut Anfrage · von Mitarbeitenden erfasst")
        : tx("Адрес для счетов по декларации", "Rechnungsanschrift laut Erklärung");
    case "default_payer":
      return tx("Плательщик по умолчанию", "Standardzahler");
    case "contracting_party":
      return tx("Сторона договора", "Vertragspartei");
    case "order":
    case "head_order":
      return tx("Из заказа", "Aus dem Auftrag");
    case "none":
      return tx("Пациент", "Patient");
  }
}

export function missingAddressPartLabel(part: string, tx: Tx): string {
  switch (part) {
    case "name":
      return tx("имя", "Name");
    case "street":
      return tx("улица", "Straße");
    case "zip":
      return tx("индекс", "PLZ");
    case "city":
      return tx("город", "Ort");
    case "country":
      return tx("страна", "Land");
    default:
      return part;
  }
}

export function missingAddressWarning(recipient: PatientInvoiceRecipient, tx: Tx): string | null {
  if (recipient.missing.length === 0) return null;
  const parts = recipient.missing.map((part) => missingAddressPartLabel(part, tx)).join(", ");
  return `${tx("Адрес неполный: ", "Adresse unvollständig: ")}${parts}`;
}

export function minorWithoutPayerWarning(tx: Tx): string {
  return tx(
    "Несовершеннолетний получит счёт — укажите плательщика",
    "Minderjährige/r als Empfänger – Zahler angeben",
  );
}

export function defaultPayerBadgeLabel(tx: Tx): string {
  return tx("плательщик по умолчанию", "Standardzahler");
}

export function conversionNote(source: PatientPayerSource, tx: Tx): string {
  const day = formatAppDate(source.converted_at ?? source.declared_at ?? "");
  if (!day) {
    return tx("Зафиксировано при конвертации обращения", "Bei der Umwandlung der Anfrage festgehalten");
  }
  return tx(
    `Зафиксировано при конвертации обращения ${day}`,
    `Bei der Umwandlung der Anfrage am ${day} festgehalten`,
  );
}

export function openRequestNote(tx: Tx): string {
  return tx(
    "Открыто новое обращение — плательщик уточняется в нём",
    "Eine neue Anfrage ist offen – der Zahler wird dort erfasst",
  );
}

export function openLeadLabel(tx: Tx): string {
  return tx("Открыть обращение", "Anfrage öffnen");
}

export function leadPath(leadId: string): string {
  return `/leads?lead=${encodeURIComponent(leadId)}`;
}

export type IdentificationLine = {
  subject: IdentificationSubject;
  name: string;
  detail: string;
  signature: IdentificationLabel;
  payment: IdentificationLabel;
  note: string;
};

export function identificationLines(status: LeadIdentificationStatus, tx: Tx): IdentificationLine[] {
  return identificationPersons(status, tx).map((person) => ({
    subject: person.subject,
    name: person.role,
    detail: person.detail,
    signature: qualifiedSignatureLabel(person.person, tx),
    payment: ownAccountPaymentLabel(person.person, tx, person.paymentExpected, person.paidByThirdParty),
    note: person.note,
  }));
}
