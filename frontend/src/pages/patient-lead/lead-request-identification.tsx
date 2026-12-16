import { createContext, memo, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "./lead-request-autosave";
import { LoaderCircle, Scale, ScanFace, Upload } from "lucide-react";

import { Button } from "@/components/ui/button";
import { CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";

import { dateRangeMessage, useDateRefusal } from "./lead-request-date-refusal";
import {
  INQUIRY_CONSENT,
  saveLeadIdentification,
  uploadLeadIdentityDocument,
  withdrawLeadDocument,
  type LeadRequest,
} from "./lead-request-api";
import {
  CONTACT_CHANNELS,
  LEGAL_QUESTIONS,
  LEAD_UPLOAD_ACCEPT,
  MAX_UPLOAD_BYTES,
  consentGiven,
  identityDocumentsInStep,
  isReusedIdentityDocument,
  uploadLimitReached,
  draftFromIdentification,
  identificationPatch,
  identificationValue,
  stillRejectedIdentification,
  withContactChannel,
  withIdentificationField,
  withLegalAnswer,
  withRejectedIdentification,
  type IdentificationDraft,
  type IdentificationField,
  type IdentificationTextField,
  type RejectedIdentification,
  type SaveState,
} from "./lead-request-model";
import {
  CabinetSection as Section,
  ConsentNeededNote,
  ConsentNoteAboveContext,
  IdentityDocumentReusedNotice,
  IdentityDocumentStatusChip,
  LabeledField,
  RequiredMark,
  UploadedFileList,
  YesNoSelect,
  errorBody,
  errorMessage,
  useAutosave,
  runDraftSave,
  type RequestQueue,
} from "./lead-request-parts";
import { identificationFieldLabel, type LeadRequestText } from "./lead-request-text";
import { useServerDraftSync } from "./lead-request-server-sync";

export type IdentificationForm = {
  draft: IdentificationDraft;
  set: <Field extends IdentificationField>(field: Field, value: IdentificationDraft[Field]) => void;
  update: (change: (draft: IdentificationDraft) => IdentificationDraft) => void;
  errorFor: (field: IdentificationField) => string | undefined;
};

type RefusedValues = { values: RejectedIdentification; codes: Partial<Record<IdentificationField, string>> };

export function useIdentificationForm({
  request,
  text,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}): IdentificationForm {
  const incoming = useMemo(() => draftFromIdentification(request.identification), [request.identification]);
  const [draft, setDraft] = useState<IdentificationDraft>(incoming);
  const savedRef = useRef<IdentificationDraft>(draft);
  const queuedDraftRef = useRef<IdentificationDraft>(draft);
  const refusedRef = useRef<RefusedValues>({ values: {}, codes: {} });
  const failedRef = useRef(false);
  const [refused, setRefused] = useState<RefusedValues>(() => ({ values: {}, codes: {} }));

  const save = useCallback(
    (snapshot: IdentificationDraft) => {
      const fields = queuedDraftFields(
        identificationPatch(savedRef.current, snapshot),
        identificationPatch(queuedDraftRef.current, snapshot),
      );
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        let saved = false;
        let failed = false;
        let rejected = stillRejectedIdentification(refusedRef.current.values, snapshot);
        const codes = { ...refusedRef.current.codes };
        while (true) {
          const patch = scopedDraftPatch(identificationPatch(savedRef.current, snapshot, rejected), fields);
          if (Object.keys(patch).length === 0) break;
          onSaveState("saving");
          try {
            const baseline = savedRef.current;
            const next = await saveLeadIdentification(request.lead_id, patch);
            const fresh = draftFromIdentification(next.identification);
            savedRef.current = fresh;
            queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
            setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
            saved = true;
            onChange(next);
            break;
          } catch (cause) {
            const body = errorBody(cause);
            const field = typeof body?.field === "string" ? body.field : "";
            const next = field in patch ? withRejectedIdentification(rejected, field, snapshot) : null;
            if (!next) {
              failed = true;
              break;
            }
            rejected = next;
            codes[field as IdentificationField] = typeof body?.code === "string" ? body.code : "";
          }
        }
        refusedRef.current = { values: rejected, codes };
        setRefused(refusedRef.current);
        const wasFailed = failedRef.current;
        failedRef.current = failed || Object.keys(rejected).length > 0;
        if (failedRef.current) onSaveState("error");
        else if (saved || wasFailed) onSaveState("saved");
        return !failedRef.current;
      });
    },
    [enqueue, onChange, onSaveState, request.lead_id],
  );

  useAutosave(draft, save);
  useServerDraftSync({
    incoming,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: (field) => `lead-request-${field}`,
  });

  return {
    draft,
    set: (field, value) => setDraft((current) => withIdentificationField(current, field, value)),
    update: (change) => setDraft(change),
    errorFor: (field) => {
      const value = refused.values[field];
      if (value === undefined || value !== identificationValue(field, draft)) return undefined;
      if (refused.codes[field] === "id_document_expired") return text.idDocumentExpired;
      if (refused.codes[field] === "health_consent_required") return text.healthConsentRequired;
      const code = refused.codes[field];
      return (code ? text.idDocumentRules[code] : undefined) ?? text.invalidField;
    },
  };
}

function controlProps(form: IdentificationForm, field: IdentificationField) {
  const invalid = Boolean(form.errorFor(field));
  return {
    id: `lead-request-${field}`,
    "aria-invalid": invalid || undefined,
    "aria-describedby": invalid ? `lead-request-${field}-error` : undefined,
  };
}

export const IdentificationSubjectContext = createContext<string | null>(null);

export function IdentificationFormField({
  form,
  field,
  text,
  guardian: guardianProp,
  required: requiredProp,
  question: questionProp,
  className,
  error,
  children,
}: {
  form: IdentificationForm;
  field: IdentificationField;
  text: LeadRequestText;
  guardian?: boolean;
  required?: boolean;
  question?: boolean;
  className?: string;
  error?: string;
  children: ReactNode;
}) {
  const guardian = guardianProp ?? false;
  const required = requiredProp ?? false;
  const question = questionProp ?? false;
  const subject = useContext(IdentificationSubjectContext);
  const named = guardian && subject ? (text.identificationFieldsOther(subject) as Partial<Record<IdentificationField, string>>)[field] : undefined;
  return (
    <LabeledField
      id={`lead-request-${field}`}
      label={named ?? identificationFieldLabel(text, field, guardian)}
      error={error ?? form.errorFor(field)}
      required={required}
      question={question}
      className={className}
    >
      {children}
    </LabeledField>
  );
}

export function IdentificationTextInput({
  form,
  field,
  maxLength,
  autoComplete: autoCompleteProp,
}: {
  form: IdentificationForm;
  field: IdentificationTextField;
  maxLength: number;
  autoComplete?: string;
}) {
  const autoComplete = autoCompleteProp ?? "off";
  return (
    <Input
      {...controlProps(form, field)}
      className={inputClass}
      autoComplete={autoComplete}
      maxLength={maxLength}
      value={form.draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    />
  );
}

export function IdentificationTextArea({
  form,
  field,
  maxLength: maxLengthProp,
  rows: rowsProp,
  disabled: disabledProp,
}: {
  form: IdentificationForm;
  field: IdentificationTextField;
  maxLength?: number;
  rows?: number;
  disabled?: boolean;
}) {
  const maxLength = maxLengthProp ?? 2000;
  const rows = rowsProp ?? 3;
  const disabled = disabledProp ?? false;
  return (
    <textarea
      {...controlProps(form, field)}
      className={cn(textareaClass, "text-base md:text-sm")}
      rows={rows}
      maxLength={maxLength}
      disabled={disabled}
      autoComplete="off"
      value={form.draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    />
  );
}

export function IdentificationChoiceSelect({
  form,
  field,
  options,
  text,
}: {
  form: IdentificationForm;
  field: IdentificationTextField;
  options: Record<string, string>;
  text: LeadRequestText;
}) {
  return (
    <NativeComboboxSelect
      {...controlProps(form, field)}
      className={selectClass}
      value={form.draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    >
      <option value="">{text.choose}</option>
      {Object.entries(options).map(([value, label]) => (
        <option key={value} value={value}>
          {label}
        </option>
      ))}
    </NativeComboboxSelect>
  );
}

export function IdentificationCountrySelect({
  form,
  field,
  text,
  lang,
  guardian: guardianProp,
}: {
  form: IdentificationForm;
  field: "birth_country" | "habitual_residence_country" | "pep_country" | "id_issuing_country";
  text: LeadRequestText;
  lang: string;
  guardian?: boolean;
}) {
  const guardian = guardianProp ?? false;
  return (
    <CountrySelect
      value={form.draft[field] || null}
      lang={lang}
      className={selectClass}
      aria-label={identificationFieldLabel(text, field, guardian)}
      onChange={(code) => form.set(field, code ?? "")}
    />
  );
}

const EMPTY_DATE_BOUNDS: { min?: string; max?: string } = {};

export function IdentityDocumentDataFields({
  form,
  text,
  lang,
}: {
  form: IdentificationForm;
  text: LeadRequestText;
  lang: string;
}) {
  const pickerLang = lang === "de" || lang === "ru" || lang === "uk" || lang === "en" ? lang : undefined;
  const today = appDateKey();
  const issuedBounds = useMemo(() => ({ min: "1900-01-01", max: today }), [today]);
  const issuedRefusal = useDateRefusal(lang, form.draft.id_issued_on, issuedBounds);
  const validUntilRefusal = useDateRefusal(lang, form.draft.id_valid_until);
  const refusals = {
    id_issued_on: issuedRefusal,
    id_valid_until: validUntilRefusal,
  };
  const dateInput = (field: "id_issued_on" | "id_valid_until", bounds: { min?: string; max?: string }) => refusals[field].wrap(
    <Input
      key={`${field}-${lang}`}
      {...controlProps(form, field)}
      className={inputClass}
      type="date"
      pickerLang={pickerLang}
      {...bounds}
      onPickerValidation={refusals[field].onPickerValidation}
      value={form.draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    />,
  );
  const dateError = (field: "id_issued_on" | "id_valid_until") => refusals[field].message
    ?? (field === "id_issued_on" && form.errorFor(field) ? dateRangeMessage(lang, form.draft.id_issued_on, issuedBounds) : undefined);
  return (
    <div className="space-y-3" data-testid="lead-request-identity-data">
      <div className="grid gap-3 sm:grid-cols-2">
        <IdentificationFormField form={form} field="id_document_type" text={text}>
          <IdentificationChoiceSelect form={form} field="id_document_type" options={text.idDocumentTypeOptions} text={text} />
        </IdentificationFormField>
        <IdentificationFormField form={form} field="id_document_number" text={text}>
          <IdentificationTextInput form={form} field="id_document_number" maxLength={60} />
        </IdentificationFormField>
        <IdentificationFormField form={form} field="id_issuing_authority" text={text}>
          <IdentificationTextInput form={form} field="id_issuing_authority" maxLength={200} />
        </IdentificationFormField>
        <IdentificationFormField form={form} field="id_issuing_country" text={text}>
          <IdentificationCountrySelect form={form} field="id_issuing_country" text={text} lang={lang} />
        </IdentificationFormField>
        <IdentificationFormField form={form} field="id_issued_on" text={text} error={dateError("id_issued_on")}>
          {dateInput("id_issued_on", issuedBounds)}
        </IdentificationFormField>
        <IdentificationFormField form={form} field="id_valid_until" text={text} error={dateError("id_valid_until")}>
          {dateInput("id_valid_until", EMPTY_DATE_BOUNDS)}
        </IdentificationFormField>
      </div>
    </div>
  );
}

export function ContactChannelsField({ form, text }: { form: IdentificationForm; text: LeadRequestText }) {
  return (
    <div role="group" aria-labelledby="lead-request-contact_channels-label" data-testid="lead-request-contact-channels">
      <p id="lead-request-contact_channels-label" className="font-mono text-xs font-medium leading-5 text-foreground/75">
        {text.identificationFields.contact_channels}
      </p>
      <div className="mt-2 grid gap-2 sm:flex sm:flex-wrap sm:gap-x-5 sm:gap-y-2">
        {CONTACT_CHANNELS.map((channel) => (
          <label
            key={channel}
            className="flex min-h-11 cursor-pointer items-center gap-2.5 rounded-lg border border-border/60 bg-muted/20 px-3 py-2 text-sm transition-colors hover:bg-muted/35 sm:inline-flex sm:min-h-0 sm:border-transparent sm:bg-transparent sm:p-0 sm:hover:bg-transparent"
          >
            <input
              type="checkbox"
              aria-label={text.contactChannelOptions[channel]}
              className={checkboxClass}
              checked={form.draft.contact_channels.includes(channel)}
              onChange={(event) => form.update((current) => withContactChannel(current, channel, event.target.checked))}
            />
            {text.contactChannelOptions[channel]}
          </label>
        ))}
      </div>
    </div>
  );
}

export const IdentityDocumentSection = memo(function IdentityDocumentSection({
  request,
  text,
  enqueue,
  onChange,
  title,
  intro,
  bare: bareProp,
  documents,
  children,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  title?: string;
  intro?: string;
  bare?: boolean;
  documents?: LeadRequest["identity_documents"];
  children?: ReactNode;
}) {
  const bare = bareProp ?? false;
  const consentReady = consentGiven(request, INQUIRY_CONSENT);
  const consentNoteAbove = useContext(ConsentNoteAboveContext);
  const full = uploadLimitReached(request);
  const [uploading, setUploading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const fileInput = useRef<HTMLInputElement | null>(null);
  const uploadRequestRef = useRef(0);
  const shownDocuments = identityDocumentsInStep(request, documents ?? request.identity_documents ?? []);
  const hasCurrent = shownDocuments.current.length > 0;
  const allReused = hasCurrent && shownDocuments.current.every(isReusedIdentityDocument);
  const actionLabel = request.minor ? text.childIdentityUploadButton : text.identityUploadButton;
  const buttonText = uploading
    ? text.uploading
    : allReused
      ? text.identityDocumentReplaceButton
      : hasCurrent
        ? text.identityDocumentAddFileButton
        : actionLabel;

  async function uploadFiles(files: File[]) {
    if (files.length === 0) return;
    const uploadRequest = ++uploadRequestRef.current;
    setUploading(true);
    const nextErrors: string[] = [];
    await enqueue(async () => {
      for (const file of files) {
        if (file.size === 0) {
          nextErrors.push(text.fileEmpty(file.name));
          continue;
        }
        if (file.size > MAX_UPLOAD_BYTES) {
          nextErrors.push(text.fileTooLarge(file.name));
          continue;
        }
        try {
          onChange(await uploadLeadIdentityDocument(request.lead_id, file));
        } catch (cause) {
          nextErrors.push(
            errorBody(cause)?.code === "inquiry_consent_required"
              ? text.identityUploadNeedsConsent
              : `${file.name}: ${errorMessage(cause, text)}`,
          );
        }
      }
    }).finally(() => {
      if (uploadRequestRef.current === uploadRequest) {
        setErrors(Array.from(new Set(nextErrors)));
        setUploading(false);
      }
    });
  }

  async function remove(documentId: string) {
    setErrors([]);
    try {
      onChange(await enqueue(() => withdrawLeadDocument(request.lead_id, documentId)));
    } catch (cause) {
      setErrors([errorMessage(cause, text)]);
    }
  }

  const body = (
    <>
      {intro ? <p className="text-sm leading-6 text-muted-foreground">{intro}</p> : null}
      <div className="space-y-2.5" data-testid="lead-request-identity-upload">
        <input
          ref={fileInput}
          id="lead-request-identity-files"
          type="file"
          multiple
          accept={LEAD_UPLOAD_ACCEPT}
          className="sr-only"
          aria-labelledby="lead-request-identity-files-label"
          disabled={!consentReady || uploading || full}
          onChange={(event) => {
            const files = Array.from(event.currentTarget.files ?? []);
            event.currentTarget.value = "";
            void uploadFiles(files);
          }}
        />
        {allReused ? (
          <IdentityDocumentReusedNotice
            own={request.access_kind === "self"}
            text={text}
            testId="lead-request-identity-reused-note"
          />
        ) : null}
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
          <div className="min-w-0 space-y-0.5">
            <p id="lead-request-identity-files-label" className="font-mono text-xs font-medium leading-5 text-foreground/75">
              {request.minor ? text.childIdentityFiles : text.identityFiles}
              <RequiredMark />
            </p>
            {consentReady ? <p className="text-xs leading-5 text-muted-foreground">{text.identityUploadHint}</p> : null}
          </div>
          <Button
            type="button"
            variant={hasCurrent ? "outline" : "default"}
            aria-label={uploading ? text.uploading : actionLabel}
            className="cabinet-upload-action h-auto min-h-11 w-full justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
            disabled={!consentReady || uploading || full}
            onClick={() => fileInput.current?.click()}
          >
            {uploading ? <LoaderCircle aria-hidden="true" className="size-4 shrink-0 animate-spin" /> : <Upload aria-hidden="true" className="size-4 shrink-0" />}
            {buttonText}
          </Button>
        </div>
        {!consentReady && !consentNoteAbove ? (
          <ConsentNeededNote>{text.identityUploadNeedsConsent}</ConsentNeededNote>
        ) : null}
        {full ? <p className="text-xs text-muted-foreground">{text.tooManyDocuments(request.max_documents)}</p> : null}
        {errors.map((message) => (
          <p key={message} role="alert" className="text-xs text-destructive">
            {message}
          </p>
        ))}
        <UploadedFileList
          documents={shownDocuments.current}
          refused={shownDocuments.refused}
          text={text}
          emptyText={text.noIdentityDocuments}
          testId="lead-request-identity-list"
          onRemove={(documentId) => void remove(documentId)}
        />
      </div>
      {children}
    </>
  );
  return bare ? body : (
    <Section
      compact
      icon={ScanFace}
      title={title ?? (request.minor ? text.childSections.identity : text.sectionIdentity)}
      accessory={
        <IdentityDocumentStatusChip
          documents={shownDocuments.current}
          refusedCount={shownDocuments.refused.length}
          required
          text={text}
          testId="lead-request-identity-status"
        />
      }
    >
      {body}
    </Section>
  );
});

export function LegalQuestionsSection({
  form,
  text,
  guardian,
  minor: minorProp,
  bare: bareProp,
}: {
  form: IdentificationForm;
  text: LeadRequestText;
  guardian: boolean;
  minor?: boolean;
  bare?: boolean;
}) {
  const minor = minorProp ?? false;
  const bare = bareProp ?? false;
  const questions = (
      <div className="grid gap-3 lg:grid-cols-2" data-testid="lead-request-legal">
        {LEGAL_QUESTIONS.filter((question) => !(minor && question === "pep_self")).map((question) => (
          <div key={question} className="min-w-0" data-testid={`lead-request-legal-${question}`}>
            <IdentificationFormField form={form} field={question} text={text} guardian={guardian} required question>
              <YesNoSelect
                id={`lead-request-${question}`}
                className="max-w-sm"
                value={form.draft[question]}
                text={text}
                invalid={Boolean(form.errorFor(question))}
                onChange={(answer) => form.update((current) => withLegalAnswer(current, question, answer))}
              />
            </IdentificationFormField>
          </div>
        ))}
      </div>
  );
  return bare ? questions : <Section icon={Scale} title={text.sectionLegal}>{questions}</Section>;
}

export function IdentificationCountriesSelect({
  form,
  field,
  text,
  lang,
}: {
  form: IdentificationForm;
  field: "former_citizenships";
  text: LeadRequestText;
  lang: string;
}) {
  return (
    <CitizenshipMultiSelect
      id={`lead-request-${field}`}
      value={form.draft[field]}
      lang={lang}
      placeholder={text.citizenshipsPlaceholder}
      invalid={Boolean(form.errorFor(field))}
      onChange={(next) => form.set(field, next)}
    />
  );
}
