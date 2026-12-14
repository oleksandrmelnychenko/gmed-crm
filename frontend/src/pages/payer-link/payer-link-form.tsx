import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { ArrowLeft, ArrowRight } from "lucide-react";

import { cn } from "@/lib/utils";

import { Button } from "@/components/ui/button";
import { payerPhoneAcceptable } from "@/lib/payer-phone";
import { MAX_UPLOAD_BYTES } from "@/pages/patient-lead/lead-request-model";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "@/pages/patient-lead/lead-request-autosave";
import { revealCabinetTarget } from "@/pages/patient-lead/lead-request-field-target";
import { nextHeldByMissing } from "@/pages/patient-lead/lead-request-steps";

import { PayerLinkError, type PayerLinkClient, type PayerQuestionnaire, type PayerSignaturePackage } from "./payer-link-api";
import {
  answersPatch,
  changedOnServer,
  draftFromQuestionnaire,
  fieldValue,
  fundsSourceOptions,
  isOrganisation,
  keptEmpty,
  missingByStep,
  ownersBlocker,
  PAYER_FIELDS,
  payerSteps,
  refilledFields,
  refusedField,
  industryRequired,
  occupationRequired,
  requiredFields,
  splitIdentityDocuments,
  stillRejected,
  withEmptiedKept,
  withRejectedField,
  isIdDocumentDataField,
  type OwnerDraft,
  type OwnerField,
  type OwnersBlocker,
  type PatchContext,
  type PayerDraft,
  type PayerField,
  type PayerStep,
  type RejectedFields,
} from "./payer-link-model";
import { isFatalKind, payerErrorKind, payerErrorMessage, type PayerErrorKind } from "./payer-link-session";
import { Notice, SaveIndicator, useAutosave, useRequestQueue, type RequestQueue, type SaveState } from "./payer-link-parts";
import { ownerFieldId } from "./payer-link-fields";
import {
  DeclarationsStep,
  DetailsStep,
  FundsStep,
  IdentityStep,
  OwnersStep,
  PaymentStep,
  PrivacyStep,
  type AnswersForm,
  type StepContext,
  type UploadControl,
} from "./payer-link-steps";
import { SummaryStep, ThankYou } from "./payer-link-summary";
import { missingLabel, stepTitle, type PayerLinkText } from "./payer-link-text";

type RefusedValues = { values: RejectedFields; codes: Partial<Record<PayerField, string>> };

const PAYER_PHONE_INVALID = "payer_phone_invalid";

export type LinkProblem = Extract<PayerErrorKind, "session" | "link_incomplete" | "link_invalid" | "link_revoked" | "link_expired" | "link_locked">;

function useAnswersForm({
  questionnaire,
  client,
  enqueue,
  text,
  writable,
  closed,
  onQuestionnaire,
  onSaveState,
  onFailure,
}: {
  questionnaire: PayerQuestionnaire;
  client: PayerLinkClient;
  enqueue: RequestQueue;
  text: PayerLinkText;
  writable: boolean;
  closed: RefObject<boolean>;
  onQuestionnaire: (questionnaire: PayerQuestionnaire) => void;
  onSaveState: (state: SaveState) => void;
  onFailure: (error: PayerLinkError | null) => void;
}): AnswersForm & { flush: () => Promise<boolean>; hasUnsaved: () => boolean;  refusedFields: () => string[] } {
  const [draft, setDraft] = useState<PayerDraft>(() => draftFromQuestionnaire(questionnaire));
  const draftRef = useRef(draft);
  const initialSaved = draftFromQuestionnaire(questionnaire);
  const savedRef = useRef<PayerDraft>(initialSaved);
  const queuedDraftRef = useRef<PayerDraft>(initialSaved);
  const refusedRef = useRef<RefusedValues>({ values: {}, codes: {} });
  const [refused, setRefused] = useState<RefusedValues>(() => ({ values: {}, codes: {} }));
  const emptiedRef = useRef<Set<PayerField>>(new Set());
  const failedRef = useRef(false);
  const payerType = questionnaire.payer_type;
  const routeAsked = Boolean(questionnaire.payment_route?.asked);
  const contextRef = useRef<PatchContext>({ payerType, routeAsked });
  const writableRef = useRef(writable);
  useLayoutEffect(() => {
    draftRef.current = draft;
    contextRef.current = { payerType, routeAsked };
    writableRef.current = writable;
  }, [draft, payerType, routeAsked, writable]);

  useEffect(() => {
    const incoming = draftFromQuestionnaire(questionnaire);
    const changed = changedOnServer(savedRef.current, incoming);
    if (changed.length === 0) return;
    const baseline = savedRef.current;
    savedRef.current = incoming;
    queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, baseline, incoming, baseline, changed);
    setDraft((current) => mergeSavedDraft(current, baseline, incoming, baseline, changed));
  }, [questionnaire]);

  const save = useCallback(
    (snapshot: PayerDraft) => {
      const fields = queuedDraftFields(answersPatch(savedRef.current, snapshot, contextRef.current), answersPatch(queuedDraftRef.current, snapshot, contextRef.current));
      queuedDraftRef.current = snapshot;
      return enqueue(async () => {
        if (!writableRef.current || closed.current) return false;
        let saved = false;
        let failed = false;
        let rejected = stillRejected(refusedRef.current.values, snapshot);
        const codes = { ...refusedRef.current.codes };
        for (;;) {
          const held = { ...keptEmpty(emptiedRef.current, snapshot), ...rejected };
          const patch = scopedDraftPatch(answersPatch(savedRef.current, snapshot, contextRef.current, held), fields);
          const keys = Object.keys(patch);
          if (keys.length === 0) break;
          if (typeof patch.phone === "string" && !payerPhoneAcceptable(patch.phone, savedRef.current.phone)) {
            const next = withRejectedField(rejected, "phone", snapshot);
            if (next) {
              rejected = next;
              codes.phone = PAYER_PHONE_INVALID;
              continue;
            }
          }
          onSaveState("saving");
          try {
            const next = await client.saveAnswers(patch);
            const previous = savedRef.current;
            const stored = draftFromQuestionnaire(next);
            savedRef.current = stored;
            const keySet = new Set<string>(keys);
            for (const field of emptiedRef.current) if (keySet.has(field)) emptiedRef.current.delete(field);
            for (const field of refilledFields(keys, snapshot, stored)) emptiedRef.current.add(field);
            const emptied = [...emptiedRef.current];
            const merge = (current: PayerDraft) =>
              withEmptiedKept(mergeSavedDraft(current, snapshot, stored, previous, keys, fields), current, emptied);
            queuedDraftRef.current = merge(queuedDraftRef.current);
            setDraft(merge);
            saved = true;
            onQuestionnaire(next);
            break;
          } catch (cause) {
            const error = cause instanceof PayerLinkError ? cause : null;
            const field = error ? refusedField(error.code, error.body) : "";
            if (error && error.status === 422 && field && field in patch) {
              const next = withRejectedField(rejected, field, snapshot);
              if (next) {
                rejected = next;
                codes[field as PayerField] = error.code;
                continue;
              }
            }
            onFailure(error);
            failed = true;
            break;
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
    [client, closed, enqueue, onFailure, onQuestionnaire, onSaveState],
  );

  useAutosave(draft, save, writable && !closed.current);

  return {
    draft,
    set: (field, value) => setDraft((current) => ({ ...current, [field]: value })),
    update: (change) => setDraft(change),
    errorFor: (field) => {
      const value = refused.values[field];
      if (value === undefined || value !== fieldValue(field, draft)) return undefined;
      const code = refused.codes[field];
      if (code === "id_document_expired") return text.idDocumentExpired;
      if (code === PAYER_PHONE_INVALID) return text.invalidPhone;
      return (code ? text.idDocumentRules[code] : undefined) ?? text.invalidField;
    },
    flush: () => save(draftRef.current),
    refusedFields: () => Object.keys(stillRejected(refusedRef.current.values, draftRef.current)),
    hasUnsaved: () =>
      Object.keys(answersPatch(savedRef.current, draftRef.current, contextRef.current, keptEmpty(emptiedRef.current, draftRef.current))).length > 0,
  };
}

type UploadKind = "identity" | "extract" | "funds";

function useUploads({
  kind,
  documents,
  client,
  enqueue,
  text,
  onQuestionnaire,
  onFailure,
}: {
  kind: UploadKind;
  documents: UploadControl["documents"];
  client: PayerLinkClient;
  enqueue: RequestQueue;
  text: PayerLinkText;
  onQuestionnaire: (questionnaire: PayerQuestionnaire) => void;
  onFailure: (error: PayerLinkError | null) => void;
}): UploadControl {
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);

  const escalate = (error: PayerLinkError | null): boolean => {
    if (!error) return false;
    const errorKind = payerErrorKind(error.status, error.code);
    if (errorKind === "session" || isFatalKind(errorKind) || errorKind === "consent_required" || errorKind === "submitted") {
      onFailure(error);
      return true;
    }
    return false;
  };

  async function upload(files: File[]) {
    if (files.length === 0) return;
    setBusy(true);
    const messages: string[] = [];
    for (const file of files) {
      if (file.size === 0) {
        messages.push(text.fileEmpty(file.name));
        continue;
      }
      if (file.size > MAX_UPLOAD_BYTES) {
        messages.push(text.fileTooLarge(file.name));
        continue;
      }
      try {
        const next = await enqueue(() => (kind === "identity"
          ? client.uploadIdentityDocument(file)
          : kind === "extract"
            ? client.uploadRegisterExtract(file)
            : client.uploadFundsProof(file)));
        onQuestionnaire(next);
      } catch (cause) {
        const error = cause instanceof PayerLinkError ? cause : null;
        if (escalate(error)) break;
        if (error?.code === "too_many_documents") {
          messages.push(text.tooManyDocuments);
          break;
        }
        if (error?.code === "duplicate_document") messages.push(text.duplicateDocument(file.name));
        else if (error?.code === "unsupported_file_type" && error.body.format === "heic") messages.push(text.heicNotSupported(file.name));
        else if (error?.status === 413) messages.push(text.fileTooLarge(file.name));
        else if (error && error.status === 0) messages.push(text.networkError);
        else messages.push(text.uploadFailed(file.name));
      }
    }
    setErrors(Array.from(new Set(messages)));
    setBusy(false);
  }

  async function remove(documentId: string) {
    setErrors([]);
    try {
      onQuestionnaire(await enqueue(() => client.withdrawDocument(documentId)));
    } catch (cause) {
      const error = cause instanceof PayerLinkError ? cause : null;
      if (escalate(error)) return;
      if (error?.code === "upload_reviewed") setErrors([text.uploadReviewed]);
      else if (error?.status === 404) {
        try {
          onQuestionnaire(await enqueue(() => client.questionnaire()));
        } catch {
          setErrors([text.removeFailed]);
        }
      } else setErrors([text.removeFailed]);
    }
  }

  return {
    documents,
    busy,
    errors,
    upload: (files) => void upload(files),
    remove: (id) => void remove(id),
    recognize:
      kind === "identity" && typeof client.recognizeIdentityDocument === "function"
        ? (id) => client.recognizeIdentityDocument(id)
        : undefined,
  };
}

function startStep(questionnaire: PayerQuestionnaire, steps: readonly PayerStep[]): PayerStep {
  if (!questionnaire.privacy?.acknowledged_at) return "privacy";
  const groups = missingByStep(questionnaire.missing_for_submit ?? [], questionnaire.payer_type, steps);
  return groups.find((group) => group.step !== "privacy")?.step ?? "summary";
}

export function PayerLinkForm({
  questionnaire,
  client,
  text,
  lang,
  signature = null,
  softNext = false,
  documentData = false,
  intro,
  onQuestionnaire,
  onLinkProblem,
}: {
  questionnaire: PayerQuestionnaire;
  client: PayerLinkClient;
  text: PayerLinkText;
  lang: string;
  signature?: PayerSignaturePackage | null;
  softNext?: boolean;
  documentData?: boolean;
  /** The page's own heading: with it the form is laid out as the cabinets' blocks, a cap and a step card. */
  intro?: ReactNode;
  onQuestionnaire: (questionnaire: PayerQuestionnaire) => void;
  onLinkProblem: (problem: LinkProblem) => void;
}) {
  const payerType = questionnaire.payer_type;
  const routeAsked = Boolean(questionnaire.payment_route?.asked);
  const steps = useMemo(() => payerSteps(payerType, routeAsked), [payerType, routeAsked]);
  if (questionnaire.state === "submitted") {
    return <ThankYou questionnaire={questionnaire} steps={steps} text={text} lang={lang} signature={signature} />;
  }
  return (
    <DraftForm
      questionnaire={questionnaire}
      steps={steps}
      client={client}
      text={text}
      lang={lang}
      softNext={softNext}
      documentData={documentData}
      intro={intro}
      onQuestionnaire={onQuestionnaire}
      onLinkProblem={onLinkProblem}
    />
  );
}

function DraftForm({
  questionnaire,
  steps,
  client,
  text,
  lang,
  softNext,
  documentData,
  intro,
  onQuestionnaire,
  onLinkProblem,
}: {
  questionnaire: PayerQuestionnaire;
  steps: readonly PayerStep[];
  client: PayerLinkClient;
  text: PayerLinkText;
  lang: string;
  softNext: boolean;
  documentData: boolean;
  intro?: ReactNode;
  onQuestionnaire: (questionnaire: PayerQuestionnaire) => void;
  onLinkProblem: (problem: LinkProblem) => void;
}) {
  const payerType = questionnaire.payer_type;
  const consented = Boolean(questionnaire.privacy?.acknowledged_at);
  const [step, setStep] = useState<PayerStep>(() => startStep(questionnaire, steps));
  const [saveState, setSaveState] = useState<SaveState>("idle");
  const [notice, setNotice] = useState<string | null>(null);
  const [consentBusy, setConsentBusy] = useState(false);
  const [consentError, setConsentError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [missingShownSteps, setMissingShownSteps] = useState<ReadonlySet<PayerStep>>(() => new Set());
  const [ownersHeld, setOwnersHeld] = useState(false);
  const enqueue = useRequestQueue();
  const topRef = useRef<HTMLDivElement | null>(null);
  const textRef = useRef(text);
  const questionnaireRef = useRef(questionnaire);
  useLayoutEffect(() => {
    textRef.current = text;
  }, [text]);
  useLayoutEffect(() => {
    questionnaireRef.current = questionnaire;
  }, [questionnaire]);
  const closedRef = useRef(false);
  const advancingRef = useRef(false);
  const warnedRef = useRef<{ step: PayerStep; keys: ReadonlySet<string> } | null>(null);

  const linkProblem = useCallback(
    (problem: LinkProblem) => {
      closedRef.current = true;
      onLinkProblem(problem);
    },
    [onLinkProblem],
  );

  const reload = useCallback(async () => {
    try {
      const next = await client.questionnaire();
      if (next.state === "submitted") closedRef.current = true;
      onQuestionnaire(next);
    } catch (cause) {
      const error = cause instanceof PayerLinkError ? cause : null;
      const kind = error ? payerErrorKind(error.status, error.code) : "other";
      if (kind === "session" || isFatalKind(kind)) linkProblem(kind as LinkProblem);
      else setNotice(payerErrorMessage(kind, textRef.current));
    }
  }, [client, linkProblem, onQuestionnaire]);

  const handleFailure = useCallback(
    (error: PayerLinkError | null) => {
      const kind = error ? payerErrorKind(error.status, error.code) : "other";
      if (kind === "session" || isFatalKind(kind)) {
        linkProblem(kind as LinkProblem);
        return;
      }
      if (kind === "consent_required") {
        setStep("privacy");
        setNotice(textRef.current.privacyFirst);
        void reload();
        return;
      }
      if (kind === "submitted") {
        closedRef.current = true;
        void reload();
        return;
      }
      setNotice(payerErrorMessage(kind, textRef.current));
    },
    [linkProblem, reload],
  );

  const questionnaireStored = useCallback(
    (next: PayerQuestionnaire) => {
      questionnaireRef.current = next;
      onQuestionnaire(next);
    },
    [onQuestionnaire],
  );

  const form = useAnswersForm({
    questionnaire,
    client,
    enqueue,
    text,
    writable: consented,
    closed: closedRef,
    onQuestionnaire: questionnaireStored,
    onSaveState: setSaveState,
    onFailure: handleFailure,
  });

  const identityDocuments = questionnaire.identity_documents;
  const identityFiles = useMemo(() => splitIdentityDocuments(identityDocuments), [identityDocuments]);
  const identityUploads = useUploads({
    kind: "identity",
    documents: identityFiles.identity,
    client,
    enqueue,
    text,
    onQuestionnaire,
    onFailure: handleFailure,
  });
  const extractUploads = useUploads({
    kind: "extract",
    documents: identityFiles.extract,
    client,
    enqueue,
    text,
    onQuestionnaire,
    onFailure: handleFailure,
  });
  const fundsUploads = useUploads({
    kind: "funds",
    documents: questionnaire.funds_proof_documents ?? [],
    client,
    enqueue,
    text,
    onQuestionnaire,
    onFailure: handleFailure,
  });

  const base = requiredFields(payerType);
  const required = (field: PayerField) => {
    if (!base.has(field)) return false;
    if (questionnaire.register_extract_on_file && String(field).startsWith("id_")) return false;
    if (!documentData && isIdDocumentDataField(field)) return false;
    if (field === "funds_description") return form.draft.funds_sources.includes("other");
    if (field === "occupation") return occupationRequired(questionnaire);
    if (field === "industry") return industryRequired(questionnaire);
    if (field === "bank_name") return form.draft.payment_method === "bank_transfer";
    return true;
  };
  const context: StepContext = {
    form,
    text,
    lang,
    payerType,
    required,
    fundsSources: fundsSourceOptions(questionnaire),
    organisationExtras: questionnaire.answers.legal_form !== undefined,
    documentData,
  };

  const goTo = (next: PayerStep) => {
    if (submitting) return;
    if (next !== "privacy" && !consented) {
      setNotice(text.privacyFirst);
      void afterRender(() => {
        const box = document.querySelector<HTMLElement>('[data-testid="payer-link-privacy-ack"]');
        if (box) revealCabinetTarget({ element: box, field: true });
      });
      return;
    }
    setNotice(null);
    setSubmitError(null);
    setOwnersHeld(false);
    warnedRef.current = null;
    setStep(next);
    if (isOrganisation(payerType) && consented && (next === "identity" || next === "summary")) void reload();
    topRef.current?.scrollIntoView({ block: "start" });
  };

  async function consent(channels: string[]): Promise<boolean> {
    setConsentBusy(true);
    setConsentError(null);
    try {
      onQuestionnaire(await enqueue(() => client.consent(channels, lang)));
      setNotice(null);
      return true;
    } catch (cause) {
      const error = cause instanceof PayerLinkError ? cause : null;
      const kind = error ? payerErrorKind(error.status, error.code) : "other";
      if (kind === "session" || isFatalKind(kind)) linkProblem(kind as LinkProblem);
      else setConsentError(payerErrorMessage(kind, text));
      return false;
    } finally {
      setConsentBusy(false);
    }
  }

  async function submit() {
    if (submitting || identityUploads.busy || extractUploads.busy || fundsUploads.busy) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      if (!await form.flush()) {
        setSubmitError(text.notSaved);
        return;
      }
      const next = await enqueue(() => client.submit());
      closedRef.current = true;
      onQuestionnaire(next);
    } catch (cause) {
      const error = cause instanceof PayerLinkError ? cause : null;
      const kind = error ? payerErrorKind(error.status, error.code) : "other";
      if (error?.code === "questionnaire_incomplete") {
        const missing = Array.isArray(error.body.missing) ? error.body.missing.filter((key): key is string => typeof key === "string") : null;
        if (missing) onQuestionnaire({ ...questionnaireRef.current, missing_for_submit: missing });
        setSubmitError(text.submitNeedsMissing);
      } else if (error?.code === "declaration_required") {
        setSubmitError(text.submitNeedsConfirm);
      } else if (kind === "session" || isFatalKind(kind) || kind === "submitted" || kind === "consent_required") {
        handleFailure(error);
      } else {
        setSubmitError(payerErrorMessage(kind, text));
      }
    } finally {
      setSubmitting(false);
    }
  }

  const index = steps.indexOf(step);
  const position = index === -1 ? 0 : index;
  const previous = steps[position - 1];
  const following = steps[position + 1];
  const progress = Math.round(((position + 1) / steps.length) * 100);
  const stepMissing = missingByStep(questionnaire.missing_for_submit ?? [], payerType, steps).find((group) => group.step === step)?.keys ?? [];
  const missingShown = missingShownSteps.has(step);
  const ownersHold = step === "owners" && ownersHeld ? ownersBlocker(form.draft) : null;
  const next = async () => {
    if (!following || advancingRef.current) return;
    advancingRef.current = true;
    try {
      const blocker = step === "owners" ? ownersBlocker(form.draft) : null;
      if (blocker) {
        setOwnersHeld(true);
        if (!revealOwnerProblem(blocker, form.draft.beneficial_owners)) topRef.current?.scrollIntoView({ block: "start" });
        return;
      }
      if (consented && form.hasUnsaved() && !(await form.flush())) {
        const refused = form.refusedFields();
        if (await afterRender(() => refused.some((key) => revealPayerField(key)))) {
          setNotice(text.notSaved);
          return;
        }
      }
      const open = missingByStep(questionnaireRef.current.missing_for_submit ?? [], payerType, steps).find((group) => group.step === step)?.keys ?? [];
      if (consented && !softNext && open.length > 0) {
        setMissingShownSteps((current) => new Set(current).add(step));
        void afterRender(() => {
          if (!open.some((key) => revealPayerField(key))) topRef.current?.scrollIntoView({ block: "start" });
        });
        return;
      }
      const emptied = softNext ? [] : PAYER_FIELDS.filter(
        (field) => field !== "beneficial_owners" && required(field) && fieldValue(field, form.draft) === "" && payerFieldTarget(field) !== null,
      );
      if (consented && emptied.length > 0) {
        setNotice(`${text.missingTitle} ${emptied.map((field) => missingLabel(text, field, payerType)).join(", ")}`);
        void afterRender(() => emptied.some((key) => revealPayerField(key)));
        return;
      }
      const warned = warnedRef.current?.step === step ? warnedRef.current.keys : null;
      if (consented && nextHeldByMissing(open, warned)) {
        warnedRef.current = { step, keys: new Set(open) };
        setMissingShownSteps((current) => new Set(current).add(step));
        void afterRender(() => open.some((key) => revealPayerField(key)));
        return;
      }
      goTo(following);
    } finally {
      advancingRef.current = false;
    }
  };

  let content;
  switch (step) {
    case "privacy":
      content = <PrivacyStep questionnaire={questionnaire} text={text} lang={lang} busy={consentBusy} error={consentError} onConsent={consent} />;
      break;
    case "details":
      content = <DetailsStep context={context} email={questionnaire.email} />;
      break;
    case "identity":
      content = (
        <IdentityStep
          context={context}
          uploads={identityUploads}
          extractUploads={client.canUploadRegisterExtract ? extractUploads : undefined}
          extractDocuments={identityFiles.extract}
          extractOnFile={questionnaire.register_extract_on_file === true}
        />
      );
      break;
    case "owners":
      content = <OwnersStep context={context} />;
      break;
    case "funds":
      content = <FundsStep context={context} fundsAsked={questionnaire.funds_required !== false} proofRequired={questionnaire.funds_proof_required} uploads={fundsUploads} />;
      break;
    case "payment":
      content = <PaymentStep context={context} suggestion={questionnaire.payment_route?.account_holder_suggestion ?? null} />;
      break;
    case "declarations":
      content = <DeclarationsStep context={context} />;
      break;
    default:
      content = (
        <SummaryStep
          questionnaire={questionnaire}
          steps={steps}
          text={text}
          lang={lang}
          submitting={submitting}
          uploading={identityUploads.busy || extractUploads.busy || fundsUploads.busy}
          error={submitError}
          onGoTo={goTo}
          onSubmit={() => void submit()}
        />
      );
  }

  const blocks = intro !== undefined;
  const title = (
    <h2 className="text-base font-semibold leading-snug" data-testid="payer-link-step-title">
      {stepTitle(text, step, payerType, questionnaire.funds_required !== false)}
    </h2>
  );

  return (
    <fieldset disabled={submitting} aria-busy={submitting} className={cn("min-w-0 border-0 p-0", blocks ? "space-y-3" : "space-y-5")} data-testid="payer-link-form" data-step={step}>
      <div ref={topRef} className={cn("scroll-mt-4", blocks ? "space-y-3 rounded-2xl border border-border/70 bg-card px-4 py-4 sm:px-6" : "space-y-2")}>
        {intro}
        <div className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-xs text-muted-foreground">
          <span data-testid="payer-link-step-of">{text.stepOf(position + 1, steps.length)}</span>
          <SaveIndicator
            state={step === "owners" && saveState !== "saving" && ownersBlocker(form.draft) ? "error" : saveState}
            text={text}
          />
        </div>
        <div className="h-1 overflow-hidden rounded-full bg-muted" aria-hidden="true">
          <div className="h-full rounded-full bg-[var(--brand)] transition-[width]" style={{ width: `${progress}%` }} />
        </div>
        </div>
        {blocks ? null : title}
      </div>

      <div className={cn(blocks && "rounded-2xl border border-border/70 bg-card")}>
      {blocks ? <div className="border-b border-border/70 px-4 py-3 sm:px-6">{title}</div> : null}
      <div className={cn("space-y-5", blocks && "px-4 py-4 sm:px-6 sm:py-5")}>

      {notice ? (
        <Notice tone="error" role="alert" testId="payer-link-notice">
          {notice}
        </Notice>
      ) : null}

      {ownersHold ? (
        <Notice tone="error" role="alert" testId="payer-link-owners-hold">
          {ownersHold.index === null ? text.ownersTotal : `${text.ownerHeading(ownersHold.index + 1)}: ${ownersHold.problem === "incomplete" ? text.ownerIncomplete : ownersHold.problem === "low" ? text.ownerShareLow : text.ownerShare}`}
        </Notice>
      ) : null}

      {missingShown && stepMissing.length > 0 ? (
        <div
          className="rounded-lg border border-amber-200 bg-amber-50/60 px-3 py-2 text-sm text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/20 dark:text-amber-200"
          data-testid="payer-link-step-missing"
        >
          <p className="font-medium">{text.missingTitle}</p>
          <ul className="mt-1 list-disc space-y-0.5 pl-5">
            {Array.from(new Map(stepMissing.map((key) => [missingLabel(text, key, payerType), key] as const))).map(([label, key]) => (
              <li key={label} className="break-words">
                <button
                  type="button"
                  className="inline-flex min-h-11 items-center py-1 text-left align-top underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring lg:min-h-0 lg:py-0 pointer-coarse:min-h-11 pointer-coarse:py-1"
                  data-testid="payer-link-missing-item"
                  onClick={() => revealPayerField(key)}
                >
                  {label}
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      {content}

      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
        {previous ? (
          <Button type="button" variant="outline" className="min-h-11 flex-1 gap-1.5 sm:flex-none lg:h-9 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11" onClick={() => goTo(previous)}>
            <ArrowLeft aria-hidden="true" className="size-4" />
            {text.back}
          </Button>
        ) : (
          <span className="hidden sm:block" />
        )}
        {following ? (
          <Button type="button" className="min-h-11 flex-1 gap-1.5 sm:flex-none lg:h-9 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11" onClick={() => void next()} data-testid="payer-link-next">
            {text.next}
            <ArrowRight aria-hidden="true" className="size-4" />
          </Button>
        ) : null}
      </div>
      </div>
      </div>
    </fieldset>
  );
}

const UPLOAD_IDS: Record<string, string> = {
  id_document_upload: "payer-link-identity-files",
  funds_proof_upload: "payer-link-funds-files",
};

function revealOwnerProblem(blocker: OwnersBlocker, owners: readonly OwnerDraft[]): boolean {
  if (blocker.index === null) return false;
  const owner = owners[blocker.index];
  const field: OwnerField = blocker.problem === "share" || blocker.problem === "low" ? "share_percent" : owner?.first_name.trim() ? "last_name" : "first_name";
  const input = document.getElementById(ownerFieldId(blocker.index, field));
  if (!input) return false;
  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  input.scrollIntoView({ block: "center", behavior: reduced ? "auto" : "smooth" });
  input.focus({ preventScroll: true });
  return true;
}

function payerFieldTarget(key: string): HTMLElement | null {
  const id = UPLOAD_IDS[key] ?? `payer-link-${key === "beneficial_owners" ? "beneficial_owners_none" : key}`;
  const labelled = Array.from(document.querySelectorAll("label")).find((label) => label.htmlFor === id);
  return document.getElementById(id) ?? document.getElementById(`${id}-label`)?.parentElement ?? labelled?.parentElement ?? null;
}

function revealPayerField(key: string): boolean {
  const target = payerFieldTarget(key);
  if (!target) return false;
  const hiddenInput = target instanceof HTMLInputElement && target.type === "file";
  revealCabinetTarget({ element: hiddenInput ? target.parentElement ?? target : target, field: true });
  return true;
}

function afterRender<Result>(task: () => Result): Promise<Result> {
  return new Promise((resolve) => {
    window.requestAnimationFrame(() => window.requestAnimationFrame(() => resolve(task())));
  });
}
