import { useCallback, useRef, useState } from "react";

/**
 * Ref-backed single-flight guard for async UI actions (form submits, deletes,
 * status transitions). Unlike `useState(busy)` alone, the synchronous ref
 * blocks rapid double-clicks / double-Enter activations that fire before React
 * commits the disabled button state.
 */
export function useActionLock() {
  const lockedRef = useRef(false);
  const [busy, setBusy] = useState(false);

  const run = useCallback(async <T>(action: () => Promise<T>): Promise<T | undefined> => {
    if (lockedRef.current) return undefined;
    lockedRef.current = true;
    setBusy(true);
    try {
      return await action();
    } finally {
      lockedRef.current = false;
      setBusy(false);
    }
  }, []);

  const isLocked = useCallback(() => lockedRef.current, []);

  return { busy, run, isLocked };
}

/**
 * Per-key single-flight guard for lists/tables where row actions (delete draft,
 * approve, release) should lock independently per entity ID without blocking
 * unrelated rows.
 */
export function useKeyedActionLock<K extends string = string>() {
  const activeRef = useRef<Set<K>>(new Set());
  const [activeKeys, setActiveKeys] = useState<ReadonlySet<K>>(() => new Set());

  const run = useCallback(async <T>(key: K, action: () => Promise<T>): Promise<T | undefined> => {
    if (activeRef.current.has(key)) return undefined;
    activeRef.current.add(key);
    setActiveKeys(new Set(activeRef.current));
    try {
      return await action();
    } finally {
      activeRef.current.delete(key);
      setActiveKeys(new Set(activeRef.current));
    }
  }, []);

  const isBusy = useCallback((key: K) => activeKeys.has(key), [activeKeys]);

  return { activeKeys, isBusy, run };
}
