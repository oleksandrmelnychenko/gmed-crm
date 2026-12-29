import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  FileInput,
  FileText,
  LoaderCircle,
  RotateCcw,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { toast } from "@/components/ui/toast";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import {
  createDocumentPreviewObjectUrl,
  revokeDocumentPreviewObjectUrl,
  uploadDocument,
} from "@/pages/documents/data/document-api";
import {
  abandonClinicalDocumentImport,
  clinicalDocumentPreviewPage,
  clinicalDocumentTextPages,
  clinicalImportErrorReason,
  clinicalImportNeedsSourceCountry,
  clinicalImportStoredDocumentMessage,
  createClinicalDocumentImport,
  deleteClinicalDocumentImport,
  fetchClinicalDocumentImport,
  fetchClinicalDocumentImports,
  rescanClinicalDocumentImport,
  retryClinicalDocumentImport,
  type ClinicalDocumentCandidatePayloads,
  type ClinicalDocumentImport,
  type ClinicalDocumentImportCandidate,
  type ClinicalDocumentImportSummary,
  type ClinicalDocumentImportTarget,
} from "@/pages/patients/data/clinical-document-import";
import { deriveClinicalImportSourceCountry } from "@/pages/patients/data/clinical-document-import-payloads";
import {
  checkClinicalDocumentSubject,
  clinicalDocumentIdentityNeedsExplicitConfirmation,
  clinicalDocumentIdentityPrepareMode,
  clinicalDocumentIdentityRequiresCurrentDecision,
  type PatientIdentityReference,
} from "@/pages/patients/data/clinical-document-subject";
import {
  medicationCandidateReviewBlockReason,
  medicationReviewDecisionSummary,
  partitionMedicationReviewSelection,
  setMedicationCandidateReviewDecision,
} from "@/pages/patients/data/medication-document-import";
import {
  appendSelectionToConstructorFields,
  buildConstructorCandidate,
  constructorAcceptsMoreText,
  moveCandidate,
  prefillConstructorFields,
  type ConstructorFields,
} from "../../data/clinical-import-constructor";
import { runWithFinally } from "../../model/async-task";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";
import type { AllDoctorOption } from "../../data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";
import { ProviderDoctorFields } from "./provider-doctor-fields";
import { ClinicalImportConstructorForm } from "./clinical-import-constructor-form";
import {
  getMedicationDisposition,
  indexMedicationSeriesByIdentity,
  indexSelectedBatchMedicationCounts,
  lookupMatchingBatchMedicationCount,
  lookupMedicationSeriesOptions,
  runClinicalDocumentImportApply,
} from "./clinical-document-import/apply-flow";
import { ClinicalImportCandidateCard } from "./clinical-document-import/candidate-card";
import {
  buildOpenedImportState,
  clinicalImportWaitsTooLong,
  IMPORT_HISTORY_POLL_DELAY_MS,
  IMPORT_MIME_TYPES,
  IMPORT_POLL_BASE_DELAY_MS,
  IMPORT_POLL_MAX_DELAY_MS,
  MAX_IMPORT_FILE_BYTES,
  mergeReviewCandidates,
  targetLabels,
  type ApplyResult,
  type BuilderTab,
  type ConstructorDraftState,
  type ExistingClinicalImportItem,
  type ExistingClinicalImportItems,
  type PreviewState,
} from "./clinical-document-import/constants-and-helpers";
import { fillLabField, labFillTargets } from "../../data/lab-field-fill";
import { matchLabCandidates, type LabImportMatch } from "../../data/lab-import-match";
import { useLabAliases } from "../../data/lab-categories-store";
import { ImportCandidatesView } from "./clinical-document-import/import-candidates-view";
import { ImportReviewBanners } from "./clinical-document-import/import-review-banners";
import {
  ImportPreviewAside,
  ImportSheetFooter,
  ImportSheetTopBar,
} from "./clinical-document-import/import-sheet-chrome";
import { ImportSourceTextView } from "./clinical-document-import/import-source-text-view";
import { ImportUploadHistoryView } from "./clinical-document-import/import-upload-history-view";

export type { ExistingClinicalImportItem, ExistingClinicalImportItems };
export { buildOpenedImportState };

function isForbiddenImportError(error: unknown): boolean {
  return error instanceof ApiRequestError && error.status === 403;
}

function formatImportHistoryError(error: unknown, lang: string): string {
  const isDe = lang === "de";
  const prefix = isDe ? "Verlauf nicht verfügbar: " : "История недоступна: ";
  return `${prefix}${clinicalImportErrorReason(error, isDe ? "de" : "ru")}`;
}

const NO_PROVIDERS: ProviderSummary[] = [];
const NO_DOCTORS: AllDoctorOption[] = [];
const NO_LAB_MATCHES: ReadonlyMap<string, LabImportMatch> = new Map();

export function ClinicalDocumentImportSheet(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initialImport?: ClinicalDocumentImport | null;
  onInitialImportConsumed?: () => void;
  patientId: string;
  patientIdentity: PatientIdentityReference;
  lang: string;
  existingItems: ExistingClinicalImportItems;
  providers?: ProviderSummary[];
  allDoctors?: AllDoctorOption[];
  onApply: (
    documentImport: ClinicalDocumentImport,
    candidates: ClinicalDocumentImportCandidate[],
    sourceCountry: string,
    candidatePayloads: ClinicalDocumentCandidatePayloads,
  ) => Promise<ApplyResult>;
}) {
  const {
    open,
    onOpenChange,
    onInitialImportConsumed,
    patientId,
    patientIdentity,
    lang,
    existingItems,
    providers = NO_PROVIDERS,
    allDoctors = NO_DOCTORS,
    onApply,
  } = props;
  const initialImport = props.initialImport ?? null;
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const importLang = lang === "de" ? "de" : "ru";
  const isForbiddenError = isForbiddenImportError;
  const historyErrorMessage = (error: unknown) => formatImportHistoryError(error, lang);
  const langRef = useRef(lang);
  useEffect(() => {
    langRef.current = lang;
  }, [lang]);
  const fileRef = useRef<HTMLInputElement>(null);
  const previewUrlRef = useRef<string | null>(null);
  const previewRequestSeqRef = useRef(0);
  const mountedRef = useRef(true);
  const appliedNoticeRef = useRef<HTMLDivElement>(null);
  const consumedInitialImportRef = useRef<ClinicalDocumentImport | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [documentImport, setDocumentImport] = useState<ClinicalDocumentImport | null>(null);
  const [candidates, setCandidates] = useState<ClinicalDocumentImportCandidate[]>([]);
  const [sourceCountry, setSourceCountry] = useState("");
  const [patientIdentityConfirmed, setPatientIdentityConfirmed] = useState(false);
  const [activeTab, setActiveTab] = useState<BuilderTab>("all");
  const [sourceSelection, setSourceSelection] = useState({ text: "", page: 0 });
  const [removedBlocks, setRemovedBlocks] = useState<{
    importId: string;
    items: { candidate: ClinicalDocumentImportCandidate; index: number }[];
  }>({ importId: "", items: [] });
  const [constructorDraft, setConstructorDraft] = useState<ConstructorDraftState | null>(null);
  const [candidateGrouping, setCandidateGrouping] = useState<"type" | "page">("type");
  const [activeCandidateId, setActiveCandidateId] = useState<string | null>(null);
  const [sourcePageNumber, setSourcePageNumber] = useState(1);
  const [preview, setPreview] = useState<PreviewState | null>(null);
  const [previewError, setPreviewError] = useState("");
  const [busy, setBusy] = useState(false);
  const [imports, setImports] = useState<ClinicalDocumentImportSummary[]>([]);
  const [historyLoading, setHistoryLoading] = useState(true);
  const [historyError, setHistoryError] = useState("");
  const [importRefused, setImportRefused] = useState(false);
  const [historyBusyId, setHistoryBusyId] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<ClinicalDocumentImportSummary | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);

  const hasActiveHistoryJobs = imports.some((item) =>
    ["queued", "processing"].includes(item.status),
  );

  function clearPreview() {
    previewRequestSeqRef.current += 1;
    if (previewUrlRef.current) revokeDocumentPreviewObjectUrl(previewUrlRef.current);
    previewUrlRef.current = null;
    setPreview(null);
    setPreviewError("");
  }

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (previewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(previewUrlRef.current);
        previewUrlRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (!open) {
      previewRequestSeqRef.current += 1;
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    void fetchClinicalDocumentImports(patientId)
      .then(({ items }) => {
        if (!cancelled) {
          setImports(items);
          setHistoryError("");
          setImportRefused(false);
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setImportRefused(isForbiddenImportError(error));
          setHistoryError(formatImportHistoryError(error, langRef.current));
        }
      })
      .finally(() => {
        if (!cancelled) setHistoryLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, patientId]);

  useEffect(() => {
    if (!open || !hasActiveHistoryJobs) return;
    let active = true;
    const timer = window.setInterval(() => {
      void fetchClinicalDocumentImports(patientId)
        .then(({ items }) => {
          if (active) setImports(items);
        })
        .catch(() => undefined);
    }, IMPORT_HISTORY_POLL_DELAY_MS);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [open, patientId, hasActiveHistoryJobs]);

  function handleOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      clearPreview();
      setFile(null);
      setDocumentImport(null);
      setCandidates([]);
      setSourceCountry("");
      setPatientIdentityConfirmed(false);
      setActiveTab("all");
      setSourceSelection({ text: "", page: 0 });
      setConstructorDraft(null);
      setActiveCandidateId(null);
      setSourcePageNumber(1);
      if (fileRef.current) fileRef.current.value = "";
    }
    onOpenChange(nextOpen);
  }

  function handleFileSelected(nextFile: File | null) {
    if (!nextFile) {
      setFile(null);
      return;
    }
    if (!IMPORT_MIME_TYPES.has(nextFile.type)) {
      setFile(null);
      if (fileRef.current) fileRef.current.value = "";
      toast.error(tx("Поддерживаются только PDF, PNG и JPG", "Nur PDF, PNG und JPG werden unterstützt"));
      return;
    }
    if (nextFile.size > MAX_IMPORT_FILE_BYTES) {
      setFile(null);
      if (fileRef.current) fileRef.current.value = "";
      toast.error(tx("Файл превышает лимит 25 МБ", "Die Datei überschreitet das Limit von 25 MB"));
      return;
    }
    setFile(nextFile);
  }

  async function refreshHistory(silent = false) {
    if (!silent) setHistoryLoading(true);
    setHistoryError("");
    await runWithFinally(
      async () => {
        try {
          const response = await fetchClinicalDocumentImports(patientId);
          setImports(response.items);
          setImportRefused(false);
        } catch (error) {
          setImportRefused(isForbiddenError(error));
          setHistoryError(historyErrorMessage(error));
        }
      },
      () => {
        if (!silent) setHistoryLoading(false);
      },
    );
  }

  async function loadPreview(documentId: string) {
    clearPreview();
    const requestSeq = previewRequestSeqRef.current;
    let nextPreview: Awaited<ReturnType<typeof createDocumentPreviewObjectUrl>>;
    try {
      nextPreview = await createDocumentPreviewObjectUrl(documentId);
    } catch (error) {
      if (!mountedRef.current || previewRequestSeqRef.current !== requestSeq) return;
      setPreviewError(
        error instanceof Error
          ? error.message
          : tx("Предпросмотр недоступен", "Vorschau nicht verfügbar"),
      );
      return;
    }
    if (!mountedRef.current || previewRequestSeqRef.current !== requestSeq) {
      revokeDocumentPreviewObjectUrl(nextPreview.url);
      return;
    }
    previewUrlRef.current = nextPreview.url;
    setPreview(nextPreview);
  }

  function syncSourcePageForCandidate(
    candidate: ClinicalDocumentImportCandidate | null | undefined,
  ) {
    if (candidate?.source.page && candidate.source.page > 0) {
      setSourcePageNumber(clinicalDocumentPreviewPage(candidate.source.page, null));
    }
  }

  function applyOpenedImport(detail: ClinicalDocumentImport) {
    const nextState = buildOpenedImportState(detail);
    const initialCandidate = nextState.candidates.find(
      (item) => item.id === nextState.activeCandidateId,
    );
    setDocumentImport(detail);
    setCandidates(nextState.candidates);
    setActiveCandidateId(nextState.activeCandidateId);
    setSourcePageNumber(
      initialCandidate?.source.page && initialCandidate.source.page > 0
        ? clinicalDocumentPreviewPage(initialCandidate.source.page, null)
        : 1,
    );
    setActiveTab("all");
    setSourceCountry(nextState.sourceCountry);
    setPatientIdentityConfirmed(nextState.patientIdentityConfirmed);
  }

  const effectHandlersRef = useRef({
    applyOpenedImport,
    loadPreview,
    onInitialImportConsumed,
    refreshHistory,
    syncSourcePageForCandidate,
  });
  useEffect(() => {
    effectHandlersRef.current = {
      applyOpenedImport,
      loadPreview,
      onInitialImportConsumed,
      refreshHistory,
      syncSourcePageForCandidate,
    };
  });

  useEffect(() => {
    if (!open || !initialImport || consumedInitialImportRef.current === initialImport) return;
    consumedInitialImportRef.current = initialImport;
    effectHandlersRef.current.applyOpenedImport(initialImport);
    void effectHandlersRef.current.loadPreview(initialImport.document_id);
    const isDe = langRef.current === "de";
    if (["queued", "processing"].includes(initialImport.status)) {
      toast.success(
        isDe
          ? "Dokument wurde zur Erkennung eingereiht"
          : "Документ поставлен в очередь на распознавание",
      );
    } else if (initialImport.status === "review_required") {
      toast.info(
        isDe
          ? "Vorhandener Erkennungsentwurf geöffnet — bei Bedarf «Dokument neu scannen» klicken"
          : "Открыт существующий черновик распознавания — при необходимости нажмите «Пересканировать документ»",
      );
    }
    effectHandlersRef.current.onInitialImportConsumed?.();
  }, [open, initialImport]);

  async function openImportSnapshot(item: ClinicalDocumentImportSummary) {
    setHistoryBusyId(item.id);
    await runWithFinally(
      async () => {
        try {
          const detail = await fetchClinicalDocumentImport(patientId, item.id);
          applyOpenedImport(detail);
          await loadPreview(detail.document_id);
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Не удалось открыть снимок", "Snapshot konnte nicht geöffnet werden"),
          );
        }
      },
      () => {
        setHistoryBusyId(null);
      },
    );
  }

  async function deleteHistoryImport() {
    const target = deleteTarget;
    if (!target || deleteBusy) return;
    if (target.status === "applying") {
      setDeleteTarget(null);
      toast.error(
        tx(
          "Зафиксированное применение нельзя удалить. Откройте его и завершите импорт.",
          "Eine vorbereitete Übernahme kann nicht gelöscht werden. Öffnen und schließen Sie den Import ab.",
        ),
      );
      return;
    }

    const currentImportId = documentImport?.id ?? null;
    setDeleteBusy(true);
    setHistoryBusyId(target.id);
    await runWithFinally(
      async () => {
        try {
          await deleteClinicalDocumentImport(patientId, target.id);
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Не удалось удалить обработку", "Verarbeitung konnte nicht gelöscht werden"),
          );
          return;
        }
        setImports((current) => current.filter((item) => item.id !== target.id));
        if (currentImportId === target.id) {
          clearPreview();
          setDocumentImport(null);
          setCandidates([]);
          setActiveCandidateId(null);
          setSourcePageNumber(1);
          setActiveTab("all");
        }
        setDeleteTarget(null);
        toast.success(tx("Обработка удалена из истории", "Verarbeitung wurde aus dem Verlauf entfernt"));
      },
      () => {
        setDeleteBusy(false);
        setHistoryBusyId(null);
      },
    );
  }

  async function abandonHistoryImport(item: ClinicalDocumentImportSummary) {
    if (historyBusyId) return;
    const reason = window.prompt(
      tx(
        "Почему применение прерывается? Уже добавленные данные останутся в карте. (10–2000 символов)",
        "Warum wird die Übernahme abgebrochen? Bereits übernommene Daten bleiben in der Akte. (10–2000 Zeichen)",
      ),
    );
    if (reason === null) return;
    const trimmed = reason.trim();
    if (trimmed.length < 10 || trimmed.length > 2000) {
      toast.error(tx("Причина должна содержать от 10 до 2000 символов.", "Die Begründung muss 10 bis 2000 Zeichen lang sein."));
      return;
    }
    setHistoryBusyId(item.id);
    await runWithFinally(
      async () => {
        let updated: Awaited<ReturnType<typeof abandonClinicalDocumentImport>>;
        try {
          updated = await abandonClinicalDocumentImport(patientId, item.id, trimmed);
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Не удалось прервать применение", "Übernahme konnte nicht abgebrochen werden"),
          );
          return;
        }
        setImports((current) => current.map((entry) => (entry.id === item.id ? { ...entry, status: updated.status, abandon_reason: updated.abandon_reason ?? trimmed } : entry)));
        toast.success(tx("Применение прервано", "Übernahme abgebrochen"));
      },
      () => {
        setHistoryBusyId(null);
      },
    );
  }

  function returnToHistory() {
    clearPreview();
    setDocumentImport(null);
    setCandidates([]);
    setActiveCandidateId(null);
    setSourcePageNumber(1);
    setActiveTab("all");
    setSourceCountry("");
    setPatientIdentityConfirmed(false);
    setFile(null);
    if (fileRef.current) fileRef.current.value = "";
    void refreshHistory(true);
  }

  const pollingImportId = documentImport?.id ?? null;
  const shouldPoll = Boolean(
    documentImport && ["queued", "processing"].includes(documentImport.status),
  );

  useEffect(() => {
    if (!pollingImportId || !shouldPoll) return;
    const importId = pollingImportId;

    let cancelled = false;
    let timer: number | null = null;
    let consecutiveFailures = 0;
    let errorReported = false;

    function schedule(delay: number) {
      if (cancelled) return;
      timer = window.setTimeout(() => void poll(), delay);
    }

    async function poll() {
      let next: ClinicalDocumentImport;
      try {
        next = await fetchClinicalDocumentImport(patientId, importId);
      } catch (error) {
        if (cancelled) return;
        consecutiveFailures += 1;
        if (!errorReported) {
          errorReported = true;
          toast.error(
            error instanceof Error
              ? error.message
              : langRef.current === "de"
                ? "Verarbeitungsfehler"
                : "Ошибка обработки",
          );
        }
        const retryDelay = Math.min(
          IMPORT_POLL_BASE_DELAY_MS * 2 ** Math.min(consecutiveFailures - 1, 8),
          IMPORT_POLL_MAX_DELAY_MS,
        );
        schedule(retryDelay);
        return;
      }
      if (cancelled) return;
      consecutiveFailures = 0;
      errorReported = false;
      setDocumentImport(next);
      if (!["queued", "processing"].includes(next.status)) {
        void effectHandlersRef.current.refreshHistory(true);
      }
      if (next.status === "review_required") {
        setCandidates((current) => mergeReviewCandidates(next.draft.candidates, current));
        setSourceCountry(deriveClinicalImportSourceCountry(next.draft.candidates));
        setPatientIdentityConfirmed(false);
        const firstCandidate = next.draft.candidates[0] ?? null;
        setActiveCandidateId((activeId) =>
          activeId && next.draft.candidates.some((item) => item.id === activeId)
            ? activeId
            : (firstCandidate?.id ?? null),
        );
        effectHandlersRef.current.syncSourcePageForCandidate(firstCandidate);
        return;
      }
      if (["queued", "processing"].includes(next.status)) {
        schedule(IMPORT_POLL_BASE_DELAY_MS);
      }
    }

    schedule(IMPORT_POLL_BASE_DELAY_MS);
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
    };
  }, [pollingImportId, shouldPoll, patientId]);

  const medicationSeriesIndex = useMemo(
    () => indexMedicationSeriesByIdentity(existingItems),
    [existingItems],
  );
  const selectedBatchMedicationCounts = useMemo(
    () => indexSelectedBatchMedicationCounts(candidates),
    [candidates],
  );
  const medicationDispositionFor = (candidate: ClinicalDocumentImportCandidate) =>
    getMedicationDisposition(candidate);
  const medicationSeriesOptionsFor = (candidate: ClinicalDocumentImportCandidate) =>
    lookupMedicationSeriesOptions(candidate, medicationSeriesIndex);
  const matchingBatchMedicationCountFor = (candidate: ClinicalDocumentImportCandidate) =>
    lookupMatchingBatchMedicationCount(candidate, selectedBatchMedicationCounts);
  const [acceptedLabConflicts, setAcceptedLabConflicts] = useState<ReadonlySet<string>>(new Set());
  const labNames = useLabAliases();
  const labMatches = useMemo(
    () => documentImport?.status === "review_required"
      ? matchLabCandidates(
          candidates,
          existingItems.lab_result.flatMap((item) => (item.labResult ? [item.labResult] : [])),
          [documentImport.id, documentImport.replaces_import_id],
          labNames,
        )
      : NO_LAB_MATCHES,
    [candidates, documentImport, existingItems.lab_result, labNames],
  );
  // What the card already holds is not stored a second time; a value that differs
  // from the stored one only when somebody chose it.
  const reviewCandidates = useMemo(
    () => candidates.map((candidate) => {
      const status = candidate.selected ? labMatches.get(candidate.id)?.status : undefined;
      return status === "known" || (status === "different" && !acceptedLabConflicts.has(`${documentImport?.id}:${candidate.id}`))
        ? { ...candidate, selected: false }
        : candidate;
    }),
    [acceptedLabConflicts, candidates, documentImport, labMatches],
  );
  const { selected, blockedSelected } = useMemo(
    () =>
      partitionMedicationReviewSelection(
        reviewCandidates,
        (candidate) => lookupMedicationSeriesOptions(candidate, medicationSeriesIndex).length,
        (candidate) => lookupMatchingBatchMedicationCount(candidate, selectedBatchMedicationCounts),
      ),
    [reviewCandidates, medicationSeriesIndex, selectedBatchMedicationCounts],
  );
  const medicationReview = useMemo(
    () => medicationReviewDecisionSummary(candidates),
    [candidates],
  );
  const { frozenMedicationSelectionCount, candidateCountByTarget, candidatesById } = useMemo(() => {
    let frozenSelected = 0;
    const counts = new Map<ClinicalDocumentImportTarget, number>();
    const byId = new Map<string, ClinicalDocumentImportCandidate>();
    for (const candidate of candidates) {
      byId.set(candidate.id, candidate);
      counts.set(candidate.target, (counts.get(candidate.target) ?? 0) + 1);
      if (candidate.target === "medication" && candidate.selected) {
        frozenSelected += 1;
      }
    }
    return {
      frozenMedicationSelectionCount: frozenSelected,
      candidateCountByTarget: counts,
      candidatesById: byId,
    };
  }, [candidates]);
  const medicationSelectedCount = documentImport?.status === "review_required"
    ? medicationReview.included
    : frozenMedicationSelectionCount;
  const visibleCandidates = useMemo(
    () => reviewCandidates.filter((item) => activeTab === "all" || item.target === activeTab),
    [activeTab, reviewCandidates],
  );
  const activeCandidate = activeCandidateId ? candidatesById.get(activeCandidateId) ?? null : null;
  const sourcePages = useMemo(
    () => clinicalDocumentTextPages(documentImport?.draft),
    [documentImport?.draft],
  );
  const selectedSourcePage = sourcePages.find(
    (page) => page.pageNumber === sourcePageNumber,
  ) ?? sourcePages[0] ?? null;
  const pageSelection = sourceSelection.page === selectedSourcePage?.pageNumber ? sourceSelection.text : "";
  const subjectCheck = useMemo(
    () => checkClinicalDocumentSubject(documentImport?.draft.subject, patientIdentity),
    [documentImport?.draft.subject, patientIdentity],
  );
  const identityPrepareMode = clinicalDocumentIdentityPrepareMode(
    documentImport?.status,
    documentImport?.prepared_identity_gate_version,
  );
  const requiresCurrentIdentityDecision = clinicalDocumentIdentityRequiresCurrentDecision(
    identityPrepareMode,
  );
  const identityPanelStatus = identityPrepareMode === "frozen_applying"
    ? "frozen"
    : subjectCheck.status;
  const extractedSubject = documentImport?.draft.subject;
  const extractedSubjectSummary = [
    [extractedSubject?.first_name, extractedSubject?.last_name].filter(Boolean).join(" "),
    extractedSubject?.birth_date,
    extractedSubject?.patient_identifier,
  ].filter(Boolean).join(" · ");
  const patientIdentitySummary = [
    [patientIdentity.firstName, patientIdentity.lastName].filter(Boolean).join(" "),
    patientIdentity.birthDate,
    patientIdentity.patientIdentifier,
  ].filter(Boolean).join(" · ");
  const activePage = clinicalDocumentPreviewPage(
    activeCandidate?.source.page,
    selectedSourcePage?.pageNumber,
  );
  const hasCountryScopedCandidate = clinicalImportNeedsSourceCountry(selected);
  const newCount = (target: ClinicalDocumentImportTarget) =>
    candidateCountByTarget.get(target) ?? 0;

  async function startImport() {
    if (!file || importRefused) return;
    setBusy(true);
    let storedDocumentId: string | null = null;
    await runWithFinally(
      async () => {
        try {
          const form = new FormData();
          form.append("file", file);
          form.append("patient_id", patientId);
          form.append("auto_name", file.name);
          form.append("art", "medical_report");
          form.append("category", "medical_report");
          form.append("status", "active");
          form.append("visibility", "internal");
          form.append("is_medical", "true");
          form.append("ursprung", "clinical_document_import");
          const uploaded = await uploadDocument(form);
          storedDocumentId = uploaded.id;
          clearApiCache("/documents");
          clearApiCache(`/patients/${patientId}/documents`);
          const created = await createClinicalDocumentImport(patientId, uploaded.id);
          setDocumentImport(created);
          setSourcePageNumber(1);
          setPatientIdentityConfirmed(false);
          await loadPreview(uploaded.id);
          void refreshHistory(true);
          toast.success(
            tx(
              "Документ загружен и поставлен в очередь",
              "Dokument wurde zur Verarbeitung eingereiht",
            ),
          );
        } catch (error) {
          if (storedDocumentId) {
            if (isForbiddenError(error)) setImportRefused(true);
            setFile(null);
            if (fileRef.current) fileRef.current.value = "";
            toast.error(clinicalImportStoredDocumentMessage(error, importLang), 10_000);
          } else {
            toast.error(
              error instanceof Error && error.message
                ? `${tx("Не удалось загрузить документ", "Dokument konnte nicht hochgeladen werden")}: ${error.message}`
                : tx("Не удалось загрузить документ", "Dokument konnte nicht hochgeladen werden"),
            );
          }
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  async function retry() {
    if (!documentImport) return;
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          setDocumentImport(await retryClinicalDocumentImport(patientId, documentImport.id));
          void refreshHistory(true);
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Повтор не удался", "Erneuter Versuch fehlgeschlagen"),
          );
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  async function rescan() {
    if (!documentImport) return;
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          const rescanned = await rescanClinicalDocumentImport(patientId, documentImport.id);
          setDocumentImport(rescanned);
          setCandidates([]);
          setActiveCandidateId(null);
          setSourcePageNumber(1);
          setActiveTab("all");
          setSourceCountry("");
          setPatientIdentityConfirmed(false);
          void refreshHistory(true);
          toast.success(tx("Документ отправлен на повторное сканирование", "Dokument wird erneut gescannt"));
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Не удалось пересканировать документ", "Dokument konnte nicht erneut gescannt werden"),
          );
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  async function rescanHistoryItem(item: ClinicalDocumentImportSummary) {
    if (!["review_required", "failed", "applied"].includes(item.status)) return;
    setHistoryBusyId(item.id);
    await runWithFinally(
      async () => {
        try {
          const rescanned = await rescanClinicalDocumentImport(patientId, item.id);
          setDocumentImport(rescanned);
          setCandidates([]);
          setActiveCandidateId(null);
          setSourcePageNumber(1);
          setActiveTab("all");
          setSourceCountry("");
          setPatientIdentityConfirmed(false);
          await loadPreview(rescanned.document_id);
          await refreshHistory(true);
          toast.success(
            tx(
              "Документ отправлен на повторное сканирование",
              "Dokument wird erneut gescannt",
            ),
          );
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Не удалось пересканировать документ", "Dokument konnte nicht erneut gescannt werden"),
          );
        }
      },
      () => {
        setHistoryBusyId(null);
      },
    );
  }

  function focusCandidateCard(candidateId: string, tab: BuilderTab) {
    setActiveCandidateId(candidateId);
    syncSourcePageForCandidate(candidates.find((item) => item.id === candidateId));
    setActiveTab(tab);
    window.requestAnimationFrame(() => {
      const card = Array.from(
        document.querySelectorAll<HTMLElement>("[data-clinical-import-candidate-id]"),
      ).find((element) => element.dataset.clinicalImportCandidateId === candidateId);
      card?.focus();
      card?.scrollIntoView({ behavior: "smooth", block: "center" });
    });
  }

  async function apply() {
    if (!documentImport) return;
    await runClinicalDocumentImportApply({
      documentImport,
      patientId,
      patientIdentity,
      candidates: reviewCandidates,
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
      focusAppliedNotice: () => {
        window.requestAnimationFrame(() => appliedNoticeRef.current?.focus());
      },
      onApply,
    });
  }

  function patchCandidate(id: string, patch: Partial<ClinicalDocumentImportCandidate>) {
    setCandidates((current) =>
      current.map((item) => (item.id === id ? { ...item, ...patch } : item)),
    );
  }

  function setMedicationDecision(id: string, decision: "include" | "exclude") {
    setCandidates((current) =>
      current.map((item) =>
        item.id === id ? setMedicationCandidateReviewDecision(item, decision) : item,
      ),
    );
  }

  function updateSourceCountry(country: string) {
    setSourceCountry(country);
    setCandidates((current) =>
      current.map((candidate) =>
        ["diagnosis", "lab_result", "medication", "vital"].includes(candidate.target)
          ? {
              ...candidate,
              normalized: { ...candidate.normalized, source_country: country },
            }
          : candidate,
      ),
    );
  }

  function openConstructor(
    target: ClinicalDocumentImportTarget,
    anchor: "source" | ClinicalDocumentImportTarget,
    fromSelection: boolean,
  ) {
    if (snapshotReadOnly) return;
    const sourceText = fromSelection ? pageSelection : "";
    setConstructorDraft({
      key: crypto.randomUUID(),
      target,
      anchor,
      fields: prefillConstructorFields(target, sourceText),
      sourcePage: fromSelection ? (selectedSourcePage?.pageNumber ?? null) : null,
      sourceText,
    });
  }

  function addConstructorCandidate(fields: ConstructorFields) {
    if (!constructorDraft || snapshotReadOnly) return;
    const id = `manual:${crypto.randomUUID()}`;
    const candidate = buildConstructorCandidate(constructorDraft.target, fields, {
      id,
      sourcePage: constructorDraft.sourcePage,
      sourceText: constructorDraft.sourceText,
      sourceSection: tx("Ручной ввод", "Manuelle Eingabe"),
      sourceCountry,
      laboratoryPanel: tx("Ручной ввод", "Manuelle Eingabe"),
    });
    setCandidates((current) => [...current, candidate]);
    setActiveCandidateId(id);
    syncSourcePageForCandidate(candidate);
    setActiveTab((current) =>
      current === "source" || current === "all" || current === candidate.target ? current : candidate.target,
    );
    setConstructorDraft(null);
    setSourceSelection({ text: "", page: 0 });
    toast.success(tx("Блок добавлен в черновик", "Block zum Entwurf hinzugefügt"));
  }

  const selectionToAppend =
    constructorDraft?.anchor === "source"
    && constructorAcceptsMoreText(constructorDraft.target)
    && pageSelection
    && !constructorDraft.sourceText.includes(pageSelection)
      ? pageSelection
      : "";

  function appendSelectionToConstructor() {
    if (!selectionToAppend) return;
    const page = selectedSourcePage?.pageNumber ?? null;
    setConstructorDraft((current) =>
      current
        ? {
            ...current,
            fields: appendSelectionToConstructorFields(current.target, current.fields, selectionToAppend),
            sourcePage: current.sourcePage ?? page,
            sourceText: [current.sourceText.trim(), selectionToAppend].filter(Boolean).join("\n"),
          }
        : current,
    );
    setSourceSelection({ text: "", page: 0 });
  }

  const removedCandidates =
    documentImport?.status === "review_required" && removedBlocks.importId === documentImport.id
      ? removedBlocks.items
      : [];

  function removeCandidate(candidate: ClinicalDocumentImportCandidate) {
    const importId = documentImport?.id;
    const index = candidates.findIndex((item) => item.id === candidate.id);
    if (!importId || index < 0 || snapshotReadOnly) return;
    setCandidates((current) => current.filter((item) => item.id !== candidate.id));
    setActiveCandidateId((activeId) => (activeId === candidate.id ? null : activeId));
    setRemovedBlocks({ importId, items: [...removedCandidates, { candidate, index }] });
  }

  function selectNewLabResults() {
    if (snapshotReadOnly) return;
    setCandidates((current) => current.map((candidate) =>
      labMatches.get(candidate.id)?.status === "new" && !candidate.selected ? { ...candidate, selected: true } : candidate));
  }

  function restoreRemovedCandidate() {
    const last = removedCandidates.at(-1);
    if (!last || !documentImport) return;
    setCandidates((current) =>
      current.some((item) => item.id === last.candidate.id)
        ? current
        : [...current.slice(0, last.index), last.candidate, ...current.slice(last.index)],
    );
    setRemovedBlocks({ importId: documentImport.id, items: removedCandidates.slice(0, -1) });
  }

  function renderConstructorForm(anchor: "source" | ClinicalDocumentImportTarget) {
    if (!constructorDraft || constructorDraft.anchor !== anchor) return null;
    return (
      <ClinicalImportConstructorForm
        key={constructorDraft.key}
        target={constructorDraft.target}
        targetLabel={targetLabels[constructorDraft.target][lang === "de" ? "de" : "ru"]}
        fields={constructorDraft.fields}
        onFieldsChange={(fields) =>
          setConstructorDraft((current) => (current ? { ...current, fields } : current))
        }
        lang={lang}
        prescriber={constructorDraft.target === "medication" ? (
          <ProviderDoctorFields
            value={{ provider_id: constructorDraft.fields.provider_id || null, doctor_id: constructorDraft.fields.doctor_id || null, provider_name: null, doctor_name: null, doctor_title: null, doctor_fachbereich: null }}
            providers={providers}
            allDoctors={allDoctors}
            tx={tx}
            onChange={(next) => setConstructorDraft((current) => current
              ? { ...current, fields: { ...current.fields, provider_id: next.provider_id ?? "", doctor_id: next.doctor_id ?? "" } }
              : current)}
          />
        ) : undefined}
        onSubmit={addConstructorCandidate}
        onCancel={() => setConstructorDraft(null)}
      />
    );
  }

  function renderCandidateCard(candidate: ClinicalDocumentImportCandidate) {
    if (!documentImport) return null;
    const seriesOptions = medicationSeriesOptionsFor(candidate);
    const matchingBatchCount = matchingBatchMedicationCountFor(candidate);
    const selectionBlocked =
      medicationCandidateReviewBlockReason(candidate, seriesOptions.length, matchingBatchCount) !== null;
    return (
      <ClinicalImportCandidateCard
        key={candidate.id}
        candidate={candidate}
        documentImport={documentImport}
        active={candidate.id === activeCandidateId}
        activeTab={activeTab}
        candidateGrouping={candidateGrouping}
        snapshotReadOnly={snapshotReadOnly}
        busy={busy}
        lang={lang}
        tx={tx}
        sourceCountry={sourceCountry}
        medicationDisposition={medicationDispositionFor(candidate)}
        selectionBlocked={selectionBlocked || labMatches.get(candidate.id)?.status === "known"}
        labMatch={labMatches.get(candidate.id) ?? null}
        seriesOptions={seriesOptions}
        requiresExplicitSeries={seriesOptions.length > 1 || matchingBatchCount > 1}
        providers={providers}
        allDoctors={allDoctors}
        onActivate={() => {
          setActiveCandidateId(candidate.id);
          syncSourcePageForCandidate(candidate);
        }}
        onPatch={(patch) => {
          if (patch.selected && labMatches.get(candidate.id)?.status === "different") {
            setAcceptedLabConflicts((current) => new Set(current).add(`${documentImport.id}:${candidate.id}`));
          }
          patchCandidate(candidate.id, patch);
        }}
        onSetMedicationDecision={(decision) => setMedicationDecision(candidate.id, decision)}
        onSourceCountryChange={updateSourceCountry}
        onRescan={() => void rescan()}
        onMove={(direction) =>
          setCandidates((current) => moveCandidate(current, candidate.id, direction))
        }
        onRemove={() => removeCandidate(candidate)}
        labFillCounts={{
          measured_on: labFillTargets(candidates, candidate.id, "measured_on").size,
          laboratory_name: labFillTargets(candidates, candidate.id, "laboratory_name").size,
        }}
        onFillLabField={(field) =>
          setCandidates((current) => fillLabField(current, candidate.id, field))
        }
      />
    );
  }

  const reviewReady = documentImport?.status === "review_required";
  const applyingReady = documentImport?.status === "applying";
  const importKeepsRunningOnServer = Boolean(
    documentImport &&
      ["queued", "processing", "applying", "applied", "failed", "abandoned"].includes(
        documentImport.status,
      ),
  );
  const snapshotReady = reviewReady || applyingReady || documentImport?.status === "applied";
  const snapshotReadOnly = applyingReady || documentImport?.status === "applied";
  const identityImportBlocked = requiresCurrentIdentityDecision
    && (
      subjectCheck.status === "hard_mismatch"
      || (
        clinicalDocumentIdentityNeedsExplicitConfirmation(subjectCheck.status)
        && !patientIdentityConfirmed
      )
    );

  const showFooter = reviewReady || applyingReady || documentImport?.status === "applied";

  return (
    <PatientSheetScaffold
      icon={FileInput}
      open={open}
      onOpenChange={handleOpenChange}
      dirty={importKeepsRunningOnServer ? false : undefined}
      maxWidthClassName="overflow-hidden sm:!top-1 sm:!bottom-1 sm:!right-1 sm:!w-[calc(100vw-8px)] sm:!max-w-[calc(100vw-8px)] sm:!rounded-2xl"
      title={tx("Конструктор импорта медицинского документа", "Assistent für den Import medizinischer Dokumente")}
      description={tx(
        "Проверяйте предложения системы рядом с оригиналом.",
        "Systemvorschläge direkt neben dem Original prüfen.",
      )}
      headerClassName="border-b border-border/70 bg-muted/20 px-5 py-3"
      bodyClassName="!space-y-0 !overflow-hidden !bg-card !p-0"
      bodyWrapperClassName="h-full min-h-0"
      footer={
        showFooter ? (
          <ImportSheetFooter
            documentImport={documentImport}
            reviewReady={reviewReady}
            applyingReady={applyingReady}
            identityImportBlocked={identityImportBlocked}
            subjectCheck={subjectCheck}
            medicationReview={medicationReview}
            medicationSelectedCount={medicationSelectedCount}
            blockedSelectedCount={blockedSelected.length}
            selectedCount={selected.length}
            busy={busy}
            tx={tx}
            onClose={() => handleOpenChange(false)}
            onApply={() => void apply()}
            onReturnToHistory={returnToHistory}
          />
        ) : undefined
      }
    >
      <div
        data-clinical-import-workspace
        className="flex h-full min-h-0 flex-col bg-card"
      >
        <ImportSheetTopBar
          snapshotReady={snapshotReady}
          documentImport={documentImport}
          activeTab={activeTab}
          candidatesCount={candidates.length}
          busy={busy}
          lang={lang}
          tx={tx}
          newCount={newCount}
          onTabChange={(nextTab) => {
            setActiveTab(nextTab);
            if (nextTab === "source") setActiveCandidateId(null);
          }}
          onReturnToHistory={returnToHistory}
          onRescan={() => void rescan()}
        />

        <div className="grid min-h-0 flex-1 grid-cols-1 bg-card lg:grid-cols-[minmax(520px,58fr)_minmax(400px,42fr)] xl:grid-cols-[minmax(680px,62fr)_minmax(420px,38fr)]">
          <section className="flex min-h-0 flex-col bg-card">
            {!documentImport ? (
              <ImportUploadHistoryView
                lang={lang}
                tx={tx}
                file={file}
                fileRef={fileRef}
                busy={busy}
                importRefused={importRefused}
                imports={imports}
                historyLoading={historyLoading}
                historyError={historyError}
                historyBusyId={historyBusyId}
                deleteBusy={deleteBusy}
                onFileSelected={handleFileSelected}
                onStartImport={() => void startImport()}
                onRefreshHistory={() => void refreshHistory()}
                onOpenImportSnapshot={(item) => void openImportSnapshot(item)}
                onRescanHistoryItem={(item) => void rescanHistoryItem(item)}
                onAbandonHistoryImport={(item) => void abandonHistoryImport(item)}
                onRequestDelete={setDeleteTarget}
              />
            ) : null}

            {documentImport && ["queued", "processing"].includes(documentImport.status) ? (
              <div
                role="status"
                aria-live="polite"
                className="flex min-h-0 flex-1 flex-col items-center justify-center gap-4 p-8 text-center"
              >
                <div className="relative flex size-16 items-center justify-center">
                  <FileText className="size-7 text-primary" />
                  <LoaderCircle className="absolute -right-1 -bottom-1 size-6 animate-spin rounded-full bg-background text-primary" />
                </div>
                <div>
                  <p className="font-semibold">{tx("Строим клинический черновик…", "Klinischen Entwurf erstellen…")}</p>
                  {clinicalImportWaitsTooLong(documentImport) ? (
                    <p className="mt-3 max-w-md rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900">
                      {tx(
                        "Распознавание до сих пор не началось: служба распознавания, похоже, недоступна. Документ уже сохранён в карточке. Окно можно закрыть и открыть черновик позже из истории; если так остаётся, сообщите администратору.",
                        "Die Erkennung hat noch nicht begonnen: Der Erkennungsdienst ist offenbar nicht erreichbar. Das Dokument ist bereits in der Akte gespeichert. Das Fenster kann geschlossen und der Entwurf später aus dem Verlauf geöffnet werden; bleibt es so, bitte die Administration informieren.",
                      )}
                    </p>
                  ) : null}
                </div>
              </div>
            ) : null}

            {documentImport?.status === "failed" ? (
              <div className="m-6 space-y-4 rounded-xl border border-destructive/30 bg-destructive/5 p-5">
                <div className="flex gap-3">
                  <AlertTriangle className="mt-0.5 size-5 text-destructive" />
                  <div>
                    <p className="font-medium">{tx("Распознавание не удалось", "Erkennung fehlgeschlagen")}</p>
                    <p className="mt-1 text-xs text-muted-foreground">{documentImport.error_message}</p>
                  </div>
                </div>
                <Button type="button" variant="outline" disabled={busy} onClick={() => void retry()}>
                  <RotateCcw className="size-4" />
                  {tx("Попробовать снова", "Erneut versuchen")}
                </Button>
              </div>
            ) : null}

            {snapshotReady && documentImport ? (
              <div className="min-h-0 flex-1 overflow-y-auto p-4 xl:p-5">
                <ImportReviewBanners
                  documentImport={documentImport}
                  lang={lang}
                  tx={tx}
                  appliedNoticeRef={appliedNoticeRef}
                  medicationReviewTotal={medicationReview.total}
                  selectedCount={selected.length}
                  identityPanelStatus={identityPanelStatus}
                  identityPrepareMode={identityPrepareMode}
                  subjectCheck={subjectCheck}
                  extractedSubjectSummary={extractedSubjectSummary}
                  patientIdentitySummary={patientIdentitySummary}
                  patientIdentityConfirmed={patientIdentityConfirmed}
                  onPatientIdentityConfirmedChange={setPatientIdentityConfirmed}
                  hasCountryScopedCandidate={hasCountryScopedCandidate}
                  sourceCountry={sourceCountry}
                  snapshotReadOnly={snapshotReadOnly}
                  onSourceCountryChange={updateSourceCountry}
                  selectedSourcePage={selectedSourcePage}
                  activeTab={activeTab}
                  onExpandTranslation={() => setActiveTab("source")}
                />
                {activeTab === "source" ? (
                  <ImportSourceTextView
                    lang={lang}
                    tx={tx}
                    reviewReady={reviewReady}
                    sourcePages={sourcePages}
                    selectedSourcePage={selectedSourcePage}
                    pageSelection={pageSelection}
                    selectionToAppend={selectionToAppend}
                    constructorDraft={constructorDraft}
                    onSelectPage={(pageNumber) => {
                      setActiveCandidateId(null);
                      setSourcePageNumber(pageNumber);
                    }}
                    onOpenConstructor={openConstructor}
                    onAppendSelection={appendSelectionToConstructor}
                    onSelectionChange={(selection) =>
                      setSourceSelection((current) =>
                        selection ?? (current.text ? { text: "", page: 0 } : current),
                      )
                    }
                  />
                ) : (
                  <ImportCandidatesView
                    lang={lang}
                    tx={tx}
                    activeTab={activeTab}
                    reviewReady={reviewReady}
                    candidateGrouping={candidateGrouping}
                    removedCandidatesCount={removedCandidates.length}
                    visibleCandidates={visibleCandidates}
                    existingItems={existingItems}
                    labMatches={labMatches}
                    onSelectNewLabResults={selectNewLabResults}
                    constructorDraft={constructorDraft}
                    onSetCandidateGrouping={setCandidateGrouping}
                    onOpenConstructor={openConstructor}
                    onRestoreRemovedCandidate={restoreRemovedCandidate}
                    renderConstructorForm={renderConstructorForm}
                    renderCandidateCard={renderCandidateCard}
                  />
                )}
              </div>
            ) : null}
          </section>

          <ImportPreviewAside
            reviewReady={reviewReady}
            showSourceConstructor={constructorDraft?.anchor === "source"}
            sourceConstructorNode={renderConstructorForm("source")}
            activeCandidate={activeCandidate}
            preview={preview}
            previewError={previewError}
            activePage={activePage}
            documentName={documentImport?.document_name}
            tx={tx}
          />
        </div>
      </div>
      {deleteTarget ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Удалить обработку?", "Verarbeitung löschen?")}
          message={tx(
            "Из истории этого пациента будет удалена только запись обработки. Исходный документ и уже добавленные медицинские данные сохранятся.",
            "Nur der Verarbeitungseintrag wird aus dem Verlauf dieses Patienten entfernt. Das Quelldokument und bereits übernommene medizinische Daten bleiben erhalten.",
          )}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={deleteBusy ? tx("Удаление…", "Löschen…") : tx("Удалить", "Löschen")}
          confirmDisabled={deleteBusy}
          destructive
          onCancel={() => {
            if (!deleteBusy) setDeleteTarget(null);
          }}
          onConfirm={() => void deleteHistoryImport()}
        />
      ) : null}
    </PatientSheetScaffold>
  );
}
