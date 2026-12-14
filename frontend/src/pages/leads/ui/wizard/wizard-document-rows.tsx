import { useContext, useState, type ReactNode } from "react";
import {
  Archive,
  Download,
  Eye,
  FileCheck2,
  FileText,
  History,
  LoaderCircle,
  Trash2,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { CountBadge, checkboxClass, tokens } from "@/components/ui-shell";
import { uiText, type Lang } from "@/lib/i18n";
import { useCan } from "@/lib/permissions";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import type { DocumentComplianceKind } from "@/pages/documents/data/document-api";
import { isUnspecificDocumentArt } from "@/pages/documents/model/document-model";
import type { DocumentItem } from "@/pages/documents/model/types";
import { BulkClassifyBar, BulkClassifyDialog } from "@/pages/documents/ui/bulk-classify-dialog";
import { DocumentReviewStatus } from "@/pages/documents/ui/document-review-status";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { ConsentChoiceChangedNote, PaperSignatureConfirmButton } from "@/pages/documents/ui/paper-signature-confirm";

import {
  wizardDocumentFilename,
  wizardDocumentPreviewKind,
  wizardSignatureErrorText,
} from "../../model/lead-wizard-helpers";
import type { Tx } from "../../model/lead-wizard-types";
import {
  canSignWizardDocument,
  documentSignedFor,
  inLeadIntakeSigningPackage,
  signatureNeedsProof,
} from "../../model/wizard-document-signing";
import { LeadPackageSignatureMark } from "../lead-signing-package-panel";
import {
  LeadWizardDocumentMetadata,
  sortWizardDocumentsNewestFirst,
  wizardArchivedDocumentTitle,
  wizardDocumentIsArchived,
} from "../lead-wizard-document-metadata";
import { WizardDocumentRowError } from "../wizard-document-row-error";
import { rememberPreviewList } from "./document-preview-list";
import { StateMark, WizardSignatureJumpContext } from "./wizard-form-controls";

export function consentChoiceDocument(document: DocumentItem) {
  return ["privacy_consents", "consent_data_release_child", "consent_data_release_single"]
    .includes(document.generated_template_id ?? "");
}

export function WizardDocumentRows({
  documents,
  complianceKind,
  showSignatureStatus: showSignatureStatusProp,
  emptyLabel,
  lang,
  busy,
  disabled,
  tx,
  onOpen,
  onDownload,
  onSign,
  onDelete,
  onChanged,
  documentNote,
  signBlockedReason: signBlockedReasonProp,
  renderPaperSignature,
  selectable: selectableProp,
}: {
  documents: DocumentItem[];
  complianceKind?: DocumentComplianceKind;
  showSignatureStatus?: boolean;
  emptyLabel: string;
  lang: Lang;
  busy: string | null;
  disabled: boolean;
  tx: Tx;
  onOpen: (document: DocumentItem) => void;
  onDownload: (document: DocumentItem) => void;
  onSign?: (document: DocumentItem, kind: DocumentComplianceKind) => void;
  onDelete: (document: DocumentItem) => void;
  onChanged?: () => void;
  documentNote?: (document: DocumentItem) => ReactNode;
  signBlockedReason?: string | null;
  renderPaperSignature?: (document: DocumentItem) => ReactNode;
  selectable?: boolean;
}) {
  const showSignatureStatus = showSignatureStatusProp ?? true;
  const signBlockedReason = signBlockedReasonProp ?? null;
  const selectable = selectableProp ?? false;
  const signatureJump = useContext(WizardSignatureJumpContext);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [protectedDocumentIds, setProtectedDocumentIds] = useState<Set<string>>(() => new Set());
  const canClassify = useCan("documents.manage") && selectable;
  const [selectedIds, setSelectedIds] = useState<ReadonlySet<string>>(() => new Set());
  const [classifyOpen, setClassifyOpen] = useState(false);
  if (documents.length === 0) {
    return emptyLabel ? <p className="text-xs text-muted-foreground">{emptyLabel}</p> : null;
  }
  const sortedDocuments = sortWizardDocumentsNewestFirst(documents);
  const latestDocuments = sortedDocuments.filter((document) => document.is_latest_version && !wizardDocumentIsArchived(document));
  const archivedDocuments = sortedDocuments.filter((document) => !document.is_latest_version || wizardDocumentIsArchived(document));
  const archiveHasPutAside = archivedDocuments.some(wizardDocumentIsArchived);
  const selectedDocuments = canClassify ? latestDocuments.filter((document) => selectedIds.has(document.id)) : [];
  const toggleSelected = (id: string, checked: boolean) => setSelectedIds((current) => {
    const next = new Set(current);
    if (checked) next.add(id);
    else next.delete(id);
    return next;
  });

  const renderDocument = (document: DocumentItem, archived: boolean) => {
    const signed = documentSignedFor(document, complianceKind);
    const putAside = wizardDocumentIsArchived(document);
    const title = putAside ? wizardArchivedDocumentTitle(document) : wizardDocumentFilename(document);
    return (
      <div
        key={document.id}
        className={cn(
          "grid grid-cols-[1rem_minmax(0,1fr)] items-start gap-x-2 gap-y-1 px-2.5 py-2 sm:grid-cols-[1rem_minmax(0,1fr)_auto]",
          archived && "[content-visibility:auto] [contain-intrinsic-size:auto_56px]",
        )}
        data-document-row={document.id}
        data-document-archived={putAside ? "true" : undefined}
      >
        {archived
          ? <History aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
          : canClassify
            ? <input type="checkbox" aria-label={title} checked={selectedIds.has(document.id)} disabled={disabled} onChange={(event) => toggleSelected(document.id, event.target.checked)} className={cn(checkboxClass, "mt-0.5")} data-document-select={document.id} />
            : <FileText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />}
        <div className="min-w-0 flex-1">
          <button
            type="button"
            title={title}
            disabled={disabled}
            className="block max-w-full truncate text-left text-sm font-medium text-foreground underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50"
            onClick={() => { rememberPreviewList(latestDocuments); onOpen(document); }}
          >
            {title}
          </button>
          <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
            <LeadWizardDocumentMetadata document={document} lang={lang} />
            {canClassify && !archived && !isUnspecificDocumentArt(document.art) ? (
              <Badge variant="outline" className="text-[11px] font-normal" data-document-type={document.id}>
                {localizeDocumentCode(document.art, (key) => uiText(key, lang))}
              </Badge>
            ) : null}
            {documentNote?.(document)}
            {!archived && !putAside && document.terms_current === false ? (
              <Badge
                variant="outline"
                className="border-amber-300 bg-amber-50 text-[11px] font-semibold text-amber-800 dark:border-amber-700 dark:bg-amber-950/40 dark:text-amber-200"
                title={document.generated_template_id === "framework_contract"
                  ? tx("Платящий родитель изменился после создания договора — создайте новую версию", "Der zahlende Elternteil wurde nach der Erstellung geändert – neue Version erstellen")
                  : tx("Заказ изменился после создания документа — создайте новую версию", "Der Auftrag wurde nach der Erstellung geändert – neue Version erstellen")}
                data-testid={`lead-document-outdated-${document.id}`}
              >
                {document.generated_template_id === "order_cost_estimate" ? tx("Устарела", "Veraltet") : tx("Устарел", "Veraltet")}
              </Badge>
            ) : null}
            {putAside ? (
              <Badge variant="outline" className="border-border/70 bg-muted/40 text-[11px] font-normal text-muted-foreground" data-testid={`lead-document-archived-${document.id}`}>
                {tx("архив", "Archiv")}
              </Badge>
            ) : archived ? (
              <Badge variant="outline" className="font-mono text-[11px]">
                {tx("Версия", "Version")} {document.version_number}
              </Badge>
            ) : renderPaperSignature ? (
              renderPaperSignature(document)
            ) : complianceKind && !signed && onSign && signatureNeedsProof(document, complianceKind) ? (
              <PaperSignatureConfirmButton
                documentId={document.id}
                title={wizardDocumentFilename(document)}
                lang={lang}
                disabled={disabled || Boolean(signBlockedReason)}
                consentChoiceForm={consentChoiceDocument(document)}
                errorText={(error) => wizardSignatureErrorText(error, tx)}
                errorAction={signatureJump ?? undefined}
                onDone={() => {
                  setProtectedDocumentIds((current) => new Set(current).add(document.id));
                  onChanged?.();
                }}
              />
            ) : complianceKind && !signed && onSign ? (
              <Button
                type="button"
                variant="default"
                size="xs"
                aria-busy={busy === `sign-${document.id}`}
                disabled={disabled || Boolean(signBlockedReason)}
                title={signBlockedReason ?? undefined}
                onClick={() => onSign(document, complianceKind)}
              >
                {busy === `sign-${document.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FileCheck2 aria-hidden="true" className="size-3.5" />}
                {busy === `sign-${document.id}` ? tx("Подтверждение…", "Wird bestätigt…") : complianceKind === "identity" ? tx("Подтвердить документ", "Dokument bestätigen") : tx("Подтвердить подпись", "Unterschrift bestätigen")}
              </Button>
            ) : complianceKind && showSignatureStatus ? (
              <StateMark
                done={signed}
                label={complianceKind === "identity" ? signed ? tx("Проверен", "Geprüft") : tx("Ожидает проверки", "Prüfung offen") : signed ? tx("Подписан", "Unterzeichnet") : tx("Ожидает подписи", "Unterschrift offen")}
              />
            ) : null}
          </div>
          {!archived && ["privacy_information", "cost_estimate"].includes(document.generated_template_id ?? "") ? (
            <DocumentReviewStatus
              key={document.id}
              documentId={document.id}
              disabled={disabled}
              onProtected={() => setProtectedDocumentIds((current) => {
                if (current.has(document.id)) return current;
                const next = new Set(current);
                next.add(document.id);
                return next;
              })}
            />
          ) : null}
          {!archived && !putAside && !signed && !document.signed_at && signBlockedReason ? (
            <p className="mt-1 text-xs text-amber-800 dark:text-amber-300" data-testid={`lead-document-sign-blocked-${document.id}`}>
              {signBlockedReason}
            </p>
          ) : null}
          {!archived && !putAside && !signed && consentChoiceDocument(document) ? (
            <ConsentChoiceChangedNote documentId={document.id} lang={lang} className="mt-1" />
          ) : null}
          {!archived ? <WizardDocumentRowError documentId={document.id} /> : null}
        </div>
        <div className="col-start-2 flex items-center gap-1 sm:col-start-3 sm:row-start-1">
          {!archived && !putAside && inLeadIntakeSigningPackage(document) ? (
            document.terms_current !== false ? <LeadPackageSignatureMark document={document} /> : null
          ) : !archived && canSignWizardDocument(document) && document.terms_current !== false ? (
            <DocumentSignatureAction
              documentId={document.id}
              title={wizardDocumentFilename(document)}
              iconOnly
              disabled={disabled || Boolean(signBlockedReason)}
              signed={signed}
              onDone={() => {
                setProtectedDocumentIds((current) => {
                  if (current.has(document.id)) return current;
                  const next = new Set(current);
                  next.add(document.id);
                  return next;
                });
                onChanged?.();
              }}
            />
          ) : null}
          {wizardDocumentPreviewKind(document) ? (
            <Button type="button" variant="ghost" size="icon-sm" title={tx("Просмотреть", "Vorschau")} aria-label={tx("Просмотреть", "Vorschau")} disabled={disabled} onClick={() => { rememberPreviewList(latestDocuments); onOpen(document); }}>
              {busy === `preview-${document.id}` ? <LoaderCircle className="size-3.5 animate-spin" /> : <Eye className="size-3.5" />}
            </Button>
          ) : null}
          <Button type="button" variant="ghost" size="icon-sm" title={tx("Скачать", "Herunterladen")} aria-label={tx("Скачать", "Herunterladen")} disabled={disabled} onClick={() => onDownload(document)}>
            {busy === `download-${document.id}` ? <LoaderCircle className="size-3.5 animate-spin" /> : <Download className="size-3.5" />}
          </Button>
          {!archived && !document.deletion_protected && !protectedDocumentIds.has(document.id) ? (
            <Button type="button" variant="ghost" size="icon-sm" className="text-destructive hover:text-destructive" title={tx("Удалить", "Löschen")} aria-label={tx("Удалить", "Löschen")} disabled={disabled} onClick={() => onDelete(document)}>
              <Trash2 className="size-3.5" />
            </Button>
          ) : null}
        </div>
      </div>
    );
  };

  return (
    <div className="space-y-2">
      {canClassify && (latestDocuments.length > 1 || selectedDocuments.length > 0) ? (
        <div className="flex min-h-8 flex-wrap items-center gap-2">
          {latestDocuments.length > 1 ? (
            <label className="flex items-center gap-2 px-2.5 text-xs text-muted-foreground">
              <input
                type="checkbox"
                className={checkboxClass}
                checked={selectedDocuments.length === latestDocuments.length}
                disabled={disabled}
                onChange={(event) => setSelectedIds(event.target.checked ? new Set(latestDocuments.map((document) => document.id)) : new Set())}
              />
              {tx("Выбрать все", "Alle auswählen")}
            </label>
          ) : null}
          <BulkClassifyBar
            className="min-w-0 flex-1"
            count={selectedDocuments.length}
            disabled={disabled}
            onClassify={() => setClassifyOpen(true)}
            onClear={() => setSelectedIds(new Set())}
          />
        </div>
      ) : null}
      <div className="divide-y divide-border/70 border-y border-border/70">
        {latestDocuments.map((document) => renderDocument(document, false))}
      </div>
      {archivedDocuments.length > 0 ? (
        <div className={cn("overflow-hidden rounded-lg", tokens.surface.card)}>
          <button
            type="button"
            className="flex w-full items-center justify-between gap-3 px-3 py-2 text-left text-xs font-medium text-muted-foreground hover:bg-muted/50"
            aria-expanded={archiveOpen}
            onClick={() => setArchiveOpen((current) => !current)}
          >
            <span className="flex items-center gap-2">
              <Archive aria-hidden="true" className="size-3.5" />
              {archiveHasPutAside ? tx("Архив", "Archiv") : tx("Архив версий", "Versionsarchiv")}
            </span>
            <CountBadge>{archivedDocuments.length}</CountBadge>
          </button>
          {archiveOpen ? (
            <div className="divide-y divide-border/70 border-t border-border/70">
              {archivedDocuments.map((document) => renderDocument(document, true))}
            </div>
          ) : null}
        </div>
      ) : null}
      {canClassify && classifyOpen ? (
        <BulkClassifyDialog
          open
          documents={selectedDocuments}
          onOpenChange={setClassifyOpen}
          onApplied={(failedIds) => {
            setSelectedIds(new Set(failedIds));
            onChanged?.();
          }}
        />
      ) : null}
    </div>
  );
}
