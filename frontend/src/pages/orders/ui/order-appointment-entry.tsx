import { useEffect, useRef, useState } from "react";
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

const PROVIDERS_CACHE_TTL_MS = 120_000;

/**
 * A visit is booked with a medical provider: no non-medical providers and no
 * pharmacies or medical supply stores (taxonomy group, QA 2026-12-08 T2-28).
 * A clinic without listed doctors stays: the doctor is optional.
 */
export const VISIT_PROVIDER_EXCLUDED_TAXONOMY = "medical_pharmacies_supply";
const VISIT_PROVIDERS_PATH = `/providers?provider_type=medical&exclude_taxonomy_code=${VISIT_PROVIDER_EXCLUDED_TAXONOMY}`;

type PlanningDoctorPickerProps = {
  lang: string;
  onAdd?: (doctor: PlanningDoctor) => void;
  /**
   * Built into a form (the calendar's quick create): always open, no
   * «Добавить / Отмена»; every choice is reported through onChange.
   */
  inline?: boolean;
  onChange?: (doctor: PlanningDoctor | null) => void;
  /** In the planning grid's narrow doctor column: fields stacked, one per line. */
  stacked?: boolean;
  /**
   * Specialization codes the request asked for (a lead's «Специализации»):
   * the picker starts on the first of them and lists them first.
   */
  preferredSpecialtyCodes?: readonly string[];
  /** Require choosing a specific doctor (not only a clinic). */
  requireDoctor?: boolean;
  /** Optional doctor IDs to exclude from selection. */
  excludeDoctorIds?: readonly string[];
  /** Custom label for the collapsed trigger button. */
  triggerLabel?: string;
};

type PickerProvider = Pick<ProviderSummary, "id" | "name" | "address_city">;

/**
 * Specializations with the requested ones first, the rest alphabetically by
 * the name shown in the UI language (QA 2026-12-08 T2-27: the directory's
 * order follows the German names).
 */
export function orderSpecializations(
  items: readonly SpecializationItem[],
  preferredCodes: readonly string[],
  lang = "ru",
): SpecializationItem[] {
  const rank = (item: SpecializationItem) => {
    // The lead wizard stores the code, or the English name when a code is missing.
    const index = preferredCodes.findIndex((code) => code === item.code || code === item.name_en);
    return index < 0 ? preferredCodes.length : index;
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

/** «Добавить врача»: a medical provider and, if it has them, one of its doctors. */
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
  const [specializations, setSpecializations] = useState<SpecializationItem[] | null>(null);
  const [specializationId, setSpecializationId] = useState("");
  const [specializationProviders, setSpecializationProviders] = useState<{
    specializationId: string;
    items: PickerProvider[];
  } | null>(null);
  const preferredKey = preferredSpecialtyCodes.join(",");
  const [providerId, setProviderId] = useState("");
  const [doctors, setDoctors] = useState<DoctorOption[]>([]);
  const [doctorId, setDoctorId] = useState("");
  const [error, setError] = useState("");
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  useEffect(() => {
    if (!open || providers) return;
    let cancelled = false;
    apiFetch<(ProviderSummary & { is_active?: boolean })[]>(VISIT_PROVIDERS_PATH, { cacheTtlMs: PROVIDERS_CACHE_TTL_MS })
      .then((rows) => {
        if (!cancelled) {
          setProviders(
            rows.filter((provider) => provider.provider_type !== "non_medical" && provider.is_active !== false),
          );
        }
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [open, providers]);

  useEffect(() => {
    if (!open || specializations) return;
    let cancelled = false;
    fetchSpecializations()
      .then((items) => {
        if (cancelled) return;
        const preferred = preferredKey ? preferredKey.split(",") : [];
        const ordered = orderSpecializations(items, preferred, lang);
        setSpecializations(ordered);
        const first = ordered.find(
          (item) => preferred.includes(item.code) || preferred.includes(item.name_en),
        );
        if (first) setSpecializationId(first.id);
      })
      .catch(() => {
        if (!cancelled) setSpecializations([]);
      });
    return () => {
      cancelled = true;
    };
  }, [open, specializations, preferredKey]);

  useEffect(() => {
    setProviderId("");
    if (inline) onChangeRef.current?.(null);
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
    setDoctorId("");
    setDoctors([]);
    if (!providerId) {
      return;
    }
    let cancelled = false;
    getProviderDoctors(providerId)
      .then((rows) => {
        if (!cancelled) setDoctors(rows);
      })
      .catch(() => {
        if (!cancelled) setDoctors([]);
      });
    return () => {
      cancelled = true;
    };
  }, [providerId]);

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

  // A chosen specialization narrows the clinics to the ones that offer it.
  const shownProviders: PickerProvider[] | null = specializationId
    ? specializationProviders?.specializationId === specializationId
      ? specializationProviders.items
      : null
    : providers;
  const provider = shownProviders?.find((item) => item.id === providerId) ?? null;
  const specializationLabel = tx("Специализация", "Fachrichtung");
  const availableDoctors = excludeDoctorIds.length
    ? doctors.filter((item) => !excludeDoctorIds.includes(item.id))
    : doctors;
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
          onChange={(event) => setSpecializationId(event.target.value)}
          missingValueLabel={specializations ? undefined : tx("Загрузка…", "Wird geladen…")}
          className={appointmentSelectControlClassName}
        >
          <option value="">{tx("Все специализации", "Alle Fachrichtungen")}</option>
          {(specializations ?? []).map((item) => (
            <option key={item.id} value={item.id}>
              {preferredSpecialtyCodes.some((code) => code === item.code || code === item.name_en)
                ? `${specializationName(item, lang)} · ${tx("в запросе", "angefragt")}`
                : specializationName(item, lang)}
            </option>
          ))}
        </NativeComboboxSelect>
        <NativeComboboxSelect
          aria-label={providerLabel}
          value={providerId}
          onChange={(event) => {
            setProviderId(event.target.value);
            report(event.target.value, "");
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
