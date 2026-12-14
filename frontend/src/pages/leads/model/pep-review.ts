export const PEP_SUBJECT_PATIENT = "patient";
export const PEP_SUBJECT_PAYER = "payer";

export const representativePepSubject = (id: string) => `representative:${id}`;

export type PepReviewEntry = {
  checked: boolean;
  isPep: boolean;
  checkedOn: string | null;
  checkedBy: string | null;
};

export type PepReviews = Record<string, PepReviewEntry>;

export type PepPersonAnswers = {
  pepSelf: boolean | null;
  pepRelated: boolean | null;
  sanctionsLinks: boolean | null;
};

export type PepPersonKind = "patient" | "representative" | "payer";

export type PepPerson = {
  subject: string;
  kind: PepPersonKind;
  name: string;
  role: string | null;
  answers: PepPersonAnswers;
  review: PepReviewEntry;
};

export type PatientPepReviewFields = {
  pepContractPartner: boolean;
  pepBeneficialOwner: boolean;
  pepStatusChecked: boolean;
  pepReviews: PepReviews;
};

const blankEntry = (): PepReviewEntry => ({ checked: false, isPep: false, checkedOn: null, checkedBy: null });

const text = (value: unknown) => (typeof value === "string" && value.trim() ? value.trim() : null);
const answer = (value: boolean | null | undefined) => (typeof value === "boolean" ? value : null);

export function parsePepReviews(value: unknown): PepReviews {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const reviews: PepReviews = {};
  for (const [subject, raw] of Object.entries(value as Record<string, unknown>)) {
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) continue;
    const entry = raw as Record<string, unknown>;
    reviews[subject] = {
      checked: entry.checked === true,
      isPep: entry.isPep === true,
      checkedOn: text(entry.checkedOn),
      checkedBy: text(entry.checkedBy),
    };
  }
  return reviews;
}

export function pepReviewOf(fields: PatientPepReviewFields, subject: string): PepReviewEntry {
  const stored = fields.pepReviews[subject];
  if (subject === PEP_SUBJECT_PATIENT) {
    return {
      checked: fields.pepStatusChecked,
      isPep: fields.pepContractPartner || fields.pepBeneficialOwner,
      checkedOn: stored?.checkedOn ?? null,
      checkedBy: stored?.checkedBy ?? null,
    };
  }
  return stored ? { ...stored } : blankEntry();
}

export function withPepReview(reviews: PepReviews, subject: string, patch: Partial<Pick<PepReviewEntry, "checked" | "isPep">>): PepReviews {
  const current = reviews[subject] ?? blankEntry();
  return { ...reviews, [subject]: { ...current, ...patch, checkedOn: null, checkedBy: null } };
}

export function withoutPepReviewStamp(reviews: PepReviews, subject: string): PepReviews {
  const current = reviews[subject];
  if (!current) return reviews;
  return { ...reviews, [subject]: { ...current, checkedOn: null, checkedBy: null } };
}

type RepresentativeInput = {
  id: string;
  slot: string | null;
  role: string;
  first_name: string | null;
  last_name: string | null;
  pep_self?: boolean | null;
  pep_related?: boolean | null;
  sanctions_links?: boolean | null;
};

export type PepPersonsInput = {
  fields: PatientPepReviewFields;
  patientName: string;
  patientAnswers: { pep_self: boolean | null; pep_related: boolean | null; sanctions_links: boolean | null } | null;
  representatives: readonly RepresentativeInput[];
  thirdPartyPayer: boolean;
  payerName: string;
  payerAnswers: { pep_self: boolean | null; pep_related: boolean | null; sanctions_links: boolean | null } | null;
};

export function pepPersons(input: PepPersonsInput): PepPerson[] {
  const persons: PepPerson[] = [{
    subject: PEP_SUBJECT_PATIENT,
    kind: "patient",
    name: input.patientName.trim(),
    role: null,
    answers: {
      pepSelf: answer(input.patientAnswers?.pep_self),
      pepRelated: answer(input.patientAnswers?.pep_related),
      sanctionsLinks: answer(input.patientAnswers?.sanctions_links),
    },
    review: pepReviewOf(input.fields, PEP_SUBJECT_PATIENT),
  }];
  for (const person of input.representatives) {
    if (person.slot === null) continue;
    const subject = representativePepSubject(person.id);
    persons.push({
      subject,
      kind: "representative",
      name: [person.first_name, person.last_name].map((part) => part?.trim() ?? "").filter(Boolean).join(" "),
      role: person.role,
      answers: {
        pepSelf: answer(person.pep_self),
        pepRelated: answer(person.pep_related),
        sanctionsLinks: answer(person.sanctions_links),
      },
      review: pepReviewOf(input.fields, subject),
    });
  }
  if (input.thirdPartyPayer) {
    persons.push({
      subject: PEP_SUBJECT_PAYER,
      kind: "payer",
      name: input.payerName.trim(),
      role: null,
      answers: {
        pepSelf: answer(input.payerAnswers?.pep_self),
        pepRelated: answer(input.payerAnswers?.pep_related),
        sanctionsLinks: answer(input.payerAnswers?.sanctions_links),
      },
      review: pepReviewOf(input.fields, PEP_SUBJECT_PAYER),
    });
  }
  return persons;
}

export type PepAnswerValue = "yes" | "no" | "open";

export function pepAnswerValue(answers: PepPersonAnswers): PepAnswerValue {
  if (answers.pepSelf === true || answers.pepRelated === true) return "yes";
  if (answers.pepSelf === false && answers.pepRelated === false) return "no";
  return "open";
}

export function sanctionsAnswerValue(answers: PepPersonAnswers): PepAnswerValue {
  if (answers.sanctionsLinks === true) return "yes";
  if (answers.sanctionsLinks === false) return "no";
  return "open";
}

export const pepReviewed = (review: PepReviewEntry) => review.checked || review.isPep;

export function pepReviewDate(value: string | null): string | null {
  const match = value?.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  return match ? `${match[3]}.${match[2]}.${match[1]}` : null;
}
