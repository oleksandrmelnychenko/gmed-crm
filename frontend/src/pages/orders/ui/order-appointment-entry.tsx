import { useEffect, useMemo, useState } from "react";
import { Plus } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { apiFetch } from "@/lib/api";
import { cn } from "@/lib/utils";
import { appointmentSelectControlClassName } from "@/pages/appointments/appearance/surface-appearance";
import { getProviderDoctors } from "@/pages/appointments/data/provider-doctors";
import { fetchSpecializations } from "@/pages/providers/data/provider-api";
import type { SpecializationItem } from "@/pages/providers/model/types";
import { fetchProvidersBySpecializations } from "@/pages/specializations/data/specialization-work-types-api";
import { doctorLabel } from "@/pages/appointments/model/labels";
import type { DoctorOption, ProviderSummary } from "@/pages/appointments/model/types";

import type { PlanningDoctor } from "../model/order-planned-appointments";

export const VISIT_PROVIDERS_CACHE_TTL_MS = 120_000;

export const VISIT_PROVIDER_EXCLUDED_TAXONOMY = "medical_pharmacies_supply";
export const VISIT_PROVIDERS_PATH = `/providers?provider_type=medical&exclude_taxonomy_code=${VISIT_PROVIDER_EXCLUDED_TAXONOMY}`;

type PlanningDoctorPickerProps = {
  lang: string;
  onAdd?: (doctor: PlanningDoctor) => void;
  inline?: boolean;
  onChange?: (doctor: PlanningDoctor | null) => void;
  stacked?: boolean;
  preferredSpecialtyCodes?: readonly string[];
  requireDoctor?: boolean;
  excludeDoctorIds?: readonly string[];
  triggerLabel?: string;
};

type PickerProvider = Pick<ProviderSummary, "id" | "name" | "address_city">;

const EMPTY_DOCTOR_OPTIONS: DoctorOption[] = [];

export function orderSpecializations(
  items: readonly SpecializationItem[],
  preferredCodes: readonly string[],
  lang = "ru",
): SpecializationItem[] {
  const rankByCode = new Map<string, number>();
  for (let i = 0; i < preferredCodes.length; i += 1) {
    const code = preferredCodes[i];
    if (!rankByCode.has(code)) rankByCode.set(code, i);
  }
  const rank = (item: SpecializationItem) => {
    const byCode = rankByCode.get(item.code);
    const byName = rankByCode.get(item.name_en);
    if (byCode !== undefined && byName !== undefined) return Math.min(byCode, byName);
    return byCode ?? byName ?? preferredCodes.length;
  };
  return items
    .filter((item) => item.is_active)
    .slice()
    .sort(
      (a, b) =>
        rank(a) - rank(b) ||
        specializationName(a, lang).localeCompare(specializationName(b, lang), lang === "de" ? "de" : "ru") ||
        a.sort_order - b.sort_order,
    );
}

export function specializationName(item: SpecializationItem, lang: string) {
  return (lang === "de" ? item.name_de : item.name_ru) || item.name_de || item.name_en || item.code;
}

export function PlanningDoctorPicker({
  lang,
  onAdd,
  stacked = false,
  preferredSpecialtyCodes = [],
  inline = false,
  onChange,
  requireDoctor = false,
  excludeDoctorIds = [],
  triggerLabel,
}: PlanningDoctorPickerProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [open, setOpen] = useState(inline);
  const [providers, setProviders] = useState<ProviderSummary[] | null>(null);
  const [rawSpecializations, setRawSpecializations] = useState<SpecializationItem[] | null>(null);
  const [specializationId, setSpecializationId] = useState("");
  const [specializationProviders, setSpecializationProviders] = useState<{
    specializationId: string;
    items: PickerProvider[];
  } | null>(null);
  const preferredKey = preferredSpecialtyCodes.join(",");
  const [providerId, setProviderId] = useState("");
  const [doctorsState, setDoctorsState] = useState<{
    providerId: string;
    items: DoctorOption[];
  } | null>(null);
  const [doctorId, setDoctorId] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    if (!open || providers) return;
    const controller = new AbortController();
    apiFetch<(ProviderSummary & { is_active?: boolean })[]>(VISIT_PROVIDERS_PATH, {
      cacheTtlMs: VISIT_PROVIDERS_CACHE_TTL_MS,
      signal: controller.signal,
    })
      .then((rows) => {
        if (!controller.signal.aborted) {
          setProviders(
            rows.filter((provider) => provider.provider_type !== "non_medical" && provider.is_active !== false),
          );
        }
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      controller.abort();
    };
  }, [open, providers]);

  useEffect(() => {
    if (!open || rawSpecializations) return;
    let cancelled = false;
    fetchSpecializations()
      .then((items) => {
        if (cancelled) return;
        setRawSpecializations(items);
        const preferred = preferredKey ? preferredKey.split(",") : [];
        if (preferred.length > 0) {
          const ordered = orderSpecializations(items, preferred, "ru");
          const preferredSet = new Set(preferred);
          const first = ordered.find(
            (item) => preferredSet.has(item.code) || preferredSet.has(item.name_en),
          );
          if (first) setSpecializationId((current) => current || first.id);
        }
      })
      .catch(() => {
        if (!cancelled) setRawSpecializations([]);
      });
    return () => {
      cancelled = true;
    };
  }, [open, rawSpecializations, preferredKey]);

  const specializations = useMemo(
    () =>
      rawSpecializations
        ? orderSpecializations(
            rawSpecializations,
            preferredKey ? preferredKey.split(",") : [],
            lang,
          )
        : null,
    [lang, preferredKey, rawSpecializations],
  );

  useEffect(() => {
    if (!specializationId) return;
    let cancelled = false;
    fetchProvidersBySpecializations([specializationId], { excludeTaxonomyCode: VISIT_PROVIDER_EXCLUDED_TAXONOMY })
      .then((items) => {
        if (cancelled) return;
        setSpecializationProviders({
          specializationId,
          items: items
            .filter((item) => item.provider_type !== "non_medical" && item.is_active)
            .map((item) => ({ id: item.id, name: item.name, address_city: item.address_city })),
        });
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [specializationId]);

  useEffect(() => {
    if (!providerId) return;
    let cancelled = false;
    getProviderDoctors(providerId)
      .then((rows) => {
        if (!cancelled) setDoctorsState({ providerId, items: rows });
      })
      .catch(() => {
        if (!cancelled) setDoctorsState({ providerId, items: [] });
      });
    return () => {
      cancelled = true;
    };
  }, [providerId]);

  const doctors =
    providerId && doctorsState?.providerId === providerId
      ? doctorsState.items
      : EMPTY_DOCTOR_OPTIONS;

  const excludedDoctorIdSet = useMemo(
    () => (excludeDoctorIds.length ? new Set(excludeDoctorIds) : null),
    [excludeDoctorIds],
  );
  const availableDoctors = useMemo(
    () =>
      excludedDoctorIdSet
        ? doctors.filter((item) => !excludedDoctorIdSet.has(item.id))
        : doctors,
    [doctors, excludedDoctorIdSet],
  );
  const preferredSpecialtySet = useMemo(
    () => new Set(preferredSpecialtyCodes),
    [preferredSpecialtyCodes],
  );

  if (!open && !inline) {
    return (
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="h-8 gap-1.5 rounded-lg"
        onClick={() => setOpen(true)}
      >
        <Plus className="size-3.5" />
        {triggerLabel ?? tx("Добавить врача", "Arzt hinzufügen")}
      </Button>
    );
  }

  const shownProviders: PickerProvider[] | null = specializationId
    ? specializationProviders?.specializationId === specializationId
      ? specializationProviders.items
      : null
    : providers;
  const provider = shownProviders?.find((item) => item.id === providerId) ?? null;
  const specializationLabel = tx("Специализация", "Fachrichtung");
  const doctor = availableDoctors.find((item) => item.id === doctorId) ?? null;
  const providerLabel = tx("Клиника / провайдер", "Klinik / Anbieter");
  const doctorFieldLabel = tx("Врач", "Arzt");
  const report = (nextProviderId: string, nextDoctorId: string) => {
    if (!inline || !onChange) return;
    const chosen = shownProviders?.find((item) => item.id === nextProviderId) ?? null;
    const chosenDoctor = doctors.find((item) => item.id === nextDoctorId) ?? null;
    onChange(
      chosen
        ? {
            providerId: chosen.id,
            providerName: chosen.name,
            doctorId: chosenDoctor?.id ?? null,
            doctorName: chosenDoctor?.name ?? null,
          }
        : null,
    );
  };

  return (
    <div
      data-testid="order-planning-doctor-picker"
      className={cn(
        "space-y-2 rounded-lg border border-border/70 bg-muted/20",
        stacked ? "p-2" : "p-3",
      )}
    >
      <div
        className={cn(
          "grid gap-2",
          stacked
            ? "grid-cols-1"
            : "sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)_auto_auto]",
        )}
      >
        <NativeComboboxSelect
          aria-label={specializationLabel}
          value={specializationId}
          onChange={(event) => {
            setSpecializationId(event.target.value);
            setProviderId("");
            setDoctorId("");
            if (inline) onChange?.(null);
          }}
          missingValueLabel={specializations ? undefined : tx("Загрузка…", "Wird geladen…")}
          className={appointmentSelectControlClassName}
        >
          <option value="">{tx("Все специализации", "Alle Fachrichtungen")}</option>
          {(specializations ?? []).map((item) => (
            <option key={item.id} value={item.id}>
              {preferredSpecialtySet.has(item.code) || preferredSpecialtySet.has(item.name_en)
                ? `${specializationName(item, lang)} · ${tx("в запросе", "angefragt")}`
                : specializationName(item, lang)}
            </option>
          ))}
        </NativeComboboxSelect>
        <NativeComboboxSelect
          aria-label={providerLabel}
          value={providerId}
          onChange={(event) => {
            const nextProviderId = event.target.value;
            setProviderId(nextProviderId);
            setDoctorId("");
            report(nextProviderId, "");
          }}
          missingValueLabel={shownProviders ? undefined : tx("Загрузка…", "Wird geladen…")}
          className={appointmentSelectControlClassName}
        >
          <option value="">
            {shownProviders && shownProviders.length === 0
              ? tx("Нет клиник с этой специализацией", "Keine Klinik mit dieser Fachrichtung")
              : providerLabel}
          </option>
          {(shownProviders ?? []).map((item) => (
            <option key={item.id} value={item.id}>
              {item.address_city ? `${item.name} · ${item.address_city}` : item.name}
            </option>
          ))}
        </NativeComboboxSelect>
        <NativeComboboxSelect
          aria-label={doctorFieldLabel}
          value={doctorId}
          disabled={!providerId || availableDoctors.length === 0}
          onChange={(event) => {
            setDoctorId(event.target.value);
            report(providerId, event.target.value);
          }}
          className={appointmentSelectControlClassName}
        >
          <option value="">
            {providerId && availableDoctors.length === 0
              ? tx("Без врача", "Ohne Arzt")
              : doctorFieldLabel}
          </option>
          {availableDoctors.map((item) => (
            <option key={item.id} value={item.id}>
              {doctorLabel(item, de ? "de" : "ru")}
            </option>
          ))}
        </NativeComboboxSelect>
        {inline ? null : (
        <>
        <Button
          type="button"
          size="sm"
          className="h-8 rounded-lg"
          disabled={!provider || (requireDoctor && !doctor)}
          onClick={() => {
            if (!provider || (requireDoctor && !doctor)) return;
            onAdd?.({
              providerId: provider.id,
              providerName: provider.name,
              doctorId: doctor?.id ?? null,
              doctorName: doctor?.name ?? null,
            });
            setOpen(false);
            setProviderId("");
            setDoctorId("");
          }}
        >
          {tx("Добавить", "Hinzufügen")}
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-8 rounded-lg"
          onClick={() => setOpen(false)}
        >
          {tx("Отмена", "Abbrechen")}
        </Button>
        </>
        )}
      </div>
      {error ? <p className="text-xs text-rose-700">{error}</p> : null}
    </div>
  );
}
