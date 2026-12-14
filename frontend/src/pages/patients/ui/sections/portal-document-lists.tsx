import { memo, useMemo } from "react";
import {
  Download,
  Eye,
  FileText,
  FileUp,
  FolderOpen,
  Languages,
  LoaderCircle,
  TriangleAlert,
} from "lucide-react";

import type { ReactNode } from "react";

import { autoTranslationLegalCopy } from "@/components/screen-translation";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { CountBadge, EmptyCell, ListItem, StatusBadge, tokens } from "@/components/ui-shell";
import type { Translations } from "@/lib/i18n";
import type { PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  documentTone,
  translationRequestTone,
  uploadedDocumentTone,
  usePortalLabels,
  type PortalDocumentItem,
  type PortalTranslationRequestItem,
  type PortalUploadedDocumentItem,
} from "@/pages/patients/model/portal-shared";

import {
  findPortalOriginalDocument,
  isPortalTranslatedDocument,
  usePortalDocumentLanguageHelpers,
} from "../../model/portal-documents-model";
import { PortalDateChip, PortalSection as Section } from "../portal-page-layout";

// Every row action has one size; from a wide card on they stand in one line beside the text.
const ACTIONS = "grid w-full shrink-0 grid-cols-2 gap-2 sm:flex sm:w-auto sm:flex-wrap sm:gap-1.5 @3xl:flex-nowrap @3xl:justify-end";
const ACTION = "h-auto min-h-11 w-full max-w-full whitespace-normal rounded-lg px-3 py-2 text-xs sm:h-8 sm:min-h-0 sm:w-auto sm:whitespace-nowrap sm:px-2.5 sm:py-0 pointer-coarse:min-h-11";

const EMPTY_TRANSLATION_REQUESTS: PortalTranslationRequestItem[] = [];

type PortalReleasedDocumentRowProps = {
  item: PortalDocumentItem;
  isBusy: boolean;
  isTranslated: boolean;
  linkedOriginal: PortalDocumentItem | null;
  documentTranslationRequests: PortalTranslationRequestItem[];
  translationLegalCopy: ReturnType<typeof autoTranslationLegalCopy>;
  portalStatusLabel: (status: string) => string;
  t: Translations;
  onOpenPreview: (item: PortalDocumentItem, fromTranslation?: PortalDocumentItem | null) => void;
  onDownload: (item: PortalDocumentItem) => void;
  onRequestTranslation: (item: PortalDocumentItem) => void;
  onConfirm: (documentId: string) => void;
};

const PortalReleasedDocumentRow = memo(function PortalReleasedDocumentRow({
  item,
  isBusy,
  isTranslated,
  linkedOriginal,
  documentTranslationRequests,
  translationLegalCopy,
  portalStatusLabel,
  t,
  onOpenPreview,
  onDownload,
  onRequestTranslation,
  onConfirm,
}: PortalReleasedDocumentRowProps) {
  return (
    <ListItem
      className="min-w-0 space-y-2 rounded-none border-0 border-b border-border/60 bg-transparent px-0 py-2 shadow-none last:border-b-0 [content-visibility:auto] [contain-intrinsic-size:auto_112px]"
    >
      <div className="flex min-w-0 flex-col gap-2 @3xl:flex-row @3xl:items-start">
        <button
          type="button"
          data-testid="portal-document-preview-trigger"
          aria-label={`${t.documents_preview}: ${item.auto_name}`}
          onClick={() => onOpenPreview(item)}
          className="group -m-1 flex min-w-0 flex-1 cursor-pointer items-start gap-2 rounded-lg p-1 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <FileText
            aria-hidden="true"
            className="hidden size-5 shrink-0 text-muted-foreground transition-colors group-hover:text-primary lg:mt-0.5 lg:block"
          />
          <div className="min-w-0 flex-1 space-y-1.5">
            <h3 className="text-sm font-semibold leading-5 text-foreground transition-colors group-hover:text-primary group-hover:underline [overflow-wrap:anywhere]">
              {item.auto_name}
            </h3>
            <div className="flex flex-wrap items-center gap-1.5">
              <StatusBadge className={documentTone(item)}>
                {item.confirmed
                  ? t.portal_documents_confirmed
                  : item.requires_confirmation
                    ? t.portal_documents_needs_confirmation
                    : t.portal_documents_released}
              </StatusBadge>
              {isTranslated ? (
                <StatusChip
                  tone="warning"
                  title={translationLegalCopy.shortTooltip}
                  data-testid="portal-document-translation-badge"
                >
                  <Languages aria-hidden="true" className="size-3" />
                  {t.portal_documents_translation}
                </StatusChip>
              ) : null}
              {item.outdated ? (
                <StatusBadge tone="neutral">{t.portal_documents_outdated}</StatusBadge>
              ) : item.status === "draft" || item.status === "active" ? null : (
                <StatusBadge status={item.status}>
                  {portalStatusLabel(item.status)}
                </StatusBadge>
              )}
              <PortalDateChip
                title={t.portal_documents_released_at}
                timestamp={item.shared_at}
              />
            </div>
          </div>
        </button>
        <div className={ACTIONS}>
          <Button
            type="button"
            variant="outline"
            data-testid="portal-document-preview-button"
            className={ACTION}
            disabled={isBusy}
            onClick={() => onOpenPreview(item)}
          >
            <Eye aria-hidden="true" className="size-4 shrink-0" />
            {t.documents_preview}
          </Button>
          <Button
            variant="outline"
            className={ACTION}
            disabled={isBusy}
            onClick={() => onDownload(item)}
          >
            {isBusy ? (
              <LoaderCircle className="size-4 shrink-0 animate-spin" />
            ) : (
              <Download className="size-4 shrink-0" />
            )}
            {t.portal_documents_download}
          </Button>
          <Button
            variant="outline"
            className={ACTION}
            disabled={isBusy}
            onClick={() => onRequestTranslation(item)}
          >
            <Languages aria-hidden="true" className="size-3.5 shrink-0" />
            {t.portal_documents_request_translation}
          </Button>
          {item.requires_confirmation && !item.confirmed ? (
            <Button
              variant="default"
              className={cn(ACTION, "col-span-2 sm:col-span-1")}
              disabled={isBusy}
              onClick={() => onConfirm(item.id)}
            >
              {isBusy ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : null}
              {t.portal_documents_confirm_receipt}
            </Button>
          ) : null}
        </div>
      </div>

      {isTranslated ? (
        <div
          role="note"
          data-testid="portal-document-translation-disclaimer"
          className="flex flex-col gap-2 rounded-lg border border-amber-200 bg-amber-50/80 px-3 py-2 text-xs leading-relaxed text-amber-950 sm:flex-row sm:items-center sm:justify-between dark:border-amber-900/70 dark:bg-amber-950/35 dark:text-amber-100"
        >
          <div className="flex min-w-0 items-start gap-1.5">
            <TriangleAlert
              aria-hidden="true"
              className="mt-0.5 size-3.5 shrink-0 text-amber-700 dark:text-amber-300"
            />
            <p className="min-w-0">{translationLegalCopy.disclaimer}</p>
          </div>
          {linkedOriginal ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              data-testid="portal-document-card-open-original"
              disabled={isBusy}
              onClick={() => onOpenPreview(linkedOriginal, item)}
              className="min-h-9 shrink-0 gap-1.5 rounded-lg border-amber-300 bg-background/90 text-xs text-amber-950 hover:bg-amber-100 sm:h-7 sm:min-h-0 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-100 dark:hover:bg-amber-900/50 pointer-coarse:min-h-11"
            >
              <FileText aria-hidden="true" className="size-3.5 shrink-0" />
              {translationLegalCopy.openOriginalWithLang}
            </Button>
          ) : null}
        </div>
      ) : null}

      {documentTranslationRequests.length > 0 ? (
        <div className="space-y-2">
          {documentTranslationRequests.map((request) => (
            <div
              key={request.id}
              className={cn(
                "flex flex-wrap items-center justify-between gap-2 rounded-lg px-3 py-2 text-xs text-muted-foreground",
                tokens.surface.mutedCard,
              )}
            >
              <span className="flex flex-wrap items-center gap-2">
                <Languages aria-hidden="true" className="size-3.5" />
                <span className="font-mono">
                  {t.portal_documents_translation}{" "}
                  {request.requested_language.toUpperCase()}
                </span>
                <PortalDateChip timestamp={request.requested_at} />
              </span>
              <StatusBadge
                status={request.status}
                className={translationRequestTone(request.status)}
              >
                {portalStatusLabel(request.status)}
              </StatusBadge>
            </div>
          ))}
        </div>
      ) : null}
    </ListItem>
  );
});

type PortalUploadedDocumentRowProps = {
  item: PortalUploadedDocumentItem;
  isBusy: boolean;
  uploadMeta: string;
  formatPortalFileSize: (bytes: number | null | undefined) => string;
  portalDocumentValueLabel: (value: string | null | undefined) => string;
  t: Translations;
  onOpenPreview: (item: PortalUploadedDocumentItem) => void;
  onDownload: (item: PortalUploadedDocumentItem) => void;
};

const PortalUploadedDocumentRow = memo(function PortalUploadedDocumentRow({
  item,
  isBusy,
  uploadMeta,
  formatPortalFileSize,
  portalDocumentValueLabel,
  t,
  onOpenPreview,
  onDownload,
}: PortalUploadedDocumentRowProps) {
  return (
    <ListItem
      className="min-w-0 space-y-2 rounded-none border-0 border-b border-border/60 bg-transparent px-0 py-2 shadow-none last:border-b-0 [content-visibility:auto] [contain-intrinsic-size:auto_96px]"
    >
      <div className="flex min-w-0 flex-col gap-2 @3xl:flex-row @3xl:items-start">
        <button
          type="button"
          data-testid="portal-upload-preview-trigger"
          aria-label={`${t.documents_preview}: ${item.auto_name}`}
          onClick={() => onOpenPreview(item)}
          className="group -m-1 flex min-w-0 flex-1 cursor-pointer items-start gap-2 rounded-lg p-1 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <FileText
            aria-hidden="true"
            className="hidden size-5 shrink-0 text-muted-foreground transition-colors group-hover:text-primary sm:mt-0.5 sm:block"
          />
          <div className="min-w-0 flex-1 space-y-1.5">
            <h3 className="text-sm font-semibold leading-5 text-foreground transition-colors group-hover:text-primary group-hover:underline [overflow-wrap:anywhere]">
              {item.auto_name}
            </h3>
            <div className="flex flex-wrap items-center gap-1.5">
              <StatusBadge className={uploadedDocumentTone(item)}>
                {portalDocumentValueLabel(item.art)}
              </StatusBadge>
              <PortalDateChip
                title={t.portal_documents_uploaded}
                timestamp={item.created_at}
              />
            </div>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
              {uploadMeta ? <span className="[overflow-wrap:anywhere]">{uploadMeta}</span> : null}
              {item.original_filename && item.original_filename !== item.auto_name ? (
                <span title={t.portal_documents_filename} className="min-w-0 [overflow-wrap:anywhere]">
                  {item.original_filename}
                </span>
              ) : null}
              <span>{formatPortalFileSize(item.file_size)}</span>
            </div>
          </div>
        </button>
        <div className={ACTIONS}>
          <Button
            type="button"
            variant="outline"
            data-testid="portal-upload-preview-button"
            className={ACTION}
            disabled={isBusy}
            onClick={() => onOpenPreview(item)}
          >
            <Eye aria-hidden="true" className="size-4" />
            {t.documents_preview}
          </Button>
          <Button
            variant="outline"
            className={ACTION}
            disabled={isBusy}
            onClick={() => onDownload(item)}
          >
            {isBusy ? (
              <LoaderCircle className="size-4 animate-spin" />
            ) : (
              <Download className="size-4" />
            )}
            {t.portal_documents_download}
          </Button>
        </div>
      </div>
    </ListItem>
  );
});

export function PortalReleasedDocumentsSection({
  documents,
  visibleDocuments,
  translationRequests,
  busyId,
  portalLang,
  t,
  onOpenPreview,
  onDownload,
  onRequestTranslation,
  onConfirm,
  uploadAction,
}: {
  uploadAction?: ReactNode;
  documents: PortalDocumentItem[];
  visibleDocuments: PortalDocumentItem[];
  translationRequests: PortalTranslationRequestItem[];
  busyId: string | null;
  portalLang: PortalLang;
  t: Translations;
  onOpenPreview: (item: PortalDocumentItem, fromTranslation?: PortalDocumentItem | null) => void;
  onDownload: (item: PortalDocumentItem) => void;
  onRequestTranslation: (item: PortalDocumentItem) => void;
  onConfirm: (documentId: string) => void;
}) {
  const { portalStatusLabel } = usePortalLabels();
  const translationLegalCopy = autoTranslationLegalCopy(portalLang);
  const translationRequestsByDocId = useMemo(() => {
    const map = new Map<string, PortalTranslationRequestItem[]>();
    for (const request of translationRequests) {
      const existing = map.get(request.document_id);
      if (existing) {
        existing.push(request);
      } else {
        map.set(request.document_id, [request]);
      }
    }
    return map;
  }, [translationRequests]);
  const linkedOriginalByDocId = useMemo(() => {
    const map = new Map<string, PortalDocumentItem | null>();
    for (const item of visibleDocuments) {
      if (isPortalTranslatedDocument(item)) {
        map.set(item.id, findPortalOriginalDocument(item, documents, translationRequests));
      }
    }
    return map;
  }, [documents, translationRequests, visibleDocuments]);

  return (
    <Section
      icon={FolderOpen}
      title={t.portal_documents_released_to_me}
      className="p-3 sm:p-3"
      accessory={
        <div className="flex flex-wrap items-center justify-end gap-2">
          {visibleDocuments.length > 0 ? <CountBadge>{visibleDocuments.length}</CountBadge> : null}
          {uploadAction}
        </div>
      }
    >
      {visibleDocuments.length === 0 ? (
        <EmptyCell>
          <p className="text-base font-semibold text-foreground">
            {t.portal_documents_no_documents_in_this_category}
          </p>
          <p className="mt-2 text-sm text-muted-foreground">
            {t.portal_documents_your_care_team_will_publish_files_here_once_they_are_cleared_for}
          </p>
        </EmptyCell>
      ) : (
        <div className="@container space-y-2">
          {visibleDocuments.map((item) => {
            const isTranslated = isPortalTranslatedDocument(item);
            return (
              <PortalReleasedDocumentRow
                key={item.id}
                item={item}
                isBusy={busyId === item.id}
                isTranslated={isTranslated}
                linkedOriginal={isTranslated ? (linkedOriginalByDocId.get(item.id) ?? null) : null}
                documentTranslationRequests={
                  translationRequestsByDocId.get(item.id) ?? EMPTY_TRANSLATION_REQUESTS
                }
                translationLegalCopy={translationLegalCopy}
                portalStatusLabel={portalStatusLabel}
                t={t}
                onOpenPreview={onOpenPreview}
                onDownload={onDownload}
                onRequestTranslation={onRequestTranslation}
                onConfirm={onConfirm}
              />
            );
          })}
        </div>
      )}
    </Section>
  );
}

export function PortalUploadedDocumentsSection({
  uploads,
  busyId,
  t,
  onOpenPreview,
  onDownload,
}: {
  uploads: PortalUploadedDocumentItem[];
  busyId: string | null;
  t: Translations;
  onOpenPreview: (item: PortalUploadedDocumentItem) => void;
  onDownload: (item: PortalUploadedDocumentItem) => void;
}) {
  const { formatPortalFileSize, portalDocumentTypeLabels } = usePortalLabels();
  const { portalDocumentValueLabel } = usePortalDocumentLanguageHelpers();

  return (
    <Section
      icon={FileUp}
      title={t.portal_documents_my_uploads}
      className="p-3 sm:p-3"
      accessory={<CountBadge>{uploads.length}</CountBadge>}
    >
      {uploads.length === 0 ? (
        <EmptyCell>{t.portal_documents_no_portal_uploads_yet}</EmptyCell>
      ) : (
        <div className="@container space-y-2">
          {uploads.map((item) => {
            const uploadMeta = [
              portalDocumentTypeLabels(item.art, item.category)[1] ?? null,
              item.order_number,
              item.appointment_title,
            ]
              .filter(Boolean)
              .join(" / ");

            return (
              <PortalUploadedDocumentRow
                key={item.id}
                item={item}
                isBusy={busyId === item.id}
                uploadMeta={uploadMeta}
                formatPortalFileSize={formatPortalFileSize}
                portalDocumentValueLabel={portalDocumentValueLabel}
                t={t}
                onOpenPreview={onOpenPreview}
                onDownload={onDownload}
              />
            );
          })}
        </div>
      )}
    </Section>
  );
}
