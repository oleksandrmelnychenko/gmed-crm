import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";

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
  REPRESENTATIVE_QUESTIONS, representativeCountryDraft, representativeCountryPatch, updateRepresentativeCountryDraft, withKnownBirth,
  type RepresentativeCountryDraft, type RepresentativeCountryField,
} from "./lead-request-representative-questions-model";
import { followUpFieldLabel, type LeadRequestText } from "./lead-request-text";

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

type Props = {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
};

/** Each contracting representative keeps separate answers and an autosave. */
export function RepresentativeQuestionsBlock(props: Props) {
  const people = props.request.follow_up?.representatives ?? [];
  const states = useRef<Record<string, SaveState>>({});
  const onState = useCallback((id: string, state: SaveState) => {
    states.current[id] = state;
    props.onSaveState(combinedSaveState(people.map((person) => states.current[person.id] ?? "idle")));
  }, [people, props.onSaveState]);
  return (
    <div className="space-y-3">
      {/* An adult's representatives are no parents: the intro names no child (lead QA 2026-10-10). */}
      <p className="text-sm leading-relaxed text-muted-foreground">
        {!props.request.minor ? props.text.representativeQuestionsIntroAdult : props.text.representativeQuestionsIntro}
      </p>
      {people.map((person) => <RepresentativeQuestionsForm key={person.id} {...props} person={person} onState={onState} />)}
    </div>
  );
}

/**
 * The PEP and sanctions questions of one legal representative in the person's own block (owner
 * 2026-11-03: parents and the Betreuer answer them for themselves, not only when block R asks).
 * The answers are the same as block R's.
 */
export function RepresentativePepQuestions({ person, ...props }: Props & { person: LeadRequestRepresentative }) {
  const name = [person.first_name, person.last_name].filter(Boolean).join(" ");
  const asked: RepresentativeCountryQuestions = { id: person.id, name, fields: person.country_questions ?? {}, country_questions: false, missing: [] };
  const onState = useCallback((_id: string, state: SaveState) => props.onSaveState(state), [props.onSaveState]);
  return <RepresentativeQuestionsForm {...props} person={asked} onState={onState} pepOnly />;
}

function RepresentativeQuestionsForm({ request, person, text, lang, enqueue, onChange, onState, pepOnly = false }: Props & {
  person: RepresentativeCountryQuestions;
  onState: (id: string, state: SaveState) => void;
  /** Only the PEP and sanctions questions, in the person's own block of the form. */
  pepOnly?: boolean;
}) {
  // Name and birth data GMED entered for this person (staff wizard) fill an empty answer (QA 2026-10-25, R-2).
  const known = request.representation?.representatives.find((value) => value.id === person.id);
  const lockedOtherGuardian = request.access_kind === "guardian" && Boolean(known && !known.mine && known.email_locked_reason === "login");
  const [lockedNotice, setLockedNotice] = useState(false);
  const readOnly = lockedOtherGuardian || lockedNotice;
  const [draft, setDraft] = useState(() => (pepOnly || lockedOtherGuardian) ? representativeCountryDraft(person.fields) : withKnownBirth(representativeCountryDraft(person.fields), known));
  const savedRef = useRef(representativeCountryDraft(person.fields));
  const queuedRef = useRef(savedRef.current);
  const rejectedRef = useRef<Partial<RepresentativeCountryDraft>>({});
  const [rejected, setRejected] = useState<Partial<RepresentativeCountryDraft>>({});
  const failedRef = useRef(false);
  useEffect(() => {
    const incoming = representativeCountryDraft(person.fields);
    const saved = savedRef.current;
    const changed = Object.keys(representativeCountryPatch(saved, incoming));
    if (changed.length === 0) return;
    savedRef.current = incoming;
    queuedRef.current = mergeSavedDraft(queuedRef.current, saved, incoming, saved, changed);
    setDraft((current) => mergeSavedDraft(current, saved, incoming, saved, changed));
  }, [person.fields]);
  const save = useCallback((snapshot: RepresentativeCountryDraft) => {
    if (readOnly) return true;
    const fields = queuedDraftFields(representativeCountryPatch(savedRef.current, snapshot), representativeCountryPatch(queuedRef.current, snapshot));
    queuedRef.current = snapshot;
    return runDraftSave(enqueue, fields, async () => {
      const refused = Object.fromEntries(Object.entries(rejectedRef.current).filter(([field, value]) => snapshot[field as RepresentativeCountryField] === value)) as Partial<RepresentativeCountryDraft>;
      let saved = false;
      let failed = false;
      for (;;) {
        const patch = scopedDraftPatch(representativeCountryPatch(savedRef.current, snapshot), fields);
        for (const field of Object.keys(refused) as RepresentativeCountryField[]) delete patch[field];
        if (Object.keys(patch).length === 0) break;
        onState(person.id, "saving");
        try {
          const baseline = savedRef.current;
          const next = await saveRepresentativeCountryQuestions(request.lead_id, person.id, patch);
          const freshFields = pepOnly
            ? next.representation?.representatives.find((value) => value.id === person.id)?.country_questions
            : next.follow_up?.representatives?.find((value) => value.id === person.id)?.fields;
          // A successful answer may close this block. Its acknowledged fields
          // are still saved; unmounting must not resend the older baseline.
          const fresh = freshFields ? representativeCountryDraft(freshFields) : { ...baseline, ...Object.fromEntries(Object.keys(patch).map((field) => [field, snapshot[field as RepresentativeCountryField]])) };
          savedRef.current = fresh;
          queuedRef.current = mergeSavedDraft(queuedRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
          setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
          onChange(next);
          saved = true;
          break;
        } catch (cause) {
          const body = errorBody(cause);
          if (body?.code === "representative_not_yours") {
            const baseline = savedRef.current;
            queuedRef.current = baseline;
            rejectedRef.current = {};
            setRejected({});
            setDraft(baseline);
            setLockedNotice(true);
            failedRef.current = false;
            onState(person.id, "idle");
            return true;
          }
          const field = typeof body?.field === "string" ? body.field : "";
          if (!(field in patch)) { failed = true; break; }
          refused[field as RepresentativeCountryField] = snapshot[field as RepresentativeCountryField];
        }
      }
      rejectedRef.current = refused;
      setRejected(refused);
      const previousFailure = failedRef.current;
      failedRef.current = failed || Object.keys(refused).length > 0;
      if (failedRef.current) onState(person.id, "error");
      else if (saved || previousFailure) onState(person.id, "saved");
      return !failedRef.current;
    });
  }, [enqueue, onChange, onState, person.id, person.fields, pepOnly, readOnly, request.lead_id]);
  useAutosave(draft, save);
  const update = (field: RepresentativeCountryField, value: string) => {
    if (readOnly) return;
    setDraft((current) => updateRepresentativeCountryDraft(current, field, value));
  };
  const id = (field: RepresentativeCountryField) => `representative-${person.id}-${field}`;
  const error = (field: RepresentativeCountryField) => rejected[field] !== undefined && rejected[field] === draft[field] ? text.invalidField : undefined;
  // Another person's answers are asked about that person by name, never as "you" (QA 2026-10-25, M F-14).
  const aboutOther: Partial<Record<string, string>> = known?.mine === true ? {} : text.identificationFieldsOther(person.name);
  const label = (field: RepresentativeCountryField) => aboutOther[field] ?? ((REPRESENTATIVE_QUESTIONS as readonly string[]).includes(field)
    ? text.payerLegalFields[field as (typeof REPRESENTATIVE_QUESTIONS)[number]]
    : followUpFieldLabel(text, field));
  const field = (key: RepresentativeCountryField, control: ReactNode, wide = false) => (
    <LabeledField id={id(key)} key={key} label={label(key)} required={!readOnly} error={error(key)} question={(REPRESENTATIVE_QUESTIONS as readonly string[]).includes(key)} className={wide ? "sm:col-span-2 lg:col-span-3" : undefined}>{control}</LabeledField>
  );
  const input = (key: RepresentativeCountryField, maxLength = 2000) => field(key, <Input id={id(key)} className={inputClass} value={draft[key]} maxLength={maxLength} disabled={readOnly} readOnly={readOnly} aria-invalid={Boolean(error(key)) || undefined} aria-describedby={error(key) ? `${id(key)}-error` : undefined} onChange={(event) => update(key, event.target.value)} />);
  // 16 px on phones: a smaller text makes iOS Safari zoom into the field.
  const textarea = (key: RepresentativeCountryField) => field(key, <textarea id={id(key)} className={cn(textareaClass, "text-base md:text-sm")} rows={2} value={draft[key]} maxLength={2000} disabled={readOnly} readOnly={readOnly} aria-invalid={Boolean(error(key)) || undefined} onChange={(event) => update(key, event.target.value)} />, true);
  const choice = (key: "stay_reason" | "sanctions_link_kind", labels: Record<string, string>, options: readonly string[]) => field(key, (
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
          {input("birth_place", 200)}
          {field("birth_country", <CountrySelect value={draft.birth_country || null} lang={lang} className={selectClass} disabled={readOnly} aria-label={`${person.name}: ${label("birth_country")}`} onChange={(value) => update("birth_country", value ?? "")} />)}
          {input("residence_since", 60)}
          {choice("stay_reason", text.stayReasonOptions, STAY_REASONS)}
          {draft.stay_reason === "other" ? textarea("stay_reason_details") : null}
        </>}
        {REPRESENTATIVE_QUESTIONS.map((key) => field(key, yesNo(key), true))}
        {pep ? <>
          {input("pep_office")}
          {field("pep_country", <CountrySelect value={draft.pep_country || null} lang={lang} className={selectClass} disabled={readOnly} aria-label={label("pep_country")} onChange={(value) => update("pep_country", value ?? "")} />)}
          {input("pep_period")}
          {draft.pep_related === "yes" ? input("pep_relationship") : null}
          {textarea("pep_wealth_origin")}
        </> : null}
        {draft.sanctions_links === "yes" ? <>
          {input("sanctions_link_name")}
          {choice("sanctions_link_kind", text.sanctionsLinkKindOptions, SANCTIONS_LINK_KINDS)}
          {textarea("sanctions_link_since_extent")}
        </> : null}
      </div>
    </fieldset>
  );
}
