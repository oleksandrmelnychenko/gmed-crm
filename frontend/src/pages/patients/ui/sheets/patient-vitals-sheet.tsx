import { useMemo, useRef, useState, type FormEvent } from "react";
import { Activity, LoaderCircle, NotebookPen, Ruler } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Field as FormField,
  inputClass,
  textareaClass,
} from "@/components/ui-shell";
import { toast } from "@/components/ui/toast";
import { apiFetch } from "@/lib/api";
import { berlinLocalInputToIso, isoToBerlinLocalInput } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { PatientVitalMeasurement } from "@/pages/patients/model/detail-resource-types";
import { runWithFinally } from "../../model/async-task";
import { PatientFormSection as FormSection } from "../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

type FormState = {
  measuredAt: string;
  bpSystolic: string;
  bpDiastolic: string;
  heartRate: string;
  temperatureC: string;
  oxygenSaturation: string;
  respiratoryRate: string;
  weightKg: string;
  heightCm: string;
  bmi: string;
  notes: string;
};

function blankForm(): FormState {
  return {
    measuredAt: isoToBerlinLocalInput(new Date()),
    bpSystolic: "",
    bpDiastolic: "",
    heartRate: "",
    temperatureC: "",
    oxygenSaturation: "",
    respiratoryRate: "",
    weightKg: "",
    heightCm: "",
    bmi: "",
    notes: "",
  };
}

function numberToForm(value: number | null | undefined): string {
  return value == null ? "" : String(value);
}

function formFromMeasurement(measurement: PatientVitalMeasurement | null | undefined): FormState {
  if (!measurement) return blankForm();
  return {
    measuredAt: isoToBerlinLocalInput(measurement.measured_at),
    bpSystolic: numberToForm(measurement.bp_systolic),
    bpDiastolic: numberToForm(measurement.bp_diastolic),
    heartRate: numberToForm(measurement.heart_rate),
    temperatureC: numberToForm(measurement.temperature_c),
    oxygenSaturation: numberToForm(measurement.oxygen_saturation),
    respiratoryRate: numberToForm(measurement.respiratory_rate),
    weightKg: numberToForm(measurement.weight_kg),
    heightCm: numberToForm(measurement.height_cm),
    bmi: numberToForm(measurement.bmi),
    notes: measurement.notes ?? "",
  };
}

function parseNumber(value: string): number | undefined {
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  const parsed = Number(trimmed.replace(",", "."));
  return Number.isFinite(parsed) ? parsed : undefined;
}

function parseInteger(value: string): number | undefined {
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) && Number.isInteger(parsed) ? parsed : undefined;
}

function computeBmi(weightKg: string, heightCm: string): number | null {
  const weight = parseNumber(weightKg);
  const height = parseNumber(heightCm);
  if (weight == null || height == null || height <= 0) return null;
  const heightM = height / 100;
  return Math.round((weight / (heightM * heightM)) * 10) / 10;
}

function formatBmi(value: number) {
  return value.toLocaleString(undefined, { maximumFractionDigits: 1 });
}

const vitalsTextareaClassName = cn(textareaClass, "min-h-[80px]");

export function buildPatientVitalPayload(
  form: FormState,
  measuredAt: string,
  initialMeasurement?: PatientVitalMeasurement | null,
) {
  const bmiOverride = parseNumber(form.bmi);
  const bmiPreview = computeBmi(form.weightKg, form.heightCm);
  const bmiValue = bmiOverride ?? bmiPreview ?? undefined;
  const isUpdate = Boolean(initialMeasurement?.id);
  return {
    measured_at: measuredAt,
    bp_systolic: parseNumber(form.bpSystolic),
    bp_diastolic: parseNumber(form.bpDiastolic),
    heart_rate: parseInteger(form.heartRate),
    temperature_c: parseNumber(form.temperatureC),
    oxygen_saturation: parseNumber(form.oxygenSaturation),
    respiratory_rate: parseInteger(form.respiratoryRate),
    weight_kg: parseNumber(form.weightKg),
    height_cm: parseNumber(form.heightCm),
    bmi: bmiValue,
    notes: form.notes.trim() || null,
    ...(isUpdate
      ? {}
      : {
          source_country: initialMeasurement?.source_country ?? undefined,
          source_import_id: initialMeasurement?.source_import_id ?? undefined,
          source_candidate_id: initialMeasurement?.source_candidate_id ?? undefined,
          source_page: initialMeasurement?.source_page ?? undefined,
        }),
  };
}

export function PatientVitalsSheet(props: {
  patientId: string;
  initialMeasurement?: PatientVitalMeasurement | null;
  open: boolean;
  onOpenChange: (v: boolean) => void;
  onSaved: () => void;
}) {
  return (
    <PatientVitalsSheetContent
      key={`${props.patientId}:${props.open ? "open" : "closed"}:${props.initialMeasurement?.id ?? "new"}:${props.initialMeasurement?.measured_at ?? ""}`}
      {...props}
    />
  );
}

function PatientVitalsSheetContent({
  patientId,
  initialMeasurement,
  open,
  onOpenChange,
  onSaved,
}: {
  patientId: string;
  initialMeasurement?: PatientVitalMeasurement | null;
  open: boolean;
  onOpenChange: (v: boolean) => void;
  onSaved: () => void;
}) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [form, setForm] = useState<FormState>(() =>
    open ? formFromMeasurement(initialMeasurement) : blankForm(),
  );
  const [busy, setBusy] = useState(false);
  const submitInFlightRef = useRef(false);

  const bmiPreview = useMemo(
    () => computeBmi(form.weightKg, form.heightCm),
    [form.weightKg, form.heightCm],
  );

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || submitInFlightRef.current) return;
    const measuredAt = berlinLocalInputToIso(form.measuredAt);
    if (!measuredAt) {
      toast.error(l("patients_invalid_date_2"));
      return;
    }

    const endpoint = initialMeasurement?.id
      ? `/patients/${patientId}/vitals/${initialMeasurement.id}/update`
      : `/patients/${patientId}/vitals`;
    const vitalBody = JSON.stringify(
      buildPatientVitalPayload(form, measuredAt, initialMeasurement),
    );
    submitInFlightRef.current = true;
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          await apiFetch(endpoint, {
            method: "POST",
            body: vitalBody,
          });
          toast.success(l("patients_vital_measurement_saved"));
          onOpenChange(false);
          onSaved();
        } catch (error) {
          toast.error(error instanceof Error ? error.message : t.common_failed_create);
        }
      },
      () => {
        submitInFlightRef.current = false;
        setBusy(false);
      },
    );
  }

  return (
    <PatientSheetScaffold icon={Activity} presentation="dialog" requireChanges={Boolean(initialMeasurement?.id)}
      open={open}
      onOpenChange={onOpenChange}
      maxWidthClassName="sm:max-w-[540px]"
      onSubmit={handleSubmit}
      title={
        <span className="inline-flex max-w-full flex-wrap items-center gap-2 pr-2">
          <span>
            {initialMeasurement?.id ? t.common_edit : l("patients_add_vital_measurement")}
          </span>
          {bmiPreview != null ? (
            <Badge
              variant="outline"
              className="rounded-full border-sky-200 bg-sky-50 text-[11px] text-sky-700"
            >
              {l("patients_bmi")} {formatBmi(bmiPreview)}
            </Badge>
          ) : null}
        </span>
      }
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={() => onOpenChange(false)}
          >
            {t.common_cancel}
          </Button>
          <Button type="submit" size="sm" className="h-8 rounded-lg gap-1.5" disabled={busy}>
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {t.common_save}
          </Button>
        </>
      }
    >
      <FormSection icon={Activity} title={l("patients_measurement")}>
        <FormField
          label={l("patients_measured_at")}
          htmlFor="patient-vitals-measured-at"
        >
          <Input
            id="patient-vitals-measured-at"
            type="datetime-local"
            value={form.measuredAt}
            onChange={(event) =>
              setForm((current) => ({ ...current, measuredAt: event.target.value }))
            }
            className={inputClass}
            required
          />
        </FormField>

        <div className="grid gap-3 md:grid-cols-3">
          <FormField
            label={l("patients_bp_systolic")}
            htmlFor="patient-vitals-bp-systolic"
          >
            <Input
              id="patient-vitals-bp-systolic"
              inputMode="decimal"
              value={form.bpSystolic}
              onChange={(event) =>
                setForm((current) => ({ ...current, bpSystolic: event.target.value }))
              }
              className={inputClass}
              placeholder={l("patients_pressure_unit_placeholder")}
            />
          </FormField>
          <FormField
            label={l("patients_bp_diastolic")}
            htmlFor="patient-vitals-bp-diastolic"
          >
            <Input
              id="patient-vitals-bp-diastolic"
              inputMode="decimal"
              value={form.bpDiastolic}
              onChange={(event) =>
                setForm((current) => ({ ...current, bpDiastolic: event.target.value }))
              }
              className={inputClass}
              placeholder={l("patients_pressure_unit_placeholder")}
            />
          </FormField>
          <FormField
            label={l("patients_heart_rate")}
            htmlFor="patient-vitals-heart-rate"
          >
            <Input
              id="patient-vitals-heart-rate"
              inputMode="numeric"
              value={form.heartRate}
              onChange={(event) =>
                setForm((current) => ({ ...current, heartRate: event.target.value }))
              }
              className={inputClass}
              placeholder={l("patients_heart_rate_unit_placeholder")}
            />
          </FormField>
        </div>
        <div className="grid gap-3 md:grid-cols-3">
          <FormField
            label={tx("Температура, °C", "Temperatur, °C")}
            htmlFor="patient-vitals-temperature"
          >
            <Input
              id="patient-vitals-temperature"
              inputMode="decimal"
              value={form.temperatureC}
              onChange={(event) =>
                setForm((current) => ({ ...current, temperatureC: event.target.value }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField
            label={tx("Сатурация, %", "Sauerstoffsättigung, %")}
            htmlFor="patient-vitals-oxygen-saturation"
          >
            <Input
              id="patient-vitals-oxygen-saturation"
              inputMode="decimal"
              value={form.oxygenSaturation}
              onChange={(event) =>
                setForm((current) => ({ ...current, oxygenSaturation: event.target.value }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField
            label={tx("Частота дыхания, /мин", "Atemfrequenz, /min")}
            htmlFor="patient-vitals-respiratory-rate"
          >
            <Input
              id="patient-vitals-respiratory-rate"
              inputMode="numeric"
              value={form.respiratoryRate}
              onChange={(event) =>
                setForm((current) => ({ ...current, respiratoryRate: event.target.value }))
              }
              className={inputClass}
            />
          </FormField>
        </div>
      </FormSection>

      <FormSection icon={Ruler} title={l("patients_anthropometry")}>
        <div className="grid gap-3 md:grid-cols-3">
          <FormField
            label={l("patients_weight_kg")}
            htmlFor="patient-vitals-weight"
          >
            <Input
              id="patient-vitals-weight"
              inputMode="decimal"
              value={form.weightKg}
              onChange={(event) =>
                setForm((current) => ({ ...current, weightKg: event.target.value }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField
            label={l("patients_height_cm")}
            htmlFor="patient-vitals-height"
          >
            <Input
              id="patient-vitals-height"
              inputMode="decimal"
              value={form.heightCm}
              onChange={(event) =>
                setForm((current) => ({ ...current, heightCm: event.target.value }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField
            label={l("patients_bmi_optional")}
            htmlFor="patient-vitals-bmi"
          >
            <Input
              id="patient-vitals-bmi"
              inputMode="decimal"
              value={form.bmi}
              onChange={(event) =>
                setForm((current) => ({ ...current, bmi: event.target.value }))
              }
              className={inputClass}
              placeholder={bmiPreview != null ? formatBmi(bmiPreview) : ""}
            />
          </FormField>
        </div>
      </FormSection>

      <FormSection icon={NotebookPen} title={l("patients_additional")}>
        <FormField label={l("appointments_notes")} htmlFor="patient-vitals-notes">
          <textarea
            id="patient-vitals-notes"
            className={vitalsTextareaClassName}
            value={form.notes}
            onChange={(event) =>
              setForm((current) => ({ ...current, notes: event.target.value }))
            }
            placeholder={l("patients_clinical_context_observations_circumstances")}
          />
        </FormField>
      </FormSection>
    </PatientSheetScaffold>
  );
}
