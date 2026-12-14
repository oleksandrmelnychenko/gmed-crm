import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type Dispatch, type MutableRefObject, type SetStateAction } from "react";

import { mergeSavedDraft } from "./lead-request-autosave";

function same(left: unknown, right: unknown): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

export function serverDraftChanges<Draft extends object>(
  saved: Draft,
  incoming: Draft,
  current: Draft,
): { changed: string[]; conflicts: string[] } {
  const changed: string[] = [];
  const conflicts: string[] = [];
  for (const field of Object.keys(incoming) as Array<keyof Draft>) {
    if (same(incoming[field], saved[field])) continue;
    changed.push(String(field));
    if (!same(current[field], saved[field]) && !same(current[field], incoming[field])) conflicts.push(String(field));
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
  enabled = true,
}: {
  incoming: Draft;
  draft: Draft;
  savedRef: MutableRefObject<Draft>;
  queuedDraftRef: MutableRefObject<Draft>;
  setDraft: Dispatch<SetStateAction<Draft>>;
  idOf: (field: string) => string;
  enabled?: boolean;
}) {
  const draftRef = useRef(draft);
  const incomingRef = useRef(incoming);
  useLayoutEffect(() => {
    draftRef.current = draft;
    incomingRef.current = incoming;
  }, [draft, incoming]);
  const report = useServerConflicts(draft, idOf);
  const key = JSON.stringify(incoming);

  useEffect(() => {
    if (!enabled) return;
    const next = incomingRef.current;
    const saved = savedRef.current;
    const { changed, conflicts } = serverDraftChanges(saved, next, draftRef.current);
    if (changed.length === 0) return;
    savedRef.current = next;
    queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, saved, next, saved, changed);
    setDraft((current) => mergeSavedDraft(current, saved, next, saved, changed));
    report(conflicts);
  }, [key, enabled, report, savedRef, queuedDraftRef, setDraft]);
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
  const conflictValues = useRef(new Map<string, unknown>());
  const add = registry?.add;
  const remove = registry?.remove;

  const report = useCallback((fields: readonly string[]) => {
    if (fields.length === 0) return;
    for (const field of fields) conflictValues.current.set(field, draftRef.current[field as keyof Draft]);
    add?.(fields.map((field) => idOfRef.current(field)));
  }, [add]);

  useEffect(() => {
    const values = conflictValues.current;
    return () => {
      const ids = Array.from(values.keys(), (field) => idOfRef.current(field));
      values.clear();
      if (ids.length > 0) remove?.(ids);
    };
  }, [remove]);

  useEffect(() => {
    if (conflictValues.current.size === 0) return;
    const edited: string[] = [];
    for (const [field, value] of conflictValues.current) {
      if (!same(draft[field as keyof Draft], value)) edited.push(field);
    }
    if (edited.length === 0) return;
    for (const field of edited) conflictValues.current.delete(field);
    remove?.(edited.map((field) => idOfRef.current(field)));
  }, [draft, remove]);

  return report;
}
