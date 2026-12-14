import { useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, ArrowRight } from "lucide-react";

import { Button } from "@/components/ui/button";
import { LANGUAGE_OPTIONS } from "@/components/ui/language-multi-select";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { preferredLanguageOptions } from "@/pages/leads/model/lead-wizard.model";

import { saveLeadPersonalData, type LeadRequest } from "./lead-request-api";
import { actsAsGuardian } from "./lead-request-access";
import { mergeSavedDraft, queuedDraftFields, sameDraftValue, scopedDraftPatch } from "./lead-request-autosave";
import { invalidFieldsIn, missingFieldKeys, missingListKeys, recipientIsPayer, revealCabinetTarget, type InvalidField } from "./lead-request-field-target";
import {
  combinedSaveState,
  draftFromPersonalData,
  germanZipRefused,
  personalDataPatch,
  rejectedValue,
  type PersonalDraft,
  type PersonalField,
  type RejectedPersonal,
  type SaveState,
  type SubmitField,
} from "./lead-request-model";
import {
  MissingList,
  MissingShownContext,
  SaveBlockedContext,
  SaveIndicator,
  SentLockHint,
  StepFooter,
  StepMissingContext,
  StepRefusedEntryContext,
  errorBody,
  runDraftSave,
  useAutosave,
  type RequestQueue,
} from "./lead-request-parts";
import { useServerDraftSync } from "./lead-request-server-sync";
import type { StepId } from "./lead-request-steps";
import { submitFieldLabel, type LeadRequestText } from "./lead-request-text";

export type StepNav = {
  index: number;
  total: number;
  onBack: (() => void) | null;
  onNext: (() => void) | null;
  missingShown: boolean;
  onShowMissing: () => void;
};

export type StepProps = {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  missing: readonly string[];
  nav: StepNav;
};

export const GRID = "grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3";
export const EMPTY_EXTRA_MISSING: readonly { label: string; field: string | null }[] = [];

export function usePartStates() {
  const [states, setStates] = useState<Record<string, SaveState>>({});
  const [setters] = useState(() => new Map<string, (state: SaveState) => void>());
  const on = useCallback(
    (part: string) => {
      let setter = setters.get(part);
      if (!setter) {
        setter = (state: SaveState) =>
          setStates((current) => (current[part] === state ? current : { ...current, [part]: state }));
        setters.set(part, setter);
      }
      return setter;
    },
    [setters],
  );
  return { state: combinedSaveState(Object.values(states)), on };
}

export function StepFrame({
  testId,
  step,
  request,
  text,
  missing,
  extraMissing: extraMissingProp,
  nav,
  saveState,
  open,
  lockExempt: lockExemptProp,
  children,
}: {
  testId: string;
  step: StepId;
  request: LeadRequest;
  text: LeadRequestText;
  missing: readonly string[];
  extraMissing?: readonly { label: string; field: string | null }[];
  nav: StepNav;
  saveState?: SaveState;
  open?: ReactNode;
  lockExempt?: boolean;
  children: ReactNode;
}) {
  const extraMissing = extraMissingProp ?? EMPTY_EXTRA_MISSING;
  const lockExempt = lockExemptProp ?? false;
  const locked = Boolean(request.submitted_at) && !lockExempt;
  const guardian = actsAsGuardian(request);
  const recipientPays = recipientIsPayer(request);
  const showMissing = nav.missingShown && !locked;
  const { labels, fields, stepMissing } = useMemo(() => {
    if (!showMissing) {
      return { labels: [] as string[], fields: [] as (string | null)[], stepMissing: null };
    }
    const who = {
      mineSlot: request.representation?.representatives.find((person) => person.mine)?.slot ?? null,
      custody: request.representation?.custody ?? null,
    };
    const shownMissing = missingListKeys(missing, recipientPays);
    const nextLabels = [
      ...extraMissing.map((item) => item.label),
      ...shownMissing.map((key) => submitFieldLabel(text, key as SubmitField, guardian, request.payer?.payer_type, request.minor, who)),
    ];
    const nextFields = [...extraMissing.map((item) => item.field), ...shownMissing];
    const nonEmptyFields = nextFields.filter((field): field is string => Boolean(field));
    return {
      labels: nextLabels,
      fields: nextFields,
      stepMissing: { keys: missingFieldKeys(nonEmptyFields, recipientPays), message: text.required },
    };
  }, [showMissing, request.representation, request.payer?.payer_type, request.minor, missing, recipientPays, extraMissing, text, guardian]);
  const next = () => {
    nav.onNext?.();
  };
  const blocked = useContext(SaveBlockedContext);
  const [refusedEntries, setRefusedEntries] = useState<ReadonlySet<object>>(() => new Set());
  const reportRefusedEntry = useCallback((key: object, refused: boolean) => {
    setRefusedEntries((current) => {
      if (current.has(key) === refused) return current;
      const nextSet = new Set(current);
      if (refused) nextSet.add(key);
      else nextSet.delete(key);
      return nextSet;
    });
  }, []);
  const shownSaveState: SaveState | undefined =
    refusedEntries.size > 0 && saveState !== "saving" && !locked ? "error" : saveState;
  const sectionRef = useRef<HTMLElement | null>(null);
  const [invalidState, setInvalidState] = useState<{ blocked: number; fields: InvalidField[] }>({ blocked: 0, fields: [] });
  useEffect(() => {
    if (!blocked) return;
    const frame = window.requestAnimationFrame(() => {
      setInvalidState({ blocked, fields: invalidFieldsIn(sectionRef.current) });
    });
    return () => window.cancelAnimationFrame(frame);
  }, [blocked]);
  const invalid = blocked && invalidState.blocked === blocked ? invalidState.fields : [];
  return (
    <section ref={sectionRef} className="flex flex-col gap-3" data-testid={testId}>
      {locked ? <SentLockHint text={text} /> : null}
      {showMissing ? <MissingList title={text.stepMissingTitle} labels={labels} fields={fields} step={step} testId="lead-request-step-missing" /> : null}
      {invalid.length > 0 && !locked ? (
        <div
          className="rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2.5 text-sm text-destructive"
          data-testid="lead-request-step-invalid"
        >
          <p className="font-medium">{text.stepInvalidTitle}</p>
          <ul className="mt-1.5 list-outside list-disc space-y-1 pl-5 text-sm leading-5 sm:mt-1 sm:space-y-0.5 sm:text-[13px]">
            {invalid.map(({ label, element }) => (
              <li key={label} className="break-words">
                <button
                  type="button"
                  className="inline-flex min-h-10 items-center py-1 text-left align-top underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:inline sm:min-h-0 sm:py-0"
                  onClick={() => { if (element.isConnected) revealCabinetTarget({ element, field: true }); }}
                >
                  {label}
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <MissingShownContext.Provider value={showMissing}>
        <StepMissingContext.Provider value={stepMissing}>
          <StepRefusedEntryContext.Provider value={reportRefusedEntry}>
            {open}
            {locked ? (
              <fieldset disabled className="m-0 min-w-0 space-y-3 border-0 p-0" data-testid="lead-request-step-locked">
                <ReadOnlyScope banner={false}>{children}</ReadOnlyScope>
              </fieldset>
            ) : (
              children
            )}
          </StepRefusedEntryContext.Provider>
        </StepMissingContext.Provider>
      </MissingShownContext.Provider>
      <StepFooter
        status={shownSaveState ? <SaveIndicator state={shownSaveState} text={text} /> : undefined}
      >
        <Button
          type="button"
          variant="outline"
          className="h-auto min-h-11 flex-1 whitespace-normal py-2 sm:min-h-9 sm:flex-none sm:py-1.5"
          disabled={!nav.onBack}
          onClick={() => nav.onBack?.()}
        >
          <ArrowLeft aria-hidden="true" className="size-3.5 shrink-0" />
          {text.back}
        </Button>
        {nav.onNext ? (
          <Button
            type="button"
            className="h-auto min-h-11 flex-1 whitespace-normal py-2 sm:min-h-9 sm:flex-none sm:py-1.5"
            onClick={next}
          >
            {text.next}
            <ArrowRight aria-hidden="true" className="size-3.5 shrink-0" />
          </Button>
        ) : null}
      </StepFooter>
    </section>
  );
}

const personalFieldId = (field: string) => `lead-request-${field}`;

export function usePersonalForm({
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
  const incoming = useMemo(() => draftFromPersonalData(request.personal_data), [request.personal_data]);
  const [draft, setDraft] = useState<PersonalDraft>(incoming);
  const savedRef = useRef<PersonalDraft>(draft);
  const queuedDraftRef = useRef<PersonalDraft>(draft);
  const rejectedRef = useRef<RejectedPersonal>({});
  const [rejectedState, setRejectedState] = useState<RejectedPersonal>({});
  const zipFormatRef = useRef<string | null>(null);
  const failedRef = useRef(false);
  const [fieldErrors, setFieldErrors] = useState<Partial<Record<PersonalField, string>>>({});

  const syncRejected = useCallback((next: RejectedPersonal) => {
    rejectedRef.current = next;
    setRejectedState((current) => (sameDraftValue(current, next) ? current : next));
  }, []);

  const save = useCallback(
    (snapshot: PersonalDraft) => {
      const fields = queuedDraftFields(
        personalDataPatch(savedRef.current, snapshot),
        personalDataPatch(queuedDraftRef.current, snapshot),
      );
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        const rejected: RejectedPersonal = {};
        for (const [field, value] of Object.entries(rejectedRef.current)) {
          if (field === "zip_code" && zipFormatRef.current === value && !germanZipRefused(snapshot)) {
            zipFormatRef.current = null;
            continue;
          }
          if (rejectedValue(field, snapshot)?.value === value) rejected[field as PersonalField] = value;
        }
        const changed = personalDataPatch(savedRef.current, snapshot);
        if (("zip_code" in changed || "country" in changed) && germanZipRefused(snapshot)) {
          const zip = rejectedValue("zip_code", snapshot)?.value ?? "";
          rejected.zip_code = zip;
          zipFormatRef.current = zip;
          syncRejected({ ...rejected });
          setFieldErrors((current) => ({ ...current, zip_code: text.invalidGermanZip }));
        }
        let failed = false;
        let saved = false;
        while (true) {
          const patch = scopedDraftPatch(personalDataPatch(savedRef.current, snapshot, rejected), fields);
          if (Object.keys(patch).length === 0) break;
          onSaveState("saving");
          try {
            const baseline = savedRef.current;
            const next = await saveLeadPersonalData(request.lead_id, patch);
            const fresh = draftFromPersonalData(next.personal_data);
            savedRef.current = fresh;
            queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
            setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
            saved = true;
            onChange(next);
            break;
          } catch (cause) {
            const body = errorBody(cause);
            const field = typeof body?.field === "string" ? body.field : "";
            const refused = field in patch ? rejectedValue(field, snapshot) : null;
            if (!refused) { failed = true; break; }
            rejected[refused.field] = refused.value;
            syncRejected({ ...rejected });
            setFieldErrors((current) => ({ ...current, [field]:
              body?.code === "minor_needs_guardian" ? text.minorNeedsGuardian :
              body?.code === "dob_staff_only" ? text.dobStaffOnly :
              field === "phone" ? text.invalidPhone : text.invalidField,
            }));
          }
        }
        syncRejected({ ...rejected });
        const wasFailed = failedRef.current;
        const clearedName = (["first_name", "last_name"] as const).some(
          (field) => Boolean(savedRef.current[field].trim()) && !snapshot[field].trim(),
        );
        failedRef.current = failed || Object.keys(rejected).length > 0 || clearedName;
        if (failedRef.current) onSaveState("error");
        else if (saved || wasFailed) onSaveState("saved");
        return !failedRef.current;
      });
    },
    [enqueue, onChange, onSaveState, request.lead_id, syncRejected, text],
  );

  useAutosave(draft, save);
  useServerDraftSync({
    incoming,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: personalFieldId,
  });

  const set = <K extends PersonalField>(field: K, value: PersonalDraft[K]) => {
    setDraft((current) => ({ ...current, [field]: field === "date_of_birth" && !value
      ? savedRef.current.date_of_birth : value }));
  };
  const requiredMissing = (field: PersonalField) =>
    (field === "first_name" || field === "last_name") && !draft[field].trim();
  const errorFor = (field: PersonalField) =>
    requiredMissing(field) ? text.required : rejectedState[field] === rejectedValue(field, draft)?.value
      ? fieldErrors[field] : undefined;
  const fieldProps = (field: PersonalField) => ({
    id: `lead-request-${field}`,
    "aria-invalid": Boolean(errorFor(field)) || undefined,
    "aria-describedby": errorFor(field) ? `lead-request-${field}-error` : undefined,
  });
  return { draft, set, setDraft, errorFor, fieldProps };
}

export function cabinetLanguageOptions(_lang: string, current = "") {
  return preferredLanguageOptions(LANGUAGE_OPTIONS, current);
}
