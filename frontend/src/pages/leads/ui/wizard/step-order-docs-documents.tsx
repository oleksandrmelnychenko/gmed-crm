import type { ReactNode } from "react";
import {
  Archive,
  ArrowRight,
  BookOpenText,
  CalendarDays,
  CircleAlert,
  FileText,
  Info,
  LoaderCircle,
  Mail,
  MapPin,
  Network,
  Pencil,
  Phone,
  Plus,
  ReceiptText,
  ShieldCheck,
  Trash2,
  UserRound,
  UserRoundPlus,
} from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Banner, CountBadge, EmptyCell, inputClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import type { LeadDetail } from "@/lib/api/types";
import { normalizeScopeCodes, staffScopeSummary } from "@/lib/consent-recipient-scope";
import type { Lang } from "@/lib/i18n";
import { formatMoneyLabel, toCents } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { ContractItem } from "@/pages/contracts/model/types";
import type { DocumentComplianceKind } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { CostEstimateWorkTypeStatus } from "@/pages/orders/model/cost-estimate-work-types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import { money } from "@/pages/orders/model/order-service-presentation";
import type { OrderSummary } from "@/pages/orders/model/types";
import {
  OrderExistingContractsTable,
  OrderPatientDocumentReview,
  type RequestReviewRow,
} from "@/pages/orders/ui/order-patient-document-review";
import { MAX_CONSENT_RECIPIENTS } from "@/pages/patient-lead/lead-request-api";
import { blankRecipient } from "@/pages/patient-lead/lead-trusted-persons-model";
import type { SpecializationWorkType } from "@/pages/specializations/data/specialization-work-types-api";

import type { LeadPortalIntake } from "../../data/lead-portal-intake-api";
import { enhancedCheckTitle } from "../../model/enhanced-check";
import type { EstimateConfirmationStep } from "../../model/estimate-confirmation";
import type { GwgSheetButton, GwgSheetPlan } from "../../model/gwg-identification";
import {
  cabinetConsentsNote,
  cabinetConsentSummaryValue,
  healthcareConsentToggleLabel,
  privacyConsentToggleLabel,
  type CabinetConsents,
} from "../../model/lead-cabinet-consents";
import { contractStartEditable } from "../../model/lead-contract-start";
import { cabinetPeople, consentFormRecipients, mergeLeadPeople, personNameKey, type CabinetPerson } from "../../model/lead-people";
import { staffRecordedLabel } from "../../model/lead-portal-consents";
import {
  LEAD_SELF_DISCLOSURE_TEMPLATE,
  leadSelfDisclosureRequirement,
  leadSelfDisclosureRequirementLabel,
} from "../../model/lead-self-disclosure";
import { newRequestForPersonLabel, type LeadSourcePerson } from "../../model/lead-source-person";
import { actsForLeadRelation, trustedPersonDraftFromContact, trustedPersonDraftFromStored } from "../../model/lead-staff-trusted-person";
import { trustedContactRelationLabel } from "../../model/lead-trusted-contacts";
import { costEstimateTotalRange, validLine } from "../../model/lead-wizard-commercial-helpers";
import {
  commercialDocumentErrorId,
  germanDocumentDate,
  readinessReasonLabel,
  readinessReasonStep,
  readinessReasonText,
} from "../../model/lead-wizard-helpers";
import {
  CONFIDENTIALITY_RELEASE_ID,
  COST_ESTIMATE_DOCUMENT_ID,
  COST_ESTIMATE_OUTDATED_REASON,
  COST_ESTIMATE_WORK_TYPES_REASON,
  COST_THRESHOLD_ID,
  FRAMEWORK_DOCUMENT_ID,
  GWG_SHEETS_SECTION_ID,
  HEALTHCARE_CONSENT_ID,
  ORDER_COST_ESTIMATE_DOCUMENT_ID,
  ORDER_DOCUMENT_ID,
  ORDER_SERVICE_SELECT_ID,
  PREPAYMENT_AMOUNT_ID,
  PRIVACY_CONSENT_ID,
  PRIVACY_DOCUMENT_ID,
  SELF_DISCLOSURE_SECTION_ID,
  SERVICE_SPECIALTIES_ID,
  WIZARD_DOCUMENT_SECTION_CLASS,
  type CommercialDocumentKind,
  type Draft,
  type TrustedContactDraft,
  type Tx,
  type ValidationIssue,
  type WizardDocumentKind,
} from "../../model/lead-wizard-types";
import { agencyOrderConfirmationBlocked, validMoneyInput } from "../../model/lead-wizard.model";
import { leadOpenBlockingReasons } from "../../model/leads-model";
import { repeatConsentNote, requestConsentStatus } from "../../model/request-consents";
import type { useRepeatPatientReview } from "../../model/use-repeat-patient-review";
import {
  inLeadIntakeSigningPackage,
  orderClientSignatureState,
  signedDocumentsRowState,
} from "../../model/wizard-document-signing";
import {
  CabinetPersonActions,
  CabinetPersonDetails,
  CabinetPersonRow,
  CabinetRecipientBadge,
  ConsentFormBadge,
  type CabinetPersonEditTarget,
} from "../lead-cabinet-person-row";
import { LeadGwgSheetActions } from "../lead-gwg-sheet-actions";
import { PortalConsentChoiceView } from "../lead-portal-consent-choices";
import { LeadSigningPackageSendButton } from "../lead-signing-package-panel";
import type { StaffTrustedPersonTarget } from "../lead-staff-trusted-person-dialog";
import { LeadTemplateDocument } from "../lead-template-document";
import { sortWizardDocumentsNewestFirst, wizardDocumentIsArchived } from "../lead-wizard-document-metadata";
import { PortalHealthConsentLine, PortalInquiryConsentLine } from "../lead-wizard-portal-intake";
import { PARENT_ROLE_CHIP_CLASS } from "../trusted-contact-role";
import { WizardCollapsibleCard } from "./wizard-collapsible-card";
import { WizardDocumentRows } from "./wizard-document-rows";
import {
  DocumentPackActionButton,
  WizardDocumentsPackTable,
  type DocumentPackRow,
} from "./wizard-documents-table";
import { Field, Section, ToggleRow } from "./wizard-form-controls";

export type StepOrderDocsDocumentsProps = {
  lead: LeadDetail | null;
  leadId: string | null;
  draft: Draft;
  lang: Lang;
  tx: Tx;
  busy: string | null;
  isBusy: boolean;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  draftIsMinor: boolean;
  repeatPatientId: string | null;
  patientReview: ReturnType<typeof useRepeatPatientReview>;
  contracts: ContractItem[];
  contract: ContractItem | null;
  inheritedContract: boolean;
  order: OrderSummary | null;
  lines: ServiceLine[];
  estimate: { net: number; vat: number; gross: number };
  selectedCostEstimateWorkTypes: SpecializationWorkType[];
  prepayment: boolean;
  prepaymentAmount: string;
  periodWarningBanner: ReactNode;
  costThresholdError: string | undefined;
  portalIntake: LeadPortalIntake | null;
  cabinetConsents: CabinetConsents;
  privacyConsentGiven: boolean;
  healthcareConsentGiven: boolean;
  gwgDataContactIds: ReadonlySet<string>;
  serverContactError: { contactId: string; message: string } | null;
  documents: DocumentItem[];
  commercialDocuments: Record<CommercialDocumentKind, DocumentItem[]>;
  wizardDocuments: Record<WizardDocumentKind, DocumentItem[]>;
  costAssumptionDocuments: DocumentItem[];
  payerSigningDocuments: DocumentItem[];
  supplementaryDocuments: DocumentItem[];
  readinessChecks: Map<string, boolean>;
  demoSignatureChecks: readonly string[];
  signedPatient: boolean;
  signedAgency: boolean;
  orderClientSignature: ReturnType<typeof orderClientSignatureState>;
  orderDocumentPeriodIssues: readonly ValidationIssue[];
  orderLinesUnsavedText: string | null;
  estimateStep: EstimateConfirmationStep;
  estimateDocument: DocumentItem | null;
  estimateDocumentOutdated: boolean;
  costEstimateStatus: CostEstimateWorkTypeStatus;
  costEstimateHint: string | null;
  leadRequestSent: boolean;
  selfDisclosureRequirement: ReturnType<typeof leadSelfDisclosureRequirement>;
  leadFormSourceNote: string;
  leadFormUnavailableHint: string | null;
  gwgSheets: GwgSheetPlan;
  amlRequired: boolean;
  amlSigned: boolean;
  canEditPayerLink: boolean;
  commercialDocumentErrors: Partial<Record<CommercialDocumentKind, string>>;
  renderOrderPaperSignature: (document: DocumentItem, size?: "xs" | "sm") => ReactNode;
  renderEstimatePaperSignature: (document: DocumentItem, label: string, size?: "xs" | "sm") => ReactNode;
  renderAgencyOrderConfirmation: (withDivider?: boolean) => ReactNode;
  onSelectFrameworkContract: (contractId: string) => void;
  onSaveContractStart: (contract: ContractItem, validFrom: string) => void;
  onPatch: <K extends keyof Draft>(key: K, value: Draft[K]) => void;
  onReloadStep1Portal: () => void;
  onSetStaffPersonTarget: (target: StaffTrustedPersonTarget & { fromContact?: TrustedContactDraft }) => void;
  onOpenNewTrustedContact: () => void;
  onOpenTrustedContact: (contact: TrustedContactDraft) => void;
  onRequestRemoveTrustedContact: (contact: TrustedContactDraft) => void;
  onRequestRemoveGwgData: (contact: TrustedContactDraft) => void;
  onNewRequestForPerson?: (source: LeadSourcePerson) => void;
  onFlushAutosave: () => Promise<void>;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
  onOpenReadinessReason: (reason: string) => void;
  onGenerateCommercialDocument: (templateId: CommercialDocumentKind) => void;
  onGenerateLeadComplianceDocument: (templateId: "privacy_information" | "privacy_consents" | "confidentiality_release" | typeof LEAD_SELF_DISCLOSURE_TEMPLATE) => void;
  onGenerateGwgIdentificationSheet: (button: GwgSheetButton) => void;
  onOpenDocument: (document: DocumentItem) => void;
  onDownloadDocument: (document: DocumentItem) => void;
  onSignContract: (documentId: string) => void;
  onSignDocument: (documentId: string, kind: DocumentComplianceKind) => void;
  onDeleteDocument: (document: DocumentItem) => void;
  onRefreshDocuments: () => void;
  onReloadPayer: () => void;
  onRefreshRepeatReview: () => void;
  onFocusConfidentialityRelease: () => void;
  onSavePassportExpiry: (expiry: string) => Promise<boolean>;
  onShowError: (error: unknown) => void;
};

const CONSENT_REASONS = ["Privacy practices consent is missing", "Healthcare consent is missing"];
const CONSENT_REASON_SET = new Set<string>(CONSENT_REASONS);

export function StepOrderDocsDocuments({
  lead,
  leadId,
  draft,
  lang,
  tx,
  busy,
  isBusy,
  leadConverted,
  isRepeatIntake,
  draftIsMinor,
  repeatPatientId,
  patientReview,
  contracts,
  contract,
  inheritedContract,
  order,
  lines,
  estimate,
  selectedCostEstimateWorkTypes,
  prepayment,
  prepaymentAmount,
  periodWarningBanner,
  costThresholdError,
  portalIntake,
  cabinetConsents,
  privacyConsentGiven,
  healthcareConsentGiven,
  gwgDataContactIds,
  serverContactError,
  documents,
  commercialDocuments,
  wizardDocuments,
  costAssumptionDocuments,
  payerSigningDocuments,
  supplementaryDocuments,
  readinessChecks,
  demoSignatureChecks,
  signedPatient,
  signedAgency,
  orderClientSignature,
  orderDocumentPeriodIssues,
  orderLinesUnsavedText,
  estimateStep,
  estimateDocument,
  estimateDocumentOutdated,
  costEstimateStatus,
  costEstimateHint,
  leadRequestSent,
  selfDisclosureRequirement,
  leadFormSourceNote,
  leadFormUnavailableHint,
  gwgSheets,
  amlRequired,
  amlSigned,
  canEditPayerLink,
  commercialDocumentErrors,
  renderOrderPaperSignature,
  renderEstimatePaperSignature,
  renderAgencyOrderConfirmation,
  onSelectFrameworkContract,
  onSaveContractStart,
  onPatch,
  onReloadStep1Portal,
  onSetStaffPersonTarget,
  onOpenNewTrustedContact,
  onOpenTrustedContact,
  onRequestRemoveTrustedContact,
  onRequestRemoveGwgData,
  onNewRequestForPerson,
  onFlushAutosave,
  onOpenValidationIssue,
  onOpenReadinessReason,
  onGenerateCommercialDocument,
  onGenerateLeadComplianceDocument,
  onGenerateGwgIdentificationSheet,
  onOpenDocument,
  onDownloadDocument,
  onSignContract,
  onSignDocument,
  onDeleteDocument,
  onRefreshDocuments,
  onReloadPayer,
  onRefreshRepeatReview,
  onFocusConfidentialityRelease,
  onSavePassportExpiry,
  onShowError,
}: StepOrderDocsDocumentsProps) {
  const commercialDocumentTitle = (templateId: CommercialDocumentKind) => ({
    framework_contract: tx("Рамочный договор", "Rahmenvertrag"),
    single_order: tx("Документ заказа", "Einzelauftrag"),
    order_cost_estimate: tx("Смета к заказу", "Kostenvoranschlag zum Einzelauftrag"),
    cost_estimate: tx("Предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation"),
  })[templateId];

  const renderCommercialDocumentError = (templateId: CommercialDocumentKind) => {
    const message = commercialDocumentErrors[templateId];
    if (!message) return null;
    const clientName = lead
      ? [lead.first_name, lead.last_name].filter(Boolean).join(" ")
      : "";
    const totalLabel = templateId !== "cost_estimate"
      ? formatMoneyLabel(estimate.gross)
      : selectedCostEstimateWorkTypes.length > 0
        ? costEstimateTotalRange(selectedCostEstimateWorkTypes)
        : null;
    const prepaymentLabel = !prepayment
      ? tx("не требуется", "nicht erforderlich")
      : prepaymentAmount.trim()
        ? formatMoneyLabel(money(prepaymentAmount))
        : tx("требуется, сумма не указана", "erforderlich, Betrag fehlt");

    const prepaymentExceedsTotal = templateId !== "cost_estimate"
      && prepayment && validMoneyInput(prepaymentAmount.trim())
      && toCents(money(prepaymentAmount)) > toCents(estimate.gross);

    return (
      <div
        id={commercialDocumentErrorId(templateId)}
        role="alert"
        aria-live="polite"
        className="mt-3 space-y-3 rounded-xl border border-destructive/25 bg-card p-3"
      >
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex min-w-0 flex-1 basis-80 items-start gap-2">
            <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-destructive" />
            <div className="min-w-0 space-y-1 text-sm leading-6">
              <p className="font-semibold text-destructive">
                {tx("Не удалось выполнить действие", "Aktion fehlgeschlagen")}: {commercialDocumentTitle(templateId)}
              </p>
              <p className="text-foreground">{message}</p>
            </div>
          </div>
          {prepaymentExceedsTotal ? (
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 bg-[var(--brand)] text-primary-foreground hover:brightness-95"
              onClick={() => onOpenValidationIssue({ key: "prepayment-amount", step: "order_docs", subtab: "services", message: "", fieldId: PREPAYMENT_AMOUNT_ID })}
            >
              {tx("К предоплате", "Zur Vorauszahlung")}
              <ArrowRight aria-hidden="true" className="size-3.5" />
            </Button>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {clientName ? (
            <StatusChip tone="warning"><UserRound aria-hidden="true" />{tx("Клиент", "Kunde")}: {clientName}</StatusChip>
          ) : null}
          <StatusChip className="border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-900/50 dark:bg-violet-950/40 dark:text-violet-200">
            <FileText aria-hidden="true" />{tx("Заказ", "Auftrag")}: {order?.order_number || tx("ещё не создан", "noch nicht erstellt")}
          </StatusChip>
          {totalLabel ? (
            <StatusChip tone="info"><ReceiptText aria-hidden="true" />{tx("Итого", "Gesamt")}: <span className="font-mono font-semibold tabular-nums">{totalLabel}</span></StatusChip>
          ) : null}
          {templateId !== "cost_estimate" ? (
            <StatusChip tone={prepaymentExceedsTotal ? "error" : "warning"}>
              {prepaymentExceedsTotal ? <CircleAlert aria-hidden="true" /> : <ReceiptText aria-hidden="true" />}
              {tx("Предоплата", "Vorauszahlung")}: <span className="font-mono font-semibold tabular-nums">{prepaymentLabel}</span>
            </StatusChip>
          ) : null}
        </div>
      </div>
    );
  };

  const missingConsentField = !privacyConsentGiven ? PRIVACY_CONSENT_ID : !healthcareConsentGiven ? HEALTHCARE_CONSENT_ID : null;
  const requestReviewRows: RequestReviewRow[] = lead ? [
    {
      key: "request:consents",
      label: tx("Согласия в этом обращении", "Einwilligungen in dieser Anfrage"),
      ready: !missingConsentField,
      status: requestConsentStatus(privacyConsentGiven, healthcareConsentGiven, tx),
      detail: [
        `${tx("Согласие на обработку запроса", "Einwilligung zur Bearbeitung der Anfrage")}: ${cabinetConsents.privacy ? cabinetConsentSummaryValue(cabinetConsents.privacyRecorded, tx) : draft.privacyConsent ? tx("да (на бумаге)", "ja (Papier)") : tx("нет", "nein")}`,
        `${tx("Медицинские данные", "Gesundheitsdaten")}: ${cabinetConsents.healthcare ? cabinetConsentSummaryValue(cabinetConsents.healthcareRecorded, tx) : draft.healthcareConsent ? tx("да", "ja") : tx("нет", "nein")}`,
      ].join(" · "),
      action: missingConsentField ? {
        label: tx("Отметить согласия", "Einwilligungen bestätigen"),
        onClick: () => onOpenValidationIssue({
          key: "request-consents",
          step: "order_docs",
          subtab: "docs",
          message: readinessReasonLabel(missingConsentField === PRIVACY_CONSENT_ID ? CONSENT_REASONS[0] : CONSENT_REASONS[1], tx),
          fieldId: missingConsentField,
        }),
      } : undefined,
    },
    ...leadOpenBlockingReasons(lead.readiness, lead.qualification_status)
      .filter((reason) => readinessReasonStep(reason) === "order_docs" && !CONSENT_REASON_SET.has(reason))
      .map((reason): RequestReviewRow => ({
        key: `request:${reason}`,
        label: tx("В этом обращении", "In dieser Anfrage"),
        ready: false,
        status: readinessReasonText(reason, tx, draftIsMinor, lead.readiness, commercialDocuments.order_cost_estimate.length > 0),
        detail: "—",
        action: { label: tx("Исправить", "Beheben"), onClick: () => onOpenReadinessReason(reason) },
      })),
  ] : [];

  const knownPatientContractIds = new Set(patientReview.contracts.map((known) => known.id));
  const reviewContracts = [
    ...contracts.filter((item) => item.lead_id && !knownPatientContractIds.has(item.id)),
    ...patientReview.contracts,
  ];
  const reviewContractIds = new Set(reviewContracts.map((item) => item.id));

  const peopleRows = mergeLeadPeople(
    draft.trustedContacts,
    cabinetPeople(portalIntake?.trusted_persons, portalIntake?.consent_form),
  );
  const storedCabinetPersons = portalIntake?.trusted_persons ?? [];
  const storedCabinetIndexByName = new Map<string, number>();
  for (let i = 0; i < storedCabinetPersons.length; i += 1) {
    const key = personNameKey(storedCabinetPersons[i].name);
    if (!storedCabinetIndexByName.has(key)) {
      storedCabinetIndexByName.set(key, i);
    }
  }
  const cabinetEdit = (person: CabinetPerson): CabinetPersonEditTarget | null => {
    const index = storedCabinetIndexByName.get(personNameKey(person.name));
    return index !== undefined && leadId
      ? {
          leadId,
          index,
          stored: storedCabinetPersons[index],
          onChanged: onReloadStep1Portal,
          onFullEdit: lead?.medical_fields_hidden === true ? undefined : () => onSetStaffPersonTarget({
            kind: "edit",
            index,
            stored: storedCabinetPersons[index],
            draft: trustedPersonDraftFromStored(storedCabinetPersons[index]),
          }),
        }
      : null;
  };
  const canAddTrustedPerson = Boolean(leadId) && lead?.medical_fields_hidden !== true
    && storedCabinetPersons.length < MAX_CONSENT_RECIPIENTS;
  const formRecipients = consentFormRecipients(
    portalIntake?.consent_form,
    draft.trustedContacts,
    draftIsMinor,
  );
  const formRecipientKeys = new Set(formRecipients.names.map(personNameKey));
  const inConsentForm = (name: string) => formRecipientKeys.has(personNameKey(name));
  const demoSignatureCheckSet = new Set(demoSignatureChecks);

  const hasValidLine = lines.some(validLine);
  const fwOutdated = commercialDocuments.framework_contract.some((item) => item.is_latest_version && !wizardDocumentIsArchived(item) && item.terms_current === false);
  const orderOutdated = commercialDocuments.single_order.length > 0 && (readinessChecks.get("order_document_generated") === false || commercialDocuments.single_order.some((item) => item.is_latest_version && !wizardDocumentIsArchived(item) && item.terms_current === false));
  const kvOutdated = commercialDocuments.order_cost_estimate.length > 0 && (estimateDocumentOutdated || (isRepeatIntake && readinessChecks.get("order_cost_estimate_document_generated") === false));
  const vksOutdated = commercialDocuments.cost_estimate.length > 0 && (lead?.readiness.blocking_reasons.includes(COST_ESTIMATE_OUTDATED_REASON) ?? false);
  const fwSigned = contract?.status === "signed";
  const kvSigned = Boolean(sortWizardDocumentsNewestFirst(commercialDocuments.order_cost_estimate)
    .find((item) => item.is_latest_version && !wizardDocumentIsArchived(item))?.signed_at);
  const dsgvoSigned = wizardDocuments.privacy_consents.some((item) => Boolean(item.signed_at));
  const confSigned = wizardDocuments.confidentiality_release.some((item) => Boolean(item.signed_at));
  const selfSigned = wizardDocuments.lead_self_disclosure.some((item) => Boolean(item.signed_at));
  const gwgSigned = wizardDocuments.gwg_identification.some((item) => Boolean(item.signed_at));

  const packRows: DocumentPackRow[] = [
    {
      id: "framework_contract",
      anchorId: FRAMEWORK_DOCUMENT_ID,
      title: tx("Рамочный договор", "Rahmenvertrag"),
      required: true,
      state: inheritedContract
        ? "inherited"
        : fwOutdated
          ? "outdated"
          : fwSigned
            ? "signed"
            : demoSignatureCheckSet.has("contract_signed")
              ? "demo"
              : commercialDocuments.framework_contract.length > 0
                ? "current"
                : !hasValidLine
                  ? "blocked"
                  : "missing",
      stateLabel: inheritedContract
        ? tx("Действующий договор", "Bestehender Vertrag")
        : fwOutdated
          ? tx("Устарел", "Veraltet")
          : fwSigned
            ? tx("Подписан", "Unterzeichnet")
            : demoSignatureCheckSet.has("contract_signed")
              ? tx("DEMO-подпись", "DEMO-Unterschrift")
              : commercialDocuments.framework_contract.length > 0
                ? tx("Создан", "Erstellt")
                : tx("Не создан", "Nicht erstellt"),
      note: inheritedContract ? (
        <span>{tx("Используется подписанный договор", "Unterzeichneter Vertrag wird verwendet")}: {contract?.contract_number} · {tx("Бессрочный", "Unbefristet")}</span>
      ) : !hasValidLine ? (
        <span id="lead-framework-contract-needs-position" data-testid="lead-framework-contract-needs-position">
          {tx("Договор создаётся после добавления хотя бы одной услуги в «Позиции заказа».", "Der Vertrag wird erstellt, sobald mindestens eine Leistung unter „Auftragspositionen“ erfasst ist.")}
          <button
            type="button"
            className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
            onClick={() => onOpenValidationIssue({ key: "contract-services", step: "order_docs", subtab: "services", message: "", fieldId: ORDER_SERVICE_SELECT_ID })}
          >
            {tx("К позициям заказа", "Zu den Auftragspositionen")}
          </button>
        </span>
      ) : undefined,
      documents: commercialDocuments.framework_contract,
      action: leadConverted || inheritedContract ? null : (
        <DocumentPackActionButton
          busy={busy === "generate-framework_contract"}
          disabled={isBusy || !hasValidLine}
          primary={commercialDocuments.framework_contract.length === 0 && hasValidLine}
          ariaDescribedBy={!hasValidLine ? "lead-framework-contract-needs-position" : undefined}
          label={commercialDocuments.framework_contract.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
          onClick={() => onGenerateCommercialDocument("framework_contract")}
        />
      ),
      details: (
        <>
          {inheritedContract ? (
            <p className="text-sm">{tx("Используется подписанный договор", "Unterzeichneter Vertrag wird verwendet")}: {contract?.contract_number} · {tx("Бессрочный", "Unbefristet")}</p>
          ) : (
            <WizardDocumentRows
              documents={commercialDocuments.framework_contract}
              complianceKind="framework_contract"
              showSignatureStatus={false}
              emptyLabel=""
              lang={lang}
              busy={busy}
              disabled={isBusy}
              tx={tx}
              onOpen={onOpenDocument}
              onDownload={onDownloadDocument}
              onSign={(document) => onSignContract(document.id)}
              onDelete={onDeleteDocument}
              onChanged={onRefreshDocuments}
            />
          )}
          {renderCommercialDocumentError("framework_contract")}
        </>
      ),
    },
    {
      id: "single_order",
      anchorId: ORDER_DOCUMENT_ID,
      title: tx("Документ заказа", "Einzelauftrag"),
      required: true,
      state: orderOutdated
        ? "outdated"
        : signedPatient
          ? "signed"
          : demoSignatureCheckSet.has("order_signed_patient")
            ? "demo"
            : commercialDocuments.single_order.length > 0
              ? "current"
              : (!hasValidLine || orderDocumentPeriodIssues.length > 0)
                ? "blocked"
                : "missing",
      stateLabel: orderOutdated
        ? tx("Устарел", "Veraltet")
        : signedPatient
          ? tx("Подписан", "Unterzeichnet")
          : demoSignatureCheckSet.has("order_signed_patient")
            ? tx("DEMO-подпись", "DEMO-Unterschrift")
            : commercialDocuments.single_order.length > 0
              ? tx("Создан", "Erstellt")
              : tx("Не создан", "Nicht erstellt"),
      note: !leadConverted && hasValidLine && orderDocumentPeriodIssues.length > 0 ? (
        <span id="lead-order-document-needs-period" data-testid="lead-order-document-needs-period">
          {tx("Сначала укажите начало и окончание программы — после подписи период нельзя изменить без новой подписи.", "Geben Sie zuerst Beginn und Ende des Programms an – nach der Unterschrift lässt sich der Zeitraum nur mit neuer Unterschrift ändern.")}
          <button
            type="button"
            className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
            onClick={() => onOpenValidationIssue(orderDocumentPeriodIssues[0])}
          >
            {tx("К периоду программы", "Zum Programmzeitraum")}
          </button>
        </span>
      ) : !leadConverted && !hasValidLine ? (
        <span id="lead-order-document-needs-services" data-testid="lead-order-document-needs-services">
          {lines.length > 0
            ? tx("Проверьте позиции заказа: нужна хотя бы одна услуга с описанием, количеством больше нуля, корректной ценой и НДС.", "Prüfen Sie die Auftragspositionen: Mindestens eine Leistung mit Beschreibung, Menge > 0 sowie gültigem Preis und Steuersatz ist erforderlich.")
            : tx("Добавьте хотя бы одну услугу в «Позиции заказа».", "Fügen Sie mindestens eine Leistung unter „Auftragspositionen“ hinzu.")}
          <button
            type="button"
            className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
            onClick={() => onOpenValidationIssue({
              key: "order-service",
              step: draft.specialties.length === 0 && lines.length === 0 ? "request" : "order_docs",
              subtab: draft.specialties.length === 0 && lines.length === 0 ? undefined : "services",
              message: "",
              fieldId: draft.specialties.length === 0 && lines.length === 0 ? SERVICE_SPECIALTIES_ID : ORDER_SERVICE_SELECT_ID,
            })}
          >
            {draft.specialties.length === 0 && lines.length === 0 ? tx("К специализации", "Zur Fachrichtung") : tx("К позициям заказа", "Zu den Auftragspositionen")}
          </button>
        </span>
      ) : undefined,
      documents: commercialDocuments.single_order,
      action: leadConverted ? null : (
        <DocumentPackActionButton
          busy={busy === "generate-single_order"}
          disabled={isBusy || !hasValidLine || orderDocumentPeriodIssues.length > 0}
          primary={commercialDocuments.single_order.length === 0 && hasValidLine && orderDocumentPeriodIssues.length === 0}
          ariaDescribedBy={!hasValidLine ? "lead-order-document-needs-services" : orderDocumentPeriodIssues.length > 0 ? "lead-order-document-needs-period" : undefined}
          label={commercialDocuments.single_order.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
          onClick={() => onGenerateCommercialDocument("single_order")}
        />
      ),
      details: (
        <>
          <WizardDocumentRows
            documents={commercialDocuments.single_order}
            signBlockedReason={orderLinesUnsavedText}
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onDelete={onDeleteDocument}
            onChanged={onRefreshDocuments}
            renderPaperSignature={(document) => (
              document.id === orderClientSignature.documentToSign?.id && !demoSignatureCheckSet.has("order_signed_patient")
                ? renderOrderPaperSignature(document, "xs")
                : null
            )}
          />
          {!agencyOrderConfirmationBlocked(signedPatient, signedAgency) && !demoSignatureCheckSet.has("order_signed_agency") ? (
            <div className="px-2.5" data-testid="lead-order-agency-confirmation-docs">
              {renderAgencyOrderConfirmation(false)}
            </div>
          ) : null}
          {commercialDocuments.single_order.length > 0 && readinessChecks.get("order_document_generated") === false ? (
            <Banner tone="warning">{tx("Заказ изменён. Создайте актуальную версию документа и подтвердите подписи заново.", "Der Auftrag wurde geändert. Erstellen Sie die aktuelle Dokumentversion und bestätigen Sie die Unterschriften erneut.")}</Banner>
          ) : null}
          {renderCommercialDocumentError("single_order")}
        </>
      ),
    },
    {
      id: "order_cost_estimate",
      anchorId: ORDER_COST_ESTIMATE_DOCUMENT_ID,
      title: tx("Смета к заказу (KV)", "Kostenvoranschlag zum Einzelauftrag"),
      required: true,
      state: kvOutdated
        ? "outdated"
        : kvSigned
          ? "signed"
          : commercialDocuments.order_cost_estimate.length > 0
            ? "current"
            : !hasValidLine
              ? "blocked"
              : "missing",
      stateLabel: kvOutdated
        ? tx("Устарела", "Veraltet")
        : kvSigned
          ? tx("Подписана", "Unterzeichnet")
          : commercialDocuments.order_cost_estimate.length > 0
            ? tx("Создана", "Erstellt")
            : tx("Не создана", "Nicht erstellt"),
      note: commercialDocuments.order_cost_estimate.length === 0 ? (
        <span data-testid="lead-order-estimate-not-created">
          {tx("Смета к заказу ещё не создана.", "Kostenvoranschlag zum Einzelauftrag wurde noch nicht erstellt.")}
        </span>
      ) : undefined,
      documents: commercialDocuments.order_cost_estimate,
      action: leadConverted ? null : (
        <DocumentPackActionButton
          busy={busy === "generate-order_cost_estimate"}
          disabled={isBusy || !hasValidLine}
          primary={commercialDocuments.order_cost_estimate.length === 0 && hasValidLine}
          label={commercialDocuments.order_cost_estimate.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
          onClick={() => onGenerateCommercialDocument("order_cost_estimate")}
        />
      ),
      details: (
        <>
          <WizardDocumentRows
            documents={commercialDocuments.order_cost_estimate}
            signBlockedReason={orderLinesUnsavedText}
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onDelete={onDeleteDocument}
            onChanged={onRefreshDocuments}
            renderPaperSignature={(document) => (
              estimateStep === "sign" && document.id === estimateDocument?.id
                ? renderEstimatePaperSignature(document, tx("Подписано на бумаге", "Auf Papier unterschrieben"), "xs")
                : null
            )}
          />
          {isRepeatIntake && commercialDocuments.order_cost_estimate.length > 0 && readinessChecks.get("order_cost_estimate_document_generated") === false ? (
            <Banner tone="warning">{tx("Смета к заказу устарела. Создайте актуальную версию.", "Der Kostenvoranschlag zum Auftrag ist veraltet. Erstellen Sie eine aktuelle Version.")}</Banner>
          ) : null}
          {renderCommercialDocumentError("order_cost_estimate")}
        </>
      ),
    },
    {
      id: "cost_estimate",
      anchorId: COST_ESTIMATE_DOCUMENT_ID,
      title: tx("Предварительный расчёт медицинских расходов (VKS)", "Vorläufige medizinische Kostenkalkulation"),
      required: true,
      state: vksOutdated
        ? "outdated"
        : commercialDocuments.cost_estimate.length > 0
          ? "current"
          : costEstimateStatus !== "ready"
            ? "blocked"
            : "missing",
      stateLabel: vksOutdated
        ? tx("Устарел", "Veraltet")
        : commercialDocuments.cost_estimate.length > 0
          ? tx("Создан", "Erstellt")
          : tx("Не создан", "Nicht erstellt"),
      note: costEstimateHint ? (
        <span id={`${COST_ESTIMATE_DOCUMENT_ID}-hint`}>
          {costEstimateHint}
          {costEstimateStatus !== "loading" ? (
            <button
              type="button"
              className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
              onClick={() => onOpenReadinessReason(COST_ESTIMATE_WORK_TYPES_REASON)}
            >
              {tx("Перейти к видам работ", "Zu den Leistungsarten")}
            </button>
          ) : null}
        </span>
      ) : undefined,
      documents: commercialDocuments.cost_estimate,
      action: leadConverted ? null : (
        <DocumentPackActionButton
          busy={busy === "generate-cost_estimate"}
          disabled={isBusy || costEstimateStatus !== "ready"}
          ariaDescribedBy={costEstimateHint ? `${COST_ESTIMATE_DOCUMENT_ID}-hint` : undefined}
          label={commercialDocuments.cost_estimate.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
          onClick={() => onGenerateCommercialDocument("cost_estimate")}
        />
      ),
      details: (
        <>
          <WizardDocumentRows
            documents={commercialDocuments.cost_estimate}
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onDelete={onDeleteDocument}
            onChanged={onRefreshDocuments}
          />
          {vksOutdated ? (
            <Banner tone="warning">
              {tx(
                "Предварительный расчёт не отражает выбранные медицинские виды работ. Создайте новую версию.",
                "Die vorläufige Kostenkalkulation enthält die gewählten medizinischen Leistungsarten nicht. Erstellen Sie eine neue Version.",
              )}
            </Banner>
          ) : null}
          {renderCommercialDocumentError("cost_estimate")}
        </>
      ),
    },
    {
      id: "privacy_consents",
      anchorId: PRIVACY_DOCUMENT_ID,
      title: draftIsMinor
        ? tx("Согласие на передачу данных ребёнка и освобождение от тайны", "Einverständniserklärung (Kind)")
        : tx("Согласие на использование и передачу персональных и медицинских данных", "Einverständniserklärung zur Datenübermittlung"),
      required: true,
      state: dsgvoSigned
        ? "signed"
        : demoSignatureCheckSet.has("dsgvo_signed")
          ? "demo"
          : wizardDocuments.privacy_consents.length > 0
            ? "current"
            : "missing",
      stateLabel: dsgvoSigned
        ? tx("Подписано", "Unterzeichnet")
        : demoSignatureCheckSet.has("dsgvo_signed")
          ? tx("DEMO-подпись", "DEMO-Unterschrift")
          : wizardDocuments.privacy_consents.length > 0
            ? tx("Создано", "Erstellt")
            : tx("Не создано", "Nicht erstellt"),
      documents: wizardDocuments.privacy_consents,
      action: leadConverted ? null : (
        <DocumentPackActionButton
          busy={busy === "generate-privacy_consents"}
          disabled={isBusy}
          label={wizardDocuments.privacy_consents.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
          onClick={() => onGenerateLeadComplianceDocument("privacy_consents")}
        />
      ),
      details: (
        <WizardDocumentRows
          documents={wizardDocuments.privacy_consents}
          complianceKind="dsgvo"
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
      ),
    },
  ];

  if (!draftIsMinor || wizardDocuments.confidentiality_release.length > 0) {
    packRows.push({
      id: "confidentiality_release",
      anchorId: CONFIDENTIALITY_RELEASE_ID,
      title: tx("Освобождение от медицинской тайны", "Schweigepflichtsentbindung"),
      required: !draftIsMinor,
      state: confSigned
        ? "signed"
        : demoSignatureCheckSet.has("confidentiality_release_signed")
          ? "demo"
          : wizardDocuments.confidentiality_release.length > 0
            ? "current"
            : "missing",
      stateLabel: confSigned
        ? tx("Подписано", "Unterzeichnet")
        : demoSignatureCheckSet.has("confidentiality_release_signed")
          ? tx("DEMO-подпись", "DEMO-Unterschrift")
          : wizardDocuments.confidentiality_release.length > 0
            ? tx("Создано", "Erstellt")
            : tx("Не создано", "Nicht erstellt"),
      note: (
        <span data-testid="lead-wizard-confidentiality-release-note">
          {draftIsMinor
            ? tx("Для несовершеннолетнего освобождение от тайны входит в согласие для ребёнка выше.", "Bei Minderjährigen ist die Schweigepflichtsentbindung Teil der Einverständniserklärung für das Kind oben.")
            : tx("Разрешение врачам и клиникам раскрывать сведения, составляющие медицинскую тайну.", "Entbindung der behandelnden Ärzte und Kliniken von der Schweigepflicht.")}
        </span>
      ),
      documents: wizardDocuments.confidentiality_release,
      action: leadConverted || draftIsMinor ? null : (
        <DocumentPackActionButton
          busy={busy === "generate-confidentiality_release"}
          disabled={isBusy}
          label={wizardDocuments.confidentiality_release.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
          onClick={() => onGenerateLeadComplianceDocument("confidentiality_release")}
        />
      ),
      details: (
        <WizardDocumentRows
          documents={wizardDocuments.confidentiality_release}
          complianceKind="confidentiality_release"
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
      ),
    });
  }

  if (leadId) {
    packRows.push({
      id: "lead_self_disclosure",
      anchorId: SELF_DISCLOSURE_SECTION_ID,
      testId: "lead-wizard-self-disclosure-section",
      dataAttrs: {
        "data-available": leadRequestSent ? "true" : "false",
        "data-requirement": selfDisclosureRequirement ?? undefined,
      },
      title: tx("Анкета пациента", "Patientenformular"),
      required: selfDisclosureRequirement === "required",
      state: selfSigned
        ? "signed"
        : wizardDocuments.lead_self_disclosure.length > 0
          ? "current"
          : !leadRequestSent
            ? "waiting"
            : selfDisclosureRequirement === "required"
              ? "missing"
              : "optional",
      stateLabel: selfSigned
        ? tx("Подписана", "Unterzeichnet")
        : wizardDocuments.lead_self_disclosure.length > 0
          ? tx("Создана", "Erstellt")
          : !leadRequestSent
            ? tx("Ожидает отправки анкеты", "Wartet auf Formular")
            : tx("Не создана", "Nicht erstellt"),
      note: (
        <div className="space-y-1.5">
          {selfDisclosureRequirement ? (
            <StatusChip
              tone={selfDisclosureRequirement === "required" ? "info" : "neutral"}
              className="w-fit"
              data-testid="lead-wizard-self-disclosure-requirement"
            >
              {leadSelfDisclosureRequirementLabel(selfDisclosureRequirement, tx)}
            </StatusChip>
          ) : null}
          <p data-testid="lead-wizard-self-disclosure-source">{leadFormSourceNote}</p>
          {leadFormUnavailableHint ? (
            <StatusChip tone="warning" className="wizard-notice w-fit max-w-full items-start whitespace-normal rounded-lg px-2.5 py-1.5" data-testid="lead-wizard-self-disclosure-hint">
              <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
              <span>{leadFormUnavailableHint}</span>
            </StatusChip>
          ) : null}
        </div>
      ),
      documents: wizardDocuments.lead_self_disclosure,
      action: leadConverted ? null : (
        <DocumentPackActionButton
          busy={busy === `generate-${LEAD_SELF_DISCLOSURE_TEMPLATE}`}
          disabled={isBusy || !leadRequestSent}
          title={leadFormUnavailableHint ?? undefined}
          label={wizardDocuments.lead_self_disclosure.length > 0 ? tx("Создать новую версию", "Neue Version erstellen") : tx("Создать документ", "Dokument erstellen")}
          onClick={() => onGenerateLeadComplianceDocument(LEAD_SELF_DISCLOSURE_TEMPLATE)}
        />
      ),
      details: (
        <WizardDocumentRows
          documents={wizardDocuments.lead_self_disclosure}
          complianceKind="other"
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
      ),
    });

    packRows.push({
      id: "gwg_identification",
      anchorId: GWG_SHEETS_SECTION_ID,
      title: gwgSheets.payerIsOrganisation
        ? tx("Листы идентификации по GwG", "Dokumentationsbögen (GwG)")
        : tx("Лист идентификации по GwG", "Dokumentationsbogen natürliche Personen (GwG)"),
      required: true,
      state: gwgSigned
        ? "signed"
        : wizardDocuments.gwg_identification.length > 0
          ? "current"
          : "missing",
      stateLabel: gwgSigned
        ? tx("Подписан", "Unterzeichnet")
        : wizardDocuments.gwg_identification.length > 0
          ? tx("Создан", "Erstellt")
          : tx("Не создан", "Nicht erstellt"),
      documents: wizardDocuments.gwg_identification,
      action: leadConverted ? null : (
        <LeadGwgSheetActions
          plan={gwgSheets}
          documents={wizardDocuments.gwg_identification}
          busy={busy}
          disabled={isBusy}
          tx={tx}
          onGenerate={onGenerateGwgIdentificationSheet}
        />
      ),
      details: (
        <WizardDocumentRows
          documents={wizardDocuments.gwg_identification}
          complianceKind="other"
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
      ),
    });
  }

  if (costAssumptionDocuments.length > 0 || payerSigningDocuments.length > 0) {
    const payerRowState = signedDocumentsRowState([...costAssumptionDocuments, ...payerSigningDocuments]);
    packRows.push({
      id: "payer_documents",
      testId: "lead-wizard-payer-documents-row",
      title: tx("Документы плательщика", "Unterlagen des Zahlers"),
      required: false,
      state: payerRowState === "signed" ? "signed" : "current",
      stateLabel: payerRowState === "signed" ? tx("Подписаны", "Unterzeichnet") : tx("Созданы", "Erstellt"),
      documents: [...costAssumptionDocuments, ...payerSigningDocuments],
      details: (
        <>
          <WizardDocumentRows
            documents={costAssumptionDocuments}
            complianceKind="cost_coverage_declaration"
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onSign={(document, kind) => onSignDocument(document.id, kind)}
            onDelete={onDeleteDocument}
            onChanged={() => { onReloadPayer(); onRefreshDocuments(); }}
          />
          <WizardDocumentRows
            documents={payerSigningDocuments}
            complianceKind="other"
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onSign={canEditPayerLink ? (document, kind) => onSignDocument(document.id, kind) : undefined}
            onDelete={onDeleteDocument}
            onChanged={() => { onReloadPayer(); onRefreshDocuments(); }}
          />
        </>
      ),
    });
  }

  if (wizardDocuments.enhanced_due_diligence.length > 0) {
    packRows.push({
      id: "enhanced_due_diligence",
      testId: "lead-wizard-enhanced-check-row",
      title: enhancedCheckTitle(tx),
      required: amlRequired,
      state: amlSigned ? "signed" : "current",
      stateLabel: amlSigned ? tx("Подписан", "Unterzeichnet") : tx("Создан", "Erstellt"),
      documents: wizardDocuments.enhanced_due_diligence,
      details: (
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
      ),
    });
  }

  packRows.push({
    id: "privacy_information",
    title: tx("Информационный лист о защите персональных данных", "Informationsblatt zum Datenschutz"),
    required: false,
    state: wizardDocuments.privacy_information.length > 0 ? "current" : "optional",
    stateLabel: wizardDocuments.privacy_information.length > 0
      ? tx("Создан", "Erstellt")
      : tx("Необязательно", "Optional"),
    documents: wizardDocuments.privacy_information,
    action: leadConverted ? null : (
      <DocumentPackActionButton
        busy={busy === "generate-privacy_information"}
        disabled={isBusy}
        label={wizardDocuments.privacy_information.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
        onClick={() => onGenerateLeadComplianceDocument("privacy_information")}
      />
    ),
    details: (
      <WizardDocumentRows
        documents={wizardDocuments.privacy_information}
        emptyLabel=""
        lang={lang}
        busy={busy}
        disabled={isBusy}
        tx={tx}
        onOpen={onOpenDocument}
        onDownload={onDownloadDocument}
        onDelete={onDeleteDocument}
        onChanged={onRefreshDocuments}
      />
    ),
  });

  const packageHasUnsigned = documents.some((item) => item.is_latest_version && inLeadIntakeSigningPackage(item)
    && !wizardDocumentIsArchived(item) && item.terms_current !== false && !item.signed_at);

  return (
    <fieldset disabled={leadConverted} className="m-0 min-w-0 space-y-2.5 border-0 p-0">
      {repeatPatientId ? (
        <>
          {patientReview.error ? (
            <Banner tone="error">
              <p>{tx("Не удалось проверить документы пациента", "Patientendokumente konnten nicht geprüft werden")}: {patientReview.error}</p>
              <Button type="button" variant="default" size="sm" onClick={() => void patientReview.refresh().catch(() => undefined)}>
                {tx("Повторить", "Erneut versuchen")}
              </Button>
            </Banner>
          ) : null}
          {patientReview.loading ? (
            <p role="status" className="text-xs text-muted-foreground">
              {tx("Проверка документов пациента…", "Patientendokumente werden geprüft…")}
            </p>
          ) : null}
          {patientReview.readiness ? (
            <OrderPatientDocumentReview
              readiness={patientReview.readiness}
              documents={[...patientReview.documents, ...documents]}
              dateTo={draft.programDateTo || null}
              lang={lang}
              busy={isBusy || patientReview.loading}
              requestRows={requestReviewRows}
              renewedPassportExpiry={readinessChecks.get("identity_document_verified") ? portalIntake?.identification?.id_valid_until ?? null : null}
              onRefresh={onRefreshRepeatReview}
              onOpenDocuments={onFocusConfidentialityRelease}
              onSaveExpiry={onSavePassportExpiry}
            />
          ) : null}
          <Section icon={Archive} title={tx("Сохранённые договоры пациента", "Gespeicherte Patientenverträge")}>
            {periodWarningBanner ? <div className="mb-3">{periodWarningBanner}</div> : null}
            <OrderExistingContractsTable
              contracts={reviewContracts}
              selectedId={contract?.id ?? null}
              lang={lang}
              busy={isBusy || patientReview.loading}
              onSelect={(id) => {
                if (reviewContractIds.has(id)) onSelectFrameworkContract(id);
              }}
            />
            {inheritedContract ? (
              <Button type="button" size="sm" variant="default" disabled={isBusy} onClick={() => onSelectFrameworkContract("")}>
                {tx("Оформить договор для этого обращения", "Vertrag für diese Anfrage erstellen")}
              </Button>
            ) : null}
          </Section>
        </>
      ) : null}

      <Section icon={BookOpenText} className={WIZARD_DOCUMENT_SECTION_CLASS} title={tx("Условия договора", "Vertragsbedingungen")}>
        <div className="wizard-contract-grid grid gap-x-3 gap-y-2 sm:grid-cols-2">
          <Field label={tx("Начало действия договора", "Vertragsbeginn")} htmlFor="lead-contract-valid-from">
            <Input
              id="lead-contract-valid-from"
              type="date"
              required
              className={inputClass}
              value={contract ? contract.valid_from ?? "" : draft.contractValidFrom}
              disabled={isBusy || !contractStartEditable(contract)}
              onChange={(event) => {
                if (contract) onSaveContractStart(contract, event.target.value);
                else onPatch("contractValidFrom", event.target.value);
              }}
            />
          </Field>
          <Field
            label={tx("Граница согласования превышения бюджета", "Mehrkosten-Freigabegrenze")}
            htmlFor={COST_THRESHOLD_ID}
            error={costThresholdError}
            errorId={`${COST_THRESHOLD_ID}-error`}
          >
            <div className="relative">
              <Input
                id={COST_THRESHOLD_ID}
                name="cost_threshold"
                inputMode="decimal"
                aria-invalid={Boolean(costThresholdError)}
                aria-describedby={costThresholdError ? `${COST_THRESHOLD_ID}-error` : undefined}
                className={cn(inputClass, "pr-12 font-mono tabular-nums")}
                placeholder="500,00"
                value={draft.costThreshold}
                onChange={(event) => onPatch("costThreshold", event.target.value)}
              />
              <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center font-mono text-xs text-muted-foreground">
                €
              </span>
            </div>
          </Field>
        </div>
      </Section>

      <Section icon={ShieldCheck} className={WIZARD_DOCUMENT_SECTION_CLASS} title={tx("Согласия и доверенные лица", "Einwilligungen & Vertrauenspersonen")}>
        {portalIntake ? (
          <div className="space-y-1 rounded-lg border border-border/50 bg-muted/20 px-3 py-2 text-xs">
            <PortalInquiryConsentLine intake={portalIntake} tx={tx} />
            <PortalHealthConsentLine intake={portalIntake} tx={tx} />
          </div>
        ) : null}
        <PortalConsentChoiceView intake={portalIntake} tx={tx} />
        {cabinetConsents.privacy && cabinetConsents.healthcare ? null : (
          <div className="space-y-1 rounded-lg border border-border/70 bg-muted/10 px-3 py-2">
            {isRepeatIntake && (!privacyConsentGiven || !healthcareConsentGiven) ? (
              <p data-testid="repeat-consent-note" className="pb-1 text-xs leading-5 text-amber-800">
                {repeatConsentNote(privacyConsentGiven, healthcareConsentGiven, tx)}
              </p>
            ) : null}
            <ToggleRow id={PRIVACY_CONSENT_ID} checked={privacyConsentGiven} disabled={isBusy || cabinetConsents.privacy} withDivider={false} onChange={(checked) => onPatch("privacyConsent", checked)} label={privacyConsentToggleLabel(cabinetConsents, tx)} />
            <ToggleRow id={HEALTHCARE_CONSENT_ID} checked={healthcareConsentGiven} disabled={isBusy || cabinetConsents.healthcare || lead?.medical_fields_hidden === true} withDivider={false} onChange={(checked) => onPatch("healthcareConsent", checked)} label={healthcareConsentToggleLabel(cabinetConsents, tx)} />
            {cabinetConsentsNote(cabinetConsents, tx) ? (
              <StatusChip tone="info" className="wizard-notice w-fit max-w-full items-start whitespace-normal rounded-lg px-2.5 py-1.5" data-testid="cabinet-consents-note">
                <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <span className="min-w-0 leading-5">{cabinetConsentsNote(cabinetConsents, tx)}</span>
              </StatusChip>
            ) : null}
          </div>
        )}
        <div className="space-y-2 rounded-xl border border-border/60 bg-card p-3" data-testid="lead-people">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <AdminSectionTitle icon={Network} className="text-sm">
                  {tx("Лица и учреждения", "Personen und Einrichtungen")}
                </AdminSectionTitle>
                <CountBadge>{peopleRows.length}</CountBadge>
                {formRecipients.names.length > 0 ? (
                  <StatusChip tone={formRecipients.source === "cabinet" ? "info" : "neutral"} className="whitespace-normal" data-testid="consent-form-source">
                    <FileText aria-hidden="true" />
                    <span className="min-w-0">
                      {tx("Форма согласия", "Einverständniserklärung")} · {formRecipients.source === "cabinet"
                        ? staffRecordedLabel(portalIntake?.consent_form, tx) ?? tx("по выбору клиента в кабинете", "nach Wahl des Kunden im Kundenkabinett")
                        : tx("контакты GMED — клиент в кабинете не выбирал", "Kontakte von GMED – keine Wahl im Kundenkabinett")}
                    </span>
                  </StatusChip>
                ) : null}
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                data-testid="lead-person-add"
                disabled={isBusy}
                onClick={() => {
                  if (canAddTrustedPerson) onSetStaffPersonTarget({ kind: "add", draft: blankRecipient() });
                  else onOpenNewTrustedContact();
                }}
              >
                <Plus aria-hidden="true" className="size-3.5" />
                {tx("Добавить лицо", "Person hinzufügen")}
              </Button>
            </div>
          </div>
          {peopleRows.length === 0 ? (
            <EmptyCell>
              {tx("Лица и учреждения пока не добавлены", "Noch keine Personen oder Einrichtungen hinzugefügt")}
            </EmptyCell>
          ) : (
            <ul aria-label={tx("Лица и учреждения", "Personen und Einrichtungen")} className="space-y-2">
              {peopleRows.map((row) => {
                const contact = row.contact;
                if (!contact) {
                  return row.cabinet ? <CabinetPersonRow key={row.key} person={row.cabinet} tx={tx} lang={lang} edit={cabinetEdit(row.cabinet)} recordedBy={staffRecordedLabel(portalIntake?.disclosure, tx)} inConsentForm={inConsentForm(row.cabinet.name)} /> : null;
                }
                const edit = row.cabinet ? cabinetEdit(row.cabinet) : null;
                return (
                  <li key={row.key} className="flex flex-wrap items-start gap-3 rounded-xl border border-border/60 bg-card p-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <UserRound aria-hidden="true" className="size-4 shrink-0 text-foreground" />
                        <span className="min-w-0 break-words text-sm font-semibold text-foreground">{contact.name}</span>
                        {contact.relation ? (
                          <StatusChip className={PARENT_ROLE_CHIP_CLASS}>{trustedContactRelationLabel(contact.relation, tx)}</StatusChip>
                        ) : null}
                        {gwgDataContactIds.has(contact.id) ? (
                          <StatusChip tone="info" data-testid="trusted-contact-gwg-badge">
                            {tx("Представитель (GwG)", "Vertreter/in (GwG)")}
                          </StatusChip>
                        ) : null}
                        {row.cabinet ? <CabinetRecipientBadge tx={tx} inConsentForm={inConsentForm(contact.name)} />
                          : inConsentForm(contact.name) ? <ConsentFormBadge tx={tx} /> : null}
                      </div>
                      <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 text-xs text-foreground">
                        {contact.birthDate ? <StatusChip tone="info"><CalendarDays aria-hidden="true" />{germanDocumentDate(contact.birthDate)}</StatusChip> : null}
                        {contact.email ? <StatusChip tone="neutral" className="whitespace-normal text-foreground"><Mail aria-hidden="true" /><span className="min-w-0 break-all">{contact.email}</span></StatusChip> : null}
                        {contact.phone ? <StatusChip tone="neutral" className="text-foreground"><Phone aria-hidden="true" />{contact.phone}</StatusChip> : null}
                        {contact.address ? <span className="inline-flex min-w-0 items-start gap-1.5 text-sm"><MapPin aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" /><span className="break-words">{contact.address}</span></span> : null}
                        {contact.scopeCodes?.length ? (
                          <div className="flex w-full flex-wrap items-center gap-2" data-testid="trusted-contact-scope-summary">
                            <span className="font-mono text-xs text-foreground/80">{tx("Объём информации:", "Auskunftsumfang:")}</span>
                            {normalizeScopeCodes(contact.scopeCodes).map((code) => <StatusChip key={code} tone="info">{staffScopeSummary([code], lang === "de" ? "de" : "ru")}</StatusChip>)}
                          </div>
                        ) : null}
                      </div>
                      {row.cabinet ? (
                        <div className="flex items-start gap-2">
                          <div className="min-w-0 flex-1"><CabinetPersonDetails person={row.cabinet} tx={tx} lang={lang} /></div>
                          {edit ? <div className="mt-2"><CabinetPersonActions target={edit} tx={tx} /></div> : null}
                        </div>
                      ) : null}
                      {serverContactError?.contactId === contact.id ? (
                        <p role="alert" className="mt-1 text-xs font-medium text-destructive" data-testid="trusted-contact-server-error">
                          {serverContactError.message}
                        </p>
                      ) : null}
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      {leadId && onNewRequestForPerson && !contact.relatedPatientId ? (
                        <Button
                          type="button"
                          variant="outline"
                          size="icon-sm"
                          title={newRequestForPersonLabel(tx)}
                          aria-label={`${newRequestForPersonLabel(tx)}: ${contact.name}`}
                          data-testid="trusted-contact-new-request"
                          disabled={isBusy}
                          onClick={() => void onFlushAutosave().then(() => onNewRequestForPerson({ lead_id: leadId, contact_id: contact.id })).catch(onShowError)}
                        >
                          <UserRoundPlus aria-hidden="true" className="size-3.5" />
                        </Button>
                      ) : null}
                      {canAddTrustedPerson && !row.cabinet && !actsForLeadRelation(contact.relation) ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 text-xs"
                          data-testid="trusted-contact-to-person"
                          disabled={isBusy}
                          onClick={() => onSetStaffPersonTarget({ kind: "add", draft: trustedPersonDraftFromContact(contact), fromContact: contact })}
                        >
                          <UserRoundPlus aria-hidden="true" className="size-3.5" />
                          {tx("В доверенные лица", "Als Vertrauensperson")}
                        </Button>
                      ) : null}
                      {row.cabinet && !actsForLeadRelation(contact.relation) ? null : (
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          title={tx("Редактировать контакт", "Kontakt bearbeiten")}
                          aria-label={`${tx("Редактировать контакт", "Kontakt bearbeiten")}: ${contact.name}`}
                          onClick={() => onOpenTrustedContact(contact)}
                        >
                          <Pencil aria-hidden="true" className="size-3.5" />
                        </Button>
                      )}
                      {gwgDataContactIds.has(contact.id) ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 text-xs text-destructive hover:text-destructive"
                          disabled={isBusy}
                          aria-label={`${tx("Убрать данные GwG", "GwG-Angaben entfernen")}: ${contact.name}`}
                          onClick={() => onRequestRemoveGwgData(contact)}
                        >
                          {busy === `remove-gwg-data-${contact.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
                          {tx("Убрать данные GwG", "GwG-Angaben entfernen")}
                        </Button>
                      ) : null}
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        className="text-destructive hover:text-destructive"
                        title={tx("Удалить контакт", "Kontakt entfernen")}
                        aria-label={`${tx("Удалить контакт", "Kontakt entfernen")}: ${contact.name}`}
                        disabled={isBusy}
                        onClick={() => onRequestRemoveTrustedContact(contact)}
                      >
                        <Trash2 aria-hidden="true" className="size-3.5" />
                      </Button>
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </Section>

      <WizardDocumentsPackTable
        rows={packRows}
        tx={tx}
        headerAccessory={leadId && !leadConverted ? (
          <LeadSigningPackageSendButton
            leadId={leadId}
            paperCopies={!packageHasUnsigned}
            contractDocument={inheritedContract ? null : sortWizardDocumentsNewestFirst(commercialDocuments.framework_contract)[0] ?? null}
            orderDocument={sortWizardDocumentsNewestFirst(commercialDocuments.single_order)[0] ?? null}
            outdatedDocumentIds={documents.filter((item) => item.terms_current === false).map((item) => item.id)}
            onDone={onRefreshDocuments}
          />
        ) : undefined}
      />

      {leadId && !leadConverted ? (
        <LeadTemplateDocument
          leadId={leadId}
          lang={lang}
          disabled={isBusy}
          onGenerated={onRefreshDocuments}
        />
      ) : null}

      {supplementaryDocuments.length > 0 ? (
        <WizardCollapsibleCard
          title={tx("Другие документы", "Weitere Dokumente")}
          badge={<CountBadge>{supplementaryDocuments.length}</CountBadge>}
          defaultOpen={false}
        >
          <WizardDocumentRows
            documents={supplementaryDocuments}
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onDelete={onDeleteDocument}
            onChanged={onRefreshDocuments}
          />
        </WizardCollapsibleCard>
      ) : null}
    </fieldset>
  );
}
