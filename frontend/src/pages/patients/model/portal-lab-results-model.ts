import { appDateKeyOf } from "@/lib/app-time-zone";
import type { PortalLang } from "@/lib/portal-i18n";

import { labCategoryOf, labLooseKey, labUnitKey, type LabCategoryDecisions } from "./lab-categories";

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
  /** Ours and already in the reader's language; otherwise the document's heading. */
  own: boolean;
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
  decisions?: LabCategoryDecisions,
): LabCategoryGroup[] {
  const map = new Map<string, LabCategoryGroup>();
  const fallbackLabel = uncategorizedPanelLabel(lang);

  for (const row of rows) {
    const category = labCategoryOf(row, lang, decisions);
    const key = category.key || "__uncategorized__";
    const label = category.label ?? fallbackLabel;
    const { own, rank } = category;

    let group = map.get(key);
    if (!group) {
      group = {
        key,
        label,
        own,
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
  decisions?: LabCategoryDecisions,
): PortalLabResult[] {
  const copy = [...rows];
  const categories = new Map(rows.map((row) => [row, labCategoryOf(row, "de", decisions)]));
  const rankOf = (row: PortalLabResult) => categories.get(row)?.rank ?? 0;
  if (mode === "date") {
    return copy.sort((a, b) => {
      const cmp = compareMeasuredAtDesc(a, b);
      if (cmp !== 0) return cmp;
      return rankOf(a) - rankOf(b);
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
    const rankDiff = rankOf(a) - rankOf(b);
    if (rankDiff !== 0) return rankDiff;
    const panelCmp = (categories.get(a)?.key ?? "").localeCompare(categories.get(b)?.key ?? "");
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
  return `${labLooseKey(analyteName) || analyteName.trim().toLocaleLowerCase()}::${labUnitKey(unit)}`;
}

/**
 * Builds chronological X/Y chart series (X = time oldest -> newest, Y = measured
 * numeric level with reference range) for all numeric analytes, ordered by the
 * canonical clinical category order.
 */
export function buildLabAnalyteSeries(
  rows: readonly PortalLabResult[],
  lang: PortalLang,
  decisions?: LabCategoryDecisions,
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
    const category = labCategoryOf(row, lang, decisions);
    const categoryLabel = category.label ?? fallbackLabel;
    const categoryRank = category.rank;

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
