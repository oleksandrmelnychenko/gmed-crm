export type IdentityRecognitionStatus = "verified" | "unverified" | "not_found";

export type IdentityRecognitionChecks = {
  document_number: boolean;
  birth_date: boolean;
  valid_until: boolean;
  composite: boolean;
};

export type IdentityRecognitionHolder = {
  last_name: string | null;
  first_name: string | null;
  date_of_birth: string | null;
  legal_sex: string | null;
  citizenship: string | null;
};

export type IdentityRecognition = {
  status: IdentityRecognitionStatus;
  format: string | null;
  checks: IdentityRecognitionChecks;
  namesTruncated: boolean;
  document: {
    type: string;
    number: string;
    country: string;
    validUntil: string;
    issuedOn: string;
    authority: string;
  };
  visual: {
    issuedOnConfirmed: boolean;
    authorityConfident: boolean;
  };
  holder: IdentityRecognitionHolder;
};

const RECOGNIZED_DOCUMENT_TYPES: readonly string[] = ["passport", "id_card", "residence_permit"];

const text = (value: unknown) => (typeof value === "string" ? value.trim() : "");
const textOrNull = (value: unknown) => text(value) || null;
const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
const dateKey = (value: unknown) => (/^\d{4}-\d{2}-\d{2}$/.test(text(value)) ? text(value) : "");

export function normalizeIdentityRecognition(raw: unknown): IdentityRecognition | null {
  const answer = record(raw);
  const status = text(answer.status);
  if (status !== "verified" && status !== "unverified" && status !== "not_found") return null;
  const document = record(answer.document);
  const holder = record(answer.holder);
  const checks = record(answer.checks);
  const visual = record(answer.visual);
  const type = text(document.id_document_type);
  return {
    status,
    format: textOrNull(answer.format),
    checks: {
      document_number: checks.document_number === true,
      birth_date: checks.birth_date === true,
      valid_until: checks.valid_until === true,
      composite: checks.composite === true,
    },
    namesTruncated: answer.names_truncated === true,
    document: {
      type: RECOGNIZED_DOCUMENT_TYPES.includes(type) ? type : "",
      number: text(document.id_document_number).split(/\s+/).filter(Boolean).join(" ").toUpperCase(),
      country: text(document.id_issuing_country).toUpperCase(),
      validUntil: dateKey(document.id_valid_until),
      issuedOn: dateKey(document.id_issued_on),
      authority: text(document.id_issuing_authority).split(/\s+/).filter(Boolean).join(" ").slice(0, 200),
    },
    visual: {
      issuedOnConfirmed: visual.issued_on_confirmed === true,
      authorityConfident: visual.issuing_authority_confident === true,
    },
    holder: {
      last_name: textOrNull(holder.last_name),
      first_name: textOrNull(holder.first_name),
      date_of_birth: dateKey(holder.date_of_birth) || null,
      legal_sex: textOrNull(holder.legal_sex),
      citizenship: textOrNull(holder.citizenship)?.toUpperCase() ?? null,
    },
  };
}
