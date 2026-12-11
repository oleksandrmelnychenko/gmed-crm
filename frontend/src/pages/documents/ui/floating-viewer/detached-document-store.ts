import { useSyncExternalStore } from "react";

import { onSessionEnd } from "@/lib/session-bound-resources";

export type DetachedDocumentRef = { id: string; title: string };

export type DetachedDocument = {
  documentId: string;
  title: string;
  /** The documents the window pages through: the list it was opened from. */
  list: readonly DetachedDocumentRef[] | null;
};

// One movable document window for the whole staff app (owner 2026-11-30):
// it stays open across pages and dialogs until staff close it.
let current: DetachedDocument | null = null;
const listeners = new Set<() => void>();

function emit() {
  listeners.forEach((listener) => listener());
}

export function openDetachedDocument({
  documentId,
  title,
  list,
}: {
  documentId: string;
  title: string;
  list?: readonly DetachedDocumentRef[] | null;
}) {
  const pageable = list && list.length > 1 && list.some((item) => item.id === documentId)
    ? list.map(({ id, title: itemTitle }) => ({ id, title: itemTitle }))
    : null;
  current = { documentId, title, list: pageable };
  emit();
}

export function closeDetachedDocument() {
  if (!current) return;
  current = null;
  emit();
}

// The window belongs to the signed-in account: a sign-out or another account closes it.
onSessionEnd(closeDetachedDocument);

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

const snapshot = () => current;

export function useDetachedDocument() {
  return useSyncExternalStore(subscribe, snapshot, () => null);
}
