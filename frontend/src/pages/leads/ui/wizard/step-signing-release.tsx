import {
  ArrowRight,
  Check,
  CircleCheckBig,
  ClipboardPlus,
} from "lucide-react";

import { checkboxClass } from "@/components/ui-shell";
import { StatusChip } from "@/components/ui/status-chip";
import type { LeadDetail } from "@/lib/api/types";
import { cn } from "@/lib/utils";
import type { DocumentItem } from "@/pages/documents/model/types";

import type { useLeadPayerDeclaration } from "../../model/use-lead-payer-declaration";
import { payerSignatureSequence } from "../../model/lead-payer";
import {
  readinessReasonStep,
  readinessReasonText,
  readinessStepLabel,
} from "../../model/lead-wizard-helpers";
import type { WizardStepStatus } from "../../model/lead-wizard-next-action";
import { WIZARD_ANCHOR_IDS } from "../../model/lead-wizard-steps";
import {
  FRAMEWORK_DOCUMENT_ID,
  ORDER_DOCUMENT_ID,
  STEPS,
  type CommercialDocumentKind,
  type StepId,
  type Tx,
  type ValidationIssue,
} from "../../model/lead-wizard-types";
import { LeadPayerPapersHint } from "../lead-payer-papers-hint";
import { sortWizardDocumentsNewestFirst } from "../lead-wizard-document-metadata";
import { WizardReleaseSignatures, type ReleaseSignatureItem } from "./step-release-signatures";
import { Section, StateMark } from "./wizard-form-controls";
import {
  WizardPayerSignatureFlow,
  type WizardPayerSignatureFlowProps,
} from "./wizard-payer-sections";

export type StepSigningReleaseProps = {
  lead: LeadDetail;
  leadId: string | null;
  step: StepId;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  draftIsMinor: boolean;
  isBusy: boolean;
  tx: Tx;
  payerData: ReturnType<typeof useLeadPayerDeclaration>["data"];
  payerSignatureFlowProps: WizardPayerSignatureFlowProps | null;
  demoSignatureChecks: readonly string[];
  signedPatient: boolean;
  signedAgency: boolean;
  inheritedContract: boolean;
  commercialDocuments: Record<CommercialDocumentKind, DocumentItem[]>;
  openBlockingReasons: readonly string[];
  quoteAndPrepaymentReady: boolean;
  quoteStateLabel: string;
  periodIssues: readonly ValidationIssue[];
  wizardStepStatuses: Record<StepId, WizardStepStatus>;
  completionBlockerCount: number;
  conversionReady: boolean;
  conversionConfirmed: boolean;
  onConversionConfirmedChange: (checked: boolean) => void;
  onNavigateToStep: (step: StepId) => void;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
  onOpenReadinessReason: (reason: string) => void;
};

export function StepSigningRelease({
  lead,
  leadId,
  step,
  leadConverted,
  isRepeatIntake,
  draftIsMinor,
  isBusy,
  tx,
  payerData,
  payerSignatureFlowProps,
  demoSignatureChecks,
  signedPatient,
  signedAgency,
  inheritedContract,
  commercialDocuments,
  openBlockingReasons,
  quoteAndPrepaymentReady,
  quoteStateLabel,
  periodIssues,
  wizardStepStatuses,
  completionBlockerCount,
  conversionReady,
  conversionConfirmed,
  onConversionConfirmedChange,
  onNavigateToStep,
  onOpenValidationIssue,
  onOpenReadinessReason,
}: StepSigningReleaseProps) {
  const payerRequired = Boolean(payerData?.status.cost_assumption.required);
  const payerSigned = Boolean(payerData?.status.cost_assumption.signed);
  const clientDemo = demoSignatureChecks.includes("order_signed_patient");
  const payerDemo = demoSignatureChecks.includes("cost_assumption_signed");
  const agencyDemo = demoSignatureChecks.includes("order_signed_agency");
  const agencyMaySign = payerSignatureSequence(payerData?.status).agency !== "blocked";
  const openDocumentRow = (fieldId: string) => onOpenValidationIssue({ key: `release-${fieldId}`, step: "order_docs", subtab: "docs", message: "", fieldId });
  const signatureItems: ReleaseSignatureItem[] = [
    {
      key: "client",
      label: signedPatient
        ? tx("Клиент подписал заказ", "Kunde hat den Auftrag unterzeichnet")
        : clientDemo
          ? tx("DEV · Клиент подписал тестовый заказ", "DEV · Kunde hat den Testauftrag unterzeichnet")
          : tx("Ожидается подпись клиента", "Unterschrift des Kunden ausstehend"),
      state: signedPatient ? "done" : clientDemo ? "demo" : "pending",
      onOpen: () => openDocumentRow(ORDER_DOCUMENT_ID),
    },
    ...(payerRequired ? [{
      key: "payer" as const,
      label: payerSigned
        ? tx("Плательщик подписал заявление о принятии расходов", "Zahler/in hat unterschrieben")
        : payerDemo
          ? tx("DEV · Тестовая подпись плательщика", "DEV · Testunterschrift der zahlenden Person")
          : tx("Ожидается заявление о принятии расходов", "Unterschrift der zahlenden Person ausstehend"),
      state: payerSigned ? "done" as const : payerDemo ? "demo" as const : "pending" as const,
      onOpen: () => onOpenValidationIssue({ key: "release-payer-signature", step: "signing_release", message: "", fieldId: WIZARD_ANCHOR_IDS.payerSigningFlow }),
    }] : []),
    {
      key: "agency",
      label: signedAgency
        ? tx("GMED подписал заказ", "GMED hat den Auftrag unterzeichnet")
        : agencyDemo
          ? tx("DEV · GMED подписал тестовый заказ", "DEV · GMED hat den Testauftrag unterzeichnet")
          : agencyMaySign
            ? tx("GMED: можно подписывать", "GMED: Unterschrift möglich")
            : tx("GMED: подпись пока недоступна", "GMED: Unterschrift noch gesperrt"),
      state: signedAgency ? "done" : agencyDemo ? "demo" : agencyMaySign ? "pending" : "blocked",
      onOpen: () => openDocumentRow(ORDER_DOCUMENT_ID),
    },
  ];
  const contractDocument = inheritedContract ? null : sortWizardDocumentsNewestFirst(commercialDocuments.framework_contract)[0] ?? null;
  const orderDocument = sortWizardDocumentsNewestFirst(commercialDocuments.single_order)[0] ?? null;
  const packageSource = (contractDocument && !contractDocument.signed_at ? contractDocument : null)
    ?? (orderDocument && !orderDocument.signed_at ? orderDocument : null)
    ?? contractDocument
    ?? orderDocument;
  const missingGroups = leadConverted ? [] : STEPS.flatMap((candidate) => {
    const reasons = openBlockingReasons.filter((reason) => readinessReasonStep(reason) === candidate.id);
    const quoteMissing = candidate.id === "order_docs" && !quoteAndPrepaymentReady
      && !lead.readiness.blocking_reasons.some((reason) => ["Quote is not accepted", "Required prepayment is not complete"].includes(reason));
    const stepPeriodIssues = periodIssues.filter((issue) => issue.step === candidate.id);
    const status = wizardStepStatuses[candidate.id];
    const stepOpen = lead.readiness.steps.length > 0 && candidate.id !== "signing_release"
      && status.kind !== "done" && status.kind !== "optional";
    if (!reasons.length && !quoteMissing && !stepPeriodIssues.length && !stepOpen) return [];
    return [{ candidate, status, reasons, quoteMissing, stepPeriodIssues }];
  });

  return (
    <section className="min-w-0 space-y-2.5">
      {leadId ? (
        <LeadPayerPapersHint
          leadId={leadId}
          tx={tx}
          predate={payerData?.status?.identification?.papers_predate_payer ?? false}
        />
      ) : null}

      <Section icon={isRepeatIntake ? CircleCheckBig : ClipboardPlus} title={isRepeatIntake ? tx("Завершение обращения", "Anfrage abschließen") : tx("Создание пациента", "Patient anlegen")}>
        <div id={WIZARD_ANCHOR_IDS.signingPackage} tabIndex={-1} className="space-y-3 focus:outline-none">
          <WizardReleaseSignatures
            items={signatureItems}
            packageDocumentId={packageSource?.id}
            disabled={isBusy}
            tx={tx}
            onOpenPackage={packageSource ? () => openDocumentRow(packageSource.id === contractDocument?.id ? FRAMEWORK_DOCUMENT_ID : ORDER_DOCUMENT_ID) : undefined}
          />
          {missingGroups.length > 0 ? (
            <div className="space-y-2">
              <div className="text-sm font-medium text-foreground">
                {tx("Что осталось заполнить", "Was noch fehlt")}{completionBlockerCount > 0 ? `: ${completionBlockerCount}` : ""}
              </div>
              <div data-testid="completion-blockers" className="wizard-review-list space-y-2">
                {missingGroups.map(({ candidate, status, reasons, quoteMissing, stepPeriodIssues }) => (
                  <div key={candidate.id}>
                    <button
                      type="button"
                      className="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none"
                      disabled={isBusy || candidate.id === step}
                      onClick={() => onNavigateToStep(candidate.id)}
                    >
                      <span className="min-w-0 text-sm font-medium text-foreground [overflow-wrap:anywhere]">{readinessStepLabel(candidate.id, tx, isRepeatIntake)}</span>
                      <span className="inline-flex shrink-0 items-center gap-2">
                        <StateMark
                          done={false}
                          label={status.kind === "waiting" ? status.srLabel : tx("Не завершено", "Noch offen")}
                        />
                        {candidate.id === step ? null : <ArrowRight aria-hidden="true" className="size-3.5 text-muted-foreground" />}
                      </span>
                    </button>
                    {reasons.length > 0 || stepPeriodIssues.length > 0 || quoteMissing ? (
                      <ul className="mt-1 list-disc space-y-1 pl-7 text-xs leading-5">
                        {reasons.map((reason) => (
                          <li key={reason}>
                            <button
                              type="button"
                              className="block text-left underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                              disabled={isBusy}
                              onClick={() => onOpenReadinessReason(reason)}
                            >
                              {readinessReasonText(reason, tx, draftIsMinor, lead.readiness, commercialDocuments.order_cost_estimate.length > 0)}
                            </button>
                          </li>
                        ))}
                        {stepPeriodIssues.map((issue) => (
                          <li key={issue.key}>
                            <button type="button" className="block text-left underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" disabled={isBusy} onClick={() => onOpenValidationIssue(issue)} data-testid={`completion-blocker-${issue.key}`}>
                              {issue.message}
                            </button>
                          </li>
                        ))}
                        {quoteMissing ? (
                          <li>
                            <button type="button" className="block text-left underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" disabled={isBusy} onClick={() => onOpenReadinessReason("Quote is not accepted")}>
                              {quoteStateLabel}
                            </button>
                          </li>
                        ) : null}
                      </ul>
                    ) : null}
                  </div>
                ))}
              </div>
            </div>
          ) : leadConverted || !conversionReady ? null : (
            <StatusChip tone="success" className="w-fit" data-testid="lead-release-ready">
              <Check aria-hidden="true" />
              {tx("Готово", "Bereit")}
            </StatusChip>
          )}
        </div>
      </Section>

      {payerSignatureFlowProps ? (
        <WizardPayerSignatureFlow {...payerSignatureFlowProps} />
      ) : null}
      {leadConverted ? null : (
        <label className="flex max-w-5xl items-start gap-2 rounded-lg border border-border bg-card px-3 py-2">
          <input
            type="checkbox"
            className={cn(checkboxClass, "mt-0.5")}
            checked={conversionConfirmed}
            disabled={isBusy}
            onChange={(event) => onConversionConfirmedChange(event.target.checked)}
          />
          <span className="text-sm leading-5 text-foreground">
            {isRepeatIntake ? tx(
              "Я проверил данные повторного обращения.",
              "Ich habe die erneute Anfrage geprüft.",
            ) : tx(
              "Я проверил данные обращения и подтверждаю, что пациента можно создать.",
              "Ich habe die Angaben geprüft und bestätige, dass der Patient angelegt werden kann.",
            )}
          </span>
        </label>
      )}
    </section>
  );
}
