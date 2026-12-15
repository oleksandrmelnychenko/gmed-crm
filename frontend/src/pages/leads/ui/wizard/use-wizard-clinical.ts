import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from "react";

import { ApiRequestError } from "@/lib/api";
import type { LeadDetailRecord } from "../../model/types";
import { saveCaseOverview } from "@/pages/cases/data/case-api";
import {
  fetchPatientClinical,
  savePatientClinicalWarnings,
  savePatientDiagnoses,
  savePatientMedications,
  savePatientNarrative,
  type PatientClinicalProfile,
} from "@/pages/patients/data/patient-clinical";
import type { PatientDetail } from "@/pages/patients/model/list-model";

import {
  createLeadProspect,
  type ProspectDuplicateCandidate,
} from "../../data/leads-api";
import { throwError } from "../../model/async-runner";
import {
  applyPersistedClinicalProfile,
  applyPersistedClinicalSection,
  mergePatientClinicalDraft,
  withoutOutdatedClinicalRows,
} from "../../model/lead-wizard-clinical-helpers";
import { errorText } from "../../model/lead-wizard-helpers";
import {
  ProspectDuplicateError,
  type CaseListItem,
  type Draft,
  type LeadClinicalDraftSection,
  type LeadWizardProps,
  type Tx,
} from "../../model/lead-wizard-types";
import { narrativeForIntakeSave } from "../lead-wizard.clinical-state";

export interface UseWizardClinicalParams {
  leadId: string | null;
  entryPoint: LeadWizardProps["entryPoint"];
  existingPatient: PatientDetail | null;
  isRepeatIntakeRef: MutableRefObject<boolean>;
  flushLeadAutosaveRef: MutableRefObject<() => Promise<void>>;
  convertInFlightRef: MutableRefObject<boolean>;
  tx: Tx;
  setCases: Dispatch<SetStateAction<CaseListItem[]>>;
  setLead: Dispatch<SetStateAction<LeadDetailRecord | null>>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setError: Dispatch<SetStateAction<string>>;
  clearServerValidation: () => void;
}

export function useWizardClinical({
  leadId,
  entryPoint,
  existingPatient,
  isRepeatIntakeRef,
  flushLeadAutosaveRef,
  convertInFlightRef,
  tx,
  setCases,
  setLead,
  setDraft,
  setError,
  clearServerValidation,
}: UseWizardClinicalParams) {
  const clinicalLoadFailedRef = useRef(false);
  const [clinicalLoadFailed, setClinicalLoadFailed] = useState(false);
  const clinicalBaselineRef = useRef<PatientClinicalProfile | null>(null);
  const [clinicalAccessDenied, setClinicalAccessDenied] = useState(false);
  const pendingClinicalEditsRef = useRef(
    new Map<
      string,
      { expected_revision: number; operation_id: string; remove_ids?: string }
    >(),
  );
  const medicalSaveQueueRef = useRef<Promise<void> | null>(null);
  const caseIdRef = useRef<string | null>(null);
  const prospectPatientIdRef = useRef<string | null>(null);
  const prospectMergeOnlyRef = useRef(false);
  const [prospectCandidates, setProspectCandidates] = useState<
    ProspectDuplicateCandidate[] | null
  >(null);
  const [prospectResolutionBusy, setProspectResolutionBusy] = useState(false);
  const prospectWaitersRef = useRef<((resolved: boolean) => void)[]>([]);
  const resumeConversionRef = useRef(false);

  const settleProspectWaiters = useCallback((resolved: boolean) => {
    const waiters = prospectWaitersRef.current;
    prospectWaitersRef.current = [];
    waiters.forEach((waiter) => waiter(resolved));
  }, []);

  useEffect(
    () => () => settleProspectWaiters(false),
    [leadId, settleProspectWaiters],
  );

  const loadPatientClinical = useCallback(
    async (patientId: string) => {
      try {
        const profile = await fetchPatientClinical(patientId);
        clinicalBaselineRef.current = profile;
        setClinicalAccessDenied(false);
        return profile;
      } catch (cause) {
        const repeatIntake =
          entryPoint === "repeat-patient" || isRepeatIntakeRef.current;
        if (
          !repeatIntake ||
          !(cause instanceof ApiRequestError) ||
          cause.status !== 403
        ) {
          throw cause;
        }
        setClinicalAccessDenied(true);
        clinicalBaselineRef.current = null;
        return {
          diagnoses: [],
          medications: [],
          examinations: [],
          procedures: [],
          verlauf: [],
          narrative: null,
          allergien: [],
          cave: [],
        } satisfies PatientClinicalProfile;
      }
    },
    [entryPoint, isRepeatIntakeRef],
  );

  const hydrateClinicalDraft = useCallback(
    (value: Draft, profile: PatientClinicalProfile, caseId: string) =>
      prospectMergeOnlyRef.current
        ? applyPersistedClinicalProfile(value, profile)
        : mergePatientClinicalDraft(value, profile, caseId),
    [],
  );

  const ensureProspect = useCallback(
    async (
      medicalDraft: Draft,
      options?: { attachPatientId?: string; forceCreate?: boolean },
    ) => {
      if (!leadId) throw new Error("Lead is not selected");
      if (!options && prospectPatientIdRef.current && caseIdRef.current) {
        return {
          patientId: prospectPatientIdRef.current,
          caseId: caseIdRef.current,
        };
      }
      await flushLeadAutosaveRef.current();
      const response = await createLeadProspect(leadId, {
        attach_patient_id: existingPatient?.id ?? options?.attachPatientId,
        force_create: existingPatient ? false : options?.forceCreate,
        hauptanfragegrund: medicalDraft.concern.trim(),
        zuweiser: medicalDraft.referrer.trim(),
      });
      if (response.duplicate_candidates?.length) {
        resumeConversionRef.current = convertInFlightRef.current;
        setProspectCandidates(response.duplicate_candidates);
        throw new ProspectDuplicateError(
          tx(
            "Найден существующий пациент с теми же данными — выберите: привязать или создать нового",
            "Vorhandener Patient mit denselben Stammdaten gefunden — bitte verknüpfen oder neu anlegen",
          ),
        );
      }
      if (
        !response.patient_id ||
        !response.case_id ||
        (existingPatient && response.patient_id !== existingPatient.id)
      ) {
        throw new Error(
          tx(
            "Не удалось создать карточку пациента",
            "Patientenakte konnte nicht angelegt werden",
          ),
        );
      }
      prospectPatientIdRef.current = response.patient_id;
      caseIdRef.current = response.case_id;
      prospectMergeOnlyRef.current =
        response.attached === true ||
        response.lifecycle_status === "active" ||
        response.lifecycle_status === "inactive";
      setCases([{ id: response.case_id }]);
      setLead((current) =>
        current
          ? {
              ...current,
              intake_model: "patient_first",
              prospect_patient_id: response.patient_id!,
              prospect_case_id: response.case_id!,
            }
          : current,
      );
      return { patientId: response.patient_id, caseId: response.case_id };
    },
    [
      convertInFlightRef,
      existingPatient,
      flushLeadAutosaveRef,
      leadId,
      setCases,
      setLead,
      tx,
    ],
  );

  const hydrateProspectClinical = useCallback(
    async (patientId: string, caseId: string, fallbackDraft: Draft) => {
      let clinical: PatientClinicalProfile;
      try {
        clinical = await loadPatientClinical(patientId);
      } catch (nextError) {
        throw new Error(
          tx(
            `Не удалось безопасно загрузить медицинскую карту пациента: ${errorText(nextError, tx)}`,
            `Die Patientenakte konnte nicht sicher geladen werden: ${errorText(nextError, tx)}`,
          ),
          { cause: nextError },
        );
      }
      const hydratedDraft = hydrateClinicalDraft(
        fallbackDraft,
        clinical,
        caseId,
      );
      setDraft((current) =>
        current
          ? hydrateClinicalDraft(current, clinical, caseId)
          : hydratedDraft,
      );
      return hydratedDraft;
    },
    [hydrateClinicalDraft, loadPatientClinical, setDraft, tx],
  );

  const persistMedicalDraft = useCallback(
    async (medicalDraft: Draft) => {
      const run = async () => {
        if (!leadId) throw new Error("Lead is not selected");
        const { patientId, caseId } = await ensureProspect(medicalDraft);
        if (prospectMergeOnlyRef.current) {
          await saveCaseOverview(caseId, {
            hauptanfragegrund: medicalDraft.concern.trim(),
            zuweiser: medicalDraft.referrer.trim(),
          });
          return caseId;
        }
        const clinicalReadByWizard = clinicalBaselineRef.current;
        const latestClinical = await loadPatientClinical(patientId).catch(
          (nextError) => {
            throw new Error(
              tx(
                `Не удалось проверить актуальные медицинские данные перед сохранением: ${errorText(nextError, tx)}`,
                `Die aktuellen medizinischen Daten konnten vor dem Speichern nicht geprüft werden: ${errorText(nextError, tx)}`,
              ),
            );
          },
        );
        const safeDraft = hydrateClinicalDraft(
          clinicalReadByWizard
            ? withoutOutdatedClinicalRows(
                medicalDraft,
                clinicalReadByWizard,
                latestClinical,
              )
            : medicalDraft,
          latestClinical,
          caseId,
        );
        const saveMode = prospectMergeOnlyRef.current ? "merge" : "replace";
        await saveCaseOverview(caseId, {
          hauptanfragegrund: safeDraft.concern.trim(),
          zuweiser: safeDraft.referrer.trim(),
        });
        await Promise.all([
          savePatientClinicalWarnings(
            patientId,
            "allergie",
            safeDraft.allergies.filter((item) => item.label.trim()),
            saveMode,
          ),
          savePatientClinicalWarnings(
            patientId,
            "cave",
            safeDraft.caves.filter((item) => item.label.trim()),
            saveMode,
          ),
          savePatientDiagnoses(
            patientId,
            safeDraft.diagnoses.filter((item) => item.label.trim()),
            saveMode,
          ),
          savePatientMedications(
            patientId,
            safeDraft.medications.filter((item) => item.wirkstoff?.trim()),
            saveMode,
          ),
        ]);
        const narrative = safeDraft.narrative;
        const hasNarrativeContent = Boolean(
          narrative &&
            [
              narrative.anamnese_aktuelle,
              narrative.anamnese_vorgeschichte,
              narrative.anamnese_vegetative,
              narrative.anamnese_sozial,
              narrative.anamnese_familie,
              narrative.beurteilung,
            ].some((field) => field?.trim()),
        );
        if (
          narrative &&
          (narrative.id || hasNarrativeContent) &&
          (!narrative.id || narrative.case_id === caseId)
        ) {
          const saved = await savePatientNarrative(patientId, {
            ...narrative,
            case_id: caseId,
            is_active: true,
          });
          safeDraft.narrative = saved;
        }
        const persistedClinical = await loadPatientClinical(patientId);
        setDraft((previous) =>
          previous
            ? applyPersistedClinicalProfile(previous, persistedClinical)
            : applyPersistedClinicalProfile(safeDraft, persistedClinical),
        );
        return caseId;
      };
      const queued = (medicalSaveQueueRef.current ?? Promise.resolve()).then(run, run);
      medicalSaveQueueRef.current = queued.then(
        () => undefined,
        () => undefined,
      );
      return queued;
    },
    [
      ensureProspect,
      hydrateClinicalDraft,
      leadId,
      loadPatientClinical,
      setDraft,
      tx,
    ],
  );

  const persistClinicalDraftSection = useCallback(
    async (section: LeadClinicalDraftSection, medicalDraft: Draft) => {
      const run = async () => {
        if (!leadId) throw new Error("Lead is not selected");
        if (clinicalLoadFailedRef.current) {
          throw new Error(
            tx(
              "Медицинская карта пациента не загрузилась. Нажмите «Обновить» вверху окна и повторите — иначе сохранение заменило бы её записи.",
              "Die Patientenakte wurde nicht geladen. Klicken Sie oben auf „Aktualisieren“ und versuchen Sie es erneut – sonst würde das Speichern ihre Einträge ersetzen.",
            ),
          );
        }
        const { patientId, caseId } = await ensureProspect(medicalDraft);
        const saveMode = prospectMergeOnlyRef.current ? "merge" : "replace";

        const baseline = clinicalBaselineRef.current;
        const field =
          section === "allergies"
            ? "allergien"
            : section === "caves"
              ? "cave"
              : section;
        const nextValue =
          section === "narrative"
            ? medicalDraft.narrative
            : medicalDraft[section];
        const requestKey = JSON.stringify([section, nextValue]);
        let guard = pendingClinicalEditsRef.current.get(requestKey);
        if (prospectMergeOnlyRef.current && !guard) {
          if (baseline?.revision == null) {
            throw new Error(
              tx(
                "Обновите медицинскую карту перед сохранением",
                "Aktualisieren Sie die Patientenakte vor dem Speichern",
              ),
            );
          }
          const nextIds = new Set(
            Array.isArray(nextValue) ? nextValue.map((item) => item.id) : [],
          );
          const previous = baseline[field];
          const removedIds = Array.isArray(previous)
            ? previous.flatMap((item) =>
                item.id && !nextIds.has(item.id) ? [item.id] : [],
              )
            : [];
          guard = {
            expected_revision: baseline.revision,
            operation_id: crypto.randomUUID(),
            ...(removedIds.length ? { remove_ids: removedIds.join(",") } : {}),
          };
          pendingClinicalEditsRef.current.set(requestKey, guard);
        }

        try {
          switch (section) {
            case "narrative":
              if (!medicalDraft.narrative) {
                throwError(
                  tx("Анамнез не заполнен", "Anamnese ist nicht ausgefüllt"),
                );
              }
              await savePatientNarrative(
                patientId,
                narrativeForIntakeSave(medicalDraft.narrative, caseId),
                guard,
              );
              break;
            case "diagnoses":
              await savePatientDiagnoses(
                patientId,
                medicalDraft.diagnoses.filter((item) => item.label.trim()),
                saveMode,
                guard,
              );
              break;
            case "medications":
              await savePatientMedications(
                patientId,
                medicalDraft.medications.filter((item) =>
                  item.wirkstoff?.trim(),
                ),
                saveMode,
                guard,
              );
              break;
            case "allergies":
              await savePatientClinicalWarnings(
                patientId,
                "allergie",
                medicalDraft.allergies.filter((item) => item.label.trim()),
                saveMode,
                guard,
              );
              break;
            case "caves":
              await savePatientClinicalWarnings(
                patientId,
                "cave",
                medicalDraft.caves.filter((item) => item.label.trim()),
                saveMode,
                guard,
              );
              break;
          }
        } catch (cause) {
          if (cause instanceof ApiRequestError && cause.status === 409) {
            pendingClinicalEditsRef.current.delete(requestKey);
            clinicalBaselineRef.current = null;
            throw new Error(
              tx(
                "Медицинская карта изменена другим пользователем. Обновите обращение и проверьте изменения перед сохранением.",
                "Die Patientenakte wurde zwischenzeitlich geändert. Aktualisieren Sie die Anfrage und prüfen Sie die Änderungen vor dem Speichern.",
              ),
              { cause },
            );
          }
          throw cause;
        }
        const persistedClinical = await loadPatientClinical(patientId);
        setDraft((previous) =>
          prospectMergeOnlyRef.current
            ? applyPersistedClinicalProfile(
                previous ?? medicalDraft,
                persistedClinical,
              )
            : applyPersistedClinicalSection(
                previous ?? medicalDraft,
                persistedClinical,
                section,
              ),
        );
        pendingClinicalEditsRef.current.delete(requestKey);
        return persistedClinical;
      };

      const queued = (medicalSaveQueueRef.current ?? Promise.resolve()).then(run, run);
      medicalSaveQueueRef.current = queued.then(
        () => undefined,
        () => undefined,
      );
      return queued;
    },
    [ensureProspect, leadId, loadPatientClinical, setDraft, tx],
  );

  async function saveClinicalDraftChange<S extends LeadClinicalDraftSection>(
    section: S,
    nextDraft: Draft,
  ): Promise<NonNullable<Draft[S]>> {
    setError("");
    clearServerValidation();
    let toSave = nextDraft;
    let profile: PatientClinicalProfile;
    try {
      profile = await persistClinicalDraftSection(section, toSave);
    } catch (cause) {
      if (!(cause instanceof ProspectDuplicateError)) throw cause;
      const resolved = await new Promise<boolean>((resolve) => {
        prospectWaitersRef.current.push(resolve);
      });
      const persisted = clinicalBaselineRef.current;
      const caseId = caseIdRef.current;
      if (!resolved || !persisted || !caseId) throw cause;
      const merged = mergePatientClinicalDraft(nextDraft, persisted, caseId);
      toSave =
        section === "narrative"
          ? {
              ...nextDraft,
              narrative: merged.narrative,
              anamnese: merged.anamnese,
            }
          : { ...nextDraft, [section]: merged[section] };
      profile = await persistClinicalDraftSection(section, toSave);
    }
    const saved = applyPersistedClinicalProfile(toSave, profile)[section];
    if (saved == null) {
      throw new Error(
        tx(
          "Не удалось загрузить сохранённую запись",
          "Der gespeicherte Eintrag konnte nicht geladen werden",
        ),
      );
    }
    return saved as NonNullable<Draft[S]>;
  }

  const resetClinicalState = useCallback(() => {
    caseIdRef.current = null;
    prospectPatientIdRef.current = null;
    prospectMergeOnlyRef.current = false;
    clinicalBaselineRef.current = null;
    pendingClinicalEditsRef.current.clear();
    setClinicalAccessDenied(false);
  }, []);

  return {
    clinicalLoadFailedRef,
    clinicalLoadFailed,
    setClinicalLoadFailed,
    clinicalAccessDenied,
    caseIdRef,
    prospectPatientIdRef,
    prospectMergeOnlyRef,
    prospectCandidates,
    setProspectCandidates,
    prospectResolutionBusy,
    setProspectResolutionBusy,
    resumeConversionRef,
    settleProspectWaiters,
    loadPatientClinical,
    hydrateClinicalDraft,
    ensureProspect,
    hydrateProspectClinical,
    persistMedicalDraft,
    saveClinicalDraftChange,
    resetClinicalState,
  };
}
