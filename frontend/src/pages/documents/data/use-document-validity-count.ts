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

export function usePatientDocumentValidityCount(
  patientId: string | undefined,
  enabled: boolean,
): number {
  const [state, setState] = useState<{ patientId: string; count: number } | null>(null);
  useEffect(() => {
    if (!patientId || !enabled) {
      return;
    }
    const controller = new AbortController();
    const { signal } = controller;
    apiFetch<DocumentValidity[]>(`/patients/${patientId}/documents`, {
      cacheTtlMs: 60_000,
      signal,
    })
      .then((documents) => {
        if (!signal.aborted) {
          setState({
            patientId,
            count: countValidityAttention(Array.isArray(documents) ? documents : []),
          });
        }
      })
      .catch(() => {
        if (!signal.aborted) setState({ patientId, count: 0 });
      });
    const onPublished = (event: Event) => {
      const detail = (event as CustomEvent<ValidityCountDetail>).detail;
      if (!signal.aborted && detail?.patientId === patientId) {
        setState({ patientId, count: detail.count });
      }
    };
    window.addEventListener(VALIDITY_COUNT_EVENT, onPublished);
    return () => {
      controller.abort();
      window.removeEventListener(VALIDITY_COUNT_EVENT, onPublished);
    };
  }, [patientId, enabled]);
  return patientId && enabled && state?.patientId === patientId ? state.count : 0;
}
