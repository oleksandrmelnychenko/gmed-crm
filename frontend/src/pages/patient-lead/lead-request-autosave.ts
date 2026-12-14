export function queuedDraftFields<Patch extends object>(fromSaved: Patch, fromQueued: Patch): ReadonlySet<string> {
  return new Set([...Object.keys(fromSaved), ...Object.keys(fromQueued)]);
}

export function scopedDraftPatch<Patch extends object>(patch: Patch, fields: ReadonlySet<string>): Patch {
  return Object.fromEntries(Object.entries(patch).filter(([field]) => fields.has(field))) as Patch;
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
  const next = { ...current };
  for (const field of Object.keys(fresh) as Array<keyof Draft>) {
    const submittedValue = editedFields.has(String(field)) ? submitted[field] : baseline[field];
    const unchangedWhileSaving = JSON.stringify(current[field]) === JSON.stringify(submittedValue);
    const untouched = JSON.stringify(submittedValue) === JSON.stringify(baseline[field]);
    if (unchangedWhileSaving && (untouched || writtenFieldSet.has(String(field)))) next[field] = fresh[field];
  }
  return next;
}
