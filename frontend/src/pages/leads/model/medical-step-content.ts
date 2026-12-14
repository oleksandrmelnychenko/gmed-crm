type TextRecord = Record<string, unknown> | null | undefined;

export type MedicalStepContent = {
  referrer: string;
  concern: string;
  anamnese?: string;
  narrative: TextRecord;
  diagnoses: readonly unknown[];
  medications: readonly unknown[];
  allergies: readonly unknown[];
  caves: readonly unknown[];
  hasMedicalRecords: boolean;
  medicalDocumentCount: number;
};

const NARRATIVE_TEXT_KEYS = [
  "anamnese_aktuelle",
  "anamnese_vorgeschichte",
  "anamnese_vegetative",
  "anamnese_sozial",
  "anamnese_familie",
  "beurteilung",
  "red_flags",
] as const;

const filled = (value: unknown) => typeof value === "string" && value.trim().length > 0;

export function medicalStepHasContent(content: MedicalStepContent): boolean {
  if (filled(content.referrer) || filled(content.concern) || filled(content.anamnese)) return true;
  const narrative = content.narrative;
  if (narrative && NARRATIVE_TEXT_KEYS.some((key) => filled(narrative[key]))) return true;
  const specializations = narrative?.specialization_ids;
  if (Array.isArray(specializations) && specializations.length > 0) return true;
  if (
    content.diagnoses.length > 0
    || content.medications.length > 0
    || content.allergies.length > 0
    || content.caves.length > 0
  ) return true;
  return content.hasMedicalRecords || content.medicalDocumentCount > 0;
}
