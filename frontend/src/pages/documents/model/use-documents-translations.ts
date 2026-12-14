import {
  startTransition,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { clearApiCache } from "@/lib/api";
import {
  createMachineTranslationDraft,
  createTranslationRequest,
  fetchMachineTranslationCapability,
  fetchTranslationRequestQueue,
  fetchTranslationRequests,
  runDocumentTextExtraction,
  updateTranslationRequest,
  type TranslationQueueStatusFilter,
} from "../data/document-api";
import { runWithErrorHandling } from "./async-runner";
import {
  formatTranslationStatusLabel,
  type DocumentsPageTranslations,
  type TranslationDialogTarget,
  type TranslationUpdateOptions,
} from "./document-page-helpers";
import {
  reconcileTranslationWorkspaceDraftAfterSave,
  translationWorkspaceDraftFromRequest,
} from "./translation-workspace";
import type {
  DocumentItem,
  DocumentTextExtraction,
  MachineTranslationCapability,
  TranslationRequest,
  TranslationWorkspaceDraft,
} from "./types";

const EMPTY_TRANSLATION_REQUESTS: TranslationRequest[] = [];

export type UseDocumentsTranslationsParams = {
  detail: DocumentItem | null;
  canViewQueue: boolean;
  canUpdateTranslation: boolean;
  version: number;
  translationRequestOpen: boolean;
  setTranslationRequestOpen: Dispatch<SetStateAction<boolean>>;
  setVersion: Dispatch<SetStateAction<number>>;
  setNotice: Dispatch<SetStateAction<string>>;
  t: DocumentsPageTranslations;
};

export function useDocumentsTranslations({
  detail,
  canViewQueue,
  canUpdateTranslation,
  version,
  setTranslationRequestOpen,
  setVersion,
  setNotice,
  t,
}: UseDocumentsTranslationsParams) {
  const [quickGlossaryContext, setQuickGlossaryContext] = useState<{
    sourceLanguage: string | null;
    targetLanguage: string | null;
  } | null>(null);
  const [translationRequests, setTranslationRequests] = useState<
    TranslationRequest[]
  >([]);
  const [translationQueueResult, setTranslationQueueResult] = useState<{
    key: string;
    rows: TranslationRequest[];
    error: string;
  } | null>(null);
  const [translationQueueMutating, setTranslationQueueMutating] =
    useState(false);
  const [translationQueueMutationError, setTranslationQueueMutationError] =
    useState("");
  const [translationQueueStatus, setTranslationQueueStatus] =
    useState<TranslationQueueStatusFilter>("open");
  const [translationDraftOverrides, setTranslationDraftOverrides] = useState<
    Record<string, TranslationWorkspaceDraft>
  >({});
  const translationDraftsRef = useRef<
    Record<string, TranslationWorkspaceDraft>
  >({});
  const [textExtraction, setTextExtraction] =
    useState<DocumentTextExtraction | null>(null);
  const [translationBusy, setTranslationBusy] = useState(false);
  const [translationError, setTranslationError] = useState("");
  const [machineTranslationCapability, setMachineTranslationCapability] =
    useState<MachineTranslationCapability | null>(null);
  const [translationDialog, setTranslationDialog] =
    useState<TranslationDialogTarget | null>(null);
  const [textExtractionBusy, setTextExtractionBusy] = useState(false);
  const [textExtractionError, setTextExtractionError] = useState("");
  const [translationForm, setTranslationForm] = useState({
    requestedLanguage: "de",
    note: "",
  });

  const failedLoadDocumentTextRef = useRef(t.documents_failed_load_document);
  useEffect(() => {
    failedLoadDocumentTextRef.current = t.documents_failed_load_document;
  }, [t.documents_failed_load_document]);

  const translationQueueRequestKey = canViewQueue
    ? `${translationQueueStatus}:${version}`
    : null;
  const translationQueue = canViewQueue
    ? (translationQueueResult?.rows ?? EMPTY_TRANSLATION_REQUESTS)
    : EMPTY_TRANSLATION_REQUESTS;
  const translationQueueBusy =
    translationQueueMutating ||
    Boolean(
      translationQueueRequestKey &&
        translationQueueResult?.key !== translationQueueRequestKey,
    );
  const translationQueueError = canViewQueue
    ? translationQueueMutationError ||
      (translationQueueResult?.key === translationQueueRequestKey
        ? translationQueueResult.error
        : "")
    : "";

  const translationDrafts = useMemo(() => {
    const next: Record<string, TranslationWorkspaceDraft> = {};
    for (const request of translationRequests) {
      next[request.id] =
        translationDraftOverrides[request.id] ??
        translationWorkspaceDraftFromRequest(request);
    }
    return next;
  }, [translationDraftOverrides, translationRequests]);

  useEffect(() => {
    translationDraftsRef.current = translationDrafts;
  }, [translationDrafts]);

  useEffect(() => {
    if (!canUpdateTranslation) return;
    let active = true;
    fetchMachineTranslationCapability()
      .then((capability) => {
        if (active) setMachineTranslationCapability(capability);
      })
      .catch(() => {
        if (active) setMachineTranslationCapability(null);
      });
    return () => {
      active = false;
    };
  }, [canUpdateTranslation]);

  useEffect(() => {
    if (!translationQueueRequestKey) return;
    const requestKey = translationQueueRequestKey;
    const controller = new AbortController();
    let active = true;
    async function loadTranslationQueue() {
      await runWithErrorHandling(
        async () => {
          const rows = await fetchTranslationRequestQueue(
            translationQueueStatus,
            controller.signal,
          );
          if (!active) return;
          startTransition(() => {
            setTranslationQueueMutationError("");
            setTranslationQueueResult({ key: requestKey, rows, error: "" });
          });
        },
        (nextError) => {
          if (!active || controller.signal.aborted) return;
          setTranslationQueueResult({
            key: requestKey,
            rows: [],
            error:
              nextError instanceof Error
                ? nextError.message
                : failedLoadDocumentTextRef.current,
          });
        },
      );
    }
    void loadTranslationQueue();
    return () => {
      active = false;
      controller.abort();
    };
  }, [translationQueueRequestKey, translationQueueStatus]);

  async function reloadTranslationRequests(documentId: string) {
    const rows = await fetchTranslationRequests(documentId);
    setTranslationRequests(rows);
  }

  function updateTranslationDraft(
    requestId: string,
    patch: Partial<TranslationWorkspaceDraft>,
  ) {
    const nextDraft: TranslationWorkspaceDraft = {
      assignedTo: translationDraftsRef.current[requestId]?.assignedTo ?? null,
      note: translationDraftsRef.current[requestId]?.note ?? "",
      sourceLanguage:
        translationDraftsRef.current[requestId]?.sourceLanguage ?? "",
      sourceText: translationDraftsRef.current[requestId]?.sourceText ?? "",
      translatedText:
        translationDraftsRef.current[requestId]?.translatedText ?? "",
      ...patch,
    };
    translationDraftsRef.current = {
      ...translationDraftsRef.current,
      [requestId]: nextDraft,
    };
    setTranslationDraftOverrides((current) => ({
      ...current,
      [requestId]: nextDraft,
    }));
  }

  async function handleCreateTranslationRequest(
    event: FormEvent<HTMLFormElement>,
  ) {
    event.preventDefault();
    if (!detail) return;
    setTranslationBusy(true);
    setTranslationError("");
    await runWithErrorHandling(
      async () => {
        await createTranslationRequest(detail.id, {
          requested_language: translationForm.requestedLanguage,
          note: translationForm.note.trim() || null,
        });
        await reloadTranslationRequests(detail.id);
        clearApiCache("/documents/translation-requests");
        clearApiCache(
          "/documents/translation-requests?status=pending,in_progress",
        );
        setVersion((current) => current + 1);
        setTranslationForm({ requestedLanguage: "de", note: "" });
        setTranslationRequestOpen(false);
        setNotice(t.documents_translation_created);
      },
      (nextError) => {
        setTranslationError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_create_translation,
        );
      },
      () => {
        setTranslationBusy(false);
      },
    );
  }

  async function handleRunTextExtraction() {
    if (!detail) return;
    setTextExtractionBusy(true);
    setTextExtractionError("");
    await runWithErrorHandling(
      async () => {
        const response = await runDocumentTextExtraction(detail.id);
        setTextExtraction(response);
        await reloadTranslationRequests(detail.id);
        setNotice(t.documents_extraction_updated);
      },
      (nextError) => {
        setTextExtractionError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_extract,
        );
      },
      () => {
        setTextExtractionBusy(false);
      },
    );
  }

  async function handleUpdateTranslationRequest(
    requestId: string,
    status: string,
    patch?: Partial<TranslationWorkspaceDraft>,
    successMessage?: string,
    options?: TranslationUpdateOptions,
  ) {
    if (!detail) return;
    setTranslationBusy(true);
    setTranslationError("");
    await runWithErrorHandling(
      async () => {
        const existingDraft = translationDraftsRef.current[requestId];
        const currentRequest = translationRequests.find(
          (request) => request.id === requestId,
        );
        const assignedToProvided =
          Boolean(options && "assignedTo" in options) ||
          Boolean(patch && "assignedTo" in patch);
        const assignedTo =
          options && "assignedTo" in options
            ? (options.assignedTo ?? null)
            : patch && "assignedTo" in patch
              ? (patch.assignedTo ?? null)
              : existingDraft?.assignedTo ?? currentRequest?.assigned_to ?? null;
        const draft: TranslationWorkspaceDraft = {
          assignedTo,
          note: patch?.note ?? existingDraft?.note ?? currentRequest?.note ?? "",
          sourceLanguage:
            patch?.sourceLanguage ??
            existingDraft?.sourceLanguage ??
            currentRequest?.source_language ??
            "",
          sourceText:
            patch?.sourceText ??
            existingDraft?.sourceText ??
            currentRequest?.source_text ??
            "",
          translatedText:
            patch?.translatedText ??
            existingDraft?.translatedText ??
            currentRequest?.translated_text ??
            "",
        };
        const shouldSendWorkspaceFields =
          options?.includeWorkspaceFields === true || status === "completed";
        const updatedRequest = await updateTranslationRequest(requestId, {
          status,
          ...(shouldSendWorkspaceFields
            ? {
                note: draft.note.trim() || null,
                source_language: draft.sourceLanguage || null,
                source_text: draft.sourceText.trim() || null,
                translated_text: draft.translatedText.trim() || null,
              }
            : {}),
          assigned_to: assignedToProvided ? draft.assignedTo : undefined,
          create_translated_document:
            options?.createTranslatedDocument || undefined,
          translated_document_auto_name:
            options?.translatedDocumentAutoName || undefined,
        });
        setTranslationRequests((current) => {
          const hasRequest = current.some(
            (request) => request.id === updatedRequest.id,
          );
          if (!hasRequest) {
            return [updatedRequest, ...current];
          }
          return current.map((request) =>
            request.id === updatedRequest.id ? updatedRequest : request,
          );
        });
        const serverDraft = translationWorkspaceDraftFromRequest(updatedRequest);
        const liveDraft = translationDraftsRef.current[updatedRequest.id];
        const nextDraft = reconcileTranslationWorkspaceDraftAfterSave({
          draftAtDispatch: draft,
          liveDraft,
          serverDraft,
          includeWorkspaceFields: shouldSendWorkspaceFields,
        });
        updateTranslationDraft(updatedRequest.id, nextDraft);
        clearApiCache("/documents/translation-requests");
        clearApiCache(
          "/documents/translation-requests?status=pending,in_progress",
        );
        setVersion((current) => current + 1);
        setNotice(
          successMessage ??
            t.documents_translation_marked.replace(
              "{status}",
              formatTranslationStatusLabel(status, t).toLowerCase(),
            ),
        );
      },
      (nextError) => {
        setTranslationError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_update_translation,
        );
      },
      () => {
        setTranslationBusy(false);
      },
    );
  }

  async function handleUpdateQueuedTranslationRequest(
    request: TranslationRequest,
    status: string,
    options?: TranslationUpdateOptions,
  ) {
    setTranslationQueueMutating(true);
    setTranslationQueueMutationError("");
    await runWithErrorHandling(
      async () => {
        await updateTranslationRequest(request.id, {
          status,
          assigned_to:
            options && "assignedTo" in options ? options.assignedTo : undefined,
          create_translated_document:
            options?.createTranslatedDocument || undefined,
          translated_document_auto_name:
            options?.translatedDocumentAutoName || undefined,
        });
        clearApiCache("/documents/translation-requests");
        clearApiCache(
          "/documents/translation-requests?status=pending,in_progress",
        );
        if (detail?.id === request.document_id) {
          await reloadTranslationRequests(detail.id);
        }
        setVersion((current) => current + 1);
        setNotice(
          t.documents_translation_marked.replace(
            "{status}",
            formatTranslationStatusLabel(status, t).toLowerCase(),
          ),
        );
      },
      (nextError) => {
        setTranslationQueueMutationError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_update_translation,
        );
      },
      () => {
        setTranslationQueueMutating(false);
      },
    );
  }

  async function handleSaveTranslationWorkspace(requestId: string) {
    const request = translationRequests.find((item) => item.id === requestId);
    if (!request) return;
    await handleUpdateTranslationRequest(
      requestId,
      request.status,
      undefined,
      t.documents_translation_workspace_saved,
      {
        includeWorkspaceFields: true,
        createTranslatedDocument:
          request.status === "completed" &&
          (request.request_source === "patient_portal" ||
            Boolean(request.translated_document_id)),
      },
    );
  }

  function handleUseExtractedTextForTranslation(requestId: string) {
    if (!textExtraction?.extracted_text) return;
    updateTranslationDraft(requestId, {
      sourceText: textExtraction.extracted_text,
    });
  }

  async function handleMachineTranslationDraft(requestId: string) {
    const draft = translationDraftsRef.current[requestId];
    const sourceText = draft?.sourceText.trim() ?? "";
    if (!sourceText) {
      setTranslationError(t.documents_machine_translation_source_required);
      return;
    }
    if (
      draft?.translatedText.trim() &&
      !window.confirm(t.documents_machine_translation_replace_confirm)
    ) {
      return;
    }
    setTranslationBusy(true);
    setTranslationError("");
    await runWithErrorHandling(
      async () => {
        const result = await createMachineTranslationDraft(requestId, {
          source_text: sourceText,
          source_language: draft?.sourceLanguage || null,
        });
        updateTranslationDraft(requestId, {
          translatedText: result.translated_text,
          ...(!draft?.sourceLanguage && result.detected_source_language
            ? { sourceLanguage: result.detected_source_language }
            : {}),
        });
        setNotice(t.documents_machine_translation_inserted);
      },
      (nextError) => {
        setTranslationError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_machine_translation_failed,
        );
      },
      () => {
        setTranslationBusy(false);
      },
    );
  }

  return {
    quickGlossaryContext,
    setQuickGlossaryContext,
    translationRequests,
    setTranslationRequests,
    translationQueue,
    translationQueueBusy,
    translationQueueError,
    translationQueueStatus,
    setTranslationQueueStatus,
    translationDrafts,
    setTranslationDrafts: setTranslationDraftOverrides,
    textExtraction,
    setTextExtraction,
    textExtractionBusy,
    setTextExtractionBusy,
    textExtractionError,
    setTextExtractionError,
    translationBusy,
    translationError,
    setTranslationError,
    machineTranslationCapability,
    translationDialog,
    setTranslationDialog,
    translationForm,
    setTranslationForm,
    updateTranslationDraft,
    handleCreateTranslationRequest,
    handleRunTextExtraction,
    handleUpdateTranslationRequest,
    handleUpdateQueuedTranslationRequest,
    handleSaveTranslationWorkspace,
    handleUseExtractedTextForTranslation,
    handleMachineTranslationDraft,
  };
}
