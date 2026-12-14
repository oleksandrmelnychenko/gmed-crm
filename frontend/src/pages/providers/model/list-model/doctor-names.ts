import { doctorNameWithTitle } from "@/lib/doctor-name";
import type { ProviderPeopleRow } from "../people-types";
import type { ProviderPersonGender } from "../types";

export const DOCTOR_TITLE_OPTIONS = [
  { value: "Prof.", sortOrder: 10 },
  { value: "Priv.-Doz.", sortOrder: 20 },
  { value: "PD", sortOrder: 30 },
  { value: "Dr. med.", sortOrder: 40 },
  { value: "Dr.", sortOrder: 50 },
  { value: "Dipl.-Med.", sortOrder: 60 },
] as const;

const DOCTOR_TITLE_OPTIONS_BY_KEY = new Map(
  DOCTOR_TITLE_OPTIONS.map((option) => [normalizeDoctorTitleKey(option.value), option]),
);

const DOCTOR_TITLE_PARSE_OPTIONS = DOCTOR_TITLE_OPTIONS.toSorted(
  (left, right) => right.value.length - left.value.length,
);

export function normalizeDoctorTitleKey(value: string) {
  return value.trim().replace(/\s+/g, " ").toLocaleLowerCase("de-DE");
}

function splitDoctorTitleSegment(segment: string) {
  const original = segment.trim();
  if (!original) return [];

  const exact = DOCTOR_TITLE_OPTIONS_BY_KEY.get(normalizeDoctorTitleKey(original));
  if (exact) return [exact.value];

  const parts: string[] = [];
  let remaining = original;

  while (remaining) {
    let match: (typeof DOCTOR_TITLE_PARSE_OPTIONS)[number] | undefined;
    const remainingKey = normalizeDoctorTitleKey(remaining);
    for (const option of DOCTOR_TITLE_PARSE_OPTIONS) {
      if (remainingKey.startsWith(normalizeDoctorTitleKey(option.value))) {
        match = option;
        break;
      }
    }
    if (!match) break;
    parts.push(match.value);
    remaining = remaining.slice(match.value.length).trim();
  }

  if (!remaining) return parts;
  return parts.length > 0 ? [...parts, remaining] : [original];
}

export function splitDoctorTitleValue(value: string | null | undefined) {
  const parts: string[] = [];
  for (const segment of (value ?? "").split(",")) {
    for (const item of splitDoctorTitleSegment(segment)) {
      const trimmed = item.trim();
      if (trimmed) parts.push(trimmed);
    }
  }
  return sortDoctorTitleValues(parts);
}

function doctorTitleSortOrder(value: string) {
  const key = normalizeDoctorTitleKey(value);
  return DOCTOR_TITLE_OPTIONS_BY_KEY.get(key)?.sortOrder ?? 1000;
}

function sortDoctorTitleValues(values: readonly string[]) {
  const seen = new Set<string>();
  const normalized: {
    value: string;
    key: string;
    sortOrder: number;
    index: number;
  }[] = [];

  for (let index = 0; index < values.length; index += 1) {
    const value = values[index]?.trim() ?? "";
    const key = normalizeDoctorTitleKey(value);
    if (!value || seen.has(key)) continue;
    seen.add(key);
    normalized.push({
      value,
      key,
      sortOrder: doctorTitleSortOrder(value),
      index,
    });
  }

  return normalized
    .toSorted((left, right) => left.sortOrder - right.sortOrder || left.index - right.index)
    .map((item) => {
      const canonical = DOCTOR_TITLE_OPTIONS_BY_KEY.get(item.key);
      return canonical?.value ?? item.value;
    });
}

export function joinDoctorTitleValue(values: readonly string[]) {
  return sortDoctorTitleValues(values).join(" ");
}

export function formatDoctorTitleValue(value: string | null | undefined) {
  return joinDoctorTitleValue(splitDoctorTitleValue(value));
}

function germanPersonSalutation(gender: ProviderPersonGender) {
  if (gender === "male") return "Herr";
  if (gender === "female") return "Frau";
  return "";
}

const DOCTOR_SALUTATIONS = ["Herr", "Frau"] as const;

function splitLeadingDoctorSalutation(name: string): { salutation: string; rest: string } {
  const trimmed = name.trim();
  for (const salutation of DOCTOR_SALUTATIONS) {
    if (trimmed === salutation) return { salutation, rest: "" };
    if (trimmed.startsWith(`${salutation} `)) {
      return { salutation, rest: trimmed.slice(salutation.length + 1).trim() };
    }
  }
  return { salutation: "", rest: trimmed };
}

function composeGenderedPersonDisplayName(
  firstName: string,
  lastName: string,
  gender: ProviderPersonGender,
): string {
  const parts = [firstName.trim(), lastName.trim()].filter(Boolean);
  if (parts.length === 0) return "";
  return [germanPersonSalutation(gender), ...parts].filter(Boolean).join(" ");
}

export function composeDoctorDisplayName(
  firstName: string,
  lastName: string,
  gender: ProviderPersonGender,
): string {
  return composeGenderedPersonDisplayName(firstName, lastName, gender);
}

export function composeStaffDisplayName(
  firstName: string,
  lastName: string,
  gender: ProviderPersonGender,
): string {
  return composeGenderedPersonDisplayName(firstName, lastName, gender);
}

export function doctorListDisplayName(doctor: {
  name: string;
  title?: string | null;
  gender?: ProviderPersonGender | null;
}) {
  const { salutation: baked, rest } = splitLeadingDoctorSalutation(doctor.name);
  const salutation = baked || (doctor.gender ? germanPersonSalutation(doctor.gender) : "");
  return doctorNameWithTitle(
    formatDoctorTitleValue(doctor.title),
    [salutation, rest].filter(Boolean).join(" "),
  );
}

export function outgoingDoctorRelationships<
  T extends { id: string; source_doctor_id?: string | null },
>(doctorId: string, relationships: readonly T[]): T[] {
  const seen = new Set<string>();
  return relationships.filter((relationship) => {
    if (relationship.source_doctor_id && relationship.source_doctor_id !== doctorId) {
      return false;
    }
    if (seen.has(relationship.id)) return false;
    seen.add(relationship.id);
    return true;
  });
}

export function doctorRelationshipTargetLabel(relationship: {
  target_doctor_name: string;
  target_doctor_title?: string | null;
}) {
  return doctorListDisplayName({
    name: relationship.target_doctor_name,
    title: relationship.target_doctor_title,
  });
}

export function doctorIdentityValue(
  doctor: Pick<ProviderPeopleRow, "person_id" | "shared_identity_id">,
) {
  return doctor.shared_identity_id?.trim() || doctor.person_id;
}

export function existingDoctorLinkOptions(
  rows: readonly ProviderPeopleRow[],
  currentProviderId: string,
  linkedDoctorIdentityIds: ReadonlySet<string>,
) {
  const seenIdentityIds = new Set<string>();
  const options: ProviderPeopleRow[] = [];

  for (const row of rows) {
    if (row.person_type !== "doctor" || row.provider_type !== "medical") continue;
    if (row.provider_id === currentProviderId) continue;

    const identityId = doctorIdentityValue(row);
    if (!identityId || linkedDoctorIdentityIds.has(identityId) || seenIdentityIds.has(identityId)) {
      continue;
    }

    seenIdentityIds.add(identityId);
    options.push(row);
  }

  return options;
}
