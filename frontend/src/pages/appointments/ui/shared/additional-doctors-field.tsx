import { useEffect, useMemo, useState } from "react";
import { Plus, UserPlus, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useLang } from "@/lib/i18n";
import { getProviderDoctors } from "@/pages/appointments/data/provider-doctors";
import { doctorLabel, providerLabel } from "@/pages/appointments/model/labels";
import type {
  AppointmentAdditionalDoctor,
  DoctorOption,
  ProviderSummary,
} from "@/pages/appointments/model/types";

const MAX_ADDITIONAL_DOCTORS = 20;
const EMPTY_DOCTORS: DoctorOption[] = [];

type AdditionalDoctorsFieldProps = {
  primaryProviderId: string;
  primaryProviderName: string;
  primaryDoctorId: string;
  sameClinicDoctors: readonly DoctorOption[];
  providers: readonly ProviderSummary[];
  value: readonly AppointmentAdditionalDoctor[];
  onChange: (next: AppointmentAdditionalDoctor[]) => void;
  selectClassName: string;
  disabled?: boolean;
};

export function AdditionalDoctorsField({
  primaryProviderId,
  primaryProviderName,
  primaryDoctorId,
  sameClinicDoctors,
  providers,
  value,
  onChange,
  selectClassName,
  disabled: disabledProp,
}: AdditionalDoctorsFieldProps) {
  const disabled = disabledProp ?? false;
  const { lang } = useLang();
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const [showOtherClinic, setShowOtherClinic] = useState(false);
  const [otherProviderId, setOtherProviderId] = useState("");
  const [otherDoctorsState, setOtherDoctorsState] = useState<{
    providerId: string;
    rows: DoctorOption[];
    loading: boolean;
  }>({ providerId: "", rows: [], loading: false });
  const otherDoctors =
    showOtherClinic &&
    otherProviderId &&
    otherDoctorsState.providerId === otherProviderId
      ? otherDoctorsState.rows
      : EMPTY_DOCTORS;
  const loadingOtherDoctors =
    showOtherClinic &&
    Boolean(otherProviderId) &&
    (otherDoctorsState.providerId !== otherProviderId ||
      otherDoctorsState.loading);

  const medicalProviders = useMemo(
    () => providers.filter((provider) => provider.provider_type === "medical"),
    [providers],
  );

  const takenDoctorIds = useMemo(() => {
    const ids = new Set<string>();
    if (primaryDoctorId) ids.add(primaryDoctorId);
    for (const item of value) {
      if (item.doctor_id) ids.add(item.doctor_id);
    }
    return ids;
  }, [primaryDoctorId, value]);

  const sameClinicAvailable = useMemo(
    () => sameClinicDoctors.filter((doctor) => !takenDoctorIds.has(doctor.id)),
    [sameClinicDoctors, takenDoctorIds],
  );

  const otherClinicAvailable = useMemo(
    () => otherDoctors.filter((doctor) => !takenDoctorIds.has(doctor.id)),
    [otherDoctors, takenDoctorIds],
  );

  useEffect(() => {
    if (!showOtherClinic || !otherProviderId) {
      return;
    }
    let active = true;
    const providerId = otherProviderId;
    getProviderDoctors(providerId)
      .then((rows) => {
        if (active) {
          setOtherDoctorsState({ providerId, rows, loading: false });
        }
      })
      .catch(() => {
        if (active) {
          setOtherDoctorsState({ providerId, rows: [], loading: false });
        }
      });
    return () => {
      active = false;
    };
  }, [otherProviderId, showOtherClinic]);

  const atLimit = value.length >= MAX_ADDITIONAL_DOCTORS;

  function addDoctor(entry: AppointmentAdditionalDoctor) {
    if (disabled || atLimit || takenDoctorIds.has(entry.doctor_id)) return;
    onChange([...value, entry]);
  }

  function removeDoctor(doctorId: string) {
    if (disabled) return;
    onChange(value.filter((item) => item.doctor_id !== doctorId));
  }

  return (
    <div
      data-testid="appointment-additional-doctors"
      className="space-y-2 rounded-lg border border-border/60 bg-card/70 p-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-xs font-medium text-foreground">
          <UserPlus aria-hidden="true" className="size-3.5 text-muted-foreground" />
          <span>
            {tx(
              "Дополнительные врачи (совместный приём / операция)",
              "Weitere Ärzte (gemeinsamer Termin / OP)",
            )}
          </span>
        </div>
        {!disabled && !atLimit && primaryProviderId ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="appointment-additional-doctors-other-clinic-toggle"
            className="h-6 px-2 text-xs text-muted-foreground hover:text-foreground"
            onClick={() => {
              setShowOtherClinic((current) => !current);
              setOtherProviderId("");
            }}
          >
            <Plus aria-hidden="true" className="mr-1 size-3" />
            {showOtherClinic
              ? tx("Скрыть выбор другой клиники", "Andere Klinik ausblenden")
              : tx("Из другой клиники", "Aus anderer Klinik")}
          </Button>
        ) : null}
      </div>

      {value.length > 0 ? (
        <ul className="flex flex-wrap gap-1.5" data-testid="appointment-additional-doctors-list">
          {value.map((entry) => (
            <li
              key={entry.doctor_id}
              data-testid="appointment-additional-doctor-chip"
              className="inline-flex max-w-full items-center gap-1.5 rounded-md border border-border bg-background px-2 py-1 text-xs text-foreground"
            >
              <span className="truncate font-medium">{entry.doctor_name}</span>
              {entry.provider_name && entry.provider_id !== primaryProviderId ? (
                <span className="truncate text-muted-foreground">· {entry.provider_name}</span>
              ) : null}
              {!disabled ? (
                <button
                  type="button"
                  aria-label={tx(
                    `Убрать врача ${entry.doctor_name}`,
                    `Arzt ${entry.doctor_name} entfernen`,
                  )}
                  onClick={() => removeDoctor(entry.doctor_id)}
                  className="inline-flex size-4 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-muted hover:text-foreground"
                >
                  <X aria-hidden="true" className="size-3" />
                </button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}

      {!disabled && !atLimit && primaryProviderId && sameClinicAvailable.length > 0 ? (
        <NativeComboboxSelect
          aria-label={tx("Добавить врача из этой клиники", "Weiteren Arzt dieser Klinik hinzufügen")}
          data-testid="appointment-additional-doctors-same-clinic"
          value=""
          onChange={(event) => {
            const doctor = sameClinicAvailable.find((item) => item.id === event.target.value);
            if (!doctor) return;
            addDoctor({
              provider_id: primaryProviderId,
              provider_name: primaryProviderName,
              doctor_id: doctor.id,
              doctor_name: doctor.name,
            });
          }}
          className={selectClassName}
        >
          <option value="">
            {tx("+ Добавить врача из этой клиники…", "+ Weiteren Arzt dieser Klinik hinzufügen…")}
          </option>
          {sameClinicAvailable.map((doctor) => (
            <option key={doctor.id} value={doctor.id}>
              {doctorLabel(doctor, lang)}
            </option>
          ))}
        </NativeComboboxSelect>
      ) : null}

      {!disabled && !atLimit && (showOtherClinic || !primaryProviderId) ? (
        <div className="grid grid-cols-1 gap-2 @sm:grid-cols-2">
          <NativeComboboxSelect
            aria-label={tx("Клиника дополнительного врача", "Klinik des weiteren Arztes")}
            data-testid="appointment-additional-doctors-other-provider"
            value={otherProviderId}
            onChange={(event) => setOtherProviderId(event.target.value)}
            className={selectClassName}
          >
            <option value="">
              {tx("Выберите клинику…", "Klinik wählen…")}
            </option>
            {medicalProviders.map((provider) => (
              <option key={provider.id} value={provider.id}>
                {providerLabel(provider)}
              </option>
            ))}
          </NativeComboboxSelect>
          <NativeComboboxSelect
            aria-label={tx("Дополнительный врач", "Weiterer Arzt")}
            data-testid="appointment-additional-doctors-other-doctor"
            value=""
            disabled={!otherProviderId || loadingOtherDoctors || otherClinicAvailable.length === 0}
            onChange={(event) => {
              const provider = medicalProviders.find((item) => item.id === otherProviderId);
              const doctor = otherClinicAvailable.find((item) => item.id === event.target.value);
              if (!provider || !doctor) return;
              addDoctor({
                provider_id: provider.id,
                provider_name: provider.name,
                doctor_id: doctor.id,
                doctor_name: doctor.name,
              });
              setOtherProviderId("");
              if (primaryProviderId) setShowOtherClinic(false);
            }}
            className={selectClassName}
          >
            <option value="">
              {loadingOtherDoctors
                ? tx("Загрузка врачей…", "Ärzte werden geladen…")
                : !otherProviderId
                  ? tx("Сначала выберите клинику", "Zuerst Klinik wählen")
                  : otherClinicAvailable.length === 0
                    ? tx("Нет доступных врачей", "Keine weiteren Ärzte verfügbar")
                    : tx("+ Добавить врача…", "+ Arzt hinzufügen…")}
            </option>
            {otherClinicAvailable.map((doctor) => (
              <option key={doctor.id} value={doctor.id}>
                {doctorLabel(doctor, lang)}
              </option>
            ))}
          </NativeComboboxSelect>
        </div>
      ) : null}
    </div>
  );
}
