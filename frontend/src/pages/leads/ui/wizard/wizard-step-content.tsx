import { Suspense, lazy } from "react";
import { LoaderCircle } from "lucide-react";

import { runWithFinally } from "../../model/async-runner";
import { CONFIDENTIALITY_RELEASE_ID, type Tx } from "../../model/lead-wizard-types";
import { StepClient } from "./step-client";
import type { LeadWizardController } from "./use-lead-wizard-state";
import { OrderPeriodWarningBanner } from "./wizard-banners";
import {
  loadStepOrderDocs,
  loadStepPayerCompliance,
  loadStepRequest,
  loadStepSigningRelease,
} from "./wizard-step-loaders";

const LazyStepRequest = lazy(() =>
  loadStepRequest().then((module) => ({ default: module.StepRequest })),
);
const LazyStepPayerCompliance = lazy(() =>
  loadStepPayerCompliance().then((module) => ({ default: module.StepPayerCompliance })),
);
const LazyStepOrderDocs = lazy(() =>
  loadStepOrderDocs().then((module) => ({ default: module.StepOrderDocs })),
);
const LazyStepSigningRelease = lazy(() =>
  loadStepSigningRelease().then((module) => ({ default: module.StepSigningRelease })),
);

function WizardStepFallback({ tx }: { tx: Tx }) {
  return (
    <div
      role="status"
      className="flex min-h-[16rem] items-center justify-center gap-2 text-sm text-muted-foreground"
    >
      <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
      <span>{tx("Загрузка раздела…", "Abschnitt wird geladen…")}</span>
    </div>
  );
}

export function WizardStepContent({
  wizard,
}: {
  wizard: LeadWizardController;
}) {
  const {
    lead,
    leadId,
    draft,
    setDraft,
    step,
    setStep,
    orderDocsSubtab,
    setOrderDocsSubtab,
    lang,
    tx,
    busy,
    setBusy,
    isBusy,
    setError,
    leadConverted,
    isRepeatIntake,
    repeatPatientId,
    patientReview,
    previousRequests,
    documents,
    contracts,
    lines,
    prepayment,
    setPrepayment,
    prepaymentAmount,
    setPrepaymentAmount,
    prepaymentDeadline,
    setPrepaymentDeadline,
    signedPatient,
    setSignedPatient,
    signedAgency,
    setSignedAgency,
    conversionConfirmed,
    setConversionConfirmed,
    autosaveIsDirty,
    sessionPrefill,
    showSourcePepHint,
    canEditPayerLink,
    newLeadCustody,
    setNewLeadCustody,
    validationContext,
    setValidationContext,
    masterValidationAttempted,
    setMasterValidationAttempted,
    serverContactError,
    pendingRepresentativeCitizenships,
    setBirthDateEntryError,
    setPortalAccessOpen,
    setTrustedContactRemoval,
    setDeleteError,
    setDeleteReason,
    setDeleteDocument,
    setDeleteServiceLine,
    setCommercialSaveFeedback,
    setServiceReportOpen,
    setStaffPersonTarget,
    setGwgDataRemoval,
    collapsedWorkTypeSpecializationIds,
    setCollapsedWorkTypeSpecializationIds,
    workTypesExpanded,
    setWorkTypesExpanded,
    commercialDocumentErrors,
    commercialQuoteError,
    refusedAttachments,
    payer,
    payerLink,
    reloadPayer,
    payerDeclarationProps,
    payerSignatureFlowProps,
    representativeFileRows,
    afterRepresentativeUpload,
    clearServerValidation,
    showWizardError,
    openValidationIssue,
    onNewRequestForPerson,
    handleFlushAutosave,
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
  } = wizard;

  const periodWarningBanner = derived.periodWarnings.length ? (
    <OrderPeriodWarningBanner warnings={derived.periodWarnings} lang={lang} />
  ) : null;

  return (
    <>
      {draft && step === "client" ? (
        <StepClient
          lead={lead}
          leadId={leadId}
          draft={draft}
          step={step}
          tx={tx}
          busy={busy}
          isBusy={isBusy}
          leadConverted={leadConverted}
          isRepeatIntake={isRepeatIntake}
          isExternalIntakeLead={derived.isExternalIntakeLead}
          draftIsMinor={derived.draftIsMinor}
          autosaveIsDirty={autosaveIsDirty}
          sessionPrefillNotice={sessionPrefill?.notice ?? null}
          showSourcePepHint={showSourcePepHint}
          canEditClientForm={portalSync.canEditClientForm}
          canEditPayerLink={canEditPayerLink}
          step1Portal={portalSync.step1Portal}
          step1FilledDraftKeys={derived.step1FilledDraftKeys}
          portalRepresentation={portalSync.portalRepresentation}
          newLeadCustody={newLeadCustody}
          masterOpenIssues={derived.masterOpenIssues}
          validationContext={validationContext}
          masterValidationAttempted={masterValidationAttempted}
          birthDateError={autosave.birthDateError}
          referrerPatients={lookups.referrerPatients}
          referrerSearch={lookups.referrerSearch}
          referrerPatientsLoading={lookups.referrerPatientsLoading}
          referrerPatientsError={lookups.referrerPatientsError}
          cabinetConsents={derived.cabinetConsents}
          readinessChecks={derived.readinessChecks}
          wizardDocuments={derived.wizardDocuments}
          identityConfirmBlocked={derived.identityConfirmBlocked}
          serverContactError={serverContactError}
          pendingCitizenshipsByContactId={pendingRepresentativeCitizenships}
          visibleMasterError={autosave.visibleMasterError}
          parentBillingRoleOfContact={
            trustedContactActions.parentBillingRoleOfContact
          }
          representativeFileRows={representativeFileRows}
          onOpenPortalAccess={() => setPortalAccessOpen(true)}
          onOpenClientForm={portalSync.openClientForm}
          onShowMasterFields={() => {
            setValidationContext({ kind: "master" });
            setMasterValidationAttempted(true);
            const firstFieldId = derived.masterOpenIssues.find(
              (issue) => issue.fieldId,
            )?.fieldId;
            if (firstFieldId) {
              window.requestAnimationFrame(() => {
                document.getElementById(firstFieldId)?.focus();
              });
            }
          }}
          onChangeDiscoverySource={lookups.changeDiscoverySource}
          onReferrerSearchChange={lookups.setReferrerSearch}
          onChangeReferrerPatient={lookups.changeReferrerPatient}
          onTouchMasterField={autosave.touchMasterField}
          onPatch={autosave.patch}
          onSetBirthDateEntryError={setBirthDateEntryError}
          onHandleAmlCountryChange={amlActions.handleAmlCountryChange}
          onOpenNewTrustedContact={trustedContactActions.openNewTrustedContact}
          onOpenTrustedContact={trustedContactActions.openTrustedContact}
          onRequestRemoveTrustedContact={setTrustedContactRemoval}
          onSaveForCustody={() => autosave.save(step, false)}
          onSetNewLeadCustody={setNewLeadCustody}
          onUploadIdentity={(files) =>
            void documentActions.upload("identity", files)
          }
          onOpenDocument={(document) =>
            void documentActions.openOrDownloadDocument(document)
          }
          onDownloadDocument={(document) =>
            void documentActions.downloadDocument(document)
          }
          onSignDocument={(documentId, kind) =>
            void documentActions.signDocument(documentId, kind)
          }
          onDeleteDocument={(document) => {
            setDeleteError("");
            setDeleteReason("");
            setDeleteDocument(document);
          }}
          onRefreshDocuments={() => {
            void loaders.refreshDocumentsState();
          }}
          onReloadStep1Portal={portalSync.reloadStep1PortalState}
          onApplyRepresentativeHolderDraft={(personId, name, birthDate) => {
            setDraft((current) =>
              current
                ? {
                    ...current,
                    trustedContacts: current.trustedContacts.map((contact) =>
                      contact.id === personId
                        ? {
                            ...contact,
                            name: name || contact.name,
                            birthDate: birthDate ?? contact.birthDate,
                          }
                        : contact,
                    ),
                  }
                : current,
            );
          }}
          onApplyStep1Representation={portalSync.applyStep1Representation}
          onReloadRisk={() => {
            void portalSync.risk.controller.reload();
          }}
          onAfterRepresentativeUpload={afterRepresentativeUpload}
          onSetError={setError}
          onChangeHasInsurance={(value) => {
            clearServerValidation();
            setDraft((current) =>
              current
                ? {
                    ...current,
                    hasInsurance: value,
                    ...(value === "no"
                      ? {
                          insuranceType: "self_pay",
                          insuranceProvider: "",
                          insuranceNumber: "",
                          insuranceCoversGermany: "",
                        }
                      : {}),
                  }
                : current,
            );
          }}
        />
      ) : null}

      {draft && lead && step === "request" ? (
        <Suspense fallback={<WizardStepFallback tx={tx} />}>
          <LazyStepRequest
            lead={lead}
            leadId={leadId}
            draft={draft}
            step={step}
            tx={tx}
            busy={busy}
            isBusy={isBusy}
            isQuestionnaireLead={derived.isQuestionnaireLead}
            clinicalLoadFailed={clinical.clinicalLoadFailed}
            clinicalAccessDenied={clinical.clinicalAccessDenied}
            waitingForPatientData={derived.waitingForPatientData}
            medicalLookupsLoading={lookups.medicalLookupsLoading}
            commercialLookupsLoading={lookups.commercialLookupsLoading}
            specialties={lookups.specialties}
            selectedSpecializationItems={lookups.selectedSpecializationItems}
            clinicalProviders={lookups.clinicalProviders}
            allDoctors={lookups.allDoctors}
            previousRequests={previousRequests.requests}
            portalIntake={portalSync.step1Portal.intake}
            portalMode={portalSync.step1Portal.mode}
            refusedAttachments={refusedAttachments}
            hasMedicalRecords={derived.hasMedicalRecords}
            medicalDocuments={derived.medicalDocuments}
            nonMedicalPatientUploads={derived.nonMedicalPatientUploads}
            serviceOptionValues={derived.serviceOptionValues}
            birthDateError={autosave.birthDateError}
            orderFieldError={derived.orderFieldError}
            specialtyLabel={commercialActions.specialtyLabel}
            onPatch={autosave.patch}
            onRemoveSpecialization={lookups.removeSpecializationSelection}
            onOpenStep1={() => setStep("client")}
            onTouchMasterField={autosave.touchMasterField}
            onSaveDraft={(nextDraft) => {
              void autosave.save(step, false, nextDraft);
            }}
            onSetBirthDateEntryError={setBirthDateEntryError}
            onSaveClinicalDraftChange={clinical.saveClinicalDraftChange}
            onSetHasMedicalRecords={(checked) => {
              void documentActions.setHasMedicalRecords(checked);
            }}
            onUploadMedical={(files) => {
              void documentActions.upload("medical", files);
            }}
            onOpenDocument={(document) =>
              void documentActions.openOrDownloadDocument(document)
            }
            onDownloadDocument={(document) =>
              void documentActions.downloadDocument(document)
            }
            onDeleteDocument={(document) => {
              setDeleteError("");
              setDeleteReason("");
              setDeleteDocument(document);
            }}
            onRefreshDocuments={() => {
              void loaders.refreshDocumentsState();
            }}
            onOpenValidationIssue={openValidationIssue}
            onToggleServiceNeed={autosave.toggleServiceNeed}
            onPatchServiceComment={autosave.patchServiceComment}
            onShowError={showWizardError}
          />
        </Suspense>
      ) : null}

      {draft && step === "payer_compliance" ? (
        <Suspense fallback={<WizardStepFallback tx={tx} />}>
          <LazyStepPayerCompliance
            leadId={leadId}
            lang={lang}
            tx={tx}
            busy={busy}
            isBusy={isBusy}
            canReviewPortalUploads={portalSync.canReviewPortalUploads}
            payer={payer}
            payerLink={payerLink}
            payerDeclarationProps={payerDeclarationProps}
            risk={portalSync.risk}
            riskAskedBlocks={portalSync.riskAskedBlocks}
            identification={portalSync.identification}
            portalIntake={portalSync.step1Portal.intake}
            amlRequired={derived.amlRequired}
            amlSigned={derived.amlSigned}
            amlRequiredText={derived.amlRequiredText}
            amlHints={derived.amlHints}
            wizardDocuments={derived.wizardDocuments}
            onOpenAmlSheet={amlActions.openAmlSheet}
            onOpenDocument={(document) =>
              void documentActions.openOrDownloadDocument(document)
            }
            onDownloadDocument={(document) =>
              void documentActions.downloadDocument(document)
            }
            onSignDocument={(documentId, kind) =>
              void documentActions.signDocument(documentId, kind)
            }
            onDeleteDocument={(document) => {
              setDeleteError("");
              setDeleteReason("");
              setDeleteDocument(document);
            }}
            onRefreshDocuments={() => {
              void loaders.refreshDocumentsState();
            }}
            onReloadStep1Portal={portalSync.reloadStep1PortalState}
            onClearError={() => setError("")}
            onShowError={showWizardError}
          />
        </Suspense>
      ) : null}

      {draft && step === "order_docs" ? (
        <Suspense fallback={<WizardStepFallback tx={tx} />}>
          <LazyStepOrderDocs
            leadId={leadId}
            lang={lang}
            tx={tx}
            isBusy={isBusy}
            leadConverted={leadConverted}
            isRepeatIntake={isRepeatIntake}
            orderDocsSubtab={orderDocsSubtab}
            orderServicesAttentionCount={derived.orderServicesAttentionCount}
            orderDocsAttentionCount={derived.orderDocsAttentionCount}
            signedPatient={signedPatient}
            signedAgency={signedAgency}
            hasQuote={Boolean(derived.quote)}
            quoteIsCurrent={derived.quoteIsCurrent}
            paperSignatureBlocker={derived.paperSignatureBlocker}
            signatureErrorJump={navigation.signatureErrorJump}
            onSelectSubtab={setOrderDocsSubtab}
            onOrderPaperSignatureDone={() => {
              setSignedPatient(true);
              void loaders.refreshDocumentsState();
            }}
            onEstimatePaperSignatureReload={() => {
              void loaders.refreshDocumentsState();
              void loaders.reload(false, true);
            }}
            onSignedAgencyChange={setSignedAgency}
            onSaveFlags={(patchArg, rollbackArg, options) => {
              void commercialActions.saveFlags(patchArg, rollbackArg, options);
            }}
            servicesProps={{
              leadId,
              draft,
              leadConverted,
              commercialLookupsLoading: lookups.commercialLookupsLoading,
              busy,
              isBusy,
              tx,
              periodWarningBanner,
              programEndError: derived.programEndError,
              orderFieldError: derived.orderFieldError,
              selectedSpecializationItems: lookups.selectedSpecializationItems,
              selectedSpecializationLabelById:
                lookups.selectedSpecializationLabelById,
              selectedCostEstimateWorkTypes:
                lookups.selectedCostEstimateWorkTypes,
              selectedWorkTypeIdSet: lookups.selectedWorkTypeIdSet,
              workTypesBySpecialization: lookups.workTypesBySpecialization,
              workTypesLoading: lookups.workTypesLoading,
              workTypesError: lookups.workTypesError,
              costEstimateStatus: lookups.costEstimateStatus,
              costEstimateHint: lookups.costEstimateHint,
              collapsedWorkTypeSpecializationIds,
              onToggleCollapseWorkTypeSpecialization: (id) => {
                setCollapsedWorkTypeSpecializationIds((current) => {
                  const next = new Set(current);
                  if (next.has(id)) next.delete(id);
                  else next.add(id);
                  return next;
                });
              },
              workTypesExpanded,
              onToggleWorkTypesExpanded: () =>
                setWorkTypesExpanded((current) => !current),
              lines,
              orderServiceLines: lookups.orderServiceLines,
              orderPositionCount: lookups.orderPositionCount,
              estimatedOutlaysLine: lookups.estimatedOutlaysLine,
              agencyServices: lookups.agencyServices,
              agencyServiceById: lookups.agencyServiceById,
              positionTaxProfiles: lookups.positionTaxProfiles,
              orderServicesEstimate: derived.orderServicesEstimate,
              estimate: derived.estimate,
              order: derived.order,
              quote: derived.quote,
              acceptedQuote: derived.acceptedQuote,
              quoteTotal: derived.quoteTotal,
              quoteIsCurrent: derived.quoteIsCurrent,
              quoteAndPrepaymentReady: derived.quoteAndPrepaymentReady,
              quoteStateLabel: derived.quoteStateLabel,
              commercialQuoteError,
              persistedPrepayment: derived.persistedPrepayment,
              prepayment,
              prepaymentAmount,
              prepaymentDeadline,
              prepaymentRemaining: derived.prepaymentRemaining,
              signedPatient,
              estimateStep: derived.estimateStep,
              estimateDocument: derived.estimateDocument,
              estimateDocumentOutdated: derived.estimateDocumentOutdated,
              specialtyLabel: commercialActions.specialtyLabel,
              servicePriceChoiceLabel:
                commercialActions.servicePriceChoiceLabel,
              selectedAgencyServicePriceId:
                commercialActions.selectedAgencyServicePriceId,
              resolvedServiceCatalogDescription:
                commercialActions.resolvedServiceCatalogDescription,
              onPatch: autosave.patch,
              onOpenValidationIssue: openValidationIssue,
              onRemoveSpecialization: lookups.removeSpecializationSelection,
              onToggleWorkType: lookups.toggleSpecializationWorkType,
              onOpenServiceReport: () => setServiceReportOpen(true),
              onAddAgencyService: commercialActions.addAgencyService,
              onAddEstimatedOutlays: commercialActions.addEstimatedOutlays,
              onUpdateLine: commercialActions.updateLine,
              onApplyAgencyServicePrice:
                commercialActions.applyAgencyServicePrice,
              onRequestDeleteServiceLine: setDeleteServiceLine,
              onClearCommercialSaveFeedback: () =>
                setCommercialSaveFeedback(null),
              onCreateOrAcceptQuote: (accept) => {
                void commercialActions.createOrAcceptQuote(accept);
              },
              onPrepaymentChange: setPrepayment,
              onPrepaymentAmountChange: setPrepaymentAmount,
              onPrepaymentDeadlineChange: setPrepaymentDeadline,
              onSaveFlags: (patchArg, rollbackArg, options) => {
                void commercialActions.saveFlags(
                  patchArg,
                  rollbackArg,
                  options,
                );
              },
              onGenerateCommercialDocument: (templateId) => {
                void commercialActions.generateCommercialDocument(templateId);
              },
            }}
            documentsProps={{
              lead,
              leadId,
              draft,
              lang,
              tx,
              busy,
              isBusy,
              leadConverted,
              isRepeatIntake,
              draftIsMinor: derived.draftIsMinor,
              repeatPatientId,
              patientReview,
              contracts,
              contract: derived.contract,
              inheritedContract: derived.inheritedContract,
              order: derived.order,
              lines,
              estimate: derived.estimate,
              selectedCostEstimateWorkTypes:
                lookups.selectedCostEstimateWorkTypes,
              prepayment,
              prepaymentAmount,
              periodWarningBanner,
              costThresholdError: derived.costThresholdError,
              portalIntake: portalSync.step1Portal.intake,
              cabinetConsents: derived.cabinetConsents,
              privacyConsentGiven: derived.privacyConsentGiven,
              healthcareConsentGiven: derived.healthcareConsentGiven,
              gwgDataContactIds: derived.gwgDataContactIds,
              serverContactError,
              documents,
              commercialDocuments: derived.commercialDocuments,
              wizardDocuments: derived.wizardDocuments,
              costAssumptionDocuments: derived.costAssumptionDocuments,
              payerSigningDocuments: derived.payerSigningDocuments,
              supplementaryDocuments: derived.supplementaryDocuments,
              readinessChecks: derived.readinessChecks,
              demoSignatureChecks: derived.demoSignatureChecks,
              signedPatient,
              signedAgency,
              orderClientSignature: derived.orderClientSignature,
              orderDocumentPeriodIssues: derived.orderDocumentPeriodIssues,
              orderLinesUnsavedText: derived.orderLinesUnsavedText,
              estimateStep: derived.estimateStep,
              estimateDocument: derived.estimateDocument,
              estimateDocumentOutdated: derived.estimateDocumentOutdated,
              costEstimateStatus: lookups.costEstimateStatus,
              costEstimateHint: lookups.costEstimateHint,
              leadRequestSent: portalSync.leadRequestSent,
              selfDisclosureRequirement: portalSync.selfDisclosureRequirement,
              leadFormSourceNote: portalSync.leadFormSourceNote,
              leadFormUnavailableHint: portalSync.leadFormUnavailableHint,
              gwgSheets: derived.gwgSheets,
              amlRequired: derived.amlRequired,
              amlSigned: derived.amlSigned,
              canEditPayerLink,
              commercialDocumentErrors,
              onSelectFrameworkContract: (contractId) => {
                setDraft((current) =>
                  current
                    ? { ...current, frameworkContractId: contractId }
                    : current,
                );
              },
              onSaveContractStart: (targetContract, validFrom) => {
                void commercialActions.saveContractStart(
                  targetContract,
                  validFrom,
                );
              },
              onPatch: autosave.patch,
              onReloadStep1Portal: portalSync.reloadStep1Portal,
              onSetStaffPersonTarget: setStaffPersonTarget,
              onOpenNewTrustedContact: () =>
                trustedContactActions.openNewTrustedContact(),
              onOpenTrustedContact: (contact) =>
                trustedContactActions.openTrustedContact(contact),
              onRequestRemoveTrustedContact: setTrustedContactRemoval,
              onRequestRemoveGwgData: setGwgDataRemoval,
              onNewRequestForPerson,
              onFlushAutosave: handleFlushAutosave,
              onOpenValidationIssue: openValidationIssue,
              onOpenReadinessReason: navigation.openReadinessReason,
              onGenerateCommercialDocument: (templateId) => {
                void commercialActions.generateCommercialDocument(templateId);
              },
              onGenerateLeadComplianceDocument: (templateId) => {
                void documentActions.generateLeadComplianceDocument(templateId);
              },
              onGenerateGwgIdentificationSheet: (button) => {
                void documentActions.generateGwgIdentificationSheet(button);
              },
              onOpenDocument: (document) =>
                void documentActions.openOrDownloadDocument(document),
              onDownloadDocument: (document) =>
                void documentActions.downloadDocument(document),
              onSignContract: (documentId) => {
                void commercialActions.signContract(documentId);
              },
              onSignDocument: (documentId, kind) => {
                void documentActions.signDocument(documentId, kind);
              },
              onDeleteDocument: (document) => {
                setDeleteError("");
                setDeleteReason("");
                setDeleteDocument(document);
              },
              onRefreshDocuments: () => {
                void loaders.refreshDocumentsState();
              },
              onReloadPayer: () => {
                void reloadPayer();
              },
              onRefreshRepeatReview: () => {
                void Promise.all([
                  patientReview.refresh(),
                  loaders.refreshLeadState(),
                ]).catch(showWizardError);
              },
              onFocusConfidentialityRelease: () => {
                setStep("order_docs");
                setOrderDocsSubtab("docs");
                window.requestAnimationFrame(() =>
                  document.getElementById(CONFIDENTIALITY_RELEASE_ID)?.focus(),
                );
              },
              onSavePassportExpiry: async (expiry) => {
                setBusy("passport-expiry");
                setError("");
                return runWithFinally(
                  async () => {
                    try {
                      return await patientReview.saveExpiry(expiry);
                    } catch (cause) {
                      showWizardError(cause);
                      return false;
                    }
                  },
                  () => {
                    setBusy(null);
                  },
                );
              },
              onShowError: showWizardError,
            }}
          />
        </Suspense>
      ) : null}

      {lead && step === "signing_release" ? (
        <Suspense fallback={<WizardStepFallback tx={tx} />}>
          <LazyStepSigningRelease
            lead={lead}
            leadId={leadId}
            step={step}
            leadConverted={leadConverted}
            isRepeatIntake={isRepeatIntake}
            draftIsMinor={derived.draftIsMinor}
            isBusy={isBusy}
            tx={tx}
            payerData={payer.data}
            payerSignatureFlowProps={payerSignatureFlowProps}
            demoSignatureChecks={derived.demoSignatureChecks}
            signedPatient={signedPatient}
            signedAgency={signedAgency}
            inheritedContract={derived.inheritedContract}
            commercialDocuments={derived.commercialDocuments}
            openBlockingReasons={derived.openBlockingReasons}
            quoteAndPrepaymentReady={derived.quoteAndPrepaymentReady}
            quoteStateLabel={derived.quoteStateLabel}
            periodIssues={derived.periodIssues}
            wizardStepStatuses={derived.wizardStepStatuses}
            completionBlockerCount={derived.completionBlockerCount}
            conversionReady={derived.conversionReady}
            conversionConfirmed={conversionConfirmed}
            onConversionConfirmedChange={setConversionConfirmed}
            onNavigateToStep={navigation.navigateToStep}
            onOpenValidationIssue={openValidationIssue}
            onOpenReadinessReason={navigation.openReadinessReason}
          />
        </Suspense>
      ) : null}
    </>
  );
}
