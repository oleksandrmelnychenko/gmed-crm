import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowRight,
  Check,
  CircleAlert,
  Clock3,
  FileText,
  Info,
  ListStart,
  LoaderCircle,
  LockKeyhole,
} from "lucide-react";

import { Banner, Section } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { useAuth } from "@/lib/auth";
import { generateDocument } from "@/pages/documents/data/document-api";
import { useSignatureSummary } from "@/pages/documents/data/use-signature-summary";
import type { DocumentItem } from "@/pages/documents/model/types";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { SignatureProgressChips } from "@/pages/documents/ui/signature-progress-chips";

import { runWithErrorHandling } from "../../model/async-runner";
import type { LeadPayerPackageState, PayerPackageDocument } from "../../data/lead-payer-package-api";
import {
  payerReasonLabel,
  payerSignatureSequence,
  type PayerDeclarationStatus,
  type SignatureStepState,
  type Tx,
} from "../../model/lead-payer";
import { costCoveragePurpose, standaloneCostAssumptionKept } from "../../model/lead-payer-package";
import { useLeadPayerPackage } from "../../model/use-lead-payer-package";
import { LeadPayerPackagePanel } from "../lead-payer-package-panel";
import { sortWizardDocumentsNewestFirst } from "../lead-wizard-document-metadata";

function SequenceStep({ state, actor, tx }: { state: SignatureStepState; actor: "client" | "payer" | "agency"; tx: Tx }) {
  const label = actor === "client"
    ? state === "done" ? tx("Клиент подписал заказ", "Kunde hat den Auftrag unterzeichnet") : tx("Ожидается подпись клиента", "Unterschrift des Kunden ausstehend")
    : actor === "payer"
      ? state === "not_required" ? tx("Заявление о принятии расходов не требуется", "Kostenübernahmeerklärung nicht erforderlich")
        : state === "done" ? tx("Плательщик подписал заявление о принятии расходов", "Zahler/in hat unterschrieben") : tx("Ожидается заявление о принятии расходов", "Unterschrift der zahlenden Person ausstehend")
      : state === "done" ? tx("GMED подписал заказ", "GMED hat den Auftrag unterzeichnet")
        : state === "blocked" ? tx("GMED: подпись пока недоступна", "GMED: Unterschrift noch gesperrt") : tx("GMED: можно подписывать", "GMED: Unterschrift möglich");
  return (
    <StatusChip data-signature-step={actor} data-step-state={state} className="whitespace-normal" tone={state === "done" ? "success" : "neutral"}>
      {state === "done" ? <Check aria-hidden="true" /> : state === "blocked" ? <LockKeyhole aria-hidden="true" /> : state !== "not_required" ? <Clock3 aria-hidden="true" /> : null}
      {label}
    </StatusChip>
  );
}

export type LeadPayerSignatureFlowPackage = {
  panel: boolean;
  canEdit: boolean;
  onOpenDocument?: (documentId: string, title: string) => void;
  onChanged?: () => void;
  refreshKey?: string;
  onState?: (state: LeadPayerPackageState) => void;
};

function standaloneCostCoverageDocument(
  status: PayerDeclarationStatus | null,
  documents: readonly DocumentItem[],
): PayerPackageDocument | null {
  const costAssumption = status?.cost_assumption;
  const latest = sortWizardDocumentsNewestFirst([...documents]).find((document) => document.is_latest_version) ?? null;
  const documentId = costAssumption?.document_id ?? latest?.id ?? null;
  if (!documentId) return null;
  const document = documents.find((item) => item.id === documentId) ?? latest;
  return {
    slot: "cost_coverage",
    document_id: documentId,
    title: document?.auto_name ?? document?.original_filename ?? null,
    version: document?.version_number ?? null,
    signed_at: costAssumption?.document_id === documentId && costAssumption.signed
      ? costAssumption.signed_at ?? document?.signed_at ?? document?.updated_at ?? null
      : document?.signed_at ?? null,
  };
}

const EMPTY_DEMO_CHECKS: readonly string[] = [];

export function LeadPayerSignatureFlow({
  leadId,
  status,
  documents,
  disabled,
  canGenerate,
  tx,
  renderDocuments,
  onChanged,
  errorText,
  payerPackage,
  signatureDocumentId,
  demoChecks: demoChecksProp,
  sequenceHidden: sequenceHiddenProp,
}: {
  leadId: string;
  status: PayerDeclarationStatus | null;
  documents: DocumentItem[];
  disabled: boolean;
  canGenerate: boolean;
  tx: Tx;
  renderDocuments: (documents: DocumentItem[]) => ReactNode;
  onChanged: () => void;
  errorText: (error: unknown) => string;
  payerPackage?: LeadPayerSignatureFlowPackage | null;
  signatureDocumentId?: string;
  demoChecks?: readonly string[];
  sequenceHidden?: boolean;
}) {
  const demoChecks = demoChecksProp ?? EMPTY_DEMO_CHECKS;
  const sequenceHidden = sequenceHiddenProp ?? false;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const packageController = useLeadPayerPackage(leadId, Boolean(payerPackage), payerPackage?.onChanged, payerPackage?.refreshKey);
  const packageState = packageController.data;
  const onPackageState = payerPackage?.onState;
  const onPackageStateRef = useRef(onPackageState);
  useLayoutEffect(() => {
    onPackageStateRef.current = onPackageState;
  }, [onPackageState]);
  useEffect(() => {
    if (packageState) onPackageStateRef.current?.(packageState);
  }, [packageState]);
  const packagePanelShown = Boolean(payerPackage?.panel && packageState?.mode && packageState.blocked_reason !== "payer_is_representative");
  const sequence = payerSignatureSequence(status);
  const { user } = useAuth();
  const summary = useSignatureSummary(user && ["ceo", "patient_manager"].includes(user.role) ? user.id : undefined, signatureDocumentId);
  const operationalProgress = summary?.document_id === signatureDocumentId && summary?.status === "pending" && summary.progress?.total ? summary.progress : null;
  const completedDemo = summary?.document_id === signatureDocumentId && summary?.status === "completed" && summary.test_mode;
  const signatureEvidenceShown = Boolean(operationalProgress || completedDemo);
  const demoCheckSet = new Set(demoChecks);
  const demoAccepted = completedDemo && demoCheckSet.size > 0;
  const agencyBlocking = status?.agency_blocking.filter((code) =>
    !(demoAccepted && ((code === "client_order_signature_missing" && demoCheckSet.has("order_signed_patient"))
      || (code === "cost_assumption_unsigned" && demoCheckSet.has("cost_assumption_signed"))))) ?? [];
  const required = Boolean(status?.cost_assumption.required);
  const orderId = status?.order_id ?? null;
  const standaloneKept = standaloneCostAssumptionKept(packageState);

  async function generate() {
    if (!orderId) return;
    setBusy(true);
    setError("");
    await runWithErrorHandling(
      async () => {
        await generateDocument({
          template_id: "cost_coverage_declaration",
          lead_id: leadId,
          order_id: orderId,
          replace_document_id: sortWizardDocumentsNewestFirst(documents)
            .find((document) => document.is_latest_version)?.id,
          language: "de",
          document_language: "de",
          document_direction: "outgoing",
          document_variant: "original",
          access_category: "financial",
          status: "active",
        });
        onChanged();
      },
      (nextError) => {
        setError(errorText(nextError));
      },
      () => {
        setBusy(false);
      },
    );
  }

  if (sequenceHidden && !required && !packagePanelShown && !(payerPackage?.panel && packageController.error) && !error) return null;

  return (
    <div id="lead-wizard-payer-signing-flow" tabIndex={-1} className="focus:outline-none">
      <Section
        icon={ListStart}
        className="rounded-xl border border-border bg-card p-3"
        title={sequenceHidden
          ? tx("Заявление о принятии расходов", "Kostenübernahmeerklärung")
          : tx("Порядок подписания", "Reihenfolge der Unterschriften")}
        accessory={required && canGenerate && standaloneKept ? (
          <Button
            type="button"
            size="sm"
            className="h-8 rounded-lg"
            disabled={disabled || busy || !orderId}
            title={orderId ? undefined : tx("Сначала создайте заказ", "Zuerst den Auftrag erstellen")}
            onClick={() => void generate()}
          >
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <FileText className="size-3.5" />}
            {documents.length > 0
              ? tx("Новая версия заявления о принятии расходов", "Neue Kostenübernahmeerklärung")
              : tx("Создать заявление о принятии расходов", "Kostenübernahmeerklärung erstellen")}
          </Button>
        ) : undefined}
      >
        {sequenceHidden ? null : signatureEvidenceShown && summary ? (
          <div className="space-y-2">
            {completedDemo
              ? <StatusChip tone="success">{tx("DEMO · Тестовый пакет подписан", "DEMO · Testpaket unterzeichnet")}</StatusChip>
              : operationalProgress ? <SignatureProgressChips progress={operationalProgress} testMode={summary.test_mode} lang={tx("ru", "de")} /> : null}
            <StatusChip tone="neutral">{demoAccepted
              ? tx("DEV · Тестовые подписи зачтены для оформления. Выполните остальные проверки готовности.", "DEV · Testunterschriften für die Aufnahme angerechnet. Die übrigen Bereitschaftsprüfungen abschließen.")
              : completedDemo
              ? tx("Для создания пациента нужны настоящие подписи: тестовая подпись (DEMO) не заменяет подписи договора, заказа и согласий.", "Für die Patientenanlage sind echte Unterschriften nötig: Eine Testunterschrift (DEMO) ersetzt die Unterschriften unter Vertrag, Auftrag und Einwilligungen nicht.")
              : summary.test_mode
                ? tx("Тестовая подпись (DEMO) подписью заказа не считается", "Eine Testunterschrift (DEMO) gilt nicht als Auftragsunterschrift")
                : tx("Заказ: подписание пакета ещё не завершено", "Auftrag: Paketunterzeichnung noch nicht abgeschlossen")}</StatusChip>
          </div>
        ) : (
          <div className="flex flex-wrap items-center gap-2" aria-label={tx("Порядок подписания", "Reihenfolge der Unterschriften")}>
            <SequenceStep state={sequence.client} actor="client" tx={tx} />
            <ArrowRight aria-hidden="true" className="size-3.5 text-muted-foreground" />
            <SequenceStep state={sequence.payer} actor="payer" tx={tx} />
            <ArrowRight aria-hidden="true" className="size-3.5 text-muted-foreground" />
            <SequenceStep
              state={sequence.agency}
              actor="agency"
              tx={tx}
            />
          </div>
        )}
        {required && !packagePanelShown ? (
          <div className="flex w-fit max-w-full items-start gap-2 rounded-lg border border-amber-200 bg-amber-50/60 px-3 py-2.5 text-xs leading-5 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200" data-testid="lead-payer-cost-assumption-purpose">
            <Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
            <div className="min-w-0 space-y-1">
              <p><span className="font-semibold">{tx("Заявление о принятии расходов (Kostenübernahmeerklärung): ", "Kostenübernahmeerklärung: ")}</span>{costCoveragePurpose(tx)}</p>
              {documents.length === 0 ? <StatusChip tone="warning"><FileText aria-hidden="true" />{tx("Документ ещё не создан", "Dokument noch nicht erstellt")}</StatusChip> : null}
            </div>
          </div>
        ) : null}
        {required && documents.length > 0 && (!packagePanelShown || !packageState || documents.length > 1) ? renderDocuments(documents) : null}
        {packagePanelShown && packageState ? (
          <LeadPayerPackagePanel
            leadId={leadId}
            state={packageState}
            controller={packageController}
            canEdit={Boolean(payerPackage?.canEdit)}
            disabled={disabled}
            tx={tx}
            errorText={errorText}
            onOpenDocument={payerPackage?.onOpenDocument}
            fallbackDocuments={{ cost_coverage: standaloneCostCoverageDocument(status, documents) }}
            paperIdentification={status?.identification ?? null}
            lang={tx("ru", "de") === "de" ? "de" : "ru"}
            onPaperSigned={() => {
              void packageController.reload();
              onChanged();
            }}
            renderDetails={(documentId, title) => (
              <DocumentSignatureAction
                documentId={documentId}
                title={title}
                disabled={disabled}
                signed={Boolean(packageState.package?.documents.find((item) => item.document_id === documentId)?.signed_at)}
                onDone={() => {
                  void packageController.reload();
                }}
              />
            )}
          />
        ) : payerPackage?.panel && packageController.error ? (
          <p className="text-xs text-rose-700" data-testid="lead-payer-package-error">
            {tx("Не удалось загрузить пакет на подпись: ", "Unterschriftenpaket konnte nicht geladen werden: ")}
            {errorText(packageController.error)}
          </p>
        ) : null}
        {!sequenceHidden && status && !status.agency_signed_order && agencyBlocking.length > 0 ? (
          <div className="inline-flex w-fit max-w-full items-start gap-1.5 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-xs font-medium leading-5 text-amber-800 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200 [&>svg]:size-3.5 [&>svg]:shrink-0">
            <CircleAlert aria-hidden="true" className="mt-0.5" />
            <div className="min-w-0">
              <span className="block font-semibold">{signatureEvidenceShown
                ? tx("Для юридического подтверждения заказа:", "Für die rechtswirksame Bestätigung des Auftrags:")
                : tx("GMED сможет подписать, когда:", "GMED kann unterschreiben, sobald:")}</span>
              <ul className="mt-1 space-y-0.5">
                {agencyBlocking.map((code) => (
                  <li key={code} className="flex items-start gap-1.5">
                    <span aria-hidden="true">·</span>
                    <span>{signatureEvidenceShown && code === "client_order_signature_missing"
                      ? summary?.test_mode
                        ? tx("Нужна юридически действительная подпись заказа", "Eine rechtswirksame Auftragsunterschrift ist erforderlich")
                        : tx("Завершите подписание пакета в Skribble", "Paketunterzeichnung in Skribble abschließen")
                      : operationalProgress && code === "cost_assumption_unsigned"
                        ? tx("Юридический статус заявления о принятии расходов ещё не подтверждён", "Die rechtswirksame Kostenübernahmeerklärung ist noch nicht bestätigt")
                        : payerReasonLabel(code, tx)}</span>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        ) : null}
        {error ? <Banner tone="error">{error}</Banner> : null}
      </Section>
    </div>
  );
}
