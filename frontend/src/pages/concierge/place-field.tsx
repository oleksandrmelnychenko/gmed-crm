import { useEffect, useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import type { Lang } from "@/lib/i18n";

import { RIDE_PLACE_KINDS, ridePlaceText, withAirports, type RidePlace } from "./ride-places";

const copy = {
  de: { pick: "Aus Liste wählen", search: "Flughafen, Hotel, Klinik", airport: "Flughäfen", hotel: "Hotels", clinic: "Medizinische Einrichtungen" },
  ru: { pick: "Выбрать из списка", search: "Аэропорт, отель, клиника", airport: "Аэропорты", hotel: "Отели", clinic: "Медучреждения" },
} as const;

/** Airports, hotels and clinics a ride may start or end at. */
export function useRidePlaces(active: boolean): RidePlace[] {
  const [places, setPlaces] = useState<RidePlace[]>(() => withAirports([]));
  useEffect(() => {
    if (!active) return;
    let cancelled = false;
    void apiFetch<RidePlace[]>("/concierge-operational-items/places", { cacheTtlMs: 60_000 })
      .then((rows) => { if (!cancelled) setPlaces(withAirports(rows)); })
      // The place can still be typed.
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, [active]);
  return places;
}

/** Any place typed by hand, or one of the list with its address. */
export function PlaceField({ label, value, places, lang, onChange }: {
  label: string;
  value: string;
  places: readonly RidePlace[];
  lang: Lang;
  onChange: (value: string) => void;
}) {
  const labels = copy[lang];
  return (
    <div className="grid min-w-0 gap-1 text-xs font-normal text-muted-foreground" role="group" aria-label={label}>
      <span className="font-mono font-medium">{label}</span>
      <div className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_12rem]">
        <Input className="bg-field" aria-label={label} value={value} maxLength={500} onChange={(event) => onChange(event.target.value)} />
        <NativeComboboxSelect
          className="h-9 min-w-0 text-sm pointer-coarse:h-11"
          aria-label={`${label}: ${labels.pick}`}
          searchPlaceholder={labels.search}
          value={places.find((place) => ridePlaceText(place) === value)?.id ?? ""}
          onChange={(event) => {
            const place = places.find((option) => option.id === event.target.value);
            if (place) onChange(ridePlaceText(place));
          }}
        >
          <option value="">{labels.pick}</option>
          {RIDE_PLACE_KINDS.map((kind) => {
            const options = places.filter((place) => place.kind === kind);
            return options.length > 0 ? (
              <optgroup key={kind} label={labels[kind]}>
                {options.map((place) => <option key={place.id} value={place.id}>{place.name}</option>)}
              </optgroup>
            ) : null;
          })}
        </NativeComboboxSelect>
      </div>
    </div>
  );
}
