import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import {
  useDocumentDateReading,
  withReadFields,
} from "@/pages/documents/model/document-date-reading";
import { useLocation, useParams, useSearchParams } from "react-router-dom";
import {
  CircleCheck,
  CircleX,
  FileText,
  FileUp,
  FolderPlus,
  Inbox,
  Languages,
  ListFilter,
  ListTodo,
  RefreshCw,
} from "lucide-react";

import { splitTranslationTree } from "@/components/data-table/document-translation-tree";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { PageHeader, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { HeadingMarker, SectionHeading } from "@/components/ui/section-heading";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { recordLoadErrorText } from "@/lib/section-load-error";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import {
  documentPageActionClassName,
  documentSectionClassName,
} from "./appearance/document-tones";
import {
  fetchDocumentDetailBundle,
  fetchDocumentIntakeQueue,
  fetchDocumentListPage,
  fetchDocumentLookups,
  fetchDocumentUploadAccess,
} from "./data/document-api";
import { canManageTranslationGlossary } from "./data/translation-glossary-api";
import { runWithErrorHandling } from "./model/async-runner";
import {
  buildDocumentsPath,
  canAccessDocumentIntakeQueue,
  canManageDocuments,
  canRequestTranslations,
  canUpdateTranslations,
  canUploadDocuments,
  canViewDocumentShares,
  canViewDocuments,
  canViewTranslationQueue,
  intakeOpenAction,
  reviewEditForm,
} from "./model/document-model";
import {
  STAFF_DOCUMENT_REALTIME_EVENTS,
  buildDocumentsPageMetaText,
  buildDocumentsPageText,
  useDocumentPageLanguageHelpers,
} from "./model/document-page-helpers";
import { parseValidityFilter, validityRenewalKind } from "./model/document-validity";
import { parseSignatureStateFilter } from "./model/document-versions";
import { isOutdatedCurrentVersion, outdatedDocumentIds } from "./model/outdated-document-version";
import type {
  CategoryOption,
  DocumentItem,
  DocumentShare,
  DocumentTemplate,
  EditFormState,
  FiltersState,
  PatientOption,
  ProviderOption,
  StaffOption,
  TemplateTextBlock,
} from "./model/types";
import {
  useDocumentsDetailActions,
  type DeleteDocumentTarget,
} from "./model/use-documents-detail-actions";
import { useDocumentsSharing } from "./model/use-documents-sharing";
import { useDocumentsTemplateGeneration } from "./model/use-documents-template-generation";
import { useDocumentsTranslations } from "./model/use-documents-translations";
import { useDocumentsUploadAndIntake } from "./model/use-documents-upload-and-intake";
import { DocumentWorkspaceNav } from "./ui/document-workspace-nav";
import {
  useCanRenewOutdatedDocuments,
  useOutdatedDocumentRenewal,
} from "./ui/outdated-document-renewal";
import { DocumentsListSection } from "./ui/sections/documents-list-section";
import { Banner, DocumentSection } from "./ui/shared/document-page-primitives";
import { OutdatedSignatureDocuments } from "./ui/signature-status";

const LazyPatientDocumentsPage = lazy(() =>
  import("@/pages/patients/portal-documents-page").then((mod) => ({
    default: mod.PatientDocumentsPage,
  })),
);
const LazyDocumentIntakeQueueTable = lazy(
  () => import("./ui/sections/document-intake-queue-table"),
);
const LazyDocumentTranslationRequestsTable = lazy(
  () => import("./ui/sections/document-translation-requests-table"),
);
const LazyDocumentDetailWorkspace = lazy(
  () => import("./ui/sections/document-detail-workspace"),
);
const LazyGenerateDocumentDialog = lazy(
  () => import("./ui/sheets/generate-document-dialog"),
);
const LazyAssignPatientDialog = lazy(
  () => import("./ui/sheets/assign-patient-dialog"),
);
const LazyIntakeBatchUploadDialog = lazy(
  () => import("./ui/sheets/intake-batch-upload-dialog"),
);
const LazyUploadDocumentSheet = lazy(
  () => import("./ui/sheets/upload-document-sheet"),
);
const LazyTranslationRequestSheet = lazy(
  () => import("./ui/sheets/translation-request-sheet"),
);
const LazyShareDocumentSheet = lazy(
  () => import("./ui/sheets/share-document-sheet"),
);
const LazyEditDocumentMetadataDialog = lazy(
  () => import("./ui/sheets/edit-document-metadata-dialog"),
);
const LazyDeleteDocumentFileDialog = lazy(
  () => import("./ui/sheets/delete-document-file-dialog"),
);
const LazyDocumentPreviewDialog = lazy(
  () => import("./ui/sheets/document-preview-dialog"),
);
const LazyTemplateImportDialog = lazy(() =>
  import("./ui/template-import-dialog").then((mod) => ({
    default: mod.TemplateImportDialog,
  })),
);
const LazyDocumentTranslationDialog = lazy(() =>
  import("./ui/document-translation-dialog").then((mod) => ({
    default: mod.DocumentTranslationDialog,
  })),
);
const LazyQuickGlossaryEntryDialog = lazy(() =>
  import("./ui/quick-glossary-entry-dialog").then((mod) => ({
    default: mod.QuickGlossaryEntryDialog,
  })),
);

export function DocumentsPage() {
  const { user } = useAuth();
  const { documentId } = useParams<{ documentId?: string }>();
  const location = useLocation();
  const isIntakePath = location.pathname === "/documents/intake";
  const isTranslationRequestsPath =
    location.pathname === "/documents/translation-requests";

  if (user?.role === "patient") {
    return (
      <Suspense fallback={<TabLoader />}>
        <LazyPatientDocumentsPage />
      </Suspense>
    );
  }

  const readOnly =
    !hasCapability(user, "documents.upload") && !hasCapability(user, "documents.manage");

  return (
    <ReadOnlyScope active={readOnly}>
      <StaffDocumentsPage
        routeDocumentId={
          isIntakePath || isTranslationRequestsPath ? undefined : documentId
        }
        routeMode={
          isIntakePath
            ? "intake"
            : isTranslationRequestsPath
              ? "translation-requests"
              : "documents"
        }
      />
    </ReadOnlyScope>
  );
}

const EMPTY_DOCUMENTS: DocumentItem[] = [];
const EMPTY_SHARES: DocumentShare[] = [];
const EMPTY_STRING_IDS: string[] = [];

type StaffDocumentsPageProps = {
  routeDocumentId?: string;
  routeMode?: "documents" | "intake" | "translation-requests";
};

function StaffDocumentsPage({
  routeDocumentId,
  routeMode,
}: StaffDocumentsPageProps) {
  const resolvedRouteMode = routeMode ?? "documents";
  const { formatDate, formatDateTime } = useDocumentPageLanguageHelpers();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t.uiText]);
  const [searchParams, setSearchParams] = useSearchParams();
  const text = useMemo(() => buildDocumentsPageText(l), [l]);
  const metaText = useMemo(() => buildDocumentsPageMetaText(lang), [lang]);
  const documentsFailedLoadDocumentsText = t.documents_failed_load_documents;
  const documentsFailedLoadIntakeQueueText = t.documents_failed_load_intake_queue;
  const documentsFailedLoadDocumentText = t.documents_failed_load_document;
  const failedLoadDocumentsTextRef = useRef(documentsFailedLoadDocumentsText);
  const failedLoadIntakeQueueTextRef = useRef(documentsFailedLoadIntakeQueueText);
  const failedLoadDocumentTextRef = useRef(documentsFailedLoadDocumentText);
  useEffect(() => {
    failedLoadDocumentsTextRef.current = documentsFailedLoadDocumentsText;
    failedLoadIntakeQueueTextRef.current = documentsFailedLoadIntakeQueueText;
    failedLoadDocumentTextRef.current = documentsFailedLoadDocumentText;
  }, [
    documentsFailedLoadDocumentText,
    documentsFailedLoadDocumentsText,
    documentsFailedLoadIntakeQueueText,
  ]);

  const canView = canViewDocuments(user);
  const canManage = canManageDocuments(user);
  const uploadNeedsGrant = user?.role === "concierge" && canUploadDocuments(user);
  const [uploadGranted, setUploadGranted] = useState(false);
  const canUpload = canUploadDocuments(user) && (!uploadNeedsGrant || uploadGranted);
  const canImportTemplates = user?.role === "ceo";
  const canManageIntake = canAccessDocumentIntakeQueue(user);
  const canViewProviders = hasCapability(user, "providers.view");
  const canRequestTranslation = canRequestTranslations(user);
  const canUpdateTranslation = canUpdateTranslations(user);
  const canManageGlossary = canManageTranslationGlossary(user?.role);
  const canViewQueue = canViewTranslationQueue(user);
  const canViewShares = canViewDocumentShares(user);

  const [filters, setFilters] = useState<FiltersState>(() => ({
    search: searchParams.get("search") ?? "",
    patientId:
      searchParams.get("patient_id") ?? searchParams.get("patient") ?? "",
    orderId: searchParams.get("order_id") ?? searchParams.get("order") ?? "",
    appointmentId:
      searchParams.get("appointment_id") ??
      searchParams.get("appointment") ??
      "",
    status: searchParams.get("status") ?? "",
    visibility: searchParams.get("visibility") ?? "",
    art: searchParams.get("art") ?? "",
    category: searchParams.get("category") ?? "",
    dateFrom: searchParams.get("date_from") ?? "",
    dateTo: searchParams.get("date_to") ?? "",
    klinik: searchParams.get("klinik") ?? "",
    ursprung: searchParams.get("ursprung") ?? "",
    documentDirection: searchParams.get("document_direction") ?? "",
    documentVariant: searchParams.get("document_variant") ?? "",
    accessCategory: searchParams.get("access_category") ?? "",
    financialStatus: searchParams.get("financial_status") ?? "",
    validity: parseValidityFilter(searchParams.get("validity")),
    signatureState: parseSignatureStateFilter(searchParams.get("signature_state")),
    sort: searchParams.get("sort") === "document_date" ? "document_date" : "",
  }));
  const urlValidity = parseValidityFilter(searchParams.get("validity"));
  const effectiveFilters = useMemo<FiltersState>(
    () => (routeDocumentId ? filters : { ...filters, validity: urlValidity }),
    [filters, routeDocumentId, urlValidity],
  );
  const updateFilters = useCallback<Dispatch<SetStateAction<FiltersState>>>(
    (next) => {
      const resolved =
        typeof next === "function" ? next(effectiveFilters) : next;
      setFilters(resolved);
      if (!routeDocumentId && resolved.validity !== urlValidity) {
        setSearchParams(
          (current) => {
            const params = new URLSearchParams(current);
            if (resolved.validity) params.set("validity", resolved.validity);
            else params.delete("validity");
            return params;
          },
          { replace: true },
        );
      }
    },
    [effectiveFilters, routeDocumentId, setSearchParams, urlValidity],
  );

  const deferredSearch = useDeferredValue(effectiveFilters.search);
  const legacyQueryDocumentId = searchParams.get("document") ?? "";
  const isIntakeRoute = resolvedRouteMode === "intake";
  const isTranslationRequestsRoute = resolvedRouteMode === "translation-requests";
  const isRouteDetail = Boolean(routeDocumentId);
  const legacyEmbedDetailOnly = searchParams.get("embed") === "detail";
  const embedDetailOnly = isRouteDetail || legacyEmbedDetailOnly;

  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [documentsHaveMore, setDocumentsHaveMore] = useState(false);
  const documentsListedCount = useMemo(
    () => splitTranslationTree(documents).roots.length,
    [documents],
  );
  const [documentsMoreBusy, setDocumentsMoreBusy] = useState(false);
  const [intakeResult, setIntakeResult] = useState<{
    key: string;
    rows: DocumentItem[];
    error: string;
  } | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [version, setVersion] = useState(0);
  const quietReloadRef = useRef(false);

  const [patients, setPatients] = useState<PatientOption[]>([]);
  const [providers, setProviders] = useState<ProviderOption[]>([]);
  const [staff, setStaff] = useState<StaffOption[]>([]);
  const [categories, setCategories] = useState<CategoryOption[]>([]);
  const [arts, setArts] = useState<string[]>([]);
  const [templates, setTemplates] = useState<DocumentTemplate[]>([]);
  const [templateTextBlocks, setTemplateTextBlocks] = useState<TemplateTextBlock[]>([]);

  const [intakeSelectedId, setIntakeSelectedId] = useState("");
  const selectedId =
    routeDocumentId ??
    (legacyEmbedDetailOnly
      ? legacyQueryDocumentId
      : isIntakeRoute
        ? intakeSelectedId
        : "");
  const [selectedDocumentIds, setSelectedDocumentIds] = useState<string[]>([]);
  const visibleSelectedDocumentIds = useMemo(() => {
    if (selectedDocumentIds.length === 0) return EMPTY_STRING_IDS;
    const documentIdSet = new Set(documents.map((item) => item.id));
    return selectedDocumentIds.filter((id) => documentIdSet.has(id));
  }, [documents, selectedDocumentIds]);

  const [detailStateId, setDetailStateId] = useState("");
  const [detailSettledKey, setDetailSettledKey] = useState<string | null>(null);
  const [detailErrorState, setDetailErrorState] = useState<{
    key: string;
    message: string;
  } | null>(null);
  const [detailRecord, setDetailRecord] = useState<DocumentItem | null>(null);
  const [detailReloadNonce, setDetailReloadNonce] = useState(0);
  const [detailVersionsRecord, setDetailVersionsRecord] = useState<DocumentItem[]>([]);
  const [editFormRecord, setEditFormRecord] = useState<EditFormState | null>(null);
  const [sharesRecord, setSharesRecord] = useState<DocumentShare[]>([]);
  const activeDocumentDetailId = selectedId;

  const intakeRequestKey = canManageIntake ? `intake:${version}` : null;
  const intakeQueue = canManageIntake
    ? (intakeResult?.rows ?? EMPTY_DOCUMENTS)
    : EMPTY_DOCUMENTS;
  const intakeBusy = Boolean(
    intakeRequestKey && intakeResult?.key !== intakeRequestKey,
  );
  const intakeError =
    canManageIntake && intakeResult?.key === intakeRequestKey
      ? intakeResult.error
      : "";

  const hasActiveDetail = Boolean(canView && activeDocumentDetailId);
  const detailRequestKey = hasActiveDetail
    ? `${activeDocumentDetailId}:${canViewShares ? 1 : 0}:${detailReloadNonce}`
    : null;
  const detail =
    hasActiveDetail && detailStateId === activeDocumentDetailId
      ? detailRecord
      : null;
  const detailVersions =
    hasActiveDetail && detailStateId === activeDocumentDetailId
      ? detailVersionsRecord
      : EMPTY_DOCUMENTS;
  const editForm =
    hasActiveDetail && detailStateId === activeDocumentDetailId
      ? editFormRecord
      : null;
  const shares =
    hasActiveDetail && detailStateId === activeDocumentDetailId
      ? sharesRecord
      : EMPTY_SHARES;
  const detailBusy = Boolean(
    detailRequestKey && detailSettledKey !== detailRequestKey,
  );
  const detailError =
    detailRequestKey && detailErrorState?.key === detailRequestKey
      ? detailErrorState.message
      : "";

  const [templateOpen, setTemplateOpen] = useState(false);
  const [uploadOpen, setUploadOpen] = useState(false);
  const [intakeUploadOpen, setIntakeUploadOpen] = useState(false);
  const [translationRequestOpen, setTranslationRequestOpen] = useState(false);
  const [metadataEditOpen, setMetadataEditOpen] = useState(false);
  const [shareCreateOpen, setShareCreateOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<DeleteDocumentTarget | null>(null);

  const canReviewSelectedDocument = Boolean(
    !canManage &&
      canManageIntake &&
      detail &&
      detail.ursprung === "interpreter_upload" &&
      detail.status === "draft",
  );

  function refresh() {
    startTransition(() => setVersion((current) => current + 1));
  }

  function reloadQuietly() {
    quietReloadRef.current = true;
    refresh();
  }

  function refreshWithDetail() {
    reloadQuietly();
    setDetailReloadNonce((value) => value + 1);
  }

  function closeDocumentOverlayLayers() {
    setTemplateOpen(false);
    setUploadOpen(false);
    setIntakeUploadOpen(false);
    setTranslationRequestOpen(false);
    setMetadataEditOpen(false);
    setShareCreateOpen(false);
    setDeleteOpen(false);
    setDeleteTarget(null);
    setIntakeSelectedId("");
  }

  function openDocument(id: string) {
    closeDocumentOverlayLayers();
    const next = new URLSearchParams(searchParams);
    next.delete("document");
    next.delete("embed");
    if (
      isTranslationRequestsRoute ||
      searchParams.get("from") === "translation-requests"
    ) {
      next.set("from", "translation-requests");
    } else if (isIntakeRoute || searchParams.get("from") === "intake") {
      next.set("from", "intake");
    } else {
      next.delete("from");
    }
    const search = next.toString();
    staffGo(`/documents/${id}${search ? `?${search}` : ""}`);
  }

  const translations = useDocumentsTranslations({
    detail,
    canViewQueue,
    canUpdateTranslation,
    version,
    translationRequestOpen,
    setTranslationRequestOpen,
    setVersion,
    setNotice,
    t,
  });

  const detailActions = useDocumentsDetailActions({
    activeDocumentDetailId,
    detail,
    setDetail: setDetailRecord,
    setDetailVersions: setDetailVersionsRecord,
    editForm,
    setEditForm: setEditFormRecord,
    setShares: setSharesRecord,
    setTextExtraction: translations.setTextExtraction,
    setTranslationDialog: translations.setTranslationDialog,
    metadataEditOpen,
    setMetadataEditOpen,
    setDeleteOpen,
    deleteTarget,
    setDeleteTarget,
    setSelectedId: setIntakeSelectedId,
    documents,
    categories,
    canManage,
    canUpdateTranslation,
    canReviewSelectedDocument,
    setError,
    setNotice,
    setVersion,
    refresh,
    staffGo,
    lang,
    t,
    metaText,
  });

  const templateGen = useDocumentsTemplateGeneration({
    searchParams,
    canManage,
    detail,
    templates,
    templateTextBlocks,
    patients,
    templateOpen,
    setTemplateOpen,
    textExtraction: translations.textExtraction,
    setTextExtraction: translations.setTextExtraction,
    setTextExtractionBusy: translations.setTextExtractionBusy,
    setTextExtractionError: translations.setTextExtractionError,
    replaceDocumentPreview: detailActions.replaceDocumentPreview,
    setNotice,
    refresh,
    openDocument,
    formatDate,
    lang,
    t,
    l,
    metaText,
  });

  const uploadIntake = useDocumentsUploadAndIntake({
    searchParams,
    canManage,
    userRole: user?.role,
    categories,
    patients,
    documents,
    selectedDocumentIds: visibleSelectedDocumentIds,
    setSelectedDocumentIds,
    uploadOpen,
    setUploadOpen,
    intakeUploadOpen,
    setNotice,
    setError,
    refresh,
    openDocument,
    lang,
    t,
    metaText,
  });

  const sharing = useDocumentsSharing({
    detail,
    documents,
    intakeQueue,
    selectedDocumentIds: visibleSelectedDocumentIds,
    providers,
    staff,
    canManage,
    shares,
    setShares: setSharesRecord,
    setShareCreateOpen,
    setDetail: setDetailRecord,
    setEditForm: setEditFormRecord,
    setNotice,
    refresh,
    lang,
    t,
  });

  const translationSettersRef = useRef({
    setTranslationRequests: translations.setTranslationRequests,
    setTranslationDrafts: translations.setTranslationDrafts,
    setTextExtraction: translations.setTextExtraction,
    setTranslationError: translations.setTranslationError,
    setTextExtractionError: translations.setTextExtractionError,
  });
  useEffect(() => {
    translationSettersRef.current = {
      setTranslationRequests: translations.setTranslationRequests,
      setTranslationDrafts: translations.setTranslationDrafts,
      setTextExtraction: translations.setTextExtraction,
      setTranslationError: translations.setTranslationError,
      setTextExtractionError: translations.setTextExtractionError,
    };
  }, [
    translations.setTextExtraction,
    translations.setTextExtractionError,
    translations.setTranslationDrafts,
    translations.setTranslationError,
    translations.setTranslationRequests,
  ]);

  useDebouncedRealtimeSubscription(
    STAFF_DOCUMENT_REALTIME_EVENTS,
    (_event, events) => {
      if (!canView) return;
      clearApiCache("/documents");
      clearApiCache("/documents/intake-queue");
      clearApiCache("/documents/translation-requests");
      clearApiCache("/documents/translation-requests?status=pending,in_progress");
      for (const event of events) {
        if (event.entity_type === "document") {
          clearApiCache(`/documents/${event.entity_id}`);
        }
      }
      quietReloadRef.current = true;
      startTransition(() => setVersion((current) => current + 1));
    },
    250,
  );

  const canRenewOutdated = useCanRenewOutdatedDocuments() && canManage;
  const pageOutdatedIds = useMemo(
    () => outdatedDocumentIds(detail ? [...documents, detail] : documents),
    [detail, documents],
  );
  const detailOutdated = Boolean(detail && isOutdatedCurrentVersion(detail));
  const detailValidityRenewal = detail ? validityRenewalKind(detail) : null;
  const outdatedRenewal = useOutdatedDocumentRenewal({
    onRenewed: (created) => {
      refresh();
      if (detail?.id !== created.id) openDocument(created.id);
      else setDetailReloadNonce((value) => value + 1);
    },
    onNeedsForm: (previousId) => {
      const target = detail?.id === previousId ? detail : null;
      if (target) void templateGen.openReplacementTemplate(target);
      else openDocument(previousId);
    },
  });

  useEffect(() => {
    if (routeDocumentId || legacyEmbedDetailOnly || !legacyQueryDocumentId) {
      return;
    }

    const next = new URLSearchParams(searchParams);
    next.delete("document");
    next.delete("embed");
    const search = next.toString();
    staffGo(`/documents/${legacyQueryDocumentId}${search ? `?${search}` : ""}`);
  }, [
    legacyEmbedDetailOnly,
    legacyQueryDocumentId,
    routeDocumentId,
    searchParams,
    staffGo,
  ]);

  const documentsPath = useMemo(
    () => buildDocumentsPath({ ...effectiveFilters, search: deferredSearch }),
    [deferredSearch, effectiveFilters],
  );

  useEffect(() => {
    if (!uploadNeedsGrant) return;
    const controller = new AbortController();
    let active = true;
    fetchDocumentUploadAccess(controller.signal)
      .then((access) => {
        if (active) setUploadGranted(access.can_upload === true);
      })
      .catch(() => {
        if (active && !controller.signal.aborted) setUploadGranted(false);
      });
    return () => {
      active = false;
      controller.abort();
    };
  }, [uploadNeedsGrant]);

  useEffect(() => {
    if (!canView) return;
    let active = true;
    async function loadLookups() {
      const lookups = await fetchDocumentLookups(canManage, canViewProviders);
      if (!active) return;
      startTransition(() => {
        setPatients(lookups.patients);
        setProviders(lookups.providers);
        setStaff(lookups.staff);
        setCategories(lookups.categories);
        setArts(lookups.arts);
        setTemplates(lookups.templates);
        setTemplateTextBlocks(lookups.textBlocks);
      });
    }
    void loadLookups();
    return () => {
      active = false;
    };
  }, [canManage, canView, canViewProviders]);

  function reloadTemplateCatalog() {
    clearApiCache("/documents/templates");
    void fetchDocumentLookups(canManage, canViewProviders)
      .then((lookups) => setTemplates(lookups.templates))
      .catch(() => undefined);
  }

  useEffect(() => {
    if (!canView) return;
    const controller = new AbortController();
    let active = true;
    const quiet = quietReloadRef.current;
    quietReloadRef.current = false;
    async function loadDocuments() {
      if (!quiet) setBusy(true);
      setError("");
      await runWithErrorHandling(
        async () => {
          const page = await fetchDocumentListPage(
            documentsPath,
            0,
            controller.signal,
          );
          if (!active) return;
          startTransition(() => {
            setDocuments(page.items);
            setDocumentsHaveMore(page.has_more);
          });
        },
        (nextError) => {
          if (!active || controller.signal.aborted) return;
          setDocuments([]);
          setDocumentsHaveMore(false);
          setError(
            nextError instanceof Error
              ? nextError.message
              : failedLoadDocumentsTextRef.current,
          );
        },
        () => {
          if (active) setBusy(false);
        },
      );
    }
    void loadDocuments();
    return () => {
      active = false;
      controller.abort();
    };
  }, [canView, documentsPath, version]);

  async function loadMoreDocuments() {
    if (documentsMoreBusy) return;
    setDocumentsMoreBusy(true);
    await runWithErrorHandling(
      async () => {
        const page = await fetchDocumentListPage(documentsPath, documents.length);
        setDocuments((current) => {
          const known = new Set(current.map((document) => document.id));
          return [
            ...current,
            ...page.items.filter((document) => !known.has(document.id)),
          ];
        });
        setDocumentsHaveMore(page.has_more);
      },
      (nextError) => {
        setError(
          nextError instanceof Error
            ? nextError.message
            : documentsFailedLoadDocumentsText,
        );
      },
      () => {
        setDocumentsMoreBusy(false);
      },
    );
  }

  useEffect(() => {
    if (!intakeRequestKey) return;
    const requestKey = intakeRequestKey;
    const controller = new AbortController();
    let active = true;
    async function loadIntakeQueue() {
      await runWithErrorHandling(
        async () => {
          const rows = await fetchDocumentIntakeQueue(controller.signal);
          if (!active) return;
          startTransition(() => {
            setIntakeResult({ key: requestKey, rows, error: "" });
          });
        },
        (nextError) => {
          if (!active || controller.signal.aborted) return;
          setIntakeResult({
            key: requestKey,
            rows: [],
            error:
              nextError instanceof Error
                ? nextError.message
                : failedLoadIntakeQueueTextRef.current,
          });
        },
      );
    }
    void loadIntakeQueue();
    return () => {
      active = false;
      controller.abort();
    };
  }, [intakeRequestKey]);

  useEffect(() => {
    if (!detailRequestKey) return;
    const requestKey = detailRequestKey;
    const documentIdToLoad = activeDocumentDetailId;
    const controller = new AbortController();
    let active = true;
    async function loadDetail() {
      await runWithErrorHandling(
        async () => {
          const {
            detail: documentResponse,
            shares: shareResponse,
            versions: versionResponse,
            translationRequests: translationResponse,
            textExtraction: extractionResponse,
          } = await fetchDocumentDetailBundle(
            documentIdToLoad,
            canViewShares,
            controller.signal,
          );
          if (!active) return;
          setDetailStateId(documentIdToLoad);
          setDetailRecord(documentResponse);
          setDetailVersionsRecord(versionResponse);
          translationSettersRef.current.setTranslationError("");
          translationSettersRef.current.setTextExtractionError("");
          translationSettersRef.current.setTranslationDrafts({});
          translationSettersRef.current.setTranslationRequests(translationResponse);
          translationSettersRef.current.setTextExtraction(extractionResponse);
          setEditFormRecord(reviewEditForm(documentResponse));
          setSharesRecord(shareResponse);
          setDetailErrorState(null);
          setDetailSettledKey(requestKey);
        },
        (nextError) => {
          if (!active || controller.signal.aborted) return;
          setDetailStateId(documentIdToLoad);
          setDetailRecord(null);
          setDetailVersionsRecord([]);
          translationSettersRef.current.setTranslationRequests([]);
          translationSettersRef.current.setTranslationDrafts({});
          translationSettersRef.current.setTextExtraction(null);
          setEditFormRecord(null);
          setSharesRecord([]);
          setDetailErrorState({
            key: requestKey,
            message:
              nextError instanceof ApiRequestError && nextError.status !== undefined
                ? recordLoadErrorText(nextError)
                : nextError instanceof Error
                  ? nextError.message
                  : failedLoadDocumentTextRef.current,
          });
          setDetailSettledKey(requestKey);
        },
      );
    }
    void loadDetail();
    return () => {
      active = false;
      controller.abort();
    };
  }, [activeDocumentDetailId, canViewShares, detailRequestKey]);

  useDocumentDateReading(detail, (fresh) => {
    if (!detail || detail.id !== fresh.id) return;
    const before = reviewEditForm(detail);
    setDetailRecord(fresh);
    setEditFormRecord((current) =>
      current ? withReadFields(current, before, reviewEditForm(fresh)) : current,
    );
    refresh();
  });

  function openIntakeDocument(id: string) {
    if (!canManage) {
      openDocument(id);
      return;
    }
    detailActions.setSaveError("");
    const action = intakeOpenAction(selectedId, detail?.id, id);
    if (action === "reset-form" && detail) {
      setEditFormRecord(reviewEditForm(detail));
    } else if (action === "reload") {
      setDetailReloadNonce((value) => value + 1);
    } else {
      setIntakeSelectedId(id);
    }
    setMetadataEditOpen(true);
  }

  function toggleDocumentSelection(id: string, checked: boolean) {
    setSelectedDocumentIds((current) => {
      if (checked) {
        return current.includes(id) ? current : [...current, id];
      }
      return current.filter((value) => value !== id);
    });
  }

  if (!canView) {
    return (
      <div className="rounded-xl border border-border/50 bg-card p-8">
        <h1 className="text-2xl font-semibold tracking-tight text-foreground">
          {text.noAccessTitle}
        </h1>
        <p className="mt-3 text-sm text-muted-foreground">
          {text.noAccessText}
        </p>
      </div>
    );
  }

  return (
    <OutdatedSignatureDocuments.Provider value={pageOutdatedIds}>
      <div className="space-y-4">
        {canRenewOutdated ? outdatedRenewal.dialog : null}
        <DocumentWorkspaceNav
          showTranslationQueue={canViewQueue}
          showIntakeQueue={canManageIntake}
        />
        {!embedDetailOnly ? (
          <>
            <PageHeader
              title={
                <SectionHeading
                  icon={
                    isTranslationRequestsRoute
                      ? Languages
                      : isIntakeRoute
                        ? Inbox
                        : FileText
                  }
                >
                  {isTranslationRequestsRoute
                    ? t.documents_translation_requests
                    : isIntakeRoute
                      ? t.documents_intake_queue
                      : t.documents_title}
                </SectionHeading>
              }
              actions={
                <>
                  <Button
                    variant="outline"
                    size="sm"
                    className={documentPageActionClassName}
                    onClick={refresh}
                  >
                    <RefreshCw className="size-3.5" />
                    {t.documents_refresh}
                  </Button>
                  {canManage ? (
                    <Button
                      variant="outline"
                      size="sm"
                      className={documentPageActionClassName}
                      onClick={() => {
                        templateGen.setGenerateForm((current) => ({
                          ...current,
                          replaceDocumentId: "",
                          manualText: "",
                          manualTextDirty: false,
                        }));
                        setTemplateOpen(true);
                      }}
                    >
                      <FileText className="size-3.5" />
                      {t.documents_generate_from_template}
                    </Button>
                  ) : null}
                  {canImportTemplates ? (
                    <Button
                      variant="outline"
                      size="sm"
                      className={documentPageActionClassName}
                      onClick={() => templateGen.setTemplateImportOpen(true)}
                    >
                      <FileUp className="size-3.5" />
                      {lang === "ru" ? "Импорт шаблона" : "Vorlage importieren"}
                    </Button>
                  ) : null}
                  {canUpload ? (
                    <Button
                      size="sm"
                      className={documentPageActionClassName}
                      onClick={() => {
                        if (isIntakeRoute && canManage) {
                          uploadIntake.setIntakeUploadItems([]);
                          uploadIntake.setIntakeUploadError("");
                          setIntakeUploadOpen(true);
                          return;
                        }
                        uploadIntake.setUploadForm((current) => ({
                          ...current,
                          replacesDocumentId: "",
                          replacesDocumentName: "",
                        }));
                        setUploadOpen(true);
                      }}
                    >
                      <FolderPlus className="size-3.5" />
                      {t.documents_upload}
                    </Button>
                  ) : null}
                </>
              }
            />
            {error ? <Banner tone="error">{error}</Banner> : null}
            {notice ? <Banner tone="success">{notice}</Banner> : null}

            {isIntakeRoute && !canManageIntake ? (
              <Banner tone="warning">{l("documents_intake")}</Banner>
            ) : null}

            {isIntakeRoute && canManageIntake ? (
              <DocumentSection className={documentSectionClassName}>
                {intakeError ? <Banner tone="error">{intakeError}</Banner> : null}
                <Suspense fallback={<TabLoader />}>
                  <LazyDocumentIntakeQueueTable
                    actionId={uploadIntake.intakeActionId}
                    canDelete={canManage}
                    emptyText={t.documents_no_intake_pending}
                    l={l}
                    loading={intakeBusy}
                    onApplySuggestion={uploadIntake.handleApplyClassificationSuggestion}
                    onDeleteDocument={(item) =>
                      detailActions.requestDocumentDeletion(item, true)
                    }
                    onOpenDocument={openIntakeDocument}
                    onPreviewDocument={(id, title) =>
                      void detailActions.handleGridDocumentPreview(id, title)
                    }
                    rows={intakeQueue}
                    selectedId={selectedId}
                    t={t}
                    text={text}
                  />
                </Suspense>
              </DocumentSection>
            ) : null}

            {isTranslationRequestsRoute && canViewQueue ? (
              <DocumentSection className={documentSectionClassName}>
                {translations.translationQueueError ? (
                  <Banner tone="error">{translations.translationQueueError}</Banner>
                ) : null}
                <div
                  role="group"
                  aria-label={t.users_status}
                  className="grid grid-cols-2 gap-1 rounded-xl border border-border/60 bg-card p-1.5 sm:flex sm:w-fit sm:max-w-full sm:flex-wrap"
                >
                  {(
                    [
                      ["open", t.documents_translation_queue_open, ListTodo],
                      ["completed", t.documents_translation_completed, CircleCheck],
                      ["cancelled", t.documents_translation_cancelled, CircleX],
                      ["all", t.documents_translation_queue_all, ListFilter],
                    ] as const
                  ).map(([status, label, Icon]) => (
                    <Button
                      key={status}
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="min-h-9 rounded-lg sm:min-h-8"
                      data-workspace-tab
                      data-readonly="exempt"
                      aria-pressed={translations.translationQueueStatus === status}
                      onClick={() => translations.setTranslationQueueStatus(status)}
                    >
                      <Icon aria-hidden="true" />
                      {label}
                      {translations.translationQueueStatus === status && (
                        <HeadingMarker />
                      )}
                    </Button>
                  ))}
                </div>
                <Suspense fallback={<TabLoader />}>
                  <LazyDocumentTranslationRequestsTable
                    canUpdateTranslation={canUpdateTranslation}
                    canTakeOverAssigned={user?.role !== "interpreter"}
                    currentUserId={user?.id ?? null}
                    distributionStaff={
                      user?.role === "teamlead_interpreter" ? staff : undefined
                    }
                    emptyText={
                      translations.translationQueueStatus === "open"
                        ? t.documents_translation_queue_empty
                        : t.common_no_results
                    }
                    l={l}
                    loading={translations.translationQueueBusy}
                    onOpenDocument={openDocument}
                    onPreviewDocument={(id, title) =>
                      void detailActions.handleGridDocumentPreview(id, title)
                    }
                    onUpdateRequest={
                      translations.handleUpdateQueuedTranslationRequest
                    }
                    rows={translations.translationQueue}
                    t={t}
                  />
                </Suspense>
              </DocumentSection>
            ) : null}

            {!isIntakeRoute && !isTranslationRequestsRoute ? (
              <DocumentsListSection
                filters={effectiveFilters}
                setFilters={updateFilters}
                patients={patients}
                categories={categories}
                arts={arts}
                documents={documents}
                documentsPath={documentsPath}
                documentsHaveMore={documentsHaveMore}
                documentsListedCount={documentsListedCount}
                documentsMoreBusy={documentsMoreBusy}
                busy={busy}
                canManage={canManage}
                canUpdateTranslation={canUpdateTranslation}
                userRole={user?.role}
                selectedDocumentIds={visibleSelectedDocumentIds}
                setSelectedDocumentIds={setSelectedDocumentIds}
                selectedId={selectedId}
                onToggleSelection={toggleDocumentSelection}
                onOpenDocument={openDocument}
                onPreviewDocument={(id, title) =>
                  void detailActions.handleGridDocumentPreview(id, title)
                }
                onTranslateDocument={translations.setTranslationDialog}
                onSigned={reloadQuietly}
                onRefresh={refresh}
                onOpenAssignPatient={() => {
                  uploadIntake.setAssignPatientError("");
                  uploadIntake.setAssignPatientOpen(true);
                }}
                onLoadMore={() => void loadMoreDocuments()}
                formatDateTime={formatDateTime}
                lang={lang}
                t={t}
                l={l}
                text={text}
                metaText={metaText}
              />
            ) : null}
          </>
        ) : null}

        {templateOpen ? (
          <Suspense fallback={null}>
            <LazyGenerateDocumentDialog
              open={templateOpen}
              onOpenChange={setTemplateOpen}
              onSubmit={templateGen.handleGenerateDocument}
              generateForm={templateGen.generateForm}
              setGenerateForm={templateGen.setGenerateForm}
              generateBusy={templateGen.generateBusy}
              generateError={templateGen.generateError}
              setGenerateError={templateGen.setGenerateError}
              detail={detail}
              templates={templates}
              selectedTemplate={templateGen.selectedTemplate}
              selectedTemplateUsesDesignedRenderer={
                templateGen.selectedTemplateUsesDesignedRenderer
              }
              selectedTemplateIsFreeText={templateGen.selectedTemplateIsFreeText}
              selectedTemplateBindingFields={
                templateGen.selectedTemplateBindingFields
              }
              selectedTemplateNeedsFrameworkContract={
                templateGen.selectedTemplateNeedsFrameworkContract
              }
              selectedTemplateRequiresOrder={
                templateGen.selectedTemplateRequiresOrder
              }
              selectedTemplateSupportsOrder={
                templateGen.selectedTemplateSupportsOrder
              }
              selectedTemplateSupportsAppointment={
                templateGen.selectedTemplateSupportsAppointment
              }
              orderContextRequiredMessage={templateGen.orderContextRequiredMessage}
              generateFrameworkContracts={templateGen.generateFrameworkContracts}
              selectedFrameworkContract={templateGen.selectedFrameworkContract}
              generateBlockedByMissingFrameworkContract={
                templateGen.generateBlockedByMissingFrameworkContract
              }
              generatePatientBirthDate={templateGen.generatePatientBirthDate}
              patients={patients}
              providers={providers}
              generateOrders={templateGen.generateOrders}
              generateAppointments={templateGen.generateAppointments}
              availableTemplateBlocks={templateGen.availableTemplateBlocks}
              displayedGeneratedManualText={
                templateGen.displayedGeneratedManualText
              }
              consentEditor={templateGen.consentEditor}
              applyGenerateTemplate={templateGen.applyGenerateTemplate}
              updateBindingField={templateGen.updateBindingField}
              onOpenContractsForPatient={(patientId) => {
                setTemplateOpen(false);
                staffGo(`/contracts?patient=${patientId}`);
              }}
              lang={lang}
              t={t}
              l={l}
              text={text}
              metaText={metaText}
            />
          </Suspense>
        ) : null}

        {canManage && uploadIntake.assignPatientOpen ? (
          <Suspense fallback={null}>
            <LazyAssignPatientDialog
              open={uploadIntake.assignPatientOpen}
              onOpenChange={(open) => {
                if (uploadIntake.assignPatientBusy) return;
                uploadIntake.setAssignPatientOpen(open);
                if (!open) uploadIntake.setAssignPatientError("");
              }}
              onSubmit={(event) =>
                void uploadIntake.handleAssignSelectedToPatient(event)
              }
              assignPatientId={uploadIntake.assignPatientId}
              onAssignPatientIdChange={uploadIntake.setAssignPatientId}
              assignPatientBusy={uploadIntake.assignPatientBusy}
              assignPatientError={uploadIntake.assignPatientError}
              selectedDocumentCount={visibleSelectedDocumentIds.length}
              patients={patients}
              lang={lang}
              t={t}
              text={text}
            />
          </Suspense>
        ) : null}

        {canManage && intakeUploadOpen ? (
          <Suspense fallback={null}>
            <LazyIntakeBatchUploadDialog
              open={intakeUploadOpen}
              onOpenChange={(open) => {
                if (uploadIntake.intakeUploadBusy) return;
                setIntakeUploadOpen(open);
                if (!open) uploadIntake.setIntakeUploadError("");
              }}
              onSubmit={uploadIntake.handleIntakeBatchUpload}
              intakeUploadBusy={uploadIntake.intakeUploadBusy}
              intakeUploadError={uploadIntake.intakeUploadError}
              intakeUploadItems={uploadIntake.intakeUploadItems}
              setIntakeUploadItems={uploadIntake.setIntakeUploadItems}
              onAddFiles={uploadIntake.addIntakeUploadFiles}
              scanBridgeReady={uploadIntake.scanBridgeReady}
              intakeScanBusy={uploadIntake.intakeScanBusy}
              onScan={() => void uploadIntake.handleIntakeScan()}
              t={t}
              metaText={metaText}
            />
          </Suspense>
        ) : null}

        {canImportTemplates && templateGen.templateImportOpen ? (
          <Suspense fallback={null}>
            <LazyTemplateImportDialog
              open={templateGen.templateImportOpen}
              onOpenChange={templateGen.setTemplateImportOpen}
              onCatalogChanged={reloadTemplateCatalog}
            />
          </Suspense>
        ) : null}

        {uploadOpen ? (
          <Suspense fallback={null}>
            <LazyUploadDocumentSheet
              open={uploadOpen}
              onOpenChange={setUploadOpen}
              onSubmit={uploadIntake.handleUpload}
              uploadForm={uploadIntake.uploadForm}
              setUploadForm={uploadIntake.setUploadForm}
              uploadBusy={uploadIntake.uploadBusy}
              uploadError={uploadIntake.uploadError}
              uploadDuplicates={uploadIntake.uploadDuplicates}
              uploadMedicalLocked={uploadIntake.uploadMedicalLocked}
              onFileChange={uploadIntake.handleUploadFileChange}
              canManage={canManage}
              userRole={user?.role}
              patients={patients}
              providers={providers}
              categories={categories}
              arts={arts}
              uploadOrders={uploadIntake.uploadOrders}
              uploadAppointments={uploadIntake.uploadAppointments}
              lang={lang}
              t={t}
              text={text}
              metaText={metaText}
            />
          </Suspense>
        ) : null}

        {translationRequestOpen ? (
          <Suspense fallback={null}>
            <LazyTranslationRequestSheet
              open={translationRequestOpen}
              onOpenChange={(open) => {
                setTranslationRequestOpen(open);
                if (!open) translations.setTranslationError("");
              }}
              onSubmit={translations.handleCreateTranslationRequest}
              translationForm={translations.translationForm}
              setTranslationForm={translations.setTranslationForm}
              translationBusy={translations.translationBusy}
              translationError={translations.translationError}
              lang={lang}
              t={t}
            />
          </Suspense>
        ) : null}

        {shareCreateOpen ? (
          <Suspense fallback={null}>
            <LazyShareDocumentSheet
              open={shareCreateOpen}
              onOpenChange={(open) => {
                setShareCreateOpen(open);
                if (!open) sharing.setShareError("");
              }}
              onSubmit={sharing.handleCreateShare}
              shareForm={sharing.shareForm}
              setShareForm={sharing.setShareForm}
              shareBusy={sharing.shareBusy}
              shareError={sharing.shareError}
              selectedDocumentCount={visibleSelectedDocumentIds.length}
              staff={staff}
              providers={providers}
              shareUserOptions={sharing.shareUserOptions}
              shareProviderOptions={sharing.shareProviderOptions}
              shareProviderContextIdSet={sharing.shareProviderContextIdSet}
              shareContextOrderId={sharing.shareContextOrderId}
              shareContextOrderLabel={sharing.shareContextOrderLabel}
              shareContextAppointmentId={sharing.shareContextAppointmentId}
              shareContextAppointmentLabel={sharing.shareContextAppointmentLabel}
              providerShareChannelOptions={sharing.providerShareChannelOptions}
              internalShareChannelOptions={sharing.internalShareChannelOptions}
              onOpenOrderServices={() => {
                setShareCreateOpen(false);
                staffGo(
                  `/orders/${sharing.shareContextOrderId}?section=services`,
                );
              }}
              onOpenAppointment={() => {
                setShareCreateOpen(false);
                staffGo(
                  `/appointments?appointment=${sharing.shareContextAppointmentId}&detailTab=overview`,
                );
              }}
              lang={lang}
              t={t}
            />
          </Suspense>
        ) : null}

        {canManage && editForm && metadataEditOpen ? (
          <Suspense fallback={null}>
            <LazyEditDocumentMetadataDialog
              open={metadataEditOpen}
              onOpenChange={setMetadataEditOpen}
              onSubmit={detailActions.handleSave}
              editForm={editForm}
              setEditForm={setEditFormRecord}
              detail={detail}
              textExtraction={translations.textExtraction}
              editMedicalLocked={detailActions.editMedicalLocked}
              saveBusy={detailActions.saveBusy}
              saveError={detailActions.saveError}
              deleteBusy={detailActions.deleteBusy}
              canManage={canManage}
              canUpdateTranslation={canUpdateTranslation}
              patients={patients}
              providers={providers}
              categories={categories}
              arts={arts}
              detailOrders={detailActions.detailOrders}
              detailAppointments={detailActions.detailAppointments}
              editPreview={detailActions.editPreview}
              editPreviewBusy={detailActions.editPreviewBusy}
              editPreviewError={detailActions.editPreviewError}
              onRequestDeletion={detailActions.requestDocumentDeletion}
              onOpenTranslationDialog={translations.setTranslationDialog}
              onRefresh={() => refresh()}
              onRefreshWithDetail={refreshWithDetail}
              lang={lang}
              t={t}
              l={l}
              text={text}
              metaText={metaText}
            />
          </Suspense>
        ) : null}

        {deleteOpen ? (
          <Suspense fallback={null}>
            <LazyDeleteDocumentFileDialog
              open={deleteOpen}
              onOpenChange={(open) => {
                setDeleteOpen(open);
                if (!open) {
                  detailActions.setDeleteError("");
                  detailActions.setDeleteReason("");
                  setDeleteTarget(null);
                }
              }}
              onConfirm={() => void detailActions.handleDeleteStoredFile()}
              targetName={deleteTarget?.name}
              deleteBusy={detailActions.deleteBusy}
              deleteError={detailActions.deleteError}
              deleteReason={detailActions.deleteReason}
              onDeleteReasonChange={detailActions.setDeleteReason}
              t={t}
            />
          </Suspense>
        ) : null}

        {detailActions.documentPreview ? (
          <Suspense fallback={null}>
            <LazyDocumentPreviewDialog
              documentPreview={detailActions.documentPreview}
              documentPreviewBusy={detailActions.documentPreviewBusy}
              canUpdateTranslation={canUpdateTranslation}
              documents={documents}
              onClose={() => detailActions.replaceDocumentPreview(null)}
              onRenderTranslationPdf={(id) =>
                void detailActions.handleRenderTranslationPdf(id)
              }
              onOpenTranslationDialog={translations.setTranslationDialog}
              onSignatureDone={reloadQuietly}
              lang={lang}
              t={t}
              l={l}
            />
          </Suspense>
        ) : null}

        {translations.translationDialog ? (
          <Suspense fallback={null}>
            <LazyDocumentTranslationDialog
              documentId={translations.translationDialog.id}
              title={translations.translationDialog.title}
              documentLanguage={translations.translationDialog.language}
              editing={translations.translationDialog.editing ?? null}
              open={Boolean(translations.translationDialog)}
              onOpenChange={(open) => {
                if (!open) translations.setTranslationDialog(null);
              }}
              onSaved={() => refresh()}
            />
          </Suspense>
        ) : null}

        {translations.quickGlossaryContext ? (
          <Suspense fallback={null}>
            <LazyQuickGlossaryEntryDialog
              open={Boolean(translations.quickGlossaryContext)}
              onOpenChange={(open) => {
                if (!open) translations.setQuickGlossaryContext(null);
              }}
              lang={lang}
              defaultSourceLanguage={
                translations.quickGlossaryContext.sourceLanguage
              }
              defaultTargetLanguage={
                translations.quickGlossaryContext.targetLanguage
              }
            />
          </Suspense>
        ) : null}

        {embedDetailOnly ? (
          <Suspense fallback={<TabLoader />}>
            <LazyDocumentDetailWorkspace
              embedDetailOnly={embedDetailOnly}
              activeDocumentDetailId={activeDocumentDetailId}
              detail={detail}
              detailBusy={detailBusy}
              detailError={detailError}
              documentsFailedLoadDocumentText={documentsFailedLoadDocumentText}
              detailVersions={detailVersions}
              textExtraction={translations.textExtraction}
              textExtractionBusy={translations.textExtractionBusy}
              textExtractionError={translations.textExtractionError}
              translationRequests={translations.translationRequests}
              translationDrafts={translations.translationDrafts}
              translationBusy={translations.translationBusy}
              translationError={translations.translationError}
              machineTranslationCapability={
                translations.machineTranslationCapability
              }
              shares={shares}
              shareError={sharing.shareError}
              activePortalShares={sharing.activePortalShares}
              confirmedPortalShares={sharing.confirmedPortalShares}
              hasActivePatientPortalUser={sharing.hasActivePatientPortalUser}
              selectedDocumentReleasable={sharing.selectedDocumentReleasable}
              selectedDocumentIsDraft={sharing.selectedDocumentIsDraft}
              canReleaseSelectedDocumentToPortal={
                sharing.canReleaseSelectedDocumentToPortal
              }
              portalBlockedByMissingActiveUser={
                sharing.portalBlockedByMissingActiveUser
              }
              portalBusy={sharing.portalBusy}
              canManage={canManage}
              canUpload={canUpload}
              canViewShares={canViewShares}
              canRequestTranslation={canRequestTranslation}
              canUpdateTranslation={canUpdateTranslation}
              canManageGlossary={canManageGlossary}
              canReviewSelectedDocument={canReviewSelectedDocument}
              canRenewOutdated={canRenewOutdated}
              detailOutdated={detailOutdated}
              detailValidityRenewal={detailValidityRenewal}
              outdatedRenewal={outdatedRenewal}
              currentDetailTemplate={templateGen.currentDetailTemplate}
              documentPreviewBusy={detailActions.documentPreviewBusy}
              documentPreviewError={detailActions.documentPreviewError}
              editForm={editForm}
              setEditForm={setEditFormRecord}
              editMedicalLocked={detailActions.editMedicalLocked}
              saveBusy={detailActions.saveBusy}
              saveError={detailActions.saveError}
              userId={user?.id}
              userRole={user?.role}
              categories={categories}
              arts={arts}
              staff={staff}
              onOpenTranslationDialog={translations.setTranslationDialog}
              onRefreshWithDetail={refreshWithDetail}
              onUploadNewVersion={uploadIntake.openUploadNewVersion}
              onOpenReplacementTemplate={(doc) =>
                void templateGen.openReplacementTemplate(doc)
              }
              onOpenPreview={() => void detailActions.handleOpenPreview()}
              onRequestDeletion={(doc) =>
                detailActions.requestDocumentDeletion(doc)
              }
              onOpenMetadataEdit={() => {
                detailActions.setSaveError("");
                setMetadataEditOpen(true);
              }}
              onOpenDocument={openDocument}
              onRunTextExtraction={() =>
                void translations.handleRunTextExtraction()
              }
              onOpenTranslationRequest={() => {
                translations.setTranslationError("");
                setTranslationRequestOpen(true);
              }}
              onUpdateTranslationRequest={
                translations.handleUpdateTranslationRequest
              }
              onUpdateTranslationDraft={translations.updateTranslationDraft}
              onUseExtractedTextForTranslation={
                translations.handleUseExtractedTextForTranslation
              }
              onMachineTranslationDraft={(requestId) =>
                void translations.handleMachineTranslationDraft(requestId)
              }
              onOpenQuickGlossary={translations.setQuickGlossaryContext}
              onSaveTranslationWorkspace={(requestId) =>
                void translations.handleSaveTranslationWorkspace(requestId)
              }
              onSaveReview={detailActions.handleSave}
              onReleaseToPortal={() => void sharing.handleReleaseToPortal()}
              onRevokePortalRelease={() =>
                void sharing.handleRevokePortalRelease()
              }
              onOpenShareCreate={() => {
                sharing.setShareError("");
                setShareCreateOpen(true);
              }}
              onConfirmShare={(shareId) =>
                void sharing.handleConfirmShare(shareId)
              }
              onRevokeShare={(shareId) => void sharing.handleRevokeShare(shareId)}
              lang={lang}
              t={t}
              l={l}
              text={text}
              metaText={metaText}
            />
          </Suspense>
        ) : null}
      </div>
    </OutdatedSignatureDocuments.Provider>
  );
}
