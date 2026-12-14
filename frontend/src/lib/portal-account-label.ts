import { useSyncExternalStore } from "react";

type Entry = { userId: string; label: string };

const STORAGE_KEY = "gmed-portal-account-label";

const listeners = new Set<() => void>();
let entry: Entry | null = readStored();

function readStored(): Entry | null {
  try {
    const raw = typeof sessionStorage === "undefined" ? null : sessionStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const value = JSON.parse(raw) as Partial<Entry> | null;
    return typeof value?.userId === "string" && typeof value.label === "string" && value.label.trim()
      ? { userId: value.userId, label: value.label }
      : null;
  } catch {
    return null;
  }
}

function store(next: Entry | null) {
  try {
    if (next) sessionStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    else sessionStorage.removeItem(STORAGE_KEY);
  } catch {
    void 0;
  }
}

export function setPortalAccountLabel(userId: string, label: string | null) {
  const text = label?.trim() ?? "";
  const next = text ? { userId, label: text } : null;
  if (!next && entry?.userId !== userId) return;
  if (next && entry?.userId === next.userId && entry.label === next.label) return;
  entry = next;
  store(next);
  listeners.forEach((listener) => listener());
}

function currentEntry(): Entry | null {
  return entry;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function usePortalAccountLabel(userId: string | null | undefined): string | null {
  const current = useSyncExternalStore(subscribe, currentEntry, currentEntry);
  return userId && current?.userId === userId ? current.label : null;
}
