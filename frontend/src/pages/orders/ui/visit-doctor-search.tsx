import { useEffect, useMemo, useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { appointmentSelectControlClassName } from "@/pages/appointments/appearance/surface-appearance";
import { fetchAllDoctors, type AllDoctorOption } from "@/pages/patients/data/patient-clinical";
import { doctorSpecialtyLabel } from "@/pages/providers/model/specialization-labels";

import type { PlanningDoctor } from "../model/order-planned-appointments";
import { doctorKeyOf } from "../model/order-visit-planner";
import { VISIT_PROVIDERS_CACHE_TTL_MS, VISIT_PROVIDERS_PATH } from "./order-appointment-entry";

type VisitProvider = {
  id: string;
  name: string;
  provider_type?: string;
  address_city?: string | null;
  is_active?: boolean;
};

export type VisitDoctorOption = {
  key: string;
  doctor: PlanningDoctor;
  specialtyLabel: string;
  city: string;
};

/** One entry per doctor and clinic he works in; only clinics a visit may be booked at. */
export function visitDoctorOptions(
  doctors: readonly AllDoctorOption[],
  providers: readonly VisitProvider[],
  lang: string,
): VisitDoctorOption[] {
  const bookable = new Map(
    providers
      .filter((provider) => provider.provider_type !== "non_medical" && provider.is_active !== false)
      .map((provider) => [provider.id, provider]),
  );
  return doctors.flatMap((doctor) =>
    (doctor.provider_links ?? []).flatMap((link) => {
      const provider = bookable.get(link.id);
      if (!provider) return [];
      const entry: PlanningDoctor = {
        providerId: provider.id,
        providerName: provider.name,
        doctorId: doctor.id,
        doctorName: doctor.name,
        ...(doctor.fachbereich ? { specialty: doctor.fachbereich } : {}),
      };
      return [
        {
          key: doctorKeyOf(entry),
          doctor: entry,
          specialtyLabel: doctorSpecialtyLabel(doctor, lang === "de" ? "de" : "ru") || "",
          city: provider.address_city ?? "",
        },
      ];
    }),
  );
}

export function useVisitDoctorOptions(lang: string) {
  const [loaded, setLoaded] = useState<{ doctors: AllDoctorOption[]; providers: VisitProvider[] } | null>(null);
  const [failed, setFailed] = useState(false);
  const { user } = useAuth();
  const allowed = hasCapability(user, "patients.medical.view");
  useEffect(() => {
    if (!allowed) return;
    let cancelled = false;
    Promise.all([
      fetchAllDoctors(),
      apiFetch<VisitProvider[]>(VISIT_PROVIDERS_PATH, { cacheTtlMs: VISIT_PROVIDERS_CACHE_TTL_MS }),
    ])
      .then(([doctors, providers]) => {
        if (!cancelled) setLoaded({ doctors, providers });
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [allowed]);
  const options = useMemo(
    () => (loaded ? visitDoctorOptions(loaded.doctors, loaded.providers, lang) : null),
    [lang, loaded],
  );
  return { options, failed: failed || !allowed };
}

/** Finds a doctor by name, clinic, city or specialty in one list; the pick is the whole action. */
export function VisitDoctorSearch({
  lang,
  orderDoctors,
  options,
  excludeDoctorIds,
  label,
  onPick,
  testId,
}: {
  lang: string;
  orderDoctors: readonly PlanningDoctor[];
  options: readonly VisitDoctorOption[] | null;
  excludeDoctorIds: readonly string[];
  label: string;
  onPick: (doctor: PlanningDoctor) => void;
  testId: string;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { own, others, byKey } = useMemo(() => {
    const excluded = new Set(excludeDoctorIds);
    const optionByKey = new Map((options ?? []).map((option) => [option.key, option]));
    const ownOptions = orderDoctors
      .filter((doctor) => doctor.doctorId && !excluded.has(doctor.doctorId))
      .map(
        (doctor): VisitDoctorOption =>
          optionByKey.get(doctorKeyOf(doctor)) ?? {
            key: doctorKeyOf(doctor),
            doctor,
            specialtyLabel: "",
            city: "",
          },
      );
    const ownKeys = new Set(ownOptions.map((option) => option.key));
    const otherOptions = (options ?? []).filter(
      (option) => !ownKeys.has(option.key) && !excluded.has(option.doctor.doctorId ?? ""),
    );
    return {
      own: ownOptions,
      others: otherOptions,
      byKey: new Map([...ownOptions, ...otherOptions].map((option) => [option.key, option.doctor])),
    };
  }, [excludeDoctorIds, options, orderDoctors]);

  const renderOption = (option: VisitDoctorOption) => {
    const details = [option.specialtyLabel, option.doctor.providerName].filter(Boolean).join(" · ");
    return (
      <option
        key={option.key}
        value={option.key}
        data-search-text={[option.doctor.doctorName, details, option.city, option.doctor.specialty].join(" ")}
      >
        {details ? `${option.doctor.doctorName} · ${details}` : option.doctor.doctorName}
      </option>
    );
  };

  return (
    <NativeComboboxSelect
      aria-label={label}
      data-testid={testId}
      value=""
      hidePlaceholderOption
      searchPlaceholder={tx("Имя, клиника или специализация", "Name, Klinik oder Fachrichtung")}
      emptyLabel={
        options ? tx("Врач не найден", "Kein Arzt gefunden") : tx("Загрузка врачей…", "Ärzte werden geladen…")
      }
      onChange={(event) => {
        const picked = byKey.get(event.target.value);
        if (picked) onPick(picked);
      }}
      className={appointmentSelectControlClassName}
    >
      <option value="">{label}</option>
      {own.length > 0 ? (
        <optgroup label={tx("Врачи заказа", "Ärzte des Auftrags")}>{own.map(renderOption)}</optgroup>
      ) : null}
      {others.length > 0 ? (
        <optgroup label={tx("Все врачи", "Alle Ärzte")}>{others.map(renderOption)}</optgroup>
      ) : null}
    </NativeComboboxSelect>
  );
}
