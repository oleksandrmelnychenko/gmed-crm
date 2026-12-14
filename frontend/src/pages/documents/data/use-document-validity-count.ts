import { useEffect, useState } from "react";

import { apiFetch } from "@/lib/api";
import { countValidityAttention, type DocumentValidity } from "../model/document-validity";

const VALIDITY_COUNT_EVENT = "gmed:patient-document-validity";

type ValidityCountDetail = { patientId: string; count: number };

export function publishPatientDocumentValidity(
  patientId: string,
  documents: ReadonlyArray<DocumentValidity>,
): void {
  if (typeof window === "undefined") return;
  window.dispatchEvent(
    new CustomEvent<ValidityCountDetail>(VALIDITY_COUNT_EVENT, {
      detail: { patientId, count: countValidityAttention(documents) },
    }),
  );
}

export function usePatientDocumentValidityCount(patientId: string | undefined, enabled: boolean): number {
  const [count, setCount] = useState(0);
  useEffect(() => {
    if (!patientId || !enabled) {
      setCount(0);
      return;
    }
    let cancelled = false;
    apiFetch<DocumentValidity[]>(`/patients/${patientId}/documents`, { cacheTtlMs: 60_000 })
      .then((documents) => {
        if (!cancelled) setCount(countValidityAttention(Array.isArray(documents) ? documents : []));
      })
      .catch(() => {
        if (!cancelled) setCount(0);
      });
    const onPublished = (event: Event) => {
      const detail = (event as CustomEvent<ValidityCountDetail>).detail;
      if (!cancelled && detail?.patientId === patientId) setCount(detail.count);
    };
    window.addEventListener(VALIDITY_COUNT_EVENT, onPublished);
    return () => {
      cancelled = true;
      window.removeEventListener(VALIDITY_COUNT_EVENT, onPublished);
    };
  }, [patientId, enabled]);
  return count;
}
