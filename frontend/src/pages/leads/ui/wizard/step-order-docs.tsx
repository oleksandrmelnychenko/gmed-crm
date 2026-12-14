import { Suspense, lazy } from "react";
import { LoaderCircle } from "lucide-react";

import { clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { DocumentItem } from "@/pages/documents/model/types";
import { PaperSignatureConfirmButton } from "@/pages/documents/ui/paper-signature-confirm";

import {
  wizardDocumentFilename,
  wizardSignatureErrorText,
} from "../../model/lead-wizard-helpers";
import type { OrderDocsSubtab } from "../../model/lead-wizard-steps";
import type { CommercialFlagsPatch, Tx } from "../../model/lead-wizard-types";
import { agencyOrderConfirmationBlocked } from "../../model/lead-wizard.model";
import { ToggleRow, type WizardSignatureJump } from "./wizard-form-controls";
import type { StepOrderDocsDocumentsProps } from "./step-order-docs-documents";
import { StepOrderDocsServices, type StepOrderDocsServicesProps } from "./step-order-docs-services";

const loadStepOrderDocsDocuments = () => import("./step-order-docs-documents");
const LazyStepOrderDocsDocuments = lazy(() =>
  loadStepOrderDocsDocuments().then((module) => ({
    default: module.StepOrderDocsDocuments,
  })),
);

export type StepOrderDocsProps = {
  leadId: string | null;
  lang: Lang;
  tx: Tx;
  isBusy: boolean;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  orderDocsSubtab: OrderDocsSubtab;
  orderServicesAttentionCount: number;
  orderDocsAttentionCount: number;
  signedPatient: boolean;
  signedAgency: boolean;
  hasQuote: boolean;
  quoteIsCurrent: boolean;
  paperSignatureBlocker: (document: Pick<DocumentItem, "generated_template_id" | "terms_current">) => string | null;
  signatureErrorJump: WizardSignatureJump;
  onSelectSubtab: (subtab: OrderDocsSubtab) => void;
  onOrderPaperSignatureDone: () => void;
  onEstimatePaperSignatureReload: () => void;
  onSignedAgencyChange: (checked: boolean) => void;
  onSaveFlags: (
    patch: CommercialFlagsPatch,
    rollback: CommercialFlagsPatch,
    options?: { background?: boolean },
  ) => void;
  servicesProps: Omit<StepOrderDocsServicesProps, "renderEstimatePaperSignature">;
  documentsProps: Omit<
    StepOrderDocsDocumentsProps,
    "renderOrderPaperSignature" | "renderEstimatePaperSignature" | "renderAgencyOrderConfirmation"
  >;
};

export function StepOrderDocs({
  leadId,
  lang,
  tx,
  isBusy,
  leadConverted,
  isRepeatIntake,
  orderDocsSubtab,
  orderServicesAttentionCount,
  orderDocsAttentionCount,
  signedPatient,
  signedAgency,
  hasQuote,
  quoteIsCurrent,
  paperSignatureBlocker,
  signatureErrorJump,
  onSelectSubtab,
  onOrderPaperSignatureDone,
  onEstimatePaperSignatureReload,
  onSignedAgencyChange,
  onSaveFlags,
  servicesProps,
  documentsProps,
}: StepOrderDocsProps) {
  const renderOrderPaperSignature = (document: DocumentItem, size: "xs" | "sm" = "sm") => (
    <PaperSignatureConfirmButton
      documentId={document.id}
      title={wizardDocumentFilename(document)}
      lang={lang}
      size={size}
      label={tx("Подписано на бумаге", "Auf Papier unterschrieben")}
      disabled={isBusy || Boolean(paperSignatureBlocker(document))}
      errorText={(error) => wizardSignatureErrorText(error, tx)}
      errorAction={signatureErrorJump}
      onDone={onOrderPaperSignatureDone}
    />
  );

  const renderEstimatePaperSignature = (document: DocumentItem, label: string, size: "xs" | "sm" = "sm") => (
    <PaperSignatureConfirmButton
      documentId={document.id}
      title={wizardDocumentFilename(document)}
      lang={lang}
      size={size}
      label={label}
      disabled={isBusy || !hasQuote || !quoteIsCurrent || Boolean(paperSignatureBlocker(document))}
      errorText={(error) => wizardSignatureErrorText(error, tx)}
      errorAction={signatureErrorJump}
      onDone={() => {
        if (leadId) {
          clearApiCache(`/leads/${leadId}`);
          clearApiCache("/quotes");
          clearApiCache("/orders");
        }
        onEstimatePaperSignatureReload();
      }}
    />
  );

  const renderAgencyOrderConfirmation = (withDivider = true) => (
    <ToggleRow
      checked={signedAgency}
      disabled={isBusy || agencyOrderConfirmationBlocked(signedPatient, signedAgency)}
      onChange={(checked) => {
        onSignedAgencyChange(checked);
        onSaveFlags({ signed_agency: checked }, { signed_agency: signedAgency });
      }}
      label={tx("Агентство подтвердило заказ", "Auftrag von der Agentur bestätigt")}
      withDivider={withDivider}
    />
  );

  return (
    <section className="min-w-0 space-y-2.5">
      <div
        role="group"
        aria-label={tx("Разделы шага «Заказ и документы»", "Bereiche von „Auftrag & Dokumente“")}
        data-testid="lead-wizard-order-subtabs"
        className="flex flex-wrap items-center justify-center gap-1.5 rounded-xl border border-border/60 bg-card p-1.5"
      >
        <button
          type="button"
          id="lead-wizard-order-subtab-services"
          data-testid="lead-wizard-order-subtab-services"
          aria-pressed={orderDocsSubtab === "services"}
          onClick={() => onSelectSubtab("services")}
          className={cn(
            "inline-flex flex-1 items-center justify-center gap-2 rounded-lg px-3 py-2 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-none",
            orderDocsSubtab === "services"
              ? "bg-foreground text-background shadow-sm"
              : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
          )}
        >
          <span>{tx("Услуги и расчёт", "Leistungen & Kalkulation")}</span>
          {orderServicesAttentionCount > 0 && !leadConverted ? (
            <span
              className={cn(
                "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] leading-none",
                orderDocsSubtab === "services"
                  ? "bg-background/20 text-background"
                  : "bg-amber-100 font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-200",
              )}
            >
              {orderServicesAttentionCount}
            </span>
          ) : null}
        </button>
        <button
          type="button"
          id="lead-wizard-order-subtab-docs"
          data-testid="lead-wizard-order-subtab-docs"
          aria-pressed={orderDocsSubtab === "docs"}
          onMouseEnter={() => void loadStepOrderDocsDocuments()}
          onFocus={() => void loadStepOrderDocsDocuments()}
          onClick={() => onSelectSubtab("docs")}
          className={cn(
            "inline-flex flex-1 items-center justify-center gap-2 rounded-lg px-3 py-2 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-none",
            orderDocsSubtab === "docs"
              ? "bg-foreground text-background shadow-sm"
              : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
          )}
        >
          <span>{isRepeatIntake ? tx("Договор и проверка документов", "Vertrag & Dokumentenprüfung") : tx("Договор и документы", "Vertrag & Dokumente")}</span>
          {orderDocsAttentionCount > 0 && !leadConverted ? (
            <span
              className={cn(
                "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] leading-none",
                orderDocsSubtab === "docs"
                  ? "bg-background/20 text-background"
                  : "bg-amber-100 font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-200",
              )}
            >
              {orderDocsAttentionCount}
            </span>
          ) : null}
        </button>
      </div>

      {orderDocsSubtab === "services" ? (
        <StepOrderDocsServices
          {...servicesProps}
          renderEstimatePaperSignature={renderEstimatePaperSignature}
        />
      ) : (
        <Suspense
          fallback={(
            <div
              role="status"
              className="flex min-h-[12rem] items-center justify-center gap-2 text-sm text-muted-foreground"
            >
              <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
              <span>{tx("Загрузка документов…", "Dokumente werden geladen…")}</span>
            </div>
          )}
        >
          <LazyStepOrderDocsDocuments
            {...documentsProps}
            renderOrderPaperSignature={renderOrderPaperSignature}
            renderEstimatePaperSignature={renderEstimatePaperSignature}
            renderAgencyOrderConfirmation={renderAgencyOrderConfirmation}
          />
        </Suspense>
      )}
    </section>
  );
}
