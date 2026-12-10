import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type SetStateAction,
} from "react";

import { apiFetch } from "@/lib/api";

import {
  buildPatientsPath,
  type DoctorOption,
  type PatientFilters,
  type PatientSummary,
  type ProviderOption,
} from "../model/list-model";

const PATIENTS_LOOKUP_CACHE_TTL_MS = 60_000;

type PatientsListState = {
  patients: PatientSummary[];
  listBusy: boolean;
  listError: string;
  lastUpdated: Date | null;
};

type PatientsListAction =
  | Partial<PatientsListState>
  | ((state: PatientsListState) => Partial<PatientsListState>);

const INITIAL_PATIENTS_LIST_STATE: PatientsListState = {
  patients: [],
  listBusy: true,
  listError: "",
  lastUpdated: null,
};

function patientsListReducer(
  state: PatientsListState,
  action: PatientsListAction,
) {
  const patch = typeof action === "function" ? action(state) : action;
  return { ...state, ...patch };
}

type UsePatientsListDataArgs = {
  canViewPage: boolean;
  commonFailedLoad: string;
  filters: PatientFilters;
  listVersion: number;
  /** Only patients with an open portal request (`?requests=open`). */
  openRequestsOnly?: boolean;
  /** Only today's birthdays of active patients (`?birthday=today`), whatever the other filters. */
  birthdayToday?: boolean;
};

export function usePatientsListData({
  canViewPage,
  commonFailedLoad,
  filters,
  listVersion,
  openRequestsOnly = false,
  birthdayToday = false,
}: UsePatientsListDataArgs) {
  const [providers, setProviders] = useState<ProviderOption[]>([]);
  const [doctorOptions, setDoctorOptions] = useState<DoctorOption[]>([]);
  const [listState, dispatchListState] = useReducer(
    patientsListReducer,
    INITIAL_PATIENTS_LIST_STATE,
  );

  const patientsPath = useMemo(() => {
    if (birthdayToday) return "/patients?active_only=true&birthday=today";
    const path = buildPatientsPath(filters);
    if (!openRequestsOnly) return path;
    return `${path}${path.includes("?") ? "&" : "?"}open_requests=true`;
  }, [birthdayToday, filters, openRequestsOnly]);
  const doctors = useMemo(
    () => (filters.providerId ? doctorOptions : []),
    [doctorOptions, filters.providerId]
  );

  const setPatients = useCallback(
    (nextPatients: SetStateAction<PatientSummary[]>) => {
      dispatchListState((current) => ({
        patients:
          typeof nextPatients === "function"
            ? nextPatients(current.patients)
            : nextPatients,
      }));
    },
    [],
  );

  const setListError = useCallback((listError: string) => {
    dispatchListState({ listError });
  }, []);

  useEffect(() => {
    if (!canViewPage) return;
    let cancelled = false;

    void apiFetch<ProviderOption[]>("/providers", {
      cacheTtlMs: PATIENTS_LOOKUP_CACHE_TTL_MS,
    })
      .then((items) => {
        if (!cancelled) {
          startTransition(() => setProviders(items));
        }
      })
      .catch(() => {
        if (!cancelled) {
          setProviders([]);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [canViewPage]);

  useEffect(() => {
    if (!filters.providerId) return;

    let cancelled = false;
    void apiFetch<DoctorOption[]>(`/providers/${filters.providerId}/doctors`, {
      cacheTtlMs: PATIENTS_LOOKUP_CACHE_TTL_MS,
    })
      .then((items) => {
        if (!cancelled) {
          startTransition(() => setDoctorOptions(items));
        }
      })
      .catch(() => {
        if (!cancelled) {
          setDoctorOptions([]);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [filters.providerId]);

  useEffect(() => {
    if (!canViewPage) {
      dispatchListState({
        patients: [],
        listBusy: false,
        listError: "",
      });
      return;
    }

    const controller = new AbortController();
    const { signal } = controller;

    dispatchListState({
      listBusy: true,
      listError: "",
    });

    void apiFetch<PatientSummary[]>(patientsPath, { signal })
      .then((items) => {
        if (signal.aborted) return;
        const filtered = filters.activeOnly === "false"
          ? items.filter((patient) => !patient.is_active)
          : filters.activeOnly === "true"
            ? items.filter((patient) => patient.is_active)
          : items;
        // "prospective" and "" pass through untouched — the server already
        // scoped the lifecycle for those.
        startTransition(() => {
          dispatchListState({
            patients: filtered,
            listError: "",
            lastUpdated: new Date(),
            listBusy: false,
          });
        });
      })
      .catch((error: unknown) => {
        if (signal.aborted) return;
        dispatchListState({
          listError: error instanceof Error ? error.message : commonFailedLoad,
          listBusy: false,
        });
      });

    return () => {
      controller.abort();
    };
  }, [canViewPage, commonFailedLoad, filters.activeOnly, listVersion, patientsPath]);

  return {
    doctors,
    lastUpdated: listState.lastUpdated,
    listBusy: listState.listBusy,
    listError: listState.listError,
    patients: listState.patients,
    providers,
    setListError,
    setPatients,
  };
}
