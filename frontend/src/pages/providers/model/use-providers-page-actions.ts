import {
  useCallback,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { emailDomainWarningText } from "@/components/email-domain-warning";
import { formatUiText, useLang } from "@/lib/i18n";

import {
  createProvider,
  createProviderStaffRole,
  createSpecialization,
  deleteProvider,
  deleteProviderDoctor,
  deleteProviderDoctorRelationship,
  deleteProviderService,
  deleteProviderStaff,
  deleteSpecialization,
  fetchProviderDetail,
  fetchProviderStaffRoles,
  fetchSpecializationsForAdmin,
  saveProviderDoctor,
  saveProviderDoctorRelationship,
  saveProviderService,
  saveProviderStaff,
  setProviderActive,
  setProviderStaffRoleActive,
  setSpecializationActive,
  updateProvider,
  updateProviderStaffRole,
  updateSpecialization,
} from "../data/provider-api";
import { runWithErrorHandling } from "./async-helpers";
import {
  blankDoctorForm,
  blankProviderForm,
  blankServiceForm,
  blankStaffForm,
  contactEmailsValid,
  doctorIdentityValue,
  doctorToForm,
  firstNoMailContactEmail,
  providerToForm,
  providerWebsiteValid,
  staffToForm,
  toDoctorPayload,
  toProviderPayload,
  toServicePayload,
  toStaffPayload,
  useProviderListLabels,
} from "./list-model";
import type { ProviderPeopleRow } from "./people-types";
import {
  blankDoctorRelationshipForm,
  createProvidersPageFieldPatch,
  providerDoctorFormForPayload,
  providerPeopleDoctorToForm,
  providerPeopleDoctorToNewProviderForm,
  providerPeopleStaffToForm,
  providerWebsiteInvalidText,
  type CatalogPersonContext,
  type DoctorDetailView,
  type ProviderCatalogMode,
  type ProvidersPagePatch,
  type ProvidersPageState,
  type RelationshipDeleteTarget,
  type StaffDetailView,
} from "./providers-page-helpers";
import type { DoctorRelationship, ProviderPermissions } from "./types";

type UseProvidersPageActionsParams = {
  pageState: ProvidersPageState;
  dispatchPageState: Dispatch<ProvidersPagePatch>;
  permissions: ProviderPermissions;
  detailPageMode: boolean;
  providerDetailBackPath: string;
  catalogMode: ProviderCatalogMode;
  catalogPersonContext: CatalogPersonContext | null;
  setCatalogPersonContext: Dispatch<SetStateAction<CatalogPersonContext | null>>;
  existingDoctorOptions: ProviderPeopleRow[];
  refreshList: () => void;
  refreshDetail: () => void;
  refreshPeople: () => void;
  refreshInsuranceProviderOptions: () => void;
  syncQuery: (next: Record<string, string | null>) => void;
  staffGo: (to: string) => void;
};

export function useProvidersPageActions({
  pageState,
  dispatchPageState,
  permissions,
  detailPageMode,
  providerDetailBackPath,
  catalogMode,
  catalogPersonContext,
  setCatalogPersonContext,
  existingDoctorOptions,
  refreshList,
  refreshDetail,
  refreshPeople,
  refreshInsuranceProviderOptions,
  syncQuery,
  staffGo,
}: UseProvidersPageActionsParams) {
  const { providerLoadErrorMessage } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  const {
    createForm,
    detail,
    providerForm,
    doctorForm,
    relationshipForm,
    relationshipBusy,
    relationshipTargetDoctors,
    relationshipTargetDoctorsBusy,
    serviceForm,
    staffForm,
  } = pageState;

  const relationshipTargetDoctorsRequestRef = useRef(0);
  const [providerEditOpen, setProviderEditOpen] = useState(false);
  const [doctorDetailView, setDoctorDetailView] = useState<DoctorDetailView | null>(null);
  const [staffDetailView, setStaffDetailView] = useState<StaffDetailView | null>(null);
  const [relationshipDeleteTarget, setRelationshipDeleteTarget] =
    useState<RelationshipDeleteTarget | null>(null);

  const setField = useCallback(
    <K extends keyof ProvidersPageState>(
      field: K,
      value: SetStateAction<ProvidersPageState[K]>,
    ) => dispatchPageState(createProvidersPageFieldPatch(field, value)),
    [dispatchPageState],
  );

  const openProvider = useCallback(
    (id: string) => {
      staffGo(`/providers/${id}`);
    },
    [staffGo],
  );

  const openProviderPerson = useCallback((row: ProviderPeopleRow) => {
    if (row.person_type === "doctor") {
      setDoctorDetailView({ source: "catalog", row });
      return;
    }
    setStaffDetailView({ source: "catalog", row });
  }, []);

  function handleExistingDoctorSelect(identityId: string) {
    const doctor = existingDoctorOptions.find((row) => doctorIdentityValue(row) === identityId);
    if (!doctor) return;
    setField("doctorError", "");
    setField("doctorForm", providerPeopleDoctorToNewProviderForm(doctor));
  }

  function editDoctorFromDetailView(view: DoctorDetailView) {
    setDoctorDetailView(null);
    setField("doctorError", "");
    if (view.source === "provider") {
      setField("doctorForm", doctorToForm(view.doctor));
      setField("doctorDialogOpen", true);
      return;
    }
    setCatalogPersonContext({
      providerId: view.row.provider_id,
      personId: view.row.person_id,
      personType: view.row.person_type,
      providerType: view.row.provider_type,
    });
    setField("doctorForm", providerPeopleDoctorToForm(view.row));
    setField("doctorDialogOpen", true);
  }

  function editStaffFromDetailView(view: StaffDetailView) {
    setStaffDetailView(null);
    setField("staffError", "");
    if (view.source === "provider") {
      setField("staffForm", staffToForm(view.staff));
      setField("staffDialogOpen", true);
      return;
    }
    setCatalogPersonContext({
      providerId: view.row.provider_id,
      personId: view.row.person_id,
      personType: view.row.person_type,
      providerType: view.row.provider_type,
    });
    setField("staffForm", providerPeopleStaffToForm(view.row));
    setField("staffDialogOpen", true);
  }

  function openCreateSheet() {
    setField("createError", "");
    setField(
      "createForm",
      blankProviderForm(permissions.forceNonMedical ? "non_medical" : "medical"),
    );
    setField("createOpen", true);
  }

  async function handleCreateProvider(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const payload = toProviderPayload(createForm, permissions.forceNonMedical);
    if (!contactEmailsValid(payload.contacts)) {
      setField("createError", t.login_error_email_invalid);
      return;
    }
    const createNoMail = firstNoMailContactEmail(payload.contacts);
    if (createNoMail) {
      setField("createError", emailDomainWarningText(createNoMail, lang));
      return;
    }
    if (!providerWebsiteValid(payload.website)) {
      setField("createError", providerWebsiteInvalidText(lang));
      return;
    }
    setField("createBusy", true);
    setField("createError", "");

    await runWithErrorHandling(
      async () => {
        const created = await createProvider(payload);
        refreshInsuranceProviderOptions();
        setField("createOpen", false);
        staffGo(`/providers/${created.id}`);
      },
      (error) => {
        setField("createError", error instanceof Error ? error.message : t.common_failed_create);
      },
      () => {
        setField("createBusy", false);
      },
    );
  }

  async function handleUpdateProvider(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail || !permissions.canEditProvider) return;
    const payload = toProviderPayload(providerForm, permissions.forceNonMedical);
    if (!contactEmailsValid(payload.contacts)) {
      setField("providerError", t.login_error_email_invalid);
      return;
    }
    const providerNoMail = firstNoMailContactEmail(payload.contacts);
    if (providerNoMail) {
      setField("providerError", emailDomainWarningText(providerNoMail, lang));
      return;
    }
    if (!providerWebsiteValid(payload.website)) {
      setField("providerError", providerWebsiteInvalidText(lang));
      return;
    }

    setField("providerBusy", true);
    setField("providerError", "");

    await runWithErrorHandling(
      async () => {
        await updateProvider(detail.id, payload);
        refreshInsuranceProviderOptions();
        if (providerEditOpen) {
          setProviderEditOpen(false);
        }
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("providerError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("providerBusy", false);
      },
    );
  }

  function openProviderEditSheet() {
    if (!detail || !permissions.canEditProvider) return;
    setField("providerError", "");
    setField("providerForm", providerToForm(detail));
    setProviderEditOpen(true);
  }

  function handleProviderEditOpenChange(open: boolean) {
    setProviderEditOpen(open);
    if (!open) {
      setField("providerError", "");
      if (detail) {
        setField("providerForm", providerToForm(detail));
      }
    }
  }

  async function handleToggleProvider(active: boolean) {
    if (!detail) return;

    setField("providerActionBusy", active ? "activate" : "deactivate");
    setField("providerError", "");

    await runWithErrorHandling(
      async () => {
        await setProviderActive(detail.id, active);
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("providerError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("providerActionBusy", null);
      },
    );
  }

  async function handleDeleteProvider() {
    if (!detail) return;
    if (
      !window.confirm(
        formatUiText(t.providers_delete_provider_confirm, { name: detail.name }),
      )
    ) {
      return;
    }

    setField("providerActionBusy", "delete");
    setField("providerError", "");

    await runWithErrorHandling(
      async () => {
        await deleteProvider(detail.id);
        setField("detailOpen", false);
        setField("selectedId", "");
        setField("detail", null);
        if (detailPageMode) {
          staffGo(providerDetailBackPath);
        } else {
          refreshList();
        }
      },
      (error) => {
        setField("providerError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("providerActionBusy", null);
      },
    );
  }

  async function handleDoctorSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const providerId = catalogPersonContext?.providerId ?? detail?.id;
    if (!providerId) return;
    const providerType = catalogPersonContext?.providerType ?? detail?.provider_type ?? "medical";

    const payload = toDoctorPayload(providerDoctorFormForPayload(doctorForm, providerType));
    if (!payload.name.trim()) {
      setField("doctorError", t.uiText.providers_doctor_name_required ?? t.common_failed_update);
      return;
    }
    if (!contactEmailsValid(payload.contacts)) {
      setField("doctorError", t.login_error_email_invalid);
      return;
    }
    const doctorNoMail = firstNoMailContactEmail(payload.contacts);
    if (doctorNoMail) {
      setField("doctorError", emailDomainWarningText(doctorNoMail, lang));
      return;
    }
    setField("doctorBusy", true);
    setField("doctorError", "");

    await runWithErrorHandling(
      async () => {
        await saveProviderDoctor(providerId, doctorForm.id, payload);
        refreshInsuranceProviderOptions();
        setField("doctorDialogOpen", false);
        setField("doctorForm", blankDoctorForm());
        setCatalogPersonContext(null);
        refreshList();
        if (detail?.id === providerId) {
          refreshDetail();
        }
        if (catalogMode === "people") {
          refreshPeople();
        }
      },
      (error) => {
        setField("doctorError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("doctorBusy", false);
      },
    );
  }

  function handleDoctorDialogOpenChange(open: boolean) {
    setField("doctorDialogOpen", open);
    if (!open) {
      setField("doctorError", "");
      setField("doctorForm", blankDoctorForm());
      setCatalogPersonContext(null);
    }
  }

  async function handleDeleteDoctor(doctorId: string, doctorName: string) {
    if (!detail) return;
    const confirmMessage =
      detail.provider_type === "non_medical"
        ? t.providers_delete_contact_confirm
        : t.providers_delete_doctor_confirm;
    if (!window.confirm(formatUiText(confirmMessage, { name: doctorName }))) {
      return;
    }

    setField("doctorBusy", true);
    setField("doctorError", "");

    await runWithErrorHandling(
      async () => {
        await deleteProviderDoctor(detail.id, doctorId);
        if (doctorForm.id === doctorId) {
          setField("doctorForm", blankDoctorForm());
        }
        refreshDetail();
        refreshList();
      },
      (error) => {
        setField("doctorError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("doctorBusy", false);
      },
    );
  }

  async function loadRelationshipTargetDoctors(providerId: string) {
    const requestId = relationshipTargetDoctorsRequestRef.current + 1;
    relationshipTargetDoctorsRequestRef.current = requestId;
    setField("relationshipTargetDoctors", []);

    if (!detail || !providerId) {
      setField("relationshipTargetDoctorsBusy", false);
      return;
    }
    if (providerId === detail.id) {
      setField("relationshipTargetDoctors", detail.doctors);
      setField("relationshipTargetDoctorsBusy", false);
      return;
    }

    setField("relationshipTargetDoctorsBusy", true);
    await runWithErrorHandling(
      async () => {
        const providerDetail = await fetchProviderDetail(providerId);
        if (relationshipTargetDoctorsRequestRef.current !== requestId) return;
        setField("relationshipTargetDoctors", providerDetail.doctors);
      },
      (error) => {
        if (relationshipTargetDoctorsRequestRef.current !== requestId) return;
        setField("relationshipError", providerLoadErrorMessage(error, t.common_failed_load));
        setField("relationshipTargetDoctors", []);
      },
      () => {
        if (relationshipTargetDoctorsRequestRef.current === requestId) {
          setField("relationshipTargetDoctorsBusy", false);
        }
      },
    );
  }

  function openDoctorRelationshipForm(
    sourceDoctorId: string,
    relationship?: DoctorRelationship,
  ) {
    if (!detail) return;
    const targetProviderId = relationship?.target_provider_id ?? detail.id;
    setField("relationshipError", "");
    setField("relationshipForm", {
      id: relationship?.id ?? "",
      sourceDoctorId,
      targetProviderId,
      targetDoctorId: relationship?.target_doctor_id ?? "",
      relationshipType: relationship?.relationship_type ?? "professional",
      description: relationship?.description ?? "",
      notes: relationship?.notes ?? "",
      isActive: relationship?.is_active ?? true,
    });
    setField("relationshipDialogOpen", true);
    void loadRelationshipTargetDoctors(targetProviderId);
  }

  function handleRelationshipDialogOpenChange(open: boolean) {
    setField("relationshipDialogOpen", open);
    if (!open) {
      setField("relationshipError", "");
      setField("relationshipForm", blankDoctorRelationshipForm());
      setField("relationshipTargetDoctors", []);
    }
  }

  async function handleRelationshipTargetProviderChange(providerId: string) {
    setField("relationshipForm", (current) => ({
      ...current,
      targetProviderId: providerId,
      targetDoctorId: "",
    }));
    await loadRelationshipTargetDoctors(providerId);
  }

  async function handleDoctorRelationshipSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail || !relationshipForm.sourceDoctorId || !relationshipForm.targetDoctorId) return;
    if (relationshipTargetDoctorsBusy) return;
    if (!relationshipTargetDoctors.some((doctor) => doctor.id === relationshipForm.targetDoctorId)) {
      setField("relationshipError", l("providers_relationship_target_required"));
      return;
    }

    setField("relationshipBusy", true);
    setField("relationshipError", "");

    await runWithErrorHandling(
      async () => {
        await saveProviderDoctorRelationship(
          detail.id,
          relationshipForm.sourceDoctorId,
          relationshipForm.id,
          {
            target_doctor_id: relationshipForm.targetDoctorId,
            target_provider_id: relationshipForm.targetProviderId,
            relationship_type: relationshipForm.relationshipType,
            description: relationshipForm.description.trim() || null,
            notes: relationshipForm.notes.trim() || null,
            is_active: relationshipForm.isActive,
          },
        );
        setField("relationshipDialogOpen", false);
        setField("relationshipForm", blankDoctorRelationshipForm());
        setField("relationshipTargetDoctors", []);
        refreshDetail();
      },
      (error) => {
        setField("relationshipError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("relationshipBusy", false);
      },
    );
  }

  function handleDeleteDoctorRelationship(
    sourceDoctorId: string,
    relationshipId: string,
    doctorName: string,
  ) {
    if (!detail) return;
    setField("relationshipError", "");
    setRelationshipDeleteTarget({ sourceDoctorId, relationshipId, doctorName });
  }

  function removeDoctorRelationshipLocally(
    sourceDoctorId: string,
    relationshipId: string,
  ) {
    setField("detail", (current) =>
      current
        ? {
            ...current,
            doctors: current.doctors.map((doctor) =>
              doctor.id === sourceDoctorId
                ? {
                    ...doctor,
                    relationships: doctor.relationships.filter(
                      (relationship) => relationship.id !== relationshipId,
                    ),
                  }
                : doctor,
            ),
          }
        : current,
    );
    setDoctorDetailView((current) =>
      current?.source === "provider" && current.doctor.id === sourceDoctorId
        ? {
            ...current,
            doctor: {
              ...current.doctor,
              relationships: current.doctor.relationships.filter(
                (relationship) => relationship.id !== relationshipId,
              ),
            },
          }
        : current,
    );
  }

  async function confirmDeleteDoctorRelationship() {
    if (!detail || !relationshipDeleteTarget || relationshipBusy) return;
    const target = relationshipDeleteTarget;
    setField("relationshipBusy", true);
    setField("relationshipError", "");
    setRelationshipDeleteTarget(null);
    removeDoctorRelationshipLocally(target.sourceDoctorId, target.relationshipId);

    await runWithErrorHandling(
      async () => {
        await deleteProviderDoctorRelationship(
          detail.id,
          target.sourceDoctorId,
          target.relationshipId,
        );
        refreshDetail();
      },
      (error) => {
        setField("relationshipError", error instanceof Error ? error.message : t.common_failed_update);
        refreshDetail();
      },
      () => {
        setField("relationshipBusy", false);
      },
    );
  }

  async function handleServiceSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail) return;

    setField("serviceBusy", true);
    setField("serviceError", "");

    await runWithErrorHandling(
      async () => {
        await saveProviderService(
          detail.id,
          serviceForm.id,
          toServicePayload(serviceForm),
        );
        setField("serviceDialogOpen", false);
        const isMedicalProvider = detail.provider_type === "medical";
        setField("serviceForm", blankServiceForm(isMedicalProvider ? "range" : "fixed"));
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("serviceError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("serviceBusy", false);
      },
    );
  }

  function handleServiceDialogOpenChange(open: boolean) {
    setField("serviceDialogOpen", open);
    if (!open) {
      setField("serviceError", "");
      setField("serviceForm", blankServiceForm(detail?.provider_type === "medical" ? "range" : "fixed"));
    }
  }

  async function handleDeleteService(serviceId: string, serviceName: string) {
    if (!detail) return;
    if (
      !window.confirm(
        formatUiText(t.providers_delete_service_confirm, { name: serviceName }),
      )
    ) {
      return;
    }

    setField("serviceBusy", true);
    setField("serviceError", "");

    await runWithErrorHandling(
      async () => {
        await deleteProviderService(detail.id, serviceId);
        if (serviceForm.id === serviceId) {
          setField("serviceForm", blankServiceForm(detail.provider_type === "medical" ? "range" : "fixed"));
        }
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("serviceError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("serviceBusy", false);
      },
    );
  }

  async function handleStaffSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const providerId = catalogPersonContext?.providerId ?? detail?.id;
    if (!providerId) return;
    const staffPayload = toStaffPayload(staffForm);
    if (!contactEmailsValid(staffPayload.contacts)) {
      setField("staffError", t.login_error_email_invalid);
      return;
    }
    const staffNoMail = firstNoMailContactEmail(staffPayload.contacts);
    if (staffNoMail) {
      setField("staffError", emailDomainWarningText(staffNoMail, lang));
      return;
    }

    setField("staffBusy", true);
    setField("staffError", "");

    await runWithErrorHandling(
      async () => {
        await saveProviderStaff(providerId, staffForm.id, staffPayload);
        setField("staffDialogOpen", false);
        setField("staffForm", blankStaffForm());
        setCatalogPersonContext(null);
        refreshList();
        if (detail?.id === providerId) {
          refreshDetail();
        }
        if (catalogMode === "people") {
          refreshPeople();
        }
      },
      (error) => {
        setField("staffError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("staffBusy", false);
      },
    );
  }

  async function reloadSpecializations() {
    const items = await fetchSpecializationsForAdmin();
    setField("specializations", items);
  }

  async function handleCreateSpecialization(payload: Record<string, unknown>) {
    setField("specializationBusy", true);
    setField("specializationError", "");

    await runWithErrorHandling(
      async () => {
        await createSpecialization(payload);
        await reloadSpecializations();
      },
      (error) => {
        setField("specializationError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("specializationBusy", false);
      },
      true,
    );
  }

  async function handleUpdateSpecialization(
    specializationId: string,
    payload: Record<string, unknown>,
  ) {
    setField("specializationBusy", true);
    setField("specializationError", "");

    await runWithErrorHandling(
      async () => {
        await updateSpecialization(specializationId, payload);
        await reloadSpecializations();
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("specializationError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("specializationBusy", false);
      },
      true,
    );
  }

  async function handleToggleSpecialization(specializationId: string, active: boolean) {
    setField("specializationBusy", true);
    setField("specializationError", "");

    await runWithErrorHandling(
      async () => {
        await setSpecializationActive(specializationId, active);
        await reloadSpecializations();
      },
      (error) => {
        setField("specializationError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("specializationBusy", false);
      },
    );
  }

  async function handleDeleteSpecialization(specializationId: string) {
    setField("specializationBusy", true);
    setField("specializationError", "");

    await runWithErrorHandling(
      async () => {
        await deleteSpecialization(specializationId);
        await reloadSpecializations();
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("specializationError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("specializationBusy", false);
      },
      true,
    );
  }

  function openSpecializationManager() {
    setField("specializationError", "");
    setField("specializationDialogOpen", true);
  }

  async function reloadStaffRoles() {
    const roles = await fetchProviderStaffRoles(true);
    setField("staffRoles", roles);
  }

  async function handleCreateStaffRole(payload: Record<string, unknown>) {
    setField("staffRoleBusy", true);
    setField("staffRoleError", "");

    await runWithErrorHandling(
      async () => {
        await createProviderStaffRole(payload);
        await reloadStaffRoles();
      },
      (error) => {
        setField("staffRoleError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("staffRoleBusy", false);
      },
      true,
    );
  }

  async function handleUpdateStaffRole(roleId: string, payload: Record<string, unknown>) {
    setField("staffRoleBusy", true);
    setField("staffRoleError", "");

    await runWithErrorHandling(
      async () => {
        await updateProviderStaffRole(roleId, payload);
        await reloadStaffRoles();
      },
      (error) => {
        setField("staffRoleError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("staffRoleBusy", false);
      },
      true,
    );
  }

  async function handleToggleStaffRole(roleId: string, active: boolean) {
    setField("staffRoleBusy", true);
    setField("staffRoleError", "");

    await runWithErrorHandling(
      async () => {
        await setProviderStaffRoleActive(roleId, active);
        await reloadStaffRoles();
      },
      (error) => {
        setField("staffRoleError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("staffRoleBusy", false);
      },
    );
  }

  function openStaffRoleManager() {
    setField("staffRoleError", "");
    setField("staffRoleDialogOpen", true);
  }

  function handleStaffDialogOpenChange(open: boolean) {
    setField("staffDialogOpen", open);
    if (!open) {
      setField("staffError", "");
      setField("staffForm", blankStaffForm());
      setCatalogPersonContext(null);
    }
  }

  async function handleDeleteStaff(staffId: string, staffName: string) {
    if (!detail) return;
    if (!window.confirm(formatUiText(t.providers_delete_staff_confirm, { name: staffName }))) {
      return;
    }

    setField("staffBusy", true);
    setField("staffError", "");

    await runWithErrorHandling(
      async () => {
        await deleteProviderStaff(detail.id, staffId);
        if (staffForm.id === staffId) {
          setField("staffForm", blankStaffForm());
        }
        refreshList();
        refreshDetail();
      },
      (error) => {
        setField("staffError", error instanceof Error ? error.message : t.common_failed_update);
      },
      () => {
        setField("staffBusy", false);
      },
    );
  }

  function handleDetailSheetOpenChange(open: boolean) {
    setField("detailOpen", open);
    if (!open) {
      setField("selectedId", "");
      setField("detail", null);
      setField("providerError", "");
      setField("doctorError", "");
      setField("relationshipError", "");
      setField("serviceError", "");
      setField("staffError", "");
      setField("doctorForm", blankDoctorForm());
      setField("relationshipForm", blankDoctorRelationshipForm());
      setField("relationshipDialogOpen", false);
      setField("relationshipTargetDoctors", []);
      setField("serviceForm", blankServiceForm(detail?.provider_type === "medical" ? "range" : "fixed"));
      setField("staffForm", blankStaffForm());
      syncQuery({ provider: null });
    }
  }

  return {
    providerEditOpen,
    doctorDetailView,
    setDoctorDetailView,
    staffDetailView,
    setStaffDetailView,
    relationshipDeleteTarget,
    setRelationshipDeleteTarget,
    openProvider,
    openProviderPerson,
    handleExistingDoctorSelect,
    editDoctorFromDetailView,
    editStaffFromDetailView,
    openCreateSheet,
    handleCreateProvider,
    handleUpdateProvider,
    openProviderEditSheet,
    handleProviderEditOpenChange,
    handleToggleProvider,
    handleDeleteProvider,
    handleDoctorSubmit,
    handleDoctorDialogOpenChange,
    handleDeleteDoctor,
    openDoctorRelationshipForm,
    handleRelationshipDialogOpenChange,
    handleRelationshipTargetProviderChange,
    handleDoctorRelationshipSubmit,
    handleDeleteDoctorRelationship,
    confirmDeleteDoctorRelationship,
    handleServiceSubmit,
    handleServiceDialogOpenChange,
    handleDeleteService,
    handleStaffSubmit,
    handleCreateSpecialization,
    handleUpdateSpecialization,
    handleToggleSpecialization,
    handleDeleteSpecialization,
    openSpecializationManager,
    handleCreateStaffRole,
    handleUpdateStaffRole,
    handleToggleStaffRole,
    openStaffRoleManager,
    handleStaffDialogOpenChange,
    handleDeleteStaff,
    handleDetailSheetOpenChange,
  };
}
