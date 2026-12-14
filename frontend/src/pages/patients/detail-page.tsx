import {
  lazy,
  Suspense,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
} from "react";
import { useParams } from "react-router-dom";
import { ArrowLeft, LoaderCircle } from "lucide-react";

import { ReadOnlyScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import {
  inputClass as formInputClassName,
  textareaClass as formTextareaClassName,
} from "@/components/ui-shell";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import { newRequestForPersonHref } from "@/pages/leads/model/lead-source-person";

import { usePatientDetailCoreData } from "./data/use-patient-detail-core-data";
import { usePatientDetailTabData } from "./data/use-patient-detail-tab-data";
import { usePatientInvoiceDunningEvents } from "./data/use-patient-invoice-dunning-events";
import { isPatientDetailTabReadOnly } from "./model/detail-model";
import {
  CONTRACT_STATUS_OPTIONS,
  ROLE_COLORS,
  STATUS_COLORS,
  fieldVal,
  fmtDate,
  fmtDateTime,
  genderLbl,
  insuranceLbl,
  moneyValueNumber,
  nextDunningLevel,
  patientName,
  priorityBadgeClass,
  roleLbl,
  timelineEntityDotClass,
  timelineItemSurfaceClass,
  usePatientDetailLanguageHelpers,
  type ContractStatus,
} from "./model/detail-page-helpers";
import { derivePatientDetailCapabilities } from "./model/detail-page-state";
import { patientInitials } from "./model/list-model";
import { patientWorkspaceNavigation } from "./model/patient-navigation";
import { usePatientDetailActions } from "./ui/hooks/use-patient-detail-actions";
import { usePatientDetailDerived } from "./ui/hooks/use-patient-detail-derived";
import { usePatientDetailFinancialActions } from "./ui/hooks/use-patient-detail-financial-actions";
import { usePatientDetailPageState } from "./ui/hooks/use-patient-detail-page-state";
import { ProcessingRestrictionBanner } from "./ui/shared/processing-restriction-banner";
import { PatientDetailWorkspaceContent } from "./ui/workspace/patient-detail-workspace-content";
import { preloadPatientWorkspaceTab } from "./ui/workspace/patient-workspace-tab-loaders";

const loadPatientDetailOverlayLayers = () => import("./ui/workspace/patient-detail-overlay-layers");

const LazyPatientDetailOverlayLayers = lazy(async () => {
  const mod = await loadPatientDetailOverlayLayers();
  return { default: mod.PatientDetailOverlayLayers };
});

function preloadPatientDetailOverlayLayers() {
  void loadPatientDetailOverlayLayers();
}

const spaciousTextareaClassName = cn(formTextareaClassName, "min-h-[104px]");

export function PatientDetailPage() {
  const {
    appointmentCarePathKindLabel,
    appointmentTypeLabel,
    fmtMoney,
    invoiceTypeLabel,
    orderPhaseLabel,
    patientDetailStatusLabel,
    priorityLabel,
    relationTypeLabel,
  } = usePatientDetailLanguageHelpers();
  const { id } = useParams<{ id: string }>();
  const { staffGo, canStaffPath } = useStaffNavigate();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t]);

  const capabilities = derivePatientDetailCapabilities(user, canStaffPath);
  const {
    canManage,
    canCreateOrders,
    canCreateTasks,
    canManageRelations,
    canCreateLeadForRelation,
    canViewOperationalSurface,
    canViewCareHistory,
    canViewAppointments,
    canViewAssignments,
    canLoadAssignableStaff,
    canViewClinical,
    canUseMedicationAi,
    canViewDocuments,
    canOpenDocumentsWorkspace,
    canManageDocuments,
    canImportClinicalDocuments,
    canViewContracts,
    canManageContracts,
    canViewInvoices,
    canViewFinance,
    canManageInvoices,
    canEditPatientProfile,
    canExportPatientCompliance,
    canOpenComplianceWorkspace,
    canPrintPatientLabel,
    canManageWorkflowChecklist,
  } = capabilities;

  const {
    pageState,
    setActionErrorState,
    setSelectedAssignee,
    setAssignBusy,
    setTabActionError,
    setProfileEditorOpen,
    setLegalStatusSheetOpen,
    setNotesSheetOpen,
    setAppointmentSheetOpen,
    setRelationEditorOpen,
    setEditingRelation,
    setDocumentUploadOpen,
    setContractCreateOpen,
    setContractCreateForm,
    setContractBusy,
    setContractStatusId,
    setContractStatusForm,
    setInvoiceManageId,
    setInvoiceStatusForm,
    setInvoiceBusy,
    setDunningBusy,
    setDunningNote,
    setComplianceExportBusy,
    setPatientLabelBusy,
    setWorkflowBusy,
    setWorkflowForm,
    setDocumentStatusFilter,
    setDocumentCategoryFilter,
    setTimelineEntityFilter,
    setTimelineCategoryFilter,
    setTimelineSourceFilter,
    setTimelineRangeFilter,
    setTimelineSearch,
    setTimelineOffset,
    reload,
    handleTabChange,
    handleResetDocumentFilters,
    handleResetTimelineFilters,
  } = usePatientDetailPageState({
    id,
    capabilities,
  });

  const {
    actionErrorState,
    selectedAssignee,
    assignBusy,
    activeTab,
    version,
    tabVersion,
    tabActionError,
    profileEditorOpen,
    legalStatusSheetOpen,
    notesSheetOpen,
    appointmentSheetOpen,
    relationEditorOpen,
    editingRelation,
    documentUploadOpen,
    contractCreateOpen,
    contractCreateForm,
    contractBusy,
    contractStatusId,
    contractStatusForm,
    invoiceManageId,
    invoiceStatusForm,
    invoiceBusy,
    dunningBusy,
    dunningNote,
    complianceExportBusy,
    patientLabelBusy,
    workflowBusy,
    workflowForm,
    documentStatusFilter,
    documentCategoryFilter,
    timelineEntityFilter,
    timelineCategoryFilter,
    timelineSourceFilter,
    timelineRangeFilter,
    timelineSearch,
    timelineOffset,
  } = pageState;

  // Download the active tab's lazy JS chunk in parallel with GET /patients/:id
  // so opening a patient card does not serialize data fetch -> chunk download -> tab fetch.
  useEffect(() => {
    preloadPatientWorkspaceTab(activeTab);
  }, [activeTab]);

  const timelineLimit = 50;
  const deferredTimelineSearch = useDeferredValue(timelineSearch);
  const readOnlyActive = isPatientDetailTabReadOnly(user, activeTab);

  const {
    assignments,
    coreError,
    detail,
    loading,
    staff,
  } = usePatientDetailCoreData({
    canLoadAssignableStaff,
    canViewAssignments,
    loadAssignableStaff: canLoadAssignableStaff && activeTab === "curators",
    id,
    version,
  });

  const {
    appointments,
    contracts,
    documentAlerts,
    documents,
    financialLedger,
    financialSummary,
    invoices,
    orders,
    relations,
    servicePackages,
    tabError,
    tabLoading,
    timeline,
    timelineCategoryFacets,
    timelineSourceFacets,
    timelineSummary,
    timelineTotal,
    workflowChecklist,
  } = usePatientDetailTabData({
    activeTab,
    canViewAppointments,
    canViewCareHistory,
    canViewContracts,
    canViewDocuments,
    canViewInvoices,
    canViewOperationalSurface,
    deferredTimelineSearch,
    id,
    tabVersion,
    timelineCategoryFilter,
    timelineEntityFilter,
    timelineLimit,
    timelineOffset,
    timelineRangeFilter,
    timelineSourceFilter,
  });

  const { appendDunningEvent, dunningEvents } = usePatientInvoiceDunningEvents(invoiceManageId);
  const error =
    (actionErrorState.patientId === (id ?? "") ? actionErrorState.message : "") || coreError;
  const workspaceTabs = useMemo(
    () => patientWorkspaceNavigation(user, lang, t),
    [lang, t, user],
  );

  const {
    assignableStaff,
    activeWorkflowAssignees,
    defaultWorkflowOwnerUserId,
    timelineCategoryOptions,
    timelineSourceOptions,
    filteredTimeline,
    groupedTimeline,
    localizedTimelineRangeOptions,
    timelineHasNextPage,
    workflowChecklistGroups,
    legalStatus,
    legalStatusChecklist,
    legalStatusCompletion,
    documentStatusOptions,
    documentCategoryOptions,
    filteredDocuments,
    hasDocumentFilters,
    contractSignedCount,
    contractPendingCount,
    invoiceOutstandingAmount,
    invoicePaidAmountTotal,
    invoiceOpenCount,
    invoiceOverdueCount,
    hasTimelineFilters,
  } = usePatientDetailDerived({
    id,
    user,
    lang,
    l,
    canManage,
    reload,
    activeTab,
    detail,
    staff,
    assignments,
    documents,
    contracts,
    invoices,
    timeline,
    timelineTotal,
    timelineCategoryFacets,
    timelineSourceFacets,
    workflowChecklist,
    documentStatusFilter,
    documentCategoryFilter,
    timelineEntityFilter,
    timelineCategoryFilter,
    timelineSourceFilter,
    timelineRangeFilter,
    deferredTimelineSearch,
    timelineOffset,
  });

  const effectiveWorkflowForm = useMemo(
    () =>
      workflowForm.ownerUserId || !defaultWorkflowOwnerUserId
        ? workflowForm
        : { ...workflowForm, ownerUserId: defaultWorkflowOwnerUserId },
    [defaultWorkflowOwnerUserId, workflowForm],
  );

  const {
    documentUploadInitialForm,
    profileEditorFocus,
    handleAssign,
    handleAddWorkflowItem,
    handleCompleteWorkflowItem,
    handleProfileEditorOpenChange,
    handleRelationEditorOpenChange,
    handleDocumentUploadOpenChange,
    openProfileEditor,
    openCreateRelation,
    openEditRelation,
    handleDeleteRelation,
    handleLinkRelation,
    openDocumentUpload,
    handleExportPatientCompliance,
    handlePatientLabelSelect,
    handleTogglePatientActivation,
    handleRevokeAssignment,
  } = usePatientDetailActions({
    id,
    detail,
    lang,
    t,
    l,
    selectedAssignee,
    workflowBusy,
    workflowForm: effectiveWorkflowForm,
    preloadOverlayLayers: preloadPatientDetailOverlayLayers,
    reload,
    setActionErrorState,
    setSelectedAssignee,
    setAssignBusy,
    setTabActionError,
    setProfileEditorOpen,
    setRelationEditorOpen,
    setEditingRelation,
    setDocumentUploadOpen,
    setComplianceExportBusy,
    setPatientLabelBusy,
    setWorkflowBusy,
    setWorkflowForm,
  });

  const {
    contractError,
    invoiceStatusError,
    dunningError,
    contractSignedScanFile,
    setContractSignedScanFile,
    contractStatusScanFile,
    setContractStatusScanFile,
    mayImportSignedContractScan,
    managedInvoice,
    managedInvoiceReleased,
    invoiceStatusNeedsReason,
    availableInvoiceStatusOptions,
    openCreateContract,
    openContractStatusEditor,
    handleCloseContractStatus,
    handleContractCreateOpenChange,
    handleCreateContract,
    handleSaveContractStatus,
    openInvoiceManager,
    handleCloseInvoiceManager,
    handleInvoiceStatusValueChange,
    handleSaveInvoiceStatus,
    handleCreateDunning,
  } = usePatientDetailFinancialActions({
    id,
    userRole: user?.role,
    lang,
    t,
    l,
    invoices,
    dunningEvents,
    appendDunningEvent,
    preloadOverlayLayers: preloadPatientDetailOverlayLayers,
    reload,
    contractBusy,
    contractCreateForm,
    contractStatusId,
    contractStatusForm,
    invoiceBusy,
    invoiceManageId,
    invoiceStatusForm,
    dunningBusy,
    dunningNote,
    setTabActionError,
    setContractCreateOpen,
    setContractCreateForm,
    setContractBusy,
    setContractStatusId,
    setContractStatusForm,
    setInvoiceManageId,
    setInvoiceStatusForm,
    setInvoiceBusy,
    setDunningBusy,
    setDunningNote,
  });

  const handleOpenAppointment = useCallback(
    (appointmentId: string) => {
      staffGo(`/appointments?appointment=${appointmentId}`);
    },
    [staffGo],
  );
  const handleOpenInvoice = useCallback((invoiceId: string) => {
    window.open(`/invoices?invoice=${invoiceId}`, "_blank", "noopener,noreferrer");
  }, []);
  const handleOpenOrder = useCallback(
    (orderId: string) => {
      staffGo(`/orders/${orderId}?patient=${id}`);
    },
    [id, staffGo],
  );
  const handleNewRequestForPerson = useMemo(
    () =>
      canCreateLeadForRelation && id
        ? (relation: { id: string }) => {
            staffGo(newRequestForPersonHref({ patient_id: id, relation_id: relation.id }));
          }
        : undefined,
    [canCreateLeadForRelation, id, staffGo],
  );
  const handleOpenPatient = useCallback(
    (patientId: string) => {
      staffGo(`/patients/${patientId}`);
    },
    [staffGo],
  );
  const handleWorkflowDueDateChange = useCallback(
    (value: string) => {
      setWorkflowForm((current) => ({ ...current, dueDate: value }));
    },
    [setWorkflowForm],
  );
  const handleWorkflowItemTextChange = useCallback(
    (value: string) => {
      setWorkflowForm((current) => ({ ...current, itemText: value }));
    },
    [setWorkflowForm],
  );
  const handleWorkflowOwnerChange = useCallback(
    (value: string) => {
      setWorkflowForm((current) => ({ ...current, ownerUserId: value }));
    },
    [setWorkflowForm],
  );
  const handleWorkflowPriorityChange = useCallback(
    (value: string) => {
      setWorkflowForm((current) => ({ ...current, priority: value }));
    },
    [setWorkflowForm],
  );

  const hasActiveOverlayLayer =
    profileEditorOpen ||
    relationEditorOpen ||
    documentUploadOpen ||
    contractCreateOpen ||
    Boolean(contractStatusId) ||
    Boolean(invoiceManageId);

  if (loading) {
    return (
      <ReadOnlyScope active={readOnlyActive}>
        <div className="flex items-center justify-center py-20">
          <LoaderCircle className="size-6 animate-spin text-muted-foreground" />
        </div>
      </ReadOnlyScope>
    );
  }

  if (error || !detail) {
    return (
      <ReadOnlyScope active={readOnlyActive}>
        <div className="space-y-3">
          <Button
            variant="ghost"
            size="sm"
            className="h-9 gap-1.5 rounded-lg"
            onClick={() => staffGo("/patients")}
          >
            <ArrowLeft className="size-4" /> {t.patients_title}
          </Button>
          <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
            {error || t.common_failed_load}
          </div>
        </div>
      </ReadOnlyScope>
    );
  }

  const initials = patientInitials(detail);
  const workflowItemCount = workflowChecklist?.items.length ?? 0;

  const legalFlags =
    detail.legal_status && typeof detail.legal_status === "object"
      ? (detail.legal_status as Record<string, unknown>)
      : {};
  const canTogglePatientActivation =
    (user?.role === "ceo" || user?.role === "patient_manager") &&
    hasCapability(user, "patients.edit") &&
    detail.lifecycle_status !== "prospective" &&
    (legalFlags.processing_restricted !== true || detail.is_active) &&
    !legalFlags.anonymized_at;
  const canRevokeAssignments = user?.role === "ceo" || user?.role === "patient_manager";

  return (
    <ReadOnlyScope active={readOnlyActive}>
      <ProcessingRestrictionBanner
        patientId={id ?? ""}
        legalStatus={detail?.legal_status}
        canLift={user?.role === "ceo" || user?.role === "it_admin"}
        formatDateTime={fmtDateTime}
        l={l}
        onLifted={reload}
      />
      <PatientDetailWorkspaceContent
        activeTab={activeTab}
        activeWorkflowAssignees={activeWorkflowAssignees}
        appointmentCarePathKindLabel={appointmentCarePathKindLabel}
        appointmentSheetOpen={appointmentSheetOpen}
        appointmentTypeLabel={appointmentTypeLabel}
        appointments={appointments}
        assignBusy={assignBusy}
        assignments={assignments}
        assignableStaff={assignableStaff}
        canCreateOrders={canCreateOrders}
        canViewLeads={canStaffPath("/leads")}
        canCreateTasks={canCreateTasks}
        canEditPatientProfile={canEditPatientProfile}
        canExportPatientCompliance={canExportPatientCompliance}
        canImportClinicalDocuments={canImportClinicalDocuments}
        canManage={canManage}
        canRevokeAssignments={canRevokeAssignments}
        canManageContracts={canManageContracts}
        canManageDocuments={canManageDocuments}
        canManageInvoices={canManageInvoices}
        canManageRelations={canManageRelations}
        canManageWorkflowChecklist={canManageWorkflowChecklist}
        canOpenComplianceWorkspace={canOpenComplianceWorkspace}
        canOpenDocumentsWorkspace={canOpenDocumentsWorkspace}
        canPrintPatientLabel={canPrintPatientLabel}
        canUseMedicationAi={canUseMedicationAi}
        canViewAppointments={canViewAppointments}
        canViewAssignments={canViewAssignments}
        canViewCareHistory={canViewCareHistory}
        canViewClinical={canViewClinical}
        canViewContracts={canViewContracts}
        canViewDocuments={canViewDocuments}
        canViewInvoices={canViewInvoices}
        canViewFinance={canViewFinance}
        canViewOperationalSurface={canViewOperationalSurface}
        complianceExportBusy={complianceExportBusy}
        contractPendingCount={contractPendingCount}
        contractSignedCount={contractSignedCount}
        contracts={contracts}
        detail={detail}
        documentAlerts={documentAlerts}
        documentCategoryFilter={documentCategoryFilter}
        documentCategoryOptions={documentCategoryOptions}
        documentStatusFilter={documentStatusFilter}
        documentStatusOptions={documentStatusOptions}
        documents={documents}
        documentsFilenameLabel={t.documents_filename}
        appointmentsTypeLabel={t.appointments_type}
        usersStatusLabel={t.users_status}
        patientsAssignedByLabel={t.patients_assigned_by}
        usersCreatedLabel={t.users_created}
        emptyOrdersLabel={l("patients_no_orders_have_been_recorded_for_this_patient_yet")}
        emptyAppointmentsLabel={l("patients_no_appointments_are_scheduled_for_this_patient_yet")}
        fieldValue={fieldVal}
        filteredDocuments={filteredDocuments}
        filteredTimeline={filteredTimeline}
        financialLedger={financialLedger}
        financialSummary={financialSummary}
        formatDate={fmtDate}
        formatDateTime={fmtDateTime}
        formatMoney={fmtMoney}
        formInputClassName={formInputClassName}
        genderLabel={genderLbl}
        groupedTimeline={groupedTimeline}
        handleExportPatientCompliance={handleExportPatientCompliance}
        handleTabChange={handleTabChange}
        hasDocumentFilters={hasDocumentFilters}
        hasTimelineFilters={hasTimelineFilters}
        id={id}
        initials={initials}
        insuranceLabel={insuranceLbl}
        invoiceOpenCount={invoiceOpenCount}
        invoiceOutstandingAmount={invoiceOutstandingAmount}
        invoiceOverdueCount={invoiceOverdueCount}
        invoicePaidAmountTotal={invoicePaidAmountTotal}
        invoiceTypeLabel={invoiceTypeLabel}
        invoices={invoices}
        lang={lang}
        l={l}
        legalStatus={legalStatus}
        legalStatusChecklist={legalStatusChecklist}
        legalStatusCompletion={legalStatusCompletion}
        legalStatusSheetOpen={legalStatusSheetOpen}
        localizedTimelineRangeOptions={localizedTimelineRangeOptions}
        moneyValueNumber={moneyValueNumber}
        notesSheetOpen={notesSheetOpen}
        onAppointmentSheetOpenChange={setAppointmentSheetOpen}
        onAssign={handleAssign}
        onCreateContract={openCreateContract}
        onCreateRelation={openCreateRelation}
        onDeleteRelation={handleDeleteRelation}
        onDocumentGenerated={reload}
        onDocumentCategoryFilterChange={setDocumentCategoryFilter}
        onDocumentStatusFilterChange={setDocumentStatusFilter}
        onEditContractStatus={openContractStatusEditor}
        onEditRelation={openEditRelation}
        onLinkRelation={handleLinkRelation}
        onLegalStatusSheetOpenChange={setLegalStatusSheetOpen}
        onManageInvoice={openInvoiceManager}
        onNotesSheetOpenChange={setNotesSheetOpen}
        onOpenAppointment={handleOpenAppointment}
        onOpenInvoice={handleOpenInvoice}
        onOpenOrder={handleOpenOrder}
        onNewRequestForPerson={handleNewRequestForPerson}
        onOpenPatient={handleOpenPatient}
        onOpenProfileEditor={openProfileEditor}
        onOpenUpload={openDocumentUpload}
        onPreloadOverlayLayers={preloadPatientDetailOverlayLayers}
        onPrintPatientLabel={handlePatientLabelSelect}
        onResetDocumentFilters={handleResetDocumentFilters}
        onResetTimelineFilters={handleResetTimelineFilters}
        onRevokeAssignment={handleRevokeAssignment}
        onSelectedAssigneeChange={setSelectedAssignee}
        onTimelineCategoryFilterChange={setTimelineCategoryFilter}
        onTimelineEntityFilterChange={setTimelineEntityFilter}
        onTimelineOffsetChange={setTimelineOffset}
        onTimelineRangeFilterChange={setTimelineRangeFilter}
        onTimelineSearchChange={setTimelineSearch}
        onTimelineSourceFilterChange={setTimelineSourceFilter}
        onTogglePatientActivation={
          canTogglePatientActivation ? handleTogglePatientActivation : undefined
        }
        onWorkflowCompleteItem={handleCompleteWorkflowItem}
        onWorkflowDueDateChange={handleWorkflowDueDateChange}
        onWorkflowItemTextChange={handleWorkflowItemTextChange}
        onWorkflowOwnerChange={handleWorkflowOwnerChange}
        onWorkflowPriorityChange={handleWorkflowPriorityChange}
        onWorkflowSubmit={handleAddWorkflowItem}
        orderPhaseLabel={orderPhaseLabel}
        orders={orders}
        patientDetailStatusLabel={patientDetailStatusLabel}
        patientLabelBusy={patientLabelBusy}
        patientName={patientName}
        priorityBadgeClass={priorityBadgeClass}
        priorityLabel={priorityLabel}
        relationTypeLabel={relationTypeLabel}
        relations={relations}
        reload={reload}
        reloadVersion={version}
        roleColors={ROLE_COLORS}
        roleLabel={roleLbl}
        selectedAssignee={selectedAssignee}
        servicePackages={servicePackages}
        staffGo={staffGo}
        statusColors={STATUS_COLORS}
        t={t}
        tabActionError={tabActionError}
        tabError={tabError}
        tabLoading={tabLoading}
        timeline={timeline}
        timelineCategoryFilter={timelineCategoryFilter}
        timelineCategoryOptions={timelineCategoryOptions}
        timelineEntityDotClass={timelineEntityDotClass}
        timelineEntityFilter={timelineEntityFilter}
        timelineHasNextPage={timelineHasNextPage}
        timelineItemSurfaceClass={timelineItemSurfaceClass}
        timelineLimit={timelineLimit}
        timelineOffset={timelineOffset}
        timelineRangeFilter={timelineRangeFilter}
        timelineSearch={timelineSearch}
        timelineSourceFilter={timelineSourceFilter}
        timelineSourceOptions={timelineSourceOptions}
        timelineSummary={timelineSummary}
        timelineTotal={timelineTotal}
        tr={tr}
        workflowBusy={workflowBusy}
        workflowChecklist={workflowChecklist}
        workflowChecklistGroups={workflowChecklistGroups}
        workflowForm={effectiveWorkflowForm}
        workflowItemCount={workflowItemCount}
        workspaceTabs={workspaceTabs}
      />

      {hasActiveOverlayLayer ? (
        <Suspense fallback={null}>
          <LazyPatientDetailOverlayLayers
            appointments={appointments}
            canManageInvoices={canManageInvoices}
            canManageRelations={canManageRelations}
            contractBusy={contractBusy}
            contractError={contractError}
            contractCreateForm={contractCreateForm}
            contractCreateOpen={contractCreateOpen}
            contractSignedScanFile={contractSignedScanFile}
            contractStatusForm={contractStatusForm}
            contractStatusId={contractStatusId}
            contractStatusScanFile={contractStatusScanFile}
            contractStatusOptions={CONTRACT_STATUS_OPTIONS}
            detail={detail}
            dictionary={tr}
            documentUploadOpen={documentUploadOpen}
            documentUploadInitialForm={documentUploadInitialForm}
            dunningBusy={dunningBusy}
            dunningError={dunningError}
            dunningEvents={dunningEvents}
            dunningNote={dunningNote}
            editingRelation={editingRelation}
            formatDate={fmtDate}
            formatDateTime={fmtDateTime}
            formatMoney={fmtMoney}
            invoiceBusy={invoiceBusy}
            invoiceManageId={invoiceManageId}
            invoiceNotesAreReason={invoiceStatusNeedsReason}
            invoiceNotesLocked={managedInvoiceReleased && !invoiceStatusNeedsReason}
            invoiceStatusError={invoiceStatusError}
            invoiceStatusForm={invoiceStatusForm}
            invoiceStatusOptions={availableInvoiceStatusOptions}
            managedInvoiceCurrency={managedInvoice?.currency ?? undefined}
            lang={lang}
            l={l}
            nextDunningLevel={nextDunningLevel}
            onCloseContractStatus={handleCloseContractStatus}
            onCloseInvoiceManager={handleCloseInvoiceManager}
            onContractCreateOpenChange={handleContractCreateOpenChange}
            onContractCreateSignedAtChange={(value) =>
              setContractCreateForm((current) => ({ ...current, signedAt: value }))
            }
            onContractCreateValidFromChange={(value) =>
              setContractCreateForm((current) => ({ ...current, validFrom: value }))
            }
            onContractCreateStatusChange={(value) =>
              setContractCreateForm((current) => ({
                ...current,
                status: value as ContractStatus,
              }))
            }
            onContractCreateSubmit={handleCreateContract}
            onContractSignedScanFileChange={
              mayImportSignedContractScan ? setContractSignedScanFile : undefined
            }
            onContractStatusSignedAtChange={(value) =>
              setContractStatusForm((current) => ({ ...current, signedAt: value }))
            }
            onContractStatusScanFileChange={
              mayImportSignedContractScan ? setContractStatusScanFile : undefined
            }
            onContractStatusSubmit={handleSaveContractStatus}
            onContractStatusValueChange={(value) =>
              setContractStatusForm((current) => ({
                ...current,
                status: value as ContractStatus,
              }))
            }
            onCreateDunning={handleCreateDunning}
            onDocumentUploadOpenChange={handleDocumentUploadOpenChange}
            onDunningNoteChange={setDunningNote}
            onError={setTabActionError}
            onInvoiceDueDateChange={(value) =>
              setInvoiceStatusForm((current) => ({ ...current, dueDate: value }))
            }
            invoiceReleasingDraft={
              managedInvoice?.status === "draft" && invoiceStatusForm.status === "sent"
            }
            invoicePaymentTermDays={managedInvoice?.payment_term_days}
            onInvoiceManageOpenChange={(open) => {
              if (!open) {
                handleCloseInvoiceManager();
              }
            }}
            onInvoiceNotesChange={(value) =>
              setInvoiceStatusForm((current) => ({ ...current, notes: value }))
            }
            onInvoicePaidAmountChange={(value) =>
              setInvoiceStatusForm((current) => ({ ...current, paidAmount: value }))
            }
            onInvoiceStatusSubmit={handleSaveInvoiceStatus}
            onInvoiceStatusValueChange={handleInvoiceStatusValueChange}
            onProfileEditorOpenChange={handleProfileEditorOpenChange}
            onRelationEditorOpenChange={handleRelationEditorOpenChange}
            onSaved={reload}
            orders={orders}
            patientId={id}
            patientDetailStatusLabel={patientDetailStatusLabel}
            profileEditorOpen={profileEditorOpen}
            profileEditorFocus={profileEditorFocus}
            relationEditorOpen={relationEditorOpen}
            textareaClassName={spaciousTextareaClassName}
          />
        </Suspense>
      ) : null}
    </ReadOnlyScope>
  );
}
