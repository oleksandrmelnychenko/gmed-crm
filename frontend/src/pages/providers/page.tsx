import {
  lazy,
  Suspense,
  useCallback,
  useMemo,
  useReducer,
  useState,
  type SetStateAction,
} from "react";
import { useParams, useSearchParams } from "react-router-dom";
import { Building2, LoaderCircle, Plus, UsersRound } from "lucide-react";

import { ReadOnlyScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { PageHeader } from "@/components/ui-shell";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { cardClass } from "./appearance/providers-page-appearance";
import {
  blankDoctorForm,
  blankProviderForm,
  blankServiceForm,
  blankStaffForm,
  canListProviderDocuments,
  canManageProviderPeople,
  doctorToForm,
  providerPermissions,
  serviceToForm,
  staffToForm,
} from "./model/list-model";
import {
  DEFAULT_PROVIDER_SORT,
  blankDoctorRelationshipForm,
  createProvidersPageFieldPatch,
  providersPageReducer,
  type CatalogPersonContext,
  type ProvidersPageProps,
  type ProvidersPageState,
} from "./model/providers-page-helpers";
import type { DoctorSummary, ProviderDetail, ProviderStaff } from "./model/types";
import { useProvidersPageActions } from "./model/use-providers-page-actions";
import { useProvidersPageData } from "./model/use-providers-page-data";
import { useProvidersPageFilters } from "./model/use-providers-page-filters";
import { useProvidersListTableModel } from "./ui/hooks/use-providers-list-table-model";
import { ProviderHierarchyTimeline } from "./ui/provider-hierarchy-timeline";
import { ProvidersListToolbar } from "./ui/sections/providers-list-toolbar";
import { Banner } from "./ui/shared/provider-basic-primitives";
import { ProvidersPageOverlays } from "./ui/sheets/providers-page-overlays";

const LazyProviderPeopleCatalog = lazy(() =>
  import("./ui/provider-people-catalog").then((mod) => ({
    default: mod.ProviderPeopleCatalog,
  })),
);
const LazyProviderDetailPageView = lazy(
  () => import("./ui/sections/provider-detail-page-view"),
);

function SectionLoadingFallback(props: {
  label: string;
  minHeight?: string;
}) {
  const { label } = props;
  const minHeight = props.minHeight ?? "min-h-[320px]";
  return (
    <div className={`flex ${minHeight} items-center justify-center text-sm text-muted-foreground`}>
      <LoaderCircle className="mr-2 size-4 animate-spin" />
      {label}
    </div>
  );
}

function createInitialProvidersPageState(forceNonMedical: boolean): ProvidersPageState {
  return {
    sortStack: DEFAULT_PROVIDER_SORT,
    providers: [],
    listBusy: false,
    listError: "",
    listVersion: 0,
    taxonomyNodes: [],
    specializations: [],
    insuranceProviders: [],
    specializationDialogOpen: false,
    specializationBusy: false,
    specializationError: "",
    staffRoles: [],
    parentProviderOptions: [],
    peopleRows: [],
    peoplePatientOptions: [],
    peopleBusy: false,
    peopleError: "",
    createOpen: false,
    createBusy: false,
    createError: "",
    createForm: blankProviderForm(forceNonMedical ? "non_medical" : "medical"),
    detailOpen: false,
    selectedId: "",
    detail: null,
    detailBusy: false,
    detailError: "",
    detailVersion: 0,
    providerForm: blankProviderForm(),
    providerBusy: false,
    providerError: "",
    providerActionBusy: null,
    doctorForm: blankDoctorForm(),
    doctorDialogOpen: false,
    doctorBusy: false,
    doctorError: "",
    relationshipForm: blankDoctorRelationshipForm(),
    relationshipDialogOpen: false,
    relationshipBusy: false,
    relationshipError: "",
    relationshipTargetDoctors: [],
    relationshipTargetDoctorsBusy: false,
    serviceForm: blankServiceForm(),
    serviceDialogOpen: false,
    serviceBusy: false,
    serviceError: "",
    staffForm: blankStaffForm(),
    staffDialogOpen: false,
    staffRoleDialogOpen: false,
    staffRoleBusy: false,
    staffRoleError: "",
    staffBusy: false,
    staffError: "",
  };
}

function useProvidersPageContent(props?: ProvidersPageProps) {
  const detailRouteId = props?.detailRouteId ?? "";
  const { user } = useAuth();
  const { t, lang } = useLang();
  const tr = useMemo(
    () => ({ ...t.uiText, ...t } as unknown as Record<string, string>),
    [t],
  );
  const l = (key: string) => t.uiText[key] ?? key;
  const detailPageMode = Boolean(detailRouteId);
  const { staffGo, canStaffPath } = useStaffNavigate();
  const canViewCompanyFinance = canStaffPath("/company-finance");
  const canViewTaskManager = canStaffPath("/task-manager");
  const [searchParams, setSearchParams] = useSearchParams();
  const providerDetailReturnTo = searchParams.get("return_to") ?? "";
  const providerDetailBackPath =
    providerDetailReturnTo.startsWith("/") && !providerDetailReturnTo.startsWith("//")
      ? providerDetailReturnTo
      : "/providers";
  const permissions = useMemo(() => providerPermissions(user), [user]);
  const canViewPatients = hasCapability(user, "patients.view");
  const canListDocuments = canListProviderDocuments(user);

  const providerPageCopy = useMemo(() => {
    if (!permissions.forceNonMedical) {
      return {
        createDescription: t.providers_create_description,
        newLabel: t.providers_new,
        peopleLabel:
          t.uiText.providers_people_catalog ??
          (lang === "de" ? "Ärzte und Personal" : "Врачи и персонал"),
        subtitle: t.providers_subtitle,
        title: t.providers_title,
      };
    }
    if (lang === "de") {
      return {
        createDescription:
          "Servicepartner mit Kontakten, Vertragsnotizen und operativer Kategorie anlegen.",
        newLabel: "Nicht-medizinischen Anbieter hinzufügen",
        peopleLabel: "Kontakte und Personal",
        subtitle: "Servicepartner, Kontakte und Leistungskatalog verwalten",
        title: "Servicepartner",
      };
    }
    return {
      createDescription:
        "Добавьте сервисного партнёра с контактами, договорными заметками и операционной категорией.",
      newLabel: "Добавить немедицинского провайдера",
      peopleLabel: "Контакты и персонал",
      subtitle: "Управление сервисными партнёрами, контактами и каталогом услуг",
      title: "Сервисные партнёры",
    };
  }, [
    lang,
    permissions.forceNonMedical,
    t.providers_create_description,
    t.providers_new,
    t.providers_subtitle,
    t.providers_title,
    t.uiText.providers_people_catalog,
  ]);

  const [mobileFiltersOpen, setMobileFiltersOpen] = useState(false);
  const [catalogPersonContext, setCatalogPersonContext] = useState<CatalogPersonContext | null>(
    null,
  );
  const [pageState, dispatchPageState] = useReducer(
    providersPageReducer,
    permissions.forceNonMedical,
    createInitialProvidersPageState,
  );

  const setProvidersPageField = <K extends keyof ProvidersPageState>(
    field: K,
    value: SetStateAction<ProvidersPageState[K]>,
  ) => dispatchPageState(createProvidersPageFieldPatch(field, value));

  const {
    catalogMode,
    setCatalogMode,
    peopleFilters,
    peopleVersion,
    deferredPeopleFilters,
    filters,
    setFilters,
    deferredSearch,
    providersPath,
    attributeValueOptionsPath,
    syncQuery,
    setSearch,
    setServerFilter,
    handlePeopleFiltersChange,
    resetPeopleFilters,
    refreshPeople,
  } = useProvidersPageFilters({
    forceNonMedical: permissions.forceNonMedical,
    searchParams,
    setSearchParams,
  });

  const {
    effectivePeopleFilters,
    existingDoctorOptions,
    existingDoctorOptionsBusy,
    existingDoctorOptionsError,
    providerFinancialSummary,
    providerFinancialSummaryBusy,
    providerFinancialSummaryError,
    relationshipProviderOptions,
    filterAttributeKeys,
    filterAttributeValueOptions,
    refreshList,
    refreshDetail,
    refreshInsuranceProviderOptions,
  } = useProvidersPageData({
    pageState,
    dispatchPageState,
    detailPageMode,
    detailRouteId,
    searchParams,
    permissions,
    canViewPatients,
    canViewCompanyFinance,
    catalogPersonContext,
    filters,
    setFilters,
    syncQuery,
    providersPath,
    attributeValueOptionsPath,
    catalogMode,
    deferredPeopleFilters,
    peopleFilters,
    peopleVersion,
  });

  const actions = useProvidersPageActions({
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
  });

  const {
    sortStack,
    providers,
    listBusy,
    listError,
    taxonomyNodes,
    specializations,
    insuranceProviders,
    staffRoles,
    parentProviderOptions,
    peopleRows,
    peoplePatientOptions,
    peopleBusy,
    peopleError,
    selectedId,
    detail,
    detailBusy,
    detailError,
    providerError,
    providerActionBusy,
    doctorBusy,
    relationshipBusy,
    serviceBusy,
    staffBusy,
  } = pageState;

  const toggleMobileFilters = useCallback(
    () => setMobileFiltersOpen((current) => !current),
    [],
  );

  const handleProviderTypeChange = useCallback(
    (nextType: string) => {
      setFilters((current) => ({
        ...current,
        providerType: nextType,
        specializations: nextType === "non_medical" ? "" : current.specializations,
        insuranceProvider: nextType === "non_medical" ? "" : current.insuranceProvider,
        taxonomyNodeId: "",
        taxonomyAttributeKey: "",
        taxonomyAttributeValue: "",
      }));
      syncQuery({
        provider_type: nextType || null,
        specializations:
          nextType === "non_medical" ? null : filters.specializations || null,
        insurance:
          nextType === "non_medical" ? null : filters.insuranceProvider || null,
        taxonomy: null,
        attr_key: null,
        attr_value: null,
      });
    },
    [filters.insuranceProvider, filters.specializations, setFilters, syncQuery],
  );

  const handleTaxonomyNodeChange = useCallback(
    (nextValue: string) => {
      setFilters((current) => ({
        ...current,
        taxonomyNodeId: nextValue,
        taxonomyAttributeKey: "",
        taxonomyAttributeValue: "",
      }));
      syncQuery({
        taxonomy: nextValue || null,
        attr_key: null,
        attr_value: null,
      });
    },
    [setFilters, syncQuery],
  );

  const handleTaxonomyAttributeKeyChange = useCallback(
    (nextKey: string) => {
      setFilters((current) => ({
        ...current,
        taxonomyAttributeKey: nextKey,
        taxonomyAttributeValue: "",
      }));
      syncQuery({
        attr_key: nextKey || null,
        attr_value: null,
      });
    },
    [setFilters, syncQuery],
  );

  const { openProvider, openProviderPerson } = actions;

  const handleOpenCatalogPerson = useCallback(
    (_personId: string, row: (typeof peopleRows)[number]) => openProviderPerson(row),
    [openProviderPerson],
  );

  const handleOpenCatalogProvider = useCallback(
    (providerId: string) => openProvider(providerId),
    [openProvider],
  );

  const effectiveSortStack = useMemo(
    () => (deferredSearch.trim() ? [] : sortStack),
    [deferredSearch, sortStack],
  );

  const { sortedAndFilteredProviders } = useProvidersListTableModel({
    deferredSearch: "",
    includeColumns: false,
    lang,
    providers,
    sortStack: effectiveSortStack,
    tr,
  });

  const canManagePeople = detail
    ? canManageProviderPeople(user, detail.provider_type)
    : false;

  const sharedDetailSectionProps = {
    detail,
    detailBusy,
    detailError,
    providerError,
    providerActionBusy,
    permissions,
    canViewTaskManager,
    canListDocuments,
    canManagePeople,
    financialSummary: providerFinancialSummary,
    financialSummaryBusy: providerFinancialSummaryBusy,
    financialSummaryError: providerFinancialSummaryError,
    onOpenFinancialStatement:
      canViewCompanyFinance && detail
        ? () => {
            staffGo(`/company-finance?provider=${detail.id}&statement=1`);
          }
        : undefined,
    onActivate: () => actions.handleToggleProvider(true),
    onDeactivate: () => actions.handleToggleProvider(false),
    onDelete: actions.handleDeleteProvider,
    onOpenProvider: actions.openProvider,
    doctorBusy,
    relationshipBusy,
    onNewDoctor: () => {
      setProvidersPageField("doctorError", "");
      setProvidersPageField("doctorForm", blankDoctorForm());
      setProvidersPageField("doctorDialogOpen", true);
    },
    onOpenDoctor: (doctor: DoctorSummary) => {
      if (!detail) return;
      actions.setDoctorDetailView({
        source: "provider",
        providerName: detail.name,
        providerType: detail.provider_type,
        doctor,
      });
    },
    onEditDoctor: (doctor: DoctorSummary) => {
      setProvidersPageField("doctorError", "");
      setProvidersPageField("doctorForm", doctorToForm(doctor));
      setProvidersPageField("doctorDialogOpen", true);
    },
    onDeleteDoctor: actions.handleDeleteDoctor,
    onNewRelationship: (sourceDoctorId: string) =>
      actions.openDoctorRelationshipForm(sourceDoctorId),
    onEditRelationship: actions.openDoctorRelationshipForm,
    onDeleteRelationship: actions.handleDeleteDoctorRelationship,
    staffBusy,
    staffRoles,
    onManageStaffRoles: permissions.canManageRegistry ? actions.openStaffRoleManager : undefined,
    onNewStaff: () => {
      setProvidersPageField("staffError", "");
      setProvidersPageField("staffForm", blankStaffForm());
      setProvidersPageField("staffDialogOpen", true);
    },
    onOpenStaff: (staff: ProviderStaff) => {
      if (!detail) return;
      actions.setStaffDetailView({
        source: "provider",
        providerName: detail.name,
        staff,
      });
    },
    onEditStaff: (staff: ProviderStaff) => {
      setProvidersPageField("staffError", "");
      setProvidersPageField("staffForm", staffToForm(staff));
      setProvidersPageField("staffDialogOpen", true);
    },
    onDeleteStaff: actions.handleDeleteStaff,
    serviceBusy,
    taxonomyNodes,
    onNewService: () => {
      if (!detail) return;
      setProvidersPageField("serviceError", "");
      setProvidersPageField(
        "serviceForm",
        blankServiceForm(detail.provider_type === "medical" ? "range" : "fixed"),
      );
      setProvidersPageField("serviceDialogOpen", true);
    },
    onEditService: (service: ProviderDetail["services"][number]) => {
      setProvidersPageField("serviceError", "");
      setProvidersPageField("serviceForm", serviceToForm(service));
      setProvidersPageField("serviceDialogOpen", true);
    },
    onDeleteService: actions.handleDeleteService,
  };

  if (!permissions.canViewPage) {
    return (
      <div className="space-y-6">
        <section className={cardClass("p-8")}>
          <h1 className="text-2xl font-semibold tracking-tight text-foreground">
            {t.providers_no_access_title}
          </h1>
          <p className="mt-3 max-w-2xl text-sm leading-7 text-muted-foreground">
            {t.providers_no_access_body}
          </p>
        </section>
      </div>
    );
  }

  return (
    <>
      {detailPageMode ? (
        <Suspense
          fallback={
            <SectionLoadingFallback
              label={l("providers_loading_provider")}
              minHeight="min-h-[520px]"
            />
          }
        >
          <LazyProviderDetailPageView
            {...sharedDetailSectionProps}
            onEdit={actions.openProviderEditSheet}
          />
        </Suspense>
      ) : (
        <div className="space-y-4">
          <PageHeader
            title={providerPageCopy.title}
            description={providerPageCopy.subtitle}
            actions={
              permissions.canCreateProvider ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5"
                  onClick={actions.openCreateSheet}
                >
                  <Plus className="size-4" />
                  {providerPageCopy.newLabel}
                </Button>
              ) : null
            }
          />

          <div
            role="group"
            aria-label={providerPageCopy.title}
            className="mx-auto flex w-fit max-w-full flex-wrap justify-center gap-1 rounded-lg border border-border bg-card p-1"
          >
            <Button
              type="button"
              variant="ghost"
              data-workspace-tab
              aria-pressed={catalogMode === "providers"}
              size="sm"
              className="h-8 rounded-md px-3"
              onClick={() => setCatalogMode("providers")}
            >
              <Building2 aria-hidden="true" className="size-4" />
              {providerPageCopy.title}
            </Button>
            <Button
              type="button"
              variant="ghost"
              data-workspace-tab
              aria-pressed={catalogMode === "people"}
              size="sm"
              className="h-8 rounded-md px-3"
              onClick={() => setCatalogMode("people")}
            >
              <UsersRound aria-hidden="true" className="size-4" />
              {providerPageCopy.peopleLabel}
            </Button>
          </div>

          {catalogMode === "providers" ? (
            <div className="overflow-hidden rounded-lg bg-card">
              <ProvidersListToolbar
                filters={filters}
                permissions={permissions}
                taxonomyNodes={taxonomyNodes}
                specializations={specializations}
                insuranceProviders={insuranceProviders}
                filterAttributeKeys={filterAttributeKeys}
                filterAttributeValueOptions={filterAttributeValueOptions}
                mobileFiltersOpen={mobileFiltersOpen}
                onToggleMobileFilters={toggleMobileFilters}
                onSearchChange={setSearch}
                onProviderTypeChange={handleProviderTypeChange}
                onTaxonomyNodeChange={handleTaxonomyNodeChange}
                onTaxonomyAttributeKeyChange={handleTaxonomyAttributeKeyChange}
                onServerFilterChange={setServerFilter}
              />

              {listError ? (
                <div className="border-b border-border/60 px-3 py-2">
                  <Banner tone="error">{listError}</Banner>
                </div>
              ) : null}

              {listBusy && providers.length === 0 ? (
                <div className="flex min-h-[360px] items-center justify-center text-sm text-muted-foreground">
                  <span className="inline-flex items-center gap-2">
                    <LoaderCircle className="size-4 animate-spin" />
                    {t.common_loading}
                  </span>
                </div>
              ) : sortedAndFilteredProviders.length > 0 ? (
                <ProviderHierarchyTimeline
                  className="rounded-none border-0 shadow-none"
                  lang={lang}
                  providers={sortedAndFilteredProviders}
                  selectedProviderId={selectedId}
                  tr={tr}
                  onProviderClick={actions.openProvider}
                />
              ) : (
                <div className="flex min-h-[260px] items-center justify-center text-sm text-muted-foreground">
                  {t.patients_no_match}
                </div>
              )}
            </div>
          ) : (
            <Suspense fallback={<SectionLoadingFallback label={t.common_loading} />}>
              <LazyProviderPeopleCatalog
                rows={peopleRows}
                forceNonMedical={permissions.forceNonMedical}
                filters={effectivePeopleFilters}
                insuranceProviders={insuranceProviders}
                patients={peoplePatientOptions}
                providers={parentProviderOptions}
                taxonomyNodes={taxonomyNodes}
                specializations={specializations}
                staffRoles={staffRoles}
                loading={peopleBusy}
                error={peopleError}
                onFiltersChange={handlePeopleFiltersChange}
                onResetFilters={resetPeopleFilters}
                onRetry={refreshPeople}
                onOpenPerson={handleOpenCatalogPerson}
                onOpenProvider={handleOpenCatalogProvider}
              />
            </Suspense>
          )}
        </div>
      )}

      <ProvidersPageOverlays
        detailPageMode={detailPageMode}
        pageState={pageState}
        dispatchPageState={dispatchPageState}
        permissions={permissions}
        createTitle={providerPageCopy.newLabel}
        createDescription={providerPageCopy.createDescription}
        sharedDetailSectionProps={sharedDetailSectionProps}
        providerEditOpen={actions.providerEditOpen}
        catalogPersonContext={catalogPersonContext}
        doctorDetailView={actions.doctorDetailView}
        staffDetailView={actions.staffDetailView}
        relationshipDeleteTarget={actions.relationshipDeleteTarget}
        relationshipProviderOptions={relationshipProviderOptions}
        existingDoctorOptions={existingDoctorOptions}
        existingDoctorOptionsBusy={existingDoctorOptionsBusy}
        existingDoctorOptionsError={existingDoctorOptionsError}
        onCreateProvider={actions.handleCreateProvider}
        onUpdateProvider={actions.handleUpdateProvider}
        onDetailSheetOpenChange={actions.handleDetailSheetOpenChange}
        onProviderEditOpenChange={actions.handleProviderEditOpenChange}
        onCloseDoctorDetailView={() => actions.setDoctorDetailView(null)}
        onEditDoctorFromDetailView={actions.editDoctorFromDetailView}
        onNewRelationshipFromDoctorDetail={(doctorId) =>
          actions.openDoctorRelationshipForm(doctorId)
        }
        onDeleteDoctorRelationship={actions.handleDeleteDoctorRelationship}
        onCloseStaffDetailView={() => actions.setStaffDetailView(null)}
        onEditStaffFromDetailView={actions.editStaffFromDetailView}
        onDoctorDialogOpenChange={actions.handleDoctorDialogOpenChange}
        onDoctorSubmit={actions.handleDoctorSubmit}
        onSelectExistingDoctor={actions.handleExistingDoctorSelect}
        onRelationshipDialogOpenChange={actions.handleRelationshipDialogOpenChange}
        onDoctorRelationshipSubmit={actions.handleDoctorRelationshipSubmit}
        onRelationshipTargetProviderChange={actions.handleRelationshipTargetProviderChange}
        onServiceDialogOpenChange={actions.handleServiceDialogOpenChange}
        onServiceSubmit={actions.handleServiceSubmit}
        onStaffDialogOpenChange={actions.handleStaffDialogOpenChange}
        onStaffSubmit={actions.handleStaffSubmit}
        onOpenSpecializationManager={actions.openSpecializationManager}
        onCreateSpecialization={actions.handleCreateSpecialization}
        onUpdateSpecialization={actions.handleUpdateSpecialization}
        onToggleSpecialization={actions.handleToggleSpecialization}
        onDeleteSpecialization={actions.handleDeleteSpecialization}
        onCreateStaffRole={actions.handleCreateStaffRole}
        onUpdateStaffRole={actions.handleUpdateStaffRole}
        onToggleStaffRole={actions.handleToggleStaffRole}
        onCancelDeleteRelationship={() => actions.setRelationshipDeleteTarget(null)}
        onConfirmDeleteRelationship={actions.confirmDeleteDoctorRelationship}
      />
    </>
  );
}

function ProvidersPage(...args: Parameters<typeof useProvidersPageContent>) {
  const { user } = useAuth();
  const content = useProvidersPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "providers.edit")}>{content}</ReadOnlyScope>;
}

function ProviderDetailPage() {
  const { id } = useParams<{ id: string }>();
  return <ProvidersPage detailRouteId={id ?? ""} />;
}

export { ProviderDetailPage, ProvidersPage };
