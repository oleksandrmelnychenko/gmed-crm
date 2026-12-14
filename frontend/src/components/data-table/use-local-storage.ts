import { useCallback, useEffect, useRef, useState } from "react";

type Serializer<T> = {
  parse: (raw: string) => T;
  stringify: (value: T) => string;
};

const DEFAULT_SERIALIZER: Serializer<unknown> = {
  parse: (raw: string) => JSON.parse(raw) as unknown,
  stringify: (value: unknown) => JSON.stringify(value),
};

const VERSION_MISMATCH = new Error("schema version mismatch");
const VERSIONED_SERIALIZERS = new Map<number, Serializer<unknown>>();

function getVersionedSerializer<T>(schemaVersion: number): Serializer<T> {
  let cached = VERSIONED_SERIALIZERS.get(schemaVersion);
  if (!cached) {
    cached = {
      parse: (raw: string) => {
        const parsed = JSON.parse(raw) as { v: number; d: unknown };
        if (!parsed || typeof parsed !== "object" || parsed.v !== schemaVersion) {
          throw VERSION_MISMATCH;
        }
        return parsed.d;
      },
      stringify: (value: unknown) => JSON.stringify({ v: schemaVersion, d: value }),
    };
    VERSIONED_SERIALIZERS.set(schemaVersion, cached);
  }
  return cached as Serializer<T>;
}

function readFromStorage<T>(key: string, fallback: T, serializer: Serializer<T>): T {
  if (typeof window === "undefined") return fallback;
  try {
    const raw = window.localStorage.getItem(key);
    if (raw == null) return fallback;
    return serializer.parse(raw);
  } catch {
    return fallback;
  }
}

function writeToStorage<T>(
  key: string,
  state: T,
  serializer: Serializer<T>,
  lastPersistedRef: { current: { key: string; raw: string } | null },
): void {
  if (typeof window === "undefined") return;
  try {
    const nextRaw = serializer.stringify(state);
    const last = lastPersistedRef.current;
    if (last && last.key === key && last.raw === nextRaw) {
      return;
    }
    if (window.localStorage.getItem(key) !== nextRaw) {
      window.localStorage.setItem(key, nextRaw);
    }
    lastPersistedRef.current = { key, raw: nextRaw };
  } catch {
    void 0;
  }
}

export function useLocalStorage<T>(
  key: string,
  initial: T,
  serializer?: Serializer<T>,
): [T, (value: T | ((prev: T) => T)) => void] {
  const effective = serializer ?? (DEFAULT_SERIALIZER as Serializer<T>);
  const [state, setState] = useState<T>(() => readFromStorage(key, initial, effective));
  const serializerRef = useRef(effective);
  const lastPersistedRef = useRef<{ key: string; raw: string } | null>(null);

  useEffect(() => {
    serializerRef.current = effective;
  }, [effective]);

  useEffect(() => {
    writeToStorage(key, state, serializerRef.current, lastPersistedRef);
  }, [key, state]);

  const update = useCallback((value: T | ((prev: T) => T)) => {
    setState((prev) => (typeof value === "function" ? (value as (p: T) => T)(prev) : value));
  }, []);

  return [state, update];
}

export function useVersionedLocalStorage<T>(
  key: string,
  initial: T,
  schemaVersion: number,
): [T, (value: T | ((prev: T) => T)) => void] {
  return useLocalStorage(key, initial, getVersionedSerializer<T>(schemaVersion));
}
