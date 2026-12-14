import type { ComponentProps } from "react";

import type { Lang } from "@/lib/i18n";
import { downloadDocumentFile, type DocumentComplianceKind } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";

import { errorText } from "../../model/lead-wizard-helpers";
import type { Tx } from "../../model/lead-wizard-types";
import { LeadPayerDeclarationSection, LeadPayerSignatureFlow } from "../lead-payer-section";
import { sortWizardDocumentsNewestFirst } from "../lead-wizard-document-metadata";
import { WizardDocumentRows } from "./wizard-document-rows";

export type WizardPayerDeclarationProps = Omit<
  ComponentProps<typeof LeadPayerDeclarationSection>,
  "amlPartOnly" | "amlPartHidden" | "canEdit" | "errorText" | "onOpenPayerDocument"
> & {
  documents: DocumentItem[];
  onOpenDocument: (document: DocumentItem) => void;
  onShowError: (error: unknown) => void;
};

export function WizardPayerDeclarationSection({
  documents,
  onOpenDocument,
  onShowError,
  amlPartOnly,
  tx,
  ...rest
}: WizardPayerDeclarationProps & { amlPartOnly: boolean }) {
  return (
    <LeadPayerDeclarationSection
      {...rest}
      tx={tx}
      canEdit
      amlPartHidden
      amlPartOnly={amlPartOnly}
      onOpenPayerDocument={(documentId, title) => {
        const document = documents.find((item) => item.id === documentId);
        if (document) onOpenDocument(document);
        else void downloadDocumentFile(documentId, `${title}.pdf`).catch(onShowError);
      }}
      errorText={(nextError) => errorText(nextError, tx)}
    />
  );
}

export type WizardPayerSignatureFlowProps = {
  leadId: string;
  packagePanel: boolean;
  demoChecks?: readonly string[];
  singleOrderDocuments: DocumentItem[];
  frameworkContractDocuments: DocumentItem[];
  inheritedContract: boolean;
  status: ComponentProps<typeof LeadPayerSignatureFlow>["status"];
  costAssumptionDocuments: DocumentItem[];
  allDocuments: DocumentItem[];
  disabled: boolean;
  canEditPayerLink: boolean;
  payerPackageRefreshKey: string;
  lang: Lang;
  busy: string | null;
  tx: Tx;
  onSignatureEnabled: (enabled: boolean) => void;
  onOpenDocument: (document: DocumentItem) => void;
  onDownloadDocument: (document: DocumentItem) => void;
  onSignDocument: (documentId: string, kind: DocumentComplianceKind) => void;
  onDeleteDocument: (document: DocumentItem) => void;
  onReloadPayer: () => void;
  onRefreshDocuments: () => void;
  onShowError: (error: unknown) => void;
};

export function WizardPayerSignatureFlow({
  leadId,
  packagePanel,
  demoChecks,
  singleOrderDocuments,
  frameworkContractDocuments,
  inheritedContract,
  status,
  costAssumptionDocuments,
  allDocuments,
  disabled,
  canEditPayerLink,
  payerPackageRefreshKey,
  lang,
  busy,
  tx,
  onSignatureEnabled,
  onOpenDocument,
  onDownloadDocument,
  onSignDocument,
  onDeleteDocument,
  onReloadPayer,
  onRefreshDocuments,
  onShowError,
}: WizardPayerSignatureFlowProps) {
  return (
    <LeadPayerSignatureFlow
      leadId={leadId}
      sequenceHidden
      demoChecks={demoChecks}
      signatureDocumentId={sortWizardDocumentsNewestFirst(singleOrderDocuments)[0]?.id
        ?? (inheritedContract ? undefined : sortWizardDocumentsNewestFirst(frameworkContractDocuments)[0]?.id)}
      status={status}
      documents={costAssumptionDocuments}
      disabled={disabled}
      canGenerate
      tx={tx}
      errorText={(nextError) => errorText(nextError, tx)}
      onChanged={onRefreshDocuments}
      payerPackage={{
        panel: packagePanel,
        canEdit: canEditPayerLink,
        refreshKey: payerPackageRefreshKey,
        onState: (state) => onSignatureEnabled(state.signature_enabled),
        onOpenDocument: (documentId, title) => {
          const document = allDocuments.find((item) => item.id === documentId);
          if (document) onOpenDocument(document);
          else void downloadDocumentFile(documentId, `${title}.pdf`).catch(onShowError);
        },
        onChanged: () => {
          onReloadPayer();
          onRefreshDocuments();
        },
      }}
      renderDocuments={(items) => (
        <WizardDocumentRows
          documents={items}
          complianceKind="cost_coverage_declaration"
          emptyLabel=""
          lang={lang}
          busy={busy}
          disabled={disabled}
          tx={tx}
          onOpen={onOpenDocument}
          onDownload={onDownloadDocument}
          onSign={(document, kind) => onSignDocument(document.id, kind)}
          onDelete={onDeleteDocument}
          onChanged={() => {
            onReloadPayer();
            onRefreshDocuments();
          }}
        />
      )}
    />
  );
}
