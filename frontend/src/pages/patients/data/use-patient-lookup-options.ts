import { startTransition, useEffect, useReducer } from "react";

import { apiFetch } from "@/lib/api";

import type { PatientLookupItem } from "../model/detail-tab-types";

type UsePatientLookupOptionsArgs = {
  enabled: boolean;
  search?: string;
};

const PATIENT_LOOKUP_CACHE_TTL_MS = 60_000;
const EMPTY_PATIENT_OPTIONS: PatientLookupItem[] = [];

type LookupState = {
  patientOptions: PatientLookupItem[];
  settledKey: string;
};

const EMPTY_LOOKUP_STATE: LookupState = {
  patientOptions: EMPTY_PATIENT_OPTIONS,
  settledKey: "",
};

function lookupReducer(_state: LookupState, nextState: LookupState) {
  return nextState;
}

export function usePatientLookupOptions(args: UsePatientLookupOptionsArgs) {
  const { enabled } = args;
  const search = args.search ?? "";
  const [lookupState, dispatchLookupState] = useReducer(
    lookupReducer,
    EMPTY_LOOKUP_STATE,
  );

  const normalizedSearch = search.trim();
  const requestKey = enabled
    ? `active-patient-lookup:${normalizedSearch.toLowerCase()}`
    : "";

  useEffect(() => {
    if (!requestKey) return;

    const controller = new AbortController();
    const { signal } = controller;
    const url = normalizedSearch
      ? `/patients?active_only=true&search=${encodeURIComponent(normalizedSearch)}`
      : "/patients?active_only=true";

    apiFetch<PatientLookupItem[]>(url, {
      cacheTtlMs: PATIENT_LOOKUP_CACHE_TTL_MS,
      signal,
    })
      .then((items) => {
        if (signal.aborted) return;
        startTransition(() => {
          dispatchLookupState({ patientOptions: items, settledKey: requestKey });
        });
      })
      .catch(() => {
        if (signal.aborted) return;
        startTransition(() => {
          dispatchLookupState({ patientOptions: EMPTY_PATIENT_OPTIONS, settledKey: requestKey });
        });
      });

    return () => {
      controller.abort();
    };
  }, [requestKey, normalizedSearch]);

  const ready = lookupState.settledKey === requestKey;

  return {
    patientOptions: requestKey ? lookupState.patientOptions : EMPTY_PATIENT_OPTIONS,
    patientOptionsLoading: Boolean(requestKey) && !ready,
  };
}
