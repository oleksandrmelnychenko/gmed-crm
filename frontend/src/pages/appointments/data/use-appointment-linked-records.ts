import { useEffect, useReducer, useRef } from "react";

import { apiFetch } from "@/lib/api";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { normalizeLinkedPreviewPayload } from "@/pages/appointments/model/linked-preview";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { sortLinkedDocuments } from "@/pages/appointments/model/query-builders";
import type {
  AppointmentDetail,
  LinkedDocumentItem,
  LinkedPreviewKind,
  LinkedPreviewPayload,
} from "@/pages/appointments/model/types";
import type { ProviderDetail as ProviderSheetDetail } from "@/pages/providers";

type UseAppointmentLinkedRecordsOptions = {
  detail: AppointmentDetail | null;
  linkedPreviewOpen: boolean;
  linkedPreviewKind: LinkedPreviewKind | null;
  linkedProviderOpen: boolean;
  linkedProviderId: string;
  linkedDocumentsOpen: boolean;
  failedLoadMessage: string;
};

type LinkedRecordsState = {
  linkedPreviewLoading: boolean;
  linkedPreviewError: string;
  linkedPreviewPayload: LinkedPreviewPayload | null;
  linkedProviderDetailLoading: boolean;
  linkedProviderDetailError: string;
  linkedProviderDetail: ProviderSheetDetail | null;
  linkedDocumentsLoading: boolean;
  linkedDocumentsError: string;
  linkedDocumentsItems: LinkedDocumentItem[];
};

type LinkedRecordsPatch =
  | Partial<LinkedRecordsState>
  | ((current: LinkedRecordsState) => Partial<LinkedRecordsState>);

function createLinkedRecordsState(): LinkedRecordsState {
  return {
    linkedPreviewLoading: false,
    linkedPreviewError: "",
    linkedPreviewPayload: null,
    linkedProviderDetailLoading: false,
    linkedProviderDetailError: "",
    linkedProviderDetail: null,
    linkedDocumentsLoading: false,
    linkedDocumentsError: "",
    linkedDocumentsItems: [],
  };
}

function linkedRecordsReducer(
  state: LinkedRecordsState,
  patch: LinkedRecordsPatch,
): LinkedRecordsState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function resolveLinkedPreviewEndpoint(
  linkedPreviewKind: LinkedPreviewKind,
  detail: AppointmentDetail,
  appointmentTextFn: (key: string) => string,
): { endpoint: string; error?: string } {
  if (linkedPreviewKind === "order") {
    if (!detail.order_id) {
      return {
        endpoint: "",
        error: appointmentTextFn(
          "appointments_no_linked_order_for_this_appointment",
        ),
      };
    }
    return { endpoint: `/orders/${detail.order_id}` };
  }
  if (linkedPreviewKind === "provider") {
    if (!detail.provider_id) {
      return {
        endpoint: "",
        error: appointmentTextFn(
          "appointments_no_linked_provider_for_this_appointment",
        ),
      };
    }
    return { endpoint: `/providers/${detail.provider_id}` };
  }
  if (linkedPreviewKind === "documents") {
    return {
      endpoint: `/documents?appointment_id=${detail.id}&patient_id=${detail.patient_id}`,
    };
  }
  return {
    endpoint: "",
    error: appointmentTextFn("appointments_failed_to_load_linked_records"),
  };
}

export function useAppointmentLinkedRecords({
  detail,
  linkedPreviewOpen,
  linkedPreviewKind,
  linkedProviderOpen,
  linkedProviderId,
  linkedDocumentsOpen,
  failedLoadMessage,
}: UseAppointmentLinkedRecordsOptions) {
  const { appointmentText } = useAppointmentLabels();
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const localizedRef = useRef({
    appointmentText,
    appointmentActionErrorMessage,
    failedLoadMessage,
  });
  useEffect(() => {
    localizedRef.current = {
      appointmentText,
      appointmentActionErrorMessage,
      failedLoadMessage,
    };
  }, [appointmentActionErrorMessage, appointmentText, failedLoadMessage]);
  const [linkedRecordsState, dispatchLinkedRecordsState] = useReducer(
    linkedRecordsReducer,
    undefined,
    createLinkedRecordsState,
  );
  const {
    linkedPreviewLoading,
    linkedPreviewError,
    linkedPreviewPayload,
    linkedProviderDetailLoading,
    linkedProviderDetailError,
    linkedProviderDetail,
    linkedDocumentsLoading,
    linkedDocumentsError,
    linkedDocumentsItems,
  } = linkedRecordsState;

  useEffect(() => {
    if (!linkedPreviewOpen || !linkedPreviewKind || !detail) {
      dispatchLinkedRecordsState({
        linkedPreviewLoading: false,
        linkedPreviewError: "",
        linkedPreviewPayload: null,
      });
      return;
    }

    const currentDetail = detail;
    const currentKind = linkedPreviewKind;
    let active = true;

    async function loadLinkedPreview() {
      dispatchLinkedRecordsState({
        linkedPreviewLoading: true,
        linkedPreviewError: "",
        linkedPreviewPayload: null,
      });

      const resolved = resolveLinkedPreviewEndpoint(
        currentKind,
        currentDetail,
        localizedRef.current.appointmentText,
      );
      if (resolved.error || !resolved.endpoint) {
        if (!active) return;
        dispatchLinkedRecordsState({
          linkedPreviewError:
            resolved.error ??
            localizedRef.current.appointmentText(
              "appointments_failed_to_load_linked_records",
            ),
          linkedPreviewLoading: false,
        });
        return;
      }

      try {
        const payload = await apiFetch<unknown>(resolved.endpoint);
        if (!active) return;
        dispatchLinkedRecordsState({
          linkedPreviewPayload: normalizeLinkedPreviewPayload(payload),
          linkedPreviewLoading: false,
        });
      } catch (error) {
        if (!active) return;
        dispatchLinkedRecordsState({
          linkedPreviewError:
            localizedRef.current.appointmentActionErrorMessage(
              error,
              localizedRef.current.appointmentText(
                "appointments_failed_to_load_linked_records",
              ),
            ),
          linkedPreviewLoading: false,
        });
      }
    }

    void loadLinkedPreview();
    return () => {
      active = false;
    };
  }, [detail, linkedPreviewKind, linkedPreviewOpen]);

  useEffect(() => {
    if (!linkedProviderOpen || !linkedProviderId) {
      dispatchLinkedRecordsState({
        linkedProviderDetailLoading: false,
        linkedProviderDetailError: "",
        linkedProviderDetail: null,
      });
      return;
    }

    let active = true;
    dispatchLinkedRecordsState({
      linkedProviderDetailLoading: true,
      linkedProviderDetailError: "",
    });

    void apiFetch<ProviderSheetDetail>(`/providers/${linkedProviderId}`)
      .then((providerDetail) => {
        if (!active) return;
        dispatchLinkedRecordsState({
          linkedProviderDetail: providerDetail,
          linkedProviderDetailLoading: false,
        });
      })
      .catch((error) => {
        if (!active) return;
        dispatchLinkedRecordsState({
          linkedProviderDetail: null,
          linkedProviderDetailError:
            localizedRef.current.appointmentActionErrorMessage(
              error,
              localizedRef.current.failedLoadMessage,
            ),
          linkedProviderDetailLoading: false,
        });
      });

    return () => {
      active = false;
    };
  }, [linkedProviderId, linkedProviderOpen]);

  useEffect(() => {
    if (!linkedDocumentsOpen || !detail?.id || !detail.patient_id) {
      dispatchLinkedRecordsState({
        linkedDocumentsLoading: false,
        linkedDocumentsError: "",
        linkedDocumentsItems: [],
      });
      return;
    }

    let active = true;
    dispatchLinkedRecordsState({
      linkedDocumentsLoading: true,
      linkedDocumentsError: "",
    });

    void apiFetch<LinkedDocumentItem[]>(
      `/documents?appointment_id=${detail.id}&patient_id=${detail.patient_id}`,
    )
      .then((items) => {
        if (!active) return;
        const patientScoped = items.filter(
          (item) => item.patient_id === detail.patient_id,
        );
        dispatchLinkedRecordsState({
          linkedDocumentsItems: sortLinkedDocuments(patientScoped),
          linkedDocumentsLoading: false,
        });
      })
      .catch((error) => {
        if (!active) return;
        dispatchLinkedRecordsState({
          linkedDocumentsItems: [],
          linkedDocumentsError:
            localizedRef.current.appointmentActionErrorMessage(
              error,
              localizedRef.current.failedLoadMessage,
            ),
          linkedDocumentsLoading: false,
        });
      });

    return () => {
      active = false;
    };
  }, [detail?.id, detail?.patient_id, linkedDocumentsOpen]);

  return {
    linkedPreviewLoading,
    linkedPreviewError,
    linkedPreviewPayload,
    linkedProviderDetailLoading,
    linkedProviderDetailError,
    linkedProviderDetail,
    linkedDocumentsLoading,
    linkedDocumentsError,
    linkedDocumentsItems,
  };
}
