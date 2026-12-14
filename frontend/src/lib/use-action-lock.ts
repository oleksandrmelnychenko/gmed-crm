import { useCallback, useRef, useState } from "react";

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
