import { memo, useCallback, useMemo, useRef, useState } from "react";
import { CalendarRange, ConciergeBell } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { checkboxClass, inputClass, textareaClass } from "@/components/record-workspace/primitives/design-tokens";
import { cn } from "@/lib/utils";
import { appDateKey } from "@/lib/app-time-zone";
import { LEAD_WIZARD_SERVICE_OPTIONS, updateLeadServiceSelection } from "@/pages/leads/model/leads-model";

import { saveLeadServices, type LeadServicePreferences } from "./lead-request-api";
import { mergeSavedDraft, queuedDraftFields, sameDraftValue, scopedDraftPatch } from "./lead-request-autosave";
import { DateRefusal } from "./lead-request-date-refusal";
import type { SaveState } from "./lead-request-model";
import { CabinetSection, LabeledField, errorMessage, runDraftSave, useAutosave } from "./lead-request-parts";
import { useServerDraftSync } from "./lead-request-server-sync";
import { ServiceInfo } from "./lead-request-services-step";
import { servicesText } from "./lead-request-services-text";
import { useCabinetStaffMode } from "./lead-request-staff-mode";
import { StepFrame, type StepProps } from "./lead-request-step-frame";
import { asLeadCabinetLang } from "./lead-request-text";

function draftOf(value?: LeadServicePreferences): LeadServicePreferences {
  return {
    services: value?.services ?? [],
    service_comments: value?.service_comments ?? {},
    program_date_from: value?.program_date_from ?? "",
    notes: value?.notes ?? "",
  };
}

function difference(before: LeadServicePreferences, after: LeadServicePreferences): Partial<LeadServicePreferences> {
  const patch: Partial<LeadServicePreferences> = {};
  if (!sameDraftValue(before.services, after.services)) patch.services = after.services;
  for (const key of ["program_date_from", "notes"] as const) {
    if (before[key] !== after[key]) patch[key] = after[key];
  }
  const comments = Object.fromEntries(
    [...new Set([...Object.keys(before.service_comments), ...Object.keys(after.service_comments)])]
      .filter((key) => (before.service_comments[key] ?? "") !== (after.service_comments[key] ?? ""))
      .map((key) => [key, after.service_comments[key] ?? ""]),
  );
  if (Object.keys(comments).length) patch.service_comments = comments;
  return patch;
}

const SERVICE_FIELD_STYLE = "[&>label]:font-mono [&>label]:text-xs [&>label]:font-medium [&>label]:text-foreground/80";
const SERVICE_TEXTAREA_STYLE = cn(textareaClass, "min-h-16 resize-y text-base md:text-sm disabled:cursor-default");
const EMPTY_DATE_LIMITS: { min?: string; max?: string } = {};
const serviceFieldId = (field: string) => `lead-request-service-${field}`;

const PAST_DATE_MESSAGES: Record<string, string> = {
  de: "Der Wunschtermin liegt in der Vergangenheit. Bitte wählen Sie ein Datum ab heute.",
  en: "The preferred start is in the past. Please choose today or a later date.",
  ru: "Желаемая дата уже прошла. Выберите сегодняшнюю или более позднюю дату.",
  uk: "Бажана дата вже минула. Оберіть сьогоднішню або пізнішу дату.",
};

function pastDateMessage(lang: string): string {
  return PAST_DATE_MESSAGES[lang] ?? PAST_DATE_MESSAGES.de;
}

const ServiceOptionCard = memo(function ServiceOptionCard({
  value,
  checked,
  comment,
  locked,
  label,
  description,
  commentLabel,
  more,
  close,
  onToggle,
  onCommentChange,
}: {
  value: string;
  checked: boolean;
  comment: string;
  locked: boolean;
  label: string;
  description: string | undefined;
  commentLabel: string;
  more: string;
  close: string;
  onToggle: (value: string, checked: boolean) => void;
  onCommentChange: (value: string, comment: string) => void;
}) {
  return (
    <div className={cn("min-w-0 rounded-lg border bg-card transition-colors", checked ? "border-primary/40 bg-primary/5" : "border-border")}>
      <div className="flex items-start gap-1 pr-1.5">
        <label className={cn("flex min-h-11 min-w-0 flex-1 items-center gap-2 rounded-lg px-2.5 py-2 text-sm leading-5 sm:min-h-9 sm:py-1.5", locked ? "cursor-default" : "cursor-pointer hover:bg-muted/40", checked && "font-medium")}>
          <input
            type="checkbox"
            checked={checked}
            onChange={(event) => onToggle(value, event.target.checked)}
            className={cn(checkboxClass, "shrink-0")}
          />
          <span className="min-w-0">{label}</span>
        </label>
        {description ? <ServiceInfo title={label} text={description} more={more} close={close} /> : null}
      </div>
      {checked && value !== "none" && value !== "not-sure" ? (
        <div className="px-2.5 pb-2.5">
          <LabeledField id={`lead-request-service-comment-${value}`} label={commentLabel} className={SERVICE_FIELD_STYLE}>
            <textarea
              id={`lead-request-service-comment-${value}`}
              rows={2}
              maxLength={4000}
              className={SERVICE_TEXTAREA_STYLE}
              value={comment}
              onChange={(event) => onCommentChange(value, event.target.value)}
            />
          </LabeledField>
        </div>
      ) : null}
    </div>
  );
});

export function ServicesStep({ request, text, lang, enqueue, onChange, missing, nav }: StepProps) {
  const wording = servicesText(lang);
  const [draft, setDraft] = useState(() => draftOf(request.service_preferences));
  const savedRef = useRef(draft);
  const queuedDraftRef = useRef(draft);
  const [state, setState] = useState<SaveState>("idle");
  const [error, setError] = useState<string | null>(null);
  const locked = Boolean(request.submitted_at);
  const staffMode = useCabinetStaffMode();

  const save = useCallback((snapshot: LeadServicePreferences) => {
    if (locked) return true;
    const fromSaved = difference(savedRef.current, snapshot);
    const fromQueued = difference(queuedDraftRef.current, snapshot);
    const fields = queuedDraftFields(fromSaved, fromQueued);
    const commentKeys = new Set([
      ...Object.keys(fromSaved.service_comments ?? {}),
      ...Object.keys(fromQueued.service_comments ?? {}),
    ]);
    queuedDraftRef.current = snapshot;
    return runDraftSave(enqueue, fields, async () => {
      const patch = scopedDraftPatch(difference(savedRef.current, snapshot), fields);
      if (patch.service_comments) {
        patch.service_comments = Object.fromEntries(Object.entries(patch.service_comments).filter(([key]) => commentKeys.has(key)));
        if (Object.keys(patch.service_comments).length === 0) delete patch.service_comments;
      }
      if (Object.keys(patch).length === 0) {
        setError(null);
        setState((current) => current === "error" ? "saved" : current);
        return true;
      }
      setState("saving");
      setError(null);
      try {
        const baseline = savedRef.current;
        const next = await saveLeadServices(request.lead_id, patch);
        const fresh = draftOf(next.service_preferences);
        savedRef.current = fresh;
        queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
        setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
        onChange(next);
        setState("saved");
        return true;
      } catch (cause) {
        setState("error");
        setError(errorMessage(cause, text));
        return false;
      }
    });
  }, [enqueue, locked, onChange, request.lead_id, text]);

  const incomingServices = useMemo(() => draftOf(request.service_preferences), [request.service_preferences]);
  useAutosave(draft, save);
  useServerDraftSync({
    incoming: incomingServices,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: serviceFieldId,
  });

  const toggle = useCallback((value: string, checked: boolean) => setDraft((current) => {
    const services = updateLeadServiceSelection(current.services, value, checked);
    const serviceSet = new Set(services);
    return {
      ...current,
      services,
      service_comments: Object.fromEntries(
        Object.entries(current.service_comments).filter(([key]) => serviceSet.has(key)),
      ),
    };
  }), []);
  const handleCommentChange = useCallback((value: string, comment: string) => setDraft((current) => ({
    ...current,
    service_comments: { ...current.service_comments, [value]: comment },
  })), []);
  const selectedServices = new Set(draft.services);
  const today = appDateKey();
  const dateLimits = useMemo(() => (staffMode ? EMPTY_DATE_LIMITS : { min: today }), [staffMode, today]);

  const [pickerRefused, setPickerRefused] = useState<string | null>(null);
  const pastStart = !staffMode && (pickerRefused === "minDate" || (Boolean(draft.program_date_from) && draft.program_date_from < today));

  return (
    <StepFrame testId="lead-request-services" step="services" request={request} text={text} missing={missing} nav={nav} saveState={state}>
      {error && !locked ? <div role="alert" className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive">
        <span className="min-w-0 flex-1 break-words">{error}</span>
        <Button type="button" size="sm" className="h-auto min-h-11 w-full whitespace-normal py-2 sm:min-h-8 sm:w-auto sm:py-1" onClick={() => void save(draft)}>{text.retry}</Button>
      </div> : null}
      <CabinetSection icon={CalendarRange} title={wording.period} accessory={<span className="font-mono text-xs text-muted-foreground">{wording.optional}</span>}>
        <LabeledField id="lead-request-service-program_date_from" label={wording.from} className={cn(SERVICE_FIELD_STYLE, "max-w-sm")}>
          <DateRefusal lang={lang} value={draft.program_date_from} limits={dateLimits}>{(refusal) => refusal.wrap(
            <Input
              key={`program_date_from-${lang}`}
              id="lead-request-service-program_date_from"
              type="date"
              className={inputClass}
              pickerLang={asLeadCabinetLang(lang) ?? undefined}
              min={staffMode ? undefined : today}
              value={draft.program_date_from}
              onPickerValidation={(reason) => { setPickerRefused(reason); refusal.onPickerValidation(reason); }}
              aria-invalid={pastStart || undefined}
              aria-describedby={pastStart ? "lead-request-service-program_date_from-error" : undefined}
              onChange={(event) => setDraft((current) => ({ ...current, program_date_from: event.target.value }))}
            />,
          )}</DateRefusal>
          {pastStart ? <p id="lead-request-service-program_date_from-error" role="alert" className="text-xs text-destructive">{pastDateMessage(lang)}</p> : null}
        </LabeledField>
      </CabinetSection>
      <CabinetSection icon={ConciergeBell} title={wording.services} accessory={<StatusChip tone={draft.services.length ? "info" : "neutral"}>{draft.services.length}</StatusChip>}>
        <div id="lead-request-service-services" className="grid items-start gap-2 sm:grid-cols-2 2xl:grid-cols-3">
          {LEAD_WIZARD_SERVICE_OPTIONS.map((value) => (
            <ServiceOptionCard
              key={value}
              value={value}
              checked={selectedServices.has(value)}
              comment={draft.service_comments[value] ?? ""}
              locked={locked}
              label={wording.options[value]}
              description={wording.descriptions[value]}
              commentLabel={wording.comment}
              more={wording.more}
              close={wording.close}
              onToggle={toggle}
              onCommentChange={handleCommentChange}
            />
          ))}
        </div>
        <LabeledField id="lead-request-service-notes" label={wording.notes} className={cn(SERVICE_FIELD_STYLE, "max-w-3xl")}>
          <textarea
            id="lead-request-service-notes"
            rows={3}
            maxLength={4000}
            className={SERVICE_TEXTAREA_STYLE}
            value={draft.notes}
            onChange={(event) => setDraft((current) => ({ ...current, notes: event.target.value }))}
          />
        </LabeledField>
      </CabinetSection>
    </StepFrame>
  );
}
