import { appDateKeyOf } from "@/lib/app-time-zone";
import type { PortalLang } from "@/lib/portal-i18n";

export type PortalLabResult = {
  id: string;
  measured_at: string;
  panel: string | null;
  laboratory_name: string | null;
  analyte_name: string;
  result_text: string;
  numeric_result?: number | string | null;
  comparator?: string | null;
  unit: string | null;
  reference_text: string | null;
  reference_low?: number | string | null;
  reference_high?: number | string | null;
  abnormal_flag: string;
};

/**
 * Canonical initial sorting order of laboratory categories in the patient portal
 * (owner 2026-12-13):
 * Blutbild > Differenzial Blutbild relativ > Differenzial Blutbild absolut >
 * Gerinnung > Elektrolyte > Nierenwerte > Diabetologie > Lipide > Leberwerte >
 * Pankreas > Schilddrüse > Eisenstoffwechsel > Tumormarker > Hormone >
 * Entzündungsparameter > Vitamine > Herzparameter > Antikörper > Infektion > Urin
 */
export const CANONICAL_LAB_CATEGORY_ORDER = [
  "Blutbild",
  "Differenzial Blutbild relativ",
  "Differenzial Blutbild absolut",
  "Gerinnung",
  "Elektrolyte",
  "Nierenwerte",
  "Diabetologie",
  "Lipide",
  "Leberwerte",
  "Pankreas",
  "Schilddrüse",
  "Eisenstoffwechsel",
  "Tumormarker",
  "Hormone",
  "Entzündungsparameter",
  "Vitamine",
  "Herzparameter",
  "Antikörper",
  "Infektion",
  "Urin",
] as const;

type CategoryRule = {
  rank: number;
  patterns: RegExp[];
};

const CANONICAL_CATEGORY_RULES: readonly CategoryRule[] = [
  {
    rank: 1,
    patterns: [
      /\bdifferen[tz]ial[\s-]*blutbild\b.*\brelativ\b/i,
      /\bdiff[\s.-]*blutbild\b.*\brel\b/i,
      /дифференц.*относ|лейкоцитарн.*формул.*относ/i,
      /\bdifferential\b.*\brelative\b/i,
    ],
  },
  {
    rank: 2,
    patterns: [
      /\bdifferen[tz]ial[\s-]*blutbild\b.*\babsolut\b/i,
      /\bdiff[\s.-]*blutbild\b.*\babs\b/i,
      /дифференц.*абсол|лейкоцитарн.*формул.*абсол/i,
      /\bdifferential\b.*\babsolute\b/i,
    ],
  },
  {
    rank: 0,
    patterns: [
      /\bblutbild\b/i,
      /\bh[aä]matologie\b/i,
      /общий\s+анализ\s+крови|клинический\s+анализ\s+крови|гематолог/i,
      /\bblood\s*count\b|\bcbc\b|\bhematology\b|\bhemograma\b/i,
    ],
  },
  {
    rank: 3,
    patterns: [
      /\bgerinnung/i,
      /\bh[aä]mostase/i,
      /коагулограмм|св[её]ртываем|гемостаз/i,
      /\bcoagulation\b|\bcoagulaci[oó]n\b/i,
    ],
  },
  {
    rank: 4,
    patterns: [
      /\belektrolyt/i,
      /\bspurenelement/i,
      /электролит|микроэлемент/i,
      /\belectrolyte|\belectrolito/i,
    ],
  },
  // Broad biochemistry panels ("Биохимия" / "Klinische Chemie") sit in the clinical
  // chemistry band right after Gerinnung/Elektrolyte and before Tumormarker/Infektion/Urin.
  {
    rank: 4.5,
    patterns: [
      /биохим/i,
      /\bbiochem/i,
      /\bklinische\s+chemie\b/i,
      /\bstoffwechsel\b/i,
      /\bbioqu[ií]mica\b/i,
    ],
  },
  {
    rank: 5,
    patterns: [
      /\bnieren/i,
      /\bniere\b/i,
      /\bharntrakt\b/i,
      /почк|почечн/i,
      /\bkidney\b|\brenal\b/i,
    ],
  },
  {
    rank: 6,
    patterns: [
      /\bdiabet/i,
      /\bglukose|\bglucose|\bblutzucker/i,
      /диабет|углеводн/i,
    ],
  },
  {
    rank: 7,
    patterns: [
      /\blipid/i,
      /\bfettstoffwechsel\b|\bfettwerte\b/i,
      /липид|холестерин/i,
      /\bl[ií]pido/i,
    ],
  },
  {
    rank: 8,
    patterns: [
      /\bleber/i,
      /\bgalle\b/i,
      /\benzyme\b/i,
      /печен|печ[её]ноч/i,
      /\bliver\b|\bhep[aá]tic/i,
    ],
  },
  {
    rank: 9,
    patterns: [
      /\bpankreas\b|\bpancreas\b|\bp[aá]ncreas\b/i,
      /панкреас|поджелудоч/i,
    ],
  },
  {
    rank: 10,
    patterns: [
      /\bschilddr[uü]se/i,
      /щитовидн/i,
      /\bthyroid\b|\btiroides\b/i,
    ],
  },
  {
    rank: 11,
    patterns: [
      /\beisen/i,
      /желез|ферритин/i,
      /\biron\b|\bhierro\b/i,
    ],
  },
  {
    rank: 12,
    patterns: [
      /\btumor/i,
      /онкомаркер|опухол/i,
    ],
  },
  {
    rank: 13,
    patterns: [
      /\bhormon/i,
      /гормон|эндокрин/i,
    ],
  },
  {
    rank: 14,
    patterns: [
      /\bentz[uü]ndung/i,
      /воспален/i,
      /\binflamm|\binflamac/i,
    ],
  },
  {
    rank: 15,
    patterns: [
      /\bvitamin/i,
      /витамин/i,
    ],
  },
  {
    rank: 16,
    patterns: [
      /\bherz/i,
      /\bkardio|\bcardiac|\bcard[ií]ac/i,
      /сердц|кардиомаркер|кардиолог/i,
    ],
  },
  {
    rank: 17,
    patterns: [
      /\b(?:auto)?antik[oö]rper/i,
      /\bimmun/i,
      /антител|аутоантител|иммунолог/i,
      /\bantibod|\banticuerpo/i,
    ],
  },
  {
    rank: 18,
    patterns: [
      /\binfekt/i,
      /\bserolog|\bimpftiter/i,
      /инфекц|серолог/i,
      /\binfect|\binfecc/i,
    ],
  },
  {
    rank: 19,
    patterns: [
      /\burin/i,
      /моч[аиуе]/i,
      /\borina\b/i,
    ],
  },
];

const GENERIC_PANEL_RE = /^(?:labor|sonstiges|sonstige|other|others|otros|другое|прочее|общее)$/i;

export function normalizeLabCategoryKey(panel: string | null | undefined): string {
  return (panel ?? "").trim().replace(/\s+/g, " ").toLocaleLowerCase();
}

export function labCategoryRank(panel: string | null | undefined): number {
  const normalized = normalizeLabCategoryKey(panel);
  if (!normalized || GENERIC_PANEL_RE.test(normalized)) {
    return 200;
  }
  for (const rule of CANONICAL_CATEGORY_RULES) {
    if (rule.patterns.some((pattern) => pattern.test(normalized))) {
      return rule.rank;
    }
  }
  return 100;
}

export function uncategorizedPanelLabel(lang: PortalLang): string {
  switch (lang) {
    case "de":
      return "Sonstige";
    case "en":
      return "Other";
    case "es":
      return "Otros";
    default:
      return "Другое";
  }
}

export function isAbnormalLabFlag(flag: string | null | undefined): boolean {
  return flag === "low" || flag === "high" || flag === "abnormal";
}

function toFiniteNumber(value: unknown): number | null {
  if (typeof value === "number") return Number.isFinite(value) ? value : null;
  if (typeof value === "string") {
    const trimmed = value.trim().replace(/\s+/g, "").replace(",", ".");
    if (!trimmed) return null;
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
}

/**
 * Extracts a numeric level from a lab result, preferring the DB `numeric_result`
 * and falling back to parsing `result_text` (e.g. "102", "5,6", "< 0,5").
 * Qualitative strings ("не обнаружен", "negativ", "1:160") return null.
 */
export function parseNumericLabValue(item: Pick<PortalLabResult, "numeric_result" | "result_text">): number | null {
  const direct = toFiniteNumber(item.numeric_result);
  if (direct !== null) return direct;

  const text = (item.result_text ?? "").trim();
  if (!text) return null;
  // Exclude titers like "1:160" or dates like "09.12.2026".
  if (/[:/]/.test(text) || /^\d{2}\.\d{2}\.\d{4}$/.test(text)) return null;

  const match = /^(?:[<>≤≥]=?\s*)?([+-]?\d+(?:[.,]\d+)?)(?:\s*(?:%|mg|g|mmol|µmol|umol|u\/l|iu|ml|l|ng|pg|fl|t\/l|g\/l).*)?$/i.exec(text);
  if (!match) return null;
  return toFiniteNumber(match[1]);
}

export type LabReferenceBounds = {
  low: number | null;
  high: number | null;
};

/**
 * Extracts numeric reference bounds from DB `reference_low`/`reference_high`
 * or parses `reference_text` ("70-99", "0,70–1,20", "< 5,7", "> 90", "<= 60").
 */
export function parseLabReferenceRange(
  item: Pick<PortalLabResult, "reference_low" | "reference_high" | "reference_text">,
): LabReferenceBounds {
  const dbLow = toFiniteNumber(item.reference_low);
  const dbHigh = toFiniteNumber(item.reference_high);
  if (dbLow !== null || dbHigh !== null) {
    return { low: dbLow, high: dbHigh };
  }

  const text = (item.reference_text ?? "").trim();
  if (!text) return { low: null, high: null };

  // Two-sided range: "70-99", "0,70 - 1,20", "3.5–5.1"
  const rangeMatch = /([+-]?\d+(?:[.,]\d+)?)\s*[-–—]\s*([+-]?\d+(?:[.,]\d+)?)/.exec(text);
  if (rangeMatch) {
    const low = toFiniteNumber(rangeMatch[1]);
    const high = toFiniteNumber(rangeMatch[2]);
    if (low !== null && high !== null && low <= high) {
      return { low, high };
    }
  }

  // Upper-bounded: "< 5,7", "<= 50", "≤ 60", "bis 50"
  const upperMatch = /^(?:<=|≤|<|bis\s+|до\s+)\s*([+-]?\d+(?:[.,]\d+)?)/i.exec(text);
  if (upperMatch) {
    return { low: null, high: toFiniteNumber(upperMatch[1]) };
  }

  // Lower-bounded: "> 90", ">= 60", "≥ 60", "ab 60"
  const lowerMatch = /^(?:>=|≥|>|ab\s+|от\s+)\s*([+-]?\d+(?:[.,]\d+)?)/i.exec(text);
  if (lowerMatch) {
    return { low: toFiniteNumber(lowerMatch[1]), high: null };
  }

  return { low: null, high: null };
}

export function formatLabDate(iso: string): string {
  const key = appDateKeyOf(iso);
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key);
  return match ? `${match[3]}.${match[2]}.${match[1]}` : key || iso;
}

export function formatLabShortDate(iso: string): string {
  const key = appDateKeyOf(iso);
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key);
  return match ? `${match[3]}.${match[2]}.${match[1].slice(2)}` : key || iso;
}

export type LabCategoryGroup = {
  key: string;
  label: string;
  rank: number;
  rows: PortalLabResult[];
  abnormalCount: number;
  latestDateIso: string;
};

export type LabSortMode = "category" | "date" | "analyte";

function compareMeasuredAtDesc(a: PortalLabResult, b: PortalLabResult): number {
  const ta = Date.parse(a.measured_at) || 0;
  const tb = Date.parse(b.measured_at) || 0;
  if (tb !== ta) return tb - ta;
  return a.analyte_name.localeCompare(b.analyte_name, undefined, { sensitivity: "base" });
}

export function buildLabCategoryGroups(
  rows: readonly PortalLabResult[],
  lang: PortalLang,
): LabCategoryGroup[] {
  const map = new Map<string, LabCategoryGroup>();
  const fallbackLabel = uncategorizedPanelLabel(lang);

  for (const row of rows) {
    const trimmed = row.panel?.trim() ?? "";
    const key = normalizeLabCategoryKey(trimmed) || "__uncategorized__";
    const label = trimmed || fallbackLabel;
    const rank = labCategoryRank(trimmed);

    let group = map.get(key);
    if (!group) {
      group = {
        key,
        label,
        rank,
        rows: [],
        abnormalCount: 0,
        latestDateIso: row.measured_at,
      };
      map.set(key, group);
    }
    group.rows.push(row);
    if (isAbnormalLabFlag(row.abnormal_flag)) {
      group.abnormalCount += 1;
    }
    if ((Date.parse(row.measured_at) || 0) > (Date.parse(group.latestDateIso) || 0)) {
      group.latestDateIso = row.measured_at;
    }
  }

  return [...map.values()]
    .map((group) => ({
      ...group,
      rows: [...group.rows].sort(compareMeasuredAtDesc),
    }))
    .sort((left, right) => {
      if (left.rank !== right.rank) return left.rank - right.rank;
      return left.label.localeCompare(right.label, undefined, { sensitivity: "base" });
    });
}

export function sortLabResultsFlat(
  rows: readonly PortalLabResult[],
  mode: LabSortMode,
): PortalLabResult[] {
  const copy = [...rows];
  if (mode === "date") {
    return copy.sort((a, b) => {
      const cmp = compareMeasuredAtDesc(a, b);
      if (cmp !== 0) return cmp;
      return labCategoryRank(a.panel) - labCategoryRank(b.panel);
    });
  }
  if (mode === "analyte") {
    return copy.sort((a, b) => {
      const nameCmp = a.analyte_name.localeCompare(b.analyte_name, undefined, { sensitivity: "base" });
      if (nameCmp !== 0) return nameCmp;
      return compareMeasuredAtDesc(a, b);
    });
  }
  return copy.sort((a, b) => {
    const rankDiff = labCategoryRank(a.panel) - labCategoryRank(b.panel);
    if (rankDiff !== 0) return rankDiff;
    const panelCmp = (a.panel ?? "").localeCompare(b.panel ?? "", undefined, { sensitivity: "base" });
    if (panelCmp !== 0) return panelCmp;
    return compareMeasuredAtDesc(a, b);
  });
}

export type PortalLabChartPoint = {
  id: string;
  xKey: string;
  measuredAt: string;
  dateLabel: string;
  shortDateLabel: string;
  value: number;
  displayValue: string;
  unit: string;
  referenceText: string;
  referenceLow: number | null;
  referenceHigh: number | null;
  abnormalFlag: string;
  laboratoryName: string;
};

export type PortalLabAnalyteSeries = {
  key: string;
  analyteName: string;
  categoryLabel: string;
  categoryRank: number;
  unit: string;
  referenceText: string;
  referenceLow: number | null;
  referenceHigh: number | null;
  latestPoint: PortalLabChartPoint;
  points: PortalLabChartPoint[];
};

export function analyteSeriesKey(analyteName: string, unit: string | null | undefined): string {
  return `${analyteName.trim().toLocaleLowerCase()}::${(unit ?? "").trim().toLocaleLowerCase()}`;
}

/**
 * Builds chronological X/Y chart series (X = time oldest -> newest, Y = measured
 * numeric level with reference range) for all numeric analytes, ordered by the
 * canonical clinical category order.
 */
export function buildLabAnalyteSeries(
  rows: readonly PortalLabResult[],
  lang: PortalLang,
): PortalLabAnalyteSeries[] {
  const byKey = new Map<string, {
    analyteName: string;
    categoryLabel: string;
    categoryRank: number;
    unit: string;
    points: PortalLabChartPoint[];
  }>();
  const fallbackLabel = uncategorizedPanelLabel(lang);

  for (const row of rows) {
    const value = parseNumericLabValue(row);
    if (value === null) continue;
    const unit = (row.unit ?? "").trim();
    const key = analyteSeriesKey(row.analyte_name, unit);
    const bounds = parseLabReferenceRange(row);
    const categoryLabel = row.panel?.trim() || fallbackLabel;
    const categoryRank = labCategoryRank(row.panel);

    let bucket = byKey.get(key);
    if (!bucket) {
      bucket = {
        analyteName: row.analyte_name.trim(),
        categoryLabel,
        categoryRank,
        unit,
        points: [],
      };
      byKey.set(key, bucket);
    }

    bucket.points.push({
      id: row.id,
      xKey: `${row.measured_at}__${row.id}`,
      measuredAt: row.measured_at,
      dateLabel: formatLabDate(row.measured_at),
      shortDateLabel: formatLabShortDate(row.measured_at),
      value,
      displayValue: `${row.result_text}${unit ? ` ${unit}` : ""}`,
      unit,
      referenceText: row.reference_text?.trim() ?? "",
      referenceLow: bounds.low,
      referenceHigh: bounds.high,
      abnormalFlag: row.abnormal_flag,
      laboratoryName: row.laboratory_name?.trim() ?? "",
    });
  }

  return [...byKey.entries()]
    .map(([key, bucket]) => {
      const sortedPoints = [...bucket.points].sort(
        (a, b) => (Date.parse(a.measuredAt) || 0) - (Date.parse(b.measuredAt) || 0),
      );
      const latestPoint = sortedPoints[sortedPoints.length - 1];
      // Use the latest measurement that carries numeric reference bounds.
      const latestWithRef = [...sortedPoints]
        .reverse()
        .find((pt) => pt.referenceLow !== null || pt.referenceHigh !== null);

      return {
        key,
        analyteName: bucket.analyteName,
        categoryLabel: bucket.categoryLabel,
        categoryRank: bucket.categoryRank,
        unit: bucket.unit,
        referenceText: latestWithRef?.referenceText || latestPoint.referenceText,
        referenceLow: latestWithRef?.referenceLow ?? null,
        referenceHigh: latestWithRef?.referenceHigh ?? null,
        latestPoint,
        points: sortedPoints,
      };
    })
    .sort((a, b) => {
      if (a.categoryRank !== b.categoryRank) return a.categoryRank - b.categoryRank;
      const catCmp = a.categoryLabel.localeCompare(b.categoryLabel, undefined, { sensitivity: "base" });
      if (catCmp !== 0) return catCmp;
      return a.analyteName.localeCompare(b.analyteName, undefined, { sensitivity: "base" });
    });
}

export type LabYAxisGeometry = {
  domainMin: number;
  domainMax: number;
  refBandLow: number | null;
  refBandHigh: number | null;
};

/**
 * Computes Y-axis domain and shaded green reference band `[refBandLow, refBandHigh]`
 * so both measured values and reference thresholds remain clearly visible.
 */
export function computeLabYAxisGeometry(series: Pick<PortalLabAnalyteSeries, "points" | "referenceLow" | "referenceHigh">): LabYAxisGeometry {
  const candidates: number[] = series.points.map((pt) => pt.value);
  if (series.referenceLow !== null) candidates.push(series.referenceLow);
  if (series.referenceHigh !== null) candidates.push(series.referenceHigh);

  const rawMin = Math.min(...candidates);
  const rawMax = Math.max(...candidates);
  const span = rawMax - rawMin;
  const pad = span > 0 ? span * 0.2 : Math.max(Math.abs(rawMax) * 0.2, 1);

  let rawDomainMin = rawMin - pad;
  if (rawMin >= 0 && rawDomainMin < 0) {
    rawDomainMin = 0;
  }
  const domainMin = Number(rawDomainMin.toPrecision(4));
  const domainMax = Number((rawMax + pad).toPrecision(4));

  let refBandLow: number | null = null;
  let refBandHigh: number | null = null;
  if (series.referenceLow !== null && series.referenceHigh !== null) {
    refBandLow = series.referenceLow;
    refBandHigh = series.referenceHigh;
  } else if (series.referenceHigh !== null) {
    // Upper-only reference (e.g. "< 5,7"): green band from axis floor to upper threshold.
    refBandLow = domainMin;
    refBandHigh = series.referenceHigh;
  } else if (series.referenceLow !== null) {
    // Lower-only reference (e.g. "> 90"): green band from lower threshold to axis ceiling.
    refBandLow = series.referenceLow;
    refBandHigh = domainMax;
  }

  return {
    domainMin,
    domainMax,
    refBandLow,
    refBandHigh,
  };
}

export type PortalLabMatrixRow = {
  key: string;
  analyteName: string;
  unit: string | null;
  referenceText: string | null;
  /** The newest result of the analyte: its chart button and reference come from it. */
  latest: PortalLabResult;
  /** One result per day column (the newest of that day), keyed by the column's label. */
  cells: Map<string, PortalLabResult>;
};

export type PortalLabMatrix = {
  /** Day columns, newest first. */
  dates: string[];
  rows: PortalLabMatrixRow[];
};

/** One row per analyte and one column per day, so a value reads against its earlier ones. */
export function buildLabMatrix(results: PortalLabResult[]): PortalLabMatrix {
  const newestOfDate = new Map<string, string>();
  const rows = new Map<string, PortalLabMatrixRow>();
  for (const item of results) {
    const date = formatLabDate(item.measured_at);
    if ((newestOfDate.get(date) ?? "") < item.measured_at) newestOfDate.set(date, item.measured_at);
    const key = analyteSeriesKey(item.analyte_name, item.unit);
    let row = rows.get(key);
    if (!row) {
      row = { key, analyteName: item.analyte_name, unit: item.unit?.trim() || null, referenceText: null, latest: item, cells: new Map() };
      rows.set(key, row);
    }
    if (item.measured_at > row.latest.measured_at) row.latest = item;
    const shown = row.cells.get(date);
    if (!shown || item.measured_at > shown.measured_at) row.cells.set(date, item);
  }
  for (const row of rows.values()) {
    row.referenceText = row.latest.reference_text?.trim()
      || [...row.cells.values()].map((item) => item.reference_text?.trim()).find(Boolean)
      || null;
  }
  const dates = [...newestOfDate.entries()].sort((a, b) => (a[1] < b[1] ? 1 : -1)).map(([date]) => date);
  return { dates, rows: [...rows.values()] };
}
