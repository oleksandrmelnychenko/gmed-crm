import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  CalendarDays,
  ClipboardCheck,
  ConciergeBell,
  Files,
  FileSignature,
  IdCard,
  Info,
  Landmark,
  ListChecks,
  LoaderCircle,
  LogOut,
  MapPin,
  MessageSquareText,
  Pencil,
  Phone,
  ReceiptText,
  Scale,
  Send,
  Share2,
  ShieldPlus,
  Upload,
  UserRound,
  UsersRound,
  Wallet,
} from "lucide-react";
import { cabinetStaffText, useCabinetStaffMode } from "./lead-request-staff-mode";

import { Banner, SuccessBanner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { checkboxClass } from "@/components/record-workspace/primitives/design-tokens";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { useAuth } from "@/lib/auth";
import { rememberSignOutNotice } from "@/lib/login-redirect";
import { cn } from "@/lib/utils";

import { FOLLOW_UP_INCOMPLETE, INQUIRY_CONSENT, STAFF_CONSENT_CHANNELS, fetchMyLeadRequest, STAFF_CONSENT_NOTE_MAX, submitLeadRequest, type LeadRequest, type StaffConsentChannel, type StaffConsentRecord } from "./lead-request-api";
import { actsAsGuardian } from "./lead-request-access";
import { followUpAnswered, followUpBeforeSubmit, followUpMissingAll, followUpShown, missingOfRefusal } from "./lead-request-follow-up-model";
import { canSubmit, consentGiven, type SubmitField } from "./lead-request-model";
import { CabinetSection as Section, MissingItemLink, RequiredMark, SentLockHint, StepFooter, errorBody, errorMessage, type RequestQueue, type Step } from "./lead-request-parts";
import { missingListKeys, recipientIsPayer, revealCabinetTarget, type CabinetTarget } from "./lead-request-field-target";
import { hasBaseFormInput, healthConsentMissing, missingByStep, visibleSteps, type StepId } from "./lead-request-steps";
import { requestSummary, type SummaryGroup, type SummaryRow } from "./lead-request-summary";
import { extraWorkSubject, followUpFieldLabel, submitFieldLabel, type LeadRequestText } from "./lead-request-text";

/**
 * Step "send": what will be sent, what is still missing, the confirmation
 * that the statements are complete and true, and the send button.
 */
export function SendStep({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onEdit,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  /** Opens a step and shows the field a missing item names (`CabinetGoTo`). */
  onEdit: (step: Step, target?: CabinetTarget) => void;
}) {
  // Staff send for the client, saying how the client confirmed (owner 2026-10-29).
  const staffMode = useCabinetStaffMode();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  // «Send» pressed without the confirmation: the box is shown and marked, the reason stands at the
  // button (QA 2026-11-10, A-3: a disabled button at the end of a long page said nothing).
  const [declarationAsked, setDeclarationAsked] = useState(false);
  const declarationRef = useRef<HTMLDivElement | null>(null);
  // A send made here leads to the thank-you at the top of the step: on a phone the press
  // happened 2000+ px below it (QA 2026-12-08, T9-02). A request opened already sent stays put.
  const sectionRef = useRef<HTMLElement | null>(null);
  const sentHere = useRef(false);
  useEffect(() => {
    if (!request.submitted_at || !sentHere.current) return;
    sentHere.current = false;
    if (sectionRef.current) revealCabinetTarget({ element: sectionRef.current, field: false });
  }, [request.submitted_at]);
  // Staff say how the client confirmed the details before they send for the client.
  const [sendHow, setSendHow] = useState<StaffConsentChannel | "">("");
  const [sendNote, setSendNote] = useState("");
  const [signingOut, setSigningOut] = useState(false);
  const { logout } = useAuth();
  // The missing items in the parents' words also for staff on a minor's form, as on the steps (owner 2026-10-30).
  const guardian = actsAsGuardian(request);
  // "You: …" and "Other parent: …" in the lists, as on the steps (labels audit 2026-10-26, B5).
  const who = {
    mineSlot: request.representation?.representatives.find((person) => person.mine)?.slot ?? null,
    custody: request.representation?.custody ?? null,
  };
  // Base fields and live country questions share the first submission.
  // Staff follow-up after submission retains its separate send action.
  const byStep = missingByStep(request);
  for (const step of visibleSteps(request)) byStep[step] = byStep[step].filter(hasBaseFormInput);
  const missingSteps = visibleSteps(request).filter(
    (step): step is Exclude<StepId, "send" | "follow_up"> => step !== "send" && step !== "follow_up" && byStep[step].length > 0,
  );
  const shownKeys = new Set(missingSteps.flatMap((step) => byStep[step]));
  const otherMissing = request.progress.missing_for_submit.filter((key) => !shownKeys.has(key));
  // A payer key the paying recipient's field answers is listed as that field, once (QA 2026-10-24, C-1).
  const recipientPays = recipientIsPayer(request);
  for (const step of missingSteps) byStep[step] = missingListKeys(byStep[step], recipientPays);
  const previewMissing = followUpBeforeSubmit(request) ? followUpMissingAll(request) : [];
  const missingCount = shownKeys.size + otherMissing.length + previewMissing.length;
  const inquiryConsent = consentGiven(request, INQUIRY_CONSENT);
  // The health consent holds the sending of the client (owner 2026-11-14): never given or withdrawn.
  const healthConsent = !healthConsentMissing(request);
  // After sending, GMED may ask for more: the neutral pointer to the step (never why).
  const followUpOpen = Boolean(request.submitted_at) && followUpShown(request) && !followUpAnswered(request);
  const ready = canSubmit(request, INQUIRY_CONSENT) && (healthConsent || staffMode);
  const sent = Boolean(request.submitted_at);
  // The request is sent once (owner 2026-10-26): afterwards it is read-only, documents are
  // added on their step, and what GMED asks later goes with the follow-up's own send.
  const sendable = !sent;
  // A server that knows the GwG statements wants them confirmed with every sending.
  const needsDeclaration = request.identification !== undefined;
  const declaredAt = request.identification?.declared_correct_at ?? null;
  // Everything else is there, only the confirmation is not: the one reason «send» does not send.
  const declarationMissing = sendable && ready && needsDeclaration && !confirmed;

  // «Abschließen und abmelden»: the usual sign-out; the login page thanks once.
  async function finish() {
    setSigningOut(true);
    rememberSignOutNotice(text.signedOutThanks);
    try {
      await logout();
    } finally {
      setSigningOut(false);
    }
  }

  async function send(recorded?: StaffConsentRecord) {
    if (needsDeclaration && !confirmed) {
      // Like «Next» on a step: to the box that holds the sending, with the cursor in it.
      setDeclarationAsked(true);
      if (declarationRef.current) revealCabinetTarget({ element: declarationRef.current, field: true });
      return;
    }
    setBusy(true);
    setError("");
    try {
      // After the last entry of step "data", which is saved when that step is left.
      const submitted = await enqueue(() => submitLeadRequest(request.lead_id, needsDeclaration, recorded));
      sentHere.current = Boolean(submitted.submitted_at);
      onChange(submitted);
      // The confirmation belongs to what was sent; a later change is confirmed anew.
      setConfirmed(false);
    } catch (cause) {
      const body = errorBody(cause);
      const missing = body?.code === FOLLOW_UP_INCOMPLETE ? missingOfRefusal(body) : null;
      if (missing) {
        onChange({
          ...request,
          follow_up: {
            ...request.follow_up,
            required: true,
            before_submit: !request.submitted_at,
            blocks: [...new Set([...(request.follow_up?.blocks ?? []), ...Object.keys(missing)])],
            missing,
            answered_at: request.follow_up?.answered_at ?? null,
          },
        });
        setError(text.followUpIncomplete);
      } else {
        setError(body?.code === "declaration_required" ? text.declarationRequired : errorMessage(cause, text));
        // Something the other parent or GMED changed is missing now: the fresh request names it.
        if (body?.code === "personal_data_incomplete") {
          void enqueue(() => fetchMyLeadRequest(request.lead_id)).then(onChange).catch(() => undefined);
        }
      }
    } finally {
      setBusy(false);
    }
  }

  return (
    <section ref={sectionRef} className="flex scroll-mt-4 flex-col gap-3" data-testid="lead-request-send">
      {request.submitted_at ? (
        <>
          <SuccessBanner>
            <p className="font-semibold">{text.sentTitle}</p>
            {/* One thank-you (QA 2026-10-10). No review notice (owner 2026-10-22): it repeated the
                first items of "what happens next" below. */}
            <p data-testid="lead-request-sent">{text.sentBody(formatPortalTimestamp(request.submitted_at))}</p>
          </SuccessBanner>
          {followUpOpen ? (
            <div
              role="note"
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50 px-3 py-2 text-sm text-sky-900 dark:border-sky-900/50 dark:bg-sky-950/30 dark:text-sky-200"
              data-testid="lead-request-follow-up-open"
            >
              {/* One short neutral pointer (QA 2026-10-10): no title, never why. */}
              <span className="flex min-w-0 flex-1 items-start gap-2">
                <Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
                <span className="min-w-0 break-words">{text.followUpOpen}</span>
              </span>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-auto min-h-11 w-full justify-center gap-1.5 whitespace-normal py-2 text-center leading-snug sm:min-h-8 sm:w-auto sm:justify-start sm:py-1 sm:text-left"
                onClick={() => onEdit("follow_up")}
              >
                {text.followUpGo}
                <ArrowRight aria-hidden="true" className="size-3.5 shrink-0" />
              </Button>
            </div>
          ) : null}
          <SentLockHint text={text} />
        </>
      ) : null}
      <Section icon={ClipboardCheck} title={sendable ? text.sendTitle : text.sentSummaryTitle}>
        <RequestSummary groups={requestSummary(request, text, lang)} />
        {missingCount > 0 || !inquiryConsent || !healthConsent ? (
          <div
            className="space-y-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-800 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200"
            data-testid="lead-request-missing"
          >
            <p className="font-medium">{text.missingTitle}</p>
            {/* Every item leads straight to its step and field (owner report 2026-10-21). */}
            {!inquiryConsent ? (
              <ul className="list-disc space-y-0.5 pl-5">
                <li>
                  <MissingItemLink field="inquiry_consent" onClick={() => onEdit("person", { field: "inquiry_consent" })}>
                    {text.inquiryConsentMissing}
                  </MissingItemLink>
                </li>
              </ul>
            ) : null}
            {!healthConsent ? (
              <ul className="list-disc space-y-0.5 pl-5" data-testid="lead-request-missing-health-consent">
                <li>
                  <MissingItemLink field="health_consent" onClick={() => onEdit("documents", { field: "health_consent" })}>
                    {text.healthConsentMissing}
                  </MissingItemLink>
                </li>
              </ul>
            ) : null}
            {/* Grouped by step, each with a way there. */}
            {otherMissing.length > 0 ? <div data-testid="lead-request-missing-other">
              <p className="text-xs font-semibold">{text.furtherDetails}</p>
              <ul className="list-disc space-y-0.5 pl-5">{otherMissing.map((field) => <li key={field}>
                {submitFieldLabel(text, field as SubmitField, guardian, request.payer?.payer_type, request.minor, who)}
              </li>)}</ul>
            </div> : null}
            {missingSteps.map((step) => (
              <div key={step} data-testid={`lead-request-missing-${step}`}>
                <button
                  type="button"
                  className="inline-flex min-h-10 items-center py-1 text-left text-xs font-semibold underline-offset-2 hover:underline sm:inline sm:min-h-0 sm:py-0"
                  onClick={() => onEdit(step, { field: byStep[step][0] })}
                >
                  {text.steps[step]}
                </button>
                <ul className="list-disc space-y-1 pl-5 sm:space-y-0.5">
                  {byStep[step].map((field) => (
                    <li key={field} className="break-words">
                      <MissingItemLink field={field} onClick={() => onEdit(step, { field })}>
                        {submitFieldLabel(text, field as SubmitField, guardian, request.payer?.payer_type, request.minor, who)}
                      </MissingItemLink>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
            {previewMissing.length > 0 ? <div data-testid="lead-request-missing-follow_up">
              <button type="button" className="inline-flex min-h-10 items-center py-1 text-left text-xs font-semibold underline-offset-2 hover:underline sm:inline sm:min-h-0 sm:py-0" onClick={() => onEdit("follow_up", { field: `${previewMissing[0].block}:${previewMissing[0].key}` })}>{text.steps.follow_up}</button>
              <ul className="list-disc space-y-1 pl-5 sm:space-y-0.5">{previewMissing.map(({ block, key }) => <li key={`${block}:${key}`} className="break-words">
                <MissingItemLink field={`${block}:${key}`} onClick={() => onEdit("follow_up", { field: `${block}:${key}` })}>
                  {followUpFieldLabel(text, key, guardian, request.follow_up?.representatives, extraWorkSubject(request))}
                </MissingItemLink>
              </li>)}</ul>
            </div> : null}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-auto min-h-11 w-full max-w-full justify-center gap-1.5 whitespace-normal py-2 text-center leading-snug sm:min-h-9 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
              // To the first field that is still missing, in whichever step it is.
              onClick={() => {
                if (!inquiryConsent) onEdit("person", { field: "inquiry_consent" });
                else if (!healthConsent) onEdit("documents", { field: "health_consent" });
                else if (missingSteps[0]) onEdit(missingSteps[0], { field: byStep[missingSteps[0]][0] });
                else if (previewMissing[0]) onEdit("follow_up", { field: `${previewMissing[0].block}:${previewMissing[0].key}` });
                else onEdit("person");
              }}
            >
              <Pencil aria-hidden="true" className="size-3.5 shrink-0" />
              {text.editData}
            </Button>
          </div>
        ) : null}
      </Section>
      {needsDeclaration && (sendable || declaredAt) ? (
        <Section icon={FileSignature} title={text.declarationTitle}>
          <div ref={declarationRef} className="rounded-lg border border-border bg-muted/10 p-3" data-testid="lead-request-declaration">
            <label className="flex min-h-11 cursor-pointer items-start gap-3 text-sm has-[:disabled]:cursor-default">
              {/* Sent and unchanged: the confirmation given with that sending is shown, not asked again. */}
              <input
                type="checkbox"
                aria-label={text.declarationLabel}
                className={cn(checkboxClass, "mt-0.5")}
                checked={sendable ? confirmed : true}
                disabled={!sendable || busy}
                required
                aria-invalid={declarationMissing && declarationAsked ? true : undefined}
                aria-describedby={declarationMissing ? "lead-request-declaration-reason" : undefined}
                onChange={(event) => setConfirmed(event.target.checked)}
              />
              <span className="min-w-0 space-y-1">
                <span className="block leading-relaxed sm:leading-snug">
                  {text.declarationLabel}
                  {sendable ? <RequiredMark /> : null}
                </span>
                {!sendable && declaredAt ? (
                  <StatusChip tone="info" className="mt-1 rounded-lg whitespace-normal">
                    <CalendarDays aria-hidden="true" />
                    {text.declarationGivenAt(formatPortalTimestamp(declaredAt))}
                  </StatusChip>
                ) : null}
              </span>
            </label>
          </div>
          {/* Why "send" is still off is said once, next to the button
              (`lead-request-submit-reason`); the same hint here printed it
              twice (QA 2026-11-12 S3-18). */}
        </Section>
      ) : null}
      {sendable && staffMode ? (
        <Section icon={Send} title={cabinetStaffText(lang).sendTitle}>
          <div className="grid gap-3 sm:grid-cols-2" data-testid="lead-request-submit-record">
            <label className="block space-y-1.5 text-xs">
              <span className="font-mono font-medium text-foreground/80">{cabinetStaffText(lang).sendHint}<RequiredMark /></span>
              <NativeComboboxSelect
                className="h-11 w-full rounded-lg border border-input bg-background px-3 text-base md:h-10 md:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
                value={sendHow}
                disabled={busy}
                onChange={(event) => setSendHow(event.target.value as StaffConsentChannel | "")}
                data-testid="lead-request-submit-record-how"
              >
                <option value="">—</option>
                {STAFF_CONSENT_CHANNELS.map((channel) => <option key={channel} value={channel}>{cabinetStaffText(lang).channels[channel]}</option>)}
              </NativeComboboxSelect>
            </label>
            <label className="block space-y-1.5 text-xs">
              <span className="font-mono font-medium text-foreground/80">{cabinetStaffText(lang).consentNote}</span>
              <input
                className="h-11 w-full rounded-lg border border-input bg-background px-3 text-base md:h-10 md:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
                maxLength={STAFF_CONSENT_NOTE_MAX}
                value={sendNote}
                disabled={busy}
                onChange={(event) => setSendNote(event.target.value)}
                data-testid="lead-request-submit-record-note"
              />
            </label>
          </div>
        </Section>
      ) : null}
      {error ? <Banner tone="error">{error}</Banner> : null}
      <StepFooter
        status={declarationMissing ? (
          <span
            id="lead-request-declaration-reason"
            role={declarationAsked ? "alert" : undefined}
            className={cn("text-left", declarationAsked && "font-medium text-amber-700 dark:text-amber-300")}
            data-testid="lead-request-submit-reason"
          >
            {text.declarationRequired}
          </span>
        ) : undefined}
      >
        {request.submitted_at ? (
          // Sent already: documents can still be added; the form itself is read-only.
          <Button
            type="button"
            variant="outline"
            className="h-auto min-h-11 w-full justify-center gap-1.5 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:py-1.5"
            onClick={() => onEdit("documents")}
            data-testid="lead-request-go-add-documents"
          >
            <Upload aria-hidden="true" className="size-3.5 shrink-0" />
            {text.addDocumentsAfterSend}
          </Button>
        ) : (
          <Button
            type="button"
            variant="outline"
            className="h-auto min-h-11 flex-1 whitespace-normal py-2.5 sm:min-h-9 sm:flex-none sm:py-1.5"
            onClick={() => onEdit(request.service_preferences ? "services" : "documents")}
          >
            <ArrowLeft aria-hidden="true" className="size-3.5 shrink-0" />
            {text.back}
          </Button>
        )}
        {/* Staff stay signed in: «finish and sign out» is the client's. */}
        {sent && !staffMode ? (
          <Button
            type="button"
            className="h-auto min-h-11 w-full justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:py-1.5"
            disabled={signingOut}
            onClick={() => void finish()}
            data-testid="lead-request-finish"
          >
            {signingOut ? <LoaderCircle aria-hidden="true" className="size-3.5 shrink-0 animate-spin" /> : <LogOut aria-hidden="true" className="size-3.5 shrink-0" />}
            {text.finishAndSignOut}
          </Button>
        ) : null}
        {sendable && staffMode ? (
          // The same primary action as the client's own send, at the same place.
          <Button
            type="button"
            className="h-auto min-h-11 flex-1 justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:flex-none sm:py-1.5"
            // Without the confirmation the button stays pressable and leads to the box (QA 2026-11-10, A-3).
            disabled={!ready || busy || !sendHow}
            aria-describedby={declarationMissing ? "lead-request-declaration-reason" : undefined}
            onClick={() => { if (sendHow) void send({ how: sendHow, note: sendNote }); }}
            data-testid="lead-request-submit-record-save"
          >
            {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 shrink-0 animate-spin" /> : <Send aria-hidden="true" className="size-3.5 shrink-0" />}
            {busy ? text.sending : cabinetStaffText(lang).sendForClient}
          </Button>
        ) : sendable ? (
          <Button
            type="button"
            className="h-auto min-h-11 flex-1 justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:flex-none sm:py-1.5"
            // Without the confirmation nothing is sent: pressed, the button leads to the box and names
            // the reason next to it, as «Next» does on a step (QA 2026-11-10, A-3).
            disabled={!ready || busy}
            aria-describedby={declarationMissing ? "lead-request-declaration-reason" : undefined}
            onClick={() => void send()}
            data-testid="lead-request-submit"
          >
            {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 shrink-0 animate-spin" /> : <Send aria-hidden="true" className="size-3.5 shrink-0" />}
            {busy ? text.sending : text.sendButton}
          </Button>
        ) : null}
      </StepFooter>
    </section>
  );
}

const SUMMARY_ICONS = {
  person: UserRound,
  address: MapPin,
  contact: Phone,
  identity: IdCard,
  representation: UsersRound,
  insurance: ShieldPlus,
  payer: Wallet,
  billing: ReceiptText,
  payment: Landmark,
  legal: Scale,
  follow_up: ListChecks,
  request: MessageSquareText,
  documents: Files,
  services: ConciergeBell,
  disclosure: Share2,
  consent_form: FileSignature,
};

/** The statements of the request, read-only and grouped like the form. */
function RequestSummary({ groups }: { groups: SummaryGroup[] }) {
  return (
    <div className="divide-y divide-border/60" data-testid="lead-request-summary">
      {groups.map((group) => (
        <section key={group.id} className="min-w-0 py-2.5 first:pt-0 last:pb-0" data-testid={`lead-request-summary-${group.id}`}>
          <h4 className="flex items-center gap-2 text-sm font-semibold text-foreground">
            <SectionHeading icon={SUMMARY_ICONS[group.id]}>{group.title}</SectionHeading>
          </h4>
          {group.rows.length === 0 && !group.parts?.length ? (
            <p className="mt-1 text-sm text-muted-foreground">{group.empty}</p>
          ) : (
            <SummaryRows rows={group.rows} />
          )}
          {group.note ? (
            <p className="mt-2 text-xs leading-5 text-muted-foreground" data-testid={`lead-request-summary-${group.id}-note`}>
              {group.note}
            </p>
          ) : null}
          {/* The persons of the group: each representative with the own statements and files. */}
          {group.parts?.map((part) => (
            <div
              key={part.id}
              className="mt-2.5 border-t border-dashed border-border pt-2"
              data-testid={`lead-request-summary-${group.id}-${part.id}`}
            >
              <h5 className="text-sm font-medium text-foreground">{part.title}</h5>
              {part.rows.length === 0 ? (
                <p className="mt-1 text-sm text-muted-foreground">{group.empty}</p>
              ) : (
                <SummaryRows rows={part.rows} />
              )}
            </div>
          ))}
        </section>
      ))}
    </div>
  );
}

/** Rows of the summary: label beside value, or a plain list when no row has a label. */
export function SummaryRows({ rows }: { rows: SummaryRow[] }) {
  if (rows.length === 0) return null;
  if (rows.every((row) => !row.label)) {
    // A plain list: the uploaded files.
    return (
      <ul className="mt-1.5 space-y-1 text-sm">
        {rows.map((row, index) => (
          <li key={`${row.value}-${index}`} className="break-words">
            {row.value}
          </li>
        ))}
      </ul>
    );
  }
  return (
    <dl className="mt-2 divide-y divide-border/40 text-sm sm:divide-y-0 sm:space-y-1.5">
      {rows.map((row, index) => (
        // Stacked on a phone with crisp row dividers, label beside value from the tablet width on. A label
        // can repeat (several trusted persons), so the position keys the row.
        <div key={`${row.label}-${index}`} className="py-1.5 first:pt-0 last:pb-0 sm:grid sm:grid-cols-[minmax(0,2fr)_minmax(0,3fr)] sm:gap-3 sm:py-0">
          <dt className="font-mono text-xs leading-5 text-foreground/75">{row.label}</dt>
          <dd className="min-w-0 whitespace-pre-line [overflow-wrap:anywhere]">{row.value}</dd>
        </div>
      ))}
    </dl>
  );
}
