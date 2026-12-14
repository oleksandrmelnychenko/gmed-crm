import { startTransition, useEffect, useReducer } from "react";

import { apiFetch } from "@/lib/api";

import type {
  PatientAssignment,
  PatientDetail,
  StaffOption,
} from "../model/list-model";

type UsePatientDetailSheetDataArgs = {
  commonFailedLoad: string;
  detailOpen: boolean;
  detailVersion: number;
  permissions: {
    canManageAssignments: boolean;
    canViewAssignments: boolean;
  };
  selectedId: string;
};

const PATIENT_DETAIL_SHEET_META_CACHE_TTL_MS = 60_000;
const EMPTY_SHEET_ASSIGNMENTS: PatientAssignment[] = [];
const EMPTY_SHEET_STAFF: StaffOption[] = [];

type PatientDetailSheetDataState = {
  detail: PatientDetail | null;
  detailError: string;
  detailErrorFallback: boolean;
  assignments: PatientAssignment[];
  settledKey: string;
  staff: StaffOption[];
};

type PatientDetailSheetDataAction =
  | {
      type: "success";
      detail: PatientDetail;
      assignments: PatientAssignment[];
      requestKey: string;
      staff: StaffOption[];
    }
  | { type: "error"; message: string; fallback: boolean; requestKey: string };

const EMPTY_PATIENT_DETAIL_SHEET_DATA_STATE: PatientDetailSheetDataState = {
  detail: null,
  detailError: "",
  detailErrorFallback: false,
  assignments: EMPTY_SHEET_ASSIGNMENTS,
  settledKey: "",
  staff: EMPTY_SHEET_STAFF,
};

function patientDetailSheetDataReducer(
  state: PatientDetailSheetDataState,
  action: PatientDetailSheetDataAction,
): PatientDetailSheetDataState {
  switch (action.type) {
    case "success":
      return {
        detail: action.detail,
        detailError: "",
        detailErrorFallback: false,
        assignments: action.assignments,
        settledKey: action.requestKey,
        staff: action.staff,
      };
    case "error":
      return {
        detail: null,
        detailError: action.message,
        detailErrorFallback: action.fallback,
        assignments: EMPTY_SHEET_ASSIGNMENTS,
        settledKey: action.requestKey,
        staff: EMPTY_SHEET_STAFF,
      };
    default:
      return state;
  }
}

export function usePatientDetailSheetData({
  commonFailedLoad,
  detailOpen,
  detailVersion,
  permissions,
  selectedId,
}: UsePatientDetailSheetDataArgs) {
  const [
    { detail, detailError, detailErrorFallback, assignments, settledKey, staff },
    dispatchSheetData,
  ] = useReducer(
    patientDetailSheetDataReducer,
    EMPTY_PATIENT_DETAIL_SHEET_DATA_STATE,
  );
  const requestKey =
    detailOpen && selectedId
      ? `${selectedId}:${detailVersion}:${Number(permissions.canViewAssignments)}:${Number(
          permissions.canManageAssignments
        )}`
      : "";

  useEffect(() => {
    if (!requestKey) return;

    const controller = new AbortController();
    const { signal } = controller;

    const detailPromise = apiFetch<PatientDetail>(`/patients/${selectedId}`, { signal });
    const assignmentsPromise = permissions.canViewAssignments
      ? apiFetch<PatientAssignment[]>(`/patients/${selectedId}/assignments`, { signal }).catch(() => [])
      : Promise.resolve(EMPTY_SHEET_ASSIGNMENTS);
    const staffPromise = permissions.canManageAssignments
      ? apiFetch<StaffOption[]>("/appointments/meta/staff", {
          cacheTtlMs: PATIENT_DETAIL_SHEET_META_CACHE_TTL_MS,
          signal,
        }).catch(() => [])
      : Promise.resolve(EMPTY_SHEET_STAFF);

    void Promise.all([detailPromise, assignmentsPromise, staffPromise])
      .then(([patientDetail, assignmentItems, staffItems]) => {
        if (signal.aborted) return;
        startTransition(() => {
          dispatchSheetData({
            type: "success",
            detail: patientDetail,
            assignments: assignmentItems,
            requestKey,
            staff: staffItems,
          });
        });
      })
      .catch((error: unknown) => {
        if (!signal.aborted) {
          const isError = error instanceof Error && Boolean(error.message);
          startTransition(() => {
            dispatchSheetData({
              type: "error",
              message: isError ? error.message : "",
              fallback: !isError,
              requestKey,
            });
          });
        }
      });

    return () => {
      controller.abort();
    };
  }, [
    permissions.canManageAssignments,
    permissions.canViewAssignments,
    requestKey,
    selectedId,
  ]);

  const isSettled = Boolean(requestKey) && settledKey === requestKey;

  return {
    assignments: isSettled ? assignments : EMPTY_SHEET_ASSIGNMENTS,
    detail: isSettled ? detail : null,
    detailBusy: Boolean(requestKey) && settledKey !== requestKey,
    detailError: isSettled
      ? (detailErrorFallback ? commonFailedLoad : detailError)
      : "",
    staff: isSettled ? staff : EMPTY_SHEET_STAFF,
  };
}
