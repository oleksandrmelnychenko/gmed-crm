import { useEffect, useRef } from "react";

import { clearApiCache } from "@/lib/api";
import { fetchDocument } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";

const POLL_MS = 3_000;

export type DocumentDateState = "reading" | "missing" | "known";

export function documentDateState(
  value: string,
  document: Pick<DocumentItem, "date_reading" | "generated_template_id"> | null,
): DocumentDateState {
  if (value || !document || document.generated_template_id) return "known";
  return document.date_reading ? "reading" : "missing";
}

/** The form with everything the reading filled in, except where somebody typed meanwhile. */
export function withReadFields<T extends object>(current: T, before: T, after: T): T {
  const next = { ...current };
  for (const key of Object.keys(after) as Array<keyof T>) {
    if (Object.is(current[key], before[key])) next[key] = after[key];
  }
  return next;
}

/** Follows a document while its file is being read and hands over every new state. */
export function useDocumentDateReading(
  document: DocumentItem | null,
  onRead: (document: DocumentItem) => void,
) {
  const onReadRef = useRef(onRead);
  useEffect(() => {
    onReadRef.current = onRead;
  }, [onRead]);
  const documentId = document?.date_reading ? document.id : null;

  useEffect(() => {
    if (!documentId) return;
    let cancelled = false;
    let timer = 0;
    const poll = () => {
      timer = window.setTimeout(() => {
        clearApiCache(`/documents/${documentId}`);
        void fetchDocument(documentId)
          .then((fresh) => {
            if (cancelled) return;
            if (fresh.date_reading) poll();
            else onReadRef.current(fresh);
          })
          .catch(() => {
            if (!cancelled) poll();
          });
      }, POLL_MS);
    };
    poll();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [documentId]);
}
