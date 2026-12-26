import { appDateKeyOf } from "@/lib/app-time-zone";

import type { PatientLabResult } from "../model/detail-resource-types";
import { labUnitKey } from "../model/lab-categories";
import { labCanonicalName, type LabAliases } from "../model/lab-names";
import type { ClinicalDocumentImportCandidate } from "./clinical-document-import";

/**
 * How a value found in a document relates to what the patient already has.
 * Clinics hand out sheets that repeat earlier ones and add a little:
 * - `known`: the same analyte, day and value is stored, or stands earlier in this document;
 * - `different`: that analyte has another value on that day;
 * - `new`: neither.
 */
export type LabImportMatch = { status: "new" | "known" } | { status: "different"; stored: string };

type Value = { text: string; number: number | null; comparator: string; unit: string };

const clean = (value: unknown) => (typeof value === "string" ? value.trim().replace(/\s+/g, " ").toLocaleLowerCase() : "");
const cleanUnit = (value: unknown) => labUnitKey(typeof value === "string" ? value : "");

function valueOf(source: Record<string, unknown> | PatientLabResult): Value {
  const number = source.numeric_result;
  const comparator = clean(source.comparator);
  return {
    text: clean(source.result_text).replace(/,/g, "."),
    number: typeof number === "number" && Number.isFinite(number) ? number : null,
    comparator: comparator === "=" ? "" : comparator,
    unit: cleanUnit(source.unit),
  };
}

/** A sheet that leaves the unit out still names the same measurement; % and Tsd./µl are two. */
const comparable = (a: Value, b: Value) => !a.unit || !b.unit || a.unit === b.unit;

function same(a: Value, b: Value) {
  if (a.number !== null && b.number !== null) return a.number === b.number && a.comparator === b.comparator;
  return a.text === b.text;
}

export function matchLabCandidates(
  candidates: readonly ClinicalDocumentImportCandidate[],
  stored: readonly PatientLabResult[],
  /** Results of these imports are being replaced or are this very document's. */
  ignoredImports: readonly (string | null | undefined)[] = [],
  aliases: LabAliases = new Map(),
): Map<string, LabImportMatch> {
  const known = new Map<string, { value: Value; label: string }[]>();
  const keep = (key: string, value: Value, label: string) => {
    const entries = known.get(key);
    if (entries) entries.push({ value, label });
    else known.set(key, [{ value, label }]);
  };
  const label = (result: unknown, unit: unknown) => [result, unit].filter((part) => typeof part === "string" && part.trim()).join(" ");
  for (const result of stored) {
    if (result.source_import_id && ignoredImports.includes(result.source_import_id)) continue;
    keep(`${clean(labCanonicalName(result.analyte_name, aliases))}|${appDateKeyOf(result.measured_at)}`, valueOf(result), label(result.result_text, result.unit));
  }
  const matches = new Map<string, LabImportMatch>();
  for (const candidate of candidates) {
    if (candidate.target !== "lab_result") continue;
    const { normalized } = candidate;
    const day = typeof normalized.measured_on === "string" ? normalized.measured_on.slice(0, 10) : "";
    const name = clean(typeof normalized.analyte_name === "string" ? labCanonicalName(normalized.analyte_name, aliases) : "");
    if (!day || !name) {
      matches.set(candidate.id, { status: "new" });
      continue;
    }
    const key = `${name}|${day}`;
    const value = valueOf(normalized);
    const entries = (known.get(key) ?? []).filter((entry) => comparable(entry.value, value));
    if (entries.some((entry) => same(entry.value, value))) {
      matches.set(candidate.id, { status: "known" });
    } else {
      matches.set(candidate.id, entries.length ? { status: "different", stored: entries.map((entry) => entry.label).join("; ") } : { status: "new" });
      keep(key, value, label(normalized.result_text, normalized.unit));
    }
  }
  return matches;
}
