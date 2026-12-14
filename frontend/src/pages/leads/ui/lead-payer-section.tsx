import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, CircleAlert, LoaderCircle, Wallet } from "lucide-react";

import { portalTabTone } from "@/components/ui/portal-tab-style";
import { Banner, Section, selectClass, StatusBadge } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { StatusChip } from "@/components/ui/status-chip";
import { ApiRequestError } from "@/lib/api";
import { cn } from "@/lib/utils";
import { uploadDocument } from "@/pages/documents/data/document-api";
import { LeadConfirmDialog } from "@/pages/leads/ui/lead-confirm-dialog";
import {
  saveLeadPayerContactConsent,
  saveLeadPayerCostEstimateConsent,
  type StaffConsentRecord,
} from "@/pages/patient-lead/lead-request-api";

import {
  normalizeLeadPortalBilling,
  type LeadPortalEnhancedDetails,
  type LeadPortalIntake,
  type PatientFieldMarker,
} from "../data/lead-portal-intake-api";
import { runWithErrorHandling, runWithFinally } from "../model/async-runner";
import { billingStatements, portalInvoiceTo } from "../model/lead-gwg-statements";
import {
  PAYER_SECTION_ID,
  chosenPayerRepresentative,
  costEstimateConsentLine,
  invoiceTaxFieldsShown,
  isOrganisationPayerForm,
  payerChangeDropsConsents,
  payerDeclarationPrefillForm,
  payerDeclarationToForm,
  payerFormMissing,
  payerKindOptions,
  payerReasonLabel,
  payerRelationshipTextShown,
  payerStatusBadge,
  taxNumberFormatWarning,
  vatIdFormatWarning,
  withPayerDeclarationField,
  withReplacedPayer,
  type PayerDeclaration,
  type PayerDeclarationForm,
  type PayerDeclarationResponse,
  type PayerRepresentative,
  type Tx,
} from "../model/lead-payer";
import { createPayerAutosave, type PayerAutosave, type PayerAutosaveState } from "../model/lead-payer-autosave";
import { payerPaperPathDerived } from "../model/lead-payer-paper";
import { staffRecordedLabel } from "../model/lead-portal-consents";
import type { LeadPayerLinkController } from "../model/use-lead-payer-link";
import { LeadPayerPaymentRoute } from "./lead-payer-payment-route";
import { PatientFieldBadge, useMarkerKind } from "./lead-wizard-portal-intake";
import { LeadPayerAmlPanel } from "./payer-section/lead-payer-aml-panel";
import { LeadPayerInvoiceRecipientPanel } from "./payer-section/lead-payer-invoice-recipient-panel";
import {
  LeadPayerConsentsPanel,
  LeadPayerQuestionnairePanel,
  LeadPayerThirdPartyFields,
} from "./payer-section/lead-payer-third-party-panel";
import {
  MAX_EVIDENCE_FILE_SIZE,
  PAYER_ICONS,
  PayerField,
  PayerRepresentativeCard,
  payerEmailFormatInvalid,
  payerEmailInvalid,
  payerPhoneInvalid,
} from "./payer-section/payer-section-shared";

export { PayerRepresentativeCard } from "./payer-section/payer-section-shared";
export {
  LeadPayerSignatureFlow,
  type LeadPayerSignatureFlowPackage,
} from "./payer-section/lead-payer-signature-flow";

type LeadPayerDeclarationSectionProps = {
  leadId: string;
  data: PayerDeclarationResponse | null;
  loading: boolean;
  loadError: unknown;
  disabled: boolean;
  canEdit: boolean;
  lang: string;
  tx: Tx;
  onSave: (form: PayerDeclarationForm) => Promise<unknown>;
  registerAutosave?: (flush: () => Promise<boolean>) => (() => void);
  errorText: (error: unknown) => string;
  patientMarker?: PatientFieldMarker | null;
  payerLink?: LeadPayerLinkController | null;
  payerLinkCanEdit?: boolean;
  leadLanguage?: string | null;
  onPayerLinkSent?: () => void;
  onOpenPayerDocument?: (documentId: string, title: string) => void;
  enhancedDetails?: LeadPortalEnhancedDetails | null;
  portalIntake?: LeadPortalIntake | null;
  prefill?: PayerDeclaration | null;
  prefillRepresentative?: PayerRepresentative | null;
  amlSlot?: HTMLElement | null;
  amlPartHidden?: boolean;
  amlPartOnly?: boolean;
};

export function LeadPayerDeclarationSection(props: LeadPayerDeclarationSectionProps) {
  return <LeadPayerDeclarationSectionInner key={props.leadId} {...props} />;
}

function LeadPayerDeclarationSectionInner({
  leadId,
  data,
  loading,
  loadError,
  disabled,
  canEdit,
  lang,
  tx,
  onSave,
  registerAutosave,
  errorText,
  patientMarker,
  payerLink,
  payerLinkCanEdit,
  leadLanguage,
  onPayerLinkSent,
  onOpenPayerDocument,
  enhancedDetails,
  portalIntake: portalIntakeProp,
  prefill: prefillProp,
  prefillRepresentative: prefillRepresentativeProp,
  amlSlot: amlSlotProp,
  amlPartHidden: amlPartHiddenProp,
  amlPartOnly: amlPartOnlyProp,
}: LeadPayerDeclarationSectionProps) {
  const portalIntake = portalIntakeProp ?? null;
  const prefill = prefillProp ?? null;
  const prefillRepresentative = prefillRepresentativeProp ?? null;
  const amlSlot = amlSlotProp ?? null;
  const amlPartHidden = amlPartHiddenProp ?? false;
  const amlPartOnly = amlPartOnlyProp ?? false;
  const inAmlBlock = (node: ReactNode) => (amlSlot ? createPortal(node, amlSlot) : amlPartHidden ? null : node);
  const prefillActive = !data?.declaration && Boolean(prefill);
  const prefillForm = (declaration: PayerDeclaration) =>
    payerDeclarationPrefillForm(declaration, { previous: prefillRepresentative, current: data?.status.representatives ?? [] });
  const initialForm = (): PayerDeclarationForm =>
    !data?.declaration && prefill ? prefillForm(prefill) : payerDeclarationToForm(data?.declaration);
  const [form, setForm] = useState<PayerDeclarationForm>(initialForm);
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState<"upload" | null>(null);
  const [confirmingPrefill, setConfirmingPrefill] = useState(false);
  const [message, setMessage] = useState<{ tone: "error" | "success"; text: string } | null>(null);
  const [autosave, setAutosave] = useState<PayerAutosaveState>({ status: "idle", dirty: false, error: null });
  const [evidenceName, setEvidenceName] = useState("");
  const [questionnaireView, setQuestionnaireView] = useState<{ leadId: string; path: "link" | "paper" } | null>(null);
  const [paperDocumentCount, setPaperDocumentCount] = useState<{ leadId: string; count: number } | null>(null);
  const [consentLossAsked, setConsentLossAsked] = useState(false);
  const consentLossAccepted = useRef(false);
  const [recordingConsents, setRecordingConsents] = useState(false);
  const loadedFor = useRef<string | null>(null);
  const formRef = useRef(form);
  const unqueuedEditRef = useRef(false);
  const autosaveRef = useRef<PayerAutosave | null>(null);
  const mayFlushRef = useRef(canEdit && !disabled);
  const activeLeadRef = useRef(leadId);
  const registerAutosaveRef = useRef(registerAutosave);
  useLayoutEffect(() => {
    activeLeadRef.current = leadId;
    mayFlushRef.current = canEdit && !disabled;
    registerAutosaveRef.current = registerAutosave;
  }, [leadId, canEdit, disabled, registerAutosave]);

  useEffect(() => {
    const queue = createPayerAutosave(formRef.current, (next) => {
      if (activeLeadRef.current !== leadId) return;
      setAutosave(next);
      setDirty(next.dirty || unqueuedEditRef.current);
    });
    autosaveRef.current = queue;
    const unregister = registerAutosaveRef.current?.(() => (payerEmailInvalid(formRef.current) ? Promise.resolve(false) : queue.flush()));
    return () => {
      queue.setEnabled(mayFlushRef.current);
      void queue.dispose(mayFlushRef.current);
      unregister?.();
      if (autosaveRef.current === queue) autosaveRef.current = null;
    };
  }, [leadId]);

  useEffect(() => {
    autosaveRef.current?.setEnabled(canEdit && !disabled && busy !== "upload" && !(loading && !data));
  }, [leadId, canEdit, disabled, busy, loading, data]);

  useEffect(() => {
    const prefillKey = prefillActive
      ? `prefill-${prefill?.updated_at ?? ""}-${(data?.status.representatives ?? []).map((person) => person.id).join(",")}`
      : "";
    const key = `${leadId}:${data?.declaration?.updated_at ?? "none"}:${data?.declaration?.payer_informed_at ?? ""}:${prefillKey}`;
    if (dirty && loadedFor.current?.startsWith(`${leadId}:`)) return;
    if (loadedFor.current === key) return;
    loadedFor.current = key;
    const next = prefillActive && prefill
      ? payerDeclarationPrefillForm(prefill, { previous: prefillRepresentative, current: data?.status.representatives ?? [] })
      : payerDeclarationToForm(data?.declaration);
    formRef.current = next;
    setForm(next);
    autosaveRef.current?.setBaseline(next);
  }, [data, dirty, leadId, prefill, prefillActive, prefillRepresentative]);

  const queueSave = (next: PayerDeclarationForm) => {
    unqueuedEditRef.current = false;
    const queue = autosaveRef.current;
    queue?.schedule(next, async (snapshot) => {
      await onSave(snapshot);
      if (activeLeadRef.current === leadId && autosaveRef.current === queue) void payerLink?.reload();
    });
  };

  const patch = <K extends keyof PayerDeclarationForm>(key: K, value: PayerDeclarationForm[K]) => {
    const next = withPayerDeclarationField(formRef.current, key, value);
    formRef.current = next;
    setDirty(true);
    setMessage(null);
    setForm(next);
    unqueuedEditRef.current = true;
    if (payerEmailInvalid(next)) return;
    if (next.kind === "representative" && !next.representativeId) return;
    if (!consentLossAccepted.current && payerChangeDropsConsents(data?.declaration, next)) {
      if (key !== "firstName" && key !== "lastName" && key !== "birthDate" && key !== "organisationName") {
        setConsentLossAsked(true);
      }
      return;
    }
    queueSave(next);
  };

  const settlePayerIdentity = () => {
    if (!unqueuedEditRef.current) return;
    const next = formRef.current;
    if (payerEmailInvalid(next) || (next.kind === "representative" && !next.representativeId)) return;
    if (!consentLossAccepted.current && payerChangeDropsConsents(data?.declaration, next)) {
      setConsentLossAsked(true);
      return;
    }
    queueSave(next);
  };

  const recordConsents = async (recorded: StaffConsentRecord) => {
    setRecordingConsents(true);
    setMessage(null);
    await runWithErrorHandling(
      async () => {
        await saveLeadPayerContactConsent(leadId, recorded);
        await saveLeadPayerCostEstimateConsent(leadId, true, recorded);
        consentLossAccepted.current = false;
        onPayerLinkSent?.();
        void payerLink?.reload();
      },
      (error) => {
        if (activeLeadRef.current === leadId) setMessage({ tone: "error", text: errorText(error) });
      },
      () => {
        setRecordingConsents(false);
      },
    );
  };

  const minor = data?.status.minor === true;
  const recipientByStaff = useMarkerKind("invoice_recipient") === "staff";
  const representatives = data?.status.representatives ?? [];
  const chosenRepresentative = chosenPayerRepresentative(form, data?.status);
  const chooseKind = (kind: PayerDeclarationForm["kind"]) => {
    if (data?.declaration?.payer_kind === kind && formRef.current.kind === "representative" && !formRef.current.representativeId) {
      const stored = payerDeclarationToForm(data.declaration);
      formRef.current = stored;
      unqueuedEditRef.current = false;
      setForm(stored);
      setDirty(false);
      return;
    }
    patch("kind", kind);
    if (kind === "representative" && !formRef.current.representativeId && representatives.length === 1) {
      patch("representativeId", representatives[0].id);
    }
  };

  const readOnly = disabled || !canEdit || busy !== null || (loading && !data);
  const confirmPrefill = async () => {
    const current = formRef.current;
    if (payerEmailInvalid(current)) return;
    setConfirmingPrefill(true);
    setMessage(null);
    await runWithErrorHandling(
      async () => {
        await onSave(current);
        if (activeLeadRef.current === leadId) void payerLink?.reload();
      },
      (error) => {
        if (activeLeadRef.current === leadId) setMessage({ tone: "error", text: errorText(error) });
      },
      () => {
        setConfirmingPrefill(false);
      },
    );
  };
  const thirdParty = form.kind === "third_party";
  const typed = form.payerTypeSupport !== "unsupported";
  const organisation = isOrganisationPayerForm(form);
  const relationshipTextShown = payerRelationshipTextShown(form, data?.declaration);
  const payingParent = form.kind === "third_party" && data?.status.paying_parent === true;
  const missing = payerFormMissing(
    form,
    data?.status.source_of_funds_required !== false,
    payingParent,
    minor,
    form.kind !== "self" && data?.declaration?.payer_kind === form.kind && data?.funds?.payer?.entered_by === "payer",
  )
    .filter((code) => !(code === "payer_representative_missing" && form.kind === "representative" && representatives.length === 0));
  const amlPartElsewhere = amlPartHidden && !amlSlot;
  const missingLabel = (code: string) => {
    const label = payerReasonLabel(code, tx, thirdParty ? form.payerType : null);
    return amlPartElsewhere && (code === "payer_source_of_funds_missing" || code === "payer_beneficial_owner_missing")
      ? `${label} ${tx("(в форме усиленной проверки)", "(im Prüfbogen der verstärkten Prüfung)")}`
      : label;
  };
  const emailInvalid = payerEmailFormatInvalid(form);
  const phoneRefused = autosave.status === "error"
    && autosave.error instanceof ApiRequestError
    && autosave.error.body?.error === "payer_phone_invalid";
  const phoneInvalid = payerPhoneInvalid(form) || phoneRefused;
  const emailDomainRefused = autosave.status === "error"
    && autosave.error instanceof ApiRequestError
    && autosave.error.body?.error === "payer_email_domain_no_mail";
  const vatIdWarning = vatIdFormatWarning(form.invoiceVatId, tx);
  const taxNumberWarning = taxNumberFormatWarning(form.invoiceTaxNumber, tx);
  const statusBadge = payerStatusBadge(data?.status, tx, prefillActive);
  const informedAt = data?.declaration?.payer_informed_at ?? null;
  const informedViaLink = data?.declaration?.payer_informed_via === "link";
  const contactConsentAt = data?.declaration?.contact_consent_at ?? null;
  const contactConsentWay = staffRecordedLabel({
    recorded_how: data?.declaration?.contact_consent_recorded_how,
    recorded_note: data?.declaration?.contact_consent_recorded_note,
  }, tx);
  const costEstimateConsent = costEstimateConsentLine(data, tx);
  const cabinetHidden = portalIntake?.identification_hidden === true;
  const cabinet = cabinetHidden ? null : portalIntake;
  const cabinetBilling = cabinet?.billing ?? null;
  const organisationMask = cabinet?.payer_organisation ?? null;
  const invoiceTo = cabinetBilling ? portalInvoiceTo(cabinetBilling) : data?.declaration?.invoice_to;
  const invoiceToKnown = invoiceTo !== undefined;
  const recipientBilling = cabinetHidden
    ? null
    : cabinetBilling ?? (data?.declaration && invoiceToKnown ? normalizeLeadPortalBilling(data.declaration) : null);
  const recipientRows = recipientBilling
    ? billingStatements(
        recipientBilling, tx, lang, false, minor, cabinet?.identification?.payment_background ?? null, recipientByStaff,
        organisationMask?.legal_form ?? data?.declaration?.organisation_legal_form ?? null,
        data?.declaration ?? null,
      ).invoice
    : [];
  const stepThreeAnswered = recipientRows.some((row) => row.key === "invoice_recipient");
  const recipientStatements = recipientBilling && invoiceTo
    ? recipientRows.filter((row) => row.key !== "invoice_tax" && !(stepThreeAnswered && row.key === "invoice_to"))
    : [];
  const invoiceTaxEditable = invoiceTaxFieldsShown(form)
    && (recipientStatements.length > 0
      || Boolean(data?.declaration?.invoice_vat_id?.trim() || data?.declaration?.invoice_tax_number?.trim()));
  const leadSelfFunds = data?.declaration?.payer_kind === "self" && enhancedDetails
    ? {
        proofDocuments: enhancedDetails.funds_proof_documents ?? null,
        proofRequired: enhancedDetails.asks.funds_proof ?? false,
        updatedAt: enhancedDetails.updated_at ?? null,
      }
    : null;
  const selfFundsShown = Boolean(leadSelfFunds?.proofDocuments
    && (leadSelfFunds.proofDocuments.length > 0 || leadSelfFunds.proofRequired));
  const ownFunds = form.kind === "self";
  const storedOwnFunds = data?.declaration?.payer_kind === "self" ? data.funds?.patient ?? null : null;
  const ownFundsAuthor = form.selfFundsTouched ? "staff" : storedOwnFunds?.entered_by ?? data?.declaration?.self_funds_entered_by ?? null;
  const payerFunds = !ownFunds && data?.declaration?.payer_kind === form.kind ? data?.funds?.payer ?? null : null;
  const payerAnswered = payerFunds?.entered_by === "payer";
  const payerIdentification = data?.status.identification ?? null;
  const paperAvailable = Boolean(payerIdentification && !payingParent && data?.declaration?.payer_kind === "third_party");
  const showQuestionnairePaths = paperAvailable || Boolean(payerLink?.data || payerLink?.error);
  const paperCount = paperDocumentCount?.leadId === leadId ? paperDocumentCount.count : 0;
  const questionnairePath = questionnaireView?.leadId === leadId
    ? questionnaireView.path
    : payerPaperPathDerived(payerIdentification, paperCount, Boolean(payerLink?.data?.questionnaire?.submitted_at)) ? "paper" : "link";
  const showPaperPath = paperAvailable && (questionnairePath === "paper" || !payerLink);
  const payerStatementOnFile = Boolean(payerIdentification
    && (payerIdentification.identified || payerIdentification.statement_sent || payerIdentification.self_disclosure_signed));
  const patientAboutPayer = form.kind === "third_party" ? data?.funds?.payer_stated_by_patient ?? null : null;
  const sourceRequired = data?.status.source_of_funds_required !== false && !payerAnswered;
  const staffProofLabel = !leadSelfFunds?.proofRequired
    ? tx("Подтверждение источника средств (необязательно)", "Nachweis der Herkunft der Mittel (optional)")
    : (leadSelfFunds.proofDocuments?.length ?? 0) > 0
      ? tx(
        "Подтверждение источника средств обязательно (усиленная проверка): загружено пациентом, см. ниже",
        "Nachweis der Herkunft der Mittel erforderlich (verstärkte Prüfung): vom Patienten hochgeladen, siehe unten",
      )
      : tx(
        "Подтверждение источника средств обязательно (усиленная проверка): пациент ещё не загрузил",
        "Nachweis der Herkunft der Mittel erforderlich (verstärkte Prüfung): vom Patienten noch nicht hochgeladen",
      );

  async function uploadEvidence(file: File | undefined) {
    if (!file) return;
    if (file.size > MAX_EVIDENCE_FILE_SIZE) {
      setMessage({
        tone: "error",
        text: tx("Размер файла не должен превышать 25 МБ", "Die Datei darf höchstens 25 MB groß sein"),
      });
      return;
    }
    setBusy("upload");
    setMessage(null);
    const uploadQueue = autosaveRef.current;
    const uploadIsCurrent = () => activeLeadRef.current === leadId && autosaveRef.current === uploadQueue;
    await runWithFinally(
      async () => {
        try {
          const body = new FormData();
          body.set("lead_id", leadId);
          body.set("file", file);
          body.set("auto_name", "Nachweis Herkunft der Mittel");
          body.set("art", "source_of_funds_evidence");
          body.set("category", "finance_source_of_funds");
          body.set("access_category", "financial");
          const uploaded = await uploadDocument(body);
          if (!uploadIsCurrent()) return;
          setEvidenceName(file.name);
          patch("sourceOfFundsDocumentId", uploaded.id);
        } catch (error) {
          if (uploadIsCurrent()) setMessage({ tone: "error", text: errorText(error) });
        }
      },
      () => {
        if (uploadIsCurrent()) setBusy(null);
      },
    );
  }

  const amlPart = inAmlBlock(
    <LeadPayerAmlPanel
      leadId={leadId}
      form={form}
      readOnly={readOnly}
      canEdit={canEdit}
      busyUpload={busy === "upload"}
      amlSlot={amlSlot}
      ownFunds={ownFunds}
      ownFundsAuthor={ownFundsAuthor}
      payerAnswered={payerAnswered}
      payerFunds={payerFunds}
      payingParent={payingParent}
      payerStatementOnFile={payerStatementOnFile}
      patientAboutPayer={patientAboutPayer}
      sourceRequired={sourceRequired}
      evidenceName={evidenceName}
      staffProofLabel={staffProofLabel}
      leadSelfFunds={leadSelfFunds}
      selfFundsShown={selfFundsShown}
      tx={tx}
      patch={patch}
      onUploadEvidence={(file) => void uploadEvidence(file)}
      onClearEvidence={() => {
        setEvidenceName("");
        patch("sourceOfFundsDocumentId", "");
      }}
    />,
  );
  if (amlPartOnly) return <>{amlPart}</>;

  const payerKindSwitch = (
    <div role="radiogroup" aria-label={tx("Кто платит", "Wer zahlt")} className="inline-flex max-w-full flex-wrap gap-0.5 rounded-lg border border-border bg-card p-0.5">
      {payerKindOptions(minor, form.kind, tx).map(([kind, label]) => {
        const PayerIcon = PAYER_ICONS[kind];
        return (
          <label key={kind} className="relative min-w-0">
            <input
              type="radio"
              name={`lead-payer-kind-${leadId}`}
              className="peer sr-only"
              value={kind}
              checked={form.kind === kind}
              disabled={readOnly}
              onChange={() => chooseKind(kind)}
            />
            <span className={cn(
              "flex min-h-7 cursor-pointer items-center gap-1.5 rounded-md border px-2.5 py-1 text-xs leading-4 transition-colors peer-focus-visible:ring-2 peer-focus-visible:ring-ring/30 peer-disabled:cursor-default peer-disabled:opacity-60",
              portalTabTone(form.kind === kind),
            )}>
              <PayerIcon aria-hidden="true" className="size-3.5 shrink-0 text-foreground" />
              {label}
            </span>
          </label>
        );
      })}
    </div>
  );

  return (
    <div id={PAYER_SECTION_ID} tabIndex={-1} className="focus:outline-none">
      <Section
        icon={Wallet}
        className="rounded-xl border border-border bg-card p-3"
        title={(
          <span className="inline-flex flex-wrap items-center gap-2">
            <span>{tx("Кто платит", "Wer zahlt")}</span>
            <span className="inline-flex" data-testid="lead-payer-status-badge" title={statusBadge.hint}>
              <StatusBadge tone={statusBadge.tone}>{statusBadge.label}</StatusBadge>
            </span>
            {patientMarker && !dirty ? <PatientFieldBadge marker={patientMarker} tx={tx} /> : null}
          </span>
        )}
        accessory={(
          <div className="flex flex-wrap items-center justify-end gap-2">
            {canEdit && autosave.status !== "idle" ? (
              <StatusChip
                tone={autosave.status === "error" ? "error" : autosave.status === "saved" ? "success" : "neutral"}
                role="status"
                data-testid="lead-payer-autosave-status"
                data-status={autosave.status}
              >
                {autosave.status === "saving" ? <LoaderCircle aria-hidden="true" className="animate-spin" /> : null}
                {autosave.status === "saving" ? tx("Сохраняется…", "Wird gespeichert…")
                  : autosave.status === "saved" ? tx("Сохранено", "Gespeichert")
                    : autosave.status === "error" ? tx("Не сохранено", "Nicht gespeichert")
                      : !form.kind ? tx("Выберите, кто платит", "Bitte wählen, wer zahlt")
                        : tx("Есть несохранённые изменения", "Ungespeicherte Änderungen")}
              </StatusChip>
            ) : null}
            {payerKindSwitch}
          </div>
        )}
      >
        {loadError && !data && !(loadError instanceof ApiRequestError && loadError.status === 404)
          ? <Banner tone="error">{errorText(loadError)}</Banner>
          : null}
        {loading && !data ? (
          <p className="text-xs text-muted-foreground">{tx("Загружается…", "Wird geladen…")}</p>
        ) : null}
        {prefillActive && canEdit ? (
          <div className="flex flex-wrap items-center gap-2 rounded-lg border border-sky-200 bg-sky-50 px-3 py-2" data-testid="lead-payer-prefill-note">
            <p className="min-w-0 flex-1 text-xs leading-5 text-sky-800">
              {tx(
                "Заполнено по декларации плательщика из прошлого обращения. Проверьте данные.",
                "Aus der Zahlererklärung der letzten Anfrage übernommen. Bitte prüfen.",
              )}
            </p>
            <Button
              type="button"
              size="sm"
              variant="default"
              className="h-7 shrink-0"
              disabled={readOnly || confirmingPrefill}
              data-testid="lead-payer-prefill-confirm"
              onClick={() => void confirmPrefill()}
            >
              {confirmingPrefill ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Check aria-hidden="true" className="size-3.5" />}
              {tx("Данные верны", "Angaben stimmen")}
            </Button>
          </div>
        ) : null}

        <LeadPayerInvoiceRecipientPanel
          recipientStatements={recipientStatements}
          recipientUpdatedAt={cabinetBilling?.recipient_updated_at}
          invoiceTaxEditable={invoiceTaxEditable}
          form={form}
          readOnly={readOnly}
          vatIdWarning={vatIdWarning}
          taxNumberWarning={taxNumberWarning}
          tx={tx}
          patch={patch}
        />

        {form.kind === "representative" ? (
          <div className="space-y-3" data-testid="lead-payer-representative">
            {representatives.length > 0 ? (
              <PayerField label={tx("Кто из родителей / представителей платит", "Welcher Elternteil / Vertreter zahlt")} className="max-w-md" required>
                <NativeComboboxSelect
                  value={form.representativeId}
                  className={selectClass}
                  disabled={readOnly}
                  aria-label={tx("Кто из родителей / представителей платит", "Welcher Elternteil / Vertreter zahlt")}
                  onChange={(event) => patch("representativeId", event.target.value)}
                >
                  <option value="">{tx("Выберите", "Auswählen")}</option>
                  {representatives.map((person) => (
                    <option key={person.id} value={person.id}>{person.name || "—"}</option>
                  ))}
                </NativeComboboxSelect>
              </PayerField>
            ) : (
              <Banner tone="warning">
                {tx(
                  "Сначала укажите родителей / законных представителей ребёнка в блоке представителей.",
                  "Bitte zuerst die Eltern / gesetzlichen Vertreter des Kindes im Vertreterblock erfassen.",
                )}
              </Banner>
            )}
            {chosenRepresentative ? (
              <PayerRepresentativeCard person={chosenRepresentative} lang={lang} tx={tx} />
            ) : null}
          </div>
        ) : null}
        {payingParent ? (
          <p className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs leading-5 text-emerald-800" data-testid="lead-payer-paying-parent">
            {tx(
              "Платит один из родителей — законный представитель ребёнка.",
              "Es zahlt ein Elternteil als gesetzlicher Vertreter des Kindes.",
            )}
            {canEdit && minor && data?.status.payer_representative ? (
              <Button
                type="button"
                variant="default"
                size="xs"
                className="ml-2 mt-1"
                disabled={readOnly}
                data-testid="lead-payer-paying-parent-convert"
                onClick={() => {
                  const parentId = data.status.payer_representative?.id ?? "";
                  patch("kind", "representative");
                  patch("representativeId", parentId);
                }}
              >
                {tx(
                  `Записать как «Платит родитель»: ${data.status.payer_representative.name}`,
                  `Als „Elternteil zahlt“ übernehmen: ${data.status.payer_representative.name}`,
                )}
              </Button>
            ) : null}
          </p>
        ) : null}

        {amlPart}
        <LeadConfirmDialog
          open={consentLossAsked}
          testId="lead-payer-consent-loss-dialog"
          title={tx("Сменить плательщика?", "Zahler ändern?")}
          description={form.kind === "third_party"
            ? tx(
              "Согласия и данные прежнего плательщика будут удалены.",
              "Die Einwilligungen und Daten des bisherigen Zahlers werden gelöscht.",
            )
            : tx(
              "Третье лицо больше не платит: его согласия и данные будут удалены.",
              "Der Dritte zahlt nicht mehr: seine Einwilligungen und Daten werden gelöscht.",
            )}
          confirmLabel={tx("Сменить", "Ändern")}
          cancelLabel={tx("Отмена", "Abbrechen")}
          destructive
          onConfirm={() => {
            consentLossAccepted.current = true;
            setConsentLossAsked(false);
            const replaced = withReplacedPayer(formRef.current, payerDeclarationToForm(data?.declaration));
            formRef.current = replaced;
            setForm(replaced);
            queueSave(replaced);
          }}
          onCancel={() => {
            const stored = payerDeclarationToForm(data?.declaration);
            formRef.current = stored;
            unqueuedEditRef.current = false;
            setForm(stored);
            setDirty(false);
            setConsentLossAsked(false);
          }}
        />
        {thirdParty ? (
          <div className="space-y-3 border-t border-border/60 pt-3">
            <LeadPayerThirdPartyFields
              form={form}
              typed={typed}
              organisation={organisation}
              payingParent={payingParent}
              relationshipTextShown={relationshipTextShown}
              readOnly={readOnly}
              canEdit={canEdit}
              dirty={dirty}
              emailInvalid={emailInvalid}
              emailDomainRefused={emailDomainRefused}
              phoneInvalid={phoneInvalid}
              organisationMask={organisationMask}
              patientPayerMarker={cabinet?.patient_payer}
              lang={lang}
              tx={tx}
              patch={patch}
              onSettlePayerIdentity={settlePayerIdentity}
            />
            <LeadPayerConsentsPanel
              data={data}
              form={form}
              typed={typed}
              payingParent={payingParent}
              readOnly={readOnly}
              canEdit={canEdit}
              dirty={dirty}
              informedAt={informedAt}
              informedViaLink={informedViaLink}
              contactConsentAt={contactConsentAt}
              contactConsentWay={contactConsentWay}
              costEstimateConsent={costEstimateConsent}
              recordingConsents={recordingConsents}
              lang={lang}
              tx={tx}
              patch={patch}
              onRecordConsents={(recorded) => void recordConsents(recorded)}
            />
            {showQuestionnairePaths ? (
              <LeadPayerQuestionnairePanel
                leadId={leadId}
                data={data}
                payerLink={payerLink}
                payerLinkCanEdit={payerLinkCanEdit}
                canEdit={canEdit}
                disabled={disabled}
                payingParent={payingParent}
                paperAvailable={paperAvailable}
                showPaperPath={showPaperPath}
                paperCount={paperCount}
                leadLanguage={leadLanguage}
                leadSubmitted={Boolean(portalIntake?.submitted_at)}
                lang={lang}
                tx={tx}
                errorText={errorText}
                beforePrepare={() => (payerEmailInvalid(formRef.current) ? Promise.resolve(false) : autosaveRef.current?.flush() ?? Promise.resolve(true))}
                onSelectPath={(path) => setQuestionnaireView({ leadId, path })}
                onPaperDocumentCountChange={(count) => setPaperDocumentCount({ leadId, count })}
                onPayerLinkSent={onPayerLinkSent}
                onOpenPayerDocument={onOpenPayerDocument}
              />
            ) : null}
          </div>
        ) : null}

        {data?.declaration && (portalIntake?.submitted_at || (!payingParent && data.declaration.payer_kind === "third_party")) ? (
          <LeadPayerPaymentRoute
            leadId={leadId}
            declaration={data.declaration}
            canEdit={payerLinkCanEdit ?? canEdit}
            disabled={disabled}
            lang={lang}
            tx={tx}
            errorText={errorText}
            onSaved={() => {
              onPayerLinkSent?.();
              void payerLink?.reload();
            }}
          />
        ) : null}

        {missing.length > 0 ? (
          <ul className="flex flex-wrap gap-2">
            {missing.map((code) => (
              <li key={code}>
                <StatusChip tone="warning">
                  <CircleAlert aria-hidden="true" />
                  {missingLabel(code)}
                </StatusChip>
              </li>
            ))}
          </ul>
        ) : null}
        {message ? (
          message.tone === "error"
            ? <Banner tone="error">{message.text}</Banner>
            : <p role="status" className="text-xs text-emerald-700">{message.text}</p>
        ) : null}
        {autosave.status === "error" ? (
          <div className="space-y-2" data-testid="lead-payer-autosave-error">
            <Banner tone="error">{errorText(autosave.error)}</Banner>
            <Button type="button" variant="default" size="sm" className="h-8 rounded-lg text-xs" disabled={readOnly} onClick={() => autosaveRef.current?.retry()}>
              {tx("Повторить сохранение", "Speichern erneut versuchen")}
            </Button>
          </div>
        ) : null}
      </Section>
    </div>
  );
}
