import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { FileSignature, LoaderCircle } from "lucide-react";
import { cabinetStaffText, useCabinetStaffMode } from "./lead-request-staff-mode";
import { StaffConsentRecordFields } from "./lead-request-staff-consent";

import { checkboxClass } from "@/components/record-workspace/primitives/design-tokens";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { cn } from "@/lib/utils";

import {
  CONSENT_CHOICE_BY_GUARDIAN,
  CONSENT_FORM_CHANNELS,
  CONSENT_FORM_CORE,
  CONSENT_RECIPIENTS_INVALID,
  CONSENT_RECIPIENTS_REQUIRED,
  NO_CONSENT_FORM_CHOICES,
  hasCoreConsents,
  saveLeadConsentFormChoicesAndRefresh,
  type ConsentFormChoices,
  type LeadRequest,
  type StaffConsentRecord,
} from "./lead-request-api";
import { actsAsGuardian } from "./lead-request-access";
import { consentFormText } from "./lead-request-consent-form-text";
import { leadRequestText } from "./lead-request-text";
import { AutosaveFlushContext, CabinetGoToContext, CabinetSection as Section, ConsentGivenChip, InfoNote, RequiredMark, errorBody, errorMessage, useAutosave, type AutosaveFlush, type RequestQueue } from "./lead-request-parts";
import type { SaveState } from "./lead-request-model";

import { disclosureDefaultsToNo, storedTrustedPersons, trustedPersonsPath } from "./lead-trusted-persons-model";
import { trustedPersonsText } from "./lead-trusted-persons-text";

export function savedDisclosureAllowed(request: Pick<LeadRequest, "disclosure" | "consent_form">): boolean {
  // Unrelated consent edits preserve a historical choice; only the disclosure step grants a new one.
  return request.disclosure ? request.disclosure.allow_disclosure && request.disclosure.consent_given : request.consent_form?.choices?.named_recipients === true;
}

/** Whether the draft differs from what is saved (nothing saved counts as "all unticked"). */
export function consentFormChanged(
  draft: ConsentFormChoices,
  saved: ConsentFormChoices | null | undefined,
): boolean {
  const base = saved ?? NO_CONSENT_FORM_CHOICES;
  return (Object.keys(NO_CONSENT_FORM_CHOICES) as (keyof ConsentFormChoices)[]).some(
    (key) => key !== "named_recipients" && draft[key] !== base[key],
  );
}

/**
 * A parent or guardian chooses for a minor: the texts speak of the child's data (QA 2026-10-12, A2-06).
 * So do staff who record the choice of a minor's parents (owner 2026-10-30).
 */
export function choosesForChild(request: Pick<LeadRequest, "access_kind" | "minor">): boolean {
  return actsAsGuardian(request) && request.minor === true;
}

/**
 * The lead's own login of a minor chooses nothing: only a parent's or the guardian's choice counts
 * for the child's form (QA 2026-10-12, A3-01; the server answers 409 `consent_choice_by_guardian`).
 */
export function choiceOnlyByGuardian(request: Pick<LeadRequest, "access_kind" | "minor">): boolean {
  return request.access_kind === "self" && request.minor === true;
}

/**
 * The person's own choice of the options of the consent form «Einverständniserklärung zur
 * Datenübermittlung» (Anlage 1), 2026-10-12. Nothing is ticked in advance; the choice counts only
 * after the person's checkbox changes are saved automatically, and every save is kept. The generated form ticks
 * only what was chosen here; without a saved choice GMED sends the form for a paper signature.
 *
 * The three consents the service runs on are part of every saved choice (QA 2026-10-12, A2-02):
 * an empty or partial "choice" is no consent, so "save" waits for them. A parent of a minor
 * chooses for the child; the child's form names the parent who chose.
 */
/** The sent state of the options (owner 2026-10-26). */
export function sentConsentText(lang: string): string {
  switch (lang) {
    case "de": return "Ihre Anfrage ist gesendet. Ändern oder widerrufen können Sie Ihre Einwilligung jederzeit über Ihren Kontakt bei GMED.";
    case "uk": return "Заявку надіслано. Змінити або відкликати згоду можна будь-коли через ваш контакт у GMED.";
    case "en": return "Your request has been sent. You can change or withdraw your consent at any time through your contact at GMED.";
    default: return "Заявка отправлена. Изменить или отозвать согласие можно в любое время через вашего контакта в GMED.";
  }
}

export function ConsentFormChoicesSection({
  request,
  lang,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState?: (state: SaveState) => void;
}) {
  const form = request.consent_form;
  const forChild = choosesForChild(request);
  // A Vormund decides for the child without being its parent (QA 2026-11-01, R2-E).
  const guardianship = request.representation?.custody === "guardian";
  const text = useMemo(() => consentFormText(lang, forChild, guardianship), [lang, forChild, guardianship]);
  const [draft, setDraft] = useState<ConsentFormChoices>(form?.choices ?? NO_CONSENT_FORM_CHOICES);
  const recipients = storedTrustedPersons(request);
  const personsText = trustedPersonsText(lang);
  const goTo = useContext(CabinetGoToContext);
  const [baseline, setBaseline] = useState(form);
  const savedRef = useRef(form);
  useLayoutEffect(() => { savedRef.current = form; }, [form]);
  // A server refresh may carry the other parent's choice. Adopt it only when
  // this tab has no local edits, comparing against the previous server value.
  if (form?.chosen_at !== baseline?.chosen_at) {
    const locallyChanged = consentFormChanged(draft, baseline?.choices ?? null);
    setBaseline(form);
    if (!locallyChanged) {
      setDraft(form?.choices ?? NO_CONSENT_FORM_CHOICES);
    }
  }
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // A sent request is read-only (owner 2026-10-26: «якщо вже відправили то вже
  // відправили»): changes and withdrawals go through the contact at GMED.
  // Staff record the client's options with how the client gave them, also after the send
  // (owner 2026-10-29): nothing saves on its own, only «Record the consent».
  const staffMode = useCabinetStaffMode();
  const sent = Boolean(request.submitted_at) && !staffMode;
  const ownMinor = choiceOnlyByGuardian(request);
  const namedRecipients = savedDisclosureAllowed(request);
  const version = form?.version;
  // Only the person's own ticks are saved (QA 2026-10-31, B-2): a newer choice of the other parent
  // that reached this tab is never written back in this person's name.
  const editedRef = useRef(false);
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const sentRef = useRef(sent);
  sentRef.current = sent;
  // A partial choice keeps the step (it is no consent). Leaving the step then marks the required
  // boxes that are not ticked, instead of a refusal that names nothing (QA 2026-11-10, finding 5).
  const [attempted, setAttempted] = useState(false);
  const attemptedRef = useRef(false);
  const flushers = useContext(AutosaveFlushContext);
  const onSaveStateRef = useRef(onSaveState);
  onSaveStateRef.current = onSaveState;
  useEffect(() => {
    if (staffMode) return;
    const flush: AutosaveFlush = {
      save: () => {
        if (!sentRef.current && editedRef.current && consentFormChanged(draftRef.current, savedRef.current?.choices) && !hasCoreConsents(draftRef.current)) {
          attemptedRef.current = true;
          setAttempted(true);
          onSaveStateRef.current?.("error");
        }
        // The choice itself is saved (or held back) by the autosave of this section.
        return Promise.resolve(true);
      },
      version: () => undefined,
    };
    flushers?.add(flush);
    return () => { flushers?.delete(flush); };
  }, [flushers, staffMode]);
  const save = useCallback(async (snapshot: ConsentFormChoices, recorded: StaffConsentRecord | null = null): Promise<boolean> => {
    if (!version || ownMinor) return true;
    // Unchanged choices must not queue behind running file uploads and stall switching steps or requests.
    if (!editedRef.current && !recorded) return true;
    if (!consentFormChanged(snapshot, savedRef.current?.choices)) return true;
    return enqueue(async () => {
      // Recheck inside the shared queue: a timer and Next can flush the same choice.
      if (!editedRef.current && !recorded) return true;
      // The request was sent meanwhile (the other parent, another tab): the boxes are locked now,
      // so a choice not saved before can never be completed or saved. It goes, and nobody is
      // held on the step for it (QA 2026-11-10, A-1).
      if (sentRef.current && !recorded) {
        editedRef.current = false;
        setDraft(savedRef.current?.choices ?? NO_CONSENT_FORM_CHOICES);
        onSaveState?.("idle");
        return true;
      }
      if (!consentFormChanged(snapshot, savedRef.current?.choices)) return true;
      if (!hasCoreConsents(snapshot)) {
        // Once the step was to be left with a partial choice, the step's indicator says "not saved".
        onSaveState?.(attemptedRef.current ? "error" : "idle");
        return false;
      }
      setBusy(true);
      setError("");
      onSaveState?.("saving");
      try {
        const saved = await saveLeadConsentFormChoicesAndRefresh(
          request.lead_id, { ...snapshot, named_recipients: namedRecipients }, version, lang, [], recorded,
        );
        savedRef.current = saved.consent_form;
        setBaseline(saved.consent_form);
        // Keep any choices made while this request was being saved.
        setDraft((current) => consentFormChanged(current, snapshot) ? current : saved.consent_form?.choices ?? snapshot);
        if (!consentFormChanged(draftRef.current, snapshot)) editedRef.current = false;
        onChange(saved);
        onSaveState?.("saved");
        return true;
      } catch (cause) {
        const code = errorBody(cause)?.code;
        setError(code === "disclosure_choice_changed" ? personsText.outdated
          : code === "consent_core_required" ? text.coreRequired
          : code === CONSENT_CHOICE_BY_GUARDIAN ? text.byGuardianOnly
          : code === CONSENT_RECIPIENTS_REQUIRED ? text.recipientsRequired
          : code === CONSENT_RECIPIENTS_INVALID ? text.recipientsInvalid
          : errorMessage(cause, leadRequestText(lang)));
        onSaveState?.("error");
        return false;
      } finally {
        setBusy(false);
      }
    });
  }, [version, ownMinor, enqueue, request.lead_id, namedRecipients, lang, onChange, onSaveState, personsText.outdated, text]);
  // Staff: the timer and leaving the step save nothing; an unrecorded change keeps the step.
  const staffAutosave = useCallback((snapshot: ConsentFormChoices): boolean =>
    !version || ownMinor || !consentFormChanged(snapshot, savedRef.current?.choices), [version, ownMinor]);
  useAutosave(draft, staffMode ? staffAutosave : save);
  if (!form) return null;
  if (choiceOnlyByGuardian(request)) {
    return (
      <div data-testid="lead-request-consent-form">
        <Section icon={FileSignature} title={text.title}>
          <p className="text-sm text-muted-foreground" data-testid="lead-request-consent-form-by-guardian">
            {text.byGuardianOnly}
          </p>
        </Section>
      </div>
    );
  }
  const changed = consentFormChanged(draft, form.choices);
  const coreTicked = hasCoreConsents(draft);
  // Some boxes ticked, the three required ones not all: nothing of it is saved.
  const partial = !sent && !staffMode && changed && !coreTicked;
  const markMissing = attempted && partial;

  // The step-4 answer as one line with a jump back, not repeated as a block (owner 2026-10-26, C3).
  // Not answered counts as "no" (owner decision 2026-10-22). The printed form is unchanged.
  const disclosureAnswer = !request.disclosure && !disclosureDefaultsToNo(request) ? text.disclosureUnanswered
    : savedDisclosureAllowed(request) ? text.disclosureYes(recipients.length) : text.disclosureNo;
  const recipientsBlock = (
    <div className="space-y-1" data-testid="lead-request-consent-recipients">
      <p className="text-sm leading-6">
        <span data-testid="disclosure-saved-status">{text.disclosureLabel}: {disclosureAnswer}</span>
        {sent ? null : <span aria-hidden="true" className="text-muted-foreground"> · </span>}
        {/* Inside the cabinet the step opens in place (the choices here are saved first), not by a page load. */}
        {sent ? null : <a
          className="inline-flex min-h-10 items-center py-1 font-medium text-[var(--brand)] underline underline-offset-4 sm:inline sm:min-h-0 sm:py-0"
          href={trustedPersonsPath(request.lead_id)}
          aria-label={personsText.edit}
          data-testid="lead-request-consent-recipients-edit"
          onClick={(event) => {
            if (!goTo || event.metaKey || event.ctrlKey || event.shiftKey) return;
            event.preventDefault();
            goTo("disclosure");
          }}
        >
          {text.disclosureChange}
        </a>}
      </p>
      {!request.disclosure && form.choices?.named_recipients ? <p className="text-xs text-muted-foreground">{personsText.legacy}</p> : null}
    </div>
  );

  const option = (key: keyof ConsentFormChoices) => {
    const missing = markMissing && CONSENT_FORM_CORE.includes(key) && !draft[key];
    return (
    <label key={key} className={cn(
      "flex min-h-11 items-start gap-3 rounded-lg border border-border/60 bg-muted/20 p-2.5 text-sm transition-colors hover:bg-muted/30 focus-within:ring-2 focus-within:ring-ring sm:min-h-0 sm:border-transparent sm:bg-card sm:px-0 sm:py-2",
      !sent && "cursor-pointer",
      missing && "border-destructive/60 px-2.5 ring-1 ring-destructive/60 sm:px-2",
    )}>
      <input
        type="checkbox"
        // Named by the visible text, never by the raw value «on» (labels audit 2026-10-26, S1).
        aria-label={text.options[key]}
        aria-required={CONSENT_FORM_CORE.includes(key) || undefined}
        aria-invalid={missing || undefined}
        aria-describedby={missing ? `lead-request-consent-option-${key}-error` : undefined}
        className={cn(checkboxClass, "mt-0.5")}
        checked={draft[key]}
        disabled={sent}
        data-consent-option={key}
        onChange={(event) => {
          const checked = event.currentTarget.checked;
          editedRef.current = true;
          setDraft((current) => ({ ...current, [key]: checked }));
          setError("");
          onSaveState?.("idle");
        }}
      />
      <span className="leading-relaxed">
        {text.options[key]}
        {/* The same `*` as every other required field, not a word chip (labels audit 2026-10-26, B8). */}
        {CONSENT_FORM_CORE.includes(key) ? (
          <span data-consent-required="">
            <RequiredMark />
            <span className="sr-only"> ({text.required})</span>
          </span>
        ) : null}
        {missing ? (
          <span id={`lead-request-consent-option-${key}-error`} role="alert" className="mt-1 block text-xs font-medium text-destructive" data-testid="lead-request-consent-form-missing-box">
            {text.coreMissingBox}
          </span>
        ) : null}
      </span>
    </label>
    );
  };

  return (
    <div data-testid="lead-request-consent-form">
      <Section icon={FileSignature} title={text.title}>
        <div className="space-y-3">
          <InfoNote>{text.intro}</InfoNote>
          <div className="space-y-2">{CONSENT_FORM_CORE.map(option)}</div>
          {recipientsBlock}
          <fieldset className="space-y-2">
            <legend className="mb-2 font-mono text-xs font-medium text-foreground/75">{text.channelsTitle}</legend>
            <div className="grid gap-2 sm:grid-cols-2">{CONSENT_FORM_CHANNELS.filter((key) => key !== "channel_threema").map(option)}</div>
            <p className="text-xs leading-5 text-foreground/75">{text.channelsRisk}</p>
          </fieldset>
          {sent ? (
            <div className="flex flex-wrap items-center gap-3" data-testid="lead-request-consent-form-sent">
              <p className="text-xs text-muted-foreground">{sentConsentText(lang)}</p>
            </div>
          ) : null}
          {staffMode && changed && coreTicked ? (
            <StaffConsentRecordFields lang={lang} testId="lead-request-consent-form" busy={busy}
              hint={cabinetStaffText(lang).recordChanges} onRecord={(recorded) => void save(draft, recorded)} />
          ) : null}
          {/* Every consent staff record says when it was given, as the single consents do (owner 2026-10-30). */}
          {staffMode && !changed && !busy && form.chosen_at ? (
            <div data-testid="lead-request-consent-form-given">
              <ConsentGivenChip>{leadRequestText(lang).consentGivenAt(formatPortalTimestamp(form.chosen_at))}</ConsentGivenChip>
            </div>
          ) : null}
          <div className="flex flex-wrap items-center gap-3">
            {busy ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : null}
            {/* The step's save indicator covers the own choice; only the other parent's choice is named (B8). */}
            <p className={cn("text-xs", markMissing ? "font-medium text-destructive" : "text-muted-foreground")} aria-live="polite" data-testid="lead-request-consent-form-state">
              {busy ? text.saving : partial
                // Why it is not saved and what to do, not only "not saved yet" next to the step's "saved".
                ? (form.choices ? text.coreIncomplete : text.coreIncompleteOrNone)
                : changed
                ? text.unsaved
                : !staffMode && form.chosen_at && form.chosen_by_me === false
                  ? (form.chosen_by_staff ? text.savedByStaffAt : text.savedByOtherAt)(formatPortalTimestamp(form.chosen_at))
                  : ""}
            </p>
          </div>
          {error ? (
            <p role="alert" className="text-xs text-destructive">
              {error}
            </p>
          ) : null}
        </div>
      </Section>
    </div>
  );
}
