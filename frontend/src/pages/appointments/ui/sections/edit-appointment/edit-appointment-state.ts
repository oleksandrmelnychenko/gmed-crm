import type { SetStateAction } from "react";

import { buildEditAppointmentForm } from "@/pages/appointments/model/form-factories";
import { defaultEditAppointmentRecurrenceScope } from "@/pages/appointments/model/edit-payload";
import type { VisitOrderPeriod } from "@/pages/appointments/model/visit-date-warnings";
import type {
  AppointmentDetail,
  AppointmentFormState,
  AppointmentListItem,
  AppointmentPermissions,
  AppointmentRecurringActionScope,
  ConflictSummary,
  DoctorOption,
  InterpreterOption,
  ProviderSummary,
  StaffOption,
} from "@/pages/appointments/model/types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

export type EditAppointmentSectionProps = {
  detail: AppointmentDetail;
  appointments: AppointmentListItem[];
  providers: ProviderSummary[];
  providersError?: string;
  taxonomyNodes: ProviderTaxonomyNode[];
  staff: StaffOption[];
  interpreters: InterpreterOption[];
  permissions?: Pick<
    AppointmentPermissions,
    "canEditSchedule" | "canManageStatus" | "canManageChecklist"
  >;
  currentUserId?: string;
  currentUserRole?: string;
  orderPeriod?: VisitOrderPeriod | null;
  showSummary?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  onSaved: (notice: string) => void;
};

export type EditAppointmentSectionState = {
  form: AppointmentFormState;
  recurrenceScope: AppointmentRecurringActionScope;
  doctors: DoctorOption[];
  conflicts: ConflictSummary | null;
  error: string;
  busy: boolean;
};

export type EditAppointmentOpenSnapshot = {
  form: AppointmentFormState;
  recurrenceScope: AppointmentRecurringActionScope;
};

export type EditAppointmentSectionAction =
  | { type: "patch"; value: Partial<EditAppointmentSectionState> }
  | {
      type: "update";
      updater: (state: EditAppointmentSectionState) => EditAppointmentSectionState;
    };

export function createEditAppointmentSectionState(
  detail: AppointmentDetail,
): EditAppointmentSectionState {
  return {
    form: buildEditAppointmentForm(detail),
    recurrenceScope: defaultEditAppointmentRecurrenceScope(),
    doctors: [],
    conflicts: null,
    error: "",
    busy: false,
  };
}

export function editAppointmentSectionReducer(
  state: EditAppointmentSectionState,
  action: EditAppointmentSectionAction,
): EditAppointmentSectionState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    default:
      return state;
  }
}

export function createEditAppointmentFieldAction<K extends keyof EditAppointmentSectionState>(
  field: K,
  value: SetStateAction<EditAppointmentSectionState[K]>,
): EditAppointmentSectionAction {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (
              current: EditAppointmentSectionState[K],
            ) => EditAppointmentSectionState[K])(currentValue)
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}

export function resolveStateAction<T>(value: SetStateAction<T>, current: T) {
  return typeof value === "function"
    ? (value as (currentValue: T) => T)(current)
    : value;
}

export function defaultProviderTaxonomyNodeId(provider: ProviderSummary | null | undefined) {
  return (
    provider?.taxonomy_node_id?.trim() ||
    provider?.taxonomy_node_ids?.find((value) => value.trim()) ||
    provider?.taxonomy_path?.at(-1)?.id?.trim() ||
    ""
  );
}
