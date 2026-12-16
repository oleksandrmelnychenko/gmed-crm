import { useSyncExternalStore } from "react";

import { onSessionEnd } from "@/lib/session-bound-resources";

export type DetachedDocumentRef = { id: string; title: string };

export type DetachedDocument = {
  documentId: string;
  title: string;
  list: readonly DetachedDocumentRef[] | null;
  /** A file chosen in a form and not stored yet; `documentId` is then a local key. */
  file?: File | null;
};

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

const fileKeys = new WeakMap<File, string>();

/** Opens a file that is not stored yet and returns the key that closes it again. */
export function openDetachedFile(file: File): string {
  let key = fileKeys.get(file);
  if (!key) {
    key = `file:${crypto.randomUUID()}`;
    fileKeys.set(file, key);
  }
  if (current?.documentId !== key) {
    current = { documentId: key, title: file.name, list: null, file };
    emit();
  }
  return key;
}

/** Closes the window only while it still shows this document or file. */
export function closeDetachedDocumentOf(documentId: string) {
  if (current?.documentId === documentId) closeDetachedDocument();
}

export function closeDetachedDocument() {
  if (!current) return;
  current = null;
  emit();
}

onSessionEnd(closeDetachedDocument);

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

const snapshot = () => current;

export function useDetachedDocument() {
  return useSyncExternalStore(subscribe, snapshot, () => null);
}
