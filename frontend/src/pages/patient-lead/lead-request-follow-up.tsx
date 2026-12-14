import { memo, useCallback, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  ArrowLeft,
  ArrowRight,
  BriefcaseBusiness,
  CircleCheck,
  ContactRound,
  CreditCard,
  Globe,
  Handshake,
  IdCard,
  Landmark,
  ListChecks,
  LoaderCircle,
  Network,
  Send,
  UserRound,
  UsersRound,
} from "lucide-react";

import { Banner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { inputClass, selectClass, textareaClass } from "@/components/record-workspace/primitives/design-tokens";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { formatAppDate } from "@/lib/app-time-zone";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { cn } from "@/lib/utils";

import {
  FOLLOW_UP_INCOMPLETE,
  INQUIRY_CONSENT,
  PAYER_NOT_SELF,
  PAYER_NOT_THIRD_PARTY,
  fetchMyLeadRequest,
  saveLeadEnhancedDetails,
  submitLeadFollowUp,
  uploadLeadFundsProof,
  uploadLeadRelationshipProof,
  withdrawLeadDocument,
  type ExtraAnswers,
  type FollowUpBlock,
  type LeadRequest,
  type LeadRequestDocument,
  type StaffConsentRecord,
} from "./lead-request-api";
import { StaffConsentRecordFields } from "./lead-request-staff-consent";
import { cabinetStaffText, useCabinetStaffMode } from "./lead-request-staff-mode";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "./lead-request-autosave";
import { BillingSections } from "./lead-request-billing";
import {
  askedExtraFields,
  blockAAsks,
  draftFromExtra,
  extraFieldOf,
  extraPatch,
  extraValue,
  familyPayer,
  followUpAnswered,
  followUpBeforeSubmit,
  followUpMissing,
  followUpRequestedAgainAt,
  fundsDescriptionRequired,
  fundsSourceOptions,
  missingOfRefusal,
  openFollowUpBlocks,
  paymentReasonAskedWithPayer,
  type ExtraDraft,
  type ExtraSourceField,
  type ExtraTextField,
} from "./lead-request-follow-up-model";
import {
  IdentificationChoiceSelect,
  IdentificationCountriesSelect,
  IdentificationCountrySelect,
  IdentificationFormField,
  IdentificationTextArea,
  IdentificationTextInput,
  IdentityDocumentSection,
  LegalQuestionsSection,
  useIdentificationForm,
  type IdentificationForm,
  IdentificationSubjectContext,
} from "./lead-request-identification";
import { SANCTIONS_LINK_KINDS, STAY_REASONS, combinedSaveState, consentGiven, type SaveState } from "./lead-request-model";
import {
  CabinetSection as Section,
  CabinetHint,
  SECTION_ANCHORS,
  AutosaveFlushContext,
  FileUploadField,
  LabeledField,
  MissingList,
  MissingShownContext,
  SaveIndicator,
  StepFooter,
  errorBody,
  errorMessage,
  useAutosave,
  runDraftSave,
  runWithCleanup,
  type RequestQueue,
} from "./lead-request-parts";
import { PayerSection } from "./lead-request-payer-section";
import { RepresentationSection } from "./lead-request-representation";
import { RepresentativeQuestionsBlock } from "./lead-request-representative-questions";
import { useServerDraftMerge } from "./lead-request-server-sync";
import { extraFieldLabel, extraWorkSubject, followUpFieldLabel, type LeadRequestText } from "./lead-request-text";

// Step "Ergänzende Angaben" (trigger flow 2026-10-07, contract 3 and 6): the
// follow-up blocks the server opened, each a sub-section of its own, under
// one neutral heading. The cabinet never learns why a block is asked and
// never says so (P2). The answers autosave like the rest of the form; "send"
// tells GMED they are complete.

type Part = "identification" | "funds" | "billing" | "representation" | "payer" | "representative_questions";

/** The note "the payer states the funds on the own link" is the only content of block A (a minor's request). */
function payerNoteAlone(request: Pick<LeadRequest, "payer_questionnaire">, asks: ReturnType<typeof blockAAsks>): boolean {
  return asks.payer_states_funds && !request.payer_questionnaire && !asks.occupation && !asks.sector;
}

/**
 * The heading of a block. A asks the profession and the sector only, unless
 * it asks a source of funds here or a third party states it on the own link
 * (the paying parent states it in the own payer section). R names no parent
 * for an adult's representatives.
 */
function followUpBlockTitle(
  request: Pick<LeadRequest, "follow_up" | "payer" | "payer_questionnaire" | "minor">,
  block: FollowUpBlock,
  text: LeadRequestText,
): string {
  if (block === "A") {
    const asks = blockAAsks(request);
    // A third party states the funds on the own link: block A then asks the work only and says
    // so (labels audit 2026-10-26, B11); "source of funds" only while that is asked or the note stands alone.
    const funds = asks.funds || asks.payer_funds || (payerNoteAlone(request, asks));
    return funds ? text.followUpBlocks.A : text.followUpBlockAWork;
  }
  if (block === "R" && !request.minor) return text.followUpBlockRAdult;
  return text.followUpBlocks[block];
}

const BLOCK_ICONS = {R: UsersRound, A: Landmark, B: Handshake, C: CreditCard, F: Globe, G: ContactRound, H: BriefcaseBusiness, I: IdCard, J: Network, K: UserRound, L: ListChecks};

const FULL_ROW = "sm:col-span-2";
/** The blocks about the patient's own person (not the payer, not the representatives). */
const SUBJECT_BLOCKS = new Set<FollowUpBlock>(["K", "L", "F", "H", "I", "J"]);
const EMPTY_DOCUMENTS: LeadRequestDocument[] = [];
const EMPTY_ASKED_FIELDS: ReadonlySet<keyof ExtraAnswers> = new Set();

function diffExtraDraft(saved: ExtraDraft, incoming: ExtraDraft): Array<keyof ExtraDraft> {
  return (Object.keys(incoming) as Array<keyof ExtraDraft>).filter(
    (field) => extraValue(field, incoming) !== extraValue(field, saved),
  );
}

async function reloadLeadRequestQuietly(leadId: string, onChange: (request: LeadRequest) => void): Promise<void> {
  try {
    const fresh = await fetchMyLeadRequest(leadId);
    if (fresh) onChange(fresh);
  } catch {
    // The next load of the page shows the state.
  }
}

function guardianSubjectNames(guardian: boolean, personal: LeadRequest["personal_data"] | undefined): { firstName: string | null; fullName: string | null } {
  if (!guardian || !personal) return { firstName: null, fullName: null };
  const firstName = personal.first_name?.trim() || null;
  const fullName = [personal.first_name, personal.last_name].map((part) => part?.trim()).filter(Boolean).join(" ") || null;
  return { firstName, fullName };
}

export function FollowUpStep({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onBack,
  onNext,
  missingShown: showMissing,
  onShowMissing,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onBack: () => void;
  onNext: () => void;
  /** Whether "next" or "send" of this step was pressed: the page keeps it for the step bar. */
  missingShown: boolean;
  onShowMissing: () => void;
}) {
  const guardian = request.access_kind === "guardian";
  // A parent or guardian answers for the patient: say whom (owner 2026-10-27).
  const { firstName: subjectFirstName, fullName: subjectName } = guardianSubjectNames(guardian, request.personal_data);
  const shownBlocks = useMemo(() => {
    const blocks = openFollowUpBlocks(request);
    // Block B without a third-party payer asks nothing: no heading with "nothing needed here".
    // Nor block A when this login is asked nothing in it (a paying parent answers in the payer
    // section), nor block R without a parent to ask about (QA 2026-11-03, R-F5).
    return blocks.filter((block) => {
      if (block === "B") return request.payer?.payer_kind === "third_party" || followUpMissing(request, "B").length > 0;
      if (block === "A") return Object.values(blockAAsks(request)).some(Boolean) || followUpMissing(request, "A").length > 0;
      if (block === "R") return (request.follow_up?.representatives?.length ?? 0) > 0 || followUpMissing(request, "R").length > 0;
      return true;
    });
  }, [request]);
  const missingByBlock = useMemo(() => {
    if (!showMissing) return null;
    const workSubject = extraWorkSubject(request);
    const result: Partial<Record<FollowUpBlock, { labels: string[]; fields: string[] }>> = {};
    for (const block of shownBlocks) {
      const keys = followUpMissing(request, block);
      result[block] = {
        labels: keys.map((key) => followUpFieldLabel(text, key, guardian, request.follow_up?.representatives, workSubject)),
        fields: keys.map((key) => `${block}:${key}`),
      };
    }
    return result;
  }, [guardian, request, showMissing, shownBlocks, text]);
  const [states, setStates] = useState<Record<Part, SaveState>>({
    identification: "idle",
    funds: "idle",
    billing: "idle",
    representation: "idle",
    payer: "idle",
    representative_questions: "idle",
  });
  const setPart = useCallback((part: Part, state: SaveState) => {
    setStates((current) => (current[part] === state ? current : { ...current, [part]: state }));
  }, []);
  const onIdentificationState = useCallback((state: SaveState) => setPart("identification", state), [setPart]);
  const onFundsState = useCallback((state: SaveState) => setPart("funds", state), [setPart]);
  const onBillingState = useCallback((state: SaveState) => setPart("billing", state), [setPart]);
  const onRepresentationState = useCallback((state: SaveState) => setPart("representation", state), [setPart]);
  const onPayerState = useCallback((state: SaveState) => setPart("payer", state), [setPart]);
  const onRepresentativeQuestionsState = useCallback((state: SaveState) => setPart("representative_questions", state), [setPart]);
  // F, B, H and J are statements of the identification: one record, one autosave.
  const identification = useIdentificationForm({ request, text, enqueue, onChange, onSaveState: onIdentificationState });
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const answered = followUpAnswered(request);
  const answeredAt = request.follow_up?.answered_at ?? null;
  const requestedAgainAt = followUpRequestedAgainAt(request);
  const beforeSubmit = followUpBeforeSubmit(request);
  const inquiryConsent = consentGiven(request, INQUIRY_CONSENT);

  const flushers = useContext(AutosaveFlushContext);
  // The send waits for the last saves; a refusal amends what they stored, not the request the click saw.
  const latestRequest = useRef(request);
  useLayoutEffect(() => {
    latestRequest.current = request;
  }, [request]);

  // Staff send the answers for the client only saying how the client confirmed them, like the
  // request's own send (owner 2026-10-30).
  const staffMode = useCabinetStaffMode();
  const [recordOpen, setRecordOpen] = useState(false);
  const stateValues = Object.values(states);
  const anySaving = stateValues.some((state) => state === "saving");
  const overallSaveState = combinedSaveState(stateValues);

  async function send(recordedArg?: StaffConsentRecord | null) {
    const recorded = recordedArg ?? null;
    if (staffMode && !recorded) {
      setRecordOpen(true);
      return;
    }
    // A send also shows what is still missing.
    onShowMissing();
    setSending(true);
    setError("");
    await runWithCleanup(
      async () => {
        const pendingFlushers = flushers ? Array.from(flushers) : [];
        try {
          // The answer typed just before "send" belongs to it: saved first, not after the delay.
          const saved = await Promise.all(pendingFlushers.map((flush) => flush.save()));
          if (!saved.every(Boolean)) {
            setError(text.notSaved);
            return;
          }
          onChange(await enqueue(() => submitLeadFollowUp(request.lead_id, recorded)));
          setRecordOpen(false);
        } catch (cause) {
          const body = errorBody(cause);
          const missing = body?.code === FOLLOW_UP_INCOMPLETE ? missingOfRefusal(body) : null;
          const current = latestRequest.current;
          if (missing && current.follow_up) {
            // The server names what is still open: each block shows it.
            onChange({ ...current, follow_up: { ...current.follow_up, missing } });
            setError(text.followUpIncomplete);
          } else {
            setError(errorMessage(cause, text));
          }
        }
      },
      () => setSending(false),
    );
  }

  const blockContent = (block: FollowUpBlock): ReactNode => {
    switch (block) {
      case "A":
        return <FundsBlock request={request} text={text} enqueue={enqueue} onChange={onChange} onSaveState={onFundsState} />;
      case "R":
        return <RepresentativeQuestionsBlock request={request} text={text} lang={lang} enqueue={enqueue} onChange={onChange} onSaveState={onRepresentativeQuestionsState} />;
      case "B":
        return <RelationshipBlock request={request} form={identification} text={text} enqueue={enqueue} onChange={onChange} />;
      case "C":
        return request.billing ? (
          <div id={SECTION_ANCHORS.paymentRoute} className="scroll-mt-4">
            <BillingSections
              request={request}
              billing={request.billing}
              text={text}
              lang={lang}
              enqueue={enqueue}
              onChange={onChange}
              onSaveState={onBillingState}
              part="route"
              bare
            />
          </div>
        ) : null;
      case "F":
        return <ResidenceBlock form={identification} text={text} lang={lang} guardian={guardian} />;
      case "G":
        return request.representation ? (
          <RepresentationSection
            request={request}
            text={text}
            lang={lang}
            enqueue={enqueue}
            onChange={onChange}
            onSaveState={onRepresentationState}
            mode="follow_up"
          />
        ) : null;
      case "H":
        return <OfficeBlock form={identification} text={text} lang={lang} relatedAsked={request.identification?.pep_related === true} />;
      case "I":
        // Only the copies uploaded since GMED took the document's data down
        // answer the block: an older (e.g. expired) one is not listed here, the
        // lead sees the empty upload under the block's title — without a
        // reason (QA 2026-10-10).
        return (
          <IdentityDocumentSection
            request={request}
            text={text}
            enqueue={enqueue}
            onChange={onChange}
            documents={request.follow_up?.identity_documents}
            bare
          />
        );
      case "J":
        return <SanctionsLinkBlock form={identification} text={text} />;
      case "K":
        return <BirthBlock form={identification} text={text} lang={lang} guardian={guardian} />;
      case "L":
        return (
          <div className="space-y-3">
            <LegalQuestionsSection form={identification} text={text} guardian={guardian} minor={request.minor} bare />
            {/* The paying parent's own questions live in the payer questionnaire, not in the child's block L. */}
            {request.payer && !request.minor ? (
              <PayerSection
                request={request}
                text={text}
                lang={lang}
                identification={identification}
                enqueue={enqueue}
                onChange={onChange}
                onSaveState={onPayerState}
                ownAccountOnly
              />
            ) : null}
          </div>
        );
    }
  };

  return (
    <IdentificationSubjectContext.Provider value={subjectName}>
    <section className="flex flex-col gap-3" data-testid="lead-request-follow-up">
      {/* GMED asked once more after an answer: check and send again (no reason named). */}
      {requestedAgainAt ? (
        <p role="status" className="rounded-xl border border-sky-200 bg-sky-50 px-4 py-3 text-sm leading-relaxed text-sky-900 dark:border-sky-900/50 dark:bg-sky-950/30 dark:text-sky-200" data-testid="lead-request-follow-up-requested-again">
          {text.followUpRequestedAgain(formatAppDate(requestedAgainAt))}
        </p>
      ) : null}
      {/* Answered and unchanged: "please complete and send" would contradict the confirmation below. */}
      {(answered && answeredAt && !beforeSubmit) || (!beforeSubmit && !subjectName) ? null : (
        <CabinetHint testId="lead-request-follow-up-explanation">
          {beforeSubmit ? text.followUpBeforeSubmitIntro : null}
          {subjectName ? <span className={cn("block font-medium", beforeSubmit && "mt-1")} data-testid="lead-request-follow-up-subject">{text.followUpAboutPerson(subjectName)}</span> : null}
        </CabinetHint>
      )}
      {answered && answeredAt ? (
        <p
          role="status"
          className="flex items-start gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-900 dark:border-emerald-900/50 dark:bg-emerald-950/30 dark:text-emerald-200"
          data-testid="lead-request-follow-up-answered"
        >
          <CircleCheck aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
          <span>{text.followUpAnsweredAt(formatPortalTimestamp(answeredAt))}</span>
        </p>
      ) : null}

      {shownBlocks.map((block) => {
        const blockMissing = missingByBlock?.[block];
        return (
          <div key={block} data-testid={`lead-request-follow-up-${block}`}>
            <Section icon={BLOCK_ICONS[block]} title={subjectFirstName && SUBJECT_BLOCKS.has(block) ? `${followUpBlockTitle(request, block, text)} — ${subjectFirstName}` : followUpBlockTitle(request, block, text)}>
              {showMissing && blockMissing ? (
                <MissingList
                  title={text.stepMissingTitle}
                  labels={blockMissing.labels}
                  fields={blockMissing.fields}
                  step="follow_up"
                  testId={`lead-request-follow-up-${block}-missing`}
                />
              ) : null}
              <MissingShownContext.Provider value={showMissing}>{blockContent(block)}</MissingShownContext.Provider>
            </Section>
          </div>
        );
      })}

      {error ? <Banner tone="error">{error}</Banner> : null}
      {!inquiryConsent ? <Banner tone="warning">{text.inquiryConsentMissing}</Banner> : null}

      {staffMode && recordOpen && !beforeSubmit && !answered ? (
        <StaffConsentRecordFields
          lang={lang}
          testId="lead-request-follow-up-submit"
          busy={sending}
          howLabel={cabinetStaffText(lang).sendHint}
          actionLabel={cabinetStaffText(lang).sendForClient}
          actionDisabled={!inquiryConsent || anySaving}
          onRecord={(recorded) => void send(recorded)}
          onCancel={() => setRecordOpen(false)}
        />
      ) : null}

      <StepFooter
        status={<SaveIndicator state={overallSaveState} text={text} />}
      >
        <Button type="button" variant="outline" className="h-auto min-h-11 flex-1 whitespace-normal py-2.5 sm:min-h-9 sm:flex-none sm:py-1.5" onClick={onBack}>
          <ArrowLeft aria-hidden="true" className="size-3.5 shrink-0" />
          {text.back}
        </Button>
        {/* With the follow-up's own send there are three buttons: on a phone «Back» and «Next»
            share the first row and «send» takes the second (QA 2026-11-10, A-6: a ragged bar). */}
        <div className={cn("flex flex-1 flex-wrap gap-2 sm:flex-none", !beforeSubmit && "contents sm:flex")}>
          <Button
            type="button"
            variant={beforeSubmit ? "default" : "outline"}
            className="h-auto min-h-11 flex-1 whitespace-normal py-2.5 sm:min-h-9 sm:flex-none sm:py-1.5"
            // The page saves the entry still in its autosave delay first and judges the fresh
            // response (like the base steps): the first press with something missing shows it.
            onClick={onNext}
          >
            {text.next}
            <ArrowRight aria-hidden="true" className="size-3.5 shrink-0" />
          </Button>
          {!beforeSubmit ? <Button
            type="button"
            className="h-auto min-h-11 w-full justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:py-1.5"
            disabled={sending || answered || !inquiryConsent || anySaving}
            onClick={() => void send()}
            data-testid="lead-request-follow-up-submit"
          >
            {sending ? <LoaderCircle aria-hidden="true" className="size-4 shrink-0 animate-spin" /> : <Send aria-hidden="true" className="size-4 shrink-0" />}
            {sending ? text.followUpSending : text.followUpSubmit}
          </Button> : null}
        </div>
      </StepFooter>
    </section>
    </IdentificationSubjectContext.Provider>
  );
}

type Refused = Partial<Record<keyof ExtraAnswers, string>>;

/**
 * Block A, the source of funds: the self-payer's own sources (several of the
 * person list), their words, profession, sector and the proofs; or what the
 * patient knows of a third party's funds. Saved through `…/enhanced-details`,
 * only what changed; the proofs need the consent to process the request data.
 */
const FundsBlock = memo(function FundsBlock({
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
}) {
  const leadId = request.lead_id;
  const extra = request.follow_up;
  const asks = useMemo(() => blockAAsks(request), [request]);
  const asked = useMemo(() => askedExtraFields(asks), [asks]);
  const askedRef = useRef<ReadonlySet<keyof ExtraAnswers>>(EMPTY_ASKED_FIELDS);
  useLayoutEffect(() => {
    askedRef.current = asked;
  }, [asked]);
  const incomingExtra = useMemo(() => draftFromExtra(request.follow_up), [request.follow_up]);
  const [draft, setDraft] = useState<ExtraDraft>(() => draftFromExtra(request.follow_up));
  const savedRef = useRef<ExtraDraft>(draft);
  const queuedDraftRef = useRef<ExtraDraft>(draft);
  const refusedRef = useRef<Refused>({});
  const [refused, setRefused] = useState<Refused>({});
  const consentReady = consentGiven(request, INQUIRY_CONSENT);

  // Another save changed the answers on the server: the draft takes them over
  // where the patient is not typing something else.
  useServerDraftMerge({
    incoming: incomingExtra,
    savedRef,
    queuedDraftRef,
    setDraft,
    diff: diffExtraDraft,
  });

  const save = useCallback(
    (snapshot: ExtraDraft) => {
      const currentAsked = askedRef.current;
      const fields = queuedDraftFields(
        extraPatch(savedRef.current, snapshot, currentAsked),
        extraPatch(queuedDraftRef.current, snapshot, currentAsked),
      );
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        const stillRefused: Refused = {};
        for (const [field, value] of Object.entries(refusedRef.current) as Array<[keyof ExtraDraft, string]>) {
          if (value === extraValue(field, snapshot)) stillRefused[field] = value;
        }
        refusedRef.current = stillRefused;
        const patch = scopedDraftPatch(extraPatch(savedRef.current, snapshot, askedRef.current, stillRefused), fields);
        if (Object.keys(patch).length === 0) return Object.keys(stillRefused).length === 0;
        onSaveState("saving");
        const hasRefused = Object.keys(stillRefused).length > 0;
        const nextSaveState: SaveState = hasRefused ? "error" : "saved";
        try {
          const baseline = savedRef.current;
          const next = await saveLeadEnhancedDetails(leadId, patch);
          const fresh = draftFromExtra(next.follow_up);
          savedRef.current = fresh;
          queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
          setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
          setRefused(stillRefused);
          onSaveState(nextSaveState);
          onChange(next);
          return !hasRefused;
        } catch (cause) {
          const body = errorBody(cause);
          const code = body?.code;
          if (code === PAYER_NOT_SELF || code === PAYER_NOT_THIRD_PARTY) {
            // Who pays changed meanwhile: the request is loaded afresh.
            await reloadLeadRequestQuietly(leadId, onChange);
          }
          const field = extraFieldOf(body?.field);
          if (field) {
            const nextRefused = { ...stillRefused, [field]: extraValue(field, snapshot) };
            refusedRef.current = nextRefused;
            setRefused(nextRefused);
          }
          onSaveState("error");
          return false;
        }
      });
    },
    [enqueue, leadId, onChange, onSaveState],
  );

  useAutosave(draft, save);

  const uploadFundsProof = useCallback(
    async (file: File) => onChange(await uploadLeadFundsProof(leadId, file)),
    [leadId, onChange],
  );
  const removeFundsProof = useCallback(
    async (documentId: string) => onChange(await enqueue(() => withdrawLeadDocument(leadId, documentId))),
    [enqueue, leadId, onChange],
  );

  const errorFor = (field: keyof ExtraDraft) =>
    refused[field] !== undefined && refused[field] === extraValue(field, draft) ? text.invalidField : undefined;
  const controlId = (field: keyof ExtraDraft) => `lead-request-${field}`;
  const control = (field: keyof ExtraDraft) => ({
    id: controlId(field),
    "aria-invalid": Boolean(errorFor(field)) || undefined,
    "aria-describedby": errorFor(field) ? `${controlId(field)}-error` : undefined,
  });
  const options = fundsSourceOptions(extra);

  const sources = (field: ExtraSourceField) => (
    <LabeledField id={controlId(field)} label={text.extraFields[field]} error={errorFor(field)} required>
      <NativeComboboxSelect
        {...control(field)}
        className={selectClass}
        value={draft[field]}
        onChange={(event) => setDraft((current) => ({ ...current, [field]: event.target.value }))}
      >
        <option value="">{text.choose}</option>
        {options.map((source) => (
          <option key={source} value={source}>
            {text.statedFundsSourceOptions[source]}
          </option>
        ))}
      </NativeComboboxSelect>
    </LabeledField>
  );
  // The words are required with the source "other" only, as on the server (`lead_funds::stated`).
  const description = (field: "funds_description" | "payer_funds_description") => (
    <LabeledField id={controlId(field)} label={text.extraFields[field]} error={errorFor(field)} required={fundsDescriptionRequired(draft[field === "funds_description" ? "funds_source" : "payer_funds_source"])} className={FULL_ROW}>
      <textarea
        {...control(field)}
        // 16 px on phones: a smaller text makes iOS zoom into the field.
        className={cn(textareaClass, "text-base md:text-sm")}
        rows={3}
        maxLength={2000}
        autoComplete="off"
        value={draft[field]}
        onChange={(event) => setDraft((current) => ({ ...current, [field]: event.target.value }))}
      />
    </LabeledField>
  );
  // The patient's profession and sector: in a parent's or representative's login they name the patient (owner 2026-10-22).
  const textField = (field: Extract<ExtraTextField, "occupation" | "sector">) => (
    <LabeledField id={controlId(field)} label={extraFieldLabel(text, field, extraWorkSubject(request))} error={errorFor(field)} required>
      <Input
        {...control(field)}
        className={inputClass}
        autoComplete="off"
        maxLength={200}
        value={draft[field]}
        onChange={(event) => setDraft((current) => ({ ...current, [field]: event.target.value }))}
      />
    </LabeledField>
  );

  return (
    <div className="space-y-3">
      {!request.payer && !request.payer_questionnaire ? (
        <p role="note" className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm leading-5 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200" data-testid="lead-request-follow-up-choose-payer">
          {text.extraChoosePayer(text.steps.billing)}
        </p>
      ) : null}
      <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 cabinet-form-grid">
        {asks.payer_funds ? (
          <>
            {sources("payer_funds_source")}
            {description("payer_funds_description")}
          </>
        ) : null}
        {asks.funds ? (
          <>
            {sources("funds_source")}
            {description("funds_description")}
          </>
        ) : null}
        {asks.occupation ? textField("occupation") : null}
        {asks.sector ? textField("sector") : null}
        {asks.sector && !asks.occupation && request.payer_questionnaire?.available ? (
          <CabinetHint className={FULL_ROW}>{text.extraOccupationElsewhere}</CabinetHint>
        ) : null}
        {/* A third party states the funds on the own link: said only when block A asks nothing else (B11). */}
        {payerNoteAlone(request, asks) ? (
          <CabinetHint
            className={FULL_ROW}
            testId="lead-request-follow-up-payer-note"
          >
            {text.extraPayerStatesFunds}
          </CabinetHint>
        ) : null}
      </div>
      {asks.funds_proof ? (
        <FileUploadField
          id="lead-request-funds-proof"
          label={text.extraFields.funds_proof}
          required
          hint={text.selfFundsProofHint}
          emptyText={text.noPayerFundsProof}
          buttonLabel={text.payerFundsProofUpload}
          documents={extra?.funds_proof_documents ?? EMPTY_DOCUMENTS}
          consentReady={consentReady}
          text={text}
          enqueue={enqueue}
          upload={uploadFundsProof}
          remove={removeFundsProof}
          testId="lead-request-funds-proof"
        />
      ) : null}
    </div>
  );
});

/** Block B: why the payer pays, since when the two know each other, and a proof of the relationship. */
const RelationshipBlock = memo(function RelationshipBlock({
  request,
  form,
  text,
  enqueue,
  onChange,
}: {
  request: LeadRequest;
  form: IdentificationForm;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
}) {
  const leadId = request.lead_id;
  const uploadRelationshipProof = useCallback(
    async (file: File) => onChange(await uploadLeadRelationshipProof(leadId, file)),
    [leadId, onChange],
  );
  const removeRelationshipProof = useCallback(
    async (documentId: string) => onChange(await enqueue(() => withdrawLeadDocument(leadId, documentId))),
    [enqueue, leadId, onChange],
  );
  const missing = followUpMissing(request, "B");
  const asks = (key: "payment_background" | "relationship_since") =>
    // An organisation's reason is asked with the payer, in one place (owner 2026-10-24).
    !(key === "payment_background" && paymentReasonAskedWithPayer(request))
    && (missing.includes(key) || Boolean(request.identification?.[key]));
  if (request.payer?.payer_kind !== "third_party") return <p className="text-sm text-muted-foreground">{text.followUpNothingNeeded}</p>;
  return (
    <div className="space-y-3">
      <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 cabinet-form-grid">
        {asks("payment_background") ? <IdentificationFormField form={form} field="payment_background" text={text} required={missing.includes("payment_background")} className={FULL_ROW}>
          <IdentificationTextArea form={form} field="payment_background" />
        </IdentificationFormField> : null}
        {asks("relationship_since") ? <IdentificationFormField form={form} field="relationship_since" text={text} required={missing.includes("relationship_since")}>
          <IdentificationTextInput form={form} field="relationship_since" maxLength={100} />
        </IdentificationFormField> : null}
      </div>
      {request.follow_up?.relationship_proof_documents !== undefined && (missing.includes("relationship_proof_upload") || request.follow_up.relationship_proof_documents.length > 0) ? (
        <FileUploadField
          id="lead-request-relationship-proof"
          label={text.relationshipProofTitle}
          required
          // A certificate fits family only; a friend or an employer shows the relationship otherwise (QA 2026-10-10).
          hint={familyPayer(request) ? text.relationshipProofHint : text.relationshipProofHintOther}
          emptyText={text.noRelationshipProof}
          buttonLabel={text.uploadButton}
          documents={request.follow_up.relationship_proof_documents}
          consentReady={consentGiven(request, INQUIRY_CONSENT)}
          text={text}
          enqueue={enqueue}
          upload={uploadRelationshipProof}
          remove={removeRelationshipProof}
          testId="lead-request-relationship-proof"
        />
      ) : null}
    </div>
  );
});

/** Block K: birth name, place and country of birth (only with the enhanced check). */
const BirthBlock = memo(function BirthBlock({
  form,
  text,
  lang,
  guardian,
}: {
  form: IdentificationForm;
  text: LeadRequestText;
  lang: string;
  guardian: boolean;
}) {
  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 cabinet-form-grid">
      <IdentificationFormField form={form} field="former_names" text={text} guardian={guardian}>
        <IdentificationTextInput form={form} field="former_names" maxLength={200} />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="birth_place" text={text} guardian={guardian} required>
        <IdentificationTextInput form={form} field="birth_place" maxLength={200} />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="birth_country" text={text} guardian={guardian} required>
        <IdentificationCountrySelect form={form} field="birth_country" text={text} lang={lang} guardian={guardian} />
      </IdentificationFormField>
    </div>
  );
});

/** Block F: since when the patient lives in the country, other residences, former citizenships, why there. */
const ResidenceBlock = memo(function ResidenceBlock({
  form,
  text,
  lang,
  guardian,
}: {
  form: IdentificationForm;
  text: LeadRequestText;
  lang: string;
  guardian: boolean;
}) {
  const stayReasonOptions = useMemo(() => pick(text.stayReasonOptions, STAY_REASONS), [text.stayReasonOptions]);
  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 cabinet-form-grid">
      <IdentificationFormField form={form} field="residence_since" text={text} guardian={guardian} required>
        <IdentificationTextInput form={form} field="residence_since" maxLength={60} />
        <p className="mt-1 text-xs leading-5 text-muted-foreground" data-testid="lead-request-residence-since-hint">{text.residenceSinceHint}</p>
      </IdentificationFormField>
      <IdentificationFormField form={form} field="stay_reason" text={text} required>
        <IdentificationChoiceSelect form={form} field="stay_reason" options={stayReasonOptions} text={text} />
      </IdentificationFormField>
      {/* The words right under the reason, only for "other": a named reason says enough (QA 2026-10-10). */}
      {form.draft.stay_reason === "other" ? (
        <IdentificationFormField form={form} field="stay_reason_details" text={text} required className={FULL_ROW}>
          <IdentificationTextArea form={form} field="stay_reason_details" rows={2} />
        </IdentificationFormField>
      ) : null}
      <IdentificationFormField form={form} field="former_citizenships" text={text}>
        <IdentificationCountriesSelect form={form} field="former_citizenships" text={text} lang={lang} />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="other_residences" text={text} className={FULL_ROW}>
        <IdentificationTextArea form={form} field="other_residences" rows={2} />
      </IdentificationFormField>
    </div>
  );
});

/** Block H: the public office behind the patient's own "yes". */
const OfficeBlock = memo(function OfficeBlock({
  form,
  text,
  lang,
  relatedAsked,
}: {
  form: IdentificationForm;
  text: LeadRequestText;
  lang: string;
  /** The "yes" was about a close person: who that is to the patient is asked too. */
  relatedAsked: boolean;
}) {
  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 cabinet-form-grid">
      <IdentificationFormField form={form} field="pep_office" text={text} required className="sm:col-span-2">
        <IdentificationTextInput form={form} field="pep_office" maxLength={2000} />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="pep_country" text={text} required>
        <IdentificationCountrySelect form={form} field="pep_country" text={text} lang={lang} />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="pep_period" text={text} required>
        <IdentificationTextInput form={form} field="pep_period" maxLength={2000} />
      </IdentificationFormField>
      {relatedAsked ? (
        <IdentificationFormField form={form} field="pep_relationship" text={text} required className="sm:col-span-2">
          <IdentificationTextInput form={form} field="pep_relationship" maxLength={2000} />
        </IdentificationFormField>
      ) : null}
      <IdentificationFormField form={form} field="pep_wealth_origin" text={text} required className={FULL_ROW}>
        <IdentificationTextArea form={form} field="pep_wealth_origin" />
      </IdentificationFormField>
    </div>
  );
});

/** Block J: who the link is to, what kind of link it is, since when and to what extent. */
const SanctionsLinkBlock = memo(function SanctionsLinkBlock({ form, text }: { form: IdentificationForm; text: LeadRequestText }) {
  const sanctionsLinkKindOptions = useMemo(
    () => pick(text.sanctionsLinkKindOptions, SANCTIONS_LINK_KINDS),
    [text.sanctionsLinkKindOptions],
  );
  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 cabinet-form-grid">
      <IdentificationFormField form={form} field="sanctions_link_name" text={text} required className="sm:col-span-2">
        <IdentificationTextInput form={form} field="sanctions_link_name" maxLength={2000} />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="sanctions_link_kind" text={text} required>
        <IdentificationChoiceSelect
          form={form}
          field="sanctions_link_kind"
          options={sanctionsLinkKindOptions}
          text={text}
        />
      </IdentificationFormField>
      <IdentificationFormField form={form} field="sanctions_link_since_extent" text={text} required className={FULL_ROW}>
        <IdentificationTextArea form={form} field="sanctions_link_since_extent" />
      </IdentificationFormField>
    </div>
  );
});

/** The options of a list in its order. */
function pick<Key extends string>(labels: Record<Key, string>, order: readonly Key[]): Record<string, string> {
  return Object.fromEntries(order.map((key) => [key, labels[key]]));
}
