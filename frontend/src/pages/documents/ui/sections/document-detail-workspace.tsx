import {
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  Download,
  Eye,
  FileClock,
  FilePenLine,
  FileText,
  FileUp,
  History,
  Languages,
  ListChecks,
  LoaderCircle,
  RefreshCw,
  ScanText,
  Trash2,
} from "lucide-react";

import {
  PageHeader,
  StatusBadge,
  checkboxClass,
} from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Label } from "@/components/ui/label";
import { HeadingMarker } from "@/components/ui/section-heading";
import { uiText, type Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { documentTypeOptions } from "@/pages/documents/model/document-type-options";
import { cn } from "@/lib/utils";
import {
  documentSelectClassName,
  documentSensitivityTone,
  documentStatusTone,
  documentTextareaClassName,
  documentVisibilityTone,
} from "../../appearance/document-tones";
import { downloadDocumentFile } from "../../data/document-api";
import {
  formatBusinessDocumentNumber,
  formatDocumentStatusLabel,
  formatVisibilityLabel,
  withDocumentCategory,
  withMedicalSpecialty,
} from "../../model/document-model";
import {
  documentCategoryOptionLabel,
  documentCategoryValueLabel,
  documentTranslationActionLabel,
  formatExtractionMessageLabel,
  formatExtractionMethodLabel,
  formatExtractionStatusLabel,
  formatSensitivityLabel,
  pickerCategories,
  useDocumentPageLanguageHelpers,
  type DocumentsLocalizer,
  type DocumentsPageMetaText,
  type DocumentsPageText,
  type DocumentsPageTranslations,
  type TranslationDialogTarget,
  type TranslationUpdateOptions,
} from "../../model/document-page-helpers";
import type { ValidityRenewalKind } from "../../model/document-validity";
import type {
  CategoryOption,
  DocumentItem,
  DocumentShare,
  DocumentTemplate,
  DocumentTextExtraction,
  EditFormState,
  MachineTranslationCapability,
  StaffOption,
  TranslationRequest,
  TranslationWorkspaceDraft,
} from "../../model/types";
import { DocumentSignatureAction } from "../document-signature-action";
import { DocumentPortalVisibilityBadge } from "../document-source-institution-field";
import { DocumentValidityAction, DocumentValidityChip } from "../document-validity";
import {
  OutdatedDocumentChip,
  RenewOutdatedDocumentButton,
  type useOutdatedDocumentRenewal,
} from "../outdated-document-renewal";
import {
  Banner,
  DocumentDetailState,
  Field,
  SectionCard,
  SpecialtySelect,
} from "../shared/document-page-primitives";
import { DocumentDetailMetadataSection } from "./detail-workspace/document-detail-metadata-section";
import { DocumentSharingSections } from "./detail-workspace/document-sharing-sections";
import { DocumentTranslationRequestsSection } from "./detail-workspace/document-translation-requests-section";

export type DocumentDetailWorkspaceProps = {
  embedDetailOnly: boolean;
  activeDocumentDetailId: string;
  detail: DocumentItem | null;
  detailBusy: boolean;
  detailError: string;
  documentsFailedLoadDocumentText: string;
  detailVersions: DocumentItem[];
  textExtraction: DocumentTextExtraction | null;
  textExtractionBusy: boolean;
  textExtractionError: string;
  translationRequests: TranslationRequest[];
  translationDrafts: Record<string, TranslationWorkspaceDraft>;
  translationBusy: boolean;
  translationError: string;
  machineTranslationCapability: MachineTranslationCapability | null;
  shares: DocumentShare[];
  shareError: string;
  activePortalShares: DocumentShare[];
  confirmedPortalShares: number;
  hasActivePatientPortalUser: boolean;
  selectedDocumentReleasable: boolean;
  selectedDocumentIsDraft: boolean;
  canReleaseSelectedDocumentToPortal: boolean;
  portalBlockedByMissingActiveUser: boolean;
  portalBusy: boolean;
  canManage: boolean;
  canUpload: boolean;
  canViewShares: boolean;
  canRequestTranslation: boolean;
  canUpdateTranslation: boolean;
  canManageGlossary: boolean;
  canReviewSelectedDocument: boolean;
  canRenewOutdated: boolean;
  detailOutdated: boolean;
  detailValidityRenewal: ValidityRenewalKind | null;
  outdatedRenewal: Pick<
    ReturnType<typeof useOutdatedDocumentRenewal>,
    "busyId" | "renew" | "extend"
  >;
  currentDetailTemplate: DocumentTemplate | null;
  documentPreviewBusy: boolean;
  documentPreviewError: string;
  editForm: EditFormState | null;
  setEditForm: Dispatch<SetStateAction<EditFormState | null>>;
  editMedicalLocked: boolean;
  saveBusy: boolean;
  saveError: string;
  userId: string | undefined;
  userRole: string | undefined;
  categories: CategoryOption[];
  arts: string[];
  staff: StaffOption[];
  onOpenTranslationDialog: (target: TranslationDialogTarget) => void;
  onRefreshWithDetail: () => void;
  onUploadNewVersion: (document: DocumentItem) => void;
  onOpenReplacementTemplate: (document: DocumentItem) => void;
  onOpenPreview: () => void;
  onRequestDeletion: (document: DocumentItem) => void;
  onOpenMetadataEdit: () => void;
  onOpenDocument: (id: string) => void;
  onRunTextExtraction: () => void;
  onOpenTranslationRequest: () => void;
  onUpdateTranslationRequest: (
    requestId: string,
    status: string,
    patch?: Partial<TranslationWorkspaceDraft>,
    successMessage?: string,
    options?: TranslationUpdateOptions,
  ) => Promise<void>;
  onUpdateTranslationDraft: (
    requestId: string,
    patch: Partial<TranslationWorkspaceDraft>,
  ) => void;
  onUseExtractedTextForTranslation: (requestId: string) => void;
  onMachineTranslationDraft: (requestId: string) => void;
  onOpenQuickGlossary: (context: {
    sourceLanguage: string | null;
    targetLanguage: string | null;
  }) => void;
  onSaveTranslationWorkspace: (requestId: string) => void;
  onSaveReview: (event: FormEvent<HTMLFormElement>) => void;
  onReleaseToPortal: () => void;
  onRevokePortalRelease: () => void;
  onOpenShareCreate: () => void;
  onConfirmShare: (shareId: string) => void;
  onRevokeShare: (shareId: string) => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
  text: DocumentsPageText;
  metaText: DocumentsPageMetaText;
};

export function DocumentDetailWorkspace({
  embedDetailOnly,
  activeDocumentDetailId,
  detail,
  detailBusy,
  detailError,
  documentsFailedLoadDocumentText,
  detailVersions,
  textExtraction,
  textExtractionBusy,
  textExtractionError,
  translationRequests,
  translationDrafts,
  translationBusy,
  translationError,
  machineTranslationCapability,
  shares,
  shareError,
  activePortalShares,
  confirmedPortalShares,
  hasActivePatientPortalUser,
  selectedDocumentReleasable,
  selectedDocumentIsDraft,
  canReleaseSelectedDocumentToPortal,
  portalBlockedByMissingActiveUser,
  portalBusy,
  canManage,
  canUpload,
  canViewShares,
  canRequestTranslation,
  canUpdateTranslation,
  canManageGlossary,
  canReviewSelectedDocument,
  canRenewOutdated,
  detailOutdated,
  detailValidityRenewal,
  outdatedRenewal,
  currentDetailTemplate,
  documentPreviewBusy,
  documentPreviewError,
  editForm,
  setEditForm,
  editMedicalLocked,
  saveBusy,
  saveError,
  userId,
  userRole,
  categories,
  arts,
  staff,
  onOpenTranslationDialog,
  onRefreshWithDetail,
  onUploadNewVersion,
  onOpenReplacementTemplate,
  onOpenPreview,
  onRequestDeletion,
  onOpenMetadataEdit,
  onOpenDocument,
  onRunTextExtraction,
  onOpenTranslationRequest,
  onUpdateTranslationRequest,
  onUpdateTranslationDraft,
  onUseExtractedTextForTranslation,
  onMachineTranslationDraft,
  onOpenQuickGlossary,
  onSaveTranslationWorkspace,
  onSaveReview,
  onReleaseToPortal,
  onRevokePortalRelease,
  onOpenShareCreate,
  onConfirmShare,
  onRevokeShare,
  lang,
  t,
  l,
  text,
  metaText,
}: DocumentDetailWorkspaceProps) {
  const { formatDateTime, formatFileSize } = useDocumentPageLanguageHelpers();
  const documentTitle = detail ? localizeDocumentCode(detail.auto_name, l) : "";

  return (
    <div className="space-y-4">
      <DocumentDetailState
        busy={detailBusy}
        error={detailError}
        errorContent={
          <div className="pt-5">
            <Banner tone="error">{detailError}</Banner>
          </div>
        }
        loadingLabel={t.documents_loading_document}
      >
        {detail ? (
          <div className={cn("space-y-3", !embedDetailOnly && "pt-3")}>
            <header className="@container rounded-xl border border-border bg-card px-4 py-3">
              <div className="flex flex-col gap-x-6 gap-y-3 @5xl:flex-row @5xl:items-center @5xl:justify-between">
                <div className="flex min-w-0 flex-col gap-1.5 @5xl:flex-1">
                  <PageHeader
                    title={
                      <span
                        className="flex min-w-0 max-w-full items-start gap-2 lg:items-center"
                        title={documentTitle}
                      >
                        <FileText aria-hidden="true" className="mt-0.5 size-4 shrink-0 lg:mt-0" />
                        <span className="min-w-0 wrap-anywhere whitespace-normal lg:truncate">
                          {documentTitle}
                        </span>
                        <span className="flex self-center">
                          <HeadingMarker />
                        </span>
                      </span>
                    }
                  />
                  {detail.original_filename ? (
                    <p className="max-w-full wrap-anywhere text-sm font-medium text-foreground">
                      {detail.original_filename}
                    </p>
                  ) : null}
                  <div className="flex min-w-0 max-w-full flex-wrap items-baseline gap-x-3 gap-y-1 text-xs leading-5 text-muted-foreground">
                    <span className="min-w-0 wrap-anywhere">
                      {[detail.mime_type, formatFileSize(detail.file_size)]
                        .filter(Boolean)
                        .join(" · ")}
                    </span>
                    <span className="min-w-0 wrap-anywhere font-mono tabular-nums">
                      {detail.document_number
                        ? `${formatBusinessDocumentNumber(detail.document_number)} · `
                        : ""}
                      {text.versionOf(detail.version_number, detail.version_count)}
                      {detail.is_latest_version ? ` · ${text.current}` : ` · ${text.historical}`}
                    </span>
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <StatusBadge tone={documentStatusTone(detail.status)}>
                      {formatDocumentStatusLabel(detail.status, t)}
                    </StatusBadge>
                    <StatusBadge tone={documentVisibilityTone(detail.visibility)}>
                      {formatVisibilityLabel(
                        detail.visibility,
                        t,
                        detail.has_active_portal_release,
                        detail.status,
                      )}
                    </StatusBadge>
                    <DocumentPortalVisibilityBadge document={detail} lang={lang} />
                    <StatusBadge tone={documentSensitivityTone(detail.data_sensitivity)}>
                      {formatSensitivityLabel(detail.data_sensitivity, lang)}
                    </StatusBadge>
                  </div>
                </div>
                <div className="flex min-w-0 flex-wrap items-center gap-1.5 @5xl:max-w-[60%] @5xl:justify-end">
                  {canUpdateTranslation && detail.translation_source_document_id ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="shrink-0"
                      onClick={() =>
                        onOpenTranslationDialog({
                          id: detail.translation_source_document_id as string,
                          title: detail.original_filename || detail.auto_name,
                          language: null,
                          editing: {
                            translatedDocumentId: detail.id,
                            initialText:
                              detail.generated_manual_text ?? textExtraction?.extracted_text ?? "",
                            targetLanguage: detail.document_language ?? "ru",
                            sourceLanguage: null,
                          },
                        })
                      }
                    >
                      <FileText className="size-3.5" />
                      {lang === "de" ? "Übersetzung bearbeiten" : "Редактировать перевод"}
                    </Button>
                  ) : null}
                  {canUpdateTranslation && detail.has_stored_file ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="shrink-0"
                      onClick={() =>
                        onOpenTranslationDialog({
                          id: detail.id,
                          title: detail.original_filename || detail.auto_name,
                          language: detail.document_language ?? null,
                        })
                      }
                    >
                      <Languages className="size-3.5" />
                      {documentTranslationActionLabel(lang)}
                    </Button>
                  ) : null}
                  {selectedDocumentReleasable ? (
                    <DocumentSignatureAction
                      documentId={detail.id}
                      title={detail.original_filename || detail.auto_name}
                      onDone={onRefreshWithDetail}
                    />
                  ) : null}
                  {detailOutdated && !selectedDocumentReleasable ? (
                    <OutdatedDocumentChip className="shrink-0" />
                  ) : null}
                  {canRenewOutdated && detailOutdated ? (
                    <RenewOutdatedDocumentButton
                      documentId={detail.id}
                      busyId={outdatedRenewal.busyId}
                      onRenew={(id) => void outdatedRenewal.renew(id)}
                    />
                  ) : null}
                  <DocumentValidityChip document={detail} className="shrink-0" />
                  {!detailOutdated && detailValidityRenewal ? (
                    <DocumentValidityAction
                      document={detail}
                      busyId={outdatedRenewal.busyId}
                      onRenew={
                        canRenewOutdated && detail.patient_id
                          ? (id) => void outdatedRenewal.renew(id, "expired")
                          : undefined
                      }
                      onExtend={
                        canRenewOutdated && detail.patient_id
                          ? (id, date) => outdatedRenewal.extend(id, date)
                          : undefined
                      }
                      onUploadNew={
                        canUpload && canRenewOutdated
                          ? () => onUploadNewVersion(detail)
                          : undefined
                      }
                    />
                  ) : null}
                  {canManage &&
                  currentDetailTemplate &&
                  detail.is_latest_version &&
                  detail.status !== "archived" &&
                  !detail.manual_version_locked &&
                  !(canRenewOutdated && (detailOutdated || detailValidityRenewal === "new_version")) ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      onClick={() => onOpenReplacementTemplate(detail)}
                    >
                      <FileUp className="size-3.5" />
                      {text.newVersion}
                    </Button>
                  ) : null}
                  {detail.has_stored_file &&
                  (detail.mime_type?.startsWith("text/html") ||
                    detail.mime_type?.startsWith("application/pdf")) ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={documentPreviewBusy}
                      onClick={onOpenPreview}
                    >
                      {documentPreviewBusy ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <Eye className="size-3.5" />
                      )}
                      {documentPreviewBusy ? t.common_loading : t.documents_preview}
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t.documents_download}
                    title={t.documents_download}
                    disabled={!detail.has_stored_file}
                    onClick={() =>
                      void downloadDocumentFile(
                        detail.id,
                        detail.original_filename ?? detail.auto_name,
                      )
                    }
                  >
                    <Download className="size-4" />
                  </Button>
                  {canManage && detail.has_stored_file && !detail.deletion_protected ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="text-destructive hover:text-destructive"
                      aria-label={t.documents_delete_file}
                      title={t.documents_delete_file}
                      onClick={() => onRequestDeletion(detail)}
                    >
                      <Trash2 className="size-4" />
                    </Button>
                  ) : null}
                  {canManage && editForm ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      onClick={onOpenMetadataEdit}
                    >
                      <FilePenLine className="size-3.5" />
                      {l("documents_text")}
                    </Button>
                  ) : null}
                </div>
              </div>
            </header>

            {!detail.has_stored_file && detail.file_deleted_at ? (
              <Banner tone="warning">
                <div className="space-y-1">
                  <div>
                    {t.documents_file_deleted_banner.replace(
                      "{datetime}",
                      formatDateTime(detail.file_deleted_at),
                    )}
                    {detail.file_deleted_by_name
                      ? ` · ${t.documents_file_deleted_by.replace(
                          "{name}",
                          detail.file_deleted_by_name,
                        )}`
                      : ""}
                  </div>
                  {detail.file_delete_reason ? (
                    <div className="text-xs">
                      {t.documents_delete_file_reason}: {detail.file_delete_reason}
                    </div>
                  ) : null}
                </div>
              </Banner>
            ) : null}

            {documentPreviewError ? (
              <Banner tone="error">{documentPreviewError}</Banner>
            ) : null}

            <DocumentDetailMetadataSection
              detail={detail}
              categories={categories}
              lang={lang}
              t={t}
              l={l}
              text={text}
              metaText={metaText}
            />

            {detailVersions.length > 0 ? (
              <SectionCard icon={History} title={t.documents_version_history}>
                <div className="space-y-1">
                  {detailVersions.map((version) => {
                    const selected = version.id === detail.id;
                    const filename =
                      version.original_filename ||
                      localizeDocumentCode(version.art, l) ||
                      t.common_not_set;

                    return (
                      <button
                        key={version.id}
                        type="button"
                        data-workspace-tab
                        aria-current={selected ? "page" : undefined}
                        onClick={() => onOpenDocument(version.id)}
                        className="grid w-full grid-cols-[auto_minmax(0,1fr)] items-start gap-x-2.5 gap-y-1 px-3 py-2 text-left [content-visibility:auto] [contain-intrinsic-size:auto_60px] sm:grid-cols-[auto_minmax(0,1fr)_auto]"
                      >
                        <Badge variant="outline" className="row-span-2 tabular-nums">
                          {l("common_version_prefix")}{version.version_number}
                        </Badge>
                        <span className="flex min-w-0 items-center gap-2 text-sm font-semibold text-foreground">
                          <FileClock aria-hidden="true" className="size-4 shrink-0" />
                          <span className="min-w-0 wrap-anywhere">
                            {localizeDocumentCode(version.auto_name, l)}
                          </span>
                          {selected && <HeadingMarker />}
                        </span>
                        <span className="col-start-2 row-start-2 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs font-normal text-muted-foreground">
                          <time dateTime={version.created_at} className="tabular-nums">
                            {formatDateTime(version.created_at)}
                          </time>
                          <span className="min-w-0 wrap-anywhere">{filename}</span>
                        </span>
                        <StatusBadge
                          tone={version.is_latest_version ? "success" : "neutral"}
                          className="col-start-2 justify-self-start sm:col-start-3 sm:row-start-1"
                        >
                          {version.is_latest_version ? text.current : t.documents_archived}
                        </StatusBadge>
                      </button>
                    );
                  })}
                </div>
              </SectionCard>
            ) : null}

            <SectionCard
              icon={ScanText}
              title={t.documents_text_extraction}
              accessory={
                canRequestTranslation && detail.has_stored_file ? (
                  <Button
                    type="button"
                    size="sm"
                    className="h-8 rounded-lg"
                    disabled={textExtractionBusy}
                    onClick={onRunTextExtraction}
                  >
                    {textExtractionBusy ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="size-3.5" />
                    )}
                    {t.documents_run_extraction}
                  </Button>
                ) : null
              }
            >
              {textExtractionError ? (
                <Banner tone="error">{textExtractionError}</Banner>
              ) : null}
              {!detail.has_stored_file && detail.file_deleted_at ? (
                <p className="px-1 py-1 text-sm text-muted-foreground">
                  {uiText("documents_text_removed_with_file", lang)}
                </p>
              ) : null}
              <div className="space-y-2.5">
                {textExtraction && formatExtractionMessageLabel(textExtraction, t) ? (
                  <div className="px-1 py-1 text-sm text-amber-900">
                    {formatExtractionMessageLabel(textExtraction, t)}
                  </div>
                ) : null}
                {textExtraction?.extracted_text ? (
                  <div className="px-1 pt-1">
                    <div className="mb-2 flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-1">
                      <div className="flex min-w-0 items-center gap-2">
                        <Label
                          htmlFor="document-extracted-text"
                          className="text-sm font-medium text-foreground"
                        >
                          {t.documents_extracted_text}
                        </Label>
                      </div>
                      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                        <span
                          className={cn(
                            "size-1.5 rounded-full",
                            (textExtraction?.status ?? "not_started") === "completed" && "bg-emerald-500",
                            (textExtraction?.status ?? "not_started") === "failed" && "bg-rose-500",
                            (textExtraction?.status ?? "not_started") === "unsupported" && "bg-amber-500",
                            (textExtraction?.status ?? "not_started") === "not_started" && "bg-muted-foreground/35",
                          )}
                        />
                        <span className="font-medium text-foreground">
                          {formatExtractionStatusLabel(
                            textExtraction?.status ?? "not_started",
                            t,
                          )}
                        </span>
                        {textExtraction?.method ? (
                          <>
                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                            <span>{formatExtractionMethodLabel(textExtraction.method, lang)}</span>
                          </>
                        ) : null}
                        <span className="size-1 rounded-full bg-muted-foreground/35" />
                        <span>
                          {textExtraction?.extracted_at
                            ? t.documents_last_processed.replace(
                                "{datetime}",
                                formatDateTime(textExtraction.extracted_at),
                              )
                            : t.documents_no_extraction_run}
                        </span>
                        {textExtraction?.extracted_by_name ? (
                          <>
                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                            <span>{textExtraction.extracted_by_name}</span>
                          </>
                        ) : null}
                      </div>
                    </div>
                    <textarea
                      id="document-extracted-text"
                      aria-label={t.documents_extracted_text}
                      readOnly
                      value={textExtraction.extracted_text}
                      className={cn(documentTextareaClassName, "min-h-[320px] leading-relaxed")}
                    />
                  </div>
                ) : (
                  <div className="space-y-2 px-1 py-1">
                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                      <span
                        className={cn(
                          "size-1.5 rounded-full",
                          (textExtraction?.status ?? "not_started") === "completed" && "bg-emerald-500",
                          (textExtraction?.status ?? "not_started") === "failed" && "bg-rose-500",
                          (textExtraction?.status ?? "not_started") === "unsupported" && "bg-amber-500",
                          (textExtraction?.status ?? "not_started") === "not_started" && "bg-muted-foreground/35",
                        )}
                      />
                      <span className="font-medium text-foreground">
                        {formatExtractionStatusLabel(
                          textExtraction?.status ?? "not_started",
                          t,
                        )}
                      </span>
                      {textExtraction?.method ? (
                        <>
                          <span className="size-1 rounded-full bg-muted-foreground/35" />
                          <span>{formatExtractionMethodLabel(textExtraction.method, lang)}</span>
                        </>
                      ) : null}
                    </div>
                    <div className="flex items-center gap-3 py-4 text-sm text-muted-foreground">
                      <span className="size-2 rounded-full bg-muted-foreground/35" />
                      <span>{t.documents_no_extracted_text}</span>
                    </div>
                  </div>
                )}
              </div>
            </SectionCard>

            {detail.patient_id ? (
              <DocumentTranslationRequestsSection
                detail={detail}
                textExtraction={textExtraction}
                translationRequests={translationRequests}
                translationDrafts={translationDrafts}
                translationBusy={translationBusy}
                translationError={translationError}
                machineTranslationCapability={machineTranslationCapability}
                canRequestTranslation={canRequestTranslation}
                canUpdateTranslation={canUpdateTranslation}
                canManageGlossary={canManageGlossary}
                userId={userId}
                userRole={userRole}
                staff={staff}
                onOpenDocument={onOpenDocument}
                onOpenTranslationRequest={onOpenTranslationRequest}
                onUpdateTranslationRequest={onUpdateTranslationRequest}
                onUpdateTranslationDraft={onUpdateTranslationDraft}
                onUseExtractedTextForTranslation={onUseExtractedTextForTranslation}
                onMachineTranslationDraft={onMachineTranslationDraft}
                onOpenQuickGlossary={onOpenQuickGlossary}
                onSaveTranslationWorkspace={onSaveTranslationWorkspace}
                lang={lang}
                t={t}
                l={l}
              />
            ) : null}

            {canReviewSelectedDocument && editForm ? (
              <SectionCard icon={ListChecks} title={t.documents_interpreter_review}>
                {saveError ? <Banner tone="error">{saveError}</Banner> : null}
                <form onSubmit={onSaveReview} className="space-y-4">
                  {detail.classification_suggestion ? (
                    <div className="rounded-lg border border-sky-200 bg-sky-50 px-4 py-3 text-sm text-sky-900">
                      {text.suggestedClassification}:{" "}
                      <span className="font-medium">
                        {localizeDocumentCode(detail.classification_suggestion.art, l)} ·{" "}
                        {documentCategoryValueLabel(
                          detail.classification_suggestion.category,
                          categories,
                          lang,
                          l,
                        )}
                      </span>
                    </div>
                  ) : null}
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field label={t.operations_document_type} required>
                      <NativeComboboxSelect
                        value={editForm.art}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current ? { ...current, art: event.target.value } : current,
                          )
                        }
                        className={documentSelectClassName}
                      >
                        {documentTypeOptions(arts, lang, { current: editForm.art }).map((type) => (
                          <option key={type.value} value={type.value}>
                            {type.label}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={t.documents_classification_category}>
                      <NativeComboboxSelect
                        value={editForm.category}
                        onChange={(event) => {
                          const categoryKey = event.target.value;
                          setEditForm((current) =>
                            current
                              ? withDocumentCategory(current, categoryKey, categories)
                              : current,
                          );
                        }}
                        className={documentSelectClassName}
                      >
                        <option value="">{t.documents_choose_category}</option>
                        {pickerCategories(categories, editForm.category).map((category) => (
                          <option key={category.key} value={category.key}>
                            {documentCategoryOptionLabel(category, lang, true)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <SpecialtySelect
                      value={editForm.medicalSpecialty}
                      categories={categories}
                      lang={lang}
                      onChange={(value) =>
                        setEditForm((current) =>
                          current ? withMedicalSpecialty(current, value) : current,
                        )
                      }
                    />
                  </div>
                  <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
                    <input
                      type="checkbox"
                      checked={editForm.isMedical || editMedicalLocked}
                      disabled={editMedicalLocked}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                isMedical: event.target.checked,
                              }
                            : current,
                        )
                      }
                      className={checkboxClass}
                    />
                    {t.documents_mark_medical_data}
                  </label>
                  <Field label={t.documents_review_notes}>
                    <textarea
                      value={editForm.notes}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current ? { ...current, notes: event.target.value } : current,
                        )
                      }
                      className={cn(documentTextareaClassName, "min-h-[120px]")}
                      placeholder={t.documents_review_notes}
                    />
                  </Field>
                  <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-rose-200/70 bg-rose-50/40 px-4 py-3 text-sm text-rose-900/80">
                    <span>{t.documents_release_internal_hint}</span>
                    <Button type="submit" className="rounded-xl" disabled={saveBusy}>
                      {saveBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                      {saveBusy
                        ? t.documents_releasing
                        : t.documents_release_reviewed_document}
                    </Button>
                  </div>
                </form>
              </SectionCard>
            ) : null}

            {canViewShares ? (
              <DocumentSharingSections
                detail={detail}
                shares={shares}
                shareError={shareError}
                activePortalShares={activePortalShares}
                confirmedPortalShares={confirmedPortalShares}
                hasActivePatientPortalUser={hasActivePatientPortalUser}
                selectedDocumentReleasable={selectedDocumentReleasable}
                selectedDocumentIsDraft={selectedDocumentIsDraft}
                canReleaseSelectedDocumentToPortal={canReleaseSelectedDocumentToPortal}
                portalBlockedByMissingActiveUser={portalBlockedByMissingActiveUser}
                portalBusy={portalBusy}
                canManage={canManage}
                userId={userId}
                onReleaseToPortal={onReleaseToPortal}
                onRevokePortalRelease={onRevokePortalRelease}
                onOpenShareCreate={onOpenShareCreate}
                onConfirmShare={onConfirmShare}
                onRevokeShare={onRevokeShare}
                lang={lang}
                t={t}
                text={text}
              />
            ) : null}
          </div>
        ) : activeDocumentDetailId ? (
          <div className="pt-5">
            <Banner tone="warning">{documentsFailedLoadDocumentText}</Banner>
          </div>
        ) : null}
      </DocumentDetailState>
    </div>
  );
}

export default DocumentDetailWorkspace;
