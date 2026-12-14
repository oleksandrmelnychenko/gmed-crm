import { SectionHeading } from "@/components/ui/section-heading";
import { MapPinned, MapPinHouse } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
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

export function LeadRepresentativeDetailsForm({
  person,
  tx,
  lang,
  disabled,
  onDraftChange,
  prefill,
  childAddress,
}: {
  person: LeadRepresentative;
  tx: Tx;
  lang: string;
  disabled: boolean;
  onDraftChange?: (draft: RepresentativeDetails, loaded: RepresentativeDetails) => void;
  prefill?: { key: string; values: RepresentativeDetails } | null;
  childAddress?: ChildAddressPreset | null;
}) {
  const stored = representativeDetailsOf(person);
  const storedKey = JSON.stringify(stored);
  const [loaded, setLoaded] = useState<RepresentativeDetails>(stored);
  const loadedRef = useRef<RepresentativeDetails>(stored);
  const [draft, setDraftState] = useState<RepresentativeDetails>(stored);
  const draftRef = useRef(draft);
  const [meanwhile, setMeanwhile] = useState<"updated" | "conflict" | null>(null);
  const setDraft = (next: RepresentativeDetails) => {
    draftRef.current = next;
    setDraftState(next);
  };
  useEffect(() => {
    const fresh = JSON.parse(storedKey) as RepresentativeDetails;
    const merged = mergeRepresentativeDetails(draftRef.current, loadedRef.current, fresh);
    loadedRef.current = merged.loaded;
    setLoaded(merged.loaded);
    setDraft(merged.draft);
    if (merged.changedMeanwhile && representativeDetailsChanged(merged.draft, merged.loaded)) {
      setMeanwhile((current) => (merged.conflict || current === "conflict" ? "conflict" : "updated"));
    }
  }, [storedKey]);

  const prefillRef = useRef(prefill);
  useEffect(() => {
    prefillRef.current = prefill;
  }, [prefill]);
  const previousPrefillRef = useRef<RepresentativeDetails | null>(null);
  const prefillKey = prefill?.key ?? "";
  useEffect(() => {
    const current = prefillRef.current;
    if (!current) return;
    const { details } = fillEmptyRepresentativeDetails(draftRef.current, current.values, previousPrefillRef.current);
    previousPrefillRef.current = current.values;
    setDraft(details);
  }, [prefillKey]);

  const onDraftChangeRef = useRef(onDraftChange);
  useEffect(() => {
    onDraftChangeRef.current = onDraftChange;
  }, [onDraftChange]);
  useEffect(() => {
    onDraftChangeRef.current?.(draft, loadedRef.current);
  }, [draft]);

  const changed = representativeDetailsChanged(draft, loaded);
  const errors = representativeDetailsErrors(draft, loaded);
  const set = <K extends keyof RepresentativeDetails>(key: K, value: RepresentativeDetails[K]) => {
    setDraft({ ...draftRef.current, [key]: value });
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
              ...draftRef.current,
              address_supplement: childAddress.address_supplement?.trim() || draftRef.current.address_supplement || "",
              street: childAddress.street.trim() || draftRef.current.street,
              zip: childAddress.zip.trim() || draftRef.current.zip,
              city: childAddress.city.trim() || draftRef.current.city,
              country: childAddress.country.trim() || draftRef.current.country,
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
