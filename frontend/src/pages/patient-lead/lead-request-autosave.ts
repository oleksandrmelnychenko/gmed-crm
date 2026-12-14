export function sameDraftValue(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (Array.isArray(left) && Array.isArray(right)) {
    if (left.length !== right.length) return false;
    for (let i = 0; i < left.length; i += 1) {
      if (!sameDraftValue(left[i], right[i])) return false;
    }
    return true;
  }
  if (left !== null && right !== null && typeof left === "object" && typeof right === "object") {
    return JSON.stringify(left) === JSON.stringify(right);
  }
  return false;
}

export function queuedDraftFields<Patch extends object>(fromSaved: Patch, fromQueued: Patch): ReadonlySet<string> {
  return new Set([...Object.keys(fromSaved), ...Object.keys(fromQueued)]);
}

export function scopedDraftPatch<Patch extends object>(patch: Patch, fields: ReadonlySet<string>): Patch {
  const result: Record<string, unknown> = {};
  for (const [field, value] of Object.entries(patch)) {
    if (fields.has(field)) result[field] = value;
  }
  return result as Patch;
}

export function mergeSavedDraft<Draft extends object>(
  current: Draft,
  submitted: Draft,
  fresh: Draft,
  baseline: Draft,
  writtenFields: readonly string[],
  editedFields: ReadonlySet<string> = new Set(Object.keys(submitted)),
): Draft {
  const writtenFieldSet = new Set(writtenFields);
  let next: Draft | null = null;
  for (const field of Object.keys(fresh) as Array<keyof Draft>) {
    const key = String(field);
    const submittedValue = editedFields.has(key) ? submitted[field] : baseline[field];
    const unchangedWhileSaving = sameDraftValue(current[field], submittedValue);
    const untouched = sameDraftValue(submittedValue, baseline[field]);
    if (unchangedWhileSaving && (untouched || writtenFieldSet.has(key)) && !sameDraftValue(current[field], fresh[field])) {
      if (!next) next = { ...current };
      next[field] = fresh[field];
    }
  }
  return next ?? current;
}
