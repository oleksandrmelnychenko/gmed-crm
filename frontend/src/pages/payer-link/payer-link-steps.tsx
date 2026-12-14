import { useState } from "react";

import { CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { checkboxClass, tokens } from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey, formatAppDateTime } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { LEAD_CABINET_LANGS } from "@/pages/patient-lead/lead-cabinet-lang-helpers";

import type { PayerDocument, PayerQuestionnaire } from "./payer-link-api";
import {
  ChoiceInput,
  CountryInput,
  DateInput,
  Field,
  SubHeading,
  TextArea,
  TextInput,
  fieldId,
  type StepContext,
  type UploadControl,
} from "./payer-link-fields";
import {
  CONTACT_CHANNELS,
  ID_DOCUMENT_TYPES,
  LEGAL_DETAILS,
  LEGAL_QUESTIONS,
  SALUTATIONS,
  isOrganisation,
  vatIdLooksUnusual,
  withContactChannel,
  withLegalAnswer,
} from "./payer-link-model";
import { DocumentList, RequiredMark, UploadBlock, YesNoSelect } from "./payer-link-parts";
import { PayerIdentityRecognition } from "./payer-link-recognition";
import type { PayerLinkText } from "./payer-link-text";

export type { AnswersForm, StepContext, UploadControl } from "./payer-link-fields";
export { FundsStep, OwnersStep, PaymentStep } from "./payer-link-steps-funds";

const LANGUAGE_NAMES = Object.fromEntries(LEAD_CABINET_LANGS.map((option) => [option.value, option.name])) as Record<string, string>;
const LANGUAGE_VALUES = LEAD_CABINET_LANGS.map((option) => option.value);

export function PrivacyStep({
  questionnaire,
  text,
  lang,
  busy,
  error,
  onConsent,
}: {
  questionnaire: PayerQuestionnaire;
  text: PayerLinkText;
  lang: string;
  busy: boolean;
  error: string | null;
  onConsent: (channels: string[]) => Promise<boolean>;
}) {
  const acknowledgedAt = questionnaire.privacy?.acknowledged_at ?? null;
  const [channels, setChannels] = useState<string[]>(() => [...(questionnaire.privacy?.contact_channels ?? [])]);
  const [checked, setChecked] = useState(false);
  const acknowledged = Boolean(acknowledgedAt);
  const handlePrivacyAckChange = async (next: boolean) => {
    setChecked(next);
    if (!next) return;
    const recorded = await onConsent(channels).catch(() => false);
    if (!recorded) setChecked(false);
  };

  return (
    <div className="space-y-5" data-testid="payer-link-step-privacy">
      <div className="space-y-2 text-sm leading-6 text-foreground" data-testid="payer-link-privacy-notice">
        {text.privacyNotice(questionnaire.patient_name, questionnaire.payer_type !== "person").map((paragraph) => (
          <p key={paragraph}>{paragraph}</p>
        ))}
        <a href={`/legal?notice=form&lang=${lang}#privacy`} target="_blank" rel="noreferrer" className="inline-flex min-h-11 items-center text-sm text-[var(--brand)] underline lg:min-h-0 pointer-coarse:min-h-11">
          {text.privacyLink}
        </a>
      </div>

      <div role="group" aria-labelledby="payer-link-contact-label" data-testid="payer-link-contact-channels">
        <p id="payer-link-contact-label" className={tokens.text.label}>
          {text.contactQuestion}
        </p>
        <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1.5 sm:gap-x-5 sm:gap-y-2">
          {CONTACT_CHANNELS.map((channel) => (
            <label key={channel} className="inline-flex min-h-11 cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-sm hover:bg-muted/40 lg:min-h-0 lg:px-0 lg:py-0 pointer-coarse:min-h-11 pointer-coarse:px-2 pointer-coarse:py-1.5">
              <input
                type="checkbox"
                aria-label={text.contactChannels[channel]}
                className={checkboxClass}
                checked={channels.includes(channel)}
                disabled={busy}
                onChange={(event) => {
                  const next = withContactChannel(channels, channel, event.target.checked);
                  setChannels(next);
                  if (acknowledged) void onConsent(next);
                }}
              />
              {text.contactChannels[channel]}
            </label>
          ))}
        </div>
      </div>

      <div className="rounded-lg border border-border bg-muted/10 px-3 py-3" data-testid="payer-link-privacy-ack">
        <label className="flex min-h-11 cursor-pointer items-start gap-3 text-sm lg:min-h-0 pointer-coarse:min-h-11">
          <input
            type="checkbox"
            aria-label={text.privacyAck}
            className={cn(checkboxClass, "mt-0.5")}
            checked={acknowledged || checked}
            disabled={acknowledged || busy}
            onChange={(event) => {
              void handlePrivacyAckChange(event.target.checked);
            }}
          />
          <span className="space-y-1">
            <span className="block leading-snug">
              {text.privacyAck}
              <RequiredMark />
            </span>
            {acknowledgedAt ? (
              <span className="block text-xs text-muted-foreground">{text.privacyAckedAt(formatAppDateTime(acknowledgedAt))}</span>
            ) : null}
          </span>
        </label>
      </div>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  );
}

export function DetailsStep({ context, email }: { context: StepContext; email: string | null }) {
  const { form, text, lang } = context;
  const organisation = isOrganisation(context.payerType);
  const emailRow = (
    <div className="min-w-0 space-y-1.5">
      <p className={tokens.text.label}>{text.fields.email}</p>
      <p className="flex min-h-9 flex-wrap items-center gap-2 text-sm" data-testid="payer-link-email">
        <span className="min-w-0 break-all">{email ?? "—"}</span>
        <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200">
          {text.emailConfirmed}
        </span>
      </p>
    </div>
  );
  const languageSelect = (
    <Field context={context} field="language">
      <ChoiceInput context={context} field="language" options={LANGUAGE_VALUES} labels={LANGUAGE_NAMES} />
    </Field>
  );

  if (organisation) {
    return (
      <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3" data-testid="payer-link-step-details">
        <Field context={context} field="organisation_name" className={context.organisationExtras ? "sm:col-span-2" : "sm:col-span-2 lg:col-span-3"}>
          <TextInput context={context} field="organisation_name" maxLength={200} autoComplete="organization" />
        </Field>
        {context.organisationExtras ? (
          <Field context={context} field="legal_form">
            <TextInput context={context} field="legal_form" maxLength={100} />
          </Field>
        ) : null}
        <SubHeading>{text.seat}</SubHeading>
        <Field context={context} field="address_supplement" className="sm:col-span-2 lg:col-span-3">
          <TextInput context={context} field="address_supplement" maxLength={200} />
        </Field>
        <Field context={context} field="street" className="sm:col-span-2 lg:col-span-3">
          <TextInput context={context} field="street" maxLength={200} />
        </Field>
        <Field context={context} field="zip">
          <TextInput context={context} field="zip" maxLength={20} />
        </Field>
        <Field context={context} field="city">
          <TextInput context={context} field="city" maxLength={200} />
        </Field>
        <Field context={context} field="country">
          <CountryInput context={context} field="country" />
        </Field>
        <div className="hidden sm:block" />
        <Field context={context} field="register_court">
          <TextInput context={context} field="register_court" maxLength={200} />
        </Field>
        <Field context={context} field="register_number">
          <TextInput context={context} field="register_number" maxLength={60} />
        </Field>
        {context.organisationExtras ? (
          <Field context={context} field="vat_id">
            <TextInput context={context} field="vat_id" maxLength={20} />
            {vatIdLooksUnusual(form.draft.vat_id) ? (
              <p className="text-xs leading-5 text-amber-800 dark:text-amber-200" data-testid="payer-link-vat-id-hint">
                {text.vatIdHint}
              </p>
            ) : null}
          </Field>
        ) : null}
        <SubHeading>{text.representative}</SubHeading>
        <Field context={context} field="representative_first_name">
          <TextInput context={context} field="representative_first_name" maxLength={100} />
        </Field>
        <Field context={context} field="representative_last_name">
          <TextInput context={context} field="representative_last_name" maxLength={100} />
        </Field>
        <Field context={context} field="representative_role">
          <TextInput context={context} field="representative_role" maxLength={100} />
        </Field>
        <Field context={context} field="representative_citizenships" className="sm:col-span-2 lg:col-span-3">
          <CitizenshipMultiSelect
            id={fieldId("representative_citizenships")}
            value={form.draft.representative_citizenships}
            lang={lang}
            placeholder={text.citizenshipsPlaceholder}
            invalid={Boolean(form.errorFor("representative_citizenships"))}
            onChange={(next) => form.set("representative_citizenships", next)}
          />
        </Field>
        <Field context={context} field="phone">
          <TextInput context={context} field="phone" maxLength={200} type="tel" autoComplete="tel" />
        </Field>
        {languageSelect}
      </div>
    );
  }

  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3" data-testid="payer-link-step-details">
      <Field context={context} field="salutation">
        <ChoiceInput context={context} field="salutation" options={SALUTATIONS} labels={text.salutations} />
      </Field>
      <div className="hidden sm:block" />
      <Field context={context} field="first_name">
        <TextInput context={context} field="first_name" maxLength={100} autoComplete="given-name" />
      </Field>
      <Field context={context} field="last_name">
        <TextInput context={context} field="last_name" maxLength={100} autoComplete="family-name" />
      </Field>
      <Field context={context} field="former_names" className="sm:col-span-2 lg:col-span-3">
        <TextInput context={context} field="former_names" maxLength={200} />
      </Field>
      <Field context={context} field="date_of_birth">
        <DateInput context={context} field="date_of_birth" max={appDateKey()} />
      </Field>
      <Field context={context} field="birth_place">
        <TextInput context={context} field="birth_place" maxLength={200} />
      </Field>
      <Field context={context} field="birth_country">
        <CountryInput context={context} field="birth_country" />
      </Field>
      <Field context={context} field="citizenships">
        <CitizenshipMultiSelect
          id={fieldId("citizenships")}
          value={form.draft.citizenships}
          lang={lang}
          placeholder={text.citizenshipsPlaceholder}
          invalid={Boolean(form.errorFor("citizenships"))}
          onChange={(next) => form.set("citizenships", next)}
        />
      </Field>
      <Field context={context} field="address_supplement" className="sm:col-span-2 lg:col-span-3">
        <TextInput context={context} field="address_supplement" maxLength={200} autoComplete="address-line2" />
      </Field>
      <Field context={context} field="street" className="sm:col-span-2 lg:col-span-3">
        <TextInput context={context} field="street" maxLength={200} autoComplete="street-address" />
      </Field>
      <Field context={context} field="zip">
        <TextInput context={context} field="zip" maxLength={20} autoComplete="postal-code" />
      </Field>
      <Field context={context} field="city">
        <TextInput context={context} field="city" maxLength={200} autoComplete="address-level2" />
      </Field>
      <Field context={context} field="country">
        <CountryInput context={context} field="country" />
      </Field>
      <Field context={context} field="habitual_residence_country">
        <CountryInput context={context} field="habitual_residence_country" />
      </Field>
      {emailRow}
      <Field context={context} field="phone">
        <TextInput context={context} field="phone" maxLength={200} type="tel" autoComplete="tel" />
      </Field>
      {languageSelect}
    </div>
  );
}

export function IdentityStep({
  context,
  uploads,
  extractUploads,
  extractDocuments = [],
  extractOnFile = false,
}: {
  context: StepContext;
  uploads: UploadControl;
  extractUploads?: UploadControl;
  extractDocuments?: readonly PayerDocument[];
  extractOnFile?: boolean;
}) {
  const { text } = context;
  const organisation = isOrganisation(context.payerType);
  return (
    <div className="space-y-5" data-testid="payer-link-step-identity">
      {organisation && extractOnFile ? (
        <p className="text-sm leading-6 text-muted-foreground" data-testid="payer-link-identity-intro">
          {text.identityExtractOnFile}
        </p>
      ) : null}
      {organisation && extractUploads && (!extractOnFile || extractDocuments.length > 0) ? (
        <UploadBlock
          id="payer-link-register-extract"
          label={text.identityExtractUpload}
          required={false}
          buttonLabel={text.identityExtractUploadButton}
          documents={extractDocuments}
          busy={extractUploads.busy}
          errors={extractUploads.errors}
          disabled={false}
          text={text}
          testId="payer-link-register-extract-upload"
          onFiles={extractUploads.upload}
          onRemove={extractUploads.remove}
        />
      ) : organisation && extractDocuments.length > 0 ? (
        <div className="space-y-2" data-testid="payer-link-register-extract-files">
          <p className={tokens.text.label}>{text.identityExtractLabel}</p>
          <DocumentList documents={extractDocuments} text={text} emptyText="" />
        </div>
      ) : null}
      {context.documentData ? <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
        <Field context={context} field="id_document_type">
          <ChoiceInput context={context} field="id_document_type" options={ID_DOCUMENT_TYPES} labels={text.idDocumentTypes} />
        </Field>
        <Field context={context} field="id_document_number">
          <TextInput context={context} field="id_document_number" maxLength={60} />
        </Field>
        <Field context={context} field="id_issuing_authority">
          <TextInput context={context} field="id_issuing_authority" maxLength={200} />
        </Field>
        <Field context={context} field="id_issuing_country">
          <CountryInput context={context} field="id_issuing_country" />
        </Field>
        <Field context={context} field="id_issued_on">
          <DateInput context={context} field="id_issued_on" max={appDateKey()} />
        </Field>
        <Field context={context} field="id_valid_until">
          <DateInput context={context} field="id_valid_until" />
        </Field>
      </div> : null}
      <UploadBlock
        id="payer-link-identity-files"
        label={text.identityFiles}
        required={!extractOnFile}
        hint={text.uploadHint}
        buttonLabel={text.identityUploadButton}
        documents={uploads.documents}
        busy={uploads.busy}
        errors={uploads.errors}
        disabled={false}
        text={text}
        testId="payer-link-identity-upload"
        onFiles={uploads.upload}
        onRemove={uploads.remove}
      />
      {context.documentData ? <PayerIdentityRecognition context={context} uploads={uploads} /> : null}
    </div>
  );
}

export function DeclarationsStep({ context }: { context: StepContext }) {
  const { form, text } = context;
  return (
    <div className="space-y-5" data-testid="payer-link-step-declarations">
      {isOrganisation(context.payerType) ? (
        <p className="text-sm leading-6 text-muted-foreground">{text.declarationsIntroOrganisation}</p>
      ) : null}
      {LEGAL_QUESTIONS.map((question) => {
        const details = LEGAL_DETAILS[question];
        return (
          <div key={question} className="space-y-3" data-testid={`payer-link-legal-${question}`}>
            <Field context={context} field={question} question>
              <YesNoSelect
                id={fieldId(question)}
                className="sm:max-w-[calc(50%-0.5rem)]"
                value={form.draft[question]}
                text={text}
                invalid={Boolean(form.errorFor(question))}
                onChange={(answer) => form.update((draft) => withLegalAnswer(draft, question, answer))}
              />
            </Field>
            {form.draft[question] === "yes" ? (
              <Field context={context} field={details}>
                <TextArea context={context} field={details} />
              </Field>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}
