import { appDateKey } from "@/lib/app-time-zone";

import type { FilterPredicate, FilterValue } from "./types";

type FieldAccessor<T> = (row: T) => unknown;

export type FilterContext<T> = {
  accessors: Record<string, FieldAccessor<T>>;
  now?: Date;
};

function toLower(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value.toLowerCase();
  if (Array.isArray(value)) return value.map(toLower).join(" ");
  return String(value).toLowerCase();
}

function normalizeComparable(value: unknown): string {
  return String(value ?? "")
    .trim()
    .replace(/\s+/g, " ")
    .toLocaleLowerCase();
}

function isEmpty(value: unknown): boolean {
  if (value == null) return true;
  if (typeof value === "string") return value.trim() === "";
  if (Array.isArray(value)) return value.length === 0;
  return false;
}

function parseDate(raw: unknown): number | null {
  if (raw == null) return null;
  if (raw instanceof Date) return validInstant(raw.getTime());
  if (typeof raw === "number") return validInstant(raw);
  if (typeof raw === "string" && raw.trim() !== "") return validInstant(Date.parse(raw));
  return null;
}

function validInstant(ms: number): number | null {
  return Number.isFinite(new Date(ms).getTime()) ? ms : null;
}

const DATE_OPERAND = /^\d{4}-\d{2}-\d{2}$/;
const NUMBER_OPERAND = /^-?\d+(?:[.,]\d+)?$/;
const GERMAN_GROUPED_NUMBER = /^-?\d{1,3}(?:\.\d{3})+(?:,\d+)?$/;

export function parseNumberOperand(raw: string): number | null {
  const trimmed = raw.replace(/\s/g, "").replace("€", "");
  if (GERMAN_GROUPED_NUMBER.test(trimmed)) {
    return Number(trimmed.replace(/\./g, "").replace(",", "."));
  }
  return NUMBER_OPERAND.test(trimmed) ? Number(trimmed.replace(",", ".")) : null;
}

function numericOperand(fieldValue: unknown, operand: unknown): number | null {
  if (typeof fieldValue !== "number" || typeof operand !== "string") return null;
  return parseNumberOperand(operand);
}

function isUsableOperand(fieldValue: unknown, operand: unknown): boolean {
  return numericOperand(fieldValue, operand) != null || parseDate(operand) != null;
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

function compareDates(fieldValue: unknown, operand: string): number | null {
  const number = numericOperand(fieldValue, operand);
  if (number != null) return Math.sign((fieldValue as number) - number);
  if (DATE_OPERAND.test(operand)) return compareByDay(fieldValue, operand);
  const operandMs = parseDate(operand);
  const fieldMs = parseDate(fieldValue);
  if (fieldMs == null || operandMs == null) return null;
  return Math.sign(fieldMs - operandMs);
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

export function evaluatePredicate<T>(
  row: T,
  predicate: FilterPredicate,
  ctx: FilterContext<T>,
): boolean {
  const accessor = ctx.accessors[predicate.field];
  if (!accessor) return true;
  const fieldValue = accessor(row);
  const { operator, value: operand } = predicate;

  switch (operator) {
    case "is_empty":
      return isEmpty(fieldValue);
    case "is_not_empty":
      return !isEmpty(fieldValue);

    case "contains": {
      if (typeof operand !== "string" || operand === "") return true;
      return toLower(fieldValue).includes(operand.toLowerCase());
    }
    case "does_not_contain": {
      if (typeof operand !== "string" || operand === "") return true;
      return !toLower(fieldValue).includes(operand.toLowerCase());
    }

    case "is":
    case "equals": {
      if (operand === "") return true;
      if (isEmpty(fieldValue)) return false;
      if (operand == null) return false;
      if (typeof operand === "boolean") return Boolean(fieldValue) === operand;
      const amount = numericOperand(fieldValue, operand);
      if (amount != null) return Math.abs((fieldValue as number) - amount) < 0.005;
      if (typeof operand === "string" && DATE_OPERAND.test(operand.trim())) {
        const order = compareByDay(fieldValue, operand.trim());
        if (order != null) return order === 0;
      }
      return normalizeComparable(fieldValue) === normalizeComparable(operand);
    }
    case "is_not": {
      if (operand === "") return true;
      if (operand == null) return true;
      if (typeof operand === "boolean") return Boolean(fieldValue) !== operand;
      return normalizeComparable(fieldValue) !== normalizeComparable(operand);
    }

    case "is_any_of": {
      const list = asStringArray(operand).map(normalizeComparable);
      if (list.length === 0) return true;
      if (isEmpty(fieldValue)) return false;
      return list.includes(normalizeComparable(fieldValue));
    }
    case "is_none_of": {
      const list = asStringArray(operand).map(normalizeComparable);
      if (list.length === 0) return true;
      if (isEmpty(fieldValue)) return true;
      return !list.includes(normalizeComparable(fieldValue));
    }

    case "has_any": {
      const list = new Set(asStringArray(operand).map(normalizeComparable));
      if (list.size === 0) return true;
      const arr = fieldAsArray(fieldValue).map(normalizeComparable);
      return arr.some((v) => list.has(v));
    }
    case "has_all": {
      const list = asStringArray(operand).map(normalizeComparable);
      if (list.length === 0) return true;
      const fieldSet = new Set(fieldAsArray(fieldValue).map(normalizeComparable));
      return list.every((v) => fieldSet.has(v));
    }
    case "has_none": {
      const list = new Set(asStringArray(operand).map(normalizeComparable));
      if (list.size === 0) return true;
      const arr = fieldAsArray(fieldValue).map(normalizeComparable);
      return arr.every((v) => !list.has(v));
    }

    case "before": {
      if (!isUsableOperand(fieldValue, operand)) return true;
      const order = compareDates(fieldValue, operand as string);
      return order != null && order < 0;
    }
    case "after": {
      if (!isUsableOperand(fieldValue, operand)) return true;
      const order = compareDates(fieldValue, operand as string);
      return order != null && order > 0;
    }
    case "between": {
      const range = (operand ?? {}) as { from?: string; to?: string };
      const from = range.from && isUsableOperand(fieldValue, range.from) ? range.from : null;
      const to = range.to && isUsableOperand(fieldValue, range.to) ? range.to : null;
      if (from == null && to == null) return true;
      if (parseDate(fieldValue) == null) return false;
      if (from != null && (compareDates(fieldValue, from) ?? -1) < 0) return false;
      if (to != null && (compareDates(fieldValue, to) ?? 1) > 0) return false;
      return true;
    }
    case "last_n_days": {
      const fieldMs = parseDate(fieldValue);
      if (fieldMs == null) return false;
      const days = typeof operand === "object" && operand && "days" in operand
        ? Number((operand as { days: number }).days)
        : Number(operand);
      if (!Number.isFinite(days) || days <= 0) return true;
      const now = (ctx.now ?? new Date()).getTime();
      const cutoff = now - days * 24 * 60 * 60 * 1000;
      return fieldMs >= cutoff && fieldMs <= now;
    }

    default:
      return true;
  }
}

export function applyFilters<T>(
  rows: readonly T[],
  predicates: readonly FilterPredicate[],
  ctx: FilterContext<T>,
): T[] {
  if (predicates.length === 0) return rows.slice();
  return rows.filter((row) =>
    predicates.every((predicate) => evaluatePredicate(row, predicate, ctx)),
  );
}
