import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, Check, CircleAlert, Info, Share2, ShieldCheck, UsersRound } from "lucide-react";
import { cabinetStaffText, useCabinetStaffMode } from "./lead-request-staff-mode";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { checkboxClass } from "@/components/record-workspace/primitives/design-tokens";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { ApiRequestError } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useInAppNavigationBlocker } from "@/lib/use-unsaved-guard";
import { cn } from "@/lib/utils";
import { CONSENT_RECIPIENTS_INVALID, LEAD_REQUEST_ACCESS_CHANGED, LEAD_REQUEST_GUARDIAN_ONLY, saveLeadTrustedPersons, type StaffConsentRecord } from "./lead-request-api";
import { StaffConsentRecordFields } from "./lead-request-staff-consent";
import { actsAsGuardian } from "./lead-request-access";
import { choiceOnlyByGuardian, choosesForChild } from "./lead-request-consent-form";
import { AutosaveFlushContext, CabinetSection, ConsentGivenChip, InfoNote, StepFooter, errorBody, runWithCleanup } from "./lead-request-parts";
import type { StepProps } from "./lead-request-step-frame";
import { asLeadCabinetLang } from "./lead-request-text";
import { TrustedPersonsEditor, TrustedPersonsList } from "./lead-trusted-persons-editor";
import { acceptedDefaultNo, disclosureChanged, disclosureChangedFromSaved, disclosureDraft, disclosureProblem, disclosureToSend, draftIndexOfSent, mergeDisclosureDraft, onlyWithdraws, recipientFieldOfServer, recipientsToSend, type DisclosureDraft, type RecipientDraft, type RecipientField } from "./lead-trusted-persons-model";
import { disclosureConsentText, disclosureSubject, disclosureWording, trustedPersonsText } from "./lead-trusted-persons-text";

export function DisclosureStep({ request, text: common, lang, enqueue, onChange, nav }: StepProps) {
  const { user } = useAuth();
  const staffMode = useCabinetStaffMode();
  const viewerId = staffMode ? undefined : user?.id;
  const text = trustedPersonsText(lang);
  const wording = disclosureWording(text, request);
  const [draft, setDraft] = useState(() => disclosureDraft(request, viewerId));
  const serverKey = useMemo(
    () => JSON.stringify([request.disclosure ?? null, request.trusted_persons ?? null, request.disclosure_company_name ?? null]),
    [request.disclosure, request.trusted_persons, request.disclosure_company_name],
  );
  const [seenServerKey, setSeenServerKey] = useState(serverKey);
  const [editedHere, setEditedHere] = useState(false);
  const editedRef = useRef(false);
  const markEdited = useCallback((edited: boolean) => {
    editedRef.current = edited;
    setEditedHere(edited);
  }, []);
  const savedDraft = useMemo(
    () => disclosureDraft(request, viewerId),
    [request, viewerId],
  );
  const savedSentPersons = useMemo(() => recipientsToSend(savedDraft.persons), [savedDraft]);
  if (seenServerKey !== serverKey) {
    setSeenServerKey(serverKey);
    if (!editedHere) setDraft(savedDraft);
  }
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef<Promise<boolean> | null>(null);
  const held = useRef(false);
  const flushers = useContext(AutosaveFlushContext);
  const ownMinor = choiceOnlyByGuardian(request);
  const changed = disclosureChangedFromSaved(draft, savedDraft, savedSentPersons, Boolean(request.disclosure));
  const problem = disclosureProblem(draft);
  const companyName = request.disclosure_company_name?.trim() || request.disclosure?.company_name?.trim() || "GMED";
  const personName = [request.personal_data.first_name, request.personal_data.last_name].filter(Boolean).join(" ");
  const [attempted, setAttempted] = useState(false);
  const [consentReset, setConsentReset] = useState(false);
  const [serverProblem, setServerProblem] = useState<{ index: number; field: RecipientField } | null>(null);
  const locked = Boolean(request.submitted_at) && !staffMode;
  const defaultNoPending = staffMode && !request.disclosure && acceptedDefaultNo(draft, request) !== draft;
  const problemMessage = useCallback(
    (current: NonNullable<typeof problem>, personsCount: number) =>
      current === "consent" ? text.consentRequired
        : current === "required" && personsCount > 0 ? text.invalid
          : text[current],
    [text],
  );

  const draftRef = useRef(draft);
  const requestRef = useRef(request);
  useLayoutEffect(() => {
    draftRef.current = draft;
  }, [draft]);
  useLayoutEffect(() => {
    requestRef.current = request;
  }, [request]);
  const latest = useRef<{ save: (recorded?: StaffConsentRecord | null) => Promise<boolean>; draft: DisclosureDraft }>({ save: () => Promise.resolve(true), draft });

  const save = useCallback(async (recordedArg?: StaffConsentRecord | null): Promise<boolean> => {
    const recorded = recordedArg ?? null;
    held.current = false;
    if (saving.current) {
      const ok = await saving.current;
      return ok ? latest.current.save(recorded) : false;
    }
    if (!editedRef.current && !recorded) return true;
    const base = requestRef.current;
    const current = recorded ? acceptedDefaultNo(draftRef.current, base) : draftRef.current;
    if (ownMinor) return true;
    if (!disclosureChanged(current, base, viewerId)) {
      markEdited(false);
      return true;
    }
    const problemNow = disclosureProblem(current);
    if (problemNow) {
      setAttempted(true);
      setError(problemMessage(problemNow, current.persons.length));
      held.current = true;
      return false;
    }
    if (staffMode && !recorded) {
      setError(cabinetStaffText(lang).recordFirst);
      return false;
    }
    if (base.submitted_at && !staffMode && !onlyWithdraws(current, base)) {
      const stored = disclosureDraft(base, viewerId);
      draftRef.current = stored;
      markEdited(false);
      setDraft(stored);
      setError(common.sentChangeRefused);
      return true;
    }
    setBusy(true);
    setError("");
    const pending = runWithCleanup(
      async () => {
        try {
          const baseline = disclosureDraft(base, viewerId);
          const saved = await enqueue(() => saveLeadTrustedPersons(base.lead_id, disclosureToSend(current, asLeadCabinetLang(lang) ?? "ru"), recorded));
          const merged = mergeDisclosureDraft(draftRef.current, current, disclosureDraft(saved, viewerId), baseline);
          if (JSON.stringify(draftRef.current) === JSON.stringify(current)) markEdited(false);
          draftRef.current = merged;
          requestRef.current = saved;
          setDraft(merged);
          setServerProblem(null);
          onChange(saved);
          return true;
        } catch (cause) {
          const body = errorBody(cause);
          const code = body?.code;
          const field = code === CONSENT_RECIPIENTS_INVALID ? recipientFieldOfServer(body?.field) : null;
          const index = field ? draftIndexOfSent(current.persons, body?.index) : null;
          setServerProblem(field && index !== null ? { index, field } : null);
          if (field && index !== null) setAttempted(true);
          setError(code === "request_already_sent" ? common.sentChangeRefused
            : code === CONSENT_RECIPIENTS_INVALID ? text.invalid
            : code === "disclosure_consent_required" ? text.consentRequired
            : code === "disclosure_version_outdated" ? text.outdated
            : code === "consent_recipients_required" ? text.required
            : code === "disclosure_decision_invalid" ? text.decision : common.errors.request_failed);
          if (code === LEAD_REQUEST_GUARDIAN_ONLY || cause instanceof ApiRequestError && (cause.status === 403 || cause.status === 404)) {
            window.dispatchEvent(new Event(LEAD_REQUEST_ACCESS_CHANGED));
          }
          return false;
        }
      },
      () => {
        saving.current = null;
        setBusy(false);
      },
    );
    saving.current = pending;
    return pending;
  }, [ownMinor, markEdited, problemMessage, text, enqueue, lang, staffMode, viewerId, onChange, common.errors.request_failed, common.sentChangeRefused]);

  useLayoutEffect(() => {
    latest.current = { save, draft };
  }, [save, draft]);
  useEffect(() => {
    const flush = { save: () => latest.current.save(), version: () => JSON.stringify(latest.current.draft), held: () => held.current };
    flushers?.add(flush);
    return () => { flushers?.delete(flush); };
  }, [flushers]);
  useEffect(() => {
    if (!changed || !editedHere || problem || ownMinor || staffMode) return;
    const timer = window.setTimeout(() => { void latest.current.save(); }, 700);
    return () => window.clearTimeout(timer);
  }, [draft, changed, editedHere, problem, ownMinor, staffMode]);
  useEffect(() => {
    if (!changed && !busy) return;
    const warn = (event: BeforeUnloadEvent) => { event.preventDefault(); event.returnValue = ""; };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [changed, busy]);
  useInAppNavigationBlocker(changed || busy);

  const update = useCallback(
    (patch: Partial<DisclosureDraft>) => {
      const next = { ...draftRef.current, ...patch };
      draftRef.current = next;
      markEdited(true);
      setDraft(next);
      setError("");
      setServerProblem(null);
    },
    [markEdited],
  );
  const handlePersonsChange = useCallback(
    (persons: RecipientDraft[]) => {
      if (draftRef.current.consentGiven) setConsentReset(true);
      update({ persons, consentGiven: false });
    },
    [setConsentReset, update],
  );
  const lockedPersons = useMemo(
    () => (locked && draft.allowDisclosure === true ? recipientsToSend(draft.persons) : null),
    [draft.allowDisclosure, draft.persons, locked],
  );

  if (ownMinor) return <p className="text-sm text-muted-foreground" data-testid="lead-request-guardian-only">{common.guardianOnly}</p>;

  const state = busy || changed || request.disclosure ? <StatusChip tone={busy || changed ? "warning" : "success"} role="status" data-testid="trusted-persons-save-state">
    {!busy && !changed ? <Check aria-hidden="true" /> : null}
    {busy ? common.saving : changed ? text.unsaved : text.saved}
  </StatusChip> : null;
  const savedByOther = request.disclosure && viewerId && request.disclosure.chosen_by !== viewerId ? request.disclosure : null;
  const lockedAllow = draft.allowDisclosure === true;
  const consentLabel = disclosureConsentText(lang, companyName, disclosureSubject(request));

  if (locked) return <section className="flex flex-col gap-3" data-testid="lead-request-disclosure-step">
    <StatusChip tone="success" role="note" className="items-start gap-2 rounded-lg whitespace-normal px-3 py-2 text-left leading-5" data-testid="disclosure-locked-hint">
      <Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
      <span className="min-w-0 break-words">{common.sentLockedHint}</span>
    </StatusChip>
    <CabinetSection compact icon={Share2} title={text.title} accessory={state}>
      <div className="space-y-3" data-testid="disclosure-locked">
        <div className="flex flex-wrap items-center gap-2" data-testid="disclosure-locked-decision">
          <span className="font-mono text-xs font-medium text-foreground/75">{text.lockedDecision}:</span>
          <StatusChip tone={lockedAllow ? "success" : "neutral"} className="rounded-lg whitespace-normal text-left">{lockedAllow ? text.yes : wording.no}</StatusChip>
        </div>
        {lockedAllow && lockedPersons ? <>
          <TrustedPersonsList persons={lockedPersons} lang={lang} disabled={busy} />
          <div data-testid="disclosure-locked-via-gmed">
            <InfoNote>{text.lockedWithdrawHint}</InfoNote>
          </div>
        </> : null}
      </div>
    </CabinetSection>
    {error ? <StatusChip tone="error" role="alert" className="rounded-lg whitespace-normal px-3 py-2 text-left text-sm"><CircleAlert aria-hidden="true" />{error}</StatusChip> : null}
    {savedByOther ? <p className="px-1 text-xs leading-5 text-muted-foreground" data-testid="disclosure-receipt">{text.savedByOther(savedByOther.chosen_by_name?.trim() || text.otherParent, formatPortalTimestamp(savedByOther.chosen_at))}</p> : null}
    <StepFooter>
      <Button type="button" variant="outline" className="h-auto min-h-11 flex-1 whitespace-normal py-2 sm:min-h-9 sm:flex-none sm:py-1.5" disabled={busy || !nav.onBack} onClick={() => nav.onBack?.()}><ArrowLeft aria-hidden="true" className="size-3.5 shrink-0" />{common.back}</Button>
      <Button type="button" className="h-auto min-h-11 flex-1 whitespace-normal py-2 sm:min-h-9 sm:flex-none sm:py-1.5" disabled={busy || !nav.onNext} onClick={() => nav.onNext?.()}>{common.next}<ArrowRight aria-hidden="true" className="size-3.5 shrink-0" /></Button>
    </StepFooter>
  </section>;

  return <section className="flex flex-col gap-3" data-testid="lead-request-disclosure-step">
    <CabinetSection icon={Share2} title={text.title} accessory={state}>
      <div className="space-y-3" data-testid="trusted-persons-form">
        {actsAsGuardian(request) && !choosesForChild(request) ? <div className="flex items-start gap-2.5 rounded-lg border border-border/60 bg-muted/40 p-3 text-sm leading-6">
          <ShieldCheck aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
          <p>{text.representativeContext(personName)}</p>
        </div> : null}
        <p className="text-sm leading-6 text-foreground/85">{wording.introduction}</p>
        <fieldset className="space-y-3" disabled={busy}>
          <legend className="mb-3 text-sm font-semibold">{text.question}</legend>
          <div className="grid gap-2 xl:grid-cols-2">
            {[false, true].map((allow) => <label key={String(allow)} className={cn(
              "flex min-h-11 min-w-0 cursor-pointer items-start gap-3 rounded-lg border px-3 py-2.5 text-sm leading-6 transition-colors focus-within:ring-2 focus-within:ring-ring focus-within:ring-offset-2",
              draft.allowDisclosure === allow ? "border-primary/40 bg-primary/10 font-medium text-foreground" : "border-border bg-card hover:border-primary/40 hover:bg-muted/40",
              busy && "cursor-wait",
            )}>
              <input type="radio" name={`disclosure-${request.lead_id}`} aria-label={allow ? text.yes : wording.no} className="mt-1 size-4 shrink-0 accent-[var(--brand)]" checked={draft.allowDisclosure === allow} data-testid={allow ? "disclosure-yes" : "disclosure-no"} onChange={() => { setConsentReset(false); update({ allowDisclosure: allow, consentGiven: false, answered: true }); }}
                onClick={() => { if (draftRef.current.allowDisclosure === allow && !draftRef.current.answered) update({ answered: true }); }} />
              <span className="min-w-0 break-words">{allow ? text.yes : wording.no}</span>
            </label>)}
          </div>
        </fieldset>
      </div>
    </CabinetSection>

    {draft.allowDisclosure === true ? <>
      <CabinetSection icon={UsersRound} title={text.personsHeading}>
        <TrustedPersonsEditor persons={draft.persons} lang={lang} disabled={busy} showErrors={attempted} serverProblem={serverProblem} onChange={handlePersonsChange} />
      </CabinetSection>
      <CabinetSection icon={ShieldCheck} title={text.consentHeading}>
        <label className="flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border border-border/60 bg-muted/25 p-3 text-sm leading-6 sm:p-3.5">
          <input type="checkbox" aria-label={consentLabel} className={`${checkboxClass} mt-1 shrink-0`} checked={draft.consentGiven} disabled={busy} data-testid="disclosure-consent"
            aria-invalid={attempted && problem === "consent" ? true : undefined} onChange={(event) => { setConsentReset(false); update({ consentGiven: event.currentTarget.checked }); }} />
          <span className="min-w-0 break-words">{consentLabel}</span>
        </label>
        {staffMode && !changed && !busy && draft.consentGiven && request.disclosure?.consent_given ? <div data-testid="disclosure-consent-given">
          <ConsentGivenChip>{common.consentGivenAt(formatPortalTimestamp(request.disclosure.chosen_at))}</ConsentGivenChip>
        </div> : null}
        {consentReset && !draft.consentGiven ? <p role="status" className="px-1 text-xs leading-5 text-amber-700 dark:text-amber-300" data-testid="disclosure-consent-reset">{text.consentReset}</p> : null}
        <a className="inline-flex min-h-10 items-center gap-1.5 py-1 text-sm font-medium text-[var(--brand)] underline underline-offset-4 sm:min-h-0 sm:py-0" href={`/legal?notice=form&lang=${lang}#privacy`} target="_blank" rel="noreferrer"><ShieldCheck aria-hidden="true" className="size-3.5 shrink-0" />{text.privacy}</a>
      </CabinetSection>
    </> : null}

    {staffMode && (changed || defaultNoPending) && !problem ? (
      <StaffConsentRecordFields lang={lang} testId="disclosure" busy={busy}
        hint={changed ? cabinetStaffText(lang).recordChanges : cabinetStaffText(lang).recordDefaultNo}
        onRecord={(recorded) => void latest.current.save(recorded)} />
    ) : null}
    {error || (changed && problem) ? <StatusChip tone={error ? "error" : "warning"} role={error ? "alert" : "status"} className="rounded-lg whitespace-normal px-3 py-2 text-left text-sm">
      <CircleAlert aria-hidden="true" />{error || problemMessage(problem!, draft.persons.length)}
    </StatusChip> : null}
    {draft.allowDisclosure === true ? <p className="px-1 text-xs leading-5 text-muted-foreground">{text.footer}</p> : null}
    {savedByOther ? <p className="px-1 text-xs leading-5 text-muted-foreground" data-testid="disclosure-receipt">{text.savedByOther(savedByOther.chosen_by_name?.trim() || text.otherParent, formatPortalTimestamp(savedByOther.chosen_at))}</p> : null}
    <StepFooter>
      <Button type="button" variant="outline" className="h-auto min-h-11 flex-1 whitespace-normal py-2 sm:min-h-9 sm:flex-none sm:py-1.5" disabled={busy || !nav.onBack} onClick={() => nav.onBack?.()}><ArrowLeft aria-hidden="true" className="size-3.5 shrink-0" />{common.back}</Button>
      <Button type="button" className="h-auto min-h-11 flex-1 whitespace-normal py-2 sm:min-h-9 sm:flex-none sm:py-1.5" disabled={busy || !nav.onNext} onClick={() => nav.onNext?.()}>{common.next}<ArrowRight aria-hidden="true" className="size-3.5 shrink-0" /></Button>
    </StepFooter>
  </section>;
}
