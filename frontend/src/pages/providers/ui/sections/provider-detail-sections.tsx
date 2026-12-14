import { lazy, Suspense, type ReactNode } from "react";

import type { CompanyProviderFinancialSummary } from "@/pages/company-finance/types";

import type {
  DoctorRelationship,
  DoctorSummary,
  ProviderDetail,
  ProviderPermissions,
  ProviderStaff,
  ProviderStaffRoleItem,
  ProviderTaxonomyNode,
  ServiceItem,
} from "../../model/types";
import { Banner } from "../shared/provider-basic-primitives";
import { DoctorSection } from "./provider-doctors-section";
import { InteractionHistorySection } from "./provider-interaction-history-section";
import { LinkedPatientsSection } from "./provider-linked-patients-section";
import { ProviderOverviewSection } from "./provider-overview-section";
import { ServiceSection } from "./provider-services-section";
import { ProviderSheetHero } from "./provider-sheet-hero";
import { StaffSection } from "./provider-staff-section";

const LazyProviderDocumentsSection = lazy(() =>
  import("../provider-documents-section").then((mod) => ({
    default: mod.ProviderDocumentsSection,
  })),
);

const LazyLinkedTasksSection = lazy(() =>
  import("@/pages/concierge/linked-tasks-section").then((mod) => ({
    default: mod.LinkedTasksSection,
  })),
);

export type ProviderDetailSectionsProps = {
  detail: ProviderDetail;
  detailError: string;
  providerError: string;
  providerActionBusy: string | null;
  permissions: ProviderPermissions;
  canViewTaskManager: boolean;
  canListDocuments: boolean;
  canManagePeople: boolean;
  financialSummary: CompanyProviderFinancialSummary | null;
  financialSummaryBusy: boolean;
  financialSummaryError: string;
  onOpenFinancialStatement?: () => void;
  onActivate: () => Promise<void>;
  onDeactivate: () => Promise<void>;
  onDelete: () => void;
  onEdit?: () => void;
  onOpenProvider: (providerId: string) => void;
  doctorBusy: boolean;
  relationshipBusy: boolean;
  onNewDoctor: () => void;
  onOpenDoctor: (doctor: DoctorSummary) => void;
  onEditDoctor: (doctor: DoctorSummary) => void;
  onDeleteDoctor: (doctorId: string, doctorName: string) => void;
  onNewRelationship: (sourceDoctorId: string) => void;
  onEditRelationship: (sourceDoctorId: string, relationship: DoctorRelationship) => void;
  onDeleteRelationship: (sourceDoctorId: string, relationshipId: string, doctorName: string) => void;
  staffBusy: boolean;
  staffRoles: ProviderStaffRoleItem[];
  onManageStaffRoles?: () => void;
  onNewStaff: () => void;
  onOpenStaff: (staff: ProviderStaff) => void;
  onEditStaff: (staff: ProviderStaff) => void;
  onDeleteStaff: (staffId: string, staffName: string) => void;
  serviceBusy: boolean;
  taxonomyNodes: ProviderTaxonomyNode[];
  onNewService: () => void;
  onEditService: (service: ServiceItem) => void;
  onDeleteService: (serviceId: string, serviceName: string) => void;
  profileSlot: ReactNode;
  documentsBeforeProfile?: boolean;
};

export function ProviderDetailSections(props: ProviderDetailSectionsProps) {
  const {
    detail,
    detailError,
    providerError,
    providerActionBusy,
    permissions,
    canViewTaskManager,
    canListDocuments,
    canManagePeople,
    financialSummary,
    financialSummaryBusy,
    financialSummaryError,
    onOpenFinancialStatement,
    onActivate,
    onDeactivate,
    onDelete,
    onEdit,
    onOpenProvider,
    doctorBusy,
    relationshipBusy,
    onNewDoctor,
    onOpenDoctor,
    onEditDoctor,
    onDeleteDoctor,
    onNewRelationship,
    onEditRelationship,
    onDeleteRelationship,
    staffBusy,
    staffRoles,
    onManageStaffRoles,
    onNewStaff,
    onOpenStaff,
    onEditStaff,
    onDeleteStaff,
    serviceBusy,
    taxonomyNodes,
    onNewService,
    onEditService,
    onDeleteService,
    profileSlot,
  } = props;
  const documentsBeforeProfile = props.documentsBeforeProfile ?? false;
  const nonMedicalDocuments =
    canListDocuments && detail.provider_type !== "medical" ? (
      <Suspense fallback={null}>
        <LazyProviderDocumentsSection
          detail={detail}
          canManage={permissions.canManageRegistry}
        />
      </Suspense>
    ) : null;

  return (
    <div className="space-y-3 rounded-xl p-4">
      {detailError ? <Banner tone="error">{detailError}</Banner> : null}
      {providerError ? <Banner tone="error">{providerError}</Banner> : null}

      <ProviderSheetHero
        detail={detail}
        providerActionBusy={providerActionBusy}
        permissions={permissions}
        onActivate={onActivate}
        onDeactivate={onDeactivate}
        onDelete={onDelete}
        onEdit={onEdit}
      />

      {canViewTaskManager ? (
        <Suspense fallback={null}>
          <LazyLinkedTasksSection providerId={detail.id} />
        </Suspense>
      ) : null}

      <ProviderOverviewSection
        detail={detail}
        financialSummary={financialSummary}
        financialSummaryBusy={financialSummaryBusy}
        financialSummaryError={financialSummaryError}
        onOpenFinancialStatement={onOpenFinancialStatement}
        onOpenPatients={() =>
          window.open(`/patients?provider=${detail.id}`, "_blank", "noopener,noreferrer")
        }
        onOpenAppointments={() =>
          window.open(`/appointments?provider=${detail.id}`, "_blank", "noopener,noreferrer")
        }
      />

      {documentsBeforeProfile ? nonMedicalDocuments : null}
      {profileSlot}
      {!documentsBeforeProfile ? nonMedicalDocuments : null}

      <DoctorSection
        detail={detail}
        busy={doctorBusy}
        relationshipBusy={relationshipBusy}
        canManage={canManagePeople}
        onOpenProvider={onOpenProvider}
        onNew={onNewDoctor}
        onOpen={onOpenDoctor}
        onEdit={onEditDoctor}
        onDelete={onDeleteDoctor}
        onNewRelationship={onNewRelationship}
        onEditRelationship={onEditRelationship}
        onDeleteRelationship={onDeleteRelationship}
      />

      <StaffSection
        detail={detail}
        busy={staffBusy}
        staffRoles={staffRoles}
        canManage={canManagePeople}
        onManageRoles={onManageStaffRoles}
        onNew={onNewStaff}
        onOpen={onOpenStaff}
        onEdit={onEditStaff}
        onDelete={onDeleteStaff}
      />

      <ServiceSection
        detail={detail}
        busy={serviceBusy}
        taxonomyNodes={taxonomyNodes}
        canManage={permissions.canManageRegistry}
        onNew={onNewService}
        onEdit={onEditService}
        onDelete={onDeleteService}
      />

      <LinkedPatientsSection detail={detail} />
      <InteractionHistorySection detail={detail} />

      {canListDocuments && detail.provider_type === "medical" ? (
        <Suspense fallback={null}>
          <LazyProviderDocumentsSection
            detail={detail}
            canManage={permissions.canManageRegistry}
          />
        </Suspense>
      ) : null}
    </div>
  );
}
