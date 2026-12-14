import { memo, useCallback, useMemo, useRef, useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { inputClass, selectClass } from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";

import { dateRangeMessage, useDateRefusal } from "./lead-request-date-refusal";
import {
  saveLeadRepresentative,
  type LeadRequest,
  type LeadRequestRepresentative,
  type RepresentativePatch,
} from "./lead-request-api";
import { LeadRequestIdentityRecognition } from "./lead-request-identity-recognition";
import { CabinetHint, LabeledField, errorBody, useAutosave, type RequestQueue } from "./lead-request-parts";
import { useServerDraftMerge } from "./lead-request-server-sync";
import { cabinetStaffText, useCabinetStaffMode } from "./lead-request-staff-mode";
import { identificationFieldLabel, type LeadRequestText } from "./lead-request-text";

export const REPRESENTATIVE_ID_FIELDS = [
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
] as const;
export type RepresentativeIdField = (typeof REPRESENTATIVE_ID_FIELDS)[number];
export type RepresentativeIdDraft = Record<RepresentativeIdField, string>;

export function representativeIdDraft(person: LeadRequestRepresentative | null | undefined): RepresentativeIdDraft {
  const value = (field: RepresentativeIdField) => (person?.[field] ?? "").trim();
  return {
    id_document_type: value("id_document_type"),
    id_document_number: value("id_document_number"),
    id_issuing_authority: value("id_issuing_authority"),
    id_issuing_country: value("id_issuing_country").toUpperCase(),
    id_issued_on: value("id_issued_on").slice(0, 10),
    id_valid_until: value("id_valid_until").slice(0, 10),
  };
}

type Refused = Partial<Record<RepresentativeIdField, { value: string; code: string }>>;

export function representativeIdPatch(
  saved: RepresentativeIdDraft,
  draft: RepresentativeIdDraft,
  refused: Refused = {},
): Partial<Record<RepresentativeIdField, string>> {
  const patch: Partial<Record<RepresentativeIdField, string>> = {};
  for (const field of REPRESENTATIVE_ID_FIELDS) {
    const value = draft[field].trim();
    if (value === saved[field]) continue;
    if (refused[field]?.value === value) continue;
    patch[field] = value;
  }
  return patch;
}

export function mergeIncomingRepresentativeId(
  draft: RepresentativeIdDraft,
  saved: RepresentativeIdDraft,
  incoming: RepresentativeIdDraft,
): RepresentativeIdDraft {
  const next = { ...draft };
  for (const field of REPRESENTATIVE_ID_FIELDS) {
    if (draft[field].trim() === saved[field]) next[field] = incoming[field];
  }
  return next;
}

const EMPTY_DATE_BOUNDS: { min?: string; max?: string } = {};

function diffRepresentativeId(saved: RepresentativeIdDraft, incoming: RepresentativeIdDraft): RepresentativeIdField[] {
  return REPRESENTATIVE_ID_FIELDS.filter((field) => saved[field] !== incoming[field]);
}

export const RepresentativeIdentityData = memo(function RepresentativeIdentityData({
  request,
  slot,
  person,
  text,
  lang,
  enqueue,
  onChange,
}: {
  request: LeadRequest;
  slot: string;
  person: LeadRequestRepresentative;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
}) {
  const incoming = useMemo<RepresentativeIdDraft>(
    () => ({
      id_document_type: (person.id_document_type ?? "").trim(),
      id_document_number: (person.id_document_number ?? "").trim(),
      id_issuing_authority: (person.id_issuing_authority ?? "").trim(),
      id_issuing_country: (person.id_issuing_country ?? "").trim().toUpperCase(),
      id_issued_on: (person.id_issued_on ?? "").trim().slice(0, 10),
      id_valid_until: (person.id_valid_until ?? "").trim().slice(0, 10),
    }),
    [
      person.id_document_type,
      person.id_document_number,
      person.id_issuing_authority,
      person.id_issuing_country,
      person.id_issued_on,
      person.id_valid_until,
    ],
  );
  const [draft, setDraft] = useState<RepresentativeIdDraft>(() => incoming);
  const savedRef = useRef<RepresentativeIdDraft>(draft);
  const refusedRef = useRef<Refused>({});
  const [refused, setRefused] = useState<Refused>({});
  const byStaff = person.id_data_by_staff === true;
  const staffMode = useCabinetStaffMode();

  useServerDraftMerge({
    incoming,
    savedRef,
    setDraft,
    diff: diffRepresentativeId,
    merge: mergeIncomingRepresentativeId,
  });

  const save = useCallback(
    async (snapshot: RepresentativeIdDraft) => {
      let rejected: Refused = {};
      for (const field of REPRESENTATIVE_ID_FIELDS) {
        const known = refusedRef.current[field];
        if (known && known.value === snapshot[field].trim()) rejected[field] = known;
      }
      let failed = false;
      while (true) {
        const patch = representativeIdPatch(savedRef.current, snapshot, rejected);
        if (Object.keys(patch).length === 0) break;
        try {
          const next = await enqueue(() => saveLeadRepresentative(request.lead_id, person.id, patch as RepresentativePatch));
          let stored: LeadRequestRepresentative | undefined;
          if (next.representation) {
            stored = next.representation.representatives.find((item) => item.id === person.id);
          }
          if (stored) savedRef.current = representativeIdDraft(stored);
          onChange(next);
          break;
        } catch (cause) {
          const body = errorBody(cause);
          const field = typeof body?.field === "string" ? (body.field as RepresentativeIdField) : null;
          if (!field || !(field in patch)) {
            failed = true;
            break;
          }
          rejected = { ...rejected, [field]: { value: snapshot[field].trim(), code: typeof body?.code === "string" ? body.code : "" } };
        }
      }
      refusedRef.current = rejected;
      setRefused(rejected);
      return !failed && Object.keys(rejected).length === 0;
    },
    [enqueue, onChange, person.id, request.lead_id],
  );
  useAutosave(draft, save);

  const set = useCallback((field: RepresentativeIdField, value: string) => {
    setDraft((current) => ({ ...current, [field]: value }));
  }, []);
  const errorFor = (field: RepresentativeIdField) => {
    const known = refused[field];
    if (!known || known.value !== draft[field].trim()) return undefined;
    if (known.code === "id_document_expired") return text.idDocumentExpired;
    if (known.code === "staff_only") return text.representativeIdDataStaff;
    return text.invalidField;
  };
  const idOf = (field: RepresentativeIdField) => `lead-request-${slot}_${field}`;
  const control = (field: RepresentativeIdField) => {
    const invalid = Boolean(errorFor(field));
    return {
      id: idOf(field),
      disabled: byStaff && !staffMode,
      "aria-invalid": invalid || undefined,
      "aria-describedby": invalid ? `${idOf(field)}-error` : undefined,
    };
  };
  const today = appDateKey();
  const issuedBounds = useMemo(() => ({ min: "1900-01-01", max: today }), [today]);
  const refusals = {
    id_issued_on: useDateRefusal(lang, draft.id_issued_on, issuedBounds),
    id_valid_until: useDateRefusal(lang, draft.id_valid_until),
  };
  const labeled = (field: RepresentativeIdField) => ({
    id: idOf(field),
    label: identificationFieldLabel(text, field),
    error: (field === "id_issued_on" || field === "id_valid_until" ? refusals[field].message : undefined)
      ?? (field === "id_issued_on" && errorFor(field) ? dateRangeMessage(lang, draft.id_issued_on, issuedBounds) : undefined)
      ?? errorFor(field),
  });
  const pickerLang = lang === "de" || lang === "ru" || lang === "uk" || lang === "en" ? lang : undefined;
  const dateInput = (field: "id_issued_on" | "id_valid_until", bounds: { min?: string; max?: string }) => refusals[field].wrap(
    <Input
      key={`${field}-${lang}`}
      {...control(field)}
      className={inputClass}
      type="date"
      pickerLang={pickerLang}
      {...bounds}
      onPickerValidation={refusals[field].onPickerValidation}
      value={draft[field]}
      onChange={(event) => set(field, event.target.value)}
    />,
  );
  const textInput = (field: "id_document_number" | "id_issuing_authority", maxLength: number) => (
    <Input
      {...control(field)}
      className={inputClass}
      autoComplete="off"
      maxLength={maxLength}
      value={draft[field]}
      onChange={(event) => set(field, event.target.value)}
    />
  );

  return (
    <div className="space-y-3" data-testid={`lead-request-${slot}-identity-data`}>
      {byStaff ? (
        <CabinetHint testId={`lead-request-${slot}-identity-data-by-staff`}>
          {staffMode ? cabinetStaffText(lang).idDataByStaff : text.representativeIdDataStaff}
        </CabinetHint>
      ) : null}
      {!byStaff || staffMode ? (
        <LeadRequestIdentityRecognition
          leadId={request.lead_id}
          documents={person.identity_documents}
          draft={draft}
          onTake={set}
          text={text}
          lang={lang}
          testId={`lead-request-${slot}-recognition`}
        />
      ) : null}
      <div className="grid gap-3 sm:grid-cols-2">
        <LabeledField {...labeled("id_document_type")}>
          <NativeComboboxSelect
            {...control("id_document_type")}
            className={selectClass}
            value={draft.id_document_type}
            onChange={(event) => set("id_document_type", event.target.value)}
          >
            <option value="">{text.choose}</option>
            {Object.entries(text.idDocumentTypeOptions).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </NativeComboboxSelect>
        </LabeledField>
        <LabeledField {...labeled("id_document_number")}>{textInput("id_document_number", 60)}</LabeledField>
        <LabeledField {...labeled("id_issuing_authority")}>{textInput("id_issuing_authority", 200)}</LabeledField>
        <LabeledField {...labeled("id_issuing_country")}>
          <CountrySelect
            value={draft.id_issuing_country || null}
            lang={lang}
            className={selectClass}
            disabled={byStaff && !staffMode}
            aria-label={identificationFieldLabel(text, "id_issuing_country")}
            onChange={(code) => set("id_issuing_country", code ?? "")}
          />
        </LabeledField>
        <LabeledField {...labeled("id_issued_on")}>{dateInput("id_issued_on", issuedBounds)}</LabeledField>
        <LabeledField {...labeled("id_valid_until")}>{dateInput("id_valid_until", EMPTY_DATE_BOUNDS)}</LabeledField>
      </div>
    </div>
  );
});
