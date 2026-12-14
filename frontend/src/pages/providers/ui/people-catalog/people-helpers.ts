import type { Lang } from "@/lib/i18n";
import { doctorListDisplayName, doctorRoleLabel } from "../../model/list-model";
import type {
  ProviderPeopleFilters,
  ProviderPeoplePatientOption,
  ProviderPeoplePersonType,
  ProviderPeopleRow,
} from "../../model/people-types";
import {
  specializationLabelForItem,
  specializationLabelForValue,
} from "../../model/specialization-labels";
import type {
  LinkedPatient,
  ProviderPersonGender,
  ProviderStaffRoleItem,
  ProviderSummary,
  ProviderType,
} from "../../model/types";

export type ProviderOption = {
  label: string;
  value: string;
};

export type ProviderPeopleCatalogRow = ProviderPeopleRow & {
  providerRows: ProviderPeopleRow[];
  isProviderChild?: boolean;
};

export const PROVIDER_PEOPLE_PAGE_SIZE = 50;

const STAFF_ROLE_LABEL_KEYS: Record<string, string> = {
  administration: "providers_staff_role_administration",
  assistant: "providers_staff_role_assistant",
  billing: "providers_staff_role_billing",
  coordinator: "providers_staff_role_coordinator",
  driver: "providers_staff_role_driver",
  nurse: "providers_staff_role_nurse",
  other: "providers_staff_role_other",
  reception: "providers_staff_role_reception",
  secretary: "providers_staff_role_secretary",
  staff: "providers_staff_role_staff",
};

const DOCTOR_ROLE_OPTIONS = [
  "clinical_director",
  "chefarzt",
  "oberarzt",
  "facharzt",
  "assistenzarzt",
  "other",
] as const;

const ROLE_CHIP_TONES: Record<string, string> = {
  clinical_director: "border-purple-200 bg-purple-50 text-purple-700",
  chefarzt: "border-purple-200 bg-purple-50 text-purple-700",
  oberarzt: "border-sky-200 bg-sky-50 text-sky-700",
  facharzt: "border-emerald-200 bg-emerald-50 text-emerald-700",
  assistenzarzt: "border-teal-200 bg-teal-50 text-teal-700",
  administration: "border-amber-200 bg-amber-50 text-amber-700",
  coordinator: "border-amber-200 bg-amber-50 text-amber-700",
  billing: "border-orange-200 bg-orange-50 text-orange-700",
  nurse: "border-rose-200 bg-rose-50 text-rose-700",
  assistant: "border-teal-200 bg-teal-50 text-teal-700",
  reception: "border-sky-200 bg-sky-50 text-sky-700",
  secretary: "border-sky-200 bg-sky-50 text-sky-700",
  driver: "border-lime-200 bg-lime-50 text-lime-700",
};

export function catalogRowIdentity(row: ProviderPeopleRow) {
  return row.shared_identity_id?.trim() || row.person_id;
}

function uniqueBy<T>(items: readonly T[], keyOf: (item: T) => string) {
  const seen = new Set<string>();
  return items.filter((item) => {
    const key = keyOf(item);
    if (!key || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

function latestTimestamp(values: readonly (string | null | undefined)[]) {
  return values
    .filter((value): value is string => Boolean(value))
    .sort()
    .at(-1) ?? null;
}

function mergeLinkedPatients(rows: readonly ProviderPeopleRow[]): LinkedPatient[] {
  const patients = new Map<string, LinkedPatient>();

  for (const patient of rows.flatMap((row) => row.linked_patients)) {
    const key = patient.patient_id || patient.id;
    const current = patients.get(key);
    if (!current) {
      patients.set(key, patient);
      continue;
    }

    patients.set(key, {
      ...current,
      appointment_count: current.appointment_count + patient.appointment_count,
      leistung_count: current.leistung_count + patient.leistung_count,
      concierge_count: current.concierge_count + patient.concierge_count,
      last_interaction_at:
        latestTimestamp([current.last_interaction_at, patient.last_interaction_at]) ?? "",
    });
  }

  return [...patients.values()].sort((left, right) =>
    (right.last_interaction_at || "").localeCompare(left.last_interaction_at || ""),
  );
}

function mergePeopleCounts(
  rows: readonly ProviderPeopleRow[],
  linkedPatients: readonly LinkedPatient[],
) {
  const countKeys = new Set(rows.flatMap((row) => Object.keys(row.counts)));
  const counts = Object.fromEntries(
    [...countKeys].map((countKey) => [
      countKey,
      rows.reduce((sum, row) => sum + (row.counts[countKey] ?? 0), 0),
    ]),
  );

  if (countKeys.has("patient_count")) {
    counts.patient_count = linkedPatients.length;
  }

  return counts;
}

export function providerPeopleShortCodes(personIds: readonly string[]): Map<string, string> {
  const hexOf = (id: string) => id.replace(/-/g, "").toUpperCase();
  const unique = [...new Set(personIds)];
  const byCode = (code: (id: string) => string, ids: readonly string[]) => {
    const counts = new Map<string, number>();
    for (const id of ids) counts.set(code(id), (counts.get(code(id)) ?? 0) + 1);
    return counts;
  };
  const head = (id: string) => hexOf(id).slice(0, 8);
  const tail = (id: string) => hexOf(id).slice(-8);
  const headCounts = byCode(head, unique);
  const tailCounts = byCode(tail, unique);
  const codes = new Map<string, string>();
  for (const id of unique) {
    if ((headCounts.get(head(id)) ?? 0) <= 1) codes.set(id, head(id));
    else if ((tailCounts.get(tail(id)) ?? 0) <= 1) codes.set(id, tail(id));
    else codes.set(id, hexOf(id));
  }
  return codes;
}

export function groupProviderPeopleRows(
  rows: readonly ProviderPeopleRow[],
  groupDoctors = true,
): ProviderPeopleCatalogRow[] {
  const grouped = new Map<string, ProviderPeopleCatalogRow>();

  for (const row of rows) {
    const identity = row.shared_identity_id?.trim() || row.person_id;
    const key = groupDoctors && row.person_type === "doctor"
      ? `doctor:${identity}`
      : `staff:${row.person_id}:${row.provider_id}`;
    const current = grouped.get(key);

    if (!current) {
      grouped.set(key, { ...row, providerRows: [row] });
      continue;
    }

    const providerRows = uniqueBy([...current.providerRows, row], (item) => item.provider_id);
    const linkedPatients = mergeLinkedPatients(providerRows);

    grouped.set(key, {
      ...current,
      providerRows: [...providerRows].sort((left, right) =>
        left.provider_name.localeCompare(right.provider_name, undefined, { sensitivity: "base" }),
      ),
      specializations: uniqueBy(
        providerRows.flatMap((providerRow) => providerRow.specializations),
        (item) => item.id || item.code || item.name_en || "",
      ),
      insurance_providers: uniqueBy(
        providerRows.flatMap((providerRow) => providerRow.insurance_providers),
        (item) => item.id || item.name,
      ),
      contacts: uniqueBy(
        providerRows.flatMap((providerRow) => providerRow.contacts),
        (item) => `${item.contact_kind}:${item.value.trim().toLocaleLowerCase()}`,
      ),
      languages: uniqueBy(
        providerRows.flatMap((providerRow) => providerRow.languages),
        (item) => item.trim().toLocaleLowerCase(),
      ),
      linked_patients: linkedPatients,
      counts: mergePeopleCounts(providerRows, linkedPatients),
      last_interaction_at: latestTimestamp(
        providerRows.flatMap((providerRow) => [
          providerRow.last_interaction_at,
          ...providerRow.linked_patients.map((patient) => patient.last_interaction_at),
        ]),
      ),
    });
  }

  return [...grouped.values()];
}

export function labelFrom(labels: Record<string, string>, key: string, fallback: string) {
  return labels[key] ?? fallback;
}

export function uiLabel(uiText: Record<string, string>, key: string, fallback: string) {
  return uiText[key] ?? fallback;
}

export function readableCode(value: string | null | undefined, fallback: string) {
  if (!value) return fallback;
  const words = value
    .replace(/[_-]+/g, " ")
    .trim()
    .replace(/\s+/g, " ");
  if (!words) return fallback;
  return words.replace(/\b\p{L}/gu, (letter) => letter.toLocaleUpperCase());
}

function localizedName(
  item: { name_de?: string | null; name_ru?: string | null; name_en?: string | null; code?: string },
  lang: Lang,
) {
  const localized = lang === "de" ? item.name_de : item.name_ru;
  return localized?.trim() || item.name_en?.trim() || readableCode(item.code, "");
}

export function localizedFallback(lang: Lang, de: string, ru: string) {
  return lang === "de" ? de : ru;
}

export function providerCatalogLabel(
  labels: Record<string, string>,
  lang: Lang,
  forceNonMedical: boolean,
) {
  return forceNonMedical
    ? localizedFallback(lang, "Servicepartner", "Сервисные партнёры")
    : labels.providers_title ?? localizedFallback(lang, "Provider", "Провайдер");
}

function staffRoleSelectLabel(
  role: ProviderStaffRoleItem,
  labels: Record<string, string>,
  uiText: Record<string, string>,
  lang: Lang,
) {
  const labelKey = STAFF_ROLE_LABEL_KEYS[role.code];
  if (labelKey) {
    return uiLabel(uiText, labelKey, readableCode(role.code, labels.common_not_set ?? "-"));
  }
  return localizedName(role, lang) || readableCode(role.code, labels.common_not_set ?? "-");
}

export function patientOptionLabel(patient: ProviderPeoplePatientOption) {
  return [patient.patient_id, `${patient.first_name} ${patient.last_name}`.trim()]
    .filter(Boolean)
    .join(" - ");
}

export function contactPersonLabel(lang: Lang) {
  return localizedFallback(lang, "Kontakt", "Контакт");
}

export function isContactPersonType(
  value: ProviderPeoplePersonType,
  providerType: ProviderType | "" | null | undefined,
  forceNonMedical = false,
) {
  return value === "doctor" && (forceNonMedical || providerType === "non_medical");
}

export function personDisplayName(row: ProviderPeopleRow, forceNonMedical: boolean) {
  return row.person_type === "doctor" && !isContactPersonType(row.person_type, row.provider_type, forceNonMedical)
    ? doctorListDisplayName(row)
    : row.name;
}

export function personTypeLabel(
  value: ProviderPeoplePersonType,
  labels: Record<string, string>,
  uiText: Record<string, string>,
  lang: Lang,
  providerType?: ProviderType | "" | null,
  forceNonMedical = false,
) {
  if (isContactPersonType(value, providerType, forceNonMedical)) {
    return contactPersonLabel(lang);
  }
  return value === "doctor"
    ? uiLabel(uiText, "providers_doctor", labelFrom(labels, "common_doctor", labels.common_not_set ?? "-"))
    : uiLabel(uiText, "providers_staff", labels.common_not_set ?? "-");
}

export function genderLabel(value: ProviderPersonGender, labels: Record<string, string>) {
  switch (value) {
    case "male":
      return labelFrom(labels, "gender_male", labels.common_unknown ?? "-");
    case "female":
      return labelFrom(labels, "gender_female", labels.common_unknown ?? "-");
    default:
      return labelFrom(labels, "common_unknown", "-");
  }
}

export function roleChipTone(roleCode: string | null | undefined) {
  return (
    (roleCode && ROLE_CHIP_TONES[roleCode]) ||
    "border-border/60 bg-muted/40 text-foreground"
  );
}

export function roleLabel(
  row: ProviderPeopleRow,
  labels: Record<string, string>,
  uiText: Record<string, string>,
  lang: Lang,
) {
  if (row.person_type === "staff") {
    const localized = lang === "de" ? row.role_name_de : row.role_name_ru;
    if (localized?.trim()) return localized.trim();
  } else if (row.role_label?.trim()) {
    return row.role_label.trim();
  }
  if (row.person_type === "doctor" && row.role_code) return doctorRoleLabel(row.role_code);
  if (row.role_code) {
    const staffLabelKey = STAFF_ROLE_LABEL_KEYS[row.role_code];
    return staffLabelKey
      ? uiLabel(uiText, staffLabelKey, readableCode(row.role_code, labels.common_not_set ?? "-"))
      : readableCode(row.role_code, labels.common_not_set ?? "-");
  }
  return labels.common_not_set ?? "-";
}

export function primaryContactValue(
  row: ProviderPeopleRow,
  kind: "phone" | "email",
) {
  return (
    row.contacts.find((contact) => contact.contact_kind === kind && contact.is_primary)?.value ??
    row.contacts.find((contact) => contact.contact_kind === kind)?.value ??
    ""
  );
}

export function contactSummary(row: ProviderPeopleRow, fallback: string) {
  const phone = primaryContactValue(row, "phone");
  const email = primaryContactValue(row, "email");
  return [phone, email].filter(Boolean).join(" / ") || fallback;
}

export function specializationSummary(row: ProviderPeopleRow, lang: Lang, fallback: string) {
  const seen = new Set<string>();
  const labels = row.specializations.flatMap((item) => {
    const label = specializationLabelForItem(item, lang).trim();
    const key = label.toLocaleLowerCase();
    if (!label || seen.has(key)) return [];
    seen.add(key);
    return [label];
  });

  if (labels.length > 0) return labels.join(", ");
  return row.fachbereich
    ? specializationLabelForValue(row.fachbereich, row.specializations, lang)
    : fallback;
}

export function countLabel(key: string, labels: Record<string, string>, uiText: Record<string, string>) {
  switch (key) {
    case "patient_count":
      return labelFrom(labels, "providers_linked_patients", labels.common_not_set ?? "-");
    case "appointment_count":
      return labelFrom(labels, "providers_appointments", labels.common_not_set ?? "-");
    case "leistung_count":
    case "service_count":
      return labelFrom(labels, "providers_services", labels.common_not_set ?? "-");
    case "concierge_count":
      return labelFrom(labels, "appointments_linked_concierge", labels.common_not_set ?? "-");
    case "order_count":
      return uiLabel(uiText, "orders_title", labels.common_not_set ?? "-");
    case "interaction_count":
      return uiLabel(uiText, "providers_activity_items", labels.common_not_set ?? "-");
    default:
      return readableCode(key.replace(/_count$/, ""), key);
  }
}

export function visibleCounts(row: ProviderPeopleRow) {
  return Object.entries(row.counts).flatMap(([key, value]) => {
    if (value === undefined || !Number.isFinite(value)) return [];
    return [{ key, value }];
  });
}

export function deriveProviderOptions(rows: readonly ProviderPeopleRow[]) {
  const byId = new Map<string, string>();
  for (const row of rows) {
    if (!row.provider_id) continue;
    byId.set(row.provider_id, row.provider_name || row.provider_id);
  }
  return Array.from(byId, ([value, label]) => ({ value, label })).sort((left, right) =>
    left.label.localeCompare(right.label, undefined, { sensitivity: "base" }),
  );
}

export function providerOptionsFromProviders(providers: readonly ProviderSummary[]) {
  return providers
    .map((provider) => ({ value: provider.id, label: provider.name || provider.id }))
    .sort((left, right) =>
      left.label.localeCompare(right.label, undefined, { sensitivity: "base" }),
    );
}

export function providerMatchesTaxonomy(
  provider: ProviderSummary,
  taxonomyNodeId: string,
) {
  const selected = taxonomyNodeId.trim();
  if (!selected) return true;

  return new Set([
    provider.taxonomy_node_id ?? "",
    provider.taxonomy_node?.id ?? "",
    ...(provider.taxonomy_filter_ids ?? []),
    ...(provider.taxonomy_node_ids ?? []),
    ...(provider.taxonomy_path ?? []).map((node) => node.id),
  ].filter(Boolean)).has(selected);
}

export function buildRoleOptions(
  filters: ProviderPeopleFilters,
  labels: Record<string, string>,
  uiText: Record<string, string>,
  staffRoles: readonly ProviderStaffRoleItem[],
  lang: Lang,
) {
  const options: ProviderOption[] = [];
  const includeDoctors = filters.personType !== "staff";
  const includeStaff = filters.personType !== "doctor";

  if (includeDoctors) {
    options.push(
      ...DOCTOR_ROLE_OPTIONS.map((role) => ({
        value: role,
        label: uiLabel(uiText, `providers_doctor_role_${role}`, doctorRoleLabel(role)),
      })),
    );
  }

  if (includeStaff) {
    const seen = new Set(options.map((option) => option.value));
    for (const role of staffRoles) {
      if (!role.is_active || seen.has(role.code)) continue;
      const label = staffRoleSelectLabel(role, labels, uiText, lang);
      options.push({ value: role.code, label });
      seen.add(role.code);
    }
  }

  return options;
}
