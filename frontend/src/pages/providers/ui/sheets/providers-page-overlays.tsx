import {
  Suspense,
  lazy,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { formatUiText, useLang } from "@/lib/i18n";

import { applyDoctorFieldChange, applyStaffFieldChange } from "../../model/list-model";
import type { ProviderPeopleRow } from "../../model/people-types";
import {
  createProvidersPageFieldPatch,
  type CatalogPersonContext,
  type DoctorDetailView,
  type ProvidersPagePatch,
  type ProvidersPageState,
  type RelationshipDeleteTarget,
  type StaffDetailView,
} from "../../model/providers-page-helpers";
import type { ProviderPermissions, ProviderSummary } from "../../model/types";
import type { ProviderDetailPageViewProps } from "../sections/provider-detail-page-view";

const LazyProviderCreateSheet = lazy(() => import("./provider-create-sheet"));
const LazyProviderDetailSheet = lazy(() => import("./provider-detail-sheet"));
const LazyProviderEditFormSheet = lazy(() => import("./provider-edit-form-sheet"));
const LazyProviderDoctorDetailSheet = lazy(() => import("./provider-doctor-detail-sheet"));
const LazyProviderStaffDetailSheet = lazy(() => import("./provider-staff-detail-sheet"));
const LazyProviderDoctorFormSheet = lazy(() => import("./provider-doctor-form-sheet"));
const LazyProviderDoctorRelationshipFormSheet = lazy(
  () => import("./provider-doctor-relationship-form-sheet"),
);
const LazyProviderServiceFormSheet = lazy(() => import("./provider-service-form-sheet"));
const LazyProviderStaffFormSheet = lazy(() => import("./provider-staff-form-sheet"));
const LazySpecializationManagerSheet = lazy(() => import("./specialization-manager-sheet"));
const LazyStaffRoleManagerSheet = lazy(() => import("./staff-role-manager-sheet"));

export type ProvidersPageOverlaysProps = {
  detailPageMode: boolean;
  pageState: ProvidersPageState;
  dispatchPageState: Dispatch<ProvidersPagePatch>;
  permissions: ProviderPermissions;
  createTitle: string;
  createDescription: string;
  sharedDetailSectionProps: ProviderDetailPageViewProps;
  providerEditOpen: boolean;
  catalogPersonContext: CatalogPersonContext | null;
  doctorDetailView: DoctorDetailView | null;
  staffDetailView: StaffDetailView | null;
  relationshipDeleteTarget: RelationshipDeleteTarget | null;
  relationshipProviderOptions: ProviderSummary[];
  existingDoctorOptions: ProviderPeopleRow[];
  existingDoctorOptionsBusy: boolean;
  existingDoctorOptionsError: string;
  onCreateProvider: (event: FormEvent<HTMLFormElement>) => void;
  onUpdateProvider: (event: FormEvent<HTMLFormElement>) => void;
  onDetailSheetOpenChange: (open: boolean) => void;
  onProviderEditOpenChange: (open: boolean) => void;
  onCloseDoctorDetailView: () => void;
  onEditDoctorFromDetailView: (view: DoctorDetailView) => void;
  onNewRelationshipFromDoctorDetail: (doctorId: string) => void;
  onDeleteDoctorRelationship: (
    sourceDoctorId: string,
    relationshipId: string,
    doctorName: string,
  ) => void;
  onCloseStaffDetailView: () => void;
  onEditStaffFromDetailView: (view: StaffDetailView) => void;
  onDoctorDialogOpenChange: (open: boolean) => void;
  onDoctorSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onSelectExistingDoctor: (identityId: string) => void;
  onRelationshipDialogOpenChange: (open: boolean) => void;
  onDoctorRelationshipSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onRelationshipTargetProviderChange: (providerId: string) => Promise<void>;
  onServiceDialogOpenChange: (open: boolean) => void;
  onServiceSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onStaffDialogOpenChange: (open: boolean) => void;
  onStaffSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onOpenSpecializationManager: () => void;
  onCreateSpecialization: (payload: Record<string, unknown>) => Promise<void>;
  onUpdateSpecialization: (
    specializationId: string,
    payload: Record<string, unknown>,
  ) => Promise<void>;
  onToggleSpecialization: (specializationId: string, active: boolean) => Promise<void>;
  onDeleteSpecialization: (specializationId: string) => Promise<void>;
  onCreateStaffRole: (payload: Record<string, unknown>) => Promise<void>;
  onUpdateStaffRole: (roleId: string, payload: Record<string, unknown>) => Promise<void>;
  onToggleStaffRole: (roleId: string, active: boolean) => Promise<void>;
  onCancelDeleteRelationship: () => void;
  onConfirmDeleteRelationship: () => void;
};

export function ProvidersPageOverlays({
  detailPageMode,
  pageState,
  dispatchPageState,
  permissions,
  createTitle,
  createDescription,
  sharedDetailSectionProps,
  providerEditOpen,
  catalogPersonContext,
  doctorDetailView,
  staffDetailView,
  relationshipDeleteTarget,
  relationshipProviderOptions,
  existingDoctorOptions,
  existingDoctorOptionsBusy,
  existingDoctorOptionsError,
  onCreateProvider,
  onUpdateProvider,
  onDetailSheetOpenChange,
  onProviderEditOpenChange,
  onCloseDoctorDetailView,
  onEditDoctorFromDetailView,
  onNewRelationshipFromDoctorDetail,
  onDeleteDoctorRelationship,
  onCloseStaffDetailView,
  onEditStaffFromDetailView,
  onDoctorDialogOpenChange,
  onDoctorSubmit,
  onSelectExistingDoctor,
  onRelationshipDialogOpenChange,
  onDoctorRelationshipSubmit,
  onRelationshipTargetProviderChange,
  onServiceDialogOpenChange,
  onServiceSubmit,
  onStaffDialogOpenChange,
  onStaffSubmit,
  onOpenSpecializationManager,
  onCreateSpecialization,
  onUpdateSpecialization,
  onToggleSpecialization,
  onDeleteSpecialization,
  onCreateStaffRole,
  onUpdateStaffRole,
  onToggleStaffRole,
  onCancelDeleteRelationship,
  onConfirmDeleteRelationship,
}: ProvidersPageOverlaysProps) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  const setField = <K extends keyof ProvidersPageState>(
    field: K,
    value: SetStateAction<ProvidersPageState[K]>,
  ) => dispatchPageState(createProvidersPageFieldPatch(field, value));

  const {
    taxonomyNodes,
    specializations,
    insuranceProviders,
    specializationDialogOpen,
    specializationBusy,
    specializationError,
    staffRoles,
    parentProviderOptions,
    createOpen,
    createBusy,
    createError,
    createForm,
    detailOpen,
    detail,
    providerForm,
    providerBusy,
    providerError,
    doctorForm,
    doctorDialogOpen,
    doctorBusy,
    doctorError,
    relationshipForm,
    relationshipDialogOpen,
    relationshipBusy,
    relationshipError,
    relationshipTargetDoctors,
    relationshipTargetDoctorsBusy,
    serviceForm,
    serviceDialogOpen,
    serviceBusy,
    serviceError,
    staffForm,
    staffDialogOpen,
    staffRoleDialogOpen,
    staffRoleBusy,
    staffRoleError,
    staffBusy,
    staffError,
  } = pageState;

  return (
    <>
      {!detailPageMode && createOpen ? (
        <Suspense fallback={null}>
          <LazyProviderCreateSheet
            open={createOpen}
            onOpenChange={(open) => setField("createOpen", open)}
            title={createTitle}
            description={createDescription}
            form={createForm}
            specializations={specializations}
            insuranceProviders={insuranceProviders}
            taxonomyNodes={taxonomyNodes}
            parentProviderOptions={parentProviderOptions}
            permissions={permissions}
            busy={createBusy}
            error={createError}
            onSubmit={onCreateProvider}
            onChange={(field, value) =>
              setField("createForm", (current) => ({ ...current, [field]: value }))
            }
            onContactsChange={(contacts) =>
              setField("createForm", (current) => ({ ...current, contacts }))
            }
            onManageSpecializations={
              permissions.canManageRegistry ? onOpenSpecializationManager : undefined
            }
          />
        </Suspense>
      ) : null}

      {!detailPageMode && detailOpen ? (
        <Suspense fallback={null}>
          <LazyProviderDetailSheet
            {...sharedDetailSectionProps}
            open={detailOpen}
            onOpenChange={onDetailSheetOpenChange}
            providerForm={providerForm}
            providerBusy={providerBusy}
            specializations={specializations}
            insuranceProviders={insuranceProviders}
            parentProviderOptions={parentProviderOptions}
            onSubmitProvider={onUpdateProvider}
            onProviderFieldChange={(field, value) =>
              setField("providerForm", (current) => ({ ...current, [field]: value }))
            }
            onProviderContactsChange={(contacts) =>
              setField("providerForm", (current) => ({ ...current, contacts }))
            }
            onManageSpecializations={
              permissions.canManageRegistry ? onOpenSpecializationManager : undefined
            }
          />
        </Suspense>
      ) : null}

      {detailPageMode && detail && providerEditOpen ? (
        <Suspense fallback={null}>
          <LazyProviderEditFormSheet
            open={providerEditOpen}
            onOpenChange={onProviderEditOpenChange}
            form={providerForm}
            detail={detail}
            specializations={specializations}
            insuranceProviders={insuranceProviders}
            taxonomyNodes={taxonomyNodes}
            parentProviderOptions={parentProviderOptions}
            permissions={permissions}
            busy={providerBusy}
            error={providerError}
            onSubmit={onUpdateProvider}
            onChange={(field, value) =>
              setField("providerForm", (current) => ({ ...current, [field]: value }))
            }
            onContactsChange={(contacts) =>
              setField("providerForm", (current) => ({ ...current, contacts }))
            }
            onManageSpecializations={
              permissions.canManageRegistry ? onOpenSpecializationManager : undefined
            }
          />
        </Suspense>
      ) : null}

      {doctorDetailView ? (
        <Suspense fallback={null}>
          <LazyProviderDoctorDetailSheet
            open={Boolean(doctorDetailView)}
            view={doctorDetailView}
            canManage={permissions.canManageRegistry}
            onOpenChange={(open) => {
              if (!open) onCloseDoctorDetailView();
            }}
            onEdit={onEditDoctorFromDetailView}
            onNewRelationship={(doctor) => {
              onCloseDoctorDetailView();
              onNewRelationshipFromDoctorDetail(doctor.id);
            }}
            onDeleteRelationship={onDeleteDoctorRelationship}
          />
        </Suspense>
      ) : null}

      {staffDetailView ? (
        <Suspense fallback={null}>
          <LazyProviderStaffDetailSheet
            open={Boolean(staffDetailView)}
            view={staffDetailView}
            staffRoles={staffRoles}
            canManage={permissions.canManageRegistry}
            onOpenChange={(open) => {
              if (!open) onCloseStaffDetailView();
            }}
            onEdit={onEditStaffFromDetailView}
          />
        </Suspense>
      ) : null}

      {(detail || catalogPersonContext) && doctorDialogOpen ? (
        <Suspense fallback={null}>
          <LazyProviderDoctorFormSheet
            open={doctorDialogOpen}
            onOpenChange={onDoctorDialogOpenChange}
            form={doctorForm}
            providerType={catalogPersonContext?.providerType ?? detail?.provider_type ?? "medical"}
            specializations={specializations}
            insuranceProviders={insuranceProviders}
            existingDoctorOptions={existingDoctorOptions}
            existingDoctorOptionsBusy={existingDoctorOptionsBusy}
            existingDoctorOptionsError={existingDoctorOptionsError}
            busy={doctorBusy}
            error={doctorError}
            onSubmit={onDoctorSubmit}
            onSelectExistingDoctor={onSelectExistingDoctor}
            onChange={(field, value) =>
              setField("doctorForm", (current) => applyDoctorFieldChange(current, field, value))
            }
            onContactsChange={(contacts) =>
              setField("doctorForm", (current) => ({ ...current, contacts }))
            }
          />
        </Suspense>
      ) : null}

      {detail && relationshipDialogOpen ? (
        <Suspense fallback={null}>
          <LazyProviderDoctorRelationshipFormSheet
            open={relationshipDialogOpen}
            onOpenChange={onRelationshipDialogOpenChange}
            form={relationshipForm}
            sourceDoctors={detail.doctors}
            targetProviders={relationshipProviderOptions}
            taxonomyNodes={taxonomyNodes}
            targetDoctors={relationshipTargetDoctors}
            targetDoctorsBusy={relationshipTargetDoctorsBusy}
            busy={relationshipBusy}
            error={relationshipError}
            onSubmit={onDoctorRelationshipSubmit}
            onChange={(patch) =>
              setField("relationshipForm", (current) => ({ ...current, ...patch }))
            }
            onTargetProviderChange={onRelationshipTargetProviderChange}
          />
        </Suspense>
      ) : null}

      {detail && serviceDialogOpen ? (
        <Suspense fallback={null}>
          <LazyProviderServiceFormSheet
            open={serviceDialogOpen}
            onOpenChange={onServiceDialogOpenChange}
            form={serviceForm}
            busy={serviceBusy}
            error={serviceError}
            providerType={detail.provider_type}
            taxonomyNodes={taxonomyNodes}
            onSubmit={onServiceSubmit}
            onChange={(field, value) =>
              setField("serviceForm", (current) => ({ ...current, [field]: value }))
            }
          />
        </Suspense>
      ) : null}

      {(detail || catalogPersonContext) && staffDialogOpen ? (
        <Suspense fallback={null}>
          <LazyProviderStaffFormSheet
            open={staffDialogOpen}
            onOpenChange={onStaffDialogOpenChange}
            form={staffForm}
            staffRoles={staffRoles}
            busy={staffBusy}
            error={staffError}
            onSubmit={onStaffSubmit}
            onChange={(field, value) =>
              setField("staffForm", (current) => applyStaffFieldChange(current, field, value))
            }
            onContactsChange={(contacts) =>
              setField("staffForm", (current) => ({ ...current, contacts }))
            }
          />
        </Suspense>
      ) : null}

      {permissions.canManageRegistry && specializationDialogOpen ? (
        <Suspense fallback={null}>
          <LazySpecializationManagerSheet
            open={specializationDialogOpen}
            items={specializations}
            busy={specializationBusy}
            error={specializationError}
            onOpenChange={(open) => setField("specializationDialogOpen", open)}
            onCreate={onCreateSpecialization}
            onUpdate={onUpdateSpecialization}
            onToggleActive={onToggleSpecialization}
            onDelete={onDeleteSpecialization}
          />
        </Suspense>
      ) : null}

      {permissions.canManageRegistry && staffRoleDialogOpen ? (
        <Suspense fallback={null}>
          <LazyStaffRoleManagerSheet
            open={staffRoleDialogOpen}
            roles={staffRoles}
            busy={staffRoleBusy}
            error={staffRoleError}
            onOpenChange={(open) => setField("staffRoleDialogOpen", open)}
            onCreate={onCreateStaffRole}
            onUpdate={onUpdateStaffRole}
            onToggleActive={onToggleStaffRole}
          />
        </Suspense>
      ) : null}

      <DirtyDismissConfirmDialog
        open={Boolean(relationshipDeleteTarget)}
        title={lang === "ru" ? "Удалить связь врачей?" : "Arztbeziehung löschen?"}
        message={
          relationshipDeleteTarget
            ? formatUiText(l("providers_relationship_delete_confirm"), {
                name: relationshipDeleteTarget.doctorName,
              })
            : ""
        }
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_delete}
        onCancel={onCancelDeleteRelationship}
        onConfirm={onConfirmDeleteRelationship}
      />
    </>
  );
}
