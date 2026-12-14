import { readUserPreference, writeUserPreference } from "@/lib/secure-persist";

import type { ColumnDef, DensityLevel, FilterPredicate, SortStack } from "./types";

export type StoredTablePreferences = {
  lang?: string;
  density?: DensityLevel;
  filters?: FilterPredicate[];
  frozen?: string[];
  hidden?: string[];
  shown?: string[];
  sort?: SortStack;
};

export const TABLE_PREFERENCES_VERSION = 1;

const UUID_PATTERN = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const DENSITIES: readonly DensityLevel[] = ["comfortable", "compact", "condensed"];

export function tablePreferenceScope(
  storageKey: string | undefined,
  columnIds: readonly string[],
  pathname: string,
): string {
  if (storageKey) return `table:${storageKey.replace(UUID_PATTERN, ":id")}`;
  const route = pathname
    .split("/")
    .map((segment) => (/\d/.test(segment) ? ":id" : segment))
    .join("/");
  return `table:${route}#${columnIds.slice(0, 3).join(",")}`;
}

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item) => typeof item === "string");
}

function isFilterPredicate(value: unknown): value is FilterPredicate {
  if (!value || typeof value !== "object") return false;
  const predicate = value as Record<string, unknown>;
  return (
    typeof predicate.id === "string" &&
    typeof predicate.field === "string" &&
    typeof predicate.operator === "string" &&
    "value" in predicate
  );
}

function isSortStack(value: unknown): value is SortStack {
  return (
    Array.isArray(value) &&
    value.every(
      (key) =>
        Boolean(key) &&
        typeof key === "object" &&
        typeof (key as Record<string, unknown>).field === "string" &&
        ((key as Record<string, unknown>).dir === "asc" ||
          (key as Record<string, unknown>).dir === "desc"),
    )
  );
}

export function isStoredTablePreferences(value: unknown): value is StoredTablePreferences {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const stored = value as Record<string, unknown>;
  return (
    (stored.lang === undefined || typeof stored.lang === "string") &&
    (stored.density === undefined || DENSITIES.includes(stored.density as DensityLevel)) &&
    (stored.filters === undefined ||
      (Array.isArray(stored.filters) && stored.filters.every(isFilterPredicate))) &&
    (stored.frozen === undefined || isStringArray(stored.frozen)) &&
    (stored.hidden === undefined || isStringArray(stored.hidden)) &&
    (stored.shown === undefined || isStringArray(stored.shown)) &&
    (stored.sort === undefined || isSortStack(stored.sort))
  );
}

export function readTablePreferences(scope: string): StoredTablePreferences | null {
  return readUserPreference(scope, TABLE_PREFERENCES_VERSION, isStoredTablePreferences);
}

export function writeTablePreferences(scope: string, preferences: StoredTablePreferences) {
  const { lang, ...view } = preferences;
  const empty = Object.values(view).every(
    (value) => value === undefined || (Array.isArray(value) && value.length === 0),
  );
  writeUserPreference(scope, TABLE_PREFERENCES_VERSION, empty ? null : { lang, ...view });
}

const EMPTY_VALUE_OPERATORS = new Set(["is_empty", "is_not_empty"]);

export function isPersistableFilter<T>(
  predicate: FilterPredicate,
  column: ColumnDef<T> | undefined,
): boolean {
  if (!column) return true;
  if (EMPTY_VALUE_OPERATORS.has(predicate.operator)) return true;
  switch (column.filterType) {
    case "date":
    case "number":
    case "boolean":
      return true;
    case "enum":
    case "multi_enum":
    case "tag_array":
      return Array.isArray(column.filterOptions);
    default:
      return false;
  }
}

export function sameStringList(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((value, index) => value === b[index]);
}

export function sameSortStack(a: SortStack, b: SortStack): boolean {
  return (
    a.length === b.length &&
    a.every((key, index) => key.field === b[index]?.field && key.dir === b[index]?.dir)
  );
}
