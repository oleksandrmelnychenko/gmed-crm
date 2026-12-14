import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { CountrySelect } from "@/components/ui/country-select";
import { inputClass, selectClass, textareaClass } from "@/components/record-workspace/primitives/design-tokens";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

import { saveRepresentativeCountryQuestions, type LeadRequest, type LeadRequestRepresentative, type RepresentativeCountryQuestions } from "./lead-request-api";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "./lead-request-autosave";
import { combinedSaveState, SANCTIONS_LINK_KINDS, STAY_REASONS, type SaveState } from "./lead-request-model";
import { CabinetHint, LabeledField, YesNoSelect, errorBody, runDraftSave, useAutosave, type RequestQueue } from "./lead-request-parts";
import {
  REPRESENTATIVE_QUESTIONS, representativeAnswersLocked, representativeCountryDraft, representativeCountryPatch, updateRepresentativeCountryDraft, withKnownBirth,
  type RepresentativeCountryDraft, type RepresentativeCountryField,
} from "./lead-request-representative-questions-model";
import { followUpFieldLabel, type LeadRequestText } from "./lead-request-text";
import { useServerDraftMerge } from "./lead-request-server-sync";

function lockedOtherGuardianNotice(lang: string): string {
  switch (lang) {
    case "de":
      return "Diese Angaben kann nur die betreffende Person über ihren eigenen Zugang oder GMED ändern.";
    case "en":
      return "Only this person via their own login or GMED can change these details.";
    case "uk":
      return "Ці дані може змінити лише сама ця особа через власний вхід або GMED.";
    default:
      return "Эти данные может изменить только сам этот человек через свой вход или GMED.";
  }
}

const EMPTY_REPRESENTATIVE_QUESTIONS: RepresentativeCountryQuestions[] = [];
const REPRESENTATIVE_QUESTION_SET = new Set<string>(REPRESENTATIVE_QUESTIONS);

function diffRepresentativeCountry(saved: RepresentativeCountryDraft, incoming: RepresentativeCountryDraft): string[] {
  return Object.keys(representativeCountryPatch(saved, incoming));
}

function freshRepresentativeCountryDraft(
  next: LeadRequest,
  personId: string,
  pepOnly: boolean,
  baseline: RepresentativeCountryDraft,
  patch: Record<string, unknown>,
  snapshot: RepresentativeCountryDraft,
): RepresentativeCountryDraft {
  const freshFields = pepOnly
    ? next.representation?.representatives.find((value) => value.id === personId)?.country_questions
    : next.follow_up?.representatives?.find((value) => value.id === personId)?.fields;
  return freshFields
    ? representativeCountryDraft(freshFields)
    : { ...baseline, ...Object.fromEntries(Object.keys(patch).map((field) => [field, snapshot[field as RepresentativeCountryField]])) };
}

type Props = {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
};

export const RepresentativeQuestionsBlock = memo(function RepresentativeQuestionsBlock({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
}: Props) {
  const people = request.follow_up?.representatives ?? EMPTY_REPRESENTATIVE_QUESTIONS;
  const peopleRef = useRef(people);
  useLayoutEffect(() => {
    peopleRef.current = people;
  }, [people]);
  const states = useRef<Record<string, SaveState>>({});
  const onState = useCallback(
    (id: string, state: SaveState) => {
      states.current[id] = state;
      onSaveState(combinedSaveState(peopleRef.current.map((person) => states.current[person.id] ?? "idle")));
    },
    [onSaveState],
  );
  return (
    <div className="space-y-3">
      <p className="text-sm leading-relaxed text-muted-foreground">
        {!request.minor ? text.representativeQuestionsIntroAdult : text.representativeQuestionsIntro}
      </p>
      {people.map((person) => (
        <RepresentativeQuestionsForm
          key={person.id}
          request={request}
          text={text}
          lang={lang}
          enqueue={enqueue}
          onChange={onChange}
          person={person}
          onState={onState}
        />
      ))}
    </div>
  );
});

export const RepresentativePepQuestions = memo(function RepresentativePepQuestions({
  person,
  request,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
}: Props & { person: LeadRequestRepresentative }) {
  const asked = useMemo<RepresentativeCountryQuestions>(
    () => ({
      id: person.id,
      name: [person.first_name, person.last_name].filter(Boolean).join(" "),
      fields: person.country_questions ?? {},
      country_questions: false,
      missing: [],
    }),
    [person.country_questions, person.first_name, person.id, person.last_name],
  );
  const onState = useCallback((_id: string, state: SaveState) => onSaveState(state), [onSaveState]);
  return (
    <RepresentativeQuestionsForm
      request={request}
      text={text}
      lang={lang}
      enqueue={enqueue}
      onChange={onChange}
      person={asked}
      onState={onState}
      pepOnly
    />
  );
});

const RepresentativeQuestionsForm = memo(function RepresentativeQuestionsForm({
  request,
  person,
  text,
  lang,
  enqueue,
  onChange,
  onState,
  pepOnly: pepOnlyProp,
}: Omit<Props, "onSaveState"> & {
  person: RepresentativeCountryQuestions;
  onState: (id: string, state: SaveState) => void;
  pepOnly?: boolean;
}) {
  const pepOnly = pepOnlyProp ?? false;
  const known = request.representation?.representatives.find((value) => value.id === person.id);
  const lockedOtherGuardian = representativeAnswersLocked(request, person.id);
  const [lockedNotice, setLockedNotice] = useState(false);
  const readOnly = lockedOtherGuardian || lockedNotice;
  const [draft, setDraft] = useState(() => (pepOnly || lockedOtherGuardian) ? representativeCountryDraft(person.fields) : withKnownBirth(representativeCountryDraft(person.fields), known));
  const savedRef = useRef<RepresentativeCountryDraft | null>(null);
  const queuedRef = useRef<RepresentativeCountryDraft | null>(null);
  const personFieldsRef = useRef(person.fields);
  useLayoutEffect(() => {
    personFieldsRef.current = person.fields;
  }, [person.fields]);
  const rejectedRef = useRef<Partial<RepresentativeCountryDraft>>({});
  const [rejected, setRejected] = useState<Partial<RepresentativeCountryDraft>>({});
  const failedRef = useRef(false);
  const incomingFields = useMemo(() => representativeCountryDraft(person.fields), [person.fields]);
  useServerDraftMerge({
    incoming: incomingFields,
    savedRef,
    queuedDraftRef: queuedRef,
    setDraft,
    diff: diffRepresentativeCountry,
  });
  const save = useCallback((snapshot: RepresentativeCountryDraft) => {
    if (readOnly) return true;
    const initialSaved = savedRef.current ?? representativeCountryDraft(personFieldsRef.current);
    savedRef.current = initialSaved;
    const initialQueued = queuedRef.current ?? initialSaved;
    const fields = queuedDraftFields(representativeCountryPatch(initialSaved, snapshot), representativeCountryPatch(initialQueued, snapshot));
    queuedRef.current = snapshot;
    return runDraftSave(enqueue, fields, async () => {
      const refused = Object.fromEntries(Object.entries(rejectedRef.current).filter(([field, value]) => snapshot[field as RepresentativeCountryField] === value)) as Partial<RepresentativeCountryDraft>;
      let saved = false;
      let failed = false;
      while (true) {
        const currentSaved = savedRef.current ?? initialSaved;
        const patch = scopedDraftPatch(representativeCountryPatch(currentSaved, snapshot), fields);
        for (const field of Object.keys(refused) as RepresentativeCountryField[]) delete patch[field];
        if (Object.keys(patch).length === 0) break;
        onState(person.id, "saving");
        const baseline = currentSaved;
        let next: LeadRequest;
        try {
          next = await saveRepresentativeCountryQuestions(request.lead_id, person.id, patch);
        } catch (cause) {
          const body = errorBody(cause);
          if (body?.code === "representative_not_yours") {
            const lockedBaseline = savedRef.current ?? initialSaved;
            queuedRef.current = lockedBaseline;
            rejectedRef.current = {};
            setRejected({});
            setDraft(lockedBaseline);
            setLockedNotice(true);
            failedRef.current = false;
            onState(person.id, "idle");
            return true;
          }
          const field = typeof body?.field === "string" ? body.field : "";
          if (!(field in patch)) { failed = true; break; }
          refused[field as RepresentativeCountryField] = snapshot[field as RepresentativeCountryField];
          continue;
        }
        const fresh = freshRepresentativeCountryDraft(next, person.id, pepOnly, baseline, patch, snapshot);
        savedRef.current = fresh;
        queuedRef.current = mergeSavedDraft(queuedRef.current ?? snapshot, snapshot, fresh, baseline, Object.keys(patch), fields);
        setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
        onChange(next);
        saved = true;
        break;
      }
      rejectedRef.current = refused;
      setRejected(refused);
      const previousFailure = failedRef.current;
      failedRef.current = failed || Object.keys(refused).length > 0;
      if (failedRef.current) onState(person.id, "error");
      else if (saved || previousFailure) onState(person.id, "saved");
      return !failedRef.current;
    });
  }, [enqueue, onChange, onState, person.id, pepOnly, readOnly, request.lead_id]);
  useAutosave(draft, save);
  const update = (field: RepresentativeCountryField, value: string) => {
    if (readOnly) return;
    setDraft((current) => updateRepresentativeCountryDraft(current, field, value));
  };
  const id = (field: RepresentativeCountryField) => `representative-${person.id}-${field}`;
  const error = (field: RepresentativeCountryField) => rejected[field] !== undefined && rejected[field] === draft[field] ? text.invalidField : undefined;
  const aboutOther: Partial<Record<string, string>> = known?.mine === true ? {} : text.identificationFieldsOther(person.name);
  const label = (field: RepresentativeCountryField) => aboutOther[field] ?? (REPRESENTATIVE_QUESTION_SET.has(field)
    ? text.payerLegalFields[field as (typeof REPRESENTATIVE_QUESTIONS)[number]]
    : followUpFieldLabel(text, field));
  const renderField = (key: RepresentativeCountryField, control: ReactNode, wide?: boolean) => (
    <LabeledField id={id(key)} key={key} label={label(key)} required={!readOnly} error={error(key)} question={REPRESENTATIVE_QUESTION_SET.has(key)} className={wide ? "sm:col-span-2 lg:col-span-3" : undefined}>{control}</LabeledField>
  );
  const renderInput = (key: RepresentativeCountryField, maxLength?: number) => renderField(key, <Input id={id(key)} className={inputClass} value={draft[key]} maxLength={maxLength ?? 2000} disabled={readOnly} readOnly={readOnly} aria-invalid={Boolean(error(key)) || undefined} aria-describedby={error(key) ? `${id(key)}-error` : undefined} onChange={(event) => update(key, event.target.value)} />);
  const renderTextarea = (key: RepresentativeCountryField) => renderField(key, <textarea id={id(key)} aria-label={label(key)} className={cn(textareaClass, "text-base md:text-sm")} rows={2} value={draft[key]} maxLength={2000} disabled={readOnly} readOnly={readOnly} aria-invalid={Boolean(error(key)) || undefined} onChange={(event) => update(key, event.target.value)} />, true);
  const choice = (key: "stay_reason" | "sanctions_link_kind", labels: Record<string, string>, options: readonly string[]) => renderField(key, (
    <NativeComboboxSelect id={id(key)} className={selectClass} value={draft[key]} disabled={readOnly} aria-invalid={Boolean(error(key)) || undefined} onChange={(event) => update(key, event.target.value)}>
      <option value="">{text.choose}</option>{options.map((option) => <option key={option} value={option}>{labels[option]}</option>)}
    </NativeComboboxSelect>
  ));
  const yesNo = (key: RepresentativeCountryField) => readOnly ? (
    <NativeComboboxSelect id={id(key)} className={selectClass} value={draft[key]} disabled onChange={() => undefined}>
      <option value="">{text.choose}</option>
      <option value="yes">{text.yesNo.yes}</option>
      <option value="no">{text.yesNo.no}</option>
    </NativeComboboxSelect>
  ) : (
    <YesNoSelect id={id(key)} value={draft[key]} text={text} invalid={Boolean(error(key))} onChange={(value) => update(key, value)} />
  );
  const pep = draft.pep_self === "yes" || draft.pep_related === "yes";
  return (
    <fieldset disabled={readOnly} className="min-w-0 rounded-xl border border-border bg-card p-2.5 sm:p-3" data-testid={`lead-request-representative-${pepOnly ? "pep" : "questions"}-${person.id}`}>
      <legend className="max-w-full break-words px-2 text-sm font-semibold">{pepOnly ? text.representativePepLegend : person.name}</legend>
      {readOnly ? (
        <CabinetHint className="mb-3" testId={`lead-request-representative-${pepOnly ? "pep" : "questions"}-${person.id}-locked`}>
          {lockedOtherGuardianNotice(lang)}
        </CabinetHint>
      ) : null}
      <div className="grid min-w-0 gap-x-3 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
        {pepOnly ? null : <>
          {renderInput("birth_place", 200)}
          {renderField("birth_country", <CountrySelect value={draft.birth_country || null} lang={lang} className={selectClass} disabled={readOnly} aria-label={`${person.name}: ${label("birth_country")}`} onChange={(value) => update("birth_country", value ?? "")} />)}
          {renderInput("residence_since", 60)}
          {choice("stay_reason", text.stayReasonOptions, STAY_REASONS)}
          {draft.stay_reason === "other" ? renderTextarea("stay_reason_details") : null}
        </>}
        {REPRESENTATIVE_QUESTIONS.map((key) => renderField(key, yesNo(key), true))}
        {pep ? <>
          {renderInput("pep_office")}
          {renderField("pep_country", <CountrySelect value={draft.pep_country || null} lang={lang} className={selectClass} disabled={readOnly} aria-label={label("pep_country")} onChange={(value) => update("pep_country", value ?? "")} />)}
          {renderInput("pep_period")}
          {draft.pep_related === "yes" ? renderInput("pep_relationship") : null}
          {renderTextarea("pep_wealth_origin")}
        </> : null}
        {draft.sanctions_links === "yes" ? <>
          {renderInput("sanctions_link_name")}
          {choice("sanctions_link_kind", text.sanctionsLinkKindOptions, SANCTIONS_LINK_KINDS)}
          {renderTextarea("sanctions_link_since_extent")}
        </> : null}
      </div>
    </fieldset>
  );
});
