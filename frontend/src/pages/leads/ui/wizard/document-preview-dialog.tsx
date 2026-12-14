import {
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  FileCheck2,
  LoaderCircle,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Lang } from "@/lib/i18n";
import { trackSessionWindow } from "@/lib/session-bound-resources";
import {
  documentPreviewSandbox,
  type DocumentComplianceKind,
} from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { DetachDocumentButton } from "@/pages/documents/ui/floating-viewer/detach-document-button";
import { ZoomableImage } from "@/pages/documents/ui/floating-viewer/zoomable-image";
import { PaperSignatureConfirmButton } from "@/pages/documents/ui/paper-signature-confirm";
import { SignatureDocumentPreview } from "@/pages/documents/ui/signature-document-preview";

import { PAYER_SECTION_ID } from "../../model/lead-payer";
import {
  wizardDocumentFilename,
  wizardSignatureErrorText,
} from "../../model/lead-wizard-helpers";
import {
  AUTHORITY_JUMP,
  PREVIEW_JUMP_PAYER,
  PREVIEW_JUMP_RISK,
  RISK_ASSESSMENT_SECTION_ID,
  ignoreDocumentPreviewReady,
  type Tx,
  type ValidationIssue,
  type WizardDocumentPreview,
} from "../../model/lead-wizard-types";
import {
  canSignWizardDocument,
  signatureNeedsProof,
} from "../../model/wizard-document-signing";
import { LeadWizardDocumentMetadata } from "../lead-wizard-document-metadata";
import { StateMark, type WizardSignatureJump } from "./wizard-form-controls";

export type DocumentPreviewDialogProps = {
  documentPreview: WizardDocumentPreview;
  previewedDocument: DocumentItem | undefined;
  previewList: readonly DocumentItem[] | null;
  previewPage: { index: number; total: number } | null;
  previewCurrentVersion: boolean;
  previewComplianceKind: DocumentComplianceKind | null;
  previewDocumentSigned: boolean;
  documentPreviewError: string;
  documentPreviewJump: string | null;
  goToPayerLabel: string;
  identityConfirmBlocked: string | null;
  signatureEnabled: boolean | null;
  busy: string | null;
  isBusy: boolean;
  lang: Lang;
  tx: Tx;
  paperSignatureBlocker: (document: Pick<DocumentItem, "generated_template_id" | "terms_current">) => string | null;
  signatureErrorJump: WizardSignatureJump;
  onClose: () => void;
  onPagePreview: (delta: -1 | 1) => void;
  onSetPreviewError: (message: string) => void;
  onDownloadDocument: (document: DocumentItem) => void;
  onRefreshDocuments: () => void;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
  onOpenRepresentativeIdData: (contactId: string, focus?: "authority" | null) => void;
  onSignContract: (documentId: string) => void;
  onSignDocument: (documentId: string, kind: DocumentComplianceKind) => void;
};

export function DocumentPreviewDialog({
  documentPreview,
  previewedDocument,
  previewList,
  previewPage,
  previewCurrentVersion,
  previewComplianceKind,
  previewDocumentSigned,
  documentPreviewError,
  documentPreviewJump,
  goToPayerLabel,
  identityConfirmBlocked,
  signatureEnabled,
  busy,
  isBusy,
  lang,
  tx,
  paperSignatureBlocker,
  signatureErrorJump,
  onClose,
  onPagePreview,
  onSetPreviewError,
  onDownloadDocument,
  onRefreshDocuments,
  onOpenValidationIssue,
  onOpenRepresentativeIdData,
  onSignContract,
  onSignDocument,
}: DocumentPreviewDialogProps) {
  return (
    <Dialog
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <DialogContent
        className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[min(calc(var(--vvh,100vw)-2rem-var(--safe-area-left)-var(--safe-area-right)),84rem)] sm:max-w-[84rem]"
      >
        <DialogHeader className="shrink-0 border-b border-border px-4 py-3 pr-14 sm:px-5 sm:pr-14">
          <div className="flex min-w-0 items-center justify-between gap-3">
            <div className="min-w-0">
              <DialogTitle title={documentPreview.title} className="line-clamp-2 break-words text-sm [overflow-wrap:anywhere] sm:text-base">
                {documentPreview.title ?? tx("Просмотр документа", "Dokumentvorschau")}
              </DialogTitle>
              <DialogDescription className="sr-only">
                {tx("Просмотр документа и действия с ним", "Dokumentvorschau und Dokumentaktionen")}
              </DialogDescription>
              {previewedDocument ? (
                <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                  <LeadWizardDocumentMetadata document={previewedDocument} lang={lang} />
                </div>
              ) : null}
            </div>
            <div className="flex shrink-0 items-center gap-1">
              {previewPage ? (
                <div className="mr-2 flex items-center gap-1" data-testid="lead-document-preview-pager">
                  <Button type="button" variant="outline" size="icon-sm" className="pointer-coarse:min-h-11 pointer-coarse:min-w-11" title={tx("Предыдущий", "Vorheriges")} aria-label={tx("Предыдущий", "Vorheriges")} disabled={isBusy} onClick={() => onPagePreview(-1)}>
                    <ChevronLeft aria-hidden="true" className="size-3.5" />
                  </Button>
                  <span className="min-w-12 text-center text-xs tabular-nums text-muted-foreground">{previewPage.index + 1} / {previewPage.total}</span>
                  <Button type="button" variant="outline" size="icon-sm" className="pointer-coarse:min-h-11 pointer-coarse:min-w-11" title={tx("Следующий", "Nächstes")} aria-label={tx("Следующий", "Nächstes")} disabled={isBusy} onClick={() => onPagePreview(1)}>
                    <ChevronRight aria-hidden="true" className="size-3.5" />
                  </Button>
                </div>
              ) : null}
              <DetachDocumentButton
                documentId={documentPreview.id}
                title={documentPreview.title}
                list={previewList?.map((item) => ({ id: item.id, title: wizardDocumentFilename(item) }))}
                onDetached={onClose}
              />
              {documentPreview.kind === "pdf" ? (
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  title={tx("Открыть PDF в новой вкладке", "PDF in neuem Tab öffnen")}
                  aria-label={tx("Открыть PDF в новой вкладке", "PDF in neuem Tab öffnen")}
                  onClick={() => {
                    onSetPreviewError("");
                    const previewWindow = window.open(documentPreview.url, "_blank");
                    if (previewWindow) {
                      previewWindow.opener = null;
                      trackSessionWindow(previewWindow);
                      return;
                    }
                    onSetPreviewError(tx(
                      "Браузер заблокировал новую вкладку. Разрешите всплывающие окна или скачайте PDF.",
                      "Der Browser hat den neuen Tab blockiert. Erlauben Sie Pop-ups oder laden Sie die PDF-Datei herunter.",
                    ));
                  }}
                >
                  <ExternalLink aria-hidden="true" className="size-3.5" />
                </Button>
              ) : null}
              <Button
                type="button"
                variant="outline"
                size="icon-sm"
                title={tx("Скачать файл", "Datei herunterladen")}
                aria-label={tx("Скачать файл", "Datei herunterladen")}
                aria-busy={busy === `download-${documentPreview.id}`}
                disabled={isBusy || !previewedDocument}
                onClick={() => { if (previewedDocument) onDownloadDocument(previewedDocument); }}
              >
                {busy === `download-${documentPreview.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Download aria-hidden="true" className="size-3.5" />}
              </Button>
            </div>
          </div>
        </DialogHeader>
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden bg-muted/30">
          {previewedDocument && previewCurrentVersion && canSignWizardDocument(previewedDocument) && documentPreview.kind !== "image" ? (
            <div className="shrink-0 px-3 pt-3">
              {signatureEnabled === false ? (
                <p className="text-xs leading-5 text-amber-800 dark:text-amber-300" data-testid="lead-wizard-esign-disabled">
                  {tx("Электронная подпись отключена — используйте бумажную подпись", "Elektronische Signatur ist deaktiviert – bitte die Unterschrift auf Papier verwenden")}
                </p>
              ) : (
                <DocumentSignatureAction documentId={previewedDocument.id} title={wizardDocumentFilename(previewedDocument)} signed={previewDocumentSigned} onDone={onRefreshDocuments} />
              )}
            </div>
          ) : null}
          {documentPreview.kind === "image" ? (
            <ZoomableImage key={documentPreview.url} src={documentPreview.url} alt={documentPreview.title} tx={tx} />
          ) : documentPreview.kind === "pdf" ? (
            <SignatureDocumentPreview
              documentId={documentPreview.id}
              onReady={ignoreDocumentPreviewReady}
            />
          ) : (
            <iframe
              title={documentPreview.title}
              src={documentPreview.url}
              sandbox={documentPreviewSandbox(documentPreview.contentType)}
              className="m-3 min-h-0 flex-1 border border-border bg-white"
            />
          )}
        </div>
        {documentPreviewError ? (
          <div role="alert" className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 border-t border-destructive/20 bg-destructive/10 px-4 py-2 text-xs text-destructive sm:px-5">
            <span className="min-w-0 flex-1">{documentPreviewError}</span>
            {documentPreviewJump ? (
              <Button
                type="button"
                variant="outline"
                size="xs"
                data-testid="lead-document-preview-jump"
                onClick={() => {
                  const target = documentPreviewJump;
                  onClose();
                  if (target === PREVIEW_JUMP_RISK) {
                    onOpenValidationIssue({ key: "risk-assessment", step: "payer_compliance", message: "", fieldId: RISK_ASSESSMENT_SECTION_ID });
                  } else if (target === PREVIEW_JUMP_PAYER) {
                    onOpenValidationIssue({ key: "payer-declaration", step: "payer_compliance", message: "", fieldId: PAYER_SECTION_ID });
                  } else if (target) {
                    const authority = target.endsWith(AUTHORITY_JUMP);
                    onOpenRepresentativeIdData(authority ? target.slice(0, -AUTHORITY_JUMP.length) : target, authority ? "authority" : null);
                  }
                }}
              >
                {documentPreviewJump === PREVIEW_JUMP_RISK
                  ? tx("Перейти к оценке риска", "Zur Risikobewertung")
                  : documentPreviewJump === PREVIEW_JUMP_PAYER
                    ? goToPayerLabel
                    : documentPreviewJump.endsWith(AUTHORITY_JUMP)
                      ? tx("Загрузить подтверждение полномочий", "Vertretungsnachweis hochladen")
                      : tx("Перейти к данным документа", "Zu den Ausweisdaten")}
              </Button>
            ) : null}
          </div>
        ) : null}
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-t border-border px-4 py-3 sm:px-5">
          {previewComplianceKind ? (
            <span role="status">
              <StateMark
                done={previewDocumentSigned}
                label={!previewCurrentVersion && !previewDocumentSigned ? tx("Архивная версия", "Archivierte Version")
                  : previewComplianceKind === "identity"
                    ? previewDocumentSigned ? tx("Проверен", "Geprüft") : tx("Ожидает проверки", "Prüfung offen")
                    : previewDocumentSigned ? tx("Подписан", "Unterzeichnet") : tx("Ожидает подписи", "Unterschrift offen")}
              />
            </span>
          ) : null}
          <div className="ml-auto flex flex-wrap justify-end gap-2">
            <Button type="button" variant="outline" size="sm" onClick={onClose}>
              {tx("К документам", "Zur Dokumentenliste")}
            </Button>
            {previewedDocument && previewCurrentVersion && previewComplianceKind && !previewDocumentSigned
              && signatureNeedsProof(previewedDocument, previewComplianceKind) ? (
              <PaperSignatureConfirmButton
                documentId={previewedDocument.id}
                title={wizardDocumentFilename(previewedDocument)}
                lang={lang}
                size="sm"
                disabled={isBusy || Boolean(paperSignatureBlocker(previewedDocument))}
                errorText={(error) => wizardSignatureErrorText(error, tx)}
                errorAction={(error) => {
                  const jump = signatureErrorJump(error);
                  return jump ? { ...jump, onClick: () => { onClose(); jump.onClick(); } } : null;
                }}
                onDone={() => {
                  onClose();
                  onRefreshDocuments();
                }}
              />
            ) : previewedDocument && previewCurrentVersion && previewComplianceKind && !previewDocumentSigned ? (
              <Button
                type="button"
                size="sm"
                disabled={isBusy || (previewComplianceKind === "identity" && Boolean(identityConfirmBlocked))}
                title={previewComplianceKind === "identity" ? identityConfirmBlocked ?? undefined : undefined}
                aria-busy={busy === `sign-${previewedDocument.id}`}
                onClick={() => {
                  if (previewComplianceKind === "framework_contract") onSignContract(previewedDocument.id);
                  else onSignDocument(previewedDocument.id, previewComplianceKind);
                }}
              >
                {busy === `sign-${previewedDocument.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FileCheck2 aria-hidden="true" className="size-3.5" />}
                {busy === `sign-${previewedDocument.id}`
                  ? tx("Подтверждение…", "Wird bestätigt…")
                  : previewComplianceKind === "identity" ? tx("Подтвердить документ", "Dokument bestätigen") : tx("Подтвердить подпись", "Unterschrift bestätigen")}
              </Button>
            ) : null}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
