import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type Dispatch, type MutableRefObject, type SetStateAction } from "react";

import { mergeSavedDraft, sameDraftValue } from "./lead-request-autosave";

export function serverDraftChanges<Draft extends object>(
  saved: Draft,
  incoming: Draft,
  current: Draft,
): { changed: string[]; conflicts: string[] } {
  const changed: string[] = [];
  const conflicts: string[] = [];
  for (const field of Object.keys(incoming) as Array<keyof Draft>) {
    if (sameDraftValue(incoming[field], saved[field])) continue;
    changed.push(String(field));
    if (!sameDraftValue(current[field], saved[field]) && !sameDraftValue(current[field], incoming[field])) conflicts.push(String(field));
  }
  return { changed, conflicts };
}

type ConflictRegistry = {
  conflicts: ReadonlySet<string>;
  notice: string;
  add: (ids: readonly string[]) => void;
  remove: (ids: readonly string[]) => void;
};

export const ServerConflictContext = createContext<ConflictRegistry | null>(null);

export function useServerConflictRegistry(notice: string): ConflictRegistry {
  const [conflicts, setConflicts] = useState<ReadonlySet<string>>(() => new Set());
  const add = useCallback((ids: readonly string[]) => {
    if (ids.length === 0) return;
    setConflicts((current) => (ids.every((id) => current.has(id)) ? current : new Set([...current, ...ids])));
  }, []);
  const remove = useCallback((ids: readonly string[]) => {
    setConflicts((current) => {
      if (!ids.some((id) => current.has(id))) return current;
      const next = new Set(current);
      for (const id of ids) next.delete(id);
      return next;
    });
  }, []);
  return useMemo(() => ({ conflicts, notice, add, remove }), [conflicts, notice, add, remove]);
}

export function useServerConflictNotice(id: string): string | undefined {
  const registry = useContext(ServerConflictContext);
  return registry?.conflicts.has(id) ? registry.notice : undefined;
}

export function useServerConflictDismiss(id: string): () => void {
  const registry = useContext(ServerConflictContext);
  const remove = registry?.remove;
  return useCallback(() => remove?.([id]), [remove, id]);
}

export function useServerDraftSync<Draft extends object>({
  incoming,
  draft,
  savedRef,
  queuedDraftRef,
  setDraft,
  idOf,
  enabled: enabledProp,
}: {
  incoming: Draft;
  draft: Draft;
  savedRef: MutableRefObject<Draft>;
  queuedDraftRef: MutableRefObject<Draft>;
  setDraft: Dispatch<SetStateAction<Draft>>;
  idOf: (field: string) => string;
  enabled?: boolean;
}) {
  const enabled = enabledProp ?? true;
  const draftRef = useRef(draft);
  const setDraftRef = useRef(setDraft);
  useLayoutEffect(() => {
    draftRef.current = draft;
    setDraftRef.current = setDraft;
  }, [draft, setDraft]);
  const report = useServerConflicts(draft, idOf);

  useEffect(() => {
    if (!enabled) return;
    const saved = savedRef.current;
    const { changed, conflicts } = serverDraftChanges(saved, incoming, draftRef.current);
    if (changed.length === 0) return;
    savedRef.current = incoming;
    queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, saved, incoming, saved, changed);
    setDraftRef.current((current) => mergeSavedDraft(current, saved, incoming, saved, changed));
    report(conflicts);
  }, [incoming, enabled, report, savedRef, queuedDraftRef]);
}

export function useServerDraftMerge<Draft extends object>({
  incoming,
  savedRef,
  queuedDraftRef,
  setDraft,
  diff,
  merge,
  onServerChange,
  onAfterSync,
  syncKey,
}: {
  incoming: Draft;
  savedRef: MutableRefObject<Draft | null>;
  queuedDraftRef?: MutableRefObject<Draft | null>;
  setDraft: Dispatch<SetStateAction<Draft>>;
  diff: (saved: Draft, incoming: Draft) => readonly string[];
  merge?: (current: Draft, saved: Draft, incoming: Draft, changed: readonly string[]) => Draft;
  onServerChange?: (saved: Draft, incoming: Draft, changed: readonly string[]) => void;
  onAfterSync?: (incoming: Draft, applyDraft: Dispatch<SetStateAction<Draft>>) => void;
  syncKey?: unknown;
}) {
  const callbacksRef = useRef({ setDraft, diff, merge, onServerChange, onAfterSync });
  useLayoutEffect(() => {
    callbacksRef.current = { setDraft, diff, merge, onServerChange, onAfterSync };
  }, [setDraft, diff, merge, onServerChange, onAfterSync]);

  useEffect(() => {
    const { setDraft: applyDraft, diff: diffFn, merge: mergeFn, onServerChange: notifyChange, onAfterSync: afterSync } = callbacksRef.current;
    const saved = savedRef.current;
    if (saved === null) {
      savedRef.current = incoming;
      if (queuedDraftRef) queuedDraftRef.current = incoming;
      afterSync?.(incoming, applyDraft);
      return;
    }
    const changed = diffFn(saved, incoming);
    if (changed.length > 0) {
      notifyChange?.(saved, incoming, changed);
      savedRef.current = incoming;
      if (queuedDraftRef) {
        queuedDraftRef.current = mergeFn
          ? mergeFn(queuedDraftRef.current ?? saved, saved, incoming, changed)
          : mergeSavedDraft(queuedDraftRef.current ?? saved, saved, incoming, saved, changed);
      }
      applyDraft((current) => (mergeFn ? mergeFn(current, saved, incoming, changed) : mergeSavedDraft(current, saved, incoming, saved, changed)));
    }
    afterSync?.(incoming, applyDraft);
  }, [incoming, savedRef, queuedDraftRef, syncKey]);
}

export function useServerConflicts<Draft extends object>(
  draft: Draft,
  idOf: (field: string) => string,
): (fields: readonly string[]) => void {
  const registry = useContext(ServerConflictContext);
  const draftRef = useRef(draft);
  const idOfRef = useRef(idOf);
  useLayoutEffect(() => {
    draftRef.current = draft;
    idOfRef.current = idOf;
  }, [draft, idOf]);
  const conflictValuesRef = useRef<Map<string, unknown> | null>(null);
  const add = registry?.add;
  const remove = registry?.remove;

  const report = useCallback((fields: readonly string[]) => {
    if (fields.length === 0) return;
    let values = conflictValuesRef.current;
    if (!values) {
      values = new Map<string, unknown>();
      conflictValuesRef.current = values;
    }
    for (const field of fields) values.set(field, draftRef.current[field as keyof Draft]);
    add?.(fields.map((field) => idOfRef.current(field)));
  }, [add]);

  useEffect(() => {
    return () => {
      const values = conflictValuesRef.current;
      if (!values || values.size === 0) return;
      const ids = Array.from(values.keys(), (field) => idOfRef.current(field));
      values.clear();
      if (ids.length > 0) remove?.(ids);
    };
  }, [remove]);

  useEffect(() => {
    const values = conflictValuesRef.current;
    if (!values || values.size === 0) return;
    const edited: string[] = [];
    for (const [field, value] of values) {
      if (!sameDraftValue(draft[field as keyof Draft], value)) edited.push(field);
    }
    if (edited.length === 0) return;
    for (const field of edited) values.delete(field);
    remove?.(edited.map((field) => idOfRef.current(field)));
  }, [draft, remove]);

  return report;
}
