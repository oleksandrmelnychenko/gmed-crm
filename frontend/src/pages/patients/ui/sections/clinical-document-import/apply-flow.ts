import { toast } from "@/components/ui/toast";
import {
  clinicalDocumentImportAfterPrepare,
  completeClinicalDocumentImport,
  fetchClinicalDocumentImport,
  prepareClinicalDocumentImport,
  type ClinicalDocumentCandidatePayloads,
  type ClinicalDocumentImport,
  type ClinicalDocumentImportCandidate,
  type ClinicalDocumentImportDraft,
} from "@/pages/patients/data/clinical-document-import";
import {
  buildClinicalDocumentCandidatePayloads,
  isCanonicalClinicalImportSourceCountry,
} from "@/pages/patients/data/clinical-document-import-payloads";
import {
  checkClinicalDocumentSubject,
  clinicalDocumentIdentityConfirmationForPrepare,
  clinicalDocumentIdentityNeedsExplicitConfirmation,
  clinicalDocumentIdentityPrepareMode,
  clinicalDocumentIdentityRequiresCurrentDecision,
  type PatientIdentityReference,
} from "@/pages/patients/data/clinical-document-subject";
import {
  medicationCandidateNeedsWirkstoff,
  medicationCandidateReviewBlockReason,
  type medicationReviewDecisionSummary,
} from "@/pages/patients/data/medication-document-import";
import {
  normalizedString,
  type ApplyResult,
  type Bilingual,
  type BuilderTab,
  type ExistingClinicalImportItem,
  type ExistingClinicalImportItems,
  type MedicationReviewDisposition,
} from "./constants-and-helpers";

type SubjectCheck = ReturnType<typeof checkClinicalDocumentSubject>;
type MedicationReviewSummary = ReturnType<typeof medicationReviewDecisionSummary>;

export function getMedicationDisposition(
  candidate: ClinicalDocumentImportCandidate,
): MedicationReviewDisposition | null {
  return candidate.target === "medication"
    ? medicationCandidateNeedsWirkstoff(candidate) ? "blocked" : "ready"
    : null;
}

const EMPTY_SERIES_OPTIONS: ExistingClinicalImportItem[] = [];
const COLLAPSE_WHITESPACE_RE = /\s+/g;

export function normalizeMedicationBatchIdentity(
  candidate: ClinicalDocumentImportCandidate,
): string | null {
  if (candidate.target !== "medication") return null;
  const identity = normalizedString(candidate, "wirkstoff")
    ?.trim()
    .toLocaleLowerCase("de-DE")
    .replace(COLLAPSE_WHITESPACE_RE, " ");
  return identity || null;
}

export function indexMedicationSeriesByIdentity(
  existingItems: ExistingClinicalImportItems,
): Map<string, ExistingClinicalImportItem[]> {
  const grouped = new Map<string, Map<string, ExistingClinicalImportItem>>();
  for (const item of existingItems.medication) {
    if (!item.medicationSeriesId) continue;
    const identity = item.medicationIdentity?.trim().toLocaleLowerCase("de-DE");
    if (!identity) continue;
    let bySeries = grouped.get(identity);
    if (!bySeries) {
      bySeries = new Map();
      grouped.set(identity, bySeries);
    }
    bySeries.set(item.medicationSeriesId, item);
  }
  const index = new Map<string, ExistingClinicalImportItem[]>();
  for (const [identity, bySeries] of grouped) {
    index.set(identity, Array.from(bySeries.values()));
  }
  return index;
}

export function lookupMedicationSeriesOptions(
  candidate: ClinicalDocumentImportCandidate,
  seriesIndex: ReadonlyMap<string, ExistingClinicalImportItem[]>,
): ExistingClinicalImportItem[] {
  if (candidate.target !== "medication") return EMPTY_SERIES_OPTIONS;
  const identity = normalizedString(candidate, "wirkstoff")?.trim().toLocaleLowerCase("de-DE");
  if (!identity) return EMPTY_SERIES_OPTIONS;
  return seriesIndex.get(identity) ?? EMPTY_SERIES_OPTIONS;
}

export function indexSelectedBatchMedicationCounts(
  candidates: readonly ClinicalDocumentImportCandidate[],
): Map<string, number> {
  const counts = new Map<string, number>();
  for (const item of candidates) {
    if (!item.selected) continue;
    const identity = normalizeMedicationBatchIdentity(item);
    if (!identity) continue;
    counts.set(identity, (counts.get(identity) ?? 0) + 1);
  }
  return counts;
}

export function lookupMatchingBatchMedicationCount(
  candidate: ClinicalDocumentImportCandidate,
  selectedCounts: ReadonlyMap<string, number>,
): number {
  const identity = normalizeMedicationBatchIdentity(candidate);
  if (!identity) return 0;
  return (selectedCounts.get(identity) ?? 0) + (candidate.selected ? 0 : 1);
}

export function getMedicationSeriesOptions(
  candidate: ClinicalDocumentImportCandidate,
  existingItems: ExistingClinicalImportItems,
): ExistingClinicalImportItem[] {
  if (candidate.target !== "medication") return EMPTY_SERIES_OPTIONS;
  const identity = normalizedString(candidate, "wirkstoff")?.trim().toLocaleLowerCase("de-DE");
  if (!identity) return EMPTY_SERIES_OPTIONS;
  const bySeries = new Map<string, ExistingClinicalImportItem>();
  for (const item of existingItems.medication) {
    if (
      item.medicationSeriesId &&
      item.medicationIdentity?.trim().toLocaleLowerCase("de-DE") === identity
    ) {
      bySeries.set(item.medicationSeriesId, item);
    }
  }
  return Array.from(bySeries.values());
}

export function getMatchingBatchMedicationCount(
  candidate: ClinicalDocumentImportCandidate,
  candidates: readonly ClinicalDocumentImportCandidate[],
): number {
  const identity = normalizeMedicationBatchIdentity(candidate);
  if (!identity) return 0;
  let count = 0;
  for (const item of candidates) {
    if (item.target !== "medication" || (!item.selected && item.id !== candidate.id)) continue;
    if (normalizeMedicationBatchIdentity(item) === identity) count += 1;
  }
  return count;
}

export function isCandidateSelectionBlocked(
  candidate: ClinicalDocumentImportCandidate,
  candidates: readonly ClinicalDocumentImportCandidate[],
  existingItems: ExistingClinicalImportItems,
): boolean {
  const seriesOptions = getMedicationSeriesOptions(candidate, existingItems);
  return medicationCandidateReviewBlockReason(
    candidate,
    seriesOptions.length,
    getMatchingBatchMedicationCount(candidate, candidates),
  ) !== null;
}

export async function runClinicalDocumentImportApply({
  documentImport,
  patientId,
  patientIdentity,
  candidates,
  existingItems,
  selected,
  blockedSelected,
  medicationReview,
  requiresCurrentIdentityDecision,
  subjectCheck,
  patientIdentityConfirmed,
  hasCountryScopedCandidate,
  sourceCountry,
  tx,
  focusCandidateCard,
  setBusy,
  setDocumentImport,
  setPatientIdentityConfirmed,
  setCandidates,
  setActiveTab,
  refreshHistory,
  focusAppliedNotice,
  onApply,
}: {
  documentImport: ClinicalDocumentImport;
  patientId: string;
  patientIdentity: PatientIdentityReference;
  candidates: ClinicalDocumentImportCandidate[];
  existingItems: ExistingClinicalImportItems;
  selected: ClinicalDocumentImportCandidate[];
  blockedSelected: ClinicalDocumentImportCandidate[];
  medicationReview: MedicationReviewSummary;
  requiresCurrentIdentityDecision: boolean;
  subjectCheck: SubjectCheck;
  patientIdentityConfirmed: boolean;
  hasCountryScopedCandidate: boolean;
  sourceCountry: string;
  tx: Bilingual;
  focusCandidateCard: (candidateId: string, tab: BuilderTab) => void;
  setBusy: (busy: boolean) => void;
  setDocumentImport: (detail: ClinicalDocumentImport) => void;
  setPatientIdentityConfirmed: (confirmed: boolean) => void;
  setCandidates: (candidates: ClinicalDocumentImportCandidate[]) => void;
  setActiveTab: (tab: BuilderTab) => void;
  refreshHistory: (silent?: boolean) => Promise<void>;
  focusAppliedNotice: () => void;
  onApply: (
    documentImport: ClinicalDocumentImport,
    candidates: ClinicalDocumentImportCandidate[],
    sourceCountry: string,
    candidatePayloads: ClinicalDocumentCandidatePayloads,
  ) => Promise<ApplyResult>;
}) {
  if (documentImport.status === "review_required" && medicationReview.unresolved > 0) {
    const unresolved = medicationReview.unresolvedCandidates[0];
    if (!unresolved) return;
    focusCandidateCard(unresolved.id, "medication");
    toast.error(
      tx(
        `Примите решение по каждому медикаменту: осталось ${medicationReview.unresolved}.`,
        `Für jedes Medikament eine Entscheidung treffen: ${medicationReview.unresolved} offen.`,
      ),
    );
    return;
  }
  if (documentImport.status === "review_required" && selected.length === 0) return;
  if (requiresCurrentIdentityDecision && subjectCheck.status === "hard_mismatch") {
    toast.error(
      tx(
        "Дата рождения, номер пациента или противоречивые данные в документе не совпадают с этой картой.",
        "Geburtsdatum, Patientennummer oder widersprüchliche Identitätsdaten passen nicht zu dieser Akte.",
      ),
    );
    return;
  }
  if (
    requiresCurrentIdentityDecision
    && clinicalDocumentIdentityNeedsExplicitConfirmation(subjectCheck.status)
    && !patientIdentityConfirmed
  ) {
    toast.error(
      subjectCheck.status === "profile_incomplete"
        ? tx(
            "В карточке пациента нет корректного имени. Проверьте оригинал и подтвердите импорт вручную.",
            "In der Patientenakte fehlt ein verlässlicher Name. Original prüfen und Import manuell bestätigen.",
          )
        : subjectCheck.status === "unavailable"
          ? tx(
              "OCR не подтвердил пациента. Проверьте личность в оригинале документа и подтвердите её вручную.",
              "OCR konnte den Patienten nicht bestätigen. Identität im Originaldokument prüfen und manuell bestätigen.",
            )
          : tx(
              "Подтвердите расхождение в данных пациента перед импортом.",
              "Bestätigen Sie die Abweichung bei der Patientenidentität vor dem Import.",
            ),
    );
    return;
  }
  if (documentImport.status === "review_required" && blockedSelected.length > 0) {
    const blocked = blockedSelected[0];
    const reason = medicationCandidateReviewBlockReason(
      blocked,
      getMedicationSeriesOptions(blocked, existingItems).length,
      getMatchingBatchMedicationCount(blocked, candidates),
    );
    focusCandidateCard(blocked.id, blocked.target);
    toast.error(
      reason === "missing_wirkstoff"
        ? tx(
            "У выбранного медикамента нет ACT-значения. Заполните это поле перед импортом.",
            "Für das ausgewählte Medikament fehlt die ACT-Bedeutung. Bitte vor dem Import ergänzen.",
          )
        : reason === "unconfirmed_status"
          ? tx(
              "Подтвердите статус выбранного медикамента.",
              "Status des ausgewählten Medikaments bestätigen.",
            )
          : reason === "invalid_date_range"
            ? tx(
                "Дата окончания приёма раньше даты начала.",
                "Das Einnahme-Enddatum liegt vor dem Startdatum.",
              )
            : reason === "invalid_hold_range"
              ? tx(
                  "Дата завершения паузы раньше даты начала.",
                  "Das Ende der Pause liegt vor ihrem Beginn.",
                )
              : tx(
                  "Для выбранного медикамента нужно выбрать существующую линию или создать новую.",
                  "Für das ausgewählte Medikament muss eine bestehende Serie gewählt oder eine neue erstellt werden.",
                ),
    );
    return;
  }
  if (hasCountryScopedCandidate && !isCanonicalClinicalImportSourceCountry(sourceCountry)) {
    toast.error(
      tx(
        "Выберите страну документа",
        "Ursprungsland des Dokuments auswählen",
      ),
    );
    return;
  }

  setBusy(true);
  try {
    const latestImport = await fetchClinicalDocumentImport(patientId, documentImport.id);
    if (latestImport.status === "applied") {
      setDocumentImport(latestImport);
      toast.success(tx("Импорт уже был завершён", "Der Import wurde bereits abgeschlossen"));
      return;
    }
    if (latestImport.status !== "review_required" && latestImport.status !== "applying") {
      throw new Error(tx("Черновик ещё не готов к подтверждению", "Der Entwurf ist noch nicht zur Prüfung bereit"));
    }

    const latestSubjectCheck = checkClinicalDocumentSubject(
      latestImport.draft.subject,
      patientIdentity,
    );
    const latestIdentityPrepareMode = clinicalDocumentIdentityPrepareMode(
      latestImport.status,
      latestImport.prepared_identity_gate_version,
    );
    const latestRequiresCurrentIdentityDecision = clinicalDocumentIdentityRequiresCurrentDecision(
      latestIdentityPrepareMode,
    );
    const identityConfirmedForPrepare = clinicalDocumentIdentityConfirmationForPrepare({
      mode: latestIdentityPrepareMode,
      preparedIdentityConfirmed: latestImport.prepared_patient_identity_confirmed,
      newlyConfirmed: patientIdentityConfirmed,
    });
    if (latestRequiresCurrentIdentityDecision && latestSubjectCheck.status === "hard_mismatch") {
      throw new Error(
        tx(
          "Документ не соответствует выбранному пациенту по надёжным идентификаторам.",
          "Das Dokument stimmt bei starken Identifikatoren nicht mit dem ausgewählten Patienten überein.",
        ),
      );
    }
    if (
      latestRequiresCurrentIdentityDecision
      && clinicalDocumentIdentityNeedsExplicitConfirmation(latestSubjectCheck.status)
      && !identityConfirmedForPrepare
    ) {
      throw new Error(
        latestSubjectCheck.status === "profile_incomplete"
          ? tx(
              "В карточке пациента всё ещё нет корректного имени; требуется ручное подтверждение.",
              "In der Patientenakte fehlt weiterhin ein verlässlicher Name; manuelle Bestätigung ist erforderlich.",
            )
          : latestSubjectCheck.status === "unavailable"
            ? tx(
                "Личность пациента в оригинале документа ещё не подтверждена вручную.",
                "Die Patientenidentität im Originaldokument wurde noch nicht manuell bestätigt.",
              )
            : tx(
                "Расхождение в данных пациента ещё не подтверждено.",
                "Die Abweichung bei der Patientenidentität wurde noch nicht bestätigt.",
              ),
      );
    }

    let reviewedDraft: ClinicalDocumentImportDraft;
    let preparedCountry: string;
    let preparedImport: ClinicalDocumentImport = latestImport;
    if (latestImport.status === "applying") {
      if (!latestImport.reviewed_draft) {
        throw new Error(tx("Зафиксированный импорт не содержит снимка проверки", "Vorbereiteter Import enthält keinen Prüfsnapshot"));
      }
      reviewedDraft = latestImport.reviewed_draft;
      preparedCountry = latestImport.prepared_source_country ?? "";
    } else {
      reviewedDraft = {
        ...latestImport.draft,
        candidates,
      };
      preparedCountry = hasCountryScopedCandidate ? sourceCountry : "";
    }
    const { candidatePayloads, invalidCandidate } = buildClinicalDocumentCandidatePayloads(
      reviewedDraft.candidates,
      preparedCountry,
      latestImport.id,
    );
    if (invalidCandidate) {
      focusCandidateCard(invalidCandidate.id, invalidCandidate.target);
      throw new Error(
        invalidCandidate.target === "lab_result"
          ? tx(
              "Для выбранного анализа нужны показатель, значение, дата и страна документа.",
              "Für den ausgewählten Laborwert sind Parameter, Wert, Datum und das Ursprungsland des Dokuments erforderlich.",
            )
          : invalidCandidate.target === "vital"
            ? tx(
                "Исправьте отмеченные поля показателей: дата, страна документа, диапазоны, пара давления и соответствие BMI.",
                "Markierte Vitalwert-Felder korrigieren: Datum, Ursprungsland, Wertebereiche, Blutdruckpaar und BMI-Konsistenz.",
              )
            : tx(
                "Для выбранного медикамента нужны ACT-значение, подтверждённый статус и страна документа.",
                "Für das ausgewählte Medikament sind ACT-Bedeutung, bestätigter Status und Ursprungsland erforderlich.",
              ),
      );
    }
    const prepared = await prepareClinicalDocumentImport(
      patientId,
      latestImport.id,
      reviewedDraft,
      candidatePayloads,
      preparedCountry || null,
      identityConfirmedForPrepare,
    );
    preparedCountry = prepared.source_country ?? "";
    preparedImport = clinicalDocumentImportAfterPrepare(
      latestImport,
      reviewedDraft,
      prepared,
      new Date().toISOString(),
    );
    setDocumentImport(preparedImport);
    setPatientIdentityConfirmed(prepared.patient_identity_confirmed);
    setCandidates(reviewedDraft.candidates);
    const preparedCandidates = reviewedDraft.candidates.filter((candidate) => candidate.selected);
    const appliedCounts = await onApply(
      preparedImport,
      preparedCandidates,
      preparedCountry,
      candidatePayloads,
    );
    const completed = await completeClinicalDocumentImport(
      patientId,
      preparedImport.id,
      reviewedDraft,
      appliedCounts,
    );
    setDocumentImport(completed);
    setCandidates(completed.reviewed_draft?.candidates ?? candidates);
    setActiveTab("all");
    void refreshHistory(true);
    toast.success(
      tx(
        "Данные добавлены в карту пациента",
        "Daten wurden in die Patientenakte übernommen",
      ),
    );
    focusAppliedNotice();
  } catch (error) {
    toast.error(
      error instanceof Error ? error.message : tx("Импорт не удался", "Import fehlgeschlagen"),
    );
  } finally {
    setBusy(false);
  }
}
