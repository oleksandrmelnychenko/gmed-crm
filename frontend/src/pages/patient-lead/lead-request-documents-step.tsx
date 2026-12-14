import { memo, useCallback, useMemo, useRef, useState } from "react";
import { FileUp, HeartPulse, LoaderCircle, MessageSquareText, Upload } from "lucide-react";

import { Button } from "@/components/ui/button";

import { AgencyContactLine, HealthConsentText, useAgencyContact } from "./health-consent-text";
import { HEALTH_CONSENT, uploadLeadDocument, withdrawLeadDocument, type LeadRequest } from "./lead-request-api";
import { actsAsGuardian } from "./lead-request-access";
import { ConsentFormChoicesSection } from "./lead-request-consent-form";
import { IdentificationFormField, IdentificationTextArea, LegalQuestionsSection, useIdentificationForm } from "./lead-request-identification";
import { LEAD_UPLOAD_ACCEPT, MAX_UPLOAD_BYTES, consentGiven, consentText, uploadLimitReached, type SaveState } from "./lead-request-model";
import { CabinetSection as Section, ConsentCheckbox, ConsentNeededNote, InfoNote, UploadedFileList, errorMessage, type RequestQueue } from "./lead-request-parts";
import { EMPTY_EXTRA_MISSING, StepFrame, usePartStates, type StepProps } from "./lead-request-step-frame";
import { healthConsentMissing } from "./lead-request-steps";
import { childSectionTitle, type LeadRequestText } from "./lead-request-text";

export function DeclarationsStep({ request, text, enqueue, onChange, missing, nav }: StepProps) {
  const parts = usePartStates();
  const identification = useIdentificationForm({ request, text, enqueue, onChange, onSaveState: parts.on("identification") });
  return (
    <StepFrame testId="lead-request-step-declarations" step="declarations" request={request} text={text} missing={missing} nav={nav} saveState={parts.state}>
      {request.identification !== undefined ? (
        <LegalQuestionsSection form={identification} text={text} guardian={actsAsGuardian(request)} minor={request.minor} />
      ) : null}
    </StepFrame>
  );
}

const HealthConsentSection = memo(function HealthConsentSection({
  request,
  text,
  lang,
  enqueue,
  onChange,
  missingShown,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  missingShown: boolean;
}) {
  const consentReady = consentGiven(request, HEALTH_CONSENT);
  const agencyContact = useAgencyContact();
  return (
    <Section icon={HeartPulse} title={text.healthConsentTitle}>
      <p className="whitespace-pre-line break-words border-l-2 border-border pl-3 text-sm leading-relaxed text-foreground">
        <HealthConsentText text={consentText(request, HEALTH_CONSENT, lang)} lang={lang} />
      </p>
      <AgencyContactLine contact={agencyContact} label={text.healthConsentContact} />
      <ConsentCheckbox
        request={request}
        purpose={HEALTH_CONSENT}
        text={text}
        lang={lang}
        label={text.healthConsentLabel}
        enqueue={enqueue}
        onChange={onChange}
        testId="lead-request-health-consent"
        withdrawAfterSend
        invalidText={missingShown && healthConsentMissing(request) ? text.healthConsentRequired : null}
      />
      {/* Once the checkbox itself carries the error, the note would say the same a second time. */}
      {!consentReady && !(missingShown && healthConsentMissing(request)) ? <ConsentNeededNote>{text.healthConsentRequired}</ConsentNeededNote> : null}
    </Section>
  );
});

const RequestReasonSection = memo(function RequestReasonSection({
  request,
  text,
  enqueue,
  onChange,
  onSaveState,
  consentReady,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  consentReady: boolean;
}) {
  const identification = useIdentificationForm({ request, text, enqueue, onChange, onSaveState });
  return (
    <Section icon={MessageSquareText} title={childSectionTitle(text, "request", request.minor)}>
      <div className="max-w-3xl" data-testid="lead-request-reason">
        <IdentificationFormField form={identification} field="request_reason" text={text}>
          <IdentificationTextArea form={identification} field="request_reason" maxLength={4000} rows={3} disabled={!consentReady} />
        </IdentificationFormField>
      </div>
    </Section>
  );
});

const DocumentsUploadSection = memo(function DocumentsUploadSection({
  request,
  text,
  enqueue,
  onChange,
  consentReady,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  consentReady: boolean;
}) {
  const [uploading, setUploading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const fileInput = useRef<HTMLInputElement | null>(null);
  const uploadRequestRef = useRef(0);
  const full = uploadLimitReached(request);
  const sent = Boolean(request.submitted_at);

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
          onChange(await uploadLeadDocument(request.lead_id, file));
        } catch (cause) {
          nextErrors.push(`${file.name}: ${errorMessage(cause, text)}`);
        }
      }
    }).finally(() => {
      if (uploadRequestRef.current === uploadRequest) {
        setErrors(nextErrors);
        setUploading(false);
      }
    });
  }

  const remove = useCallback(async (documentId: string) => {
    setErrors([]);
    try {
      onChange(await enqueue(() => withdrawLeadDocument(request.lead_id, documentId)));
    } catch (cause) {
      setErrors([errorMessage(cause, text)]);
    }
  }, [enqueue, onChange, request.lead_id, text]);

  const handleRemove = useCallback((documentId: string) => {
    void remove(documentId);
  }, [remove]);

  return (
    <Section icon={FileUp} title={childSectionTitle(text, "upload", request.minor)}>
      <div className="space-y-2">
        <input
          ref={fileInput}
          id="lead-request-files"
          type="file"
          multiple
          accept={LEAD_UPLOAD_ACCEPT}
          aria-label={sent ? text.addDocumentsAfterSend : text.uploadButton}
          className="sr-only"
          disabled={!consentReady || uploading || full}
          onChange={(event) => {
            const files = Array.from(event.currentTarget.files ?? []);
            event.currentTarget.value = "";
            void uploadFiles(files);
          }}
        />
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <p className="min-w-0 flex-1 basis-64 text-xs sm:flex-none sm:basis-auto leading-5 text-muted-foreground">{text.documentsIntro}</p>
          <Button
            type="button"
            className="cabinet-upload-action h-auto min-h-11 w-full max-w-full justify-center gap-1.5 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
            disabled={!consentReady || uploading || full}
            onClick={() => fileInput.current?.click()}
            data-testid={sent ? "lead-request-add-documents" : undefined}
          >
            {uploading ? <LoaderCircle aria-hidden="true" className="size-4 shrink-0 animate-spin" /> : <Upload aria-hidden="true" className="size-4 shrink-0" />}
            {uploading ? text.uploading : sent ? text.addDocumentsAfterSend : text.uploadButton}
          </Button>
        </div>
        {sent ? <InfoNote testId="lead-request-add-documents-note">{text.addedAfterSendNote}</InfoNote> : null}
        {full ? <p className="text-xs text-muted-foreground">{text.maxDocuments(request.max_documents)}</p> : null}
        {errors.map((message) => (
          <p key={message} role="alert" className="text-xs text-destructive">
            {message}
          </p>
        ))}
      </div>
      <UploadedFileList
        documents={request.documents}
        text={text}
        emptyText={text.noDocuments}
        testId="lead-request-document-list"
        onRemove={handleRemove}
      />
    </Section>
  );
});

export function DocumentsStep({ request, text, lang, enqueue, onChange, missing, nav }: StepProps) {
  const parts = usePartStates();
  const asksReason =
    (request.identification !== undefined && "request_reason" in request.identification) ||
    request.progress.missing_for_submit.includes("request_reason");
  const consentReady = consentGiven(request, HEALTH_CONSENT);
  const sent = Boolean(request.submitted_at);
  const extraMissing = useMemo(
    () => (healthConsentMissing(request) ? [{ label: text.healthConsentTitle, field: "health_consent" }] : EMPTY_EXTRA_MISSING),
    [request, text.healthConsentTitle],
  );
  const consentSection = (
    <HealthConsentSection
      request={request}
      text={text}
      lang={lang}
      enqueue={enqueue}
      onChange={onChange}
      missingShown={nav.missingShown}
    />
  );
  const reasonSection = asksReason ? (
    <RequestReasonSection
      request={request}
      text={text}
      enqueue={enqueue}
      onChange={onChange}
      onSaveState={parts.on("identification")}
      consentReady={consentReady}
    />
  ) : null;
  const uploadSection = (
    <DocumentsUploadSection
      request={request}
      text={text}
      enqueue={enqueue}
      onChange={onChange}
      consentReady={consentReady}
    />
  );
  const choicesSection = (
    <ConsentFormChoicesSection request={request} lang={lang} enqueue={enqueue} onChange={onChange} onSaveState={parts.on("consentForm")} />
  );
  return (
    <StepFrame
      testId="lead-request-documents"
      extraMissing={extraMissing}
      step="documents"
      request={request}
      text={text}
      missing={missing}
      nav={nav}
      saveState={parts.state}
      open={sent ? <>{consentSection}{uploadSection}{choicesSection}</> : undefined}
    >
      {sent ? reasonSection : (
        <>
          {consentSection}
          {reasonSection}
          {uploadSection}
          {choicesSection}
        </>
      )}
    </StepFrame>
  );
}
