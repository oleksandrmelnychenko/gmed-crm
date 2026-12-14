import type { LeadDetail } from "@/lib/api/types";
import {
  appWallClock,
  isoToBerlinLocalInput,
  parseBerlinLocalInput,
} from "@/lib/app-time-zone";
import { moneyLineAmounts, normalizeMoneyInput, roundCents } from "@/lib/money";
import type {
  ClinicalMedication,
  ClinicalNarrative,
  ClinicalWarning,
} from "@/pages/patients/data/patient-clinical";

export function validMoneyInput(value: string) {
  const trimmed = value.trim();
  return !trimmed || /^\d+(?:[.,]\d{1,2})?$/u.test(trimmed);
}

export function validCostThresholdInput(value: string) {
  const trimmed = value.trim();
  if (!trimmed) return true;
  const amount = trimmed.replace(/\s*(?:€|eur)$/iu, "");
  return /^(?:\d+|\d{1,3}(?:\.\d{3})+)(?:,\d{1,2})?$/u.test(amount) || /^\d+\.\d{1,2}$/u.test(amount);
}

export function wizardMoneyForApi(value: string) {
  return value.trim() && validMoneyInput(value) ? normalizeMoneyInput(value) : null;
}

export type WizardStepId = "identity" | "eligibility" | "specialties";

export const PHASE_A_STEPS: readonly WizardStepId[] = [
  "identity",
  "eligibility",
  "specialties",
] as const;

export type LegalSex = "female" | "male" | "diverse" | "no_entry";

const VALID_LEGAL_SEX: readonly LegalSex[] = ["female", "male", "diverse", "no_entry"];

export type WizardDraft = {
  firstName: string;
  lastName: string;
  dateOfBirth: string;
  legalSex: LegalSex | "";
  email: string;
  phone: string;
  addressSupplement?: string;
  streetAddress: string;
  city: string;
  zipCode: string;
  primaryLanguage: string;
  needsInterpreter: boolean;
  primaryConcernText: string;
  additionalConcerns: string;
  selectedProgram: string;
  services: string[];
  requestedSpecialties: string[];
};

export function draftFromLead(lead: LeadDetail): WizardDraft {
  return {
    firstName: lead.first_name ?? "",
    lastName: lead.last_name ?? "",
    dateOfBirth: lead.date_of_birth ?? "",
    legalSex: (lead.legal_sex ?? "") as LegalSex | "",
    email: lead.email ?? "",
    phone: lead.phone ?? "",
    addressSupplement: lead.address_supplement ?? "",
    streetAddress: lead.street_address ?? "",
    city: lead.city ?? "",
    zipCode: lead.zip_code ?? "",
    primaryLanguage: offeredPreferredLanguage(lead.primary_language),
    needsInterpreter: lead.needs_interpreter ?? false,
    primaryConcernText: lead.primary_concern_text ?? "",
    additionalConcerns: lead.additional_concerns ?? "",
    selectedProgram: lead.selected_program ?? "",
    services: lead.services ?? [],
    requestedSpecialties: lead.requested_specialties ?? [],
  };
}

export function intakeAsksDiscoverySource(repeatIntake: boolean): boolean {
  return !repeatIntake;
}

export type LeadWizardEntryPoint = "lead" | "repeat-patient";

export function isRepeatIntakeLead(
  entryPoint: LeadWizardEntryPoint,
  lead: Pick<LeadDetail, "repeat_patient_id"> | null | undefined,
): boolean {
  return entryPoint === "repeat-patient" || Boolean(lead?.repeat_patient_id);
}

export function repeatIntakePatientId(
  repeatIntake: boolean,
  existingPatientId: string | null | undefined,
  lead: Pick<LeadDetail, "repeat_patient_id" | "prospect_patient_id"> | null | undefined,
): string | null {
  if (!repeatIntake) return null;
  return existingPatientId || lead?.repeat_patient_id || lead?.prospect_patient_id || null;
}

export function patientInsuranceCoversGermany(intakeProfile: unknown): "" | "yes" | "no" | "not_sure" {
  if (!intakeProfile || typeof intakeProfile !== "object") return "";
  const value = (intakeProfile as Record<string, unknown>).insurance_covers_germany;
  return value === "yes" || value === "no" || value === "not_sure" ? value : "";
}

export function insuranceAnswerFromStored({
  hasInsurance,
  insuranceType,
  insuranceProvider,
  insuranceNumber,
}: {
  hasInsurance: boolean | null | undefined;
  insuranceType: string | null | undefined;
  insuranceProvider?: string | null;
  insuranceNumber?: string | null;
}): "" | "yes" | "no" {
  if ((insuranceType ?? "").trim() === "self_pay") return "no";
  if (hasInsurance === true) return "yes";
  if (hasInsurance === false) return "no";
  return (insuranceType ?? "").trim() || (insuranceProvider ?? "").trim() || (insuranceNumber ?? "").trim() ? "yes" : "";
}

export function repeatIntakePatientNumber(
  existingPatientNumber: string | null | undefined,
  lead: Pick<LeadDetail, "repeat_patient_pid"> | null | undefined,
): string | null {
  return existingPatientNumber || lead?.repeat_patient_pid || null;
}

export function discoveryReferrerMissing(
  draft: { discoverySource: string; referrerPatientId: string },
  repeatIntake: boolean,
): boolean {
  return (
    intakeAsksDiscoverySource(repeatIntake) &&
    draft.discoverySource === "customer_referral" &&
    !draft.referrerPatientId
  );
}

export function isMinor(dateOfBirth: string, today: Date): boolean {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateOfBirth);
  if (!match) return false;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const parsed = new Date(Date.UTC(year, month - 1, day));
  if (
    parsed.getUTCFullYear() !== year ||
    parsed.getUTCMonth() !== month - 1 ||
    parsed.getUTCDate() !== day
  ) {
    return false;
  }
  const now = appWallClock(today);
  let age = now.year - year;
  const monthDelta = now.month - month;
  if (monthDelta < 0 || (monthDelta === 0 && now.day < day)) {
    age -= 1;
  }
  return age < 18;
}

function hasContact(draft: WizardDraft): boolean {
  return draft.email.trim().length > 0 || draft.phone.trim().length > 0;
}

export type WizardRequirement =
  | "first_name"
  | "last_name"
  | "date_of_birth"
  | "legal_sex"
  | "contact"
  | "primary_concern"
  | "specialty";

export function missingStepRequirements(
  step: WizardStepId,
  draft: WizardDraft,
): WizardRequirement[] {
  switch (step) {
    case "identity":
      return [
        ...(draft.firstName.trim() ? [] : (["first_name"] as const)),
        ...(draft.lastName.trim() ? [] : (["last_name"] as const)),
        ...(draft.dateOfBirth ? [] : (["date_of_birth"] as const)),
        ...((VALID_LEGAL_SEX as readonly string[]).includes(draft.legalSex)
          ? []
          : (["legal_sex"] as const)),
        ...(hasContact(draft) ? [] : (["contact"] as const)),
      ];
    case "eligibility":
      return draft.primaryConcernText.trim() ? [] : ["primary_concern"];
    case "specialties":
      return draft.requestedSpecialties.length > 0 ? [] : ["specialty"];
  }
}

export function stepIsComplete(step: WizardStepId, draft: WizardDraft): boolean {
  return missingStepRequirements(step, draft).length === 0;
}

export function completedSteps(draft: WizardDraft): WizardStepId[] {
  return PHASE_A_STEPS.filter((step) => stepIsComplete(step, draft));
}

export function canConvert(draft: WizardDraft): boolean {
  return PHASE_A_STEPS.every((step) => stepIsComplete(step, draft));
}

export function nextStep(step: WizardStepId): WizardStepId | null {
  const index = PHASE_A_STEPS.indexOf(step);
  return index >= 0 && index < PHASE_A_STEPS.length - 1
    ? PHASE_A_STEPS[index + 1]
    : null;
}

export function prevStep(step: WizardStepId): WizardStepId | null {
  const index = PHASE_A_STEPS.indexOf(step);
  return index > 0 ? PHASE_A_STEPS[index - 1] : null;
}

export function wizardUpdatePayload(
  draft: WizardDraft,
  currentStep: WizardStepId,
): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    requested_specialties: draft.requestedSpecialties,
    wizard_state: { step: currentStep, completed: completedSteps(draft) },
    ...(draft.addressSupplement !== undefined ? { address_supplement: draft.addressSupplement.trim() } : {}),
    street_address: draft.streetAddress.trim(),
    city: draft.city.trim(),
    zip_code: draft.zipCode.trim(),
    needs_interpreter: draft.needsInterpreter,
    primary_concern_text: draft.primaryConcernText.trim(),
    additional_concerns: draft.additionalConcerns.trim(),
    services: draft.services,
  };
  if (draft.firstName.trim()) payload.first_name = draft.firstName.trim();
  if (draft.lastName.trim()) payload.last_name = draft.lastName.trim();
  if (draft.dateOfBirth) payload.date_of_birth = draft.dateOfBirth;
  if (draft.legalSex) payload.legal_sex = draft.legalSex;
  if (draft.email.trim()) payload.email = draft.email.trim();
  if (draft.phone.trim()) payload.phone = draft.phone.trim();
  if (draft.primaryLanguage.trim()) payload.primary_language = draft.primaryLanguage.trim();
  if (draft.selectedProgram.trim()) payload.selected_program = draft.selectedProgram.trim();
  return payload;
}

export function orderNeedsDescription(draft: WizardDraft): string {
  const parts: string[] = [];
  if (draft.primaryConcernText.trim()) parts.push(draft.primaryConcernText.trim());
  if (draft.additionalConcerns.trim()) parts.push(draft.additionalConcerns.trim());
  if (draft.requestedSpecialties.length > 0) {
    parts.push(`Fachrichtungen: ${draft.requestedSpecialties.join(", ")}`);
  }
  return parts.join("\n");
}

export function resumeStep(lead: LeadDetail): WizardStepId {
  const raw = lead.wizard_state?.["step"];
  if (typeof raw === "string" && (PHASE_A_STEPS as readonly string[]).includes(raw)) {
    return raw as WizardStepId;
  }
  return "identity";
}

export type WizardOrderResume = {
  orderId: string;
  patientId: string;
  patientPid: string;
  savedOrderLineKeys: string[];
  orderLines: WizardOrderLine[];
  guardian: GuardianDraft;
  clinicalIntake: ClinicalIntakeDraft;
  startContract: boolean;
  contractId: string | null;
};

function stringArrayFromUnknown(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string")
    : [];
}

function recordFromUnknown(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function stringFromUnknown(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function orderLinesFromUnknown(value: unknown): WizardOrderLine[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item, index) => {
    const record = recordFromUnknown(item);
    const description = stringFromUnknown(record["description"]);
    const quantity = stringFromUnknown(record["quantity"], "1");
    const unitPrice = stringFromUnknown(record["unitPrice"], "0");
    const vatRate = stringFromUnknown(record["vatRate"], "19");
    const clientKey =
      stringFromUnknown(record["clientKey"]).trim() ||
      `restored-${index}-${description.trim().toLowerCase()}-${quantity}-${unitPrice}-${vatRate}`;
    return [{ clientKey, description, quantity, unitPrice, vatRate }];
  });
}

function guardianFromUnknown(value: unknown): GuardianDraft {
  const record = recordFromUnknown(value);
  return {
    name: stringFromUnknown(record["name"]),
    phone: stringFromUnknown(record["phone"]),
  };
}

function clinicalIntakeFromUnknown(
  value: unknown,
  fallback: ClinicalIntakeDraft,
): ClinicalIntakeDraft {
  const record = recordFromUnknown(value);
  return Object.fromEntries(
    Object.entries(fallback).map(([key, fallbackValue]) => [
      key,
      stringFromUnknown(record[key], fallbackValue),
    ]),
  ) as ClinicalIntakeDraft;
}

export function orderResumeFromLead(lead: LeadDetail): WizardOrderResume | null {
  const state = lead.wizard_state;
  if (!state || state["phase"] !== "order") return null;
  const orderId = state["order_id"];
  const statePatientId = state["patient_id"];
  const patientId = lead.converted_patient_id;
  if (typeof orderId !== "string" || !orderId || !patientId) return null;
  if (typeof statePatientId === "string" && statePatientId !== patientId) return null;
  const leadDraft = draftFromLead(lead);
  const contractId = state["contract_id"];
  return {
    orderId,
    patientId,
    patientPid: stringFromUnknown(state["patient_pid"]),
    savedOrderLineKeys: stringArrayFromUnknown(state["saved_order_line_keys"]),
    orderLines: orderLinesFromUnknown(state["order_lines"]),
    guardian: guardianFromUnknown(state["guardian"]),
    clinicalIntake: clinicalIntakeFromUnknown(
      state["clinical_intake"],
      blankClinicalIntake(leadDraft),
    ),
    startContract: state["start_contract"] !== false,
    contractId: typeof contractId === "string" && contractId ? contractId : null,
  };
}

export type OrderResumeStateInput = {
  patientId: string;
  patientPid?: string;
  orderId: string;
  savedOrderLineKeys?: string[];
  orderLines: WizardOrderLine[];
  guardian: GuardianDraft;
  clinicalIntake: ClinicalIntakeDraft;
  startContract: boolean;
  contractId?: string | null;
};

export function orderResumeWizardState(
  draft: WizardDraft,
  currentStep: WizardStepId,
  input: OrderResumeStateInput,
): Record<string, unknown> {
  return {
    step: currentStep,
    completed: completedSteps(draft),
    phase: "order",
    patient_id: input.patientId,
    patient_pid: input.patientPid ?? "",
    order_id: input.orderId,
    saved_order_line_keys: input.savedOrderLineKeys ?? [],
    order_lines: input.orderLines,
    guardian: input.guardian,
    clinical_intake: input.clinicalIntake,
    start_contract: input.startContract,
    contract_id: input.contractId ?? null,
    contract_started: Boolean(input.contractId),
  };
}

export function prepaymentDueAtPatch(
  prepaymentRequired: boolean,
  typedDeadline: string,
  persistedDueAt: string | null | undefined,
): string | undefined {
  if (!prepaymentRequired) return undefined;
  const typed = typedDeadline.trim();
  if (typed === isoToBerlinLocalInput(persistedDueAt)) return undefined;
  if (!typed) return "";
  return parseBerlinLocalInput(typed)?.toISOString();
}

export type WizardOrderLine = {
  clientKey: string;
  description: string;
  quantity: string;
  unitPrice: string;
  vatRate: string;
};

let orderLineSequence = 0;

function nextOrderLineClientKey(): string {
  orderLineSequence += 1;
  return `wizard-line-${Date.now()}-${orderLineSequence}`;
}

export function blankOrderLine(clientKey = nextOrderLineClientKey()): WizardOrderLine {
  return { clientKey, description: "", quantity: "1", unitPrice: "0", vatRate: "19" };
}

function numberOrNull(value: string): number | null {
  const normalized = value.replace(",", ".").trim();
  if (!normalized) return null;
  const parsed = Number(normalized);
  return Number.isFinite(parsed) ? parsed : null;
}

function moneyOrNull(value: string): number | null {
  const normalized = normalizeMoneyInput(value);
  return normalized === null ? null : Number(normalized);
}

export function orderLineIsValid(line: WizardOrderLine): boolean {
  const quantity = numberOrNull(line.quantity);
  const unitPrice = moneyOrNull(line.unitPrice);
  const vatRate = numberOrNull(line.vatRate);
  return (
    line.description.trim().length > 0 &&
    quantity !== null &&
    quantity > 0 &&
    unitPrice !== null &&
    unitPrice >= 0 &&
    vatRate !== null &&
    vatRate >= 0 &&
    vatRate <= 100
  );
}

export function orderLineIsBlank(line: WizardOrderLine): boolean {
  return (
    line.description.trim().length === 0 &&
    numberOrNull(line.quantity) === 1 &&
    moneyOrNull(line.unitPrice) === 0 &&
    numberOrNull(line.vatRate) === 19
  );
}

export function orderLinesAreReady(lines: WizardOrderLine[]): boolean {
  const enteredLines = lines.filter((line) => !orderLineIsBlank(line));
  return enteredLines.length > 0 && enteredLines.every(orderLineIsValid);
}

export type CostEstimate = { net: number; vat: number; gross: number };

export function costEstimate(lines: WizardOrderLine[]): CostEstimate {
  let net = 0;
  let vat = 0;
  let gross = 0;
  for (const line of lines) {
    if (!orderLineIsValid(line)) continue;
    const amounts = moneyLineAmounts(
      numberOrNull(line.quantity) ?? 0,
      moneyOrNull(line.unitPrice) ?? 0,
      numberOrNull(line.vatRate) ?? 0,
    );
    net += amounts.net;
    vat += amounts.vat;
    gross += amounts.gross;
  }
  return { net: roundCents(net), vat: roundCents(vat), gross: roundCents(gross) };
}

export function orderLineClientReference(leadId: string, line: WizardOrderLine): string {
  return `lead-wizard:${leadId}:${line.clientKey}`;
}

export function orderLinePayload(
  line: WizardOrderLine,
  patientId?: string,
  clientReference?: string,
): Record<string, unknown> {
  return {
    ...(patientId ? { patient_id: patientId } : {}),
    description: line.description.trim(),
    quantity: numberOrNull(line.quantity) ?? 0,
    unit_price: moneyOrNull(line.unitPrice) ?? 0,
    vat_rate: numberOrNull(line.vatRate) ?? 0,
    ...(clientReference ? { client_reference: clientReference } : {}),
  };
}

export function orderLineFingerprint(line: WizardOrderLine): string {
  return [
    line.description.trim().toLowerCase(),
    numberOrNull(line.quantity) ?? 0,
    moneyOrNull(line.unitPrice) ?? 0,
    numberOrNull(line.vatRate) ?? 0,
  ].join("|");
}

export type GuardianDraft = { name: string; phone: string };

export function blankGuardian(): GuardianDraft {
  return { name: "", phone: "" };
}

export function guardianIsComplete(guardian: GuardianDraft): boolean {
  return guardian.name.trim().length > 0;
}

export function canFinishOrder(minor: boolean, guardian: GuardianDraft): boolean {
  return !minor || guardianIsComplete(guardian);
}

export function guardianPayload(guardian: GuardianDraft): Record<string, unknown> {
  return {
    related_name: guardian.name.trim(),
    relation_type: "guardian",
    phone: guardian.phone.trim() || null,
    is_emergency_contact: true,
  };
}

export type ClinicalIntakeDraft = {
  currentComplaint: string;
  anamneseHistory: string;
  medicationName: string;
  medicationStrength: string;
  medicationForm: string;
  medicationRoute: string;
  medicationDose: string;
  medicationReason: string;
  medicationNotes: string;
  allergyLabel: string;
  allergyReaction: string;
  allergySeverity: string;
  allergyNotes: string;
  caveLabel: string;
  caveNotes: string;
};

export function blankClinicalIntake(
  draft?: Pick<WizardDraft, "primaryConcernText" | "additionalConcerns">,
): ClinicalIntakeDraft {
  return {
    currentComplaint: draft?.primaryConcernText ?? "",
    anamneseHistory: draft?.additionalConcerns ?? "",
    medicationName: "",
    medicationStrength: "",
    medicationForm: "TABL",
    medicationRoute: "Oral",
    medicationDose: "",
    medicationReason: "",
    medicationNotes: "",
    allergyLabel: "",
    allergyReaction: "",
    allergySeverity: "",
    allergyNotes: "",
    caveLabel: "",
    caveNotes: "",
  };
}

function trimOrNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function clinicalIntakeHasNarrative(intake: ClinicalIntakeDraft): boolean {
  return Boolean(
    trimOrNull(intake.currentComplaint) || trimOrNull(intake.anamneseHistory),
  );
}

export function clinicalIntakeHasMedication(intake: ClinicalIntakeDraft): boolean {
  return Boolean(trimOrNull(intake.medicationName));
}

export function clinicalIntakeHasAllergy(intake: ClinicalIntakeDraft): boolean {
  return Boolean(trimOrNull(intake.allergyLabel));
}

export function clinicalIntakeHasCave(intake: ClinicalIntakeDraft): boolean {
  return Boolean(trimOrNull(intake.caveLabel));
}

export function clinicalNarrativePayload(
  intake: ClinicalIntakeDraft,
  existing: Partial<ClinicalNarrative> | null = null,
): ClinicalNarrative {
  return {
    id: existing?.id ?? null,
    anamnese_aktuelle:
      trimOrNull(intake.currentComplaint) ?? existing?.anamnese_aktuelle ?? null,
    anamnese_vorgeschichte:
      trimOrNull(intake.anamneseHistory) ?? existing?.anamnese_vorgeschichte ?? null,
    anamnese_vegetative: existing?.anamnese_vegetative ?? null,
    anamnese_sozial: existing?.anamnese_sozial ?? null,
    anamnese_familie: existing?.anamnese_familie ?? null,
    beurteilung: existing?.beurteilung ?? null,
    anamnese_at: existing?.anamnese_at ?? new Date().toISOString(),
    is_active: true,
  };
}

export function clinicalMedicationPayload(
  intake: ClinicalIntakeDraft,
): ClinicalMedication | null {
  const wirkstoff = trimOrNull(intake.medicationName);
  if (!wirkstoff) return null;
  return {
    provider_id: null,
    provider_name: null,
    doctor_id: null,
    doctor_name: null,
    doctor_title: null,
    doctor_fachbereich: null,
    category: "dauer",
    wirkstoff,
    handelsname: "",
    staerke: trimOrNull(intake.medicationStrength),
    form: trimOrNull(intake.medicationForm) ?? "TABL",
    einnahmeform: trimOrNull(intake.medicationRoute) ?? "Oral",
    dose_morgens: trimOrNull(intake.medicationDose),
    dose_mittags: null,
    dose_abends: null,
    dose_nachts: null,
    einheit: null,
    hinweis: trimOrNull(intake.medicationNotes),
    grund: trimOrNull(intake.medicationReason),
    verordnet_am: null,
    einnahme_von: null,
    einnahme_bis: null,
    status: "aktiv",
    apothekenpflichtig: false,
    rezeptpflichtig: false,
    btm: false,
    aut_idem_sperre: false,
    abgabebeschraenkung: false,
    sonstige_vermerke: null,
    on_hold: false,
    hold_from: null,
    hold_until: null,
    hold_note: null,
  };
}

function normalizedFingerprint(parts: Array<string | null | undefined>): string {
  return parts.map((part) => part?.trim().toLowerCase() ?? "").join("|");
}

export function clinicalMedicationFingerprint(item: ClinicalMedicationLike): string {
  return normalizedFingerprint([
    item.wirkstoff,
    item.handelsname,
    item.staerke,
    item.form,
    item.einnahmeform,
    item.dose_morgens,
    item.grund,
    item.hinweis,
  ]);
}

type ClinicalMedicationLike = Pick<
  ClinicalMedication,
  | "wirkstoff"
  | "handelsname"
  | "staerke"
  | "form"
  | "einnahmeform"
  | "dose_morgens"
  | "grund"
  | "hinweis"
>;

type ClinicalWarningLike = Pick<
  ClinicalWarning,
  "kind" | "label" | "reaction" | "severity" | "note"
>;

export function clinicalWarningPayload(
  intake: ClinicalIntakeDraft,
  kind: "allergie" | "cave",
): ClinicalWarning | null {
  const label =
    kind === "allergie" ? trimOrNull(intake.allergyLabel) : trimOrNull(intake.caveLabel);
  if (!label) return null;
  return {
    kind,
    label,
    reaction: kind === "allergie" ? trimOrNull(intake.allergyReaction) : null,
    severity: kind === "allergie" ? trimOrNull(intake.allergySeverity) : null,
    note: kind === "allergie" ? trimOrNull(intake.allergyNotes) : trimOrNull(intake.caveNotes),
  };
}

export const PREFERRED_LANGUAGE_CODES = ["de", "ru", "es", "en"] as const;

export function offeredPreferredLanguage(code: string | null | undefined): string {
  const value = code?.trim() ?? "";
  const key = value.toLowerCase().replaceAll("_", "-");
  return key === "ua" || key.split("-")[0] === "uk" ? "" : value;
}

export function preferredLanguageOptions<Option extends { value: string }>(
  options: readonly Option[],
  current = "",
): Option[] {
  const codes: string[] = [...PREFERRED_LANGUAGE_CODES];
  const kept = offeredPreferredLanguage(current);
  if (kept && !codes.includes(kept)) codes.push(kept);
  return codes.flatMap((code) => options.find((option) => option.value === code) ?? []);
}

export function namedLanguageOptions<Option extends { value: string; labelDe: string; labelRu: string }>(
  options: readonly Option[],
  lang: "de" | "ru",
): Option[] {
  const seen = new Set<string>();
  return options.filter((option) => {
    const label = (lang === "de" ? option.labelDe : option.labelRu).trim().toLowerCase();
    if (label === "" || label === option.value.trim().toLowerCase() || seen.has(label)) return false;
    seen.add(label);
    return true;
  });
}

export function agencyOrderConfirmationBlocked(signedPatient: boolean, signedAgency: boolean): boolean {
  return !signedPatient && !signedAgency;
}

export function clinicalWarningFingerprint(item: ClinicalWarningLike): string {
  return normalizedFingerprint([
    item.kind,
    item.label,
    item.reaction,
    item.severity,
    item.note,
  ]);
}
