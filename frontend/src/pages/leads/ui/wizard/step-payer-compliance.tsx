import {
  Check,
  CircleAlert,
  Fingerprint,
  ScanSearch,
  ShieldCheck,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import type { Lang } from "@/lib/i18n";
import { downloadDocumentFile, type DocumentComplianceKind } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";

import { moveLeadPortalUpload, type LeadPortalIntake } from "../../data/lead-portal-intake-api";
import {
  enhancedCheckRequirementLabel,
  enhancedCheckTitle,
} from "../../model/enhanced-check";
import { enhancedFundsProofOutstanding } from "../../model/lead-gwg-statements";
import { errorText } from "../../model/lead-wizard-helpers";
import {
  ENHANCED_CHECK_SECTION_ID,
  RISK_ASSESSMENT_SECTION_ID,
  WIZARD_DOCUMENT_SECTION_CLASS,
  type Tx,
  type WizardDocumentKind,
} from "../../model/lead-wizard-types";
import type { useLeadIdentificationStatus } from "../../model/use-lead-identification-status";
import type { useLeadPayerDeclaration } from "../../model/use-lead-payer-declaration";
import type { useLeadPayerLink } from "../../model/use-lead-payer-link";
import type { useLeadRiskAssessment } from "../../model/use-lead-risk-assessment";
import { LeadGwgStatements } from "../lead-gwg-statements";
import { LeadIdentificationStatus } from "../lead-identification-status";
import { LeadPayerPapersHint } from "../lead-payer-papers-hint";
import { LeadRiskAssessmentPanel } from "../lead-risk-assessment-panel";
import { WizardLoadError } from "../wizard-load-error";
import { WizardDocumentRows } from "./wizard-document-rows";
import { Section } from "./wizard-form-controls";
import {
  WizardPayerDeclarationSection,
  type WizardPayerDeclarationProps,
} from "./wizard-payer-sections";

export type StepPayerComplianceProps = {
  leadId: string | null;
  lang: Lang;
  tx: Tx;
  busy: string | null;
  isBusy: boolean;
  canReviewPortalUploads: boolean;
  payer: ReturnType<typeof useLeadPayerDeclaration>;
  payerLink: ReturnType<typeof useLeadPayerLink>;
  payerDeclarationProps: WizardPayerDeclarationProps | null;
  risk: ReturnType<typeof useLeadRiskAssessment>;
  riskAskedBlocks: readonly string[] | undefined;
  identification: ReturnType<typeof useLeadIdentificationStatus>;
  portalIntake: LeadPortalIntake | null;
  amlRequired: boolean;
  amlSigned: boolean;
  amlRequiredText: string;
  amlHints: string[];
  wizardDocuments: Record<WizardDocumentKind, DocumentItem[]>;
  onOpenAmlSheet: () => void;
  onOpenDocument: (document: DocumentItem) => void;
  onDownloadDocument: (document: DocumentItem) => void;
  onSignDocument: (documentId: string, kind: DocumentComplianceKind) => void;
  onDeleteDocument: (document: DocumentItem) => void;
  onRefreshDocuments: () => void;
  onReloadStep1Portal: () => Promise<unknown>;
  onClearError: () => void;
  onShowError: (error: unknown) => void;
};

export function StepPayerCompliance({
  leadId,
  lang,
  tx,
  busy,
  isBusy,
  canReviewPortalUploads,
  payer,
  payerLink,
  payerDeclarationProps,
  risk,
  riskAskedBlocks,
  identification,
  portalIntake,
  amlRequired,
  amlSigned,
  amlRequiredText,
  amlHints,
  wizardDocuments,
  onOpenAmlSheet,
  onOpenDocument,
  onDownloadDocument,
  onSignDocument,
  onDeleteDocument,
  onRefreshDocuments,
  onReloadStep1Portal,
  onClearError,
  onShowError,
}: StepPayerComplianceProps) {
  const riskErrorBanner = risk.error ? (
    <WizardLoadError
      message={tx("Не удалось загрузить оценку риска", "Risikobewertung konnte nicht geladen werden")}
      detail={errorText(risk.error, tx)}
      onRetry={() => void risk.controller.reload()}
      tx={tx}
      testId="lead-risk-assessment-load-error"
    />
  ) : null;

  return (
    <section className="min-w-0 space-y-2.5">
      {leadId ? (
        <LeadPayerPapersHint
          leadId={leadId}
          tx={tx}
          predate={payer.data?.status?.identification?.papers_predate_payer ?? false}
        />
      ) : null}
      {payerDeclarationProps ? (
        <WizardPayerDeclarationSection {...payerDeclarationProps} amlPartOnly={false} />
      ) : null}
      {leadId ? (
        <div id={RISK_ASSESSMENT_SECTION_ID} tabIndex={-1} className="focus:outline-none">
          {riskErrorBanner ? (
            risk.assessment ? riskErrorBanner : (
              <Section icon={ShieldCheck} className={WIZARD_DOCUMENT_SECTION_CLASS} title={tx("Оценка риска", "Risikobewertung")}>
                {riskErrorBanner}
              </Section>
            )
          ) : null}
          <LeadRiskAssessmentPanel
            assessment={risk.assessment}
            controller={risk.controller}
            tx={tx}
            disabled={isBusy}
            compactByDefault
          />
        </div>
      ) : null}
      <div
        id={ENHANCED_CHECK_SECTION_ID}
        tabIndex={-1}
        className="focus:outline-none"
        data-testid="lead-wizard-enhanced-check-section"
        data-required={amlRequired ? "true" : "false"}
      >
        <Section
          icon={ScanSearch}
          className={WIZARD_DOCUMENT_SECTION_CLASS}
          title={(
            <span className="flex flex-wrap items-center gap-2" data-testid="lead-wizard-enhanced-check-status">
              <span className="text-sm font-semibold text-foreground">{enhancedCheckTitle(tx)}</span>
              <StatusChip tone={amlSigned ? "success" : amlRequired ? "error" : "neutral"} className="whitespace-normal">
                {amlSigned ? <Check aria-hidden="true" /> : <ShieldCheck aria-hidden="true" />}
                {amlSigned ? tx("Выполнено", "Erledigt") : enhancedCheckRequirementLabel(amlRequired, tx)}
              </StatusChip>
            </span>
          )}
          accessory={(
            <Button
              type="button"
              variant={amlRequired && !amlSigned ? "default" : "outline"}
              size="sm"
              className="h-8 rounded-lg"
              disabled={isBusy}
              onClick={onOpenAmlSheet}
            >
              <ShieldCheck className="size-3.5" />
              {wizardDocuments.enhanced_due_diligence.length > 0
                ? tx("Создать новую версию", "Neue Version erstellen")
                : tx("Заполнить проверку", "Prüfung ausfüllen")}
            </Button>
          )}
        >
          <div className="flex flex-wrap items-center gap-2">
            {amlRequired && !amlSigned && amlRequiredText ? <p className="text-xs leading-5 text-rose-700 dark:text-rose-300">{amlRequiredText}</p> : null}
            {amlHints.map((hint) => (
              <StatusChip key={hint} tone="warning" data-testid="lead-wizard-enhanced-check-hint">
                <CircleAlert aria-hidden="true" />
                <span>{hint}</span>
              </StatusChip>
            ))}
            {amlRequired && enhancedFundsProofOutstanding(portalIntake?.enhanced_details) ? (
              <StatusChip tone="warning" data-testid="lead-wizard-self-funds-proof-missing">
                <CircleAlert aria-hidden="true" />
                <span>{tx(
                  "Подтверждение источника средств пациента ещё не загружено",
                  "Der Nachweis der Herkunft der Mittel des Patienten fehlt noch",
                )}</span>
              </StatusChip>
            ) : null}
          </div>
          <WizardDocumentRows
            documents={wizardDocuments.enhanced_due_diligence}
            complianceKind="enhanced_due_diligence"
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onSign={(document, kind) => onSignDocument(document.id, kind)}
            onDelete={onDeleteDocument}
            onChanged={onRefreshDocuments}
          />
        </Section>
      </div>
      {leadId ? (
        <Section
          icon={Fingerprint}
          className={WIZARD_DOCUMENT_SECTION_CLASS}
          title={tx("Идентификация и сведения по GwG", "Identifizierung & GwG-Angaben")}
        >
          {identification.error ? (
            <WizardLoadError
              message={tx("Не удалось загрузить статус идентификации", "Identifizierungsstatus konnte nicht geladen werden")}
              detail={errorText(identification.error, tx)}
              onRetry={() => void identification.reload()}
              tx={tx}
              testId="lead-identification-load-error"
            />
          ) : null}
          <LeadIdentificationStatus
            identification={identification}
            canEdit
            disabled={isBusy}
            tx={tx}
            errorText={(nextError) => errorText(nextError, tx)}
            paymentRoute={portalIntake?.billing ?? null}
          />
          <LeadGwgStatements
            intake={portalIntake}
            defaultOpen={false}
            onDownloadDocument={(document) => void downloadDocumentFile(document.id, document.file_name).catch(onShowError)}
            onMoveDocument={canReviewPortalUploads && leadId ? (document, target) => {
              onClearError();
              void moveLeadPortalUpload(leadId, document.id, target.kind, target.representativeId)
                .then(() => onReloadStep1Portal())
                .catch(onShowError);
            } : undefined}
            payer={payer.data?.declaration ?? null}
            payerLink={payerLink.data}
            askedBlocks={riskAskedBlocks}
            tx={tx}
            lang={lang}
          />
        </Section>
      ) : null}
    </section>
  );
}
