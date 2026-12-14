import { formatAppDateTime } from "@/lib/app-time-zone";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import {
  formatEnumLabelFromKeys,
  getLang,
  t as translateCatalog,
  type Translations,
} from "@/lib/i18n";
import {
  CASE_SNIPPET_CATEGORY_LABEL_KEYS,
  CASE_SNIPPET_CATEGORY_VALUES,
  CASE_STATUS_LABEL_KEYS,
} from "@/lib/i18n/catalogs/cases-clinical";
import { cn } from "@/lib/utils";
import {
  doctorSpecialtyLabel,
  type SpecializationLabelLang,
} from "@/pages/providers/model/specialization-labels";

import type { DoctorOption, PatientOption } from "./types";

export type CaseStatus = "open" | "in_progress" | "closed";

export type CaseFilters = {
  search: string;
  status: string;
  patientId: string;
};

export type CasePermissions = {
  canViewPage: boolean;
  canCreate: boolean;
  canEdit: boolean;
};

export const CASE_STATUSES: CaseStatus[] = ["open", "in_progress", "closed"];

export const DEFAULT_CASE_FILTERS: CaseFilters = {
  search: "",
  status: "",
  patientId: "",
};

export const CASE_REALTIME_EVENTS = [
  "case.created",
  "case.updated",
  "case.medication_expiry_confirmed",
  "case.medication_expiry_flagged",
] as const;

export function casePermissions(role?: string): CasePermissions {
  return {
    canViewPage: role === "ceo" || role === "patient_manager",
    canCreate: role === "ceo" || role === "patient_manager",
    canEdit: role === "ceo" || role === "patient_manager",
  };
}

export function cardClass(className?: string) {
  return cn("rounded-lg border border-border/70 bg-card", className);
}

export function caseStatusLabel(status: string, tr: Translations) {
  return formatEnumLabelFromKeys(status, CASE_STATUS_LABEL_KEYS, tr);
}

export function buildCasesPath(filters: CaseFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.status) params.set("status", filters.status);
  if (filters.patientId) params.set("patient_id", filters.patientId);

  const query = params.toString();
  return `/cases${query ? `?${query}` : ""}`;
}

export function runtimeTranslations(): Translations {
  return translateCatalog(getLang());
}

export function caseText(key: string) {
  return runtimeTranslations().uiText[key] ?? key;
}

export function closeReasonLabel(reason: string) {
  return caseText(`case_ws_close_reason_${reason}`);
}

export function patientLabel(patient: PatientOption) {
  const name = [patient.first_name, patient.last_name]
    .filter(Boolean)
    .join(" ")
    .trim();
  return `${name || runtimeTranslations().cases_clinical_patient_fallback} (${patient.patient_id})`;
}

export function doctorOptionLabel(
  doctor: DoctorOption,
  lang: SpecializationLabelLang,
) {
  const doctorName = doctorNameWithTitle(doctor.title, doctor.name);
  const provider = doctor.provider_name.trim();
  const providerLabel = provider
    ? `${lang === "de" ? "Klinik" : "Клиника"}: ${provider}`
    : "";
  return [doctorName, providerLabel].filter(Boolean).join(" · ");
}

export function doctorOptionSearchText(
  doctor: DoctorOption,
  lang: SpecializationLabelLang,
) {
  return [doctorOptionLabel(doctor, lang), doctorSpecialtyLabel(doctor, lang)]
    .filter(Boolean)
    .join(" · ");
}

export function formatCaseDateTime(value: string | null | undefined) {
  if (!value) return runtimeTranslations().common_not_set;
  return formatAppDateTime(value) || value;
}

export function snippetCategoryLabel(category: string) {
  return formatEnumLabelFromKeys(
    category,
    CASE_SNIPPET_CATEGORY_LABEL_KEYS,
    runtimeTranslations(),
  );
}

export function isKnownSnippetCategory(value: string) {
  return (CASE_SNIPPET_CATEGORY_VALUES as readonly string[]).includes(value);
}

export function toOptionalText(value: string) {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function bannerText(error: unknown, fallback: string) {
  return error instanceof Error ? error.message : fallback;
}

const CASE_DOCTOR_OPTION_SEPARATOR = "::provider::";

export function caseDoctorOptionValue(doctor: DoctorOption) {
  return `${doctor.id}${CASE_DOCTOR_OPTION_SEPARATOR}${doctor.provider_id}`;
}

function splitCaseDoctorSelection(value?: string | null) {
  const raw = (value ?? "").trim();
  if (!raw || raw === "__none__") return { doctorId: "", providerId: "" };
  const [doctorId, providerId = ""] = raw.split(CASE_DOCTOR_OPTION_SEPARATOR);
  return { doctorId, providerId };
}

export function findCaseDoctorBySelection(
  value: string | null | undefined,
  doctors: DoctorOption[],
) {
  const { doctorId, providerId } = splitCaseDoctorSelection(value);
  if (!doctorId) return null;
  if (providerId) {
    return (
      doctors.find(
        (doctor) => doctor.id === doctorId && doctor.provider_id === providerId,
      ) ?? null
    );
  }
  return doctors.find((doctor) => doctor.id === doctorId) ?? null;
}

export function caseDoctorSelectValue(
  value: string | null | undefined,
  providerContext: string | null | undefined,
  doctors: DoctorOption[],
) {
  const { doctorId, providerId } = splitCaseDoctorSelection(value);
  if (!doctorId) return "__none__";
  if (providerId) {
    return `${doctorId}${CASE_DOCTOR_OPTION_SEPARATOR}${providerId}`;
  }

  const matches = doctors.filter((doctor) => doctor.id === doctorId);
  if (matches.length === 0) return doctorId;

  const normalizedProviderContext = providerContext?.trim().toLowerCase();
  const providerMatch = normalizedProviderContext
    ? matches.find((doctor) => {
        const providerName = doctor.provider_name.trim().toLowerCase();
        return (
          providerName === normalizedProviderContext ||
          normalizedProviderContext.includes(providerName)
        );
      })
    : null;

  return caseDoctorOptionValue(providerMatch ?? matches[0]);
}

export function caseDoctorPayloadId(
  value: string | null | undefined,
  doctors: DoctorOption[],
) {
  const { doctorId, providerId } = splitCaseDoctorSelection(value);
  if (!doctorId) return null;
  if (providerId) {
    return doctors.some(
      (doctor) => doctor.id === doctorId && doctor.provider_id === providerId,
    )
      ? doctorId
      : null;
  }
  if (doctors.length > 0 && !doctors.some((doctor) => doctor.id === doctorId)) {
    return null;
  }
  return doctorId;
}
