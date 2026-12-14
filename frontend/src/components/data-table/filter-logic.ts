import { appDateKey } from "@/lib/app-time-zone";

import type { FilterPredicate, FilterValue } from "./types";

type FieldAccessor<T> = (row: T) => unknown;

export type FilterContext<T> = {
  accessors: Record<string, FieldAccessor<T>>;
  now?: Date;
};

const MAX_DATE_MS = 8_640_000_000_000_000;
const MS_PER_DAY = 24 * 60 * 60 * 1000;
const WHITESPACE_RE = /\s+/g;
const DATE_OPERAND = /^\d{4}-\d{2}-\d{2}$/;
const NUMBER_OPERAND = /^-?\d+(?:[.,]\d+)?$/;
const GERMAN_GROUPED_NUMBER = /^-?\d{1,3}(?:\.\d{3})+(?:,\d+)?$/;

function toLower(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value.toLowerCase();
  if (Array.isArray(value)) return value.map(toLower).join(" ");
  return String(value).toLowerCase();
}

function normalizeComparable(value: unknown): string {
  return String(value ?? "")
    .trim()
    .replace(WHITESPACE_RE, " ")
    .toLocaleLowerCase();
}

function isEmpty(value: unknown): boolean {
  if (value == null) return true;
  if (typeof value === "string") return value.trim() === "";
  if (Array.isArray(value)) return value.length === 0;
  return false;
}

function validInstant(ms: number): number | null {
  return Number.isFinite(ms) && Math.abs(Math.trunc(ms)) <= MAX_DATE_MS ? ms : null;
}

function parseDate(raw: unknown): number | null {
  if (raw == null) return null;
  if (raw instanceof Date) return validInstant(raw.getTime());
  if (typeof raw === "number") return validInstant(raw);
  if (typeof raw === "string" && raw.trim() !== "") return validInstant(Date.parse(raw));
  return null;
}

export function parseNumberOperand(raw: string): number | null {
  const trimmed = raw.replace(/\s/g, "").replace("€", "");
  if (GERMAN_GROUPED_NUMBER.test(trimmed)) {
    return Number(trimmed.replace(/\./g, "").replace(",", "."));
  }
  return NUMBER_OPERAND.test(trimmed) ? Number(trimmed.replace(",", ".")) : null;
}

function compareByDay(fieldValue: unknown, operand: string): number | null {
  const ms = parseDate(fieldValue);
  if (ms == null) return null;
  const day =
    typeof fieldValue === "string" && DATE_OPERAND.test(fieldValue.trim())
      ? fieldValue.trim()
      : appDateKey(ms);
  return day < operand ? -1 : day > operand ? 1 : 0;
}

type PreparedBound = {
  raw: string;
  num: number | null;
  isDay: boolean;
  dateMs: number | null;
};

function prepareBound(operand: unknown): PreparedBound | null {
  if (
    typeof operand !== "string" &&
    typeof operand !== "number" &&
    !(operand instanceof Date)
  ) {
    return null;
  }
  const num = typeof operand === "string" ? parseNumberOperand(operand) : null;
  const isDay = typeof operand === "string" && DATE_OPERAND.test(operand);
  const dateMs = parseDate(operand);
  if (num == null && dateMs == null) return null;
  return {
    raw: typeof operand === "string" ? operand : "",
    num,
    isDay,
    dateMs,
  };
}

function isBoundUsableFor(fieldValue: unknown, bound: PreparedBound): boolean {
  return (typeof fieldValue === "number" && bound.num != null) || bound.dateMs != null;
}

function compareWithBound(fieldValue: unknown, bound: PreparedBound): number | null {
  if (typeof fieldValue === "number" && bound.num != null) {
    return Math.sign(fieldValue - bound.num);
  }
  if (bound.isDay) return compareByDay(fieldValue, bound.raw);
  if (bound.dateMs == null) return null;
  const fieldMs = parseDate(fieldValue);
  if (fieldMs == null) return null;
  return Math.sign(fieldMs - bound.dateMs);
}

function asStringArray(value: FilterValue): string[] {
  if (Array.isArray(value)) return value.filter((v): v is string => typeof v === "string");
  if (typeof value === "string") return [value];
  return [];
}

function fieldAsArray(value: unknown): string[] {
  if (value == null) return [];
  if (Array.isArray(value)) return value.filter((v): v is string => typeof v === "string");
  if (typeof value === "string") return [value];
  return [String(value)];
}

function normalizedSet(value: FilterValue): Set<string> {
  const items = asStringArray(value);
  const set = new Set<string>();
  for (let i = 0; i < items.length; i += 1) {
    set.add(normalizeComparable(items[i]));
  }
  return set;
}

function compilePredicate<T>(
  predicate: FilterPredicate,
  ctx: FilterContext<T>,
  nowMs: number,
): ((row: T) => boolean) | null {
  const accessor = ctx.accessors[predicate.field];
  if (!accessor) return null;
  const { operator, value: operand } = predicate;

  switch (operator) {
    case "is_empty":
      return (row) => isEmpty(accessor(row));
    case "is_not_empty":
      return (row) => !isEmpty(accessor(row));

    case "contains": {
      if (typeof operand !== "string" || operand === "") return null;
      const needle = operand.toLowerCase();
      return (row) => toLower(accessor(row)).includes(needle);
    }
    case "does_not_contain": {
      if (typeof operand !== "string" || operand === "") return null;
      const needle = operand.toLowerCase();
      return (row) => !toLower(accessor(row)).includes(needle);
    }

    case "is":
    case "equals": {
      if (operand === "") return null;
      if (operand == null) return () => false;
      if (typeof operand === "boolean") {
        return (row) => {
          const fieldValue = accessor(row);
          if (isEmpty(fieldValue)) return false;
          return Boolean(fieldValue) === operand;
        };
      }
      const parsedNum = typeof operand === "string" ? parseNumberOperand(operand) : null;
      const trimmedOperand = typeof operand === "string" ? operand.trim() : "";
      const isDateDay = trimmedOperand !== "" && DATE_OPERAND.test(trimmedOperand);
      const normOperand = normalizeComparable(operand);
      return (row) => {
        const fieldValue = accessor(row);
        if (isEmpty(fieldValue)) return false;
        if (parsedNum != null && typeof fieldValue === "number") {
          return Math.abs(fieldValue - parsedNum) < 0.005;
        }
        if (isDateDay) {
          const order = compareByDay(fieldValue, trimmedOperand);
          if (order != null) return order === 0;
        }
        return normalizeComparable(fieldValue) === normOperand;
      };
    }
    case "is_not": {
      if (operand === "" || operand == null) return null;
      if (typeof operand === "boolean") {
        return (row) => Boolean(accessor(row)) !== operand;
      }
      const normOperand = normalizeComparable(operand);
      return (row) => normalizeComparable(accessor(row)) !== normOperand;
    }

    case "is_any_of": {
      const allowed = normalizedSet(operand);
      if (allowed.size === 0) return null;
      return (row) => {
        const fieldValue = accessor(row);
        if (isEmpty(fieldValue)) return false;
        return allowed.has(normalizeComparable(fieldValue));
      };
    }
    case "is_none_of": {
      const blocked = normalizedSet(operand);
      if (blocked.size === 0) return null;
      return (row) => {
        const fieldValue = accessor(row);
        if (isEmpty(fieldValue)) return true;
        return !blocked.has(normalizeComparable(fieldValue));
      };
    }

    case "has_any": {
      const target = normalizedSet(operand);
      if (target.size === 0) return null;
      return (row) => {
        const arr = fieldAsArray(accessor(row));
        for (let i = 0; i < arr.length; i += 1) {
          if (target.has(normalizeComparable(arr[i]))) return true;
        }
        return false;
      };
    }
    case "has_all": {
      const required = Array.from(normalizedSet(operand));
      if (required.length === 0) return null;
      return (row) => {
        const arr = fieldAsArray(accessor(row));
        const fieldSet = new Set<string>();
        for (let i = 0; i < arr.length; i += 1) {
          fieldSet.add(normalizeComparable(arr[i]));
        }
        for (let i = 0; i < required.length; i += 1) {
          if (!fieldSet.has(required[i])) return false;
        }
        return true;
      };
    }
    case "has_none": {
      const blocked = normalizedSet(operand);
      if (blocked.size === 0) return null;
      return (row) => {
        const arr = fieldAsArray(accessor(row));
        for (let i = 0; i < arr.length; i += 1) {
          if (blocked.has(normalizeComparable(arr[i]))) return false;
        }
        return true;
      };
    }

    case "before": {
      const bound = prepareBound(operand);
      if (!bound) return null;
      return (row) => {
        const fieldValue = accessor(row);
        if (!isBoundUsableFor(fieldValue, bound)) return true;
        const order = compareWithBound(fieldValue, bound);
        return order != null && order < 0;
      };
    }
    case "after": {
      const bound = prepareBound(operand);
      if (!bound) return null;
      return (row) => {
        const fieldValue = accessor(row);
        if (!isBoundUsableFor(fieldValue, bound)) return true;
        const order = compareWithBound(fieldValue, bound);
        return order != null && order > 0;
      };
    }
    case "between": {
      const range = (operand ?? {}) as { from?: string; to?: string };
      const fromBound = range.from ? prepareBound(range.from) : null;
      const toBound = range.to ? prepareBound(range.to) : null;
      if (!fromBound && !toBound) return null;
      return (row) => {
        const fieldValue = accessor(row);
        const useFrom = fromBound != null && isBoundUsableFor(fieldValue, fromBound);
        const useTo = toBound != null && isBoundUsableFor(fieldValue, toBound);
        if (!useFrom && !useTo) return true;
        if (parseDate(fieldValue) == null) return false;
        if (useFrom && (compareWithBound(fieldValue, fromBound) ?? -1) < 0) return false;
        if (useTo && (compareWithBound(fieldValue, toBound) ?? 1) > 0) return false;
        return true;
      };
    }
    case "last_n_days": {
      const days =
        typeof operand === "object" && operand && "days" in operand
          ? Number((operand as { days: number }).days)
          : Number(operand);
      const validDays = Number.isFinite(days) && days > 0;
      const cutoff = validDays ? nowMs - days * MS_PER_DAY : 0;
      return (row) => {
        const fieldMs = parseDate(accessor(row));
        if (fieldMs == null) return false;
        if (!validDays) return true;
        return fieldMs >= cutoff && fieldMs <= nowMs;
      };
    }

    default:
      return null;
  }
}

export function evaluatePredicate<T>(
  row: T,
  predicate: FilterPredicate,
  ctx: FilterContext<T>,
): boolean {
  const matcher = compilePredicate(predicate, ctx, (ctx.now ?? new Date()).getTime());
  return matcher ? matcher(row) : true;
}

export function applyFilters<T>(
  rows: readonly T[],
  predicates: readonly FilterPredicate[],
  ctx: FilterContext<T>,
): T[] {
  if (predicates.length === 0) return rows.slice();
  const nowMs = (ctx.now ?? new Date()).getTime();
  const matchers: Array<(row: T) => boolean> = [];
  for (let i = 0; i < predicates.length; i += 1) {
    const matcher = compilePredicate(predicates[i], ctx, nowMs);
    if (matcher) matchers.push(matcher);
  }
  if (matchers.length === 0) return rows.slice();

  const out: T[] = [];
  const matcherCount = matchers.length;
  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i];
    let passes = true;
    for (let j = 0; j < matcherCount; j += 1) {
      if (!matchers[j](row)) {
        passes = false;
        break;
      }
    }
    if (passes) out.push(row);
  }
  return out;
}
