export type InterpreterListFilters = {
  search?: string;
  status?: string;
  contractType?: string;
};

export type InterpreterLanguageRecord = {
  id: string;
  language_code: string;
  language_label: string | null;
  proficiency: string;
  cefr_level: string | null;
  specialization: string | null;
  is_active: boolean;
};

let interpreterFormKeySequence = 0;

/** Stable client-side key for dynamic form rows (index keys lose input state on removal). */
export function nextInterpreterFormKey(): string {
  interpreterFormKeySequence += 1;
  return `row-${interpreterFormKeySequence}`;
}

export type InterpreterLanguageForm = {
  formKey: string;
  languageCode: string;
  languageLabel: string;
  proficiency: string;
  cefrLevel: string;
  specialization: string;
};

export type InterpreterAccountEligibility = {
  contractType?: string;
  employmentKind?: string;
};

export type InterpreterAccountDraft = InterpreterAccountEligibility & {
  createUserAccount: boolean;
};

export type InterpreterProfileSource = "user" | "standalone";

export type InterpreterAssignmentEligibilityCode =
  | "blocked"
  | "avv_missing"
  | "standalone_only"
  | "eligible";

export type InterpreterAssignmentEligibility = {
  code: InterpreterAssignmentEligibilityCode;
  eligible: boolean;
  needsAvv: boolean;
  avvSigned: boolean;
  isStandalone: boolean;
};

function readProfileString(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function readProfileObject(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

/**
 * Mirrors `crates/server/src/services/assignment_eligibility.rs` plus the
 * standalone-profile boundary (standalone records have no `users` row and
 * cannot be assigned to appointments directly).
 */
export function resolveInterpreterAssignmentEligibility(
  profile: Record<string, unknown> | null | undefined,
  profileSource?: InterpreterProfileSource,
): InterpreterAssignmentEligibility {
  const root = readProfileObject(profile);
  const compliance = readProfileObject(root.compliance);
  const status = readProfileString(root.status);
  const employmentKind = readProfileString(root.employmentKind);
  const contractType = readProfileString(root.contractType);
  const avvStatus =
    readProfileString(compliance.avvStatus) || readProfileString(root.avvStatus);
  const isStandalone = profileSource === "standalone";
  const needsAvv =
    employmentKind === "external" || contractType === "freelancer";
  const avvSigned = avvStatus === "signed";

  if (status === "blocked" || status === "terminated") {
    return {
      code: "blocked",
      eligible: false,
      needsAvv,
      avvSigned,
      isStandalone,
    };
  }

  if (needsAvv && !avvSigned) {
    return {
      code: "avv_missing",
      eligible: false,
      needsAvv,
      avvSigned,
      isStandalone,
    };
  }

  if (isStandalone) {
    return {
      code: "standalone_only",
      eligible: false,
      needsAvv,
      avvSigned,
      isStandalone,
    };
  }

  return {
    code: "eligible",
    eligible: true,
    needsAvv,
    avvSigned,
    isStandalone,
  };
}

/**
 * Mirrors write access in `ensure_interpreter_profile_access`
 * (`crates/server/src/routes/interpreters.rs`).
 */
export function canEditInterpreterProfiles(
  role: string | null | undefined,
): boolean {
  return (
    role === "ceo" ||
    role === "patient_manager" ||
    role === "teamlead_interpreter"
  );
}

export function buildInterpreterListPath(filters: InterpreterListFilters = {}) {
  const params = new URLSearchParams();
  const search = filters.search?.trim();
  if (search) params.set("search", search);
  if (filters.status) params.set("status", filters.status);
  if (filters.contractType) {
    params.set("contract_type", filters.contractType);
  }

  const query = params.toString();
  return `/interpreters${query ? `?${query}` : ""}`;
}

export function canCreateInterpreterUserAccount(
  draft: InterpreterAccountEligibility,
) {
  return draft.employmentKind === "internal";
}

export function normalizeInterpreterAccountDraft<T extends InterpreterAccountDraft>(
  draft: T,
): T {
  if (canCreateInterpreterUserAccount(draft)) return draft;
  return { ...draft, createUserAccount: false };
}

export function buildInterpreterLanguagesPath(interpreterId: string) {
  return `/interpreters/${interpreterId}/languages`;
}

export function buildInterpreterProfileDocumentsPath(interpreterId: string) {
  return `/interpreters/${interpreterId}/profile/documents`;
}

export function buildInterpreterProfileDocumentDownloadPath(
  interpreterId: string,
  documentId: string,
) {
  return `/interpreters/${interpreterId}/profile/documents/${documentId}/download`;
}

export function emptyInterpreterLanguage(): InterpreterLanguageForm {
  return {
    formKey: nextInterpreterFormKey(),
    languageCode: "",
    languageLabel: "",
    proficiency: "working",
    cefrLevel: "",
    specialization: "",
  };
}

export function interpreterLanguageRecordToForm(
  language: InterpreterLanguageRecord,
): InterpreterLanguageForm {
  return {
    formKey: nextInterpreterFormKey(),
    languageCode: language.language_code,
    languageLabel: language.language_label || "",
    proficiency: language.proficiency || "working",
    cefrLevel: language.cefr_level || "",
    specialization: language.specialization || "",
  };
}

export function interpreterLanguagesToPayload(
  languages: InterpreterLanguageForm[],
) {
  const seen = new Set<string>();

  return languages.flatMap((language) => {
    const languageCode = language.languageCode.trim().toLowerCase();
    if (!languageCode || seen.has(languageCode)) return [];
    seen.add(languageCode);

    return [
      {
        languageCode,
        languageLabel: language.languageLabel.trim(),
        proficiency: language.proficiency || "working",
        cefrLevel: language.cefrLevel.trim().toUpperCase(),
        specialization: language.specialization.trim(),
      },
    ];
  });
}
