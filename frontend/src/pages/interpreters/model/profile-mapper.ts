import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Translations } from "@/lib/i18n";
import { moneyInputText, parseMoneyInput } from "@/lib/money";
import { formatRoleLabel } from "@/lib/role-labels";
import {
  nextInterpreterFormKey,
  type InterpreterAssignmentEligibilityCode,
} from "@/pages/interpreters.model";

import type { StaffPageCopy } from "./copy";
import type {
  CreateInterpreterAccountForm,
  CredentialForm,
  InterpreterProfile,
  InterpreterProfileForm,
} from "./types";

export function asProfile(value: unknown): InterpreterProfile {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as InterpreterProfile)
    : {};
}

export function nested(profile: InterpreterProfile, key: string) {
  return asProfile(profile[key]);
}

export function text(value: unknown) {
  return typeof value === "string" || typeof value === "number"
    ? String(value)
    : "";
}

export function bool(value: unknown) {
  return value === true;
}

export function listText(value: unknown) {
  return Array.isArray(value)
    ? value.filter((item) => typeof item === "string").join(", ")
    : text(value);
}

export function parseList(value: string) {
  return value
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
}

export function displayValue(value: unknown, fallback = "-") {
  if (typeof value === "number") {
    return Number.isInteger(value) ? String(value) : value.toFixed(2);
  }
  if (typeof value === "string" && value.trim()) return value;
  return fallback;
}

export function billingLineStatusLabel(value: unknown, lang: string): string {
  const de = lang === "de";
  switch (value) {
    case "planned":
      return de ? "Geplant" : "Запланировано";
    case "delivered":
      return de ? "Erbracht" : "Оказано";
    case "approved":
      return de ? "Freigegeben" : "Утверждено";
    case "invoiced":
      return de ? "Abgerechnet" : "Выставлен счёт";
    case "cancelled":
      return de ? "Storniert" : "Отменено";
    default:
      return displayValue(value);
  }
}

export function taskPriorityLabel(value: unknown, lang: string): string {
  const de = lang === "de";
  switch (value) {
    case "urgent":
      return de ? "Dringend" : "Срочно";
    case "high":
      return de ? "Hoch" : "Высокий";
    case "normal":
      return de ? "Normal" : "Обычный";
    case "low":
      return de ? "Niedrig" : "Низкий";
    default:
      return displayValue(value);
  }
}

export function displayNumber(value: unknown, suffix = "") {
  const rawValue = displayValue(value, "0");
  const textValue = /^-?\d+\.\d+$/.test(rawValue)
    ? rawValue.replace(".", ",")
    : rawValue;
  return suffix ? `${textValue}${suffix}` : textValue;
}

export function staffRoleBadgeClass(role: string) {
  switch (role) {
    case "teamlead_interpreter":
      return "border-violet-200 bg-violet-50 text-violet-700";
    case "interpreter":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "external_staff":
      return "border-amber-200 bg-amber-50 text-amber-700";
    default:
      return "border-border bg-muted/40 text-foreground";
  }
}

export function staffRoleLabel(
  role: string,
  copy: StaffPageCopy,
  translations: Translations,
) {
  switch (role) {
    case "external_staff":
      return copy.roles.external_staff;
    case "standalone_staff":
      return copy.roles.standalone_staff;
    default:
      return formatRoleLabel(role, translations);
  }
}

export function staffStatusLabel(status: string, copy: StaffPageCopy) {
  return (
    copy.statuses[status as keyof typeof copy.statuses] ??
    (status || copy.noStatus)
  );
}

export function staffContractTypeLabel(
  contractType: string,
  copy: StaffPageCopy,
) {
  return (
    copy.contractTypes[contractType as keyof typeof copy.contractTypes] ??
    (contractType || copy.notSet)
  );
}

export function staffEmploymentKindLabel(
  employmentKind: string,
  copy: StaffPageCopy,
) {
  return (
    copy.employmentKinds[employmentKind as keyof typeof copy.employmentKinds] ??
    (employmentKind || copy.notSet)
  );
}

export function assignmentEligibilityLabel(
  code: InterpreterAssignmentEligibilityCode,
  copy: StaffPageCopy,
) {
  switch (code) {
    case "blocked":
      return copy.eligibility.blocked;
    case "avv_missing":
      return copy.eligibility.avvMissing;
    case "standalone_only":
      return copy.eligibility.standaloneOnly;
    case "eligible":
      return copy.eligibility.eligible;
  }
}

export function assignmentEligibilityTone(
  code: InterpreterAssignmentEligibilityCode,
): "error" | "warning" | "neutral" | "success" {
  switch (code) {
    case "blocked":
      return "error";
    case "avv_missing":
      return "warning";
    case "standalone_only":
      return "neutral";
    case "eligible":
      return "success";
  }
}

export function compactDate(value: unknown) {
  return typeof value === "string" && value ? formatAppDate(value) || value : "-";
}

export function emptyCredential(): CredentialForm {
  return {
    formKey: nextInterpreterFormKey(),
    credentialType: "certificate",
    title: "",
    issuer: "",
    issuedAt: "",
    expiresAt: "",
    documentUrl: "",
    documentId: "",
    documentName: "",
    notes: "",
  };
}

export function emptyCreateInterpreterAccountForm(): CreateInterpreterAccountForm {
  return {
    name: "",
    email: "",
    password: "",
    role: "interpreter",
    status: "active",
    contractType: "employee",
    employmentKind: "internal",
    createUserAccount: true,
  };
}

export function credentialsToForm(value: unknown): CredentialForm[] {
  return Array.isArray(value)
    ? value
        .map((item) => asProfile(item))
        .map((item) => ({
          formKey: nextInterpreterFormKey(),
          credentialType: text(item.credentialType) || "certificate",
          title: text(item.title),
          issuer: text(item.issuer),
          issuedAt: text(item.issuedAt),
          expiresAt: text(item.expiresAt),
          documentUrl: text(item.documentUrl),
          documentId: text(item.documentId),
          documentName: text(item.documentName),
          notes: text(item.notes),
        }))
        .filter(
          (item) =>
            item.title || item.issuer || item.documentUrl || item.documentId,
        )
    : [];
}

export function credentialsToProfile(credentials: CredentialForm[]) {
  return credentials
    .filter((credential) => credential.title.trim())
    .map((credential) => ({
      credentialType: credential.credentialType || "certificate",
      title: credential.title.trim(),
      issuer: credential.issuer.trim(),
      issuedAt: credential.issuedAt,
      expiresAt: credential.expiresAt,
      documentUrl: credential.documentUrl.trim(),
      documentId: credential.documentId,
      notes: credential.notes.trim(),
    }));
}

export function profileToForm(profile: InterpreterProfile): InterpreterProfileForm {
  const contact = nested(profile, "contact");
  const compliance = nested(profile, "compliance");
  const finance = nested(profile, "finance");
  const access = nested(profile, "access");

  return {
    gender: text(profile.gender),
    birthDate: text(profile.birthDate),
    citizenships: Array.isArray(profile.citizenships)
      ? normalizeCitizenships(
          profile.citizenships.filter(
            (code): code is string => typeof code === "string",
          ),
        )
      : [],
    status: text(profile.status) || "active",
    contractType: text(profile.contractType),
    contractStartDate: text(profile.contractStartDate),
    contractEndDate: text(profile.contractEndDate),
    employmentKind: text(profile.employmentKind),
    phone: text(profile.phone) || text(contact.phone),
    emailSecure: bool(profile.emailSecure ?? contact.emailSecure),
    address: text(profile.address) || text(contact.address),
    emergencyContact:
      text(profile.emergencyContact) || text(contact.emergencyContact),
    workCountries: listText(profile.workCountries),
    workLocations: listText(profile.workLocations),
    languageProfile: text(profile.languageProfile),
    certificates: text(profile.certificates),
    credentials: credentialsToForm(profile.credentials),
    medicalKnowledge: text(profile.medicalKnowledge),
    trainingHistory: text(profile.trainingHistory),
    confidentialityStatus:
      text(profile.confidentialityStatus) ||
      text(compliance.confidentialityStatus),
    confidentialitySignedAt:
      text(profile.confidentialitySignedAt) ||
      text(compliance.confidentialitySignedAt),
    confidentialityDocumentUrl:
      text(profile.confidentialityDocumentUrl) ||
      text(compliance.confidentialityDocumentUrl),
    confidentialityDocumentId:
      text(profile.confidentialityDocumentId) ||
      text(compliance.confidentialityDocumentId),
    confidentialityDocumentName:
      text(profile.confidentialityDocumentName) ||
      text(compliance.confidentialityDocumentName),
    avvStatus: text(profile.avvStatus) || text(compliance.avvStatus),
    avvSignedAt: text(profile.avvSignedAt) || text(compliance.avvSignedAt),
    avvDocumentUrl:
      text(profile.avvDocumentUrl) || text(compliance.avvDocumentUrl),
    avvDocumentId: text(profile.avvDocumentId) || text(compliance.avvDocumentId),
    avvDocumentName:
      text(profile.avvDocumentName) || text(compliance.avvDocumentName),
    gdprTrainingAt:
      text(profile.gdprTrainingAt) || text(compliance.gdprTrainingAt),
    workPermitValidUntil: text(profile.workPermitValidUntil),
    hourlyRate: moneyInputText(text(profile.hourlyRate) || text(finance.hourlyRate)),
    salaryClass: text(profile.salaryClass) || text(finance.salaryClass),
    bankDetails: text(profile.bankDetails) || text(finance.bankDetails),
    taxNumber: text(profile.taxNumber) || text(finance.taxNumber),
    ustIdnr: text(profile.ustIdnr) || text(finance.ustIdnr),
    billingStatus: text(profile.billingStatus) || text(finance.billingStatus),
    weeklyCapacityHours: text(profile.weeklyCapacityHours),
    accessLevel: text(profile.accessLevel) || text(access.level),
    autoBlockPolicy:
      text(profile.autoBlockPolicy) || text(access.autoBlockPolicy),
    internalNotes: text(profile.internalNotes),
    equipment: listText(profile.equipment),
    retentionDeleteAt: text(profile.retentionDeleteAt),
    erasureRequestStatus: text(profile.erasureRequestStatus),
  };
}

export function formToProfile(form: InterpreterProfileForm) {
  return {
    gender: form.gender,
    birthDate: form.birthDate,
    citizenships: normalizeCitizenships(form.citizenships),
    status: form.status,
    contractType: form.contractType,
    contractStartDate: form.contractStartDate,
    contractEndDate: form.contractEndDate,
    employmentKind: form.employmentKind,
    phone: form.phone,
    emailSecure: form.emailSecure,
    address: form.address,
    emergencyContact: form.emergencyContact,
    workCountries: parseList(form.workCountries),
    workLocations: parseList(form.workLocations),
    languageProfile: form.languageProfile,
    certificates: form.certificates,
    credentials: credentialsToProfile(form.credentials),
    medicalKnowledge: form.medicalKnowledge,
    trainingHistory: form.trainingHistory,
    compliance: {
      confidentialityStatus: form.confidentialityStatus,
      confidentialitySignedAt: form.confidentialitySignedAt,
      confidentialityDocumentUrl: form.confidentialityDocumentUrl,
      confidentialityDocumentId: form.confidentialityDocumentId,
      avvStatus: form.avvStatus,
      avvSignedAt: form.avvSignedAt,
      avvDocumentUrl: form.avvDocumentUrl,
      avvDocumentId: form.avvDocumentId,
      gdprTrainingAt: form.gdprTrainingAt,
    },
    workPermitValidUntil: form.workPermitValidUntil,
    finance: {
      hourlyRate: form.hourlyRate.trim() ? parseMoneyInput(form.hourlyRate) : null,
      salaryClass: form.salaryClass,
      bankDetails: form.bankDetails,
      taxNumber: form.taxNumber,
      ustIdnr: form.ustIdnr,
      billingStatus: form.billingStatus,
    },
    weeklyCapacityHours: form.weeklyCapacityHours
      ? Number(form.weeklyCapacityHours)
      : null,
    access: {
      level: form.accessLevel,
      autoBlockPolicy: form.autoBlockPolicy,
    },
    internalNotes: form.internalNotes,
    equipment: parseList(form.equipment),
    retentionDeleteAt: form.retentionDeleteAt,
    erasureRequestStatus: form.erasureRequestStatus,
  };
}
