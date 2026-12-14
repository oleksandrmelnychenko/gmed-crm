import { useAppointmentLinkedPatient } from "@/pages/appointments/data/use-appointment-linked-patient";
import { useAppointmentLinkedPatientAssignment } from "@/pages/appointments/data/use-appointment-linked-patient-assignment";
import { useAppointmentLinkedRecords } from "@/pages/appointments/data/use-appointment-linked-records";
import type { AppointmentDetail } from "@/pages/appointments/model/types";
import { useAppointmentLinkedSheetState } from "@/pages/appointments/ui/hooks/use-appointment-linked-sheet-state";
import {
  preloadLinkedDocumentsSheet,
  preloadLinkedPatientSheet,
  preloadLinkedProviderSheet,
  preloadLinkedRecordsSheet,
} from "@/pages/appointments/ui/sheets/linked-sheet-layers";

type UseAppointmentLinkedLayersParams = {
  detail: AppointmentDetail | null;
  canViewAssignments: boolean;
  canManageAssignments: boolean;
  failedLoadMessage: string;
  failedAssignMessage: string;
  staffGo: (to: string) => void;
};

export function useAppointmentLinkedLayers({
  detail,
  canViewAssignments,
  canManageAssignments,
  failedLoadMessage,
  failedAssignMessage,
  staffGo,
}: UseAppointmentLinkedLayersParams) {
  const {
    linkedPreviewOpen,
    linkedPreviewKind,
    linkedPreviewLabel,
    linkedPatientOpen,
    linkedPatientId,
    linkedPatientVersion,
    linkedProviderOpen,
    linkedProviderId,
    linkedDocumentsOpen,
    refreshLinkedPatient,
    resetLinkedSheetState,
    openLinkedPreview,
    handleLinkedPreviewOpenChange,
    handleLinkedPatientOpenChange,
    handleLinkedProviderOpenChange,
    handleLinkedDocumentsOpenChange,
  } = useAppointmentLinkedSheetState({
    detailId: detail?.id ?? null,
    detailPatientId: detail?.patient_id ?? null,
    detailOrderId: detail?.order_id ?? null,
    detailProviderId: detail?.provider_id ?? null,
    staffGo,
    preloadPatientSheet: preloadLinkedPatientSheet,
    preloadProviderSheet: preloadLinkedProviderSheet,
    preloadDocumentsSheet: preloadLinkedDocumentsSheet,
    preloadLinkedRecordsSheet,
  });

  const {
    linkedPatientDetailLoading,
    linkedPatientDetailError,
    linkedPatientDetail,
    linkedPatientAssignments,
    linkedPatientAssignableStaff,
  } = useAppointmentLinkedPatient({
    linkedPatientOpen,
    linkedPatientId,
    linkedPatientVersion,
    canViewAssignments,
    canManageAssignments,
    failedLoadMessage,
  });

  const {
    linkedPatientSelectedAssignee,
    setLinkedPatientSelectedAssignee,
    linkedPatientAssignmentBusy,
    linkedPatientAssignmentError,
    handleAssignLinkedPatient,
  } = useAppointmentLinkedPatientAssignment({
    linkedPatientDetailId: linkedPatientDetail?.id ?? null,
    failedAssignMessage,
    onAssigned: refreshLinkedPatient,
  });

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
  } = useAppointmentLinkedRecords({
    detail,
    linkedPreviewOpen,
    linkedPreviewKind,
    linkedProviderOpen,
    linkedProviderId,
    linkedDocumentsOpen,
    failedLoadMessage,
  });

  return {
    openLinkedPreview,
    resetLinkedSheetState,
    linkedPatient: {
      open: linkedPatientOpen,
      onOpenChange: handleLinkedPatientOpenChange,
      detail: linkedPatientDetail,
      detailBusy: linkedPatientDetailLoading,
      detailError: linkedPatientDetailError,
      canViewAssignments,
      assignments: linkedPatientAssignments,
      assignableStaff: linkedPatientAssignableStaff,
      selectedAssignee: linkedPatientSelectedAssignee,
      assignmentBusy: linkedPatientAssignmentBusy,
      assignmentError: linkedPatientAssignmentError,
      onAssigneeChange: setLinkedPatientSelectedAssignee,
      onAssign: handleAssignLinkedPatient,
      onRefresh: refreshLinkedPatient,
    },
    linkedProvider: {
      open: linkedProviderOpen,
      onOpenChange: handleLinkedProviderOpenChange,
      detail: linkedProviderDetail,
      loading: linkedProviderDetailLoading,
      error: linkedProviderDetailError,
    },
    linkedDocuments: {
      open: linkedDocumentsOpen,
      onOpenChange: handleLinkedDocumentsOpenChange,
      loading: linkedDocumentsLoading,
      error: linkedDocumentsError,
      items: linkedDocumentsItems,
    },
    linkedPreview: {
      open: linkedPreviewOpen,
      onOpenChange: handleLinkedPreviewOpenChange,
      label: linkedPreviewLabel,
      loading: linkedPreviewLoading,
      error: linkedPreviewError,
      payload: linkedPreviewPayload,
      kind: linkedPreviewKind,
    },
  };
}
