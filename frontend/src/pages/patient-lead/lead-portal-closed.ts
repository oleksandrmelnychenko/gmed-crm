import { useSyncExternalStore } from "react";

type Entry = { userId: string };

const listeners = new Set<() => void>();
let entry: Entry | null = null;

export function setLeadPortalClosed(userId: string, closed: boolean) {
  const next = closed ? { userId } : null;
  if (!next && entry?.userId !== userId) return;
  if (next && entry?.userId === userId) return;
  entry = next;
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

export function useLeadPortalClosed(userId: string | null | undefined): boolean {
  const current = useSyncExternalStore(subscribe, currentEntry, currentEntry);
  return Boolean(userId && current?.userId === userId);
}
