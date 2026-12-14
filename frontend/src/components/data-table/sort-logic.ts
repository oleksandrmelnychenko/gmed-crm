import type { SortDir, SortKey, SortStack } from "./types";

type FieldAccessor<T> = (row: T) => unknown;

export type SortContext<T> = {
  accessors: Record<string, FieldAccessor<T>>;
  locale?: string;
};

const DEFAULT_LOCALE = undefined;
const COLLATOR_CACHE = new Map<string, Intl.Collator>();

export const MAX_SORT_STACK = 3;

function getCollator(locale?: string): Intl.Collator {
  const key = locale ?? "__default__";
  let collator = COLLATOR_CACHE.get(key);
  if (!collator) {
    collator = new Intl.Collator(locale ?? DEFAULT_LOCALE, {
      numeric: true,
      sensitivity: "base",
    });
    COLLATOR_CACHE.set(key, collator);
  }
  return collator;
}

function isNullish(v: unknown): v is null | undefined {
  return v == null;
}

function compareNonNullValues(a: unknown, b: unknown, collator: Intl.Collator): number {
  if (typeof a === "number" && typeof b === "number") {
    if (a < b) return -1;
    if (a > b) return 1;
    return 0;
  }
  if (typeof a === "boolean" || typeof b === "boolean") {
    return Number(Boolean(a)) - Number(Boolean(b));
  }
  if (a instanceof Date || b instanceof Date) {
    const am = a instanceof Date ? a.getTime() : Date.parse(String(a));
    const bm = b instanceof Date ? b.getTime() : Date.parse(String(b));
    if (Number.isFinite(am) && Number.isFinite(bm)) return am - bm;
  }
  return collator.compare(String(a), String(b));
}

function compareNullableValues(
  aval: unknown,
  bval: unknown,
  dir: SortDir,
  collator: Intl.Collator,
): number {
  const aNull = isNullish(aval);
  const bNull = isNullish(bval);
  if (aNull && bNull) return 0;
  if (aNull) return 1;
  if (bNull) return -1;
  const cmp = compareNonNullValues(aval, bval, collator);
  if (cmp === 0) return 0;
  return dir === "desc" ? -cmp : cmp;
}

export function compareRows<T>(
  a: T,
  b: T,
  stack: readonly SortKey[],
  ctx: SortContext<T>,
): number {
  const collator = getCollator(ctx.locale);
  for (let i = 0; i < stack.length; i += 1) {
    const { field, dir } = stack[i];
    const accessor = ctx.accessors[field];
    if (!accessor) continue;
    const cmp = compareNullableValues(accessor(a), accessor(b), dir, collator);
    if (cmp !== 0) return cmp;
  }
  return 0;
}

export function applySort<T>(
  rows: readonly T[],
  stack: readonly SortKey[],
  ctx: SortContext<T>,
): T[] {
  if (stack.length === 0 || rows.length <= 1) return rows.slice();
  const activeKeys: Array<{ accessor: FieldAccessor<T>; dir: SortDir }> = [];
  for (let i = 0; i < stack.length; i += 1) {
    const entry = stack[i];
    const accessor: FieldAccessor<T> | undefined = ctx.accessors[entry.field];
    if (typeof accessor === "function") {
      activeKeys.push({ accessor, dir: entry.dir });
    }
  }
  if (activeKeys.length === 0) return rows.slice();

  const collator = getCollator(ctx.locale);

  if (activeKeys.length === 1) {
    const { accessor, dir } = activeKeys[0];
    const decorated = new Array<{ row: T; value: unknown }>(rows.length);
    for (let i = 0; i < rows.length; i += 1) {
      const row = rows[i];
      decorated[i] = { row, value: accessor(row) };
    }
    decorated.sort((a, b) => compareNullableValues(a.value, b.value, dir, collator));
    const sorted = new Array<T>(decorated.length);
    for (let i = 0; i < decorated.length; i += 1) {
      sorted[i] = decorated[i].row;
    }
    return sorted;
  }

  const keyCount = activeKeys.length;
  const decorated = new Array<{ row: T; values: unknown[] }>(rows.length);
  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i];
    const values = new Array<unknown>(keyCount);
    for (let k = 0; k < keyCount; k += 1) {
      values[k] = activeKeys[k].accessor(row);
    }
    decorated[i] = { row, values };
  }
  decorated.sort((a, b) => {
    for (let k = 0; k < keyCount; k += 1) {
      const cmp = compareNullableValues(a.values[k], b.values[k], activeKeys[k].dir, collator);
      if (cmp !== 0) return cmp;
    }
    return 0;
  });
  const sorted = new Array<T>(decorated.length);
  for (let i = 0; i < decorated.length; i += 1) {
    sorted[i] = decorated[i].row;
  }
  return sorted;
}

export function toggleSort(stack: SortStack, field: string, opts?: { multi?: boolean }): SortStack {
  const existingIdx = stack.findIndex((s) => s.field === field);

  if (!opts?.multi) {
    if (existingIdx === -1) return [{ field, dir: "asc" }];
    const existing = stack[existingIdx];
    if (existing.dir === "asc") return [{ field, dir: "desc" }];
    return [];
  }

  if (existingIdx === -1) {
    if (stack.length >= MAX_SORT_STACK) return stack;
    return [...stack, { field, dir: "asc" }];
  }

  const next = stack.slice();
  const existing = next[existingIdx];
  if (existing.dir === "asc") {
    next[existingIdx] = { field, dir: "desc" };
    return next;
  }
  next.splice(existingIdx, 1);
  return next;
}
