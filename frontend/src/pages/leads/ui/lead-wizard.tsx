import "./lead-wizard-layout.css";

import { useState } from "react";
import { CircleAlert, LoaderCircle } from "lucide-react";

import { ReadOnlyScope } from "@/components/read-only-scope";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";
import { SanctionsLeadBanner } from "@/pages/sanctions/components";

import {
  retentionCountdownHint,
  retentionDeadlineNotice,
  withFinalPeriod,
} from "../appearance/status-appearance";
import { leadDisplayName } from "../model/lead-display-name";
import { isConvertedLead } from "../model/lead-wizard-helpers";
import type { LeadWizardProps } from "../model/lead-wizard-types";
import { ClientFormEditContext } from "./lead-client-form-dialog";
import {
  PortalMarkerKindsContext,
  PortalUploadsProvider,
} from "./lead-wizard-portal-intake";
import { WizardDocumentRowErrorProvider } from "./wizard-document-row-error";
import {
  LeadWizardHeader,
  LeadWizardNextActionBar,
  LeadWizardStepNav,
} from "./wizard/lead-wizard-shell";
import { useLeadWizardState } from "./wizard/use-lead-wizard-state";
import {
  LeadConvertedBanner,
  LeadWizardPurgedDialog,
  WizardValidationBanner,
} from "./wizard/wizard-banners";
import { WizardFooter } from "./wizard/wizard-footer";
import { WizardSignatureJumpContext } from "./wizard/wizard-form-controls";
import { WizardOverlays } from "./wizard/wizard-overlays";
import { WizardStepContent } from "./wizard/wizard-step-content";

export {
  resolveServiceDescriptionTemplate,
  resolveServiceDescriptionItems,
} from "@/pages/orders/model/order-service-presentation";
export { SelectedWorkTypesSummary } from "@/pages/orders/ui/order-work-types-summary";
export type { ServiceLine } from "@/pages/orders/model/order-service-line";
export type { CommercialSaveFeedback } from "../model/lead-wizard-types";
export { withoutOutdatedRows } from "../model/lead-wizard-clinical-helpers";
export {
  draftFromExistingPatient,
  withConvertedOrderDocuments,
  withoutClearedUkrainianLanguage,
  withoutUnchangedClientFormAnswers,
} from "../model/lead-wizard-helpers";
export {
  calculateServiceLineEstimate,
  commercialReadinessFeedback,
  isEstimatedOutlaysLine,
  mergeCommercialQuoteReadiness,
  orderLinesDifferFromOrder,
  preferPersistedCommercialLines,
  quoteMatchesCurrentServices,
  withEstimatedOutlaysLast,
} from "../model/lead-wizard-commercial-helpers";

export function LeadWizard(props: LeadWizardProps) {
  const [createSession, setCreateSession] = useState(0);
  const [wasExisting, setWasExisting] = useState(false);
  const isNewCreate = props.open && Boolean(props.createMode) && !props.leadId;
  if (!props.open) {
    if (wasExisting) setWasExisting(false);
    return null;
  }
  if (props.leadId && !wasExisting) {
    setWasExisting(true);
  } else if (isNewCreate && wasExisting) {
    setWasExisting(false);
    setCreateSession((session) => session + 1);
  }
  return <LeadWizardOpen key={createSession} {...props} />;
}

function LeadWizardOpen(props: LeadWizardProps) {
  const wizard = useLeadWizardState(props);
  const {
    open,
    createMode,
    existingPatient,
    onOpenChange,
    onShowDetails,
    lang,
    tx,
    leadId,
    lead,
    draft,
    step,
    lines,
    setLines,
    commercialFlagsBusyCount,
    commercialFlagsBackgroundCount,
    conversionConfirmed,
    loading,
    busy,
    isBusy,
    error,
    documentRowError,
    setCommercialSaveFeedback,
    autosaveStatus,
    autosaveError,
    saveInProgress,
    createModeUnsaved,
    archiveConfirmOpen,
    setArchiveConfirmOpen,
    notQualifiedReason,
    setNotQualifiedReason,
    notQualifiedError,
    setNotQualifiedError,
    serviceReportOpen,
    setServiceReportOpen,
    reportWorkTypesExpanded,
    setReportWorkTypesExpanded,
    deleteServiceLine,
    setDeleteServiceLine,
    deleteDocument,
    setDeleteDocument,
    gwgDataRemoval,
    setGwgDataRemoval,
    trustedContactRemoval,
    setTrustedContactRemoval,
    deleteReason,
    setDeleteReason,
    deleteError,
    setDeleteError,
    trustedContactEditor,
    setTrustedContactEditor,
    staffPersonTarget,
    setStaffPersonTarget,
    trustedContactFromPeople,
    setTrustedContactFromPeople,
    trustedContactEditorError,
    trustedContactRelationError,
    newLeadCustody,
    trustedContactEmailError,
    trustedContactPhoneError,
    trustedContactBirthDateError,
    trustedContactEditorGuardian,
    trustedContactPendingDetails,
    setTrustedContactPendingDetails,
    trustedContactCandidatePrefill,
    trustedContactBillingRole,
    setTrustedContactBillingRole,
    trustedContactBillingRoleError,
    setTrustedContactBillingRoleError,
    amlSheetOpen,
    setAmlSheetOpen,
    amlSheetError,
    setPayerAmlSlot,
    amlReviewers,
    documentPreview,
    documentPreviewError,
    setDocumentPreviewError,
    previewList,
    documentPreviewJump,
    signedTermsAsk,
    setSignedTermsAsk,
    portalAccessOpen,
    setPortalAccessOpen,
    portalAccessVersion,
    setPortalAccessVersion,
    canIssuePortalAccess,
    leadConverted,
    signatureEnabled,
    purgedByRetention,
    goToPayerLabel,
    retentionDeadline,
    retentionDays,
    isRepeatIntake,
    stepNavRef,
    stepPanelRef,
    stepTabsRef,
    stepPillRef,
    replaceDocumentPreview,
    openValidationIssue,
    openRepresentativeIdData,
    clinical,
    lookups,
    loaders,
    portalSync,
    derived,
    autosave,
    amlActions,
    trustedContactActions,
    documentActions,
    commercialActions,
    navigation,
    editingTrustedContact,
    representativeFileRows,
    afterRepresentativeUpload,
    payerDeclarationProps,
    anySecondaryDialogOpen,
    handleDialogOpenChange,
    handleShowDetails,
    handleRefresh,
    handleReopen,
    trustedContactDetailsDraftRef,
  } = wizard;

  if (!leadId && !createMode) return null;

  if (purgedByRetention) {
    return (
      <LeadWizardPurgedDialog
        open={open}
        lang={lang}
        tx={tx}
        onClose={() => onOpenChange(false)}
      />
    );
  }

  return (
    <WizardSignatureJumpContext.Provider value={navigation.signatureErrorJump}>
      <WizardDocumentRowErrorProvider value={documentRowError}>
        <PortalUploadsProvider
          intake={portalSync.step1Portal.intake}
          canReview={portalSync.canReviewPortalUploads}
          onReviewed={portalSync.reloadStep1Portal}
        >
          <Dialog
            open={open}
            modal={!documentPreview}
            dirty={
              !portalSync.clientForm.open &&
              ((!saveInProgress && autosaveStatus === "error") ||
                createModeUnsaved ||
                derived.orderLinesUnsaved)
            }
            onOpenChange={handleDialogOpenChange}
          >
            <DialogContent
              overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
              showOverlay={!documentPreview}
              showCloseButton={!saveInProgress}
              className="lead-wizard-dialog flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-clip rounded-lg p-0 [&_dt]:font-mono [&_[data-wizard-field-label]]:font-mono sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),68rem)] sm:w-[91vw] sm:max-w-[91vw] sm:pb-0"
            >
              <DialogTitle className="sr-only">
                {tx("Оформление обращения", "Lead-Aufnahme")}
              </DialogTitle>
              <LeadWizardHeader
                title={
                  lead
                    ? leadDisplayName(lead, tx)
                    : existingPatient
                      ? [existingPatient.first_name, existingPatient.last_name]
                          .filter(Boolean)
                          .join(" ")
                      : createMode
                        ? tx("Новый лид", "Neuer Lead")
                        : tx("Оформление обращения", "Lead-Aufnahme")
                }
                badges={derived.wizardHeaderBadges}
                leadId={lead?.id ?? null}
                videoCallTargets={lead?.video_call_targets}
                retentionChip={
                  retentionDays != null && retentionDeadline ? (
                    <StatusChip
                      role="status"
                      data-lead-retention-countdown
                      title={retentionCountdownHint(lang)}
                      tone={retentionDays <= 3 ? "error" : "warning"}
                      className="shrink-0"
                    >
                      <CircleAlert aria-hidden="true" className="size-3.5" />
                      {withFinalPeriod(
                        retentionDeadlineNotice(
                          retentionDeadline,
                          retentionDays,
                          lang,
                        ),
                      )}
                    </StatusChip>
                  ) : null
                }
                canMarkNotQualified={Boolean(
                  leadId &&
                    lead &&
                    ["new", "in_progress", "qualified"].includes(
                      lead.qualification_status,
                    ),
                )}
                canReopen={Boolean(
                  leadId &&
                    lead &&
                    ["not_qualified", "archived"].includes(
                      lead.qualification_status,
                    ),
                )}
                canArchive={Boolean(
                  leadId &&
                    !(
                      lead &&
                      (["archived", "deleted"].includes(
                        lead.qualification_status,
                      ) ||
                        (lead.failed_outcome?.status ?? "none") !== "none" ||
                        isConvertedLead(lead))
                    ),
                )}
                canShowDetails={Boolean(onShowDetails && leadId)}
                canRefresh={Boolean(leadId)}
                loading={loading}
                disabled={isBusy}
                tx={tx}
                onNotQualified={navigation.openNotQualified}
                onReopen={handleReopen}
                onArchive={() => setArchiveConfirmOpen(true)}
                onShowDetails={handleShowDetails}
                onRefresh={handleRefresh}
              />

              <LeadWizardNextActionBar
                action={
                  derived.leadNextAction?.actor === "staff" &&
                  derived.leadNextAction.tone === "brand"
                    ? null
                    : derived.leadNextAction
                }
                currentStep={step}
                disabled={loading || isBusy}
                onJump={(targetStep, targetSubtab, targetFieldId) => {
                  if (
                    targetStep === "signing_release" &&
                    step !== "signing_release" &&
                    !targetFieldId
                  ) {
                    void navigation.navigateToStep("signing_release");
                    return;
                  }
                  if (targetStep !== step && !leadId && createMode) {
                    void navigation.navigateToStep(targetStep);
                    return;
                  }
                  openValidationIssue({
                    key: "next-action",
                    step: targetStep,
                    subtab: targetSubtab,
                    message: "",
                    fieldId: targetFieldId,
                  });
                }}
              />

              <LeadWizardStepNav
                step={step}
                statuses={derived.wizardStepStatuses}
                isRepeatIntake={isRepeatIntake}
                disabled={loading || isBusy}
                tx={tx}
                stepNavRef={stepNavRef}
                stepTabsRef={stepTabsRef}
                stepPillRef={stepPillRef}
                onSelect={(target) => void navigation.navigateToStep(target)}
              />

              <main
                ref={stepPanelRef}
                id="lead-wizard-step-panel"
                role="tabpanel"
                aria-labelledby={`lead-wizard-tab-${step}`}
                tabIndex={-1}
                aria-busy={loading || isBusy}
                className="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-scroll overscroll-contain bg-muted p-3 outline-none [scrollbar-gutter:stable]"
              >
                <SanctionsLeadBanner
                  leadId={leadId}
                  refreshKey={lead}
                  className="mb-2"
                />
                {leadConverted ? (
                  <LeadConvertedBanner
                    convertedPatient={loaders.convertedPatient}
                    convertedPatientId={lead?.converted_patient_id}
                    tx={tx}
                    onCloseWizard={() => onOpenChange(false)}
                  />
                ) : null}
                <fieldset
                  disabled={leadConverted && step !== "order_docs"}
                  aria-readonly={leadConverted || undefined}
                  data-readonly={leadConverted ? "true" : undefined}
                  className="m-0 min-w-0 border-0 p-0"
                >
                  <ClientFormEditContext.Provider
                    value={portalSync.clientFormEdit}
                  >
                    <PortalMarkerKindsContext.Provider
                      value={portalSync.portalMarkerKinds}
                    >
                      <ReadOnlyScope active={leadConverted} banner={false}>
                        <WizardValidationBanner
                          validationIssues={derived.validationIssues}
                          isRepeatIntake={isRepeatIntake}
                          tx={tx}
                          onOpenValidationIssue={openValidationIssue}
                        />
                        {loading && !lead ? (
                          <div
                            role="status"
                            aria-live="polite"
                            className="flex items-center gap-2 py-12 text-sm text-muted-foreground"
                          >
                            <LoaderCircle
                              aria-hidden="true"
                              className="size-4 animate-spin"
                            />
                            {tx("Загрузка…", "Wird geladen…")}
                          </div>
                        ) : null}
                        <WizardStepContent wizard={wizard} />
                      </ReadOnlyScope>
                    </PortalMarkerKindsContext.Provider>
                  </ClientFormEditContext.Provider>
                </fieldset>
              </main>
              <WizardFooter
                hasDraft={Boolean(draft)}
                error={error}
                autosaveStatus={autosaveStatus}
                autosaveError={autosaveError}
                autosaveErrorDetail={autosave.autosaveErrorDetail}
                existingParentPatientId={autosave.existingParentPatientId}
                step={step}
                stepIndex={derived.stepIndex}
                previousStep={derived.previousStep}
                nextStep={derived.nextStep}
                visibleCommercialSaveFeedback={
                  derived.visibleCommercialSaveFeedback
                }
                lead={lead}
                leadId={leadId}
                leadConverted={leadConverted}
                isRepeatIntake={isRepeatIntake}
                loading={loading}
                isBusy={isBusy}
                busy={busy}
                completionBlockerCount={derived.completionBlockerCount}
                conversionReady={derived.conversionReady}
                conversionRunnable={derived.conversionRunnable}
                conversionConfirmed={conversionConfirmed}
                commercialFlagsBusyCount={commercialFlagsBusyCount}
                commercialFlagsBackgroundCount={commercialFlagsBackgroundCount}
                orderLinesUnsaved={derived.orderLinesUnsaved}
                prepaymentDeadlineUnsaved={derived.prepaymentDeadlineUnsaved}
                validationIssues={derived.validationIssues}
                tx={tx}
                onOpenChange={onOpenChange}
                onSave={() => void autosave.save()}
                onNavigateToStep={navigation.navigateToStep}
                onPrepareCommercial={() =>
                  void commercialActions.prepareCommercial()
                }
                onOpenValidationIssue={openValidationIssue}
                onConvert={() => void navigation.convert()}
              />
            </DialogContent>
          </Dialog>

          <WizardOverlays
            amlEddProps={
              amlSheetOpen && draft
                ? {
                    open: amlSheetOpen,
                    onOpenChange: setAmlSheetOpen,
                    aml: draft.amlEnhancedDueDiligence,
                    hasExistingDocument:
                      derived.wizardDocuments.enhanced_due_diligence.length > 0,
                    leadId,
                    step,
                    lang,
                    tx,
                    busy,
                    isBusy,
                    amlSheetError,
                    amlRequired: derived.amlRequired,
                    amlRequiredText: derived.amlRequiredText,
                    amlHints: derived.amlHints,
                    amlPepPersons: derived.amlPepPersons,
                    amlPepTriggered: derived.amlPepTriggered,
                    amlCountryFieldsRequired: derived.amlCountryFieldsRequired,
                    amlReviewers,
                    payerDeclarationProps,
                    onSetPayerAmlSlot: setPayerAmlSlot,
                    onPatchAml: amlActions.patchAml,
                    onHandleAmlPepChange: amlActions.handleAmlPepChange,
                    onHandleAmlPepReviewChange:
                      amlActions.handleAmlPepReviewChange,
                    onSubmit: documentActions.submitAmlEnhancedDueDiligence,
                  }
                : null
            }
            trustedContactEditorProps={
              trustedContactEditor
                ? {
                    trustedContactEditor,
                    editingTrustedContact,
                    trustedContactEditorGuardian,
                    trustedContactFromPeople,
                    leadId,
                    draft,
                    lang,
                    tx,
                    isBusy,
                    newLeadCustody,
                    portalRepresentation: portalSync.portalRepresentation,
                    guardianPatients: lookups.guardianPatients,
                    guardianPatientsError: lookups.guardianPatientsError,
                    guardianPatientsLoading: lookups.guardianPatientsLoading,
                    selectedGuardianCandidate:
                      lookups.selectedGuardianCandidate,
                    trustedContactEditorError,
                    trustedContactEmailError,
                    trustedContactPhoneError,
                    trustedContactRelationError,
                    trustedContactBirthDateError,
                    trustedContactBillingRole,
                    trustedContactBillingRoleError,
                    trustedContactLoginOwner:
                      portalSync.trustedContactLoginOwner,
                    trustedContactCandidatePrefill,
                    trustedContactPendingDetails,
                    guardianCandidateLabel:
                      trustedContactActions.guardianCandidateLabel,
                    representativeFileRows,
                    onClose: trustedContactActions.closeTrustedContactEditor,
                    onSubmit: trustedContactActions.saveTrustedContact,
                    onPatchField:
                      trustedContactActions.patchTrustedContactEditor,
                    onChangeGuardianPatient:
                      trustedContactActions.changeGuardianPatient,
                    onGuardianSearchChange: lookups.setGuardianSearch,
                    onChangeBillingRole: setTrustedContactBillingRole,
                    onClearBillingRoleError: () =>
                      setTrustedContactBillingRoleError(""),
                    onSwitchToStaffTrustedPerson: (target) => {
                      setTrustedContactFromPeople(false);
                      setStaffPersonTarget(target);
                    },
                    onPendingDetailsChange: setTrustedContactPendingDetails,
                    representativeDetailsDraftRef:
                      trustedContactDetailsDraftRef,
                    onAfterRepresentativeUpload: afterRepresentativeUpload,
                  }
                : null
            }
            portalAccessProps={
              leadId && portalAccessOpen
                ? {
                    open: portalAccessOpen,
                    onOpenChange: setPortalAccessOpen,
                    lead,
                    lang,
                    canIssue: canIssuePortalAccess,
                    refreshVersion: portalAccessVersion,
                    onChanged: () => {
                      setPortalAccessVersion((version) => version + 1);
                      void portalSync.reloadStep1PortalState();
                      void loaders.refreshLeadState();
                    },
                  }
                : null
            }
            serviceReportProps={
              serviceReportOpen && draft
                ? {
                    open: serviceReportOpen,
                    onOpenChange: setServiceReportOpen,
                    draft,
                    lines,
                    orderPositionCount: lookups.orderPositionCount,
                    selectedCostEstimateWorkTypes:
                      lookups.selectedCostEstimateWorkTypes,
                    selectedSpecializationLabelById:
                      lookups.selectedSpecializationLabelById,
                    reportWorkTypesExpanded,
                    onToggleWorkTypesExpanded: () =>
                      setReportWorkTypesExpanded((current) => !current),
                    agencyServiceById: lookups.agencyServiceById,
                    estimate: derived.estimate,
                    tx,
                    specialtyLabel: commercialActions.specialtyLabel,
                    resolvedServiceCatalogItems:
                      commercialActions.resolvedServiceCatalogItems,
                  }
                : null
            }
            documentPreviewProps={
              documentPreview
                ? {
                    documentPreview,
                    previewedDocument: navigation.previewedDocument,
                    previewList,
                    previewPage: navigation.previewPage,
                    previewCurrentVersion: navigation.previewCurrentVersion,
                    previewComplianceKind: navigation.previewComplianceKind,
                    previewDocumentSigned: navigation.previewDocumentSigned,
                    documentPreviewError,
                    documentPreviewJump,
                    goToPayerLabel,
                    identityConfirmBlocked: derived.identityConfirmBlocked,
                    signatureEnabled,
                    busy,
                    isBusy,
                    lang,
                    tx,
                    paperSignatureBlocker: derived.paperSignatureBlocker,
                    signatureErrorJump: navigation.signatureErrorJump,
                    onClose: () => replaceDocumentPreview(null),
                    onPagePreview: navigation.pagePreview,
                    onSetPreviewError: setDocumentPreviewError,
                    onDownloadDocument: (document) =>
                      void documentActions.downloadDocument(document, true),
                    onRefreshDocuments: () => {
                      void loaders.refreshDocumentsState();
                    },
                    onOpenValidationIssue: openValidationIssue,
                    onOpenRepresentativeIdData: openRepresentativeIdData,
                    onSignContract: (documentId) =>
                      void commercialActions.signContract(documentId, true),
                    onSignDocument: (documentId, kind) =>
                      void documentActions.signDocument(documentId, kind, true),
                  }
                : null
            }
            secondaryDialogsOpen={anySecondaryDialogOpen}
            secondaryDialogsProps={{
              leadId,
              lead,
              lang,
              tx,
              busy,
              clientForm: portalSync.clientForm,
              onCloseClientForm: portalSync.closeClientForm,
              deleteServiceLine,
              onCancelDeleteServiceLine: () => setDeleteServiceLine(null),
              onConfirmDeleteServiceLine: (lineId) => {
                setCommercialSaveFeedback(null);
                setLines((current) =>
                  current.filter((item) => item.id !== lineId),
                );
                setDeleteServiceLine(null);
              },
              deleteDocument,
              deleteReason,
              deleteError,
              onCloseDeleteDocument: () => {
                setDeleteDocument(null);
                setDeleteReason("");
                setDeleteError("");
              },
              onDeleteReasonChange: (value) => {
                setDeleteReason(value);
                if (deleteError) setDeleteError("");
              },
              onSubmitDeleteDocument: () =>
                void documentActions.deleteWizardDocument(),
              issuedPortalAccess: autosave.issuedPortalAccess,
              onCloseIssuedPortalAccess: () =>
                autosave.setIssuedPortalAccess(null),
              staffPersonTarget,
              onCloseStaffPersonTarget: () => setStaffPersonTarget(null),
              onStaffPersonAsContact: (contact) => {
                setStaffPersonTarget(null);
                trustedContactActions.openNewTrustedContact();
                setTrustedContactFromPeople(true);
                setTrustedContactEditor(contact);
              },
              onStaffPersonSaved: (replaced) => {
                portalSync.reloadStep1Portal();
                if (replaced) {
                  void trustedContactActions.removeTrustedContact(replaced);
                }
              },
              trustedContactRemoval,
              onConfirmTrustedContactRemoval: (contact) =>
                void trustedContactActions.removeTrustedContact(contact),
              onCancelTrustedContactRemoval: () =>
                setTrustedContactRemoval(null),
              gwgDataRemoval,
              onConfirmGwgDataRemoval: (contact) =>
                void trustedContactActions.removeRepresentativeGwgData(contact),
              onCancelGwgDataRemoval: () => setGwgDataRemoval(null),
              signedTermsAsk,
              onResolveSignedTermsAsk: (accepted) => {
                signedTermsAsk?.resolve(accepted);
                setSignedTermsAsk(null);
              },
              notQualifiedReason,
              notQualifiedError,
              onCloseNotQualified: () => setNotQualifiedReason(null),
              onChangeNotQualifiedChoice: (choice) => {
                setNotQualifiedError("");
                setNotQualifiedReason((current) =>
                  current ? { ...current, choice } : current,
                );
              },
              onChangeNotQualifiedText: (text) => {
                setNotQualifiedError("");
                setNotQualifiedReason((current) =>
                  current ? { ...current, text } : current,
                );
              },
              onConfirmNotQualified: () => void navigation.markNotQualified(),
              archiveConfirmOpen,
              onArchiveConfirmOpenChange: setArchiveConfirmOpen,
              onConfirmArchive: () => void navigation.archiveLead(),
              prospectCandidates: clinical.prospectCandidates,
              prospectResolutionBusy: clinical.prospectResolutionBusy,
              onCancelProspectCandidates: navigation.cancelProspectCandidates,
              onAttachProspectCandidate: navigation.attachProspectCandidate,
              onForceCreateProspect: navigation.forceCreateProspect,
            }}
          />
        </PortalUploadsProvider>
      </WizardDocumentRowErrorProvider>
    </WizardSignatureJumpContext.Provider>
  );
}
