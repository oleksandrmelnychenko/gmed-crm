import { useCallback, useEffect, useRef, useState } from "react";
import { apiFetch } from "@/lib/api";
import { fetchContracts } from "@/pages/contracts/data/contracts-api";
import type { ContractItem } from "@/pages/contracts/model/types";
import { fetchDocuments } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import { fetchPatientOrderRecheck } from "@/pages/orders/data/order-api";
import type { PatientOrderRecheck } from "@/pages/orders/model/types";
import { runWithFinally, throwError } from "./async-runner";

const EMPTY_CONTRACTS: ContractItem[] = [];
const EMPTY_DOCUMENTS: DocumentItem[] = [];

type RepeatPatientReviewState = {
  patientId: string;
  readiness: PatientOrderRecheck | null;
  contracts: ContractItem[];
  documents: DocumentItem[];
  loading: boolean;
  error: string;
};

export function useRepeatPatientReview(patientId: string | null) {
  const [state, setState] = useState<RepeatPatientReviewState | null>(null);
  const generation = useRef(0);

  const refresh = useCallback(async () => {
    if (!patientId) return;
    const current = ++generation.current;
    setState((prev) =>
      prev && prev.patientId === patientId
        ? { ...prev, loading: true, error: "" }
        : {
            patientId,
            readiness: null,
            contracts: EMPTY_CONTRACTS,
            documents: EMPTY_DOCUMENTS,
            loading: true,
            error: "",
          },
    );
    await runWithFinally(
      async () => {
        try {
          const [nextReadiness, nextContracts, nextDocuments] = await Promise.all([
            fetchPatientOrderRecheck(patientId, { forceFresh: true }),
            fetchContracts(`/framework-contracts?patient_id=${encodeURIComponent(patientId)}`),
            fetchDocuments(`/documents?patient_id=${encodeURIComponent(patientId)}`),
          ]);
          if (current !== generation.current) return;
          setState({
            patientId,
            readiness: nextReadiness,
            contracts: nextContracts,
            documents: nextDocuments,
            loading: false,
            error: "",
          });
        } catch (cause) {
          const message =
            cause instanceof Error ? cause.message : "Failed to load patient documents";
          if (current === generation.current) {
            setState((prev) => ({
              patientId,
              readiness: prev?.patientId === patientId ? prev.readiness : null,
              contracts: prev?.patientId === patientId ? prev.contracts : EMPTY_CONTRACTS,
              documents: prev?.patientId === patientId ? prev.documents : EMPTY_DOCUMENTS,
              loading: false,
              error: message,
            }));
          }
          return throwError(cause);
        }
      },
      () => {
        if (current === generation.current) {
          setState((prev) =>
            prev && prev.patientId === patientId && prev.loading
              ? { ...prev, loading: false }
              : prev,
          );
        }
      },
    );
  }, [patientId]);

  useEffect(() => {
    if (!patientId) return;
    const current = ++generation.current;
    let active = true;
    void Promise.all([
      fetchPatientOrderRecheck(patientId, { forceFresh: true }),
      fetchContracts(`/framework-contracts?patient_id=${encodeURIComponent(patientId)}`),
      fetchDocuments(`/documents?patient_id=${encodeURIComponent(patientId)}`),
    ])
      .then(([nextReadiness, nextContracts, nextDocuments]) => {
        if (!active || current !== generation.current) return;
        setState({
          patientId,
          readiness: nextReadiness,
          contracts: nextContracts,
          documents: nextDocuments,
          loading: false,
          error: "",
        });
      })
      .catch((cause: unknown) => {
        if (!active || current !== generation.current) return;
        setState((prev) => ({
          patientId,
          readiness: prev?.patientId === patientId ? prev.readiness : null,
          contracts: prev?.patientId === patientId ? prev.contracts : EMPTY_CONTRACTS,
          documents: prev?.patientId === patientId ? prev.documents : EMPTY_DOCUMENTS,
          loading: false,
          error: cause instanceof Error ? cause.message : "Failed to load patient documents",
        }));
      });
    return () => {
      active = false;
      generation.current += 1;
    };
  }, [patientId]);

  const saveExpiry = useCallback(
    async (expiry: string) => {
      if (!patientId) return false;
      await apiFetch(`/patients/${patientId}/update`, {
        method: "POST",
        body: JSON.stringify({ passport_expiry: expiry }),
      });
      await refresh();
      return true;
    },
    [patientId, refresh],
  );

  const activeState = patientId && state?.patientId === patientId ? state : null;
  const readiness = activeState?.readiness ?? null;
  const contracts = activeState?.contracts ?? EMPTY_CONTRACTS;
  const documents = activeState?.documents ?? EMPTY_DOCUMENTS;
  const loading = Boolean(patientId) && (activeState ? activeState.loading : true);
  const error = activeState?.error ?? "";

  return { readiness, contracts, documents, loading, error, refresh, saveExpiry };
}
