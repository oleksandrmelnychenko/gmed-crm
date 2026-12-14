import type { LeadDetail } from "@/lib/api/types";
import type {
  ClinicalDiagnosis,
  ClinicalMedication,
  ClinicalNarrative,
  ClinicalWarning,
  PatientClinicalProfile,
} from "@/pages/patients/data/patient-clinical";

import {
  LEAD_CLINICAL_DRAFT_SECTIONS,
  asRecord,
  firstBoolean,
  firstString,
  nullableString,
  recordFromUnknown,
  type Draft,
  type LeadClinicalDraftSection,
} from "./lead-wizard-types";

export function clinicalRowsFromLead(lead: LeadDetail) {
  const clinical = recordFromUnknown(lead.wizard_state?.["clinical_draft"]);
  const rows = <T,>(key: string, map: (row: Record<string, unknown>, index: number) => T) => (
    Array.isArray(clinical[key])
      ? (clinical[key] as unknown[]).map((item, index) => map(recordFromUnknown(item), index))
      : []
  );
  const narrativeRow = asRecord(clinical["narrative"]);
  const fallbackAnamnese = lead.additional_concerns?.trim() || null;
  const narrative: ClinicalNarrative | null = narrativeRow || fallbackAnamnese
    ? {
        id: narrativeRow && typeof narrativeRow.id === "string" ? narrativeRow.id : null,
        case_id: narrativeRow
          ? nullableString(narrativeRow, "case_id", "caseId")
          : null,
        anamnese_aktuelle: narrativeRow
          ? nullableString(narrativeRow, "anamnese_aktuelle") ?? fallbackAnamnese
          : fallbackAnamnese,
        anamnese_vorgeschichte: narrativeRow
          ? nullableString(narrativeRow, "anamnese_vorgeschichte")
          : null,
        anamnese_vegetative: narrativeRow
          ? nullableString(narrativeRow, "anamnese_vegetative")
          : null,
        anamnese_sozial: narrativeRow
          ? nullableString(narrativeRow, "anamnese_sozial")
          : null,
        anamnese_familie: narrativeRow
          ? nullableString(narrativeRow, "anamnese_familie")
          : null,
        beurteilung: narrativeRow ? nullableString(narrativeRow, "beurteilung") : null,
        anamnese_at: narrativeRow
          ? nullableString(narrativeRow, "anamnese_at", "anamneseAt")
          : null,
        is_active: narrativeRow?.is_active !== false,
        created_at: narrativeRow ? nullableString(narrativeRow, "created_at") : null,
        updated_at: narrativeRow ? nullableString(narrativeRow, "updated_at") : null,
      }
    : null;

  return {
    narrative,
    diagnoses: rows("diagnoses", (row, index): ClinicalDiagnosis => {
      const kindValue = firstString(row, "kind");
      const certaintyValue = firstString(row, "certainty");
      const chronificationValue = firstString(row, "chronifizierung", "chronification");
      const statusValue = firstString(row, "status");
      const sourceMode = firstString(row, "source_mode", "sourceMode");
      return {
        id: null,
        case_id: nullableString(row, "case_id", "caseId"),
        cid: firstString(row, "cid", "id") || `lead-diagnosis-${index + 1}`,
        parent_cid: nullableString(row, "parent_cid", "parentCid", "parent_id"),
        parent_id: null,
        kind: ["main", "secondary", "prozedur"].includes(kindValue)
          ? kindValue as ClinicalDiagnosis["kind"]
          : index === 0 ? "main" : "secondary",
        label: firstString(row, "label"),
        certainty: ["verdacht", "bestaetigt", "zustand_nach"].includes(certaintyValue)
          ? certaintyValue as ClinicalDiagnosis["certainty"]
          : "bestaetigt",
        chronifizierung: ["akut", "chronisch", "rezidivierend"].includes(chronificationValue)
          ? chronificationValue as ClinicalDiagnosis["chronifizierung"]
          : null,
        icd_code: nullableString(row, "icd_code", "icdCode"),
        ops_code: nullableString(row, "ops_code", "opsCode"),
        diagnosed_on: nullableString(row, "diagnosed_on", "diagnosedOn"),
        note: nullableString(row, "note"),
        source_mode: sourceMode === "extern" ? "extern" : "intern",
        provider_id: nullableString(row, "provider_id", "providerId"),
        provider_name: nullableString(row, "provider_name", "providerName"),
        doctor_id: nullableString(row, "doctor_id", "doctorId"),
        doctor_name: nullableString(row, "doctor_name", "doctorName"),
        doctor_title: nullableString(row, "doctor_title", "doctorTitle"),
        doctor_fachbereich: nullableString(row, "doctor_fachbereich", "doctorFachbereich"),
        external_clinic: nullableString(row, "external_clinic", "externalClinic"),
        external_doctor: nullableString(row, "external_doctor", "externalDoctor"),
        external_country: nullableString(row, "external_country", "externalCountry"),
        treating_doctor_id: nullableString(row, "treating_doctor_id", "treatingDoctorId"),
        treating_doctor_name: nullableString(row, "treating_doctor_name", "treatingDoctorName"),
        treating_doctor_title: nullableString(row, "treating_doctor_title", "treatingDoctorTitle"),
        treating_none: firstBoolean(row, "treating_none", "treatingNone"),
        status: ["active", "chronic", "resolved"].includes(statusValue)
          ? statusValue as ClinicalDiagnosis["status"]
          : chronificationValue === "chronisch" ? "chronic" : "active",
      };
    }),
    medications: rows("medications", (row, index): ClinicalMedication => {
      const categoryValue = firstString(row, "category");
      const statusValue = firstString(row, "status");
      const legacyStrength = [firstString(row, "dose"), firstString(row, "doseUnit")]
        .filter(Boolean)
        .join(" ");
      return {
        id: firstString(row, "id") || `lead-medication-${index + 1}`,
        provider_id: nullableString(row, "provider_id", "providerId"),
        provider_name: nullableString(row, "provider_name", "providerName"),
        doctor_id: nullableString(row, "doctor_id", "doctorId", "prescriberId"),
        doctor_name: nullableString(row, "doctor_name", "doctorName", "prescriber"),
        doctor_title: nullableString(row, "doctor_title", "doctorTitle"),
        doctor_fachbereich: nullableString(row, "doctor_fachbereich", "doctorFachbereich"),
        category: ["dauer", "besondere", "selbst"].includes(categoryValue)
          ? categoryValue as ClinicalMedication["category"]
          : firstString(row, "medicationType") === "permanent" ? "dauer" : "besondere",
        wirkstoff:
          nullableString(row, "wirkstoff", "activeIngredient") ??
          nullableString(row, "handelsname", "name"),
        handelsname: firstString(row, "handelsname", "name"),
        staerke: (nullableString(row, "staerke") ?? legacyStrength) || null,
        form: nullableString(row, "form"),
        einnahmeform: nullableString(row, "einnahmeform", "route"),
        dose_morgens: nullableString(row, "dose_morgens", "doseMorning"),
        dose_mittags: nullableString(row, "dose_mittags", "doseNoon"),
        dose_abends: nullableString(row, "dose_abends", "doseEvening"),
        dose_nachts: nullableString(row, "dose_nachts", "doseNight"),
        einheit: nullableString(row, "einheit", "unit"),
        hinweis: nullableString(row, "hinweis", "schedule", "note"),
        grund: nullableString(row, "grund", "reason"),
        verordnet_am: nullableString(row, "verordnet_am", "prescribedOn"),
        einnahme_von: nullableString(row, "einnahme_von", "since"),
        einnahme_bis: nullableString(row, "einnahme_bis", "expiryDate"),
        status: ["aktiv", "pausiert", "abgesetzt", "geplant"].includes(statusValue)
          ? statusValue as ClinicalMedication["status"]
          : "aktiv",
        apothekenpflichtig: firstBoolean(row, "apothekenpflichtig", "pharmacyOnly"),
        rezeptpflichtig: firstBoolean(row, "rezeptpflichtig", "prescriptionOnly"),
        btm: firstBoolean(row, "btm"),
        aut_idem_sperre: firstBoolean(row, "aut_idem_sperre", "autIdemBlocked"),
        abgabebeschraenkung: firstBoolean(row, "abgabebeschraenkung", "dispensingRestricted"),
        sonstige_vermerke: nullableString(row, "sonstige_vermerke", "otherNotes"),
        on_hold: firstBoolean(row, "on_hold", "onHold"),
        hold_from: nullableString(row, "hold_from", "holdFrom"),
        hold_until: nullableString(row, "hold_until", "holdUntil"),
        hold_note: nullableString(row, "hold_note", "holdNote"),
      };
    }),
    allergies: rows("allergies", (row, index): ClinicalWarning => ({
      id: firstString(row, "id") || `lead-allergy-${index + 1}`,
      kind: "allergie",
      label: firstString(row, "label"),
      reaction: nullableString(row, "reaction"),
      severity: nullableString(row, "severity"),
      note: nullableString(row, "note"),
    })),
    caves: rows("caves", (row, index): ClinicalWarning => ({
      id: firstString(row, "id") || `lead-cave-${index + 1}`,
      kind: "cave",
      label: firstString(row, "label"),
      reaction: null,
      severity: null,
      note: nullableString(row, "note"),
    })),
  };
}

const CLINICAL_UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

function clinicalText(value: string | null | undefined) {
  return value?.trim().toLowerCase().replace(/\s+/g, " ") ?? "";
}

function isPersistedClinicalId(value: string | null | undefined): value is string {
  return Boolean(value && CLINICAL_UUID_PATTERN.test(value));
}

function diagnosisMergeKey(item: ClinicalDiagnosis) {
  return [
    item.kind,
    clinicalText(item.label),
    clinicalText(item.icd_code),
    clinicalText(item.ops_code),
    item.diagnosed_on ?? "",
  ].join("|");
}

function medicationMergeKey(item: ClinicalMedication) {
  return [
    item.category,
    clinicalText(item.wirkstoff),
    clinicalText(item.handelsname),
    clinicalText(item.staerke),
    clinicalText(item.form),
    clinicalText(item.einnahmeform),
    clinicalText(item.dose_morgens),
    clinicalText(item.dose_mittags),
    clinicalText(item.dose_abends),
    clinicalText(item.dose_nachts),
    item.einnahme_von ?? "",
  ].join("|");
}

function warningMergeKey(item: ClinicalWarning) {
  return [item.kind, clinicalText(item.label)].join("|");
}

export function mergeDiagnoses(
  persisted: ClinicalDiagnosis[],
  local: ClinicalDiagnosis[],
  caseId: string,
) {
  const merged: ClinicalDiagnosis[] = persisted.map((item) => ({
    ...item,
    cid: item.cid ?? item.id ?? undefined,
    parent_cid: item.parent_cid ?? item.parent_id ?? null,
  }));
  const persistedById = new Map<string, number>();
  const persistedByKey = new Map<string, number>();
  merged.forEach((item, index) => {
    if (isPersistedClinicalId(item.id)) persistedById.set(item.id, index);
    persistedByKey.set(diagnosisMergeKey(item), index);
  });

  for (const item of local) {
    const idMatch = isPersistedClinicalId(item.id)
      ? persistedById.get(item.id)
      : undefined;
    if (idMatch !== undefined) {
      const serverItem = merged[idMatch]!;
      merged[idMatch] = {
        ...serverItem,
        ...item,
        id: serverItem.id,
        case_id: serverItem.case_id ?? null,
      };
      continue;
    }
    if (persistedByKey.has(diagnosisMergeKey(item))) continue;
    const next = {
      ...item,
      id: null,
      case_id: caseId,
    };
    merged.push(next);
    persistedByKey.set(diagnosisMergeKey(next), merged.length - 1);
  }
  return merged;
}

export function mergeMedications(
  persisted: ClinicalMedication[],
  local: ClinicalMedication[],
) {
  const merged = persisted.map((item) => ({ ...item }));
  const persistedById = new Map<string, number>();
  const persistedByKey = new Set<string>();
  merged.forEach((item, index) => {
    if (isPersistedClinicalId(item.id)) persistedById.set(item.id, index);
    persistedByKey.add(medicationMergeKey(item));
  });

  for (const item of local) {
    const idMatch = isPersistedClinicalId(item.id)
      ? persistedById.get(item.id)
      : undefined;
    if (idMatch !== undefined) {
      const serverItem = merged[idMatch]!;
      merged[idMatch] = { ...serverItem, ...item, id: serverItem.id };
      continue;
    }
    const key = medicationMergeKey(item);
    if (persistedByKey.has(key)) continue;
    const newItem: ClinicalMedication = { ...item };
    delete newItem.id;
    merged.push(newItem);
    persistedByKey.add(key);
  }
  return merged;
}

export function mergeWarnings(
  persisted: ClinicalWarning[],
  local: ClinicalWarning[],
) {
  const merged = persisted.map((item) => ({ ...item }));
  const persistedById = new Map<string, number>();
  const persistedByKey = new Set<string>();
  merged.forEach((item, index) => {
    if (isPersistedClinicalId(item.id)) persistedById.set(item.id, index);
    persistedByKey.add(warningMergeKey(item));
  });

  for (const item of local) {
    const idMatch = isPersistedClinicalId(item.id)
      ? persistedById.get(item.id)
      : undefined;
    if (idMatch !== undefined) {
      const serverItem = merged[idMatch]!;
      merged[idMatch] = { ...serverItem, ...item, id: serverItem.id };
      continue;
    }
    const key = warningMergeKey(item);
    if (persistedByKey.has(key)) continue;
    const newItem: ClinicalWarning = { ...item };
    delete newItem.id;
    merged.push(newItem);
    persistedByKey.add(key);
  }
  return merged;
}

const NARRATIVE_FIELDS = [
  "anamnese_aktuelle",
  "anamnese_vorgeschichte",
  "anamnese_vegetative",
  "anamnese_sozial",
  "anamnese_familie",
  "beurteilung",
] as const;

export function mergeNarrative(
  persisted: ClinicalNarrative | null,
  local: ClinicalNarrative | null,
  caseId: string,
) {
  if (!persisted) {
    return local ? {
      ...local,
      id: null,
      case_id: local.case_id ?? caseId,
    } : null;
  }
  if (!local) return persisted;
  if (isPersistedClinicalId(local.id) && local.id === persisted.id) {
    return {
      ...persisted,
      ...local,
      id: persisted.id,
      case_id: persisted.case_id ?? null,
    };
  }

  const hasIncomingChanges = NARRATIVE_FIELDS.some((field) => (
    clinicalText(local[field])
    && clinicalText(local[field]) !== clinicalText(persisted[field])
  ));
  if (!hasIncomingChanges) return persisted;

  return {
    ...persisted,
    ...Object.fromEntries(NARRATIVE_FIELDS.map((field) => [
      field,
      local[field]?.trim() ? local[field] : persisted[field],
    ])),
    id: null,
    case_id: caseId,
    anamnese_at: local.anamnese_at ?? new Date().toISOString(),
    is_active: true,
    created_at: null,
    updated_at: null,
  } as ClinicalNarrative;
}

export function withoutOutdatedRows<T extends { id?: string | null }>(
  local: T[],
  readByWizard: readonly { id?: string | null }[],
  latest: readonly { id?: string | null }[],
): T[] {
  const byId = (rows: readonly { id?: string | null }[]) => new Map(
    rows.flatMap((row) => (row.id ? [[row.id, JSON.stringify(row)] as const] : [])),
  );
  const before = byId(readByWizard);
  const now = byId(latest);
  return local.filter((item) => !item.id || !before.has(item.id) || now.get(item.id) === before.get(item.id));
}

export function withoutOutdatedClinicalRows(
  draft: Draft,
  readByWizard: PatientClinicalProfile,
  latest: PatientClinicalProfile,
): Draft {
  return {
    ...draft,
    diagnoses: withoutOutdatedRows(draft.diagnoses, readByWizard.diagnoses, latest.diagnoses),
    medications: withoutOutdatedRows(draft.medications, readByWizard.medications, latest.medications),
    allergies: withoutOutdatedRows(draft.allergies, readByWizard.allergien, latest.allergien),
    caves: withoutOutdatedRows(draft.caves, readByWizard.cave, latest.cave),
  };
}

export function mergePatientClinicalDraft(
  draft: Draft,
  persisted: PatientClinicalProfile,
  caseId: string,
): Draft {
  const narrative = mergeNarrative(persisted.narrative, draft.narrative, caseId);
  return {
    ...draft,
    anamnese: narrative?.anamnese_aktuelle ?? draft.anamnese,
    narrative,
    diagnoses: mergeDiagnoses(persisted.diagnoses, draft.diagnoses, caseId),
    medications: mergeMedications(persisted.medications, draft.medications),
    allergies: mergeWarnings(persisted.allergien, draft.allergies),
    caves: mergeWarnings(persisted.cave, draft.caves),
  };
}

export function applyPersistedClinicalSection(
  draft: Draft,
  persisted: PatientClinicalProfile,
  section: LeadClinicalDraftSection,
): Draft {
  switch (section) {
    case "narrative":
      return {
        ...draft,
        anamnese: persisted.narrative?.anamnese_aktuelle ?? "",
        narrative: persisted.narrative,
      };
    case "diagnoses":
      return { ...draft, diagnoses: persisted.diagnoses };
    case "medications":
      return { ...draft, medications: persisted.medications };
    case "allergies":
      return { ...draft, allergies: persisted.allergien };
    case "caves":
      return { ...draft, caves: persisted.cave };
  }
}

export function applyPersistedClinicalProfile(
  draft: Draft,
  persisted: PatientClinicalProfile,
): Draft {
  return LEAD_CLINICAL_DRAFT_SECTIONS.reduce(
    (current, section) => applyPersistedClinicalSection(current, persisted, section),
    draft,
  );
}
