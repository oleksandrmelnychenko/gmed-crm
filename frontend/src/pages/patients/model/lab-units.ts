import { labAnalyteKey, labUnitKey } from "./lab-categories";
import { labNameIn } from "./lab-names";

/** The unit the office chose per analyte. */
export type LabUnits = ReadonlyMap<string, string>;

export function labUnits(list: readonly { analyte_key: string; unit: string }[] | null | undefined): LabUnits {
  return new Map((list ?? []).map((entry) => [entry.analyte_key, entry.unit]));
}

const PREFIX: Record<string, number> = { "": 1, d: 1e-1, c: 1e-2, m: 1e-3, "µ": 1e-6, n: 1e-9, p: 1e-12, f: 1e-15 };

/** "mg/dl" as grams per litre, "mmol/l" as moles per litre. */
function sizeOf(unit: string): { kind: "mass" | "amount"; factor: number } | null {
  const match = /^([mµnpf]?)(g|mol)\/([dcmµ]?)l$/.exec(labUnitKey(unit));
  if (!match) return null;
  return { kind: match[2] === "g" ? "mass" : "amount", factor: PREFIX[match[1]] / PREFIX[match[3]] };
}

/** Grams per mole, by the German name of the analyte. Triglycerides as triolein, urea as urea, phosphate as phosphorus. */
const MOLAR_MASS: Record<string, number> = {
  "Glukose": 180.16, "Gesamtcholesterin": 386.65, "LDL-Cholesterin": 386.65, "HDL-Cholesterin": 386.65, "Non-HDL-Cholesterin": 386.65,
  "Triglyceride": 885.4, "Kreatinin": 113.12, "Harnstoff": 60.06, "Harnsäure": 168.11, "Bilirubin gesamt": 584.66,
  "Calcium": 40.078, "Magnesium": 24.305, "Eisen": 55.845, "Zink": 65.38, "Phosphat": 30.974, "Homocystein": 135.18,
  "Vitamin B12": 1355.4, "Vitamin D (25-OH)": 400.64, "Folsäure": 441.4,
  "Testosteron": 288.42, "Cortisol": 362.46, "Estradiol": 272.38, "Freies T3": 650.97, "Freies T4": 776.87,
};

/** These are given in µmol/l, all others in mmol/l. */
const MICROMOLES = new Set(["Kreatinin", "Harnsäure", "Bilirubin gesamt", "Eisen", "Zink", "Homocystein"]);

const HEMATOCRIT = /^(?:h(?:ä|ae|a|e)mato[kc]rit|гематокрит|hct|hkt)(?![a-zа-яё])/i;

function molarMass(name: string): number | null {
  const german = labNameIn(name, "de");
  if (german && MOLAR_MASS[german]) return MOLAR_MASS[german];
  // Fasting glucose is the same substance under another name.
  return /^(?:glu[ck]ose|blutzucker)\b/i.test(name.trim()) ? MOLAR_MASS.Glukose : null;
}

/** How a number changes from one unit to the other; `null`: these units measure different things. */
export function labConversion(name: string, from: string | null | undefined, to: string): ((value: number) => number) | null {
  if (!from?.trim()) return null;
  const [source, target] = [labUnitKey(from), labUnitKey(to)];
  if (source === target) return (value) => value;
  if (/^hb ?a1c/i.test(name.trim())) {
    // NGSP and IFCC, the master equation of the reference laboratories.
    if (source === "%" && target === "mmol/mol") return (value) => (value - 2.152) / 0.09148;
    if (source === "mmol/mol" && target === "%") return (value) => value * 0.09148 + 2.152;
    return null;
  }
  // Litres of cells in a litre of blood, or the same share in percent.
  if (HEMATOCRIT.test(name.trim())) {
    if (source === "l/l" && target === "%") return (value) => value * 100;
    if (source === "%" && target === "l/l") return (value) => value / 100;
    return null;
  }
  const [a, b] = [sizeOf(from), sizeOf(to)];
  if (!a || !b) return null;
  if (a.kind === b.kind) return (value) => (value * a.factor) / b.factor;
  const mass = molarMass(name);
  if (!mass) return null;
  return a.kind === "mass" ? (value) => (value * a.factor) / mass / b.factor : (value) => (value * a.factor * mass) / b.factor;
}

/** Units an analyte may be shown in: those in use, and the usual other one where it can be calculated. */
export function labUnitChoices(name: string, units: readonly (string | null | undefined)[]): string[] {
  const used = new Map<string, string>();
  for (const unit of units) if (unit?.trim() && !used.has(labUnitKey(unit))) used.set(labUnitKey(unit), unit.trim());
  const first = [...used.values()][0];
  if (!first) return [];
  for (const usual of ["mg/dl", "mmol/l", "µmol/l", "g/l", "g/dl", "%", "mmol/mol", "L/L"]) {
    if (used.has(labUnitKey(usual)) || !labConversion(name, first, usual)) continue;
    if ((usual === "µmol/l") !== MICROMOLES.has(labNameIn(name, "de") ?? "") && usual.endsWith("mol/l")) continue;
    // Not every calculable unit is a usual one: a value of 0,00002 helps nobody.
    const sample = labConversion(name, first, usual)?.(first === "%" ? 6 : 1) ?? 0;
    if (sample >= 0.01 && sample <= 1000) used.set(labUnitKey(usual), usual);
  }
  return [...used.values()].filter((unit) => labConversion(name, first, unit));
}

/** Units that do not measure the same thing for this analyte. */
export function incompatibleLabUnits(name: string, units: readonly string[]): string[] {
  const [first, ...others] = units;
  return first && others.some((unit) => !labConversion(name, first, unit) && !labConversion(name, unit, first)) ? [...units] : [];
}

interface Convertible {
  analyte_name: string;
  result_text: string;
  numeric_result?: number | string | null;
  comparator?: string | null;
  unit?: string | null;
  reference_text?: string | null;
  reference_low?: number | string | null;
  reference_high?: number | string | null;
}

export type ShownLabResult<T> = T & {
  /** What the document printed, where the table shows another unit. */
  printed?: string;
};

const rounded = (value: number) => String(Number(value.toPrecision(3)));

/** The result in the chosen unit. What cannot be calculated stays as it is printed. */
export function inChosenUnit<T extends Convertible>(result: T, units: LabUnits): ShownLabResult<T> {
  const unit = units.get(labAnalyteKey(result.analyte_name));
  if (!unit || !result.unit) return result;
  const convert = labConversion(result.analyte_name, result.unit, unit);
  if (!convert) return result;
  if (labUnitKey(unit) === labUnitKey(result.unit)) return { ...result, unit };
  const number = (value: number | string | null | undefined) => {
    const parsed = value === null || value === undefined || value === "" ? Number.NaN : Number(value);
    return Number.isFinite(parsed) ? parsed : null;
  };
  const value = number(result.numeric_result);
  if (value === null) return result;
  const comparator = result.comparator && result.comparator !== "=" ? result.comparator : "";
  const [low, high] = [number(result.reference_low), number(result.reference_high)].map((bound) => (bound === null ? null : Number(rounded(convert(bound)))));
  // "< 5,7" and "<= 5,7" are two norms: the limit stays what the document printed.
  const equal = /=|[≤≥]/.test(result.reference_text ?? "") ? "=" : "";
  const reference = low !== null && high !== null ? `${low}-${high}` : high !== null ? `<${equal}${high}` : low !== null ? `>${equal}${low}` : null;
  const shown = rounded(convert(value));
  return {
    ...result,
    unit,
    result_text: `${comparator}${shown}`,
    numeric_result: Number(shown),
    reference_text: reference,
    reference_low: low,
    reference_high: high,
    printed: [result.result_text.trim(), result.unit.trim(), result.reference_text?.trim() ? `(${result.reference_text.trim()})` : ""].filter(Boolean).join(" "),
  };
}
