import { Suspense, lazy, useMemo, type ComponentProps } from "react";

import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { useLang } from "@/lib/i18n";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import { useAppointmentFormatters } from "@/pages/appointments/model/runtime-formatters";
import type {
  AppointmentFormState,
  AppointmentListItem,
  InterpreterOption,
  LinkedPreviewKind,
  PatientSummary,
  ProviderSummary,
  StaffOption,
} from "@/pages/appointments/model/types";
import type { QuickCreateState } from "@/pages/appointments/ui/hooks/use-appointment-page-actions";
import { CreateSheetLayer } from "@/pages/appointments/ui/sheets/create-sheet-layer";
import {
  LinkedDocumentsSheetLayer,
  LinkedPatientSheetLayer,
  LinkedProviderSheetLayer,
  LinkedRecordsSheetLayer,
} from "@/pages/appointments/ui/sheets/linked-sheet-layers";
import { MobileDetailSheet } from "@/pages/appointments/ui/sheets/mobile-detail-sheet";
import type { AppointmentMobileDetailSheetContentProps } from "@/pages/appointments/ui/sheets/mobile-detail-sheet-content";
import type { PatientsDictionary } from "@/pages/patients";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

const loadAppointmentQuickCreate = () =>
  import("@/pages/appointments/ui/scheduler/appointment-quick-create");

const LazyAppointmentQuickCreate = lazy(async () => {
  const mod = await loadAppointmentQuickCreate();
  return { default: mod.AppointmentQuickCreate };
});

const NOOP = () => undefined;

type LinkedPatientProps = Omit<
  ComponentProps<typeof LinkedPatientSheetLayer>,
  | "dictionary"
  | "detailControls"
  | "onOpenOrders"
  | "onOpenAppointments"
  | "onOpenContracts"
  | "onOpenDocuments"
> & {
  canViewAssignments: boolean;
};

type LinkedProviderProps = Omit<
  ComponentProps<typeof LinkedProviderSheetLayer>,
  "fallbackTitle" | "formatDateTimeLabel"
>;

type LinkedDocumentsProps = Omit<
  ComponentProps<typeof LinkedDocumentsSheetLayer>,
  "formatDateTime"
>;

type LinkedPreviewProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  label: string;
  loading: boolean;
  error: string;
  payload: ComponentProps<typeof LinkedRecordsSheetLayer>["payload"];
  kind: LinkedPreviewKind | null;
};

export type AppointmentsOverlayLayersProps = {
  createOpen: boolean;
  createSeed: AppointmentFormState;
  createDraft: AppointmentFormState | null;
  appointments: AppointmentListItem[];
  patients: PatientSummary[];
  providers: ProviderSummary[];
  providersError?: string;
  providersLoading: boolean;
  taxonomyNodes: ProviderTaxonomyNode[];
  interpreters: InterpreterOption[];
  staff: StaffOption[];
  userId?: string;
  userRole?: string;
  onCreateOpenChange: (open: boolean) => void;
  onCreateDraftChange: (draft: AppointmentFormState) => void;
  onCreateDraftDiscard: () => void;
  onCreated: (payload: { id?: string; notice: string }) => void;
  onPlannedNext: () => void;
  linkedPatient: LinkedPatientProps;
  linkedProvider: LinkedProviderProps;
  linkedDocuments: LinkedDocumentsProps;
  linkedPreview: LinkedPreviewProps;
  isMobile: boolean;
  detailOpen: boolean;
  shouldRenderDetailSheetContent: boolean;
  onMobileDetailOpenChange: (open: boolean) => void;
  mobileDetailProps: AppointmentMobileDetailSheetContentProps;
  pendingCancellationOpen: boolean;
  cancellationTitle: string;
  cancellationMessage: string;
  actionBusy: string;
  onDismissPendingCancellation: () => void;
  onConfirmPendingCancellation: () => void;
  quickCreate: QuickCreateState | null;
  onCloseQuickCreate: () => void;
  onQuickCreateCreated: (notice?: string) => void;
  onQuickCreateMore: (form: AppointmentFormState) => void;
  onQuickCreateTask?: (form: AppointmentFormState) => void;
};

export function AppointmentsOverlayLayers({
  createOpen,
  createSeed,
  createDraft,
  appointments,
  patients,
  providers,
  providersError,
  providersLoading,
  taxonomyNodes,
  interpreters,
  staff,
  userId,
  userRole,
  onCreateOpenChange,
  onCreateDraftChange,
  onCreateDraftDiscard,
  onCreated,
  onPlannedNext,
  linkedPatient,
  linkedProvider,
  linkedDocuments,
  linkedPreview,
  isMobile,
  detailOpen,
  shouldRenderDetailSheetContent,
  onMobileDetailOpenChange,
  mobileDetailProps,
  pendingCancellationOpen,
  cancellationTitle,
  cancellationMessage,
  actionBusy,
  onDismissPendingCancellation,
  onConfirmPendingCancellation,
  quickCreate,
  onCloseQuickCreate,
  onQuickCreateCreated,
  onQuickCreateMore,
  onQuickCreateTask,
}: AppointmentsOverlayLayersProps) {
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const { appointmentText } = useAppointmentLabels();
  const { formatAppointmentDateTimeLabel: formatDateTimeLabel } =
    useAppointmentFormatters();
  const { canViewAssignments, ...linkedPatientRest } = linkedPatient;
  const linkedPatientDetailControls = useMemo(
    () => ({
      canCreateEdit: false,
      canViewAssignments,
      canManageAssignments: false,
      hideFooterActions: true,
      hideWorkspaceActions: true,
    }),
    [canViewAssignments],
  );

  return (
    <>
      <CreateSheetLayer
        open={createOpen}
        title={tr.appointments_new}
        loadingLabel={appointmentText("appointments_loading_appointment_form")}
        seed={createSeed}
        draft={createDraft}
        appointments={appointments}
        patients={patients}
        providers={providers}
        providersError={providersError}
        providersLoading={providersLoading}
        taxonomyNodes={taxonomyNodes}
        interpreters={interpreters}
        staff={staff}
        userId={userId}
        userRole={userRole}
        onOpenChange={onCreateOpenChange}
        onDraftChange={onCreateDraftChange}
        onDraftDiscard={onCreateDraftDiscard}
        onCreated={onCreated}
        onPlannedNext={onPlannedNext}
      />

      <LinkedPatientSheetLayer
        {...linkedPatientRest}
        dictionary={tr as unknown as PatientsDictionary}
        detailControls={linkedPatientDetailControls}
        onOpenOrders={NOOP}
        onOpenAppointments={NOOP}
        onOpenContracts={NOOP}
        onOpenDocuments={NOOP}
      />

      <LinkedProviderSheetLayer
        {...linkedProvider}
        fallbackTitle={t.providers_detail}
        formatDateTimeLabel={formatDateTimeLabel}
      />

      <LinkedDocumentsSheetLayer
        {...linkedDocuments}
        formatDateTime={formatDateTimeLabel}
      />

      <LinkedRecordsSheetLayer
        open={linkedPreview.open}
        onOpenChange={linkedPreview.onOpenChange}
        title={
          linkedPreview.label || appointmentText("appointments_linked_records")
        }
        loading={linkedPreview.loading}
        error={linkedPreview.error}
        payload={linkedPreview.payload}
        kind={linkedPreview.kind}
      />

      {isMobile ? (
        <MobileDetailSheet
          open={detailOpen}
          onOpenChange={onMobileDetailOpenChange}
          shouldRenderContent={shouldRenderDetailSheetContent}
          title={tr.appointments_title}
          loadingLabel={appointmentText("appointments_loading_detail_workspace")}
          {...mobileDetailProps}
        />
      ) : null}

      <DirtyDismissConfirmDialog
        open={pendingCancellationOpen}
        title={cancellationTitle}
        message={cancellationMessage}
        cancelLabel={appointmentText("appointments_cancel_confirmation_keep")}
        confirmLabel={appointmentText("appointments_cancel_confirmation_action")}
        destructive
        confirmDisabled={Boolean(actionBusy)}
        onCancel={onDismissPendingCancellation}
        onConfirm={onConfirmPendingCancellation}
      />

      {quickCreate ? (
        <Suspense fallback={null}>
          <LazyAppointmentQuickCreate
            key={`${quickCreate.seed.date}-${quickCreate.seed.timeStart}`}
            seed={quickCreate.seed}
            anchor={quickCreate.anchor}
            patients={patients}
            lang={lang}
            onClose={onCloseQuickCreate}
            onCreated={onQuickCreateCreated}
            onMore={onQuickCreateMore}
            onTask={onQuickCreateTask}
          />
        </Suspense>
      ) : null}
    </>
  );
}
