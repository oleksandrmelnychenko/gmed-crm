import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  type SetStateAction,
} from "react";

import { ApiRequestError, apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { localizeBlockedAppointmentTitle } from "@/lib/blocked-appointment";
import {
  fetchAppointmentDetailResourceGroup,
  type AppointmentDetailResourcePayload,
} from "@/pages/appointments/data/detail-resource-groups";
import {
  APPOINTMENT_DETAIL_RESOURCE_GROUPS,
  getRequiredAppointmentDetailResourceGroups,
  type AppointmentDetailResourceGroup,
} from "@/pages/appointments/model/detail-resource-needs";
import { resolveFollowUpDefaultAssignee } from "@/pages/appointments/model/form-factories";
import { appointmentText, useAppointmentLabels } from "@/pages/appointments/model/labels";
import type {
  AppointmentCommunicationEntry,
  AppointmentDetail,
  AppointmentPermissions,
  AppointmentWorkspaceTab,
  ChecklistItem,
  ConciergeServiceEntry,
  PatientAssignment,
  ReminderEntry,
  ReportSummary,
  TaskEntry,
} from "@/pages/appointments/model/types";
import { useLanguageBound } from "@/lib/i18n";

export function createDetailResourceKeyState() {
  return APPOINTMENT_DETAIL_RESOURCE_GROUPS.reduce<
    Record<AppointmentDetailResourceGroup, string>
  >(
    (state, group) => {
      state[group] = "";
      return state;
    },
    {
      checklist: "",
      reminders: "",
      report: "",
      tasks: "",
      services: "",
      communications: "",
    },
  );
}

export function selectUnattemptedAppointmentDetailResourceGroups(
  missingGroups: AppointmentDetailResourceGroup[],
  attemptedKeys: Record<AppointmentDetailResourceGroup, string>,
  currentKey: string,
) {
  return missingGroups.filter(
    (group) => attemptedKeys[group] !== currentKey,
  );
}

export function areAppointmentDetailResourceGroupsSettled(
  requiredGroups: AppointmentDetailResourceGroup[],
  loadedKeys: Record<AppointmentDetailResourceGroup, string>,
  attemptedKeys: Record<AppointmentDetailResourceGroup, string>,
  loadingKeys: Record<AppointmentDetailResourceGroup, string>,
  currentKey: string,
) {
  return requiredGroups.every(
    (group) =>
      loadedKeys[group] === currentKey ||
      (attemptedKeys[group] === currentKey &&
        loadingKeys[group] !== currentKey),
  );
}

type UseAppointmentDetailOptions = {
  detailOpen: boolean;
  selectedId: string;
  detailVersion: number;
  detailTab: AppointmentWorkspaceTab;
  isMobile: boolean;
  permissions: AppointmentPermissions;
};

export type AppointmentDetailState = {
  detailLoading: boolean;
  detailError: string;
  detail: AppointmentDetail | null;
  detailAssignments: PatientAssignment[];
  detailResourceKeys: Record<AppointmentDetailResourceGroup, string>;
  detailResourceAttemptedKeys: Record<AppointmentDetailResourceGroup, string>;
  detailResourceLoadingKeys: Record<AppointmentDetailResourceGroup, string>;
  detailChecklist: ChecklistItem[];
  detailReminders: ReminderEntry[];
  detailReport: ReportSummary | null;
  detailTasks: TaskEntry[];
  detailServices: ConciergeServiceEntry[];
  detailCommunications: AppointmentCommunicationEntry[];
};

type AppointmentDetailPatch =
  | Partial<AppointmentDetailState>
  | ((current: AppointmentDetailState) => Partial<AppointmentDetailState>);

export function createAppointmentDetailState(): AppointmentDetailState {
  return {
    detailLoading: false,
    detailError: "",
    detail: null,
    detailAssignments: [],
    detailResourceKeys: createDetailResourceKeyState(),
    detailResourceAttemptedKeys: createDetailResourceKeyState(),
    detailResourceLoadingKeys: createDetailResourceKeyState(),
    detailChecklist: [],
    detailReminders: [],
    detailReport: null,
    detailTasks: [],
    detailServices: [],
    detailCommunications: [],
  };
}

export function appointmentDetailReducer(
  state: AppointmentDetailState,
  patch: AppointmentDetailPatch,
): AppointmentDetailState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

const EMPTY_DETAIL_RESOURCE_PATCH: Record<
  AppointmentDetailResourceGroup,
  () => Partial<AppointmentDetailState>
> = {
  checklist: () => ({ detailChecklist: [] }),
  reminders: () => ({ detailReminders: [] }),
  report: () => ({ detailReport: null }),
  tasks: () => ({ detailTasks: [] }),
  services: () => ({ detailServices: [] }),
  communications: () => ({ detailCommunications: [] }),
};

export function beginAppointmentDetailLoad(): Partial<AppointmentDetailState> {
  return {
    detailLoading: true,
    detailResourceKeys: createDetailResourceKeyState(),
    detailResourceAttemptedKeys: createDetailResourceKeyState(),
    detailResourceLoadingKeys: createDetailResourceKeyState(),
    detailError: "",
  };
}

export function applyLoadedAppointmentDetail(
  current: AppointmentDetailState,
  loaded: {
    detail: AppointmentDetail;
    assignments: PatientAssignment[];
    assignmentsError: string;
  },
  resourceKey: string,
): Partial<AppointmentDetailState> {
  const patch: Partial<AppointmentDetailState> = {
    detail: loaded.detail,
    detailAssignments: loaded.assignments,
    detailError: loaded.assignmentsError || current.detailError,
    detailLoading: false,
  };
  for (const group of APPOINTMENT_DETAIL_RESOURCE_GROUPS) {
    if (current.detailResourceKeys[group] !== resourceKey) {
      Object.assign(patch, EMPTY_DETAIL_RESOURCE_PATCH[group]());
    }
  }
  return patch;
}

export function markAppointmentDetailResourceGroupsRequested(
  current: AppointmentDetailState,
  groups: AppointmentDetailResourceGroup[],
  resourceKey: string,
): Partial<AppointmentDetailState> {
  const detailResourceAttemptedKeys = { ...current.detailResourceAttemptedKeys };
  const detailResourceLoadingKeys = { ...current.detailResourceLoadingKeys };
  for (const group of groups) {
    detailResourceAttemptedKeys[group] = resourceKey;
    detailResourceLoadingKeys[group] = resourceKey;
  }
  return { detailResourceAttemptedKeys, detailResourceLoadingKeys };
}

export function settleAppointmentDetailResourceResults(
  pendingGroups: AppointmentDetailResourceGroup[],
  results: PromiseSettledResult<AppointmentDetailResourcePayload>[],
) {
  const loadedGroups: AppointmentDetailResourceGroup[] = [];
  const detailPatch: Partial<AppointmentDetailState> = {};
  let firstErrorMessage = "";

  for (const [index, result] of results.entries()) {
    const group = pendingGroups[index];
    if (result.status === "fulfilled") {
      const resource = result.value;
      loadedGroups.push(group);
      switch (resource.group) {
        case "checklist":
          detailPatch.detailChecklist = resource.value;
          break;
        case "reminders":
          detailPatch.detailReminders = resource.value;
          break;
        case "report":
          detailPatch.detailReport = resource.value;
          break;
        case "tasks":
          detailPatch.detailTasks = resource.value;
          break;
        case "services":
          detailPatch.detailServices = resource.value;
          break;
        case "communications":
          detailPatch.detailCommunications = resource.value;
          break;
      }
      continue;
    }

    if (!firstErrorMessage) {
      firstErrorMessage = appointmentText(
        "appointments_failed_to_load_extended_appointment_data",
      );
    }
  }

  return { detailPatch, firstErrorMessage, loadedGroups };
}

export function applyAppointmentDetailResourceSettlement(
  current: AppointmentDetailState,
  pendingGroups: AppointmentDetailResourceGroup[],
  settlement: ReturnType<typeof settleAppointmentDetailResourceResults>,
  resourceKey: string,
): Partial<AppointmentDetailState> {
  const patch: Partial<AppointmentDetailState> = { ...settlement.detailPatch };
  const detailResourceLoadingKeys = { ...current.detailResourceLoadingKeys };
  for (const group of pendingGroups) {
    if (detailResourceLoadingKeys[group] === resourceKey) {
      detailResourceLoadingKeys[group] = "";
    }
  }
  patch.detailResourceLoadingKeys = detailResourceLoadingKeys;
  if (settlement.loadedGroups.length > 0) {
    const detailResourceKeys = { ...current.detailResourceKeys };
    for (const group of settlement.loadedGroups) {
      detailResourceKeys[group] = resourceKey;
    }
    patch.detailResourceKeys = detailResourceKeys;
  }
  if (settlement.firstErrorMessage) {
    patch.detailError = settlement.firstErrorMessage;
  }
  return patch;
}

export async function fetchAppointmentDetailWithAssignments(
  selectedId: string,
  canViewNotes: boolean,
  readsCurators: boolean,
  extendedErrorMessage: string,
): Promise<{
  detail: AppointmentDetail;
  assignments: PatientAssignment[];
  assignmentsError: string;
}> {
  const appointmentDetail = localizeBlockedAppointmentTitle(
    await apiFetch<AppointmentDetail>(`/appointments/${selectedId}`),
  );
  let assignments: PatientAssignment[] = [];
  let assignmentsError = "";
  if (!appointmentDetail.is_blocked && canViewNotes && readsCurators) {
    try {
      assignments = await apiFetch<PatientAssignment[]>(
        `/patients/${appointmentDetail.patient_id}/assignments`,
      );
    } catch (assignmentsFailure) {
      if (
        !(
          assignmentsFailure instanceof ApiRequestError &&
          assignmentsFailure.status === 403
        )
      ) {
        assignmentsError = extendedErrorMessage;
      }
    }
  }
  return { detail: appointmentDetail, assignments, assignmentsError };
}

export function useAppointmentDetail({
  detailOpen,
  selectedId,
  detailVersion,
  detailTab,
  isMobile,
  permissions,
}: UseAppointmentDetailOptions) {
  const { appointmentText } = useAppointmentLabels();
  const readsCurators = useAuth().user?.role !== "teamlead_interpreter";
  const { settleAppointmentDetailResourceResults } = useLanguageHelpers();
  const [detailState, dispatchDetailState] = useReducer(
    appointmentDetailReducer,
    undefined,
    createAppointmentDetailState,
  );
  const {
    detailLoading,
    detailError,
    detail,
    detailAssignments,
    detailResourceKeys,
    detailResourceAttemptedKeys,
    detailResourceLoadingKeys,
    detailChecklist,
    detailReminders,
    detailReport,
    detailTasks,
    detailServices,
    detailCommunications,
  } = detailState;
  const detailResourceRequestKeysRef = useRef<Record<AppointmentDetailResourceGroup, string> | null>(null);
  const detailResourceRequestGenerationRef = useRef(0);
  const localizedHelpersRef = useRef({
    appointmentText,
    settleAppointmentDetailResourceResults,
  });
  useEffect(() => {
    localizedHelpersRef.current = {
      appointmentText,
      settleAppointmentDetailResourceResults,
    };
  }, [appointmentText, settleAppointmentDetailResourceResults]);
  const setDetailError = useCallback(
    (nextValue: SetStateAction<string>) => {
      dispatchDetailState((current) => ({
        detailError:
          typeof nextValue === "function"
            ? nextValue(current.detailError)
            : nextValue,
      }));
    },
    [],
  );

  const currentDetailResourceKey = selectedId ? `${selectedId}:${detailVersion}` : "";
  const {
    canViewChecklist,
    canViewCommunications,
    canViewConciergeServices,
    canViewReminders,
    canViewReport,
    canViewTasks,
  } = permissions;
  const selectedDetailIsBlocked =
    Boolean(detail?.is_blocked) && detail?.id === selectedId;
  const requiredDetailResourceGroups = useMemo(
    () =>
      getRequiredAppointmentDetailResourceGroups(
        detailTab,
        isMobile,
        {
          canViewChecklist,
          canViewCommunications,
          canViewConciergeServices,
          canViewReminders,
          canViewReport,
          canViewTasks,
        },
        selectedDetailIsBlocked,
      ),
    [
      canViewChecklist,
      canViewCommunications,
      canViewConciergeServices,
      canViewReminders,
      canViewReport,
      canViewTasks,
      detailTab,
      isMobile,
      selectedDetailIsBlocked,
    ],
  );
  const missingDetailResourceGroups = useMemo(
    () =>
      requiredDetailResourceGroups.filter(
        (group) => detailResourceKeys[group] !== currentDetailResourceKey,
      ),
    [currentDetailResourceKey, detailResourceKeys, requiredDetailResourceGroups],
  );
  const requiresExtendedDetailResources =
    detailOpen && Boolean(selectedId) && requiredDetailResourceGroups.length > 0;
  const detailExtendedLoading =
    requiresExtendedDetailResources &&
    requiredDetailResourceGroups.some(
      (group) =>
        detailResourceLoadingKeys[group] === currentDetailResourceKey,
    );
  const detailExtendedResourcesReady =
    !requiresExtendedDetailResources ||
    areAppointmentDetailResourceGroupsSettled(
      requiredDetailResourceGroups,
      detailResourceKeys,
      detailResourceAttemptedKeys,
      detailResourceLoadingKeys,
      currentDetailResourceKey,
    );
  const detailDefaultAssigneeId = useMemo(
    () =>
      detail ? resolveFollowUpDefaultAssignee(detail, detailAssignments) : "",
    [detail, detailAssignments],
  );

  const resetAppointmentDetailState = useCallback(() => {
    detailResourceRequestKeysRef.current = createDetailResourceKeyState();
    dispatchDetailState(createAppointmentDetailState());
  }, []);

  useEffect(() => {
    detailResourceRequestGenerationRef.current += 1;
    detailResourceRequestKeysRef.current = createDetailResourceKeyState();
    return () => {
      detailResourceRequestGenerationRef.current += 1;
      detailResourceRequestKeysRef.current = createDetailResourceKeyState();
    };
  }, [detailOpen, detailVersion, selectedId]);

  useEffect(() => {
    if (!selectedId || !detailOpen) return;
    let active = true;
    const resourceKey = `${selectedId}:${detailVersion}`;

    async function loadDetail() {
      detailResourceRequestKeysRef.current = createDetailResourceKeyState();
      dispatchDetailState(beginAppointmentDetailLoad());
      try {
        const loaded = await fetchAppointmentDetailWithAssignments(
          selectedId,
          permissions.canViewNotes,
          readsCurators,
          localizedHelpersRef.current.appointmentText(
            "appointments_failed_to_load_extended_appointment_data",
          ),
        );

        if (!active) return;
        dispatchDetailState((current) =>
          applyLoadedAppointmentDetail(current, loaded, resourceKey),
        );
      } catch {
        if (!active) return;
        dispatchDetailState({
          detail: null,
          detailAssignments: [],
          detailChecklist: [],
          detailReminders: [],
          detailReport: null,
          detailTasks: [],
          detailServices: [],
          detailCommunications: [],
          detailError: localizedHelpersRef.current.appointmentText(
            "appointments_failed_to_load_appointment",
          ),
          detailLoading: false,
        });
      }
    }

    void loadDetail();
    return () => {
      active = false;
    };
  }, [
    detailOpen,
    detailVersion,
    permissions.canViewNotes,
    readsCurators,
    selectedId,
  ]);

  const requestExtendedDetailGroups = useCallback(
    (
      pendingGroups: AppointmentDetailResourceGroup[],
      requestKeys: Record<AppointmentDetailResourceGroup, string>,
      resourceKey: string,
      appointmentId: string,
    ) => {
      const requestGeneration = detailResourceRequestGenerationRef.current;
      const nextRequestKeys = { ...requestKeys };
      for (const group of pendingGroups) {
        nextRequestKeys[group] = resourceKey;
      }
      detailResourceRequestKeysRef.current = nextRequestKeys;
      dispatchDetailState((current) =>
        markAppointmentDetailResourceGroupsRequested(
          current,
          pendingGroups,
          resourceKey,
        ),
      );

      void Promise.allSettled(
        pendingGroups.map((group) =>
          fetchAppointmentDetailResourceGroup(group, appointmentId),
        ),
      ).then((results) => {
        if (requestGeneration !== detailResourceRequestGenerationRef.current) {
          return;
        }
        const requestStillCurrent = pendingGroups.some(
          (group) =>
            detailResourceRequestKeysRef.current?.[group] === resourceKey,
        );
        if (!requestStillCurrent) {
          return;
        }

        const settlement =
          localizedHelpersRef.current.settleAppointmentDetailResourceResults(
            pendingGroups,
            results,
          );
        dispatchDetailState((current) =>
          applyAppointmentDetailResourceSettlement(
            current,
            pendingGroups,
            settlement,
            resourceKey,
          ),
        );
      });
    },
    [],
  );

  useEffect(() => {
    if (
      !selectedId ||
      !detailOpen ||
      detailLoading ||
      !detail ||
      !requiresExtendedDetailResources ||
      missingDetailResourceGroups.length === 0
    ) {
      return;
    }

    const requestKeys =
      detailResourceRequestKeysRef.current ?? createDetailResourceKeyState();
    if (!detailResourceRequestKeysRef.current) {
      detailResourceRequestKeysRef.current = requestKeys;
    }
    const pendingGroups = selectUnattemptedAppointmentDetailResourceGroups(
      missingDetailResourceGroups,
      requestKeys,
      currentDetailResourceKey,
    );
    if (pendingGroups.length === 0) {
      return;
    }

    requestExtendedDetailGroups(
      pendingGroups,
      requestKeys,
      currentDetailResourceKey,
      selectedId,
    );
  }, [
    currentDetailResourceKey,
    detail,
    detailLoading,
    detailOpen,
    missingDetailResourceGroups,
    requestExtendedDetailGroups,
    requiresExtendedDetailResources,
    selectedId,
  ]);

  return {
    detailLoading,
    detailError,
    setDetailError,
    detail,
    detailAssignments,
    detailChecklist,
    detailReminders,
    detailReport,
    detailTasks,
    detailServices,
    detailCommunications,
    detailExtendedLoading,
    detailExtendedResourcesReady,
    detailDefaultAssigneeId,
    resetAppointmentDetailState,
  };
}

const LANGUAGE_HELPERS = {
  settleAppointmentDetailResourceResults,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
