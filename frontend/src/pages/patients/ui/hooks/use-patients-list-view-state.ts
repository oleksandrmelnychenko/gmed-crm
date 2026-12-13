import {
  useCallback,
  useDeferredValue,
  useEffect,
  useRef,
  useState,
  useTransition,
} from "react";
import { useSearchParams } from "react-router-dom";

import type { DensityLevel, FilterPredicate, SortStack } from "@/components/data-table/types";
import { useVersionedLocalStorage } from "@/components/data-table/use-local-storage";
import { useResponsiveViewMode } from "@/components/data-table/use-responsive-view-mode";
import { readDataTableState, writeDataTableState } from "@/components/data-table/url-state";
import { useSecurePersistedState } from "@/lib/secure-persist";

import {
  DEFAULT_PATIENT_FILTERS as DEFAULT_FILTERS,
  type PatientFilters,
} from "../../model/list-model";
import {
  DEFAULT_PATIENT_FROZEN_COLUMNS,
  DEFAULT_PATIENT_HIDDEN_COLUMNS,
} from "../patients-columns";

export type PersistedPatientFilters = Pick<PatientFilters, "activeOnly" | "providerId" | "doctorId">;

function isValidPersistedFilters(value: unknown): value is PersistedPatientFilters {
  if (!value || typeof value !== "object") return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.activeOnly === "string" &&
    typeof v.providerId === "string" &&
    typeof v.doctorId === "string"
  );
}

/**
 * Initial patient list filters from URL params and remembered filters.
 * A «Passwort vergessen?» deep-link (`?access=<id>&q=<number>`) clears conflicting
 * remembered filters and switches status to All (`""`) so both active and inactive
 * patients remain visible.
 */
export function resolveInitialPatientFilters(
  params: URLSearchParams,
  persisted: PersistedPatientFilters,
): PatientFilters {
  const tableState = readDataTableState(params);
  if (params.has("access")) {
    return {
      ...DEFAULT_FILTERS,
      search: tableState.search ?? "",
      activeOnly: "",
      providerId: "",
      doctorId: "",
      insuranceProvider: "",
    };
  }
  const activeParam = params.get("active");
  const providerParam = params.get("provider");
  const doctorParam = params.get("doctor");
  return {
    ...DEFAULT_FILTERS,
    search: tableState.search ?? "",
    activeOnly:
      activeParam === ""
      || activeParam === "false"
      || activeParam === "true"
      || activeParam === "prospective"
        ? activeParam
        : persisted.activeOnly,
    providerId: providerParam ?? persisted.providerId,
    doctorId: doctorParam ?? persisted.doctorId,
  };
}

/**
 * Normalizes URL params for a `?access=<id>` deep-link in a single `setSearchParams`
 * write: removes the one-shot `access` flag and conflicting filter params, and sets
 * `active=` ("All") so the URL reflects the unfiltered list (QA T6-15).
 */
export function buildPatientAccessSearchParams(params: URLSearchParams): URLSearchParams {
  const next = writeDataTableState(new URLSearchParams(params), { filters: [] });
  next.delete("access");
  next.delete("provider");
  next.delete("doctor");
  next.set("active", "");
  return next;
}

type QueryPatch = Record<string, string | null>;
type QuerySyncOptions = {
  replace?: boolean;
};

export function usePatientsListViewState() {
  const [searchParams, setSearchParams] = useSearchParams();
  const [persistedFilters, setPersistedFilters] = useSecurePersistedState<PersistedPatientFilters>(
    "patients.filters",
    {
      activeOnly: DEFAULT_FILTERS.activeOnly,
      providerId: DEFAULT_FILTERS.providerId,
      doctorId: DEFAULT_FILTERS.doctorId,
    },
    { schemaVersion: 1, validate: isValidPersistedFilters, keepOnSignOut: true },
  );
  const [filters, setFiltersState] = useState<PatientFilters>(() =>
    resolveInitialPatientFilters(searchParams, persistedFilters),
  );
  const setFilters: typeof setFiltersState = useCallback(
    (value) => {
      setFiltersState((prev) => {
        const next = typeof value === "function" ? (value as (p: PatientFilters) => PatientFilters)(prev) : value;
        setPersistedFilters({
          activeOnly: next.activeOnly,
          providerId: next.providerId,
          doctorId: next.doctorId,
        });
        return next;
      });
    },
    [setPersistedFilters],
  );
  const deferredSearch = useDeferredValue(filters.search);
  const [listVersion, setListVersion] = useState(0);
  const [createOpen, setCreateOpen] = useState(false);
  const [detailVersion, setDetailVersion] = useState(0);
  const [helpOpen, setHelpOpen] = useState(false);
  const [, startFilterTransition] = useTransition();
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const [filterPredicates, setFilterPredicatesState] = useState<FilterPredicate[]>(() =>
    searchParams.has("access") ? [] : (readDataTableState(searchParams).filters ?? []),
  );
  const [sortStack, setSortStackState] = useState<SortStack>(() => {
    const url = readDataTableState(searchParams);
    return url.sort ?? [{ field: "created_at", dir: "desc" }];
  });
  const [hiddenColumns, setHiddenColumns] = useVersionedLocalStorage<string[]>(
    "patients.hiddenColumns",
    DEFAULT_PATIENT_HIDDEN_COLUMNS,
    2,
  );
  const [frozenColumns, setFrozenColumns] = useVersionedLocalStorage<string[]>(
    "patients.frozenColumns",
    DEFAULT_PATIENT_FROZEN_COLUMNS,
    1,
  );
  const density: DensityLevel = "comfortable";
  const viewMode = useResponsiveViewMode();
  const patientParam = searchParams.get("patient") ?? "";
  const detailOpen = Boolean(patientParam);
  const selectedId = patientParam;

  // null removes a parameter; "" keeps it empty («?active=» is the status «Все»).
  const syncQuery = useCallback(
    (next: QueryPatch, options: QuerySyncOptions = {}) => {
      const params = new URLSearchParams(searchParams);
      Object.entries(next).forEach(([key, value]) => {
        if (value !== null) {
          params.set(key, value);
        } else {
          params.delete(key);
        }
      });
      setSearchParams(params, { replace: options.replace ?? true });
    },
    [searchParams, setSearchParams],
  );

  // A «Passwort vergessen?» notice (`?access=<id>&q=<number>`) clears conflicting
  // filters and normalizes the URL in a single write; otherwise remembered filters
  // from the last visit are synced into the address bar (QA T6-15).
  const accessParam = searchParams.get("access");
  const [accessTarget, setAccessTarget] = useState<{ id: string; seq: number } | null>(null);
  const restoredFiltersSynced = useRef(false);
  useEffect(() => {
    if (accessParam) {
      restoredFiltersSynced.current = true;
      const number = searchParams.get("q") ?? "";
      setFiltersState({
        ...DEFAULT_FILTERS,
        search: number,
        activeOnly: "",
        providerId: "",
        doctorId: "",
        insuranceProvider: "",
      });
      setFilterPredicatesState([]);
      setAccessTarget((current) => ({ id: accessParam, seq: (current?.seq ?? 0) + 1 }));
      setSearchParams(buildPatientAccessSearchParams(searchParams), { replace: true });
      return;
    }
    if (restoredFiltersSynced.current) return;
    restoredFiltersSynced.current = true;
    const params = new URLSearchParams(searchParams);
    let changed = false;
    const restore = (key: string, value: string, isDefault: boolean) => {
      if (params.has(key) || isDefault) return;
      params.set(key, value);
      changed = true;
    };
    restore("active", filters.activeOnly, filters.activeOnly === DEFAULT_FILTERS.activeOnly);
    restore("provider", filters.providerId, filters.providerId === "");
    restore("doctor", filters.doctorId, filters.doctorId === "");
    if (changed) setSearchParams(params, { replace: true });
  }, [accessParam, filters.activeOnly, filters.doctorId, filters.providerId, searchParams, setSearchParams]);

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const isTyping =
        target?.tagName === "INPUT" || target?.tagName === "TEXTAREA" || target?.isContentEditable;
      if (event.key === "/" && !isTyping) {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const setFilterPredicates = useCallback((next: FilterPredicate[]) => {
    startFilterTransition(() => {
      setFilterPredicatesState(next);
    });
    const params = writeDataTableState(new URLSearchParams(searchParams), { filters: next });
    setSearchParams(params, { replace: true });
  }, [searchParams, setSearchParams, startFilterTransition]);

  const setSortStack = useCallback((next: SortStack) => {
    startFilterTransition(() => {
      setSortStackState(next);
    });
    const params = writeDataTableState(new URLSearchParams(searchParams), { sort: next });
    setSearchParams(params, { replace: true });
  }, [searchParams, setSearchParams, startFilterTransition]);

  const refreshList = useCallback(() => {
    setListVersion((current) => current + 1);
  }, []);

  const refreshDetail = useCallback(() => {
    setDetailVersion((current) => current + 1);
  }, []);

  const handleCreateOpenChange = useCallback((open: boolean) => {
    setCreateOpen(open);
  }, []);

  const handleDetailOpenChange = useCallback((open: boolean) => {
    if (!open) {
      syncQuery({ patient: null }, { replace: false });
    }
  }, [syncQuery]);

  const openPatient = useCallback((patientId: string) => {
    syncQuery({ patient: patientId }, { replace: false });
  }, [syncQuery]);

  const clearAllFilters = useCallback(() => {
    setFilters(DEFAULT_FILTERS);
    setFilterPredicatesState([]);
    const params = writeDataTableState(new URLSearchParams(searchParams), {
      filters: [],
      search: "",
    });
    params.delete("provider");
    params.delete("doctor");
    params.delete("active");
    params.delete("patient");
    setSearchParams(params, { replace: true });
  }, [searchParams, setFilters, setSearchParams]);

  return {
    accessTarget,
    clearAllFilters,
    createOpen,
    deferredSearch,
    density,
    detailOpen,
    detailVersion,
    filterPredicates,
    filters,
    frozenColumns,
    handleCreateOpenChange,
    handleDetailOpenChange,
    helpOpen,
    hiddenColumns,
    listVersion,
    openPatient,
    refreshDetail,
    refreshList,
    searchInputRef,
    selectedId,
    setFilterPredicates,
    setFilters,
    setFrozenColumns,
    setHelpOpen,
    setHiddenColumns,
    setSortStack,
    sortStack,
    syncQuery,
    viewMode,
  };
}
