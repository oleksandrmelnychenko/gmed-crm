import { memo, useCallback, useLayoutEffect, useRef, useState } from "react";
import { CalendarDays, Flag, Mail, Phone, Plus, Trash2, UserRound } from "lucide-react";
import { Button } from "@/components/ui/button";
import { CitizenshipMultiSelect, citizenshipFieldLabel } from "@/components/ui/citizenship-multi-select";
import { countryLabel } from "@/components/ui/country-select";
import { StatusChip } from "@/components/ui/status-chip";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { checkboxClass, inputClass, selectClass } from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";
import { CONSENT_RECIPIENT_SCOPES, PARTIAL_RECIPIENT_SCOPES, cabinetScopeSummary, checkedScopeCodes, normalizeScopeCodes, scopeOptionLabel, toggleScopeCode, type ConsentRecipientScope } from "@/lib/consent-recipient-scope";
import { isValidPersonPhone } from "@/lib/person-fields";
import { cn } from "@/lib/utils";
import { CONSENT_RECIPIENT_RELATIONS, MAX_CONSENT_RECIPIENTS, type ConsentRecipient, type ConsentRecipientRelation } from "./lead-request-api";
import { consentFormText } from "./lead-request-consent-form-text";
import { dateRefusalMessage } from "./lead-request-date-refusal";
import { asLeadCabinetLang } from "./lead-request-text";
import { blankRecipient, formatBirthDate, isInstitution, personCitizenships, personScope, recipientProblems, typedRecipient, unchangedStored, type RecipientDraft, type RecipientField } from "./lead-trusted-persons-model";
import { trustedPersonsText } from "./lead-trusted-persons-text";

const EMPTY_CITIZENSHIPS: string[] = [];

export const TrustedPersonsList = memo(function TrustedPersonsList({
  persons,
  lang,
  onRemove,
  disabled: disabledProp,
}: {
  persons: readonly ConsentRecipient[];
  lang: string;
  onRemove?: (index: number) => void;
  disabled?: boolean;
}) {
  const disabled = disabledProp ?? false;
  const text = consentFormText(lang);
  const fields = trustedPersonsText(lang);
  const seenKeys = new Map<string, number>();
  return <ul className="divide-y divide-border/60 overflow-x-clip rounded-lg border border-border/60 bg-card text-sm empty:hidden" data-testid="trusted-persons-list">
    {persons.map((person, index) => {
      const born = formatBirthDate(person.birth_date);
      const scopes = normalizeScopeCodes(person.scope_codes);
      const scopeLabels = scopes.length ? scopes.map((code) => cabinetScopeSummary([code], lang)) : [personScope(person, lang)].filter(Boolean);
      const contacts = [...new Set([person.phone?.trim(), person.contact?.trim()].filter((value): value is string => Boolean(value)))];
      const baseKey = `${person.name}\0${person.relation}\0${person.phone ?? ""}\0${person.contact ?? ""}\0${person.birth_date ?? ""}`;
      const seenCount = (seenKeys.get(baseKey) ?? 0) + 1;
      seenKeys.set(baseKey, seenCount);
      const itemKey = seenCount === 1 ? baseKey : `${baseKey}\0${seenCount}`;
      return <li key={itemKey} className="flex items-start justify-between gap-2 break-words px-3 py-2.5 sm:py-2">
        <div className="min-w-0 flex-1 space-y-1.5">
          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
            <UserRound aria-hidden="true" className="size-3.5 shrink-0" />
            <span className="font-semibold text-foreground [overflow-wrap:anywhere]">{person.name}</span>
            <StatusChip className="rounded-lg border-violet-200 bg-violet-50 whitespace-normal text-left text-violet-800 dark:border-violet-900/50 dark:bg-violet-950/40 dark:text-violet-200">{text.recipientRelations[person.relation] ?? text.recipientRelations.other}</StatusChip>
            {born ? <StatusChip tone="info" className="rounded-lg whitespace-normal text-left"><CalendarDays aria-hidden="true" />{fields.birthDateShort} {born}</StatusChip> : null}
            {personCitizenships(person.citizenships).length
              ? <StatusChip tone="info" className="rounded-lg whitespace-normal text-left" data-testid="trusted-person-citizenships"><Flag aria-hidden="true" />{personCitizenships(person.citizenships).map((code) => countryLabel(code, lang)).join(", ")}</StatusChip>
              : null}
            {contacts.map((contact) => <StatusChip key={contact} tone="neutral" className="rounded-lg whitespace-normal text-left text-foreground">
              {contact.includes("@") ? <Mail aria-hidden="true" /> : <Phone aria-hidden="true" />}
              <span className="min-w-0 [overflow-wrap:anywhere]">{contact}</span>
            </StatusChip>)}
          </div>
          {scopeLabels.length ? <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="font-mono text-xs font-medium text-foreground/80">{fields.scope}:</span>
            {scopeLabels.map((scope) => <StatusChip key={scope} tone="info" className="rounded-lg whitespace-normal text-left">{scope}</StatusChip>)}
          </div> : null}
        </div>
        {onRemove ? <Button type="button" variant="ghost" size="sm" className="size-11 shrink-0 p-0 text-muted-foreground hover:bg-destructive/10 hover:text-destructive sm:size-7" disabled={disabled}
          aria-label={`${fields.removePerson}: ${person.name}`} title={fields.removePerson} data-testid="trusted-person-remove" onClick={() => onRemove(index)}>
          <Trash2 aria-hidden="true" className="size-4 sm:size-3.5" />
        </Button> : null}
      </li>;
    })}
  </ul>;
});

const STAFF_LABELS = {
  ru: { phone: "Телефон", relation: "Кем приходится", citizenship: "Гражданство", contact: "E-mail / контакт" },
  de: { phone: "Telefon", relation: "Beziehung", citizenship: "Staatsangehörigkeit", contact: "E-Mail / Kontakt" },
  uk: { phone: "Телефон", relation: "Ким доводиться", citizenship: "Громадянство", contact: "E-mail / контакт" },
  en: { phone: "Phone", relation: "Relationship", citizenship: "Citizenship", contact: "E-mail / contact" },
} as const;

const TrustedPersonCard = memo(function TrustedPersonCard({
  person,
  index,
  lang,
  disabled,
  showErrors,
  anyTyped,
  leftPhone,
  serverProblemField,
  refusedDate,
  staff,
  single,
  today,
  onUpdate,
  onRemove,
  onPhoneBlur,
  onDateValidation,
}: {
  person: RecipientDraft;
  index: number;
  lang: string;
  disabled: boolean;
  showErrors: boolean;
  anyTyped: boolean;
  leftPhone: boolean;
  serverProblemField: RecipientField | null;
  refusedDate: string | null;
  staff: boolean;
  single: boolean;
  today: string;
  onUpdate: (index: number, patch: Partial<RecipientDraft>) => void;
  onRemove: (index: number) => void;
  onPhoneBlur: (index: number) => void;
  onDateValidation: (index: number, reason: string | null) => void;
}) {
  const text = consentFormText(lang);
  const fields = trustedPersonsText(lang);
  const cabinetLang = asLeadCabinetLang(lang);
  const short = STAFF_LABELS[cabinetLang ?? "de"];
  const relationLabel = staff ? short.relation : fields.relation;
  const phoneLabel = staff ? short.phone : fields.phone;
  const citizenshipLabel = staff ? short.citizenship : citizenshipFieldLabel(lang);
  const scopeLabel = (code: ConsentRecipientScope) => (staff ? cabinetScopeSummary([code], lang) : scopeOptionLabel(code, lang));
  const messages: Record<RecipientField, string> = {
    name: fields.nameRequired,
    relation: fields.relationRequired,
    phone: fields.phoneRequired,
    birth_date: fields.birthDateRequired,
    scope: fields.scopeRequired,
  };
  const all = recipientProblems(person, today);
  const problems = new Set<RecipientField>(showErrors && (typedRecipient(person) || !anyTyped) ? all : []);
  if (leftPhone && person.phone.trim() && !isValidPersonPhone(person.phone)) problems.add("phone");
  if (serverProblemField) problems.add(serverProblemField);

  const describedBy = (field: RecipientField) => (problems.has(field) ? `trusted-person-${field}-${index}-error` : undefined);
  const message = (field: RecipientField) => problems.has(field)
    ? <p className="text-destructive" role="alert" id={`trusted-person-${field}-${index}-error`} data-testid={`trusted-person-${field}-error`}>
      {field === "birth_date" && refusedDate && !person.birthDate
        ? dateRefusalMessage(lang, refusedDate, { min: "1900-01-01", max: today })
        : messages[field]}
    </p>
    : null;
  const legacyContact = person.contact.trim() && (staff || unchangedStored(person)) ? person.contact.trim() : "";
  const institution = isInstitution(person.relation);
  const checked = checkedScopeCodes(person.scopeCodes);
  const allChosen = checked.includes("all");
  const renderScopeOption = (code: ConsentRecipientScope) => (
    <label key={code} className={cn(
      "flex min-h-11 min-w-0 cursor-pointer items-start gap-2 rounded-lg border px-2.5 py-2 text-sm leading-5 sm:min-h-9 sm:py-1.5",
      staff && allChosen && code !== "all" ? "border-border/60 bg-muted/40 text-muted-foreground"
        : checked.includes(code) ? "border-primary/40 bg-primary/5" : "border-border/70 bg-card",
      disabled && "cursor-not-allowed",
    )}>
      <input
        type="checkbox"
        className={cn(checkboxClass, "mt-0.5 shrink-0")}
        checked={checked.includes(code)}
        disabled={disabled}
        data-testid={`trusted-person-scope-${code}`}
        onChange={() => onUpdate(index, { scopeCodes: toggleScopeCode(person.scopeCodes, code) })}
      />
      <span>{scopeLabel(code)}</span>
    </label>
  );

  return (
    <div className="overflow-x-clip rounded-xl border border-border/70 bg-card" data-testid="trusted-person-editor">
      <div className="flex items-center justify-between gap-3 border-b border-border/60 bg-muted/30 px-3 py-2">
        <span className="flex min-w-0 items-center gap-2 text-xs font-medium"><span className="flex size-6 shrink-0 items-center justify-center rounded-md border border-border/70 bg-card font-mono text-[11px] text-muted-foreground">{String(index + 1).padStart(2, "0")}</span><span className="truncate" title={person.name || undefined}>{person.name || fields.name}</span></span>
        {single ? null : <Button type="button" variant="ghost" size="sm" className="size-11 shrink-0 p-0 text-muted-foreground hover:bg-destructive/10 hover:text-destructive sm:size-7" disabled={disabled} aria-label={text.removeRecipient} title={text.removeRecipient} onClick={() => onRemove(index)}><Trash2 aria-hidden="true" className="size-4 sm:size-3.5" /></Button>}
      </div>
      <div className="grid gap-x-3 gap-y-2.5 p-2.5 sm:grid-cols-2 sm:p-3">
        <label className="min-w-0 space-y-1.5 text-xs"><span className="font-mono font-medium leading-5 text-foreground/75">{fields.name}</span>
          <Input className={inputClass} value={person.name} maxLength={120} disabled={disabled} autoComplete="off" aria-invalid={problems.has("name") || undefined} aria-describedby={describedBy("name")} onChange={(event) => onUpdate(index, { name: event.target.value })} />
          {message("name")}
        </label>
        <label className="min-w-0 space-y-1.5 text-xs"><span className="font-mono font-medium leading-5 text-foreground/75">{relationLabel}</span>
          <NativeComboboxSelect className={selectClass} value={person.relation} disabled={disabled} aria-invalid={problems.has("relation") || undefined} aria-describedby={describedBy("relation")} onChange={(event) => onUpdate(index, { relation: event.target.value as ConsentRecipientRelation | "" })}>
            <option value="">—</option>{CONSENT_RECIPIENT_RELATIONS.map((relation) => <option key={relation} value={relation}>{text.recipientRelations[relation]}</option>)}
          </NativeComboboxSelect>
          {message("relation")}
        </label>
        <div className="min-w-0 space-y-1.5 text-xs">
          <label htmlFor={`trusted-person-phone-${index}`} className="block font-mono font-medium leading-5 text-foreground/75">{phoneLabel}</label>
          <Input id={`trusted-person-phone-${index}`} className={inputClass} type="tel" inputMode="tel" value={person.phone} maxLength={40} disabled={disabled} autoComplete="off" required
            aria-invalid={problems.has("phone") || undefined} aria-describedby={[describedBy("phone"), legacyContact ? `trusted-person-contact-${index}` : null].filter(Boolean).join(" ") || undefined}
            data-testid="trusted-person-phone"
            onBlur={() => onPhoneBlur(index)}
            onChange={(event) => onUpdate(index, { phone: event.target.value })} />
          {legacyContact ? <p id={`trusted-person-contact-${index}`} className="text-muted-foreground" data-testid="trusted-person-legacy-contact">{staff ? `${short.contact}: ${legacyContact}` : fields.legacyContact(legacyContact)}</p> : null}
          {message("phone")}
        </div>
        {institution ? null : <div className="min-w-0 space-y-1.5 text-xs">
          <label htmlFor={`trusted-person-birth-date-${index}`} className="block font-mono font-medium leading-5 text-foreground/75">{fields.birthDate}</label>
          <Input id={`trusted-person-birth-date-${index}`} key={`trusted-person-birth-date-${lang}`} className={inputClass} type="date" pickerLang={cabinetLang ?? undefined}
            min="1900-01-01" max={today} value={person.birthDate} disabled={disabled} autoComplete="off" required
            aria-invalid={problems.has("birth_date") || undefined} aria-describedby={describedBy("birth_date")} data-testid="trusted-person-birth-date"
            onPickerValidation={(reason) => onDateValidation(index, reason)}
            onChange={(event) => onUpdate(index, { birthDate: event.target.value })} />
          {message("birth_date")}
        </div>}
        {institution ? null : <div className="min-w-0 space-y-1.5 text-xs sm:col-span-2">
          <label htmlFor={`trusted-person-citizenships-${index}`} className="block font-mono font-medium leading-5 text-foreground/75">{citizenshipLabel}</label>
          <CitizenshipMultiSelect id={`trusted-person-citizenships-${index}`} className={inputClass} value={person.citizenships ?? EMPTY_CITIZENSHIPS} disabled={disabled}
            lang={cabinetLang ?? undefined} placeholder={fields.citizenshipsPlaceholder}
            onChange={(citizenships) => onUpdate(index, { citizenships })} />
        </div>}
        <fieldset className="min-w-0 space-y-1.5 text-xs sm:col-span-2" aria-invalid={problems.has("scope") || undefined} aria-describedby={describedBy("scope")} data-testid="trusted-person-scope">
          <legend className="mb-1.5 font-mono font-medium leading-5 text-foreground/75">{fields.scope}</legend>
          {staff
            ? <div className="space-y-1.5">
              {renderScopeOption("all")}
              <div className="ml-3 grid gap-1.5 border-l-2 border-border/70 pl-3 sm:grid-cols-3" data-testid="trusted-person-scope-parts">
                {PARTIAL_RECIPIENT_SCOPES.map(renderScopeOption)}
              </div>
            </div>
            : <div className="grid gap-1.5 sm:grid-cols-2">{CONSENT_RECIPIENT_SCOPES.map(renderScopeOption)}</div>}
          {person.scopeCodes.length === 0 && person.scope.trim()
            ? <p className="text-amber-700 dark:text-amber-400" data-testid="trusted-person-scope-legacy">{fields.scopeLegacy(person.scope.trim())}</p>
            : message("scope")}
        </fieldset>
      </div>
    </div>
  );
});

export const TrustedPersonsEditor = memo(function TrustedPersonsEditor({
  persons,
  onChange,
  lang,
  disabled: disabledProp,
  showErrors: showErrorsProp,
  serverProblem: serverProblemProp,
  variant: variantProp,
  single: singleProp,
}: {
  persons: readonly RecipientDraft[];
  onChange: (persons: RecipientDraft[]) => void;
  lang: string;
  disabled?: boolean;
  showErrors?: boolean;
  serverProblem?: { index: number; field: RecipientField } | null;
  variant?: "cabinet" | "staff";
  single?: boolean;
}) {
  const disabled = disabledProp ?? false;
  const showErrors = showErrorsProp ?? false;
  const serverProblem = serverProblemProp ?? null;
  const variant = variantProp ?? "cabinet";
  const single = singleProp ?? false;

  const text = consentFormText(lang);
  const fields = trustedPersonsText(lang);
  const staff = variant === "staff";
  const today = appDateKey();
  const [leftPhone, setLeftPhone] = useState<ReadonlySet<number>>(() => new Set());
  const [refusedDates, setRefusedDates] = useState<Readonly<Record<number, string>>>({});
  const [rowState, setRowState] = useState(() => ({
    ids: Array.from({ length: persons.length }, (_, n) => `person-${n}`),
    nextId: persons.length,
  }));
  if (rowState.ids.length < persons.length) {
    const missing = persons.length - rowState.ids.length;
    const extra = Array.from({ length: missing }, (_, n) => `person-${rowState.nextId + n}`);
    setRowState({ ids: [...rowState.ids, ...extra], nextId: rowState.nextId + missing });
  }
  const rowIds = rowState.ids.length >= persons.length
    ? rowState.ids
    : [...rowState.ids, ...Array.from({ length: persons.length - rowState.ids.length }, (_, n) => `person-${rowState.nextId + n}`)];

  const personsRef = useRef(persons);
  useLayoutEffect(() => {
    personsRef.current = persons;
  }, [persons]);

  const update = useCallback(
    (index: number, patch: Partial<RecipientDraft>) => {
      onChange(personsRef.current.map((person, at) => (at === index ? { ...person, ...patch } : person)));
    },
    [onChange],
  );
  const handlePhoneBlur = useCallback((index: number) => {
    setLeftPhone((current) => (current.has(index) ? current : new Set(current).add(index)));
  }, []);
  const noteDate = useCallback((index: number, reason: string | null) => {
    setRefusedDates((current) => {
      if ((current[index] ?? null) === reason) return current;
      const next = { ...current };
      if (reason) next[index] = reason;
      else delete next[index];
      return next;
    });
  }, []);
  const removeAt = useCallback(
    (index: number) => {
      onChange(personsRef.current.filter((_, at) => at !== index));
      setRowState((current) => ({ ...current, ids: current.ids.filter((_, at) => at !== index) }));
      setLeftPhone((current) => new Set([...current].filter((at) => at !== index).map((at) => (at > index ? at - 1 : at))));
      setRefusedDates((current) => Object.fromEntries(
        Object.entries(current).filter(([at]) => Number(at) !== index).map(([at, reason]) => [Number(at) > index ? Number(at) - 1 : Number(at), reason]),
      ));
    },
    [onChange],
  );
  const handleAdd = useCallback(() => {
    setRowState((current) => ({
      ids: [...current.ids.slice(0, personsRef.current.length), `person-${current.nextId}`],
      nextId: current.nextId + 1,
    }));
    onChange([...personsRef.current, blankRecipient()]);
  }, [onChange]);
  const anyTyped = persons.some(typedRecipient);

  return <div className="space-y-2" data-testid="trusted-persons-editor">
    {persons.length === 0 ? <div className="flex items-center gap-2 rounded-lg border border-dashed border-border px-3 py-2.5 text-sm text-muted-foreground"><UserRound aria-hidden="true" className="size-4 shrink-0" /><p>{fields.empty}</p></div> : null}
    {persons.map((person, index) => (
      <TrustedPersonCard
        key={rowIds[index]}
        person={person}
        index={index}
        lang={lang}
        disabled={disabled}
        showErrors={showErrors}
        anyTyped={anyTyped}
        leftPhone={leftPhone.has(index)}
        serverProblemField={serverProblem?.index === index ? serverProblem.field : null}
        refusedDate={refusedDates[index] ?? null}
        staff={staff}
        single={single}
        today={today}
        onUpdate={update}
        onRemove={removeAt}
        onPhoneBlur={handlePhoneBlur}
        onDateValidation={noteDate}
      />
    ))}
    {single ? null : persons.length < MAX_CONSENT_RECIPIENTS ? <Button type="button" size="sm" className="h-auto min-h-11 w-full justify-center gap-1.5 whitespace-normal rounded-lg py-2.5 text-center leading-snug sm:min-h-8 sm:w-auto sm:py-1.5" disabled={disabled} data-testid="trusted-person-add" onClick={handleAdd}>
      <Plus aria-hidden="true" className="size-4 shrink-0 sm:size-3.5" />{text.addRecipient}
    </Button> : <p className="text-xs text-muted-foreground" data-testid="trusted-person-max">{fields.maxReached}</p>}
  </div>;
});
