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

/**
 * Pure logic for the staff lead-processing wizard, Phase A (before conversion
 * to a patient). Kept free of React so it can be unit-tested and reused.
 * Phase B (clinical / order / contracts / compliance) runs against the patient
 * after {@link canConvert} is satisfied and the lead is wizard-converted.
 */

/** Euros with at most two decimals and no thousands separator: «1.500» would read as 1,50. */
export function validMoneyInput(value: string) {
  const trimmed = value.trim();
  return !trimmed || /^\d+(?:[.,]\d{1,2})?$/u.test(trimmed);
}

/**
 * The framework contract's budget threshold (§ 2), as the server takes it
 * (`money::parse_non_negative_amount`): empty, or an amount of at least 0 —
 * «500», «500,00», «1.500,00», «1500.5», optionally with «€». «abc» and «-500»
 * were saved and printed in the contract (QA 2026-11-11 V-13).
 */
export function validCostThresholdInput(value: string) {
  const trimmed = value.trim();
  if (!trimmed) return true;
  const amount = trimmed.replace(/\s*(?:€|eur)$/iu, "");
  return /^(?:\d+|\d{1,3}(?:\.\d{3})+)(?:,\d{1,2})?$/u.test(amount) || /^\d+\.\d{1,2}$/u.test(amount);
}

/**
 * A typed amount in the API's "87.40" form, null when empty or refused by
 * {@link validMoneyInput}: «87,40» was sent as typed and came back 422 while
 * the summary beside it showed 87,40 € (QA 2026-11-01, V1).
 */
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
  dateOfBirth: string; // YYYY-MM-DD, or "" when unknown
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

/**
 * "How did you hear about us?" is asked on a first intake only. A repeat
 * intake is a new order for a known patient, so the acquisition source and
 * the customer referral are neither shown nor required again
 * (docs/architecture/patient-order-wizard-plan_ua.md).
 */
export function intakeAsksDiscoverySource(repeatIntake: boolean): boolean {
  return !repeatIntake;
}

export type LeadWizardEntryPoint = "lead" | "repeat-patient";

/**
 * A lead opened for an existing patient is a repeat intake wherever the wizard
 * is opened from: the patient card passes its entry point, the leads registry
 * only has the lead's `repeat_patient_id`. Both run the repeat mode (document
 * review, debt check, closing the request instead of creating a patient).
 */
export function isRepeatIntakeLead(
  entryPoint: LeadWizardEntryPoint,
  lead: Pick<LeadDetail, "repeat_patient_id"> | null | undefined,
): boolean {
  return entryPoint === "repeat-patient" || Boolean(lead?.repeat_patient_id);
}

/**
 * The existing patient whose documents, contracts and debt a repeat intake
 * reviews; `null` for a first intake. A first intake that has already
 * created its patient only has `prospect_patient_id`, which is not a repeat.
 */
export function repeatIntakePatientId(
  repeatIntake: boolean,
  existingPatientId: string | null | undefined,
  lead: Pick<LeadDetail, "repeat_patient_id" | "prospect_patient_id"> | null | undefined,
): string | null {
  if (!repeatIntake) return null;
  return existingPatientId || lead?.repeat_patient_id || lead?.prospect_patient_id || null;
}

/**
 * Whether the insurance covers treatment in Germany, as the patient's first
 * request stated it (`intake_profile.insurance_covers_germany`): the patient
 * file has no field of its own, so a repeat request starts from it.
 */
export function patientInsuranceCoversGermany(intakeProfile: unknown): "" | "yes" | "no" | "not_sure" {
  if (!intakeProfile || typeof intakeProfile !== "object") return "";
  const value = (intakeProfile as Record<string, unknown>).insurance_covers_germany;
  return value === "yes" || value === "no" || value === "not_sure" ? value : "";
}

/**
 * The answer to «Есть ли медицинская страховка» from what is stored: a self
 * payer (`insurance_type: "self_pay"`) has none, whatever an older
 * `has_insurance` says — a repeat request prefilled «Да / Самооплата» and
 * then asked for insurer and policy number (QA 2026-10-25, F-W7).
 */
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

/** The patient number shown next to "Повторное обращение". */
export function repeatIntakePatientNumber(
  existingPatientNumber: string | null | undefined,
  lead: Pick<LeadDetail, "repeat_patient_pid"> | null | undefined,
): string | null {
  return existingPatientNumber || lead?.repeat_patient_pid || null;
}

/** The recommending customer is required once "customer referral" is picked. */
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

/** True when the person is younger than 18 on the Berlin date of `today` — i.e. a child (#2). */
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

/** All lead-capture steps must be complete before convert-then-comply begins. */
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

/**
 * The payload for `POST /leads/{id}/update`. Only fields the backend would
 * reject when empty (name, legal sex, date of birth, contact, language,
 * program) are omitted while blank; free-text and array fields are always sent
 * so a cleared field actually clears. `requested_specialties` and `wizard_state`
 * (the resume marker) are always included.
 */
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

/**
 * Compose the draft order's `needs_description` from the wizard's concern and
 * requested specialists — this is what makes "form the order" (#8) carry the
 * qualification the staff captured, rather than an empty order.
 */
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

/**
 * The `prepayment_due_at` to send with a commercial save of the lead wizard,
 * or `undefined` when the order already holds the typed deadline. The field
 * commits on blur, but an action started without that blur (e.g. "Подтвердить
 * смету" right after picking the date) must still save what staff typed:
 * otherwise the reload after the action shows the order's empty deadline.
 * An empty field clears the deadline; an incomplete value is not sent.
 */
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

/**
 * Phase B — after the lead is converted, the wizard forms the actual order (#8):
 * real Leistungen (line items) with a live Kostenschätzung. Kept as pure logic
 * so the money maths and validation are unit-testable.
 */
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

// Prices are typed in the German money format like every money field (owner 2026-11-11).
function moneyOrNull(value: string): number | null {
  const normalized = normalizeMoneyInput(value);
  return normalized === null ? null : Number(normalized);
}

/** A line is billable once its description and monetary fields are valid. */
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

/** At least one valid line is required; untouched extra rows are ignored. */
export function orderLinesAreReady(lines: WizardOrderLine[]): boolean {
  const enteredLines = lines.filter((line) => !orderLineIsBlank(line));
  return enteredLines.length > 0 && enteredLines.every(orderLineIsValid);
}

export type CostEstimate = { net: number; vat: number; gross: number };

/**
 * Kostenschätzung across the valid lines: net, VAT and gross totals, rounded
 * per line and half away from zero like the server quote.
 */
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

/** The `POST /orders/{id}/leistungen` payload for one line. */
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

/**
 * Guardian branch (#2/#11): a minor cannot hold a plan alone, so before the
 * wizard finishes it must capture the legal guardian, recorded as a
 * `guardian` patient relation. Pure logic so the gate is unit-testable.
 */
export type GuardianDraft = { name: string; phone: string };

export function blankGuardian(): GuardianDraft {
  return { name: "", phone: "" };
}

export function guardianIsComplete(guardian: GuardianDraft): boolean {
  return guardian.name.trim().length > 0;
}

/**
 * Whether the wizard may finish: an adult can always finish; a minor may only
 * finish once a guardian has been named (#2/#11).
 */
export function canFinishOrder(minor: boolean, guardian: GuardianDraft): boolean {
  return !minor || guardianIsComplete(guardian);
}

/** The `POST /patients/{id}/relations` payload for the captured guardian. */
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

/**
 * The languages GMED serves (owner 2026-10-29; no Ukrainian since 2026-12-09, QA T9-15):
 * «Предпочитаемый язык» offers these, in this order.
 */
export const PREFERRED_LANGUAGE_CODES = ["de", "ru", "es", "en"] as const;

/**
 * A stored preferred language as the choice of the form: a Ukrainian one
 * ("uk", "uk-UA", "ua") counts as none (owner 2026-12-09, QA T9-15).
 */
export function offeredPreferredLanguage(code: string | null | undefined): string {
  const value = code?.trim() ?? "";
  const key = value.toLowerCase().replaceAll("_", "-");
  return key === "ua" || key.split("-")[0] === "uk" ? "" : value;
}

/**
 * The options of «Предпочитаемый язык» in the wizard, the new-lead form and
 * the cabinet: [`PREFERRED_LANGUAGE_CODES`] in their order; a stored language
 * outside them (an older lead) is kept as the last option, a Ukrainian one not.
 */
export function preferredLanguageOptions<Option extends { value: string }>(
  options: readonly Option[],
  current = "",
): Option[] {
  const codes: string[] = [...PREFERRED_LANGUAGE_CODES];
  const kept = offeredPreferredLanguage(current);
  if (kept && !codes.includes(kept)) codes.push(kept);
  return codes.flatMap((code) => options.find((option) => option.value === code) ?? []);
}

/**
 * The languages of "Предпочитаемый язык": the ISO 639-1 list of the language
 * picker (`LANGUAGE_OPTIONS`, named by the browser's `Intl.DisplayNames`),
 * without the codes the browser has no name for in the UI language — those
 * would read "Aa (aa)". A stored code without a name is added by the field.
 */
export function namedLanguageOptions<Option extends { value: string; labelDe: string; labelRu: string }>(
  options: readonly Option[],
  lang: "de" | "ru",
): Option[] {
  // Each name once (QA 2026-10-11 N-02: Akan and Twi are both «Акан»); the
  // wizard adds the stored value itself when its option is not offered.
  const seen = new Set<string>();
  return options.filter((option) => {
    const label = (lang === "de" ? option.labelDe : option.labelRu).trim().toLowerCase();
    if (label === "" || label === option.value.trim().toLowerCase() || seen.has(label)) return false;
    seen.add(label);
    return true;
  });
}

/**
 * "Агентство подтвердило заказ" waits for the client's signature of the order:
 * the server refuses it before (409, `client_order_signature_missing`;
 * walk-through 2026-10-24). A confirmation already made stays removable.
 */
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
