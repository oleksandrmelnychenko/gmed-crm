import {
  CalendarDays,
  CircleAlert,
  ExternalLink,
  FileQuestionMark,
  HandCoins,
  Scroll,
  ThumbsUp,
} from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { EmailDomainWarning, emailDomainWarningText } from "@/components/email-domain-warning";
import { inputClass, selectClass } from "@/components/ui-shell";
import { CITIZENSHIP_FIELD_LABELS, CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { portalTabTone } from "@/components/ui/portal-tab-style";
import { StatusChip } from "@/components/ui/status-chip";
import { appDateKey, formatAppDateTime } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import type { StaffConsentRecord } from "@/pages/patient-lead/lead-request-api";
import { StaffConsentRecordFields } from "@/pages/patient-lead/lead-request-staff-consent";

import type { LeadPortalIntake, PatientFieldMarker } from "../../data/lead-portal-intake-api";
import { payerOrganisationStatements } from "../../model/lead-gwg-statements";
import {
  PAYER_TYPES,
  organisationDetailsFieldsShown,
  payerReadyForConsents,
  payerRelationshipKindLabel,
  payerRelationshipKindsFor,
  payerTypeLabel,
  type PayerDeclarationForm,
  type PayerDeclarationResponse,
  type Tx,
} from "../../model/lead-payer";
import { PAYER_PAPER_PATH_ID } from "../../model/lead-payer-paper";
import type { LeadPayerLinkController } from "../../model/use-lead-payer-link";
import { ClientFormEditButton } from "../lead-client-form-dialog";
import { LeadPayerLinkPanel } from "../lead-payer-link-panel";
import { LeadPayerPaperPath } from "../lead-payer-paper-path";
import { PatientFieldBadge } from "../lead-wizard-portal-intake";
import {
  PayerAddressFields,
  PayerCheckbox,
  PayerField,
  PayerReadOnlyStatement,
  payerDisplayName,
  type PayerFormPatch,
} from "./payer-section-shared";

export function LeadPayerThirdPartyFields({
  form,
  typed,
  organisation,
  payingParent,
  relationshipTextShown,
  readOnly,
  canEdit,
  dirty,
  emailInvalid,
  emailDomainRefused,
  phoneInvalid,
  organisationMask,
  patientPayerMarker,
  lang,
  tx,
  patch,
  onSettlePayerIdentity,
}: {
  form: PayerDeclarationForm;
  typed: boolean;
  organisation: boolean;
  payingParent: boolean;
  relationshipTextShown: boolean;
  readOnly: boolean;
  canEdit: boolean;
  dirty: boolean;
  emailInvalid: boolean;
  emailDomainRefused: boolean;
  phoneInvalid: boolean;
  organisationMask: LeadPortalIntake["payer_organisation"] | null;
  patientPayerMarker?: PatientFieldMarker | null;
  lang: string;
  tx: Tx;
  patch: PayerFormPatch;
  onSettlePayerIdentity: () => void;
}) {
  const addressFields = (
    <PayerAddressFields
      form={form}
      organisation={organisation}
      lang={lang}
      readOnly={readOnly}
      tx={tx}
      patch={patch}
    />
  );

  return (
    <>
      <AdminSectionTitle icon={HandCoins} variant="mono">
        {payingParent
          ? tx("Плательщик — родитель / законный представитель", "Zahler – Elternteil / gesetzlicher Vertreter")
          : tx("Плательщик (третье лицо)", "Zahler/in (dritte Person)")}
      </AdminSectionTitle>
      <div className="wizard-form-grid grid gap-x-3 gap-y-2 sm:grid-cols-2 lg:grid-cols-3">
        {typed ? (
          <PayerField label={tx("Тип плательщика", "Art des Zahlers")} required>
            <NativeComboboxSelect
              value={form.payerType}
              className={selectClass}
              disabled={readOnly}
              aria-label={tx("Тип плательщика", "Art des Zahlers")}
              onChange={(event) => {
                const next = PAYER_TYPES.find((value) => value === event.target.value);
                if (next) patch("payerType", next);
              }}
            >
              {PAYER_TYPES.map((value) => (
                <option key={value} value={value}>{payerTypeLabel(value, tx)}</option>
              ))}
            </NativeComboboxSelect>
          </PayerField>
        ) : null}
        {organisation ? (
          <PayerField label={tx("Название", "Name")} className="lg:col-span-2" required>
            <Input className={inputClass} value={form.organisationName} maxLength={200} disabled={readOnly} autoComplete="off" onChange={(event) => patch("organisationName", event.target.value)} onBlur={onSettlePayerIdentity} />
          </PayerField>
        ) : (
          <>
            <PayerField label={tx("Имя", "Vorname")} required>
              <Input className={inputClass} value={form.firstName} disabled={readOnly} autoComplete="off" onChange={(event) => patch("firstName", event.target.value)} onBlur={onSettlePayerIdentity} />
            </PayerField>
            <PayerField label={tx("Фамилия", "Nachname")} required>
              <Input className={inputClass} value={form.lastName} disabled={readOnly} autoComplete="off" onChange={(event) => patch("lastName", event.target.value)} onBlur={onSettlePayerIdentity} />
            </PayerField>
            <PayerField label={tx("Дата рождения", "Geburtsdatum")} required>
              <Input className={inputClass} type="date" max={appDateKey()} value={form.birthDate} disabled={readOnly} onChange={(event) => patch("birthDate", event.target.value)} onBlur={onSettlePayerIdentity} />
            </PayerField>
            <PayerField label={tx("Место рождения", "Geburtsort")}>
              <Input className={inputClass} value={form.placeOfBirth} disabled={readOnly} onChange={(event) => patch("placeOfBirth", event.target.value)} />
            </PayerField>
            {addressFields}
            <PayerField label={tx(CITIZENSHIP_FIELD_LABELS.ru, CITIZENSHIP_FIELD_LABELS.de)} required>
              <CitizenshipMultiSelect
                value={form.citizenships}
                className={selectClass}
                disabled={readOnly}
                invalid={form.citizenships.length === 0 && dirty}
                onChange={(next) => patch("citizenships", next)}
              />
            </PayerField>
          </>
        )}
        {typed ? (
          <PayerField label={tx("Кем приходится пациенту", "Beziehung zum Patienten")}>
            <NativeComboboxSelect
              value={form.relationshipKind}
              className={selectClass}
              disabled={readOnly}
              aria-label={tx("Кем приходится пациенту", "Beziehung zum Patienten")}
              onChange={(event) => patch(
                "relationshipKind",
                payerRelationshipKindsFor(form).find((value) => value === event.target.value) ?? "",
              )}
            >
              <option value="">{tx("Выберите", "Auswählen")}</option>
              {payerRelationshipKindsFor(form).map((value) => (
                <option key={value} value={value}>{payerRelationshipKindLabel(value, tx)}</option>
              ))}
            </NativeComboboxSelect>
          </PayerField>
        ) : null}
        {relationshipTextShown ? (
          <PayerField
            label={typed
              ? tx("Кем приходится — уточнение", "Beziehung – nähere Angabe")
              : tx("Кем приходится пациенту", "Beziehung zum Patienten")}
          >
            <Input className={inputClass} value={form.relationship} disabled={readOnly} onChange={(event) => patch("relationship", event.target.value)} />
          </PayerField>
        ) : null}
        <PayerField label={tx("Электронная почта", "E-Mail")}>
          <Input className={inputClass} type="email" value={form.email} disabled={readOnly} aria-invalid={emailInvalid || emailDomainRefused || undefined} onChange={(event) => patch("email", event.target.value)} />
          {emailInvalid ? (
            <span role="alert" className="block text-xs text-destructive">
              {tx("Электронная почта указана неверно, изменения не сохраняются. Пример: name@example.de.", "Die E-Mail-Adresse ist ungültig, Änderungen werden nicht gespeichert. Beispiel: name@example.de.")}
            </span>
          ) : emailDomainRefused ? (
            <span role="alert" className="block text-xs text-destructive" data-testid="lead-payer-email-domain-error">
              {emailDomainWarningText(form.email, lang)}
            </span>
          ) : null}
          <EmailDomainWarning email={form.email} lang={lang} enabled={form.kind === "third_party" && !emailInvalid && !emailDomainRefused} />
        </PayerField>
        <PayerField label={tx("Телефон", "Telefon")}>
          <Input className={inputClass} type="tel" value={form.phone} disabled={readOnly} aria-invalid={phoneInvalid || undefined} onChange={(event) => patch("phone", event.target.value)} />
          {phoneInvalid ? (
            <span role="alert" className="block text-xs text-destructive" data-testid="lead-payer-phone-error">
              {tx("Телефон указан неверно, изменения не сохраняются. Пример: +49 30 1234567.", "Die Telefonnummer ist ungültig, Änderungen werden nicht gespeichert. Beispiel: +49 30 1234567.")}
            </span>
          ) : null}
        </PayerField>
        {form.messengerSupport !== "unsupported" ? (
          canEdit ? (
            <PayerField label={tx("WhatsApp / мессенджер", "WhatsApp / Messenger")}>
              <Input
                className={inputClass}
                type="tel"
                name="payer_messenger"
                maxLength={60}
                value={form.messenger}
                disabled={readOnly}
                onChange={(event) => patch("messenger", event.target.value)}
              />
            </PayerField>
          ) : (
            <p className="min-w-0 self-end text-xs" data-testid="lead-payer-messenger">
              <span className="text-muted-foreground">{tx("WhatsApp / мессенджер", "WhatsApp / Messenger")}: </span>
              {form.messenger.trim() || "—"}
            </p>
          )
        ) : null}
        {organisation ? (
          <fieldset className="col-span-full min-w-0 space-y-3">
            <legend className="text-xs font-semibold text-foreground">
              {tx("Юридический адрес", "Sitz")}
            </legend>
            <div className="wizard-form-grid grid gap-x-3 gap-y-2 sm:grid-cols-2 lg:grid-cols-3">{addressFields}</div>
          </fieldset>
        ) : null}
        {organisation && organisationDetailsFieldsShown(form) ? (
          <>
            <PayerField label={tx("Правовая форма", "Rechtsform")}>
              <Input
                className={inputClass}
                value={form.organisationLegalForm}
                maxLength={100}
                disabled={readOnly || form.organisationDetailsLocked}
                autoComplete="off"
                placeholder={tx("напр. GmbH", "z. B. GmbH")}
                data-testid="lead-payer-organisation-legal-form-input"
                onChange={(event) => patch("organisationLegalForm", event.target.value)}
              />
            </PayerField>
            <PayerField label={tx("Номер в торговом реестре (Handelsregister-Nr.)", "Handelsregister-Nr.")}>
              <Input
                className={inputClass}
                value={form.organisationRegisterNumber}
                maxLength={60}
                disabled={readOnly || form.organisationDetailsLocked}
                autoComplete="off"
                placeholder={tx("напр. HRB 12345", "z. B. HRB 12345")}
                data-testid="lead-payer-organisation-register-number-input"
                onChange={(event) => patch("organisationRegisterNumber", event.target.value)}
              />
            </PayerField>
            {form.organisationDetailsLocked ? (
              <StatusChip data-testid="lead-payer-organisation-details-locked" role="status" tone="warning" className="flex items-start col-span-full"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>
                {tx(
                  "Правовую форму и номер реестра плательщик указал сам по своей ссылке — изменить их нельзя.",
                  "Rechtsform und Registernummer hat der Zahler selbst über seinen Link angegeben – sie sind nicht änderbar.",
                )}
              </span></StatusChip>
            ) : null}
          </>
        ) : null}
      </div>
      {organisation && organisationMask ? (
        <div className="space-y-2.5 border-t border-border/50 pt-3" data-testid="lead-payer-organisation-cabinet">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs font-semibold text-foreground">
              {tx("Данные организации из кабинета", "Organisationsangaben aus dem Portal")}
            </span>
            {patientPayerMarker ? <PatientFieldBadge marker={patientPayerMarker} tx={tx} /> : null}
            <ClientFormEditButton section="payer_organisation" className="ml-auto" />
          </div>
          <dl className="grid gap-x-5 gap-y-2.5 sm:grid-cols-2 lg:grid-cols-3">
            {payerOrganisationStatements(organisationMask, tx).map((row) => (
              <PayerReadOnlyStatement key={row.key} label={row.label} value={row.value} testId={`lead-payer-organisation-${row.key}`} />
            ))}
          </dl>
        </div>
      ) : null}
    </>
  );
}

export function LeadPayerConsentsPanel({
  data,
  form,
  typed,
  payingParent,
  readOnly,
  canEdit,
  dirty,
  informedAt,
  informedViaLink,
  contactConsentAt,
  contactConsentWay,
  costEstimateConsent,
  recordingConsents,
  lang,
  tx,
  patch,
  onRecordConsents,
}: {
  data: PayerDeclarationResponse | null;
  form: PayerDeclarationForm;
  typed: boolean;
  payingParent: boolean;
  readOnly: boolean;
  canEdit: boolean;
  dirty: boolean;
  informedAt: string | null;
  informedViaLink: boolean;
  contactConsentAt: string | null;
  contactConsentWay: string | null;
  costEstimateConsent: { state: "given" | "missing" | "not_required"; prefix: string; value: string; way?: string | null } | null;
  recordingConsents: boolean;
  lang: string;
  tx: Tx;
  patch: PayerFormPatch;
  onRecordConsents: (recorded: StaffConsentRecord) => void;
}) {
  if (payingParent) return null;

  return (
    <div className="space-y-2 rounded-xl border border-border/50 bg-card p-3.5">
      <AdminSectionTitle icon={ThumbsUp} variant="mono">{tx("Согласия", "Einwilligungen")}</AdminSectionTitle>
      <div>
        <PayerCheckbox
          checked={form.payerInformed}
          disabled={readOnly}
          onChange={(checked) => patch("payerInformed", checked)}
          label={(
            <>
              {tx("Плательщик проинформирован об обработке его данных", "Die zahlende Person wurde über die Verarbeitung ihrer Daten informiert")}
              {informedAt && form.payerInformed ? (
                <StatusChip tone="info" className="ml-2 align-middle"><CalendarDays aria-hidden="true" />{formatAppDateTime(informedAt)}</StatusChip>
              ) : null}
              {informedAt && form.payerInformed && informedViaLink ? (
                <StatusChip tone="success" className="ml-2 align-middle" data-testid="lead-payer-informed-via-link">
                  {tx("Принято плательщиком по ссылке", "Vom Zahler im Link bestätigt")}
                </StatusChip>
              ) : null}
            </>
          )}
        />
      </div>
      {typed && data?.status.contact_consent_required === false ? (
        <StatusChip tone="neutral" data-testid="lead-payer-contact-consent" data-required="false">
          {tx(
            "Согласие на передачу контактов: не требуется (платит родитель)",
            "Einwilligung zur Kontaktweitergabe: nicht nötig (Elternteil zahlt)",
          )}
        </StatusChip>
      ) : typed ? (
        <p className="flex flex-wrap items-center gap-2 text-xs leading-5 text-foreground" data-testid="lead-payer-contact-consent">
          {tx(
            "Согласие пациента на передачу контактов плательщику:",
            "Einverständnis zur Weitergabe der Kontaktdaten an den Zahler:",
          )}
          {" "}
          {contactConsentAt ? (
            <StatusChip tone="success">
              {tx("дано", "erteilt")}
              <span className="font-mono">{formatAppDateTime(contactConsentAt)}</span>
            </StatusChip>
          ) : (
            <StatusChip tone="warning">
              {tx("ещё не дано", "noch nicht erteilt")}
            </StatusChip>
          )}
          {contactConsentAt && contactConsentWay ? (
            <span className="text-muted-foreground" data-testid="lead-payer-contact-consent-way">{contactConsentWay}</span>
          ) : null}
        </p>
      ) : null}
      {typed && canEdit && !dirty
        && data?.declaration?.payer_kind === "third_party"
        && data.status.contact_consent_required !== false
        && payerReadyForConsents(data.declaration)
        && (!contactConsentAt || costEstimateConsent?.state === "missing") ? (
          <StaffConsentRecordFields
            lang={lang === "de" ? "de" : "ru"}
            testId="lead-payer-consents"
            busy={recordingConsents}
            hint={tx(
              "Клиент дал согласия на контакт с плательщиком и на передачу расчёта? Укажите как: запись действует для обоих согласий.",
              "Hat der Kunde der Kontaktaufnahme und der Weitergabe der Kostenschätzung zugestimmt? Geben Sie an, wie: der Eintrag gilt für beide Einwilligungen.",
            )}
            onRecord={onRecordConsents}
          />
        ) : null}
      {typed && costEstimateConsent ? (
        <p
          className="flex flex-wrap items-center gap-2 text-xs leading-5 text-foreground"
          data-testid="lead-payer-cost-estimate-consent"
          data-state={costEstimateConsent.state}
        >
          {costEstimateConsent.prefix}
          <StatusChip
            tone={costEstimateConsent.state === "given" ? "success" : costEstimateConsent.state === "missing" ? "warning" : "neutral"}
            className={costEstimateConsent.state === "given" ? "font-mono" : undefined}
          >
            {costEstimateConsent.value}
          </StatusChip>
          {costEstimateConsent.way ? (
            <span className="text-muted-foreground" data-testid="lead-payer-cost-estimate-consent-way">{costEstimateConsent.way}</span>
          ) : null}
        </p>
      ) : null}
    </div>
  );
}

export function LeadPayerQuestionnairePanel({
  leadId,
  data,
  payerLink,
  payerLinkCanEdit,
  canEdit,
  disabled,
  payingParent,
  paperAvailable,
  showPaperPath,
  paperCount,
  leadLanguage,
  leadSubmitted,
  lang,
  tx,
  errorText,
  beforePrepare,
  onSelectPath,
  onPaperDocumentCountChange,
  onPayerLinkSent,
  onOpenPayerDocument,
}: {
  leadId: string;
  data: PayerDeclarationResponse | null;
  payerLink?: LeadPayerLinkController | null;
  payerLinkCanEdit?: boolean;
  canEdit: boolean;
  disabled: boolean;
  payingParent: boolean;
  paperAvailable: boolean;
  showPaperPath: boolean;
  paperCount: number;
  leadLanguage?: string | null;
  leadSubmitted: boolean;
  lang: string;
  tx: Tx;
  errorText: (error: unknown) => string;
  beforePrepare: () => Promise<boolean>;
  onSelectPath: (path: "link" | "paper") => void;
  onPaperDocumentCountChange: (count: number) => void;
  onPayerLinkSent?: () => void;
  onOpenPayerDocument?: (documentId: string, title: string) => void;
}) {
  return (
    <div
      id={PAYER_PAPER_PATH_ID}
      tabIndex={-1}
      onFocus={(event) => { if (event.target === event.currentTarget && paperAvailable) onSelectPath("paper"); }}
      className="space-y-2 rounded-xl border border-border/50 bg-card p-3 outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <AdminSectionTitle icon={FileQuestionMark} variant="mono">{tx("Анкета плательщика", "Fragebogen des Zahlers")}</AdminSectionTitle>
        {paperAvailable && payerLink ? (
          <div role="group" aria-label={tx("Способ заполнения", "Art der Erfassung")} className="inline-flex gap-1 rounded-lg border border-border bg-card p-1">
            {(["link", "paper"] as const).map((path) => (
              <button
                key={path}
                type="button"
                aria-pressed={showPaperPath === (path === "paper")}
                onClick={() => onSelectPath(path)}
                className={cn(
                  "inline-flex min-h-8 items-center gap-2 rounded-md border px-3 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  portalTabTone(showPaperPath === (path === "paper")),
                )}
              >
                {path === "link" ? <ExternalLink aria-hidden="true" className="size-3.5 text-foreground" /> : <Scroll aria-hidden="true" className="size-3.5 text-foreground" />}
                {path === "link" ? tx("По ссылке", "Per Link") : tx("На бумаге", "Auf Papier")}
                {(path === "paper" ? paperCount > 0 : Boolean(payerLink.data?.questionnaire?.submitted_at)) ? (
                  <span className="rounded-full bg-muted px-1.5 font-mono text-foreground">{path === "paper" ? paperCount : 1}</span>
                ) : null}
              </button>
            ))}
          </div>
        ) : null}
      </div>
      <div hidden={showPaperPath}>
        {payerLink?.data ? (
          <LeadPayerLinkPanel
            leadId={leadId}
            state={payerLink.data}
            controller={payerLink}
            canEdit={payerLinkCanEdit ?? canEdit}
            disabled={disabled}
            beforePrepare={beforePrepare}
            leadLanguage={leadLanguage}
            tx={tx}
            errorText={errorText}
            onSent={onPayerLinkSent}
            packageSummary={data?.status.payer_package}
            packageStepLabel={tx("Подписание и завершение", "Unterschrift & Abschluss")}
            leadSubmitted={leadSubmitted}
            onOpenDocument={onOpenPayerDocument}
          />
        ) : payerLink?.error ? (
          <p className="text-xs text-rose-700" data-testid="lead-payer-link-error">
            {tx("Не удалось загрузить ссылку плательщика: ", "Zahler-Link konnte nicht geladen werden: ")}
            {errorText(payerLink.error)}
          </p>
        ) : null}
      </div>
      <div hidden={!showPaperPath}>
        {data?.status.identification && !payingParent && data.declaration?.payer_kind === "third_party" ? (
          <LeadPayerPaperPath
            embedded
            onDocumentCountChange={onPaperDocumentCountChange}
            leadId={leadId}
            identification={data.status.identification}
            payerName={payerDisplayName(data.declaration)}
            organisation={Boolean(data.declaration.payer_type && data.declaration.payer_type !== "person")}
            canEdit={canEdit}
            disabled={disabled}
            lang={lang === "de" ? "de" : "ru"}
            tx={tx}
            errorText={errorText}
            onChanged={onPayerLinkSent}
            onOpenDocument={onOpenPayerDocument}
          />
        ) : null}
      </div>
    </div>
  );
}
