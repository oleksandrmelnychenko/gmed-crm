import { startTransition, useEffect, useReducer } from "react";

import { apiFetch } from "@/lib/api";
import { recordLoadErrorText } from "@/lib/section-load-error";

import type {
  PatientAssignment,
  PatientDetail,
  StaffOption,
} from "../model/list-model";

type UsePatientDetailCoreDataArgs = {
  canViewAssignments: boolean;
  canLoadAssignableStaff: boolean;
  loadAssignableStaff?: boolean;
  id: string | undefined;
  version: number;
};

export const ASSIGNABLE_STAFF_CACHE_TTL_MS = 60_000;
const EMPTY_ASSIGNMENTS: PatientAssignment[] = [];
const EMPTY_STAFF: StaffOption[] = [];

type PatientDetailCoreDataState = {
  patientId: string;
  detail: PatientDetail | null;
  assignments: PatientAssignment[];
  coreError: string;
  settledKey: string;
};

type PatientDetailCoreDataAction =
  | {
      type: "success";
      requestKey: string;
      patientId: string;
      detail: PatientDetail;
      assignments: PatientAssignment[];
    }
  | { type: "error"; requestKey: string; patientId: string; message: string };

const EMPTY_PATIENT_DETAIL_CORE_DATA_STATE: PatientDetailCoreDataState = {
  patientId: "",
  detail: null,
  assignments: EMPTY_ASSIGNMENTS,
  coreError: "",
  settledKey: "",
};

type AssignableStaffState = {
  items: StaffOption[];
  settledKey: string;
};

const EMPTY_ASSIGNABLE_STAFF_STATE: AssignableStaffState = {
  items: EMPTY_STAFF,
  settledKey: "",
};

function assignableStaffReducer(
  _state: AssignableStaffState,
  nextState: AssignableStaffState,
): AssignableStaffState {
  return nextState;
}

export function patientDetailResourceItems<T>(
  resource: { items?: T[] | null } | null | undefined,
) {
  return Array.isArray(resource?.items) ? resource.items : [];
}

export function patientDetailCoreDataPresentation(
  requestedPatientId: string | undefined,
  loadedPatientId: string,
  hasDetail: boolean,
  requestKey: string,
  settledKey: string,
) {
  const isSettled = settledKey === requestKey;
  const hasCurrentPatientData = Boolean(
    requestedPatientId && loadedPatientId === requestedPatientId && hasDetail,
  );
  return {
    hasCurrentPatientData,
    isSettled,
    loading: Boolean(requestKey) && !isSettled && !hasCurrentPatientData,
  };
}

function patientDetailCoreDataReducer(
  state: PatientDetailCoreDataState,
  action: PatientDetailCoreDataAction,
): PatientDetailCoreDataState {
  switch (action.type) {
    case "success":
      return {
        patientId: action.patientId,
        detail: action.detail,
        assignments: action.assignments,
        coreError: "",
        settledKey: action.requestKey,
      };
    case "error":
      if (state.patientId === action.patientId && state.detail) {
        return {
          ...state,
          coreError: action.message,
          settledKey: action.requestKey,
        };
      }
      return {
        ...EMPTY_PATIENT_DETAIL_CORE_DATA_STATE,
        patientId: action.patientId,
        coreError: action.message,
        settledKey: action.requestKey,
      };
    default:
      return state;
  }
}

export function usePatientDetailCoreData({
  canLoadAssignableStaff,
  canViewAssignments,
  loadAssignableStaff,
  id,
  version,
}: UsePatientDetailCoreDataArgs) {
  const [
    { patientId: loadedPatientId, detail, assignments, coreError, settledKey },
    dispatchCoreData,
  ] = useReducer(
    patientDetailCoreDataReducer,
    EMPTY_PATIENT_DETAIL_CORE_DATA_STATE,
  );
  const [staffState, dispatchStaffState] = useReducer(
    assignableStaffReducer,
    EMPTY_ASSIGNABLE_STAFF_STATE,
  );

  const shouldLoadAssignableStaff = Boolean(
    id && canLoadAssignableStaff && (loadAssignableStaff ?? true),
  );
  const requestKey = id
    ? `${id}:${version}:${Number(canViewAssignments)}`
    : "";
  const staffRequestKey = shouldLoadAssignableStaff ? `assignable-staff:${version}` : "";

  useEffect(() => {
    if (!requestKey || !id) return;

    const controller = new AbortController();
    const { signal } = controller;

    Promise.all([
      apiFetch<PatientDetail>(`/patients/${id}`, { signal }),
      canViewAssignments
        ? apiFetch<PatientAssignment[]>(`/patients/${id}/assignments`, { signal }).catch(() => [])
        : Promise.resolve(EMPTY_ASSIGNMENTS),
    ])
      .then(([nextDetail, nextAssignments]) => {
        if (signal.aborted) return;
        startTransition(() => {
          dispatchCoreData({
            type: "success",
            requestKey,
            patientId: id,
            detail: nextDetail,
            assignments: nextAssignments,
          });
        });
      })
      .catch((error: unknown) => {
        if (signal.aborted) return;
        startTransition(() => {
          dispatchCoreData({
            type: "error",
            requestKey,
            patientId: id,
            message: recordLoadErrorText(error),
          });
        });
      });

    return () => {
      controller.abort();
    };
  }, [canViewAssignments, id, requestKey]);

  useEffect(() => {
    if (!staffRequestKey) return;

    const controller = new AbortController();
    const { signal } = controller;

    apiFetch<StaffOption[]>("/users?assignable_only=true&active_only=true", {
      cacheTtlMs: ASSIGNABLE_STAFF_CACHE_TTL_MS,
      signal,
    })
      .catch(() => EMPTY_STAFF)
      .then((nextStaff) => {
        if (signal.aborted) return;
        startTransition(() => {
          dispatchStaffState({
            items: nextStaff,
            settledKey: staffRequestKey,
          });
        });
      });

    return () => {
      controller.abort();
    };
  }, [staffRequestKey]);

  const { hasCurrentPatientData, isSettled, loading } =
    patientDetailCoreDataPresentation(
      id,
      loadedPatientId,
      detail !== null,
      requestKey,
      settledKey,
    );

  return {
    assignments: hasCurrentPatientData ? assignments : EMPTY_ASSIGNMENTS,
    coreError: isSettled ? coreError : "",
    detail: hasCurrentPatientData ? detail : null,
    loading,
    staff: hasCurrentPatientData && canLoadAssignableStaff ? staffState.items : EMPTY_STAFF,
  };
}
