import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { LayoutGrid, PauseCircle, Pill, PlayCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { specializationIcons } from "@/lib/specialization-icons";
import { cn } from "@/lib/utils";
import {
  fetchPatientMedicationImportHistory,
  type ClinicalDocumentCandidatePayloads,
  type ClinicalDocumentImport,
  type ClinicalDocumentImportCandidate,
  type MedicationImportHistoryEvent,
} from "@/pages/patients/data/clinical-document-import";
import { groupMedicationImportHistory } from "@/pages/patients/data/medication-document-import";
import {
  caveNoteLines,
  deletePatientNarrative,
  fetchAllDoctors,
  fetchNarrativeHistory,
  fetchPatientClinical,
  fetchPatientRecommendations,
  savePatientClinicalWarnings,
  savePatientDiagnoses,
  savePatientMedications,
  savePatientNarrative,
  updateClinicalMedicationLifecycle,
  type AllDoctorOption,
  type ClinicalDiagnosis,
  type ClinicalExamination,
  type ClinicalMedication,
  type ClinicalNarrative,
  type ClinicalProcedure,
  type ClinicalVerlaufEntry,
  type ClinicalWarning,
  type PatientRecommendation,
} from "@/pages/patients/data/patient-clinical";
import { fetchProviders, fetchSpecializations } from "@/pages/providers/data/provider-api";
import { specializationLabelForItem } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary, SpecializationItem } from "@/pages/providers/model/types";
import { runWithFinally } from "../../model/async-task";
import type {
  PatientLabResult,
  PatientRiskScore,
  PatientVitalMeasurement,
} from "../../model/detail-resource-types";

import { AnamneseSection } from "./anamnese-section";
import {
  collectAttachedClinicalSpecializations,
  clinicalSpecializationFilterAllowsEditing,
  filterClinicalDiagnosisTree,
  filterClinicalNarrative,
  filterClinicalRecords,
  mergeFilteredClinicalNarrative,
  mergeFilteredClinicalRecords,
  patientSpecializationRecords,
} from "./clinical-specialization-filter";
import { DiagnosisTreeSection } from "./diagnosis-tree";
import { MEDICATION_EDITOR_CLASS_NAME, MedicationEditorFields } from "./medication-editor-fields";
import { PatientAllergySection } from "./patient-clinical-entry-sections";
import { PatientSymptomsPainSections } from "./patient-symptoms-pain-sections";
import { PatientVaccinationsSection } from "./patient-vaccinations-section";
import { ProviderDoctorFields } from "./provider-doctor-fields";

import { applyClinicalDocumentCandidates } from "./clinical-tab/apply-clinical-import";
import { ClinicalSection, ClinicalWrapper } from "./clinical-tab/clinical-primitives";
import {
  CLINICAL_PROVIDER_QUERY,
  blankMedication,
  buildClinicalDocumentExistingItems,
  clinicalMedicalProviderRows,
  emptyMedicationImportHistoryPage,
  medicationDateRangeValid,
  mergeVerlaufDoctorAttribution,
  patientLabWholePeriod,
  trimDraftStrings,
  type Bilingual,
  type MedicationHoldDraft,
  type MedicationHoldEditor,
} from "./clinical-tab/helpers";
import { MedicationBmpImportAction } from "./clinical-tab/medication-bmp-import-trigger";
import { MedicationHistoryTree } from "./clinical-tab/medication-history-tree";
import { PatientExaminationsSection } from "./clinical-tab/patient-examinations-section";
import type { LabCategoryDecision } from "../../model/lab-categories";
import { receiveLabDirectory, type LabDirectory } from "../../data/lab-categories-store";
import { PatientLabHistorySection } from "./clinical-tab/patient-lab-history-section";
import { PatientMedicationTable } from "./clinical-tab/patient-medication-table";
import {
  PatientCaveSection,
  PatientProceduresSection,
  PatientVerlaufSection,
} from "./clinical-tab/patient-procedures-verlauf-sections";
import { PatientRecommendationsSection } from "./clinical-tab/patient-recommendations-section";
import {
  PatientRiskScoresSection,
  PatientVitalsHistorySection,
} from "./clinical-tab/patient-vitals-risk-sections";
import type { OwnMeasurement } from "../portal-vitals-model";
import { PortalVitalsTrends } from "../portal-vitals-trends";

export {
  CLINICAL_PROVIDER_QUERY,
  attributionLabel,
  blankRecommendationDraft,
  clinicalMedicalProviderRows,
  clinicalSpecializationLabel,
  filterPatientLabResultsByPeriod,
  groupPatientLabResults,
  medicationHasEnded,
  mergeVerlaufDoctorAttribution,
  patientLabLatestDate,
  patientVitalDateTime,
  patientVitalIsImported,
  patientVitalMetrics,
  recommendationDraftPayload,
  recommendationPeriodInverted,
  recommendationToDraft,
  type RecommendationDraft,
} from "./clinical-tab/helpers";
export { PatientMedicationEquivalentsBlock } from "./clinical-tab/patient-medication-equivalents-block";
export { PatientMedicationTable } from "./clinical-tab/patient-medication-table";
export { PatientRecommendationsSection } from "./clinical-tab/patient-recommendations-section";

const LazyClinicalDocumentImportSheet = lazy(async () => {
  const mod = await import("./clinical-document-import-sheet");
  return { default: mod.ClinicalDocumentImportSheet };
});

const LazyMedicationHoldDialog = lazy(async () => {
  const mod = await import("./clinical-tab/medication-hold-dialog");
  return { default: mod.MedicationHoldDialog };
});

export function PatientClinicalTab(props: {
  patientId: string;
  patientIdentity: {
    firstName?: string | null;
    lastName?: string | null;
    birthDate?: string | null;
    patientIdentifier?: string | null;
  };
  canManage: boolean;
  canImportDocuments?: boolean;
  documentImportOpen: boolean;
  onDocumentImportOpenChange: (open: boolean) => void;
  initialDocumentImport?: ClinicalDocumentImport | null;
  onInitialDocumentImportConsumed?: () => void;
  embedded?: boolean;
  onOpenDocument?: (documentId: string) => void;
}) {
  const {
    patientId,
    patientIdentity,
    canManage,
    documentImportOpen,
    onDocumentImportOpenChange,
    onInitialDocumentImportConsumed,
    onOpenDocument,
  } = props;
  const canImportDocuments = Boolean(props.canImportDocuments);
  const initialDocumentImport = props.initialDocumentImport ?? null;
  const embedded = Boolean(props.embedded);
  const { lang } = useLang();
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);

  const [allergien, setAllergien] = useState<ClinicalWarning[]>([]);
  const [cave, setCave] = useState<ClinicalWarning[]>([]);
  const [caveNote, setCaveNote] = useState<string[]>([]);
  const [diagnoses, setDiagnoses] = useState<ClinicalDiagnosis[]>([]);
  const [medications, setMedications] = useState<ClinicalMedication[]>([]);
  const [medicationImportHistory, setMedicationImportHistory] = useState<MedicationImportHistoryEvent[]>([]);
  const [medicationHistoryTotal, setMedicationHistoryTotal] = useState(0);
  const [medicationHistoryLoadingMore, setMedicationHistoryLoadingMore] = useState(false);
  const [examinations, setExaminations] = useState<ClinicalExamination[]>([]);
  const [procedures, setProcedures] = useState<ClinicalProcedure[]>([]);
  const [verlauf, setVerlauf] = useState<ClinicalVerlaufEntry[]>([]);
  const [narrative, setNarrative] = useState<ClinicalNarrative | null>(null);
  const [recommendations, setRecommendations] = useState<PatientRecommendation[]>([]);
  const [vitalsHistory, setVitalsHistory] = useState<PatientVitalMeasurement[]>([]);
  const [patientEntries, setPatientEntries] = useState<OwnMeasurement[]>([]);
  const [labResults, setLabResults] = useState<PatientLabResult[]>([]);
  const [labPeriodDraft, setLabPeriodDraft] = useState({ dateFrom: "", dateTo: "" });
  const [labPeriodApplied, setLabPeriodApplied] = useState({ dateFrom: "", dateTo: "" });
  const labPeriodPatientIdRef = useRef<string | null>(null);
  const [riskScores, setRiskScores] = useState<PatientRiskScore[]>([]);
  const [providers, setProviders] = useState<ProviderSummary[]>([]);
  const [allDoctors, setAllDoctors] = useState<AllDoctorOption[]>([]);
  const [specializations, setSpecializations] = useState<SpecializationItem[]>([]);
  const [selectedSpecializationState, setSelectedSpecializationState] = useState<{
    patientId: string;
    id: string | null;
  }>({ patientId, id: null });
  const selectedSpecializationId =
    selectedSpecializationState.patientId === patientId ? selectedSpecializationState.id : null;
  const setSelectedSpecializationId = (nextId: string | null) =>
    setSelectedSpecializationState({ patientId, id: nextId });
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [version, setVersion] = useState(0);
  const [medicationHoldEditor, setMedicationHoldEditor] = useState<MedicationHoldEditor | null>(null);
  const [medicationHoldBusy, setMedicationHoldBusy] = useState(false);
  const langRef = useRef(lang);
  useEffect(() => {
    langRef.current = lang;
  }, [lang]);

  useDebouncedRealtimeSubscription(["patient.clinical_updated"], (_event, events) => {
    if (events.some((event) => event.patient_id === patientId)) {
      setVersion((current) => current + 1);
    }
  });

  useEffect(() => {
    let active = true;
    void Promise.all([
      fetchProviders(CLINICAL_PROVIDER_QUERY).catch(() => [] as ProviderSummary[]),
      fetchAllDoctors().catch(() => [] as AllDoctorOption[]),
      fetchSpecializations().catch(() => [] as SpecializationItem[]),
    ]).then(([providerRows, doctorRows, specializationRows]) => {
      if (!active) return;
      setProviders(clinicalMedicalProviderRows(providerRows ?? []));
      setAllDoctors(doctorRows ?? []);
      setSpecializations(specializationRows ?? []);
    });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let active = true;
    Promise.all([
      fetchPatientClinical(patientId),
      fetchPatientRecommendations(patientId).catch(() => [] as PatientRecommendation[]),
      apiFetch<{ items: PatientVitalMeasurement[]; patient_entries?: OwnMeasurement[] }>(`/patients/${patientId}/vitals`, { signal }).catch(() => ({
        items: [] as PatientVitalMeasurement[],
        patient_entries: [] as OwnMeasurement[],
      })),
      apiFetch<{ items: PatientLabResult[]; categories?: LabCategoryDecision[] }>(`/patients/${patientId}/lab-results`, { signal }).catch(() => ({
        items: [] as PatientLabResult[],
      })),
      apiFetch<{ items: PatientRiskScore[] }>(`/patients/${patientId}/risk-scores`, { signal }).catch(() => ({
        items: [] as PatientRiskScore[],
      })),
      canImportDocuments
        ? fetchPatientMedicationImportHistory(patientId).catch(() => emptyMedicationImportHistoryPage())
        : Promise.resolve(emptyMedicationImportHistoryPage()),
    ])
      .then(([clinical, recs, vitals, labs, scores, medicationHistory]) => {
        if (!active) return;
        if (signal.aborted) return;
        setAllergien(clinical.allergien ?? []);
        setCave(clinical.cave ?? []);
        setCaveNote(caveNoteLines(clinical.cave_note));
        setDiagnoses(clinical.diagnoses ?? []);
        setMedications(clinical.medications ?? []);
        setExaminations(clinical.examinations ?? []);
        setProcedures(clinical.procedures ?? []);
        setVerlauf((current) => mergeVerlaufDoctorAttribution(clinical.verlauf ?? [], current));
        setNarrative(clinical.narrative ?? null);
        setRecommendations(recs ?? []);
        setVitalsHistory(Array.isArray(vitals?.items) ? vitals.items : []);
        setPatientEntries(Array.isArray(vitals?.patient_entries) ? vitals.patient_entries : []);
        const nextLabResults = Array.isArray(labs?.items) ? labs.items : [];
        setLabResults(nextLabResults);
        receiveLabDirectory((labs ?? {}) as LabDirectory);
        if (labPeriodPatientIdRef.current !== patientId) {
          setLabPeriodDraft(patientLabWholePeriod(nextLabResults));
          setLabPeriodApplied({ dateFrom: "", dateTo: "" });
          labPeriodPatientIdRef.current = patientId;
        }
        setRiskScores(Array.isArray(scores?.items) ? scores.items : []);
        setMedicationImportHistory(Array.isArray(medicationHistory.items) ? medicationHistory.items : []);
        setMedicationHistoryTotal(medicationHistory.total ?? medicationHistory.items.length);
        setError("");
      })
      .catch((err: unknown) => {
        if (!active) return;
        if (signal.aborted) return;
        setError(
          err instanceof Error
            ? err.message
            : langRef.current === "de"
              ? "Laden fehlgeschlagen"
              : "Не удалось загрузить",
        );
      })
      .finally(() => {
        if (!active) return;
        if (signal.aborted) return;
        setLoading(false);
      });
    return () => {
      active = false;
      controller.abort();
    };
  }, [canImportDocuments, patientId, version]);

  const medicationHistorySeries = useMemo(
    () => groupMedicationImportHistory(medications, medicationImportHistory),
    [medicationImportHistory, medications],
  );

  async function loadMoreMedicationHistory() {
    if (medicationHistoryLoadingMore || medicationImportHistory.length >= medicationHistoryTotal) return;
    setMedicationHistoryLoadingMore(true);
    await runWithFinally(
      async () => {
        try {
          const page = await fetchPatientMedicationImportHistory(patientId, {
            limit: 200,
            offset: medicationImportHistory.length,
          });
          setMedicationImportHistory((current) => {
            const existing = new Set(current.map((item) => item.id));
            return [...current, ...page.items.filter((item) => !existing.has(item.id))];
          });
          setMedicationHistoryTotal(page.total);
        } catch (historyError) {
          toast.error(
            historyError instanceof Error
              ? historyError.message
              : tx("Не вдалося завантажити історію медикаментів", "Medikationsverlauf konnte nicht geladen werden"),
          );
        }
      },
      () => {
        setMedicationHistoryLoadingMore(false);
      },
    );
  }

  function openMedicationHoldEditor(index: number, medication: ClinicalMedication) {
    setMedicationHoldEditor({
      index,
      medication,
      draft: {
        on_hold: Boolean(medication.on_hold),
        hold_from: medication.hold_from ?? null,
        hold_until: medication.hold_until ?? null,
        hold_note: medication.hold_note ?? null,
      },
    });
  }

  function updateMedicationHoldDraft(patch: Partial<MedicationHoldDraft>) {
    setMedicationHoldEditor((current) =>
      current
        ? {
            ...current,
            draft: {
              ...current.draft,
              ...patch,
            },
          }
        : current,
    );
  }

  async function submitMedicationHoldEditor() {
    if (!medicationHoldEditor) return;
    const draft = medicationHoldEditor.draft;
    const next = medications.map((item, index) =>
      index === medicationHoldEditor.index
        ? trimDraftStrings({
            ...updateClinicalMedicationLifecycle(item, { onHold: draft.on_hold }),
            hold_from: draft.on_hold ? draft.hold_from : null,
            hold_until: draft.on_hold ? draft.hold_until : null,
            hold_note: draft.on_hold ? draft.hold_note : null,
          })
        : item,
    );

    setMedicationHoldBusy(true);
    await runWithFinally(
      async () => {
        try {
          await savePatientMedications(patientId, next);
          setMedications(next);
          setMedicationHoldEditor(null);
        } catch (err) {
          toast.error(err instanceof Error ? err.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
        }
      },
      () => {
        setMedicationHoldBusy(false);
      },
    );
  }

  async function handleApplyClinicalDocumentCandidates(
    documentImport: ClinicalDocumentImport,
    candidates: ClinicalDocumentImportCandidate[],
    sourceCountry: string,
    candidatePayloads: ClinicalDocumentCandidatePayloads,
  ): Promise<Record<string, number>> {
    return applyClinicalDocumentCandidates({
      patientId,
      lang,
      tx,
      documentImport,
      candidates,
      sourceCountry,
      candidatePayloads,
      diagnoses,
      examinations,
      labResults,
      narrative,
      recommendations,
      onDiagnosesAppend: (items) => setDiagnoses((current) => [...current, ...items]),
      onMedicationsRefresh: (nextMedications, historyItems, historyTotal) => {
        setMedications(nextMedications);
        setMedicationImportHistory(historyItems);
        setMedicationHistoryTotal(historyTotal);
      },
      onExaminationsChange: setExaminations,
      onVitalsChange: setVitalsHistory,
      onNarrativeChange: setNarrative,
      onRecommendationAppend: (saved) => setRecommendations((current) => [...current, saved]),
      onVersionBump: () => setVersion((current) => current + 1),
    });
  }

  function reloadVitals() {
    apiFetch<{ items: PatientVitalMeasurement[]; patient_entries?: OwnMeasurement[] }>(`/patients/${patientId}/vitals`)
      .then((res) => setVitalsHistory(Array.isArray(res?.items) ? res.items : []))
      .catch(() => setVersion((current) => current + 1));
  }

  function reloadRiskScores() {
    apiFetch<{ items: PatientRiskScore[] }>(`/patients/${patientId}/risk-scores`)
      .then((res) => setRiskScores(Array.isArray(res?.items) ? res.items : []))
      .catch(() => setVersion((current) => current + 1));
  }

  const attachedSpecializations = useMemo(
    () =>
      collectAttachedClinicalSpecializations(
        patientSpecializationRecords({ diagnoses, examinations, narrative }),
        specializations,
      ),
    [diagnoses, examinations, narrative, specializations],
  );
  const activeSpecializationId = attachedSpecializations.some(
    (item) => item.id === selectedSpecializationId,
  )
    ? selectedSpecializationId
    : null;
  const visibleDiagnoses = useMemo(
    () => filterClinicalDiagnosisTree(diagnoses, activeSpecializationId),
    [activeSpecializationId, diagnoses],
  );
  const visibleExaminations = useMemo(
    () => filterClinicalRecords(examinations, activeSpecializationId),
    [activeSpecializationId, examinations],
  );
  const visibleNarrative = useMemo(
    () => filterClinicalNarrative(narrative, activeSpecializationId),
    [activeSpecializationId, narrative],
  );
  const importSheetOpen = canImportDocuments && (documentImportOpen || Boolean(initialDocumentImport));
  const clinicalDocumentExistingItems = useMemo(
    () =>
      importSheetOpen
        ? buildClinicalDocumentExistingItems({
            diagnoses,
            narrative,
            medications,
            examinations,
            vitalsHistory,
            labResults,
            recommendations,
            lang,
            tx: (ru, de) => (lang === "de" ? de : ru),
          })
        : null,
    [
      diagnoses,
      examinations,
      importSheetOpen,
      labResults,
      lang,
      medications,
      narrative,
      recommendations,
      vitalsHistory,
    ],
  );

  if (loading) {
    return (
      <ClinicalWrapper embedded={embedded} className={embedded ? "min-h-[120px]" : "mt-4 min-h-[400px]"}>
        <p className="py-10 text-center text-sm text-muted-foreground">{tx("Загрузка…", "Laden…")}</p>
      </ClinicalWrapper>
    );
  }

  return (
    <ClinicalWrapper
      embedded={embedded}
      className={embedded ? "space-y-4" : "mt-4 min-h-[400px] space-y-4"}
    >
      {error ? (
        <div className="rounded-lg border border-destructive/40 bg-destructive/5 px-3 py-2 text-xs text-destructive">
          {error}
        </div>
      ) : null}

      <section
        aria-label={tx("Фильтр специализаций", "Spezialisierungsfilter")}
        className="rounded-xl border border-border/70 bg-card px-3 py-2.5"
      >
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            data-workspace-tab
            className="inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-semibold transition-colors"
            aria-pressed={activeSpecializationId === null}
            onClick={() => setSelectedSpecializationId(null)}
          >
            <LayoutGrid aria-hidden="true" className="size-3.5 shrink-0" />
            {tx("Все специализации", "Alle Spezialisierungen")}
          </button>
          {attachedSpecializations.map((item) => {
            const selected = activeSpecializationId === item.id;
            const SpecialtyIcon = specializationIcons.get(item.code);
            return (
              <button
                key={item.id}
                type="button"
                data-workspace-tab
                className="inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-semibold transition-colors"
                aria-pressed={selected}
                onClick={() => setSelectedSpecializationId(item.id)}
              >
                {SpecialtyIcon ? <SpecialtyIcon aria-hidden="true" className="size-3.5 shrink-0" /> : null}
                {specializationLabelForItem(item, lang === "de" ? "de" : "ru")}
              </button>
            );
          })}
        </div>
      </section>

      <PatientAllergySection
        items={allergien}
        canManage={canManage}
        lang={lang}
        variant="card"
        patientId={patientId}
        onSave={async (next) => {
          await savePatientClinicalWarnings(patientId, "allergie", next);
          const fresh = await fetchPatientClinical(patientId)
            .then((clinical) => clinical.allergien ?? next)
            .catch(() => next);
          setAllergien(fresh);
          return fresh;
        }}
      />

      <PatientCaveSection
        patientId={patientId}
        cave={cave}
        caveNote={caveNote}
        canManage={canManage}
        tx={tx}
        onCaveChange={setCave}
      />

      <PatientSymptomsPainSections
        patientId={patientId}
        canManage={canManage}
        refreshKey={version}
      />

      <DiagnosisTreeSection
        items={visibleDiagnoses}
        providers={providers}
        allDoctors={allDoctors}
        specializations={specializations}
        canManage={canManage && clinicalSpecializationFilterAllowsEditing(activeSpecializationId)}
        lang={lang}
        onSave={async (next) => {
          const merged = activeSpecializationId
            ? mergeFilteredClinicalRecords(diagnoses, visibleDiagnoses, next)
            : next;
          await savePatientDiagnoses(patientId, merged);
          setDiagnoses(merged);
        }}
      />

      {importSheetOpen && clinicalDocumentExistingItems ? (
        <Suspense fallback={null}>
          <LazyClinicalDocumentImportSheet
            key={patientId}
            open={documentImportOpen}
            onOpenChange={onDocumentImportOpenChange}
            initialImport={initialDocumentImport}
            onInitialImportConsumed={onInitialDocumentImportConsumed}
            patientId={patientId}
            patientIdentity={patientIdentity}
            lang={lang}
            existingItems={clinicalDocumentExistingItems}
            providers={providers}
            allDoctors={allDoctors}
            onApply={handleApplyClinicalDocumentCandidates}
          />
        </Suspense>
      ) : null}

      <PatientProceduresSection
        patientId={patientId}
        procedures={procedures}
        providers={providers}
        allDoctors={allDoctors}
        canManage={canManage}
        lang={lang}
        tx={tx}
        onProceduresChange={setProcedures}
      />

      <AnamneseSection
        active={visibleNarrative}
        specializations={specializations}
        canManage={canManage}
        lang={lang}
        onSave={async (next) => {
          const merged = mergeFilteredClinicalNarrative(
            narrative,
            next,
            activeSpecializationId,
          );
          const saved = await savePatientNarrative(patientId, merged);
          setNarrative(saved);
          setVersion((current) => current + 1);
        }}
        onDelete={async (narrativeId) => {
          const activeNarrative = await deletePatientNarrative(patientId, narrativeId);
          setNarrative(activeNarrative);
          setVersion((current) => current + 1);
        }}
        loadHistory={() => fetchNarrativeHistory(patientId)}
      />

      <PatientVerlaufSection
        patientId={patientId}
        verlauf={verlauf}
        providers={providers}
        allDoctors={allDoctors}
        canManage={canManage}
        lang={lang}
        tx={tx}
        onVerlaufChange={setVerlauf}
        onReload={() => setVersion((current) => current + 1)}
      />

      <ClinicalSection<ClinicalMedication>
        icon={Pill}
        title={tx("Медикаменты", "Medikation")}
        editorClassName={MEDICATION_EDITOR_CLASS_NAME}
        editorHasSections
        headerAction={canManage ? (
          <MedicationBmpImportAction
            patientId={patientId}
            onImported={() => setVersion((current) => current + 1)}
          />
        ) : null}
        sectionClassName="bg-card"
        rowClassName="border-border/40 bg-card"
        items={medications}
        blank={blankMedication}
        isValid={(m) =>
          Boolean(
            m.wirkstoff?.trim()
            && m.einnahmeform
            && m.form
            && medicationDateRangeValid(m),
          )
        }
        canManage={canManage}
        tx={tx}
        groups={[
          { key: "dauer", label: tx("Постоянная", "Dauermedikation") },
          { key: "besondere", label: tx("В особое время", "Zu besonderen Zeiten anzuwendende Medikamente") },
          { key: "selbst", label: tx("Самолечение", "Selbstmedikation") },
        ]}
        groupOf={(m) => m.category}
        onSave={async (next) => {
          await savePatientMedications(patientId, next);
          setMedications(next);
        }}
        listView={({ indexed, groups, groupOf, renderActions }) => (
          <PatientMedicationTable
            indexed={indexed}
            groups={groups}
            groupOf={groupOf}
            canManage={canManage}
            renderActions={(item, index) => (
              <div className="flex shrink-0 gap-1">
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className={cn(
                    "size-7 rounded-md p-0",
                    item.on_hold ? "text-emerald-700" : "text-amber-700",
                  )}
                  aria-label={
                    item.on_hold
                      ? tx("Снять с холда", "Hold entfernen")
                      : tx("Поставить на холд", "Auf Hold setzen")
                  }
                  title={
                    item.on_hold
                      ? tx("Снять с холда", "Hold entfernen")
                      : tx("Поставить на холд", "Auf Hold setzen")
                  }
                  disabled={medicationHoldBusy}
                  onClick={() => openMedicationHoldEditor(index, item)}
                >
                  {item.on_hold ? <PlayCircle className="size-3.5" /> : <PauseCircle className="size-3.5" />}
                </Button>
                {renderActions(item, index)}
              </div>
            )}
            tx={tx}
          />
        )}
        form={(draft, set) => (
          <MedicationEditorFields
            draft={draft}
            onChange={set}
            lang={lang}
            dateRangeValid={medicationDateRangeValid(draft)}
            attribution={<ProviderDoctorFields value={draft} providers={providers} allDoctors={allDoctors} tx={tx} onChange={(attribution) => set(attribution as Partial<ClinicalMedication>)} />}
          />
        )}
      />
      {medicationHoldEditor ? (
        <Suspense fallback={null}>
          <LazyMedicationHoldDialog
            editor={medicationHoldEditor}
            busy={medicationHoldBusy}
            tx={tx}
            onChange={updateMedicationHoldDraft}
            onClose={() => {
              if (!medicationHoldBusy) setMedicationHoldEditor(null);
            }}
            onSubmit={() => void submitMedicationHoldEditor()}
          />
        </Suspense>
      ) : null}
      <MedicationHistoryTree
        series={medicationHistorySeries}
        total={medicationHistoryTotal}
        loadingMore={medicationHistoryLoadingMore}
        tx={tx}
        onLoadMore={() => void loadMoreMedicationHistory()}
      />

      <PatientExaminationsSection
        patientId={patientId}
        examinations={examinations}
        visibleExaminations={visibleExaminations}
        activeSpecializationId={activeSpecializationId}
        providers={providers}
        allDoctors={allDoctors}
        specializations={specializations}
        canManage={canManage}
        lang={lang}
        tx={tx}
        onExaminationsChange={setExaminations}
      />

      <PatientVaccinationsSection
        patientId={patientId}
        canManage={canManage}
        lang={lang}
        reloadKey={version}
        onOpenDocument={onOpenDocument}
        providers={providers}
        allDoctors={allDoctors}
      />

      {patientEntries.length > 0 ? (
        <PortalVitalsTrends
          points={[]}
          own={{ widgets: [...new Set(patientEntries.map((entry) => entry.metric))], entries: patientEntries }}
          staff={{ lang: lang === "de" ? "de" : "ru" }}
        />
      ) : null}
      <PatientVitalsHistorySection
        patientId={patientId}
        vitalsHistory={vitalsHistory}
        canManage={canManage}
        lang={lang}
        tx={tx}
        onReload={reloadVitals}
      />

      <PatientLabHistorySection
        patientId={patientId}
        labResults={labResults}
        labPeriodDraft={labPeriodDraft}
        labPeriodApplied={labPeriodApplied}
        canManage={canManage}
        tx={tx}
        onLabPeriodDraftChange={setLabPeriodDraft}
        onLabPeriodAppliedChange={setLabPeriodApplied}
        onLabResultsChange={setLabResults}
        onReload={() => setVersion((current) => current + 1)}
      />

      <PatientRiskScoresSection
        patientId={patientId}
        riskScores={riskScores}
        canManage={canManage}
        tx={tx}
        onReload={reloadRiskScores}
      />

      <PatientRecommendationsSection
        recommendations={recommendations}
        allDoctors={allDoctors}
        patientId={patientId}
        canManage={canManage}
        lang={lang}
        tx={tx}
        onReload={() => {
          fetchPatientRecommendations(patientId)
            .then((recs) => setRecommendations(recs ?? []))
            .catch(() => setVersion((current) => current + 1));
        }}
      />
    </ClinicalWrapper>
  );
}
