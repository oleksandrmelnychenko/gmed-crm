import { useMemo, type ReactNode } from "react";
import {
  Baby,
  CircleAlert,
  FileText,
  IdCard,
  KeyRound,
  LoaderCircle,
  Mail,
  MessageSquareText,
  Pencil,
  Phone,
  Plus,
  ShieldHalf,
  SquareUserRound,
  Trash2,
  Upload,
  UsersRound,
} from "lucide-react";

import { EmailDomainWarning } from "@/components/email-domain-warning";
import {
  EmptyCell,
  StatusBadge,
  inputClass,
  selectClass,
  tokens,
} from "@/components/ui-shell";
import { Button, buttonVariants } from "@/components/ui/button";
import { CITIZENSHIP_FIELD_LABELS, CitizenshipMultiSelect, normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect, countryLabel } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { LANGUAGE_OPTIONS, englishLanguageName, languageLabel } from "@/components/ui/language-multi-select";
import { StatusChip } from "@/components/ui/status-chip";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { DocumentComplianceKind } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import { LEAD_UPLOAD_ACCEPT } from "@/pages/patient-lead/lead-request-model";
import type { StepId as ClientFormStepId } from "@/pages/patient-lead/lead-request-steps";
import { SanctionsLiveCheckNotice } from "@/pages/sanctions/components";
import { liveCheckInput } from "@/pages/sanctions/model";

import {
  LEAD_CUSTODY_VALUES,
  type LeadCustody,
  type LeadRepresentation,
  type LeadRepresentative,
} from "../../data/lead-portal-intake-api";
import {
  updateLeadRepresentativeFromScan,
  type RepresentativeScanDetails,
} from "../../data/lead-representation-api";
import type { RepresentativeUploadKind } from "../../data/lead-risk-api";
import type { LeadReferrerPatientOption } from "../../data/leads-api";
import type { CabinetConsents } from "../../model/lead-cabinet-consents";
import { custodyLabel } from "../../model/lead-gwg-statements";
import { PATIENT_FILLED_KEYS, PORTAL_FIELD_BY_DRAFT_KEY } from "../../model/lead-portal-intake";
import { filterPatientsBySearch, patientSearchText } from "../../model/lead-referrer-search";
import { sourcePepHintText } from "../../model/lead-source-person";
import { isParentOrGuardianRelation } from "../../model/lead-trusted-contacts";
import {
  errorText,
  intakeFlowLabel,
  intakeTypeLabel,
  intakeTypeTone,
  minorEmailOptional,
  normalizedLanguageCode,
  phoneTypeLabel,
  referrerPatientOptionLabel,
  wizardDocumentFilename,
} from "../../model/lead-wizard-helpers";
import {
  ADDRESS_COUNTRY_FIELD_ID,
  DISCOVERY_SOURCE_OPTIONS,
  EARLIEST_BIRTH_DATE,
  IDENTITY_DOCUMENT_ID,
  MASTER_FIELD_IDS,
  STEP1_CONTROL_IDS,
  STEP1_PORTAL_ERROR_IDS,
  WIZARD_DOCUMENT_SECTION_CLASS,
  type Draft,
  type MasterFieldKey,
  type StepId,
  type TrustedContactDraft,
  type Tx,
  type ValidationContext,
  type ValidationIssue,
  type WizardDocumentKind,
} from "../../model/lead-wizard-types";
import {
  intakeAsksDiscoverySource,
  preferredLanguageOptions,
} from "../../model/lead-wizard.model";
import { useLeadLabels } from "../../model/leads-model";
import { parentBillingRoleChip, type ParentBillingRole } from "../../model/parent-billing-role";
import type { useLeadStep1Portal } from "../../model/use-lead-step1-portal";
import { LeadCustodySelect } from "../lead-custody-select";
import { LeadIdentityDocumentData } from "../lead-identity-document-data";
import { LeadQuestionnaireFacts } from "../lead-questionnaire-facts";
import { sortWizardDocumentsNewestFirst, wizardDocumentIsArchived } from "../lead-wizard-document-metadata";
import {
  PatientUpdatedBanner,
  Step1FillModeSwitch,
  Step1PortalProvider,
  Step1PortalSummary,
  legalSexOptionElements,
} from "../lead-wizard-portal-intake";
import { ClientVisibleNote } from "../lead-wizard-visibility";
import { TrustedContactRole } from "../trusted-contact-role";
import { WizardLoadError } from "../wizard-load-error";
import { WizardCollapsibleCard } from "./wizard-collapsible-card";
import { WizardDocumentRows } from "./wizard-document-rows";
import { Field, Section } from "./wizard-form-controls";

export type StepClientProps = {
  lead: LeadDetail | null;
  leadId: string | null;
  draft: Draft;
  step: StepId;
  tx: Tx;
  busy: string | null;
  isBusy: boolean;
  leadConverted: boolean;
  isRepeatIntake: boolean;
  isExternalIntakeLead: boolean;
  draftIsMinor: boolean;
  autosaveIsDirty: boolean;
  sessionPrefillNotice: string | null;
  showSourcePepHint: boolean;
  canEditClientForm: boolean;
  canEditPayerLink: boolean;
  step1Portal: ReturnType<typeof useLeadStep1Portal>;
  step1FilledDraftKeys: readonly string[];
  portalRepresentation: LeadRepresentation | null;
  newLeadCustody: LeadCustody | "";
  masterOpenIssues: readonly ValidationIssue[];
  validationContext: ValidationContext | null;
  masterValidationAttempted: boolean;
  birthDateError: string | undefined;
  referrerPatients: LeadReferrerPatientOption[];
  referrerSearch: string;
  referrerPatientsLoading: boolean;
  referrerPatientsError: string;
  cabinetConsents: CabinetConsents;
  readinessChecks: Map<string, boolean>;
  wizardDocuments: Record<WizardDocumentKind, DocumentItem[]>;
  identityConfirmBlocked: string | null;
  serverContactError: { contactId: string; message: string } | null;
  pendingCitizenshipsByContactId: ReadonlyMap<string, readonly string[]>;
  visibleMasterError: (field: MasterFieldKey) => string | undefined;
  parentBillingRoleOfContact: (contactId: string) => ParentBillingRole | null;
  representativeFileRows: (person: LeadRepresentative, kind: RepresentativeUploadKind) => ReactNode;
  onOpenPortalAccess: () => void;
  onOpenClientForm: (step: ClientFormStepId) => void;
  onShowMasterFields: () => void;
  onChangeDiscoverySource: (value: string) => void;
  onReferrerSearchChange: (value: string) => void;
  onChangeReferrerPatient: (value: string) => void;
  onTouchMasterField: (field: MasterFieldKey) => void;
  onPatch: <K extends keyof Draft>(key: K, value: Draft[K]) => void;
  onSetBirthDateEntryError: (error: string | null) => void;
  onHandleAmlCountryChange: (change: { country?: string | null; citizenships?: string[]; payerCountries?: string[] }) => void;
  onOpenNewTrustedContact: (guardian?: boolean) => void;
  onOpenTrustedContact: (contact: TrustedContactDraft, guardian?: boolean) => void;
  onRequestRemoveTrustedContact: (contact: TrustedContactDraft) => void;
  onSaveForCustody: () => Promise<boolean>;
  onSetNewLeadCustody: (custody: LeadCustody | "") => void;
  onUploadIdentity: (files: File[]) => void;
  onOpenDocument: (document: DocumentItem) => void;
  onDownloadDocument: (document: DocumentItem) => void;
  onSignDocument: (documentId: string, kind: DocumentComplianceKind) => void;
  onDeleteDocument: (document: DocumentItem) => void;
  onRefreshDocuments: () => void;
  onReloadStep1Portal: () => Promise<unknown>;
  onApplyRepresentativeHolderDraft: (personId: string, name: string | null, birthDate: string | null) => void;
  onApplyStep1Representation: (representation: LeadRepresentation | null) => void;
  onReloadRisk: () => void;
  onAfterRepresentativeUpload: () => void;
  onSetError: (message: string) => void;
  onChangeHasInsurance: (value: Draft["hasInsurance"]) => void;
};

export function StepClient({
  lead,
  leadId,
  draft,
  tx,
  busy,
  isBusy,
  leadConverted,
  isRepeatIntake,
  isExternalIntakeLead,
  draftIsMinor,
  autosaveIsDirty,
  sessionPrefillNotice,
  showSourcePepHint,
  canEditClientForm,
  canEditPayerLink,
  step1Portal,
  step1FilledDraftKeys,
  portalRepresentation,
  newLeadCustody,
  masterOpenIssues,
  validationContext,
  masterValidationAttempted,
  birthDateError,
  referrerPatients,
  referrerSearch,
  referrerPatientsLoading,
  referrerPatientsError,
  cabinetConsents,
  readinessChecks,
  wizardDocuments,
  identityConfirmBlocked,
  serverContactError,
  pendingCitizenshipsByContactId,
  visibleMasterError,
  parentBillingRoleOfContact,
  representativeFileRows,
  onOpenPortalAccess,
  onOpenClientForm,
  onShowMasterFields,
  onChangeDiscoverySource,
  onReferrerSearchChange,
  onChangeReferrerPatient,
  onTouchMasterField,
  onPatch,
  onSetBirthDateEntryError,
  onHandleAmlCountryChange,
  onOpenNewTrustedContact,
  onOpenTrustedContact,
  onRequestRemoveTrustedContact,
  onSaveForCustody,
  onSetNewLeadCustody,
  onUploadIdentity,
  onOpenDocument,
  onDownloadDocument,
  onSignDocument,
  onDeleteDocument,
  onRefreshDocuments,
  onReloadStep1Portal,
  onApplyRepresentativeHolderDraft,
  onApplyStep1Representation,
  onReloadRisk,
  onAfterRepresentativeUpload,
  onSetError,
  onChangeHasInsurance,
}: StepClientProps) {
  const { lang, t } = useLang();
  const { leadSourceLabel } = useLeadLabels();
  const clientVisibleNote = <ClientVisibleNote tx={tx} />;

  const languageOptions = useMemo(
    () => preferredLanguageOptions(LANGUAGE_OPTIONS, draft.language),
    [draft.language],
  );
  const hasSelectedLanguage = useMemo(
    () =>
      !draft.language ||
      languageOptions.some((item) => item.value === draft.language),
    [draft.language, languageOptions],
  );
  const guardianContacts = useMemo(
    () =>
      draft.trustedContacts.filter((contact) =>
        isParentOrGuardianRelation(contact.relation),
      ),
    [draft.trustedContacts],
  );
  const representativesById = useMemo(() => {
    const map = new Map<string, LeadRepresentative>();
    for (const person of portalRepresentation?.representatives ?? []) {
      map.set(person.id, person);
    }
    return map;
  }, [portalRepresentation?.representatives]);
  const identityDocIds = useMemo(
    () => new Set(wizardDocuments.identity.map((document) => document.id)),
    [wizardDocuments.identity],
  );
  const hasCabinetScan = useMemo(
    () =>
      (step1Portal.intake?.identity_documents ?? []).some(
        (file) => !identityDocIds.has(file.id),
      ),
    [identityDocIds, step1Portal.intake?.identity_documents],
  );
  const patientScanIds = useMemo(
    () => wizardDocuments.identity.map((document) => document.id),
    [wizardDocuments.identity],
  );
  const patientScanFiles = useMemo(
    () =>
      sortWizardDocumentsNewestFirst(wizardDocuments.identity)
        .filter(
          (document) =>
            document.is_latest_version && !wizardDocumentIsArchived(document),
        )
        .map((document) => ({
          id: document.id,
          name: wizardDocumentFilename(document),
        })),
    [wizardDocuments.identity],
  );
  const patientScans = (
    <WizardDocumentRows
      documents={wizardDocuments.identity}
      complianceKind="identity"
      emptyLabel={hasCabinetScan ? "" : tx("Файл не загружен", "Keine Datei hochgeladen")}
      lang={lang}
      busy={busy}
      disabled={isBusy}
      tx={tx}
      onOpen={onOpenDocument}
      onDownload={onDownloadDocument}
      onSign={(document, kind) => onSignDocument(document.id, kind)}
      onDelete={onDeleteDocument}
      onChanged={onRefreshDocuments}
      signBlockedReason={identityConfirmBlocked}
    />
  );

  return (
    <section className="min-w-0 space-y-2.5">
      {sessionPrefillNotice || showSourcePepHint ? (
        <div
          data-testid="lead-prefilled-from-source"
          className="flex flex-col gap-2 rounded-xl border border-border/50 bg-muted/30 px-3.5 py-3 text-xs leading-5 text-muted-foreground"
        >
          {sessionPrefillNotice ? (
            <p className="text-foreground">
              {sessionPrefillNotice}
            </p>
          ) : null}
          {showSourcePepHint ? (
            <StatusChip tone="warning" data-testid="lead-source-pep-hint">
              <CircleAlert aria-hidden="true" />
              <span>{sourcePepHintText(tx)}</span>
            </StatusChip>
          ) : null}
        </div>
      ) : null}
      {lead?.message ? (
        <div className="flex items-start gap-2.5 rounded-xl border border-amber-200 bg-amber-50/80 px-3.5 py-2.5 text-xs leading-5 text-amber-950 dark:border-amber-900 dark:bg-amber-950/30 dark:text-amber-100" data-testid="lead-wizard-client-message">
          <MessageSquareText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
          <div className="min-w-0 flex-1">
            <span className="font-mono text-[11px] font-medium opacity-80">
              <span>{tx("Комментарий клиента", "Kundennachricht")}</span>:
            </span>{" "}
            <span className="whitespace-pre-wrap break-words">{lead.message}</span>
          </div>
        </div>
      ) : null}
      {lead ? (
        <WizardCollapsibleCard
          testId="lead-wizard-questionnaire-facts"
          title={tx("Данные опросника", "Fragebogendaten")}
          badge={<StatusBadge tone={intakeTypeTone(lead)}>{intakeTypeLabel(lead, tx)}</StatusBadge>}
          summary={[
            lead.source ? leadSourceLabel(lead.source, t) : null,
            intakeFlowLabel(lead.flow, tx),
          ].filter(Boolean).join(" · ")}
          defaultOpen={false}
        >
          <LeadQuestionnaireFacts
            items={[
              { label: tx("Канал поступления", "Eingangskanal"), value: lead.source ? leadSourceLabel(lead.source, t) : tx("Не указано", "Nicht angegeben") },
              { label: tx("Тип формы", "Formulartyp"), value: intakeFlowLabel(lead.flow, tx) },
              ...(isExternalIntakeLead ? [{
                label: tx("Язык заполнения", "Eingabesprache"),
                value: normalizedLanguageCode(lead.locale)
                  ? languageLabel(normalizedLanguageCode(lead.locale), lang)
                  : lead.locale || tx("Не указано", "Nicht angegeben"),
              }] : []),
              ...(isExternalIntakeLead ? [
                { label: tx("Тип основного телефона", "Typ der Hauptnummer"), value: phoneTypeLabel(lead.primary_phone_type, tx) },
                ...(lead.phones?.length
                  ? lead.phones.map((item, index, all) => ({
                      label: all.length > 1
                        ? `${tx("Телефон из опросника", "Telefon aus dem Fragebogen")} ${index + 1}`
                        : tx("Телефон из опросника", "Telefon aus dem Fragebogen"),
                      value: `${item.number} · ${phoneTypeLabel(item.type, tx)}`,
                    }))
                  : [{
                      label: tx("Телефоны из опросника", "Telefonnummern aus dem Fragebogen"),
                      value: tx("Не указано", "Nicht angegeben"),
                    }]),
              ] : []),
            ]}
          />
        </WizardCollapsibleCard>
      ) : null}
      <Step1PortalProvider
        mode={step1Portal.mode}
        intake={step1Portal.intake}
        errorIdByDraftKey={STEP1_PORTAL_ERROR_IDS}
        patientFilledKeys={PATIENT_FILLED_KEYS}
        portalFieldByDraftKey={PORTAL_FIELD_BY_DRAFT_KEY}
        filledDraftKeys={step1FilledDraftKeys}
        tx={tx}
      >
        <Section
          icon={draftIsMinor ? Baby : SquareUserRound}
          title={draftIsMinor ? tx("Личные данные ребёнка", "Persönliche Daten des Kindes") : tx("Личные данные", "Persönliche Daten")}
          accessory={(
            <div className="flex flex-wrap items-center justify-end gap-2">
              {leadId && !leadConverted ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5"
                  data-testid="lead-wizard-portal-access"
                  disabled={isBusy}
                  onClick={onOpenPortalAccess}
                >
                  <KeyRound aria-hidden="true" className="size-3.5" />
                  {tx("Доступ к кабинету", "Zugang zum Kabinett")}
                </Button>
              ) : null}
              <Step1FillModeSwitch mode={step1Portal.mode} onChange={step1Portal.setMode} disabled={isBusy} tx={tx} />
              {canEditClientForm || (!leadId && canEditPayerLink) ? (
                <span
                  className="inline-flex"
                  data-testid="lead-wizard-client-form-wrapper"
                  title={canEditClientForm ? undefined : tx(
                    "Сначала заполните имя, дату рождения, пол и e-mail и нажмите «Далее» — после создания обращения анкету можно заполнить за клиента",
                    "Zuerst Name, Geburtsdatum, Geschlecht und E-Mail ausfüllen und «Weiter» klicken – danach kann das Formular für den Kunden ausgefüllt werden",
                  )}
                >
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 gap-1.5"
                    data-testid="lead-wizard-client-form"
                    aria-label={tx("Заполнить анкету за клиента", "Formular für den Kunden ausfüllen")}
                    disabled={!canEditClientForm}
                    onClick={() => onOpenClientForm("person")}
                  >
                    <FileText className="size-3.5" />
                    {tx("Заполнить анкету", "Formular ausfüllen")}
                  </Button>
                </span>
              ) : null}
            </div>
          )}
        >
          {step1Portal.modeFailed ? (
            <p role="alert" className="mb-3 text-xs font-medium text-destructive" data-testid="step1-fill-mode-error">
              {tx("Выбор «кто заполняет» не сохранён. Попробуйте ещё раз.", "Die Auswahl, wer ausfüllt, wurde nicht gespeichert. Bitte erneut versuchen.")}
            </p>
          ) : null}
          {step1Portal.patientUpdatedAt ? (
            <PatientUpdatedBanner at={step1Portal.patientUpdatedAt} onClose={step1Portal.dismissPatientUpdate} tx={tx} />
          ) : null}
          <Step1PortalSummary intake={step1Portal.intake} tx={tx} />
          {masterOpenIssues.length > 0 && validationContext?.kind !== "master" && !masterValidationAttempted ? (
            <div
              role="status"
              data-testid="lead-master-data-open-fields"
              className="wizard-notice mb-2 flex flex-wrap items-start gap-x-3 gap-y-1.5 rounded-lg border border-amber-200 bg-amber-50/80 px-3 py-2 text-xs leading-5 text-amber-950 dark:border-amber-900 dark:bg-amber-950/30 dark:text-amber-100"
            >
              <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
              <span className="min-w-0 flex-1 basis-48">
                <span className="font-medium">{tx("Шаг не завершён. ", "Schritt noch offen. ")}</span>
                {masterOpenIssues.map((issue) => issue.message).join(" · ")}
              </span>
              <Button
                type="button"
                variant="default"
                size="xs"
                className="shrink-0"
                disabled={isBusy}
                onClick={onShowMasterFields}
              >
                {tx("Показать поля", "Felder anzeigen")}
              </Button>
            </div>
          ) : null}
          <div className="wizard-form-grid grid gap-x-3 gap-y-2 md:grid-cols-2">
            {intakeAsksDiscoverySource(isRepeatIntake) ? (
              <div className="grid gap-x-3 gap-y-2 md:col-span-2 md:grid-cols-2">
                <Field label={tx("Откуда вы о нас узнали?", "Wie sind Sie auf uns aufmerksam geworden?")} htmlFor={STEP1_CONTROL_IDS.discoverySource}>
                  <NativeComboboxSelect
                    id={STEP1_CONTROL_IDS.discoverySource}
                    aria-label={tx("Откуда вы о нас узнали?", "Wie sind Sie auf uns aufmerksam geworden?")}
                    name="discovery_source"
                    value={draft.discoverySource}
                    onChange={(event) => onChangeDiscoverySource(event.target.value)}
                    className={selectClass}
                  >
                    <option value="">{tx("Выберите источник", "Quelle auswählen")}</option>
                    {draft.discoverySource && !DISCOVERY_SOURCE_OPTIONS.some((option) => option.value === draft.discoverySource) ? (
                      <option value={draft.discoverySource}>
                        {tx("Текущее значение", "Aktueller Wert")}: {draft.discoverySource}
                      </option>
                    ) : null}
                    {DISCOVERY_SOURCE_OPTIONS.map((option) => (
                      <option key={option.value} value={option.value}>
                        {lang === "de" ? option.de : option.ru}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
                {draft.discoverySource === "customer_referral" ? (
                  <Field
                    label={tx("Рекомендовавший клиент", "Empfehlender Kunde")}
                    required
                    error={visibleMasterError("referrerPatientId")}
                    errorId={`${MASTER_FIELD_IDS.referrerPatientId}-error`}
                    htmlFor={MASTER_FIELD_IDS.referrerPatientId}
                  >
                    <NativeComboboxSelect
                      id={MASTER_FIELD_IDS.referrerPatientId}
                      name="referrer_patient_id"
                      value={draft.referrerPatientId}
                      required
                      aria-invalid={Boolean(visibleMasterError("referrerPatientId"))}
                      aria-describedby={visibleMasterError("referrerPatientId")
                        ? `${MASTER_FIELD_IDS.referrerPatientId}-error`
                        : undefined}
                      className={cn(selectClass, visibleMasterError("referrerPatientId") && "border-destructive")}
                      searchPlaceholder={tx("Найти клиента по имени или PID", "Kunde nach Name oder PID suchen")}
                      onSearchChange={onReferrerSearchChange}
                      missingValueLabel={() => draft.referrerPatientLabel || draft.referrerPatientId}
                      onBlur={() => onTouchMasterField("referrerPatientId")}
                      onChange={(event) => onChangeReferrerPatient(event.target.value)}
                    >
                      <option value="">{tx("Выберите клиента", "Kunden auswählen")}</option>
                      {filterPatientsBySearch(referrerPatients, referrerSearch).map((patient) => (
                        <option key={patient.id} value={patient.id} data-search-text={patientSearchText(patient)}>
                          {referrerPatientOptionLabel(patient)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    {referrerPatientsError || referrerPatientsLoading ? (
                      <p className={cn(
                        "mt-1.5 text-[11.5px] leading-tight",
                        referrerPatientsError ? "text-destructive" : "text-muted-foreground",
                      )}>
                        {referrerPatientsError || tx("Загрузка клиентов…", "Kunden werden geladen…")}
                      </p>
                    ) : null}
                  </Field>
                ) : null}
                {draft.discoverySource === "other" ? (
                  <Field label={tx("Укажите источник", "Andere Quelle angeben")} htmlFor={STEP1_CONTROL_IDS.discoverySourceOther}>
                    <Input
                      id={STEP1_CONTROL_IDS.discoverySourceOther}
                      name="discovery_source_other"
                      autoComplete="off"
                      className={inputClass}
                      value={draft.discoverySourceOther}
                      placeholder={tx("Введите источник вручную", "Quelle manuell eingeben")}
                      onChange={(event) => onPatch("discoverySourceOther", event.target.value)}
                    />
                  </Field>
                ) : null}
              </div>
            ) : null}
            <Field
              label={tx("Имя", "Vorname")}
              note={clientVisibleNote}
              required
              error={visibleMasterError("firstName")}
              errorId={`${MASTER_FIELD_IDS.firstName}-error`}
              htmlFor={MASTER_FIELD_IDS.firstName}
            >
              <Input
                id={MASTER_FIELD_IDS.firstName}
                name="first_name"
                autoComplete="given-name"
                required
                aria-invalid={Boolean(visibleMasterError("firstName"))}
                aria-describedby={visibleMasterError("firstName") ? `${MASTER_FIELD_IDS.firstName}-error` : undefined}
                className={inputClass}
                value={draft.firstName}
                onBlur={() => onTouchMasterField("firstName")}
                onChange={(event) => onPatch("firstName", event.target.value)}
              />
            </Field>
            <Field
              label={tx("Фамилия", "Nachname")}
              note={clientVisibleNote}
              required
              error={visibleMasterError("lastName")}
              errorId={`${MASTER_FIELD_IDS.lastName}-error`}
              htmlFor={MASTER_FIELD_IDS.lastName}
            >
              <Input
                id={MASTER_FIELD_IDS.lastName}
                name="last_name"
                autoComplete="family-name"
                required
                aria-invalid={Boolean(visibleMasterError("lastName"))}
                aria-describedby={visibleMasterError("lastName") ? `${MASTER_FIELD_IDS.lastName}-error` : undefined}
                className={inputClass}
                value={draft.lastName}
                onBlur={() => onTouchMasterField("lastName")}
                onChange={(event) => onPatch("lastName", event.target.value)}
              />
            </Field>
            <Field
              label={tx("Отчество / второе имя", "Zweiter Vorname")}
              note={clientVisibleNote}
              portalField="middle_name"
              error={visibleMasterError("middleName")}
              errorId={`${MASTER_FIELD_IDS.middleName}-error`}
              htmlFor={STEP1_CONTROL_IDS.middleName}
            >
              <Input
                id={STEP1_CONTROL_IDS.middleName}
                className={inputClass}
                name="middle_name"
                autoComplete="additional-name"
                aria-invalid={Boolean(visibleMasterError("middleName"))}
                aria-describedby={visibleMasterError("middleName") ? `${MASTER_FIELD_IDS.middleName}-error` : undefined}
                value={draft.middleName}
                onBlur={() => onTouchMasterField("middleName")}
                onChange={(event) => onPatch("middleName", event.target.value)}
              />
            </Field>
            <Field label={tx("Дополнение к имени", "Namenszusatz")} htmlFor={STEP1_CONTROL_IDS.suffix}>
              <Input
                id={STEP1_CONTROL_IDS.suffix}
                className={inputClass}
                name="name_suffix"
                value={draft.suffix}
                onChange={(event) => onPatch("suffix", event.target.value)}
              />
            </Field>
            <SanctionsLiveCheckNotice
              className="mt-1 md:col-span-2"
              input={liveCheckInput({
                firstName: draft.firstName,
                lastName: draft.lastName,
                middleName: draft.middleName,
                birthDate: draft.birthDate,
                citizenships: draft.citizenships,
                leadId,
              })}
              saved={!autosaveIsDirty}
            />

            <Field
              label={tx("Дата рождения", "Geburtsdatum")}
              required
              error={birthDateError}
              errorId={`${MASTER_FIELD_IDS.birthDate}-error`}
              htmlFor={MASTER_FIELD_IDS.birthDate}
            >
              <Input
                id={MASTER_FIELD_IDS.birthDate}
                name="birth_date"
                autoComplete="bday"
                type="date"
                min={EARLIEST_BIRTH_DATE}
                max={appDateKey()}
                onPickerValidation={onSetBirthDateEntryError}
                required
                aria-invalid={Boolean(birthDateError)}
                aria-describedby={birthDateError ? `${MASTER_FIELD_IDS.birthDate}-error` : undefined}
                className={inputClass}
                value={draft.birthDate}
                onBlur={() => onTouchMasterField("birthDate")}
                onChange={(event) => onPatch("birthDate", event.target.value)}
              />
            </Field>
            <Field
              label={tx("Пол согласно документам", "Geschlecht laut Ausweisdokument")}
              required
              error={visibleMasterError("legalSex")}
              errorId={`${MASTER_FIELD_IDS.legalSex}-error`}
              htmlFor={MASTER_FIELD_IDS.legalSex}
            >
              <NativeComboboxSelect
                id={MASTER_FIELD_IDS.legalSex}
                name="legal_sex"
                value={draft.legalSex}
                required
                aria-invalid={Boolean(visibleMasterError("legalSex"))}
                aria-describedby={visibleMasterError("legalSex") ? `${MASTER_FIELD_IDS.legalSex}-error` : undefined}
                onBlur={() => onTouchMasterField("legalSex")}
                onChange={(event) => onPatch("legalSex", event.target.value)}
                className={cn(selectClass, visibleMasterError("legalSex") && "border-destructive")}
              >
                {legalSexOptionElements(tx)}
              </NativeComboboxSelect>
            </Field>
            <Field
              label="E-Mail"
              required={isRepeatIntake ? !draft.phone.trim() && !minorEmailOptional(draft) : !minorEmailOptional(draft)}
              error={visibleMasterError("email")}
              errorId={`${MASTER_FIELD_IDS.email}-error`}
              htmlFor={MASTER_FIELD_IDS.email}
            >
              <Input
                id={MASTER_FIELD_IDS.email}
                name="email"
                autoComplete="email"
                spellCheck={false}
                type="email"
                aria-required={isRepeatIntake ? !draft.phone.trim() && !minorEmailOptional(draft) : !minorEmailOptional(draft)}
                aria-invalid={Boolean(visibleMasterError("email"))}
                aria-describedby={[
                  visibleMasterError("email") ? `${MASTER_FIELD_IDS.email}-error` : "",
                ].filter(Boolean).join(" ") || undefined}
                className={inputClass}
                placeholder={minorEmailOptional(draft) ? tx("Не нужен — вход у родителей", "Nicht nötig – Zugang über die Eltern") : undefined}
                value={draft.email}
                onBlur={() => onTouchMasterField("email")}
                onChange={(event) => onPatch("email", event.target.value)}
              />
              {visibleMasterError("email") ? null : <EmailDomainWarning email={draft.email} lang={lang} />}
            </Field>
            <Field
              label={tx("Телефон", "Telefon")}
              note={clientVisibleNote}
              required={isRepeatIntake && !draft.email.trim() && !minorEmailOptional(draft)}
              error={visibleMasterError("phone")}
              errorId={`${MASTER_FIELD_IDS.phone}-error`}
              htmlFor={MASTER_FIELD_IDS.phone}
            >
              <Input
                id={MASTER_FIELD_IDS.phone}
                name="phone"
                autoComplete="tel"
                type="tel"
                aria-required={isRepeatIntake && !draft.email.trim() && !minorEmailOptional(draft)}
                aria-invalid={Boolean(visibleMasterError("phone"))}
                aria-describedby={visibleMasterError("phone") ? `${MASTER_FIELD_IDS.phone}-error` : undefined}
                className={inputClass}
                value={draft.phone}
                onBlur={() => onTouchMasterField("phone")}
                onChange={(event) => onPatch("phone", event.target.value)}
              />
            </Field>
            <Field label="WhatsApp" htmlFor={STEP1_CONTROL_IDS.whatsapp}>
              <Input
                id={STEP1_CONTROL_IDS.whatsapp}
                className={inputClass}
                name="whatsapp_number"
                autoComplete="tel"
                type="tel"
                value={draft.whatsappNumber}
                onChange={(event) => onPatch("whatsappNumber", event.target.value)}
              />
            </Field>
            <Field label={tx("Предпочитаемый язык", "Bevorzugte Sprache")} portalField="primary_language" htmlFor={STEP1_CONTROL_IDS.language}>
              <NativeComboboxSelect id={STEP1_CONTROL_IDS.language} name="primary_language" value={draft.language} className={selectClass} onChange={(event) => onPatch("language", event.target.value)}>
                <option value="">{tx("Выберите", "Auswählen")}</option>
                {draft.language && !hasSelectedLanguage ? <option value={draft.language}>{draft.language}</option> : null}
                {languageOptions.map((item) => <option key={item.value} value={item.value} data-search-text={`${item.value} ${languageLabel(item.value, "ru")} ${languageLabel(item.value, "de")} ${englishLanguageName(item.value)}`}>{languageLabel(item.value, lang)}</option>)}
              </NativeComboboxSelect>
            </Field>
            <Field
              className="md:col-span-2"
              label={tx("Доп. строка адреса", "Adresszusatz")}
              note={clientVisibleNote}
              portalField="address_supplement"
              htmlFor="lead-wizard-address-supplement"
            >
              <Input
                id="lead-wizard-address-supplement"
                name="address_supplement"
                autoComplete="address-line2"
                placeholder={tx("напр. название школы, клиника и отделение, c/o", "z. B. Internat, Klinik & Abteilung, c/o")}
                className={inputClass}
                value={draft.addressSupplement}
                onChange={(event) => onPatch("addressSupplement", event.target.value)}
              />
            </Field>
            <Field
              label={tx("Улица и дом", "Straße und Hausnummer")}
              note={clientVisibleNote}
              required={draft.healthcareConsent || cabinetConsents.healthcare}
              error={visibleMasterError("street")}
              errorId={`${MASTER_FIELD_IDS.street}-error`}
              htmlFor={MASTER_FIELD_IDS.street}
            >
              <Input
                id={MASTER_FIELD_IDS.street}
                name="street_address"
                autoComplete="street-address"
                required={draft.healthcareConsent || cabinetConsents.healthcare}
                aria-invalid={Boolean(visibleMasterError("street"))}
                aria-describedby={visibleMasterError("street") ? `${MASTER_FIELD_IDS.street}-error` : undefined}
                className={inputClass}
                value={draft.street}
                onBlur={() => onTouchMasterField("street")}
                onChange={(event) => onPatch("street", event.target.value)}
              />
            </Field>
            <Field
              label={tx("Почтовый индекс", "Postleitzahl")}
              note={clientVisibleNote}
              required={draft.healthcareConsent || cabinetConsents.healthcare}
              error={visibleMasterError("zip")}
              errorId={`${MASTER_FIELD_IDS.zip}-error`}
              htmlFor={MASTER_FIELD_IDS.zip}
            >
              <Input
                id={MASTER_FIELD_IDS.zip}
                name="postal_code"
                autoComplete="postal-code"
                required={draft.healthcareConsent || cabinetConsents.healthcare}
                aria-invalid={Boolean(visibleMasterError("zip"))}
                aria-describedby={visibleMasterError("zip") ? `${MASTER_FIELD_IDS.zip}-error` : undefined}
                className={inputClass}
                value={draft.zip}
                onBlur={() => onTouchMasterField("zip")}
                onChange={(event) => onPatch("zip", event.target.value)}
              />
            </Field>
            <Field
              label={tx("Город", "Ort")}
              note={clientVisibleNote}
              required={draft.healthcareConsent || cabinetConsents.healthcare}
              error={visibleMasterError("city")}
              errorId={`${MASTER_FIELD_IDS.city}-error`}
              htmlFor={MASTER_FIELD_IDS.city}
            >
              <Input
                id={MASTER_FIELD_IDS.city}
                name="city"
                autoComplete="address-level2"
                required={draft.healthcareConsent || cabinetConsents.healthcare}
                aria-invalid={Boolean(visibleMasterError("city"))}
                aria-describedby={visibleMasterError("city") ? `${MASTER_FIELD_IDS.city}-error` : undefined}
                className={inputClass}
                value={draft.city}
                onBlur={() => onTouchMasterField("city")}
                onChange={(event) => onPatch("city", event.target.value)}
              />
            </Field>
            <Field label={tx("Регион / область", "Region / Bundesland")} htmlFor={STEP1_CONTROL_IDS.region}>
              <Input
                id={STEP1_CONTROL_IDS.region}
                className={inputClass}
                name="address_region"
                autoComplete="address-level1"
                value={draft.state}
                onChange={(event) => onPatch("state", event.target.value)}
              />
            </Field>
            <Field htmlFor={ADDRESS_COUNTRY_FIELD_ID} label={tx("Страна проживания", "Wohnsitzland")} portalField="country">
              <CountrySelect
                id={ADDRESS_COUNTRY_FIELD_ID}
                value={draft.country}
                lang={lang}
                className={selectClass}
                aria-label={tx("Страна проживания", "Wohnsitzland")}
                onChange={(value) => onHandleAmlCountryChange({ country: value })}
              />
            </Field>
            <Field label={tx(CITIZENSHIP_FIELD_LABELS.ru, CITIZENSHIP_FIELD_LABELS.de)} portalField="citizenships" htmlFor={STEP1_CONTROL_IDS.citizenships} keepMarkerInline>
              <CitizenshipMultiSelect
                id={STEP1_CONTROL_IDS.citizenships}
                value={draft.citizenships}
                className={selectClass}
                onChange={(next) => onHandleAmlCountryChange({ citizenships: next })}
              />
            </Field>
          </div>
        </Section>
        {draftIsMinor ? (
          <Section
            icon={UsersRound}
            title={tx("Родитель или законный представитель", "Elternteil oder gesetzlicher Vertreter")}
            accessory={(
              <div className="flex items-center gap-1.5">
                <Button type="button" size="sm" variant="default" onClick={() => onOpenNewTrustedContact(true)}>
                  <Plus aria-hidden="true" className="size-3.5" />
                  {tx("Добавить", "Hinzufügen")}
                </Button>
              </div>
            )}
          >
            <div
              id={MASTER_FIELD_IDS.guardian}
              tabIndex={-1}
              className={cn(
                "space-y-3 rounded-lg focus:outline-none",
                visibleMasterError("guardian") && "ring-1 ring-destructive/50",
              )}
            >
              {visibleMasterError("guardian") ? (
                <p role="alert" className="text-xs font-medium text-destructive">
                  {visibleMasterError("guardian")}
                </p>
              ) : null}
              {leadId && portalRepresentation ? (
                <LeadCustodySelect
                  leadId={leadId}
                  representation={portalRepresentation}
                  disabled={isBusy}
                  tx={tx}
                  errorText={(nextError) => errorText(nextError, tx)}
                  beforeSave={step1Portal.intake?.minor ? undefined : onSaveForCustody}
                  onSaved={step1Portal.applyRepresentation}
                />
              ) : !leadId && isRepeatIntake ? (
                <div className="max-w-md space-y-1.5" data-testid="lead-repeat-custody">
                  <span data-wizard-field-label className="block font-mono text-xs font-medium text-muted-foreground">{tx("Кто представляет ребёнка", "Wer vertritt das Kind")}</span>
                  <p className="text-sm text-muted-foreground">
                    {tx("Как в прежнем обращении: берётся из карточки пациента", "Wie in der früheren Anfrage: aus der Patientenakte übernommen")}
                  </p>
                </div>
              ) : !leadId ? (
                <label className="block max-w-md space-y-1.5" data-testid="lead-new-custody">
                  <span data-wizard-field-label className="block font-mono text-xs font-medium text-muted-foreground">{tx("Кто представляет ребёнка", "Wer vertritt das Kind")}</span>
                  <NativeComboboxSelect
                    value={newLeadCustody}
                    className={selectClass}
                    disabled={isBusy}
                    aria-label={tx("Кто представляет ребёнка", "Wer vertritt das Kind")}
                    onChange={(event) => onSetNewLeadCustody(LEAD_CUSTODY_VALUES.find((item) => item === event.target.value) ?? "")}
                  >
                    <option value="">{tx("Выберите", "Bitte wählen")}</option>
                    {LEAD_CUSTODY_VALUES.map((item) => (
                      <option key={item} value={item}>{custodyLabel(item, tx)}</option>
                    ))}
                  </NativeComboboxSelect>
                </label>
              ) : (
                <div className="flex items-center gap-2 text-xs text-muted-foreground" role="status" data-testid="lead-custody-loading">
                  <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                  <span>{tx("Загружается статус опеки и представителей…", "Sorgerecht und Vertreter werden geladen…")}</span>
                </div>
              )}
              {guardianContacts.length === 0 ? (
                <EmptyCell>{tx("Представитель не указан", "Kein Vertreter angegeben")}</EmptyCell>
              ) : (
                <ul className={cn("divide-y divide-border/70 rounded-lg", tokens.surface.card)}>
                  {guardianContacts.map((contact) => {
                      const chip = parentBillingRoleChip(parentBillingRoleOfContact(contact.id), tx);
                      const representative = representativesById.get(contact.id);
                      const codes = normalizeCitizenships(
                        contact.representativeDetails?.citizenships
                          ?? representative?.citizenships
                          ?? pendingCitizenshipsByContactId.get(contact.id)
                          ?? [],
                      );
                      return (
                        <li key={contact.id} className="flex items-center gap-1 px-3 py-1.5">
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                              <span className="break-words text-sm font-medium text-foreground">{contact.name}</span>
                              <TrustedContactRole relation={contact.relation} tx={tx} />
                              {chip ? (
                                <StatusChip tone="info" data-testid="trusted-contact-billing-role-chip">{chip}</StatusChip>
                              ) : null}
                              {representative && representative.slot === null ? (
                                <span className="text-amber-700 dark:text-amber-300" data-testid="trusted-contact-not-representing">
                                  {tx("Не представляет ребёнка", "Vertritt das Kind nicht")}
                                </span>
                              ) : null}
                              {contact.email ? <StatusChip tone="neutral" className="max-w-full"><Mail aria-hidden="true" /><span className="min-w-0 break-all">{contact.email}</span></StatusChip> : null}
                              {contact.phone ? <StatusChip tone="neutral"><Phone aria-hidden="true" /><span className="whitespace-nowrap">{contact.phone}</span></StatusChip> : null}
                              {codes.length > 0 ? (
                                <span className="break-words text-foreground/80" data-testid="trusted-contact-citizenships">
                                  {`${tx("Гражданство", "Staatsangehörigkeit")}: ${codes.map((code) => countryLabel(code, lang)).join(", ")}`}
                                </span>
                              ) : null}
                            </div>
                            {serverContactError?.contactId === contact.id ? (
                              <p role="alert" className="mt-1 text-xs font-medium text-destructive" data-testid="trusted-contact-server-error">
                                {serverContactError.message}
                              </p>
                            ) : null}
                          </div>
                          <Button type="button" variant="ghost" size="icon-sm" onClick={() => onOpenTrustedContact(contact, true)} aria-label={`${tx("Редактировать представителя", "Vertreter bearbeiten")}: ${contact.name}`}>
                            <Pencil aria-hidden="true" className="size-3.5" />
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="shrink-0 text-destructive hover:text-destructive"
                            disabled={isBusy}
                            title={tx("Удалить представителя", "Vertreter entfernen")}
                            aria-label={`${tx("Удалить представителя", "Vertreter entfernen")}: ${contact.name}`}
                            onClick={() => onRequestRemoveTrustedContact(contact)}
                          >
                            <Trash2 aria-hidden="true" className="size-3.5" />
                          </Button>
                        </li>
                      );
                    })}
                </ul>
              )}
            </div>
          </Section>
        ) : null}
        {leadId ? (
          <div id={IDENTITY_DOCUMENT_ID} tabIndex={-1} className="focus:outline-none">
            <Section
              icon={IdCard}
              className={WIZARD_DOCUMENT_SECTION_CLASS}
              title={draftIsMinor
                ? tx("Документы, удостоверяющие личность (представители и ребёнок)", "Ausweisdokumente (Vertreter und Kind)")
                : tx("Документ, удостоверяющий личность", "Ausweisdokument")}
              accessory={(
                <span className="inline-flex flex-wrap items-center justify-end gap-2">
                  <span className="text-[11px] text-muted-foreground">
                    {tx("PDF, JPG или PNG · до 25 МБ", "PDF, JPG oder PNG · bis 25 MB")}
                  </span>
                  <input
                    id="lead-file-identity"
                    type="file"
                    className="peer sr-only"
                    accept={LEAD_UPLOAD_ACCEPT}
                    disabled={isBusy}
                    onChange={(event) => {
                      const file = event.currentTarget.files?.[0];
                      if (file) {
                        onUploadIdentity([file]);
                        event.currentTarget.value = "";
                      }
                    }}
                  />
                  <label
                    htmlFor="lead-file-identity"
                    className={cn(
                      buttonVariants({ variant: wizardDocuments.identity.length > 0 ? "outline" : "default", size: "sm" }),
                      "h-8 rounded-lg peer-focus-visible:ring-2 peer-focus-visible:ring-ring",
                      isBusy && "pointer-events-none opacity-50",
                    )}
                  >
                    {busy === "upload-identity" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Upload aria-hidden="true" className="size-3.5" />}
                    {busy === "upload-identity" ? tx("Загрузка…", "Wird hochgeladen…") : wizardDocuments.identity.length > 0 ? tx("Добавить файл", "Datei hinzufügen") : tx("Загрузить файл", "Datei hochladen")}
                  </label>
                </span>
              )}
            >
              {step1Portal.error ? (
                <WizardLoadError
                  message={tx("Не удалось загрузить данные кабинета (документ и представители)", "Portaldaten (Ausweis und Vertretung) konnten nicht geladen werden")}
                  detail={errorText(step1Portal.error, tx)}
                  onRetry={() => void onReloadStep1Portal()}
                  tx={tx}
                  testId="lead-portal-intake-load-error"
                />
              ) : null}
              <LeadIdentityDocumentData
                leadId={leadId}
                intake={step1Portal.intake}
                fallbackValidUntil={draft.passportExpiry}
                minor={draftIsMinor}
                tx={tx}
                lang={lang}
                disabled={isBusy}
                patientScans={patientScans}
                patientScanIds={patientScanIds}
                patientScanFiles={patientScanFiles}
                patientBirthDate={draft.birthDate || null}
                patientScanConfirmed={readinessChecks.get("identity_document_verified") ?? null}
                patientHolder={{
                  lastName: draft.lastName,
                  firstName: draft.firstName,
                  birthDate: draft.birthDate,
                  legalSex: draft.legalSex,
                  citizenships: draft.citizenships,
                }}
                onApplyPatientHolder={(next) => {
                  if (next.lastName) onPatch("lastName", next.lastName);
                  if (next.firstName) onPatch("firstName", next.firstName);
                  if (next.birthDate) onPatch("birthDate", next.birthDate);
                  if (next.legalSex) onPatch("legalSex", next.legalSex);
                  if (next.citizenship && !draft.citizenships.includes(next.citizenship)) {
                    onHandleAmlCountryChange({ citizenships: [...draft.citizenships, next.citizenship] });
                  }
                }}
                onApplyRepresentativeHolder={(person, next) => {
                  if (next.lastName || next.firstName || next.birthDate) {
                    const first = next.firstName ?? person.first_name ?? "";
                    const last = next.lastName ?? person.last_name ?? "";
                    const nextName = [first.trim(), last.trim()].filter(Boolean).join(" ") || null;
                    onApplyRepresentativeHolderDraft(person.id, nextName, next.birthDate ?? null);
                  }
                  const loaded: RepresentativeScanDetails = {
                    first_name: person.first_name ?? "",
                    last_name: person.last_name ?? "",
                    citizenships: [...person.citizenships],
                  };
                  const values: RepresentativeScanDetails = {
                    first_name: next.firstName ?? loaded.first_name,
                    last_name: next.lastName ?? loaded.last_name,
                    citizenships: next.citizenship && !person.citizenships.includes(next.citizenship)
                      ? [...person.citizenships, next.citizenship]
                      : loaded.citizenships,
                  };
                  if (leadId && JSON.stringify(values) !== JSON.stringify(loaded)) {
                    void updateLeadRepresentativeFromScan(leadId, person.id, values, loaded).then(
                      (representation) => {
                        onApplyStep1Representation(representation);
                        onReloadRisk();
                      },
                      (cause) => onSetError(errorText(cause, tx)),
                    );
                  }
                }}
                representativeFiles={representativeFileRows}
                onSaved={() => {
                  void onReloadStep1Portal();
                  onReloadRisk();
                }}
                onUploaded={onAfterRepresentativeUpload}
              />
            </Section>
          </div>
        ) : null}
        <Section icon={ShieldHalf} title={tx("Страхование", "Versicherung")}>
          <div className="wizard-form-grid grid gap-x-3 gap-y-2 md:grid-cols-2">
            <Field label={tx("Есть ли медицинская страховка", "Krankenversicherung vorhanden")} portalField="has_insurance" htmlFor={STEP1_CONTROL_IDS.hasInsurance}>
              <NativeComboboxSelect
                id={STEP1_CONTROL_IDS.hasInsurance}
                name="has_insurance"
                value={draft.hasInsurance}
                className={selectClass}
                onChange={(event) => onChangeHasInsurance(event.target.value as Draft["hasInsurance"])}
              >
                <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                <option value="yes">{tx("Да", "Ja")}</option>
                <option value="no">{tx("Нет, самооплата", "Nein, Selbstzahler")}</option>
              </NativeComboboxSelect>
            </Field>
            {draft.hasInsurance !== "no" ? (
              <>
                <Field
                  label={tx("Тип страхования", "Versicherungsart")}
                  portalField="insurance_type"
                  required={draft.hasInsurance === "yes"}
                  error={visibleMasterError("insuranceType")}
                  errorId={`${MASTER_FIELD_IDS.insuranceType}-error`}
                  htmlFor={MASTER_FIELD_IDS.insuranceType}
                >
                  <NativeComboboxSelect
                    id={MASTER_FIELD_IDS.insuranceType}
                    name="insurance_type"
                    value={draft.insuranceType}
                    required={draft.hasInsurance === "yes"}
                    aria-invalid={Boolean(visibleMasterError("insuranceType"))}
                    aria-describedby={visibleMasterError("insuranceType") ? `${MASTER_FIELD_IDS.insuranceType}-error` : undefined}
                    className={cn(selectClass, visibleMasterError("insuranceType") && "border-destructive")}
                    onBlur={() => onTouchMasterField("insuranceType")}
                    onChange={(event) => onPatch("insuranceType", event.target.value)}
                  >
                    <option value="">{tx("Выберите", "Auswählen")}</option>
                    <option value="private">{tx("Частное", "Privat")}</option>
                    <option value="public">{tx("Государственное", "Gesetzlich")}</option>
                    <option value="foreign">{tx("Иностранное", "Ausland")}</option>
                    <option value="self_pay">{tx("Самооплата", "Selbstzahler")}</option>
                  </NativeComboboxSelect>
                </Field>
                <Field
                  label={tx("Страховая компания", "Versicherer")}
                  note={clientVisibleNote}
                  portalField="insurance_provider"
                  required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                  error={visibleMasterError("insuranceProvider")}
                  errorId={`${MASTER_FIELD_IDS.insuranceProvider}-error`}
                  htmlFor={MASTER_FIELD_IDS.insuranceProvider}
                >
                  <Input
                    id={MASTER_FIELD_IDS.insuranceProvider}
                    name="insurance_provider"
                    required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                    aria-invalid={Boolean(visibleMasterError("insuranceProvider"))}
                    aria-describedby={visibleMasterError("insuranceProvider") ? `${MASTER_FIELD_IDS.insuranceProvider}-error` : undefined}
                    className={inputClass}
                    value={draft.insuranceProvider}
                    onBlur={() => onTouchMasterField("insuranceProvider")}
                    onChange={(event) => onPatch("insuranceProvider", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Номер полиса", "Versicherungsnummer")}
                  note={clientVisibleNote}
                  portalField="insurance_number"
                  required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                  error={visibleMasterError("insuranceNumber")}
                  errorId={`${MASTER_FIELD_IDS.insuranceNumber}-error`}
                  htmlFor={MASTER_FIELD_IDS.insuranceNumber}
                >
                  <Input
                    id={MASTER_FIELD_IDS.insuranceNumber}
                    name="insurance_number"
                    autoComplete="off"
                    required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                    aria-invalid={Boolean(visibleMasterError("insuranceNumber"))}
                    aria-describedby={visibleMasterError("insuranceNumber") ? `${MASTER_FIELD_IDS.insuranceNumber}-error` : undefined}
                    className={inputClass}
                    value={draft.insuranceNumber}
                    onBlur={() => onTouchMasterField("insuranceNumber")}
                    onChange={(event) => onPatch("insuranceNumber", event.target.value)}
                  />
                </Field>
                <Field label={tx("Покрывает лечение в Германии", "Deckung in Deutschland")} portalField="insurance_covers_germany" htmlFor={STEP1_CONTROL_IDS.insuranceCoversGermany}>
                  <NativeComboboxSelect
                    id={STEP1_CONTROL_IDS.insuranceCoversGermany}
                    name="insurance_covers_germany"
                    value={draft.insuranceCoversGermany}
                    className={selectClass}
                    onChange={(event) => onPatch("insuranceCoversGermany", event.target.value)}
                  >
                    <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                    <option value="yes">{tx("Да", "Ja")}</option>
                    <option value="no">{tx("Нет", "Nein")}</option>
                    <option value="not_sure">{tx("Не уверен", "Nicht sicher")}</option>
                  </NativeComboboxSelect>
                </Field>
              </>
            ) : null}
          </div>
        </Section>
      </Step1PortalProvider>
    </section>
  );
}
