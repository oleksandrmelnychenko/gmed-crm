import { portalText, type PortalLang } from "@/lib/portal-i18n";

import type { PortalVitalsChartSeries } from "./portal-vitals-trends-chart";

export type VitalMetricId =
  | "weight" | "blood_pressure" | "heart_rate" | "glucose" | "temperature"
  | "bmi" | "oxygen_saturation" | "steps" | "sleep" | "waist";

export type OwnMeasurement = {
  id: string;
  metric: Exclude<VitalMetricId, "bmi">;
  value: number;
  value_secondary: number | null;
  measured_at: string;
};

export type OwnMeasurements = { widgets: VitalMetricId[]; entries: OwnMeasurement[] };

export type GlucoseUnit = "mmol" | "mgdl";

/** Blood sugar is stored in mmol/l; mg/dl is the same value in the other unit. */
const MGDL_PER_MMOL = 18.016;
const GLUCOSE_UNIT_KEY = "gmed.portal.glucose-unit";

export function glucoseIn(unit: GlucoseUnit, mmol: number): number {
  return unit === "mgdl" ? Math.round(mmol * MGDL_PER_MMOL) : Math.round(mmol * 10) / 10;
}

export function glucoseToMmol(unit: GlucoseUnit, value: number): number {
  return unit === "mgdl" ? value / MGDL_PER_MMOL : value;
}

export function glucoseUnitLabel(unit: GlucoseUnit, lang: PortalLang): string {
  if (unit === "mgdl") return lang === "ru" ? "мг/дл" : "mg/dl";
  return lang === "ru" ? "ммоль/л" : "mmol/l";
}

export function savedGlucoseUnit(lang: PortalLang): GlucoseUnit {
  try {
    const saved = window.localStorage.getItem(GLUCOSE_UNIT_KEY);
    if (saved === "mmol" || saved === "mgdl") return saved;
  } catch {
    // Without storage the unit follows the language.
  }
  return lang === "de" ? "mgdl" : "mmol";
}

export function saveGlucoseUnit(unit: GlucoseUnit) {
  try {
    window.localStorage.setItem(GLUCOSE_UNIT_KEY, unit);
  } catch {
    // The choice then holds for this visit only.
  }
}

export type VitalMetric = {
  id: VitalMetricId;
  title: string;
  unit: string;
  series: PortalVitalsChartSeries[];
  /** The clinic calculates it: shown, never entered. */
  readOnly?: boolean;
  /** The server's limits, so a slip is named before it is sent. */
  range: [number, number];
};

/** The keys of the record's points (`vitals_history`) and of the own values are the same series. */
export const OWN_SERIES: Record<OwnMeasurement["metric"], [string, string?]> = {
  weight: ["weight_kg"],
  blood_pressure: ["bp_systolic", "bp_diastolic"],
  heart_rate: ["heart_rate"],
  glucose: ["glucose"],
  temperature: ["temperature_c"],
  oxygen_saturation: ["oxygen_saturation"],
  steps: ["steps"],
  sleep: ["sleep"],
  waist: ["waist"],
};

export function vitalMetrics(lang: PortalLang, glucoseUnit: GlucoseUnit): VitalMetric[] {
  const text = (de: string, ru: string, en: string, es: string) => portalText(lang, { de, ru, en, es });
  const single = (id: VitalMetricId, key: string, title: string, unit: string, range: [number, number], readOnly = false): VitalMetric =>
    ({ id, title, unit, range, readOnly, series: [{ key, label: title }] });
  return [
    single("weight", "weight_kg", text("Gewicht", "Вес", "Weight", "Peso"), text("kg", "кг", "kg", "kg"), [1, 500]),
    {
      id: "blood_pressure",
      title: text("Blutdruck", "Давление", "Blood pressure", "Presión arterial"),
      unit: text("mmHg", "мм рт. ст.", "mmHg", "mmHg"),
      range: [20, 300],
      series: [
        { key: "bp_systolic", label: text("systolisch", "систолическое", "systolic", "sistólica") },
        { key: "bp_diastolic", label: text("diastolisch", "диастолическое", "diastolic", "diastólica"), dashed: true },
      ],
    },
    single("heart_rate", "heart_rate", text("Puls", "Пульс", "Pulse", "Pulso"), text("/min", "уд/мин", "bpm", "lpm"), [20, 300]),
    single("glucose", "glucose", text("Blutzucker", "Сахар", "Blood sugar", "Glucosa"), glucoseUnitLabel(glucoseUnit, lang), glucoseUnit === "mgdl" ? [19, 1080] : [1, 60]),
    single("temperature", "temperature_c", text("Temperatur", "Температура", "Temperature", "Temperatura"), "°C", [25, 45]),
    single("bmi", "bmi", text("BMI", "ИМТ", "BMI", "IMC"), "", [5, 100], true),
    single("oxygen_saturation", "oxygen_saturation", text("Sauerstoffsättigung", "Сатурация", "Oxygen saturation", "Saturación de oxígeno"), "%", [20, 100]),
    single("steps", "steps", text("Schritte", "Шаги", "Steps", "Pasos"), "", [0, 200_000]),
    single("sleep", "sleep", text("Schlaf", "Сон", "Sleep", "Sueño"), text("Std.", "ч", "h", "h"), [0, 24]),
    single("waist", "waist", text("Taillenumfang", "Объём талии", "Waist", "Cintura"), text("cm", "см", "cm", "cm"), [20, 300]),
  ];
}

export const VITAL_PERIODS = ["week", "month", "quarter", "year", "all"] as const;
export type VitalPeriod = (typeof VITAL_PERIODS)[number];

const PERIOD_DAYS: Record<Exclude<VitalPeriod, "all">, number> = { week: 7, month: 30, quarter: 91, year: 365 };

export function periodStart(period: VitalPeriod, now: number): number {
  return period === "all" ? Number.NEGATIVE_INFINITY : now - PERIOD_DAYS[period] * 86_400_000;
}

/** One line of the history: the clinic's value or the patient's own one. */
export type VitalHistoryRow = { key: string; t: number; measuredAt: string; text: string; own: OwnMeasurement | null };

/** «5,4» and «5.4» are the same number at home. */
export function measuredNumber(value: string): number | null {
  const text = value.trim().replace(",", ".");
  if (!/^\d+(\.\d+)?$/.test(text)) return null;
  const parsed = Number(text);
  return Number.isFinite(parsed) ? parsed : null;
}
