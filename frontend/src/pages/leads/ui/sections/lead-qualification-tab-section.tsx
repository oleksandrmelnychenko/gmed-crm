import { memo, type FormEvent, type SetStateAction } from "react";
import { LoaderCircle } from "lucide-react";

import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect, countryNameForDisplay } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  LANGUAGE_OPTIONS,
  englishLanguageName,
  languageLabel,
} from "@/components/ui/language-multi-select";
import {
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  LEAD_FAILURE_REASONS,
  LEAD_FAILURE_REASON_MAX_LENGTH,
  LEAD_FAILURE_REASON_OTHER,
  leadFailureReasonLabel,
  leadFailureReasonOtherLabel,
} from "../../model/lead-failure-reasons";
import { EARLIEST_GATE_BIRTH_DATE, type LeadGateErrors } from "../../model/lead-gate-form";
import { preferredLanguageOptions } from "../../model/lead-wizard.model";
import {
  COMPLIANCE_OPTIONS,
  LEGAL_SEX_OPTIONS,
  complianceOptionSelectable,
  complianceSignedWithoutDocument,
  useLeadLabels,
} from "../../model/leads-model";
import {
  GATE_FIELD_IDS,
  leadConsentGiven,
  type FailedLeadForm,
  type LeadTranslator,
} from "../../model/leads-page-helpers";
import type { LeadGateForm, LeadPermissions } from "../../model/types";
import { LeadConfirmDialog } from "../lead-confirm-dialog";
import { ServicesInternalNoteField } from "../lead-wizard-visibility";
import {
  LeadBanner,
  LeadDetailCard,
  LeadField,
  LeadSectionTitle,
  leadDetailCardClass,
} from "./lead-detail-primitives";

const GATE_LANGUAGE_OPTIONS = preferredLanguageOptions(LANGUAGE_OPTIONS);
const GATE_LANGUAGE_OPTION_VALUES = new Set(GATE_LANGUAGE_OPTIONS.map((item) => item.value));
const GATE_LANGUAGE_SEARCH_TEXT = new Map(
  GATE_LANGUAGE_OPTIONS.map((item) => [
    item.value,
    `${item.value} ${languageLabel(item.value, "ru")} ${languageLabel(item.value, "de")} ${englishLanguageName(item.value)}`,
  ]),
);

const LeadGateFormCard = memo(function LeadGateFormCard({
  detail,
  detailMedicalHidden,
  gateForm,
  gateEditable,
  gateBusy,
  gateErrors,
  gateBirthDateEntryError,
  gateSaveError,
  canEdit,
  lang,
  locale,
  t,
  tx,
  onSetGateForm,
  onSetGateErrors,
  onSetGateBirthDateEntryError,
  onSaveGateForm,
}: {
  detail: LeadDetail;
  detailMedicalHidden: boolean;
  gateForm: LeadGateForm;
  gateEditable: boolean;
  gateBusy: boolean;
  gateErrors: LeadGateErrors;
  gateBirthDateEntryError: string | null;
  gateSaveError: string;
  canEdit: boolean;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onSetGateForm: (value: SetStateAction<LeadGateForm | null>) => void;
  onSetGateErrors: (value: SetStateAction<LeadGateErrors>) => void;
  onSetGateBirthDateEntryError: (value: string | null) => void;
  onSaveGateForm: (event: FormEvent<HTMLFormElement>) => void;
}) {
  const {
    complianceStatusLabel,
    formatDate,
    leadLanguageLabel,
    legalSexLabel,
    yesNo,
  } = useLeadLabels();

  const todayDateKey = appDateKey();

  return (
    <section className={leadDetailCardClass("p-4")}>
      <div className="flex items-center justify-between gap-3">
        <LeadSectionTitle>{t.lead_qualification_gate_data}</LeadSectionTitle>
      </div>

      {gateEditable ? (
        <form className="mt-4 space-y-4" onSubmit={onSaveGateForm} noValidate>
          <fieldset disabled={!canEdit} className="contents">
            {gateSaveError ? <LeadBanner tone="error">{gateSaveError}</LeadBanner> : null}
            <div className="grid gap-4 md:grid-cols-2">
              <LeadField label={t.patients_email} htmlFor={GATE_FIELD_IDS.email} error={gateErrors.email}>
                <Input
                  id={GATE_FIELD_IDS.email}
                  type="email"
                  autoComplete="off"
                  aria-invalid={Boolean(gateErrors.email)}
                  aria-describedby={gateErrors.email ? `${GATE_FIELD_IDS.email}-error` : undefined}
                  className={cn(shellInputClassName, gateErrors.email && "border-destructive")}
                  value={gateForm.email}
                  onChange={(event) => {
                    onSetGateErrors((current) => (current.email ? { ...current, email: undefined } : current));
                    onSetGateForm((current) =>
                      current ? { ...current, email: event.target.value } : current,
                    );
                  }}
                />
                <EmailDomainWarning email={gateForm.email} lang={lang} />
              </LeadField>
              <LeadField label={t.field_phone} htmlFor={GATE_FIELD_IDS.phone} error={gateErrors.phone}>
                <Input
                  id={GATE_FIELD_IDS.phone}
                  type="tel"
                  autoComplete="off"
                  aria-invalid={Boolean(gateErrors.phone)}
                  aria-describedby={gateErrors.phone ? `${GATE_FIELD_IDS.phone}-error` : undefined}
                  className={cn(shellInputClassName, gateErrors.phone && "border-destructive")}
                  value={gateForm.phone}
                  onChange={(event) => {
                    onSetGateErrors((current) => (current.phone ? { ...current, phone: undefined } : current));
                    onSetGateForm((current) =>
                      current ? { ...current, phone: event.target.value } : current,
                    );
                  }}
                />
              </LeadField>
              <LeadField label={tx("Страна проживания", "Wohnsitzland")}>
                <CountrySelect
                  value={gateForm.country}
                  lang={lang}
                  className={shellSelectClassName}
                  aria-label={tx("Страна проживания", "Wohnsitzland")}
                  onChange={(value) =>
                    onSetGateForm((current) =>
                      current ? { ...current, country: value ?? "" } : current,
                    )
                  }
                />
              </LeadField>
              <LeadField
                label={t.lead_primary_language}
                htmlFor="lead-gate-primary-language"
              >
                <NativeComboboxSelect
                  id="lead-gate-primary-language"
                  value={gateForm.primaryLanguage}
                  className={shellSelectClassName}
                  onChange={(event) =>
                    onSetGateForm((current) =>
                      current ? { ...current, primaryLanguage: event.target.value } : current,
                    )
                  }
                >
                  <option value="">{tx("Выберите", "Auswählen")}</option>
                  {gateForm.primaryLanguage &&
                  !GATE_LANGUAGE_OPTION_VALUES.has(gateForm.primaryLanguage) ? (
                    <option value={gateForm.primaryLanguage}>{gateForm.primaryLanguage}</option>
                  ) : null}
                  {GATE_LANGUAGE_OPTIONS.map((item) => (
                    <option
                      key={item.value}
                      value={item.value}
                      data-search-text={GATE_LANGUAGE_SEARCH_TEXT.get(item.value)}
                    >
                      {languageLabel(item.value, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </LeadField>
              <LeadField
                label={t.field_birth_date}
                htmlFor={GATE_FIELD_IDS.dateOfBirth}
                error={gateErrors.dateOfBirth ?? gateBirthDateEntryError}
              >
                <Input
                  id={GATE_FIELD_IDS.dateOfBirth}
                  type="date"
                  min={EARLIEST_GATE_BIRTH_DATE}
                  max={todayDateKey}
                  onPickerValidation={onSetGateBirthDateEntryError}
                  aria-invalid={Boolean(gateErrors.dateOfBirth ?? gateBirthDateEntryError)}
                  aria-describedby={
                    gateErrors.dateOfBirth ?? gateBirthDateEntryError
                      ? `${GATE_FIELD_IDS.dateOfBirth}-error`
                      : undefined
                  }
                  className={cn(
                    shellInputClassName,
                    (gateErrors.dateOfBirth ?? gateBirthDateEntryError) && "border-destructive",
                  )}
                  value={gateForm.dateOfBirth}
                  onChange={(event) => {
                    onSetGateErrors((current) =>
                      current.dateOfBirth ? { ...current, dateOfBirth: undefined } : current,
                    );
                    onSetGateForm((current) =>
                      current ? { ...current, dateOfBirth: event.target.value } : current,
                    );
                  }}
                />
              </LeadField>
              <LeadField
                label={t.lead_legal_sex}
                htmlFor={GATE_FIELD_IDS.legalSex}
                error={gateErrors.legalSex}
              >
                <NativeComboboxSelect
                  id={GATE_FIELD_IDS.legalSex}
                  value={gateForm.legalSex || "__unset__"}
                  aria-invalid={Boolean(gateErrors.legalSex)}
                  onChange={(event) => {
                    onSetGateErrors((current) =>
                      current.legalSex ? { ...current, legalSex: undefined } : current,
                    );
                    onSetGateForm((current) =>
                      current
                        ? {
                            ...current,
                            legalSex:
                              event.target.value && event.target.value !== "__unset__"
                                ? event.target.value
                                : "",
                          }
                        : current,
                    );
                  }}
                  className={shellSelectClassName}
                >
                  <option value="__unset__">{t.common_not_set}</option>
                  {LEGAL_SEX_OPTIONS.map((option) => (
                    <option key={option} value={option}>
                      {legalSexLabel(option, t)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </LeadField>
              <LeadField
                label={t.lead_compliance_status}
                htmlFor="lead-gate-compliance-status"
              >
                <NativeComboboxSelect
                  id="lead-gate-compliance-status"
                  value={gateForm.complianceStatus}
                  onChange={(event) =>
                    onSetGateForm((current) =>
                      current ? { ...current, complianceStatus: event.target.value } : current,
                    )
                  }
                  className={shellSelectClassName}
                >
                  {COMPLIANCE_OPTIONS.map((option) => (
                    <option
                      key={option}
                      value={option}
                      disabled={!complianceOptionSelectable(option, detail.compliance_status)}
                    >
                      {complianceStatusLabel(option, t)}
                    </option>
                  ))}
                </NativeComboboxSelect>
                {complianceSignedWithoutDocument(detail) ? (
                  <p className="mt-1 text-xs text-amber-700">
                    {t.lead_compliance_signed_without_document}
                  </p>
                ) : null}
              </LeadField>
              <div className="md:col-span-2">
                <ServicesInternalNoteField
                  id="lead-gate-internal-note"
                  value={gateForm.internalNote}
                  onChange={(value) =>
                    onSetGateForm((current) =>
                      current ? { ...current, internalNote: value } : current,
                    )
                  }
                  tx={tx}
                  labelClassName={tokens.text.label}
                  textareaClassName={cn(shellTextareaClass, "min-h-[72px]")}
                />
              </div>
            </div>

            <div className="grid gap-3 md:grid-cols-2">
              <label className={cn("flex items-start gap-3 rounded-lg px-4 py-3 text-sm text-foreground", tokens.surface.mutedCard)}>
                <input
                  type="checkbox"
                  className={checkboxClass}
                  checked={gateForm.consentHealthcare}
                  disabled={detailMedicalHidden}
                  onChange={(event) =>
                    onSetGateForm((current) =>
                      current
                        ? { ...current, consentHealthcare: event.target.checked }
                        : current,
                    )
                  }
                />
                <span>{t.lead_healthcare_consent_available}</span>
              </label>
              <label className={cn("flex items-start gap-3 rounded-lg px-4 py-3 text-sm text-foreground", tokens.surface.mutedCard)}>
                <input
                  type="checkbox"
                  className={checkboxClass}
                  checked={gateForm.consentPrivacyPractices}
                  onChange={(event) =>
                    onSetGateForm((current) =>
                      current
                        ? { ...current, consentPrivacyPractices: event.target.checked }
                        : current,
                    )
                  }
                />
                <span>{t.lead_privacy_practices_accepted}</span>
              </label>
            </div>

            <div className="flex justify-end">
              <Button type="submit" disabled={gateBusy} data-testid="lead-gate-save">
                {gateBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {t.lead_save_gate_data}
              </Button>
            </div>
          </fieldset>
        </form>
      ) : (
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard label={t.patients_email} value={gateForm.email || t.common_not_set} />
          <LeadDetailCard label={t.field_phone} value={gateForm.phone || t.common_not_set} />
          <LeadDetailCard
            label={tx("Страна проживания", "Wohnsitzland")}
            value={countryNameForDisplay(gateForm.country, lang) || t.common_not_set}
          />
          <LeadDetailCard
            label={t.lead_primary_language}
            value={leadLanguageLabel(gateForm.primaryLanguage, t)}
          />
          <LeadDetailCard
            label={t.field_birth_date}
            value={formatDate(gateForm.dateOfBirth, locale, t.common_not_set)}
          />
          <LeadDetailCard
            label={t.lead_legal_sex}
            value={legalSexLabel(gateForm.legalSex, t)}
          />
          <LeadDetailCard
            label={t.lead_compliance_status}
            value={complianceStatusLabel(gateForm.complianceStatus, t)}
          />
          <LeadDetailCard
            label={tx("Внутренний комментарий (клиент не видит)", "Interner Kommentar (für den Kunden nicht sichtbar)")}
            value={gateForm.internalNote || t.common_not_set}
          />
          <LeadDetailCard
            label={t.lead_healthcare_consent_available}
            value={yesNo(gateForm.consentHealthcare || leadConsentGiven(detail, "healthcare_consent"), t)}
          />
          <LeadDetailCard
            label={t.lead_privacy_practices_accepted}
            value={yesNo(gateForm.consentPrivacyPractices || leadConsentGiven(detail, "privacy_consent"), t)}
          />
        </div>
      )}
    </section>
  );
});

const LeadFailedResolutionCard = memo(function LeadFailedResolutionCard({
  detail,
  failedLeadForm,
  failedLeadBusy,
  failedReasonError,
  failedDeleteConfirmOpen,
  canEdit,
  userRole,
  locale,
  t,
  tx,
  onSetFailedLeadForm,
  onSetFailedReasonError,
  onResolveFailedLead,
  onSubmitFailedLeadResolution,
  onSetFailedDeleteConfirmOpen,
}: {
  detail: LeadDetail;
  failedLeadForm: FailedLeadForm;
  failedLeadBusy: boolean;
  failedReasonError: string;
  failedDeleteConfirmOpen: boolean;
  canEdit: boolean;
  userRole?: string | null;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onSetFailedLeadForm: (value: SetStateAction<FailedLeadForm>) => void;
  onSetFailedReasonError: (value: string) => void;
  onResolveFailedLead: (event: FormEvent<HTMLFormElement>) => void;
  onSubmitFailedLeadResolution: () => void;
  onSetFailedDeleteConfirmOpen: (open: boolean) => void;
}) {
  const { failedOutcomeLabel, formatDate, leadStageLabel } = useLeadLabels();
  const storedFailureReasonLabel = leadFailureReasonLabel(detail.failed_outcome.reason, tx);

  return (
    <section className={leadDetailCardClass("p-4")}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <LeadSectionTitle>
            {detail.failed_outcome.status !== "none"
              ? tx("Лид закрыт", "Lead geschlossen")
              : t.lead_failed_resolution_title}
          </LeadSectionTitle>
        </div>
        {detail.failed_outcome.status !== "none" ? (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full",
              detail.failed_outcome.status === "delete_anonymized"
                ? "border-rose-200 bg-rose-50 text-rose-700"
                : "border-slate-200 bg-slate-100 text-slate-700",
            )}
          >
            {failedOutcomeLabel(detail.failed_outcome.status, t)}
          </Badge>
        ) : null}
      </div>

      {detail.failed_outcome.status !== "none" ? (
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard
            label={t.lead_resolution}
            value={failedOutcomeLabel(detail.failed_outcome.status, t)}
          />
          <LeadDetailCard
            label={t.lead_processed_at}
            value={formatDate(detail.failed_outcome.processed_at, locale, t.common_not_set)}
          />
          <LeadDetailCard
            label={t.lead_failed_from}
            value={leadStageLabel(detail.failed_outcome.from_status, t)}
          />
          <LeadDetailCard
            label={t.lead_failure_reason}
            value={storedFailureReasonLabel ?? t.common_not_set}
          />
        </div>
      ) : null}

      {detail.failed_outcome.status === "none" &&
      !canEdit &&
      storedFailureReasonLabel ? (
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard
            label={t.lead_failure_reason}
            value={storedFailureReasonLabel}
          />
        </div>
      ) : null}

      {detail.failed_outcome.status === "none" && canEdit ? (
        <form className="mt-4 space-y-4" onSubmit={onResolveFailedLead} noValidate>
          <div className="grid gap-4 md:grid-cols-2">
            <LeadField label={t.lead_resolution} htmlFor="lead-failed-resolution">
              <NativeComboboxSelect
                id="lead-failed-resolution"
                value={failedLeadForm.resolution}
                onChange={(event) =>
                  onSetFailedLeadForm((current) => ({
                    ...current,
                    resolution: event.target.value === "delete" ? "delete" : "archive",
                  }))
                }
                className={shellSelectClassName}
              >
                <option value="archive">{t.lead_archive}</option>
                {userRole === "patient_manager" || userRole === "ceo" ? (
                  <option value="delete">{t.lead_delete_and_anonymize}</option>
                ) : null}
              </NativeComboboxSelect>
            </LeadField>
            <LeadField label={t.lead_failure_reason} htmlFor="lead-failed-reason">
              <NativeComboboxSelect
                id="lead-failed-reason"
                value={failedLeadForm.reason}
                required
                aria-invalid={Boolean(failedReasonError) && !failedLeadForm.reason}
                onChange={(event) => {
                  const reason = event.target.value;
                  onSetFailedReasonError("");
                  onSetFailedLeadForm((current) => ({ ...current, reason }));
                }}
                className={shellSelectClassName}
              >
                <option value="">{tx("Выберите причину", "Grund auswählen")}</option>
                {LEAD_FAILURE_REASONS.map((reason) => (
                  <option key={reason.code} value={reason.code}>
                    {tx(reason.ru, reason.de)}
                  </option>
                ))}
                <option value={LEAD_FAILURE_REASON_OTHER}>
                  {leadFailureReasonOtherLabel(tx)}
                </option>
              </NativeComboboxSelect>
            </LeadField>
          </div>

          {failedLeadForm.reason === LEAD_FAILURE_REASON_OTHER ? (
            <LeadField
              label={tx("Опишите причину", "Grund beschreiben")}
              htmlFor="lead-failed-reason-text"
            >
              <Input
                id="lead-failed-reason-text"
                className={shellInputClassName}
                value={failedLeadForm.reasonText}
                maxLength={LEAD_FAILURE_REASON_MAX_LENGTH}
                required
                aria-invalid={Boolean(failedReasonError)}
                onChange={(event) => {
                  const reasonText = event.target.value;
                  onSetFailedReasonError("");
                  onSetFailedLeadForm((current) => ({ ...current, reasonText }));
                }}
              />
            </LeadField>
          ) : null}
          {failedReasonError ? (
            <p role="alert" className="text-xs text-destructive" data-testid="lead-failed-reason-error">
              {failedReasonError}
            </p>
          ) : null}

          <LeadField label={t.lead_internal_note} htmlFor="lead-failed-note">
            <textarea
              id="lead-failed-note"
              value={failedLeadForm.note}
              onChange={(event) =>
                onSetFailedLeadForm((current) => ({
                  ...current,
                  note: event.target.value,
                }))
              }
              className={cn(shellTextareaClass, "min-h-[96px]")}
              rows={4}
            />
          </LeadField>

          {failedLeadForm.resolution === "delete" ? (
            <LeadBanner tone="warning">{t.lead_delete_warning}</LeadBanner>
          ) : null}

          <div className="flex justify-end">
            <Button type="submit" variant="outline" disabled={failedLeadBusy}>
              {failedLeadBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {t.lead_save_failed_resolution}
            </Button>
          </div>
        </form>
      ) : null}

      <LeadConfirmDialog
        open={failedDeleteConfirmOpen}
        testId="lead-delete-anonymize-dialog"
        title={tx("Удалить и анонимизировать лид?", "Lead löschen und anonymisieren?")}
        description={tx(
          "Данные лида и вложения будут удалены безвозвратно.",
          "Die Daten des Leads und die Anhänge werden endgültig gelöscht.",
        )}
        confirmLabel={tx("Удалить безвозвратно", "Endgültig löschen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        busy={failedLeadBusy}
        onConfirm={onSubmitFailedLeadResolution}
        onCancel={() => onSetFailedDeleteConfirmOpen(false)}
      />
    </section>
  );
});

export const LeadQualificationTabSection = memo(function LeadQualificationTabSection({
  detail,
  detailMedicalHidden,
  gateForm,
  gateEditable,
  gateBusy,
  gateErrors,
  gateBirthDateEntryError,
  gateSaveError,
  failedLeadForm,
  failedLeadBusy,
  failedReasonError,
  failedDeleteConfirmOpen,
  permissions,
  userRole,
  lang,
  locale,
  t,
  tx,
  onSetGateForm,
  onSetGateErrors,
  onSetGateBirthDateEntryError,
  onSaveGateForm,
  onSetFailedLeadForm,
  onSetFailedReasonError,
  onResolveFailedLead,
  onSubmitFailedLeadResolution,
  onSetFailedDeleteConfirmOpen,
}: {
  detail: LeadDetail;
  detailMedicalHidden: boolean;
  gateForm: LeadGateForm | null;
  gateEditable: boolean;
  gateBusy: boolean;
  gateErrors: LeadGateErrors;
  gateBirthDateEntryError: string | null;
  gateSaveError: string;
  failedLeadForm: FailedLeadForm;
  failedLeadBusy: boolean;
  failedReasonError: string;
  failedDeleteConfirmOpen: boolean;
  permissions: LeadPermissions;
  userRole?: string | null;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onSetGateForm: (value: SetStateAction<LeadGateForm | null>) => void;
  onSetGateErrors: (value: SetStateAction<LeadGateErrors>) => void;
  onSetGateBirthDateEntryError: (value: string | null) => void;
  onSaveGateForm: (event: FormEvent<HTMLFormElement>) => void;
  onSetFailedLeadForm: (value: SetStateAction<FailedLeadForm>) => void;
  onSetFailedReasonError: (value: string) => void;
  onResolveFailedLead: (event: FormEvent<HTMLFormElement>) => void;
  onSubmitFailedLeadResolution: () => void;
  onSetFailedDeleteConfirmOpen: (open: boolean) => void;
}) {
  return (
    <>
      {gateForm && detail.failed_outcome.status === "none" ? (
        <LeadGateFormCard
          detail={detail}
          detailMedicalHidden={detailMedicalHidden}
          gateForm={gateForm}
          gateEditable={gateEditable}
          gateBusy={gateBusy}
          gateErrors={gateErrors}
          gateBirthDateEntryError={gateBirthDateEntryError}
          gateSaveError={gateSaveError}
          canEdit={permissions.canEdit}
          lang={lang}
          locale={locale}
          t={t}
          tx={tx}
          onSetGateForm={onSetGateForm}
          onSetGateErrors={onSetGateErrors}
          onSetGateBirthDateEntryError={onSetGateBirthDateEntryError}
          onSaveGateForm={onSaveGateForm}
        />
      ) : null}

      {detail.converted_patient_id ? null : (
        <LeadFailedResolutionCard
          detail={detail}
          failedLeadForm={failedLeadForm}
          failedLeadBusy={failedLeadBusy}
          failedReasonError={failedReasonError}
          failedDeleteConfirmOpen={failedDeleteConfirmOpen}
          canEdit={permissions.canEdit}
          userRole={userRole}
          locale={locale}
          t={t}
          tx={tx}
          onSetFailedLeadForm={onSetFailedLeadForm}
          onSetFailedReasonError={onSetFailedReasonError}
          onResolveFailedLead={onResolveFailedLead}
          onSubmitFailedLeadResolution={onSubmitFailedLeadResolution}
          onSetFailedDeleteConfirmOpen={onSetFailedDeleteConfirmOpen}
        />
      )}
    </>
  );
});
