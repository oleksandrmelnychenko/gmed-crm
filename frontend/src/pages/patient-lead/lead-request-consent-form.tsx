import { memo, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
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
import { AutosaveFlushContext, CabinetGoToContext, CabinetSection as Section, ConsentGivenChip, InfoNote, RequiredMark, errorBody, errorMessage, runWithCleanup, useAutosave, type AutosaveFlush, type RequestQueue } from "./lead-request-parts";
import type { SaveState } from "./lead-request-model";

import { disclosureDefaultsToNo, storedTrustedPersons, trustedPersonsPath } from "./lead-trusted-persons-model";
import { trustedPersonsText } from "./lead-trusted-persons-text";

export function savedDisclosureAllowed(request: Pick<LeadRequest, "disclosure" | "consent_form">): boolean {
  return request.disclosure ? request.disclosure.allow_disclosure && request.disclosure.consent_given : request.consent_form?.choices?.named_recipients === true;
}

export function consentFormChanged(
  draft: ConsentFormChoices,
  saved: ConsentFormChoices | null | undefined,
): boolean {
  const base = saved ?? NO_CONSENT_FORM_CHOICES;
  return (Object.keys(NO_CONSENT_FORM_CHOICES) as (keyof ConsentFormChoices)[]).some(
    (key) => key !== "named_recipients" && draft[key] !== base[key],
  );
}

export function choosesForChild(request: Pick<LeadRequest, "access_kind" | "minor">): boolean {
  return actsAsGuardian(request) && request.minor === true;
}

export function choiceOnlyByGuardian(request: Pick<LeadRequest, "access_kind" | "minor">): boolean {
  return request.access_kind === "self" && request.minor === true;
}

export function sentConsentText(lang: string): string {
  switch (lang) {
    case "de": return "Ihre Anfrage ist gesendet. Ändern oder widerrufen können Sie Ihre Einwilligung jederzeit über Ihren Kontakt bei GMED.";
    case "uk": return "Заявку надіслано. Змінити або відкликати згоду можна будь-коли через ваш контакт у GMED.";
    case "en": return "Your request has been sent. You can change or withdraw your consent at any time through your contact at GMED.";
    default: return "Заявка отправлена. Изменить или отозвать согласие можно в любое время через вашего контакта в GMED.";
  }
}

export const ConsentFormChoicesSection = memo(function ConsentFormChoicesSection({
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
  const guardianship = request.representation?.custody === "guardian";
  const text = consentFormText(lang, forChild, guardianship);
  const [draft, setDraft] = useState<ConsentFormChoices>(form?.choices ?? NO_CONSENT_FORM_CHOICES);
  const recipients = storedTrustedPersons(request);
  const personsText = trustedPersonsText(lang);
  const goTo = useContext(CabinetGoToContext);
  const [baseline, setBaseline] = useState(form);
  const savedRef = useRef(form);
  useLayoutEffect(() => { savedRef.current = form; }, [form]);
  if (form?.chosen_at !== baseline?.chosen_at) {
    const locallyChanged = consentFormChanged(draft, baseline?.choices ?? null);
    setBaseline(form);
    if (!locallyChanged) {
      setDraft(form?.choices ?? NO_CONSENT_FORM_CHOICES);
    }
  }
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const staffMode = useCabinetStaffMode();
  const sent = Boolean(request.submitted_at) && !staffMode;
  const ownMinor = choiceOnlyByGuardian(request);
  const namedRecipients = savedDisclosureAllowed(request);
  const version = form?.version;
  const editedRef = useRef(false);
  const draftRef = useRef(draft);
  const sentRef = useRef(sent);
  const [attempted, setAttempted] = useState(false);
  const attemptedRef = useRef(false);
  const flushers = useContext(AutosaveFlushContext);
  const onSaveStateRef = useRef(onSaveState);
  useLayoutEffect(() => {
    draftRef.current = draft;
    sentRef.current = sent;
    onSaveStateRef.current = onSaveState;
  }, [draft, sent, onSaveState]);
  useEffect(() => {
    if (staffMode) return;
    const flush: AutosaveFlush = {
      save: () => {
        if (!sentRef.current && editedRef.current && consentFormChanged(draftRef.current, savedRef.current?.choices) && !hasCoreConsents(draftRef.current)) {
          attemptedRef.current = true;
          setAttempted(true);
          onSaveStateRef.current?.("error");
        }
        return Promise.resolve(true);
      },
      version: () => undefined,
    };
    flushers?.add(flush);
    return () => { flushers?.delete(flush); };
  }, [flushers, staffMode]);
  const leadId = request.lead_id;
  const outdatedMessage = personsText.outdated;
  const save = useCallback(async (snapshot: ConsentFormChoices, recorded: StaffConsentRecord | null = null): Promise<boolean> => {
    if (!version || ownMinor) return true;
    if (!editedRef.current && !recorded) return true;
    if (!consentFormChanged(snapshot, savedRef.current?.choices)) return true;
    return enqueue(async () => {
      if (!editedRef.current && !recorded) return true;
      if (sentRef.current && !recorded) {
        editedRef.current = false;
        setDraft(savedRef.current?.choices ?? NO_CONSENT_FORM_CHOICES);
        onSaveStateRef.current?.("idle");
        return true;
      }
      if (!consentFormChanged(snapshot, savedRef.current?.choices)) return true;
      if (!hasCoreConsents(snapshot)) {
        onSaveStateRef.current?.(attemptedRef.current ? "error" : "idle");
        return false;
      }
      setBusy(true);
      setError("");
      onSaveStateRef.current?.("saving");
      return runWithCleanup(async () => {
        try {
          const saved = await saveLeadConsentFormChoicesAndRefresh(
            leadId, { ...snapshot, named_recipients: namedRecipients }, version, lang, [], recorded,
          );
          savedRef.current = saved.consent_form;
          setBaseline(saved.consent_form);
          let nextChoices: ConsentFormChoices | null = null;
          if (saved.consent_form) {
            nextChoices = saved.consent_form.choices;
          }
          setDraft((current) => consentFormChanged(current, snapshot) ? current : (nextChoices ?? snapshot));
          if (!consentFormChanged(draftRef.current, snapshot)) editedRef.current = false;
          onChange(saved);
          const notifySaved = onSaveStateRef.current;
          if (notifySaved) notifySaved("saved");
          return true;
        } catch (cause) {
          const code = errorBody(cause)?.code;
          setError(code === "disclosure_choice_changed" ? outdatedMessage
            : code === "consent_core_required" ? text.coreRequired
            : code === CONSENT_CHOICE_BY_GUARDIAN ? text.byGuardianOnly
            : code === CONSENT_RECIPIENTS_REQUIRED ? text.recipientsRequired
            : code === CONSENT_RECIPIENTS_INVALID ? text.recipientsInvalid
            : errorMessage(cause, leadRequestText(lang)));
          onSaveStateRef.current?.("error");
          return false;
        }
      }, () => {
        setBusy(false);
      });
    });
  }, [enqueue, lang, leadId, namedRecipients, onChange, outdatedMessage, ownMinor, text, version]);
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
  const partial = !sent && !staffMode && changed && !coreTicked;
  const markMissing = attempted && partial;

  const disclosureAnswer = !request.disclosure && !disclosureDefaultsToNo(request) ? text.disclosureUnanswered
    : savedDisclosureAllowed(request) ? text.disclosureYes(recipients.length) : text.disclosureNo;
  const recipientsBlock = (
    <div className="space-y-1" data-testid="lead-request-consent-recipients">
      <p className="text-sm leading-6">
        <span data-testid="disclosure-saved-status">{text.disclosureLabel}: {disclosureAnswer}</span>
        {sent ? null : <span aria-hidden="true" className="text-muted-foreground"> · </span>}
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
          {staffMode && !changed && !busy && form.chosen_at ? (
            <div data-testid="lead-request-consent-form-given">
              <ConsentGivenChip>{leadRequestText(lang).consentGivenAt(formatPortalTimestamp(form.chosen_at))}</ConsentGivenChip>
            </div>
          ) : null}
          <div className="flex flex-wrap items-center gap-3">
            {busy ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : null}
            <p className={cn("text-xs", markMissing ? "font-medium text-destructive" : "text-muted-foreground")} aria-live="polite" data-testid="lead-request-consent-form-state">
              {busy ? text.saving : partial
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
});
