import { ApiRequestError, isLocalizedApiError } from "@/lib/api";
import type { Translations } from "@/lib/i18n";
import { hasAnyCapability, type Actor } from "@/lib/permissions";

export function canWritePrivacyRegister(actor: Actor): boolean {
  return hasAnyCapability(actor, ["admin.compliance", "patients.medical.edit"]);
}

export function offersOpenBusinessHold(record: {
  request_type: string;
  hold_reason?: string | null;
  patient_open_business?: boolean;
}): boolean {
  if (record.request_type !== "erasure") return false;
  return record.patient_open_business === true || record.hold_reason === "open_business";
}

export function registerPatientReady(state: {
  activePatientId: string;
  pickedPatientId: string;
  loading: boolean;
  error: string;
}): boolean {
  const active = state.activePatientId.trim();
  return Boolean(active) && state.pickedPatientId.trim() === active && !state.loading && !state.error;
}

export type ConsentAction = "grant" | "revoke";

const PRIVACY_REQUEST_ERROR_KEYS: Record<string, string> = {
  "Privacy request must be approved before execution": "compliance_error_not_approved",
  "Only CEO or IT admin can execute this privacy request type": "compliance_error_execute_role",
  "Verify and record the requester's identity before executing this request":
    "compliance_error_identity_required",
  "Privacy request was already executed": "compliance_error_already_executed",
  "Unknown privacy request type": "compliance_error_unknown_type",
  "Privacy request not found": "compliance_error_not_found",
  "Patient not found": "compliance_error_not_found",
  "Rejecting a request needs a reason of at least 10 characters for the data subject":
    "compliance_error_reason_required",
  "Revising an approved request needs a reason of at least 10 characters":
    "compliance_error_reason_required",
  "An extension needs a reason of at least 10 characters": "compliance_error_reason_required",
  "The reason must be between 10 and 2000 characters": "compliance_error_reason_required",
  "reason must be between 10 and 2000 characters": "compliance_error_reason_required",
  "Only CEO or IT admin can revise an approved privacy request": "compliance_error_revise_role",
  "Privacy request can no longer be reviewed": "compliance_error_closed",
  "Privacy request is already closed": "compliance_error_closed",
  "Privacy request is already approved": "compliance_error_already_approved",
  "The deadline of this request was already extended once": "compliance_error_extended_once",
  "Privacy review action is invalid": "compliance_error_invalid_input",
  "Unknown step": "compliance_error_invalid_input",
  "Unknown identity verification method": "compliance_error_invalid_input",
  "Unknown notification channel": "compliance_error_invalid_input",
};

export function privacyRequestErrorMessage(error: unknown, t: Translations): string {
  if (isLocalizedApiError(error)) return error.message;
  const message = error instanceof Error ? error.message : String(error);
  const key = PRIVACY_REQUEST_ERROR_KEYS[message.trim()];
  if (key && t.uiText[key]) return t.uiText[key];
  if (error instanceof ApiRequestError && error.status === 403) return t.uiText.compliance_error_forbidden;
  if (error instanceof ApiRequestError && (error.status ?? 0) >= 500) return t.uiText.compliance_error_failed;
  return message || t.uiText.compliance_error_failed;
}

export function buildConsentFormPatchAfterSuccess(action: ConsentAction) {
  if (action === "revoke") {
    return {
      consentExpiresAt: "",
      consentNote: "",
    };
  }

  return {
    consentNote: "",
  };
}

export function privacySourceUiKey(
  source: string,
  createdVia?: string | null,
): string | null {
  if (createdVia === "retention_sweep") return "privacy_source_retention_sweep";
  if (createdVia === "legacy_anonymize_endpoint") return "privacy_source_direct_erasure";
  if (source === "patient_request") {
    return createdVia === "patient_self_service"
      ? "privacy_source_patient_request_portal"
      : "privacy_source_patient_request_staff";
  }
  return null;
}

const PATIENT_EXPORT_ROLES = new Set(["ceo", "patient_manager"]);

export function canExportPatientData(role: string | null | undefined): boolean {
  return PATIENT_EXPORT_ROLES.has(role ?? "");
}

export type PatientLabelSource = {
  patient_pid?: string | null;
  patient_name?: string | null;
};

export function patientLabel(patientPid?: string | null, patientName?: string | null) {
  const normalizedName = patientName?.trim();
  const normalizedPid = patientPid?.trim();
  if (normalizedPid && normalizedName) {
    return `${normalizedPid} - ${normalizedName}`;
  }
  return normalizedPid || normalizedName || "";
}

export function resolveActivePatientLabel(
  patientId: string,
  options: ReadonlyArray<{ id: string; label: string }>,
  requests: ReadonlyArray<PatientLabelSource & { patient_id?: string }>,
  loaded?: PatientLabelSource | null,
): string {
  if (!patientId) return "";
  const option = options.find((candidate) => candidate.id === patientId);
  if (option?.label.trim()) return option.label;
  const request = requests.find(
    (candidate) => !candidate.patient_id || candidate.patient_id === patientId,
  );
  const fromRequest = request ? patientLabel(request.patient_pid, request.patient_name) : "";
  if (fromRequest) return fromRequest;
  return loaded ? patientLabel(loaded.patient_pid, loaded.patient_name) : "";
}
