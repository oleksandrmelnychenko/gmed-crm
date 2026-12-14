import { SectionHeading } from "@/components/ui/section-heading";
import { MapPinned, MapPinHouse } from "lucide-react";
import { useId, useImperativeHandle, useState, type Ref } from "react";
import { Copy } from "lucide-react";

import { inputClass, selectClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { CITIZENSHIP_FIELD_LABELS, CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { PERSON_CITY_MAX } from "@/lib/person-fields";

import type { LeadRepresentative } from "../data/lead-portal-intake-api";
import type { RepresentativeDetails } from "../data/lead-representation-api";
import type { Tx } from "../model/lead-payer";
import {
  EMPTY_REPRESENTATIVE_DETAILS,
  fillEmptyRepresentativeDetails,
  mergeRepresentativeDetails,
  representativeDetailsChanged,
  representativeDetailsErrors,
  representativeDetailsOf,
} from "../model/lead-representative-details";

export type ChildAddressPreset = {
  address_supplement?: string;
  street: string;
  zip: string;
  city: string;
  country: string;
};

export type RepresentativeDetailsDraftHandle = {
  contactId: string;
  draft: RepresentativeDetails;
  loaded: RepresentativeDetails;
};

type RepresentativeDetailsFormState = {
  loaded: RepresentativeDetails;
  draft: RepresentativeDetails;
  meanwhile: "updated" | "conflict" | null;
  syncedStoredKey: string;
  syncedPrefillKey: string;
  previousPrefill: RepresentativeDetails | null;
};

function createInitialRepresentativeDetailsFormState(
  stored: RepresentativeDetails,
  storedKey: string,
  prefill: { key: string; values: RepresentativeDetails } | null | undefined,
): RepresentativeDetailsFormState {
  if (!prefill) {
    return {
      loaded: stored,
      draft: stored,
      meanwhile: null,
      syncedStoredKey: storedKey,
      syncedPrefillKey: "",
      previousPrefill: null,
    };
  }
  const { details } = fillEmptyRepresentativeDetails(stored, prefill.values, null);
  return {
    loaded: stored,
    draft: details,
    meanwhile: null,
    syncedStoredKey: storedKey,
    syncedPrefillKey: prefill.key,
    previousPrefill: prefill.values,
  };
}

function syncRepresentativeDetailsFormState(
  current: RepresentativeDetailsFormState,
  stored: RepresentativeDetails,
  storedKey: string,
  prefill: { key: string; values: RepresentativeDetails } | null | undefined,
  prefillKey: string,
): RepresentativeDetailsFormState {
  let nextLoaded = current.loaded;
  let nextDraft = current.draft;
  let nextMeanwhile = current.meanwhile;
  let nextPreviousPrefill = current.previousPrefill;

  if (current.syncedStoredKey !== storedKey) {
    const merged = mergeRepresentativeDetails(nextDraft, nextLoaded, stored);
    nextLoaded = merged.loaded;
    nextDraft = merged.draft;
    if (merged.changedMeanwhile && representativeDetailsChanged(merged.draft, merged.loaded)) {
      nextMeanwhile = merged.conflict || nextMeanwhile === "conflict" ? "conflict" : "updated";
    }
  }

  if (current.syncedPrefillKey !== prefillKey && prefill) {
    const { details } = fillEmptyRepresentativeDetails(nextDraft, prefill.values, nextPreviousPrefill);
    nextPreviousPrefill = prefill.values;
    nextDraft = details;
  }

  return {
    loaded: nextLoaded,
    draft: nextDraft,
    meanwhile: nextMeanwhile,
    syncedStoredKey: storedKey,
    syncedPrefillKey: prefillKey,
    previousPrefill: nextPreviousPrefill,
  };
}

export function LeadRepresentativeDetailsForm({
  person,
  tx,
  lang,
  disabled,
  draftRef,
  onDraftChange,
  prefill,
  childAddress,
}: {
  person: LeadRepresentative;
  tx: Tx;
  lang: string;
  disabled: boolean;
  draftRef?: Ref<RepresentativeDetailsDraftHandle | null>;
  onDraftChange?: (draft: RepresentativeDetails, loaded: RepresentativeDetails) => void;
  prefill?: { key: string; values: RepresentativeDetails } | null;
  childAddress?: ChildAddressPreset | null;
}) {
  const stored = representativeDetailsOf(person);
  const storedKey = JSON.stringify(stored);
  const prefillKey = prefill?.key ?? "";
  const [formState, setFormState] = useState<RepresentativeDetailsFormState>(() =>
    createInitialRepresentativeDetailsFormState(stored, storedKey, prefill),
  );
  if (
    formState.syncedStoredKey !== storedKey ||
    formState.syncedPrefillKey !== prefillKey
  ) {
    setFormState(
      syncRepresentativeDetailsFormState(
        formState,
        stored,
        storedKey,
        prefill,
        prefillKey,
      ),
    );
  }
  const { loaded, draft, meanwhile } = formState;

  useImperativeHandle(
    draftRef,
    () => ({ contactId: person.id, draft, loaded }),
    [person.id, draft, loaded],
  );

  const setDraft = (next: RepresentativeDetails) => {
    setFormState((current) => ({ ...current, draft: next }));
    onDraftChange?.(next, loaded);
  };

  const changed = representativeDetailsChanged(draft, loaded);
  const errors = representativeDetailsErrors(draft, loaded);
  const set = <K extends keyof RepresentativeDetails>(key: K, value: RepresentativeDetails[K]) => {
    setDraft({ ...draft, [key]: value });
  };
  const hasChildAddress = Boolean(
    childAddress
    && (childAddress.address_supplement?.trim() || childAddress.street.trim() || childAddress.zip.trim() || childAddress.city.trim() || childAddress.country.trim()),
  );
  return (
    <div className="space-y-3" data-testid={`lead-representative-details-${person.id}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4><SectionHeading icon={MapPinned}>{tx("Адрес и данные для анкеты GwG", "Anschrift und Angaben für den GwG-Bogen")}</SectionHeading></h4>
        {hasChildAddress && childAddress ? (
          <Button
            type="button"
            variant="outline"
            size="xs"
            className="h-7 gap-1 text-xs"
            disabled={disabled}
            data-testid="copy-child-address-button"
            onClick={() => setDraft({
              ...draft,
              address_supplement: childAddress.address_supplement?.trim() || draft.address_supplement || "",
              street: childAddress.street.trim() || draft.street,
              zip: childAddress.zip.trim() || draft.zip,
              city: childAddress.city.trim() || draft.city,
              country: childAddress.country.trim() || draft.country,
            })}
          >
            <Copy aria-hidden="true" className="size-3" />
            {tx("Скопировать адрес ребёнка", "Adresse des Kindes übernehmen")}
          </Button>
        ) : null}
      </div>
      <RepresentativeDetailsFields
        draft={draft}
        errors={errors}
        tx={tx}
        lang={lang}
        disabled={disabled}
        onChange={set}
      />
      {meanwhile && changed ? (
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs text-amber-700 dark:text-amber-300" role="status" data-testid={`lead-representative-details-${person.id}-meanwhile`}>
            {meanwhile === "conflict"
              ? tx(
                  "Данные этого лица изменились тем временем (кабинет или другая вкладка), в том числе поле, которое вы правите: при сохранении запишется ваше значение",
                  "Die Angaben dieser Person wurden inzwischen geändert (Portal oder anderer Tab), auch ein Feld, das Sie bearbeiten: beim Speichern gilt Ihr Wert",
                )
              : tx(
                  "Данные этого лица изменились тем временем (кабинет или другая вкладка): нетронутые поля обновлены",
                  "Die Angaben dieser Person wurden inzwischen geändert (Portal oder anderer Tab): unberührte Felder wurden aktualisiert",
                )}
          </span>
        </div>
      ) : null}
    </div>
  );
}

export function PendingRepresentativeDetailsForm({
  value,
  tx,
  lang,
  disabled,
  onChange,
  childAddress,
}: {
  value: RepresentativeDetails;
  tx: Tx;
  lang: string;
  disabled: boolean;
  onChange: (next: RepresentativeDetails) => void;
  childAddress?: ChildAddressPreset | null;
}) {
  const errors = representativeDetailsErrors(value, EMPTY_REPRESENTATIVE_DETAILS);
  const hasChildAddress = Boolean(
    childAddress
    && (childAddress.address_supplement?.trim() || childAddress.street.trim() || childAddress.zip.trim() || childAddress.city.trim() || childAddress.country.trim()),
  );
  return (
    <div className="space-y-3" data-testid="lead-representative-details-pending">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4><SectionHeading icon={MapPinHouse}>{tx("Адрес и данные для анкеты GwG", "Anschrift und Angaben für den GwG-Bogen")}</SectionHeading></h4>
        {hasChildAddress && childAddress ? (
          <Button
            type="button"
            variant="outline"
            size="xs"
            className="h-7 gap-1 text-xs"
            disabled={disabled}
            data-testid="copy-child-address-button"
            onClick={() => onChange({
              ...value,
              address_supplement: childAddress.address_supplement?.trim() || value.address_supplement || "",
              street: childAddress.street.trim() || value.street,
              zip: childAddress.zip.trim() || value.zip,
              city: childAddress.city.trim() || value.city,
              country: childAddress.country.trim() || value.country,
            })}
          >
            <Copy aria-hidden="true" className="size-3" />
            {tx("Скопировать адрес ребёнка", "Adresse des Kindes übernehmen")}
          </Button>
        ) : null}
      </div>
      <RepresentativeDetailsFields
        draft={value}
        errors={errors}
        tx={tx}
        lang={lang}
        disabled={disabled}
        onChange={(key, next) => onChange({ ...value, [key]: next })}
      />
    </div>
  );
}

export function RepresentativeDetailsFields({
  draft,
  errors,
  tx,
  lang,
  disabled,
  onChange,
  onEnter,
}: {
  draft: RepresentativeDetails;
  errors: Partial<Record<keyof RepresentativeDetails, "too_long">>;
  tx: Tx;
  lang: string;
  disabled: boolean;
  onChange: <K extends keyof RepresentativeDetails>(key: K, value: RepresentativeDetails[K]) => void;
  onEnter?: () => void;
}) {
  const id = useId();
  const tooLong = tx("Слишком длинное значение", "Zu lang");
  const field = (key: keyof RepresentativeDetails) => `${id}-${key}`;
  const text = (
    key: "address_supplement" | "street" | "zip" | "city" | "birth_place",
    label: string,
    maxLength: number,
    className?: string,
    placeholder?: string,
  ) => (
    <label className={className} htmlFor={field(key)}>
      <span className="mb-1 block font-mono text-xs font-medium text-muted-foreground">{label}</span>
      <Input
        id={field(key)}
        name={key}
        className={inputClass}
        maxLength={maxLength}
        placeholder={placeholder}
        value={draft[key] ?? ""}
        disabled={disabled}
        aria-invalid={errors[key] ? true : undefined}
        onChange={(event) => onChange(key, event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          event.preventDefault();
          onEnter?.();
        }}
      />
      {errors[key] ? <span className="mt-1 block text-xs text-destructive">{tooLong}</span> : null}
    </label>
  );
  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2">
      {text(
        "address_supplement",
        tx("Доп. строка адреса", "Adresszusatz"),
        200,
        "sm:col-span-2",
        tx("напр. название школы, клиника и отделение, c/o", "z. B. Internat, Klinik & Abteilung, c/o"),
      )}
      {text("street", tx("Улица и дом", "Straße und Hausnummer"), 200, "sm:col-span-2")}
      {text("zip", tx("Индекс", "PLZ"), 20)}
      {text("city", tx("Город", "Ort"), PERSON_CITY_MAX)}
      <div>
        <span className="mb-1 block font-mono text-xs font-medium text-muted-foreground">{tx("Страна", "Land")}</span>
        <CountrySelect
          value={draft.country || null}
          lang={lang}
          className={selectClass}
          aria-label={tx("Страна проживания", "Wohnsitzland")}
          disabled={disabled}
          onChange={(code) => onChange("country", code ?? "")}
        />
      </div>
      {text("birth_place", tx("Место рождения", "Geburtsort"), 200)}
      <div>
        <span className="mb-1 block font-mono text-xs font-medium text-muted-foreground">{tx("Страна рождения", "Geburtsland")}</span>
        <CountrySelect
          value={draft.birth_country || null}
          lang={lang}
          className={selectClass}
          aria-label={tx("Страна рождения", "Geburtsland")}
          disabled={disabled}
          onChange={(code) => onChange("birth_country", code ?? "")}
        />
      </div>
      <div className="sm:col-span-2">
        <label className="mb-1 block font-mono text-xs font-medium text-muted-foreground" htmlFor={field("citizenships")}>
          {tx(CITIZENSHIP_FIELD_LABELS.ru, CITIZENSHIP_FIELD_LABELS.de)}
        </label>
        <CitizenshipMultiSelect
          id={field("citizenships")}
          maxItems={5}
          value={draft.citizenships}
          lang={lang}
          disabled={disabled}
          onChange={(next) => onChange("citizenships", next)}
        />
      </div>
    </div>
  );
}
