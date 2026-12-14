import type { Dispatch, SetStateAction } from "react";

import { toneForStatus } from "@/components/ui-shell";
import {
  formatEnumLabelFromKeys,
  useLanguageBound,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import {
  formatPortalDate,
  type PortalAppointmentItem,
  type PortalFeedbackItem,
  type PortalFeedbackSummary,
} from "@/pages/patients/model/portal-shared";

import { blankFeedbackForm } from "./feedback-model";
import type {
  FeedbackFormState,
  PatientAppointmentOption,
  PatientOption,
} from "./types";

export const FEEDBACK_SCALE_IDS = {
  overall: "feedback-scale-overall",
  nps: "feedback-scale-nps",
} as const;

export const FEEDBACK_DEFAULT_FROZEN_COLUMNS = ["patient"];
export const FEEDBACK_DEFAULT_HIDDEN_COLUMNS = [
  "comments",
  "improvement_notes",
  "internal_note",
  "review_note",
];
export const FEEDBACK_MAX_FROZEN_COLUMNS = 2;
export const FEEDBACK_STATUSES = ["submitted", "reviewed", "archived"];
export const FEEDBACK_SOURCES = ["patient_portal", "staff_capture"];
export const FEEDBACK_REALTIME_EVENTS = [
  "feedback.submitted",
  "feedback.reviewed",
] as const;
export const SCORE_NOT_RATED = "__none__";

export type SetFeedbackForm = Dispatch<SetStateAction<FeedbackFormState>>;
export type StatePatch<TState> =
  | Partial<TState>
  | ((current: TState) => Partial<TState>);

export type PatientFeedbackWorkspaceState = {
  feedback: PortalFeedbackItem[];
  appointments: PortalAppointmentItem[];
  form: FeedbackFormState;
  sentForm: FeedbackFormState | null;
  loading: boolean;
  refreshing: boolean;
  submitting: boolean;
  error: string;
  notice: string;
  version: number;
  activeFeedbackId: string;
};

export type StaffFeedbackWorkspaceState = {
  feedback: PortalFeedbackItem[];
  summary: PortalFeedbackSummary | null;
  patients: PatientOption[];
  patientAppointments: PatientAppointmentOption[];
  form: FeedbackFormState;
  selectedPatientId: string;
  loading: boolean;
  refreshing: boolean;
  submitting: boolean;
  reviewBusy: boolean;
  error: string;
  loadFailed: boolean;
  loaded: boolean;
  notice: string;
  version: number;
  activeReview: PortalFeedbackItem | null;
  reviewStatus: string;
  reviewNote: string;
  captureOpen: boolean;
};

export function applyStatePatch<TState>(
  state: TState,
  patch: StatePatch<TState>,
): TState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function createPatientFeedbackWorkspaceState(): PatientFeedbackWorkspaceState {
  return {
    feedback: [],
    appointments: [],
    form: blankFeedbackForm(),
    sentForm: null,
    loading: true,
    refreshing: false,
    submitting: false,
    error: "",
    notice: "",
    version: 0,
    activeFeedbackId: "",
  };
}

export function createStaffFeedbackWorkspaceState(): StaffFeedbackWorkspaceState {
  return {
    feedback: [],
    summary: null,
    patients: [],
    patientAppointments: [],
    form: blankFeedbackForm(),
    selectedPatientId: "",
    loading: true,
    refreshing: false,
    submitting: false,
    reviewBusy: false,
    error: "",
    loadFailed: false,
    loaded: false,
    notice: "",
    version: 0,
    activeReview: null,
    reviewStatus: "reviewed",
    reviewNote: "",
    captureOpen: false,
  };
}

const FEEDBACK_STATUS_LABEL_KEYS = {
  submitted: "feedback_status_submitted",
  reviewed: "feedback_status_reviewed",
  archived: "feedback_status_archived",
} as const satisfies Partial<Record<string, TranslationKey>>;

const FEEDBACK_SOURCE_LABEL_KEYS = {
  patient_portal: "feedback_source_patient_portal",
  staff_capture: "feedback_source_staff_capture",
} as const satisfies Partial<Record<string, TranslationKey>>;

const FEEDBACK_TREATMENT_SUCCESS_LABEL_KEYS = {
  yes: "feedback_treatment_success_yes",
  partial: "feedback_treatment_success_partial",
  no: "feedback_treatment_success_no",
} as const satisfies Partial<Record<string, TranslationKey>>;

export function feedbackReviewStatusLabel(status: string, translations: Translations) {
  return formatEnumLabelFromKeys(status, FEEDBACK_STATUS_LABEL_KEYS, translations);
}

export function feedbackStatusTone(status: string) {
  if (status === "reviewed") return "success";
  if (status === "submitted") return "warning";
  if (status === "archived") return "neutral";
  return toneForStatus(status);
}

export function feedbackSourceDisplay(
  source: string | null | undefined,
  translations: Translations,
) {
  return formatEnumLabelFromKeys(source, FEEDBACK_SOURCE_LABEL_KEYS, translations);
}

export function treatmentSuccessLabel(
  value: string | null | undefined,
  translations: Translations,
) {
  return formatEnumLabelFromKeys(value, FEEDBACK_TREATMENT_SUCCESS_LABEL_KEYS, translations);
}

export function appointmentOptionLabel(item: PatientAppointmentOption) {
  return [formatPortalDate(item.date), item.title, item.provider_name, item.doctor_name]
    .filter(Boolean)
    .join(" - ");
}

export function buildFeedbackTableDictionary(t: Translations) {
  return {
    table_filter: t.table_filter,
    table_filter_search_fields: t.table_filter_search_fields,
    table_filter_no_fields: t.table_filter_no_fields,
    table_filter_remove: t.table_filter_remove,
    table_filter_value: t.table_filter_value,
    table_sort_add: t.table_sort_add,
    table_sort_clear: t.table_sort_clear,
    table_sort_ascending: t.table_sort_ascending,
    table_sort_descending: t.table_sort_descending,
    table_sort_move_up: t.table_sort_move_up,
    table_sort_move_down: t.table_sort_move_down,
    table_columns: t.table_columns,
    table_columns_search: t.table_columns_search,
    table_columns_show_all: t.table_columns_show_all,
    table_columns_hide_all: t.table_columns_hide_all,
    table_columns_required: t.table_columns_required,
    table_columns_freeze: t.table_columns_freeze,
    table_columns_unfreeze: t.table_columns_unfreeze,
    table_columns_frozen: t.table_columns_frozen,
    table_columns_freeze_limit: t.table_columns_freeze_limit,
    table_density: t.table_density,
    table_density_comfortable: t.table_density_comfortable,
    table_density_compact: t.table_density_compact,
    table_density_condensed: t.table_density_condensed,
    table_actions: t.common_actions,
    common_reset: t.common_reset,
    common_remove: t.common_remove,
    common_clear_all: t.common_clear,
    common_yes: t.common_yes,
    common_no: t.common_no,
    filter_op_contains: t.filter_op_contains,
    filter_op_does_not_contain: t.filter_op_does_not_contain,
    filter_op_is_empty: t.filter_op_is_empty,
    filter_op_is_not_empty: t.filter_op_is_not_empty,
    filter_op_is: t.filter_op_is,
    filter_op_is_not: t.filter_op_is_not,
    filter_op_is_any_of: t.filter_op_is_any_of,
    filter_op_is_none_of: t.filter_op_is_none_of,
    filter_op_before: t.filter_op_before,
    filter_op_after: t.filter_op_after,
    filter_op_between: t.filter_op_between,
    filter_op_last_n_days: t.filter_op_last_n_days,
    filter_op_equals: t.filter_op_equals,
  };
}

export function buildFeedbackColumnGroups(t: Translations) {
  return {
    identity: t.feedback_group_identity,
    feedback: t.feedback_group_feedback,
    treatment: t.feedback_group_treatment,
    scores: t.feedback_group_scores,
    audit: t.feedback_group_audit,
  };
}

const FEEDBACK_LANGUAGE_HELPERS = {
  appointmentOptionLabel,
};

export function useFeedbackLanguageHelpers() {
  return useLanguageBound(FEEDBACK_LANGUAGE_HELPERS);
}
