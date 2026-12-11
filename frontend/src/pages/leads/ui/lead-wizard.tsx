import { SectionHeading } from "@/components/ui/section-heading";
import { specializationIcons } from "@/lib/specialization-icons";
import { existingParentPatientFromError, fillMissingParentProfile } from "../model/parent-profile-reuse";
import { ServiceInfo } from "@/pages/patient-lead/lead-request-services-step";
import { servicesText } from "@/pages/patient-lead/lead-request-services-text";
import "./lead-wizard-layout.css";
import {
  fillMissingFromSeed,
  fillMissingIdentityNames,
  newRequestForPersonLabel,
  prefilledFromSourceNotice,
  seedFromPatientRelation,
  seedFromTrustedContact,
  sourcePepHint,
  sourcePepHintActive,
  sourcePepHintText,
  type LeadSourcePerson,
  knownPersonContactRefusal,
} from "../model/lead-source-person";
import type { RelationItem } from "@/pages/patients/model/detail-tab-types";
import { OrderPatientDocumentReview, OrderExistingContractsTable, type RequestReviewRow } from "@/pages/orders/ui/order-patient-document-review";
import { isContractUsable } from "@/pages/orders/model/order-intake";
import { useRepeatPatientReview } from "../model/use-repeat-patient-review";
import { usePreviousRequests } from "../model/use-previous-requests";
import {
  cabinetConsentsNote,
  cabinetConsentsOf,
  cabinetConsentSummaryValue,
  healthcareConsentToggleLabel,
  NO_CABINET_CONSENTS,
  privacyConsentToggleLabel,
  type CabinetConsents,
} from "../model/lead-cabinet-consents";
import { PreviousRequestsPanel } from "./previous-requests-panel";
import { orderPeriodWarnings } from "../model/order-period-warnings";
import { createNewestLoadGuard, type NewestLoadGuard } from "../model/newest-load-guard";
import { repeatConsentNote, requestConsentStatus } from "../model/request-consents";
import { OrderCatalogServicesTable, serviceLineDiscount } from "@/pages/orders/ui/order-catalog-services-table";
import { usePositionTaxProfiles } from "@/pages/orders/data/use-position-tax-profiles";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import { servicePriceOptionValue, parseServicePriceOptionValue, money, germanDateLabel, serviceBillingUnitLabel, serviceBillingUnitBadgeLabel, serviceBillingUnitBadgeClass, formatMoneyValue, priceVersionDisplayName, resolveServiceDescriptionItems } from "@/pages/orders/model/order-service-presentation";
export { resolveServiceDescriptionTemplate, resolveServiceDescriptionItems } from "@/pages/orders/model/order-service-presentation";
import { SelectedWorkTypesSummary, workTypeDurationLabel } from "@/pages/orders/ui/order-work-types-summary";
import { costEstimateWorkTypeHint, costEstimateWorkTypeStatus } from "@/pages/orders/model/cost-estimate-work-types";
export { SelectedWorkTypesSummary } from "@/pages/orders/ui/order-work-types-summary";
import { serviceDescriptionItems, serviceDescriptionText, type ServiceDescriptionItem } from "@/lib/service-description";
import {
  Suspense,
  createContext,
  lazy,
  useCallback,
  useContext,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type ComponentProps,
  type ReactNode,
} from "react";
import {
  Archive,
  ArrowLeft,
  ArrowRight,
  BadgeAlert,
  CalendarDays,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  ContactRound,
  Download,
  Eye,
  ExternalLink,
  FileCheck2,
  FileText,
  History,
  Info,
  KeyRound,
  LoaderCircle,
  Mail,
  MapPin,
  MessageSquareText,
  Pencil,
  Phone,
  Plus,
  Radar,
  ReceiptText,
  RefreshCw,
  ShieldCheck,
  ShieldPlus,
  Trash2,
  Upload,
  UserRound,
  UserRoundCheck,
  UserRoundPlus,
  X,
  UsersRound,
  FolderHeart,
  ConciergeBell,
  Fingerprint,
  ScanSearch,
  IdCard,
  Stethoscope,
  Baby,
  Clock3,
  ListPlus,
  Network,
  Landmark,
  Globe,
  ListFilter,
  FolderOpen,
  SquareUserRound,
  ShieldHalf,
  Rows3,
  BanknoteArrowUp,
  CircleCheckBig,
  ClipboardPlus,
  TriangleAlert,
  Cable,
  NotepadText,
  MessageCircleMore,
  Timer,
  ListCollapse,
  Sigma,
  BookOpenText,
} from "lucide-react";
import { ZoomableImage } from "@/pages/documents/ui/floating-viewer/zoomable-image";
import { DetachDocumentButton } from "@/pages/documents/ui/floating-viewer/detach-document-button";
import { trackSessionWindow } from "@/lib/session-bound-resources";
import { rememberPreviewList, takePreviewList } from "./wizard/document-preview-list";

import { AdminSectionTitle, AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { PARENT_ROLE_CHIP_CLASS, TrustedContactRole } from "./trusted-contact-role";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { StatusChip } from "@/components/ui/status-chip";
import { InfoHint } from "@/components/ui/info-hint";
import { Button, buttonVariants } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect, countryCodeForDisplay, countryCodeFromStoredValue, countryLabel } from "@/components/ui/country-select";
import { CITIZENSHIP_FIELD_LABELS, CitizenshipMultiSelect, normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { nationalityCountryCode } from "@/pages/patients/model/nationalities";
import {
  patientDeclarationLeadId,
  PAYER_ID_DATA_CARD_ID,
  PAYER_SECTION_ID,
  payerAmlCountries,
  payerGateErrorText,
  payerReadinessReasonLabels,
  payerSignatureSequence,
} from "../model/lead-payer";
import {
  WIZARD_ANCHOR_IDS,
  WIZARD_STEPS,
  initialOrderDocsSubtab,
  isOrderOrSigningReason,
  normalizeWizardStep,
  readinessReasonOrderSubtab,
  readinessReasonTargetFieldId,
  readinessReasonWizardStep,
  wizardStepLabel,
  type OrderDocsSubtab,
  type WizardStepId,
} from "../model/lead-wizard-steps";
import { computeLeadNextAction, computeWizardStepStatuses } from "../model/lead-wizard-next-action";
import { canIssueLeadPortalPassword } from "../model/lead-portal-access";
import { useAuth } from "@/lib/auth";
import {
  LeadWizardHeader,
  LeadWizardNextActionBar,
  LeadWizardStepNav,
  leadWizardStepScroller,
  scrollLeadWizardStepTo,
  type WizardHeaderBadge,
} from "./wizard/lead-wizard-shell";
import { WizardCollapsibleCard } from "./wizard/wizard-collapsible-card";
import {
  DocumentPackActionButton,
  WizardDocumentsPackTable,
  type DocumentPackRow,
} from "./wizard/wizard-documents-table";
import { WizardReleaseSignatures, type ReleaseSignatureItem } from "./wizard/step-release-signatures";
import { useLeadPayerDeclaration } from "../model/use-lead-payer-declaration";
import { useLeadPayerLink } from "../model/use-lead-payer-link";
import { amlPrefillFromLeadAnswers, applyAmlLeadPrefill } from "../model/enhanced-check-prefill";
import { fetchLeadPortalIntake, LEAD_CUSTODY_VALUES, moveLeadPortalUpload, type LeadCustody, type LeadRepresentative } from "../data/lead-portal-intake-api";
import { saveRepresentativeIdentityDocumentData, type IdentityDocumentDataInput, type RepresentativeUploadKind } from "../data/lead-risk-api";
import { useLeadEnhancedCheck } from "../model/use-lead-enhanced-check";
import { useRiskCountryLists } from "../model/use-risk-country-lists";
import {
  AUTOMATIC_BLACKLIST_RISK_REASON,
  withoutStaleCountryFindings,
  enhancedCheckReasonsText,
  enhancedCheckRequired,
  enhancedCheckRequirementLabel,
  enhancedCheckRiskTier,
  enhancedCheckTitle,
  enhancedCheckTriggers,
  highRiskCountryHint,
  isBlacklistCountry,
  isRiskCountry,
  pepEnhancedCheckHint,
  RISK_ASSESSMENT_REASON,
  SANCTIONS_REVIEW_PENDING,
  type LeadEnhancedCheck,
  type RiskCountryLists,
} from "../model/enhanced-check";
import { PAYER_PACKAGE_TEMPLATE_IDS } from "../data/lead-payer-package-api";
import { useCan } from "@/lib/permissions";
import {
  GWG_IDENTIFICATION_TEMPLATE,
  adultActingPersons,
  currentGwgSheet,
  gwgSheetErrorText,
  gwgSheetPlan,
  gwgSheetRequest,
  isGwgPayerSheetIncomplete,
  isOtherPersonUploadArt,
  type GwgSheetButton,
} from "../model/gwg-identification";
import { identificationErrorText, payerSamePerson } from "../model/lead-identification";
import {
  LEAD_SELF_DISCLOSURE_TEMPLATE,
  leadSelfDisclosureAvailable,
  leadSelfDisclosureErrorText,
  leadSelfDisclosureRequirement,
  leadSelfDisclosureRequirementLabel,
  leadSelfDisclosureSourceNote,
  leadSelfDisclosureUnavailableHint,
} from "../model/lead-self-disclosure";
import { custodyLabel, idDocumentTypeLabel, representativeName } from "../model/lead-gwg-statements";
import {
  TRUSTED_CONTACT_RELATIONS,
  changedRepresentativeDetails,
  contactEmailLoginWarning,
  createContactEmailLoginCheck,
  duplicateTrustedContact,
  emailChangedOnSave,
  isLegalGuardianRelation,
  isParentOrGuardianRelation,
  leadUpdateWithChangedContacts,
  mergeTrustedContacts,
  repeatIntakeParentContacts,
  type PatientRelationForContact,
  representativeCabinetAddress,
  representativeMinorOnSave,
  storedTrustedContactDrafts,
  guardianRelationOptionLabel,
  trustedContactRelationLabel,
  trustedContactsPayload,
  type TrustedContactPayload,
  type TrustedContactRepresentativeDetails,
} from "../model/lead-trusted-contacts";
import { medicalStepHasContent } from "../model/medical-step-content";
import { uploadEach } from "../model/upload-each";
import { LEAD_UPLOAD_ACCEPT } from "@/pages/patient-lead/lead-request-model";
import { MAX_CONSENT_RECIPIENTS } from "@/pages/patient-lead/lead-request-api";
import { blankRecipient } from "@/pages/patient-lead/lead-trusted-persons-model";
import { useLeadIdentificationStatus } from "../model/use-lead-identification-status";
import { removeLeadRepresentativeData, removeLeadTrustedContact, updateLeadRepresentativeDetails, updateLeadRepresentativeFromScan, type RepresentativeDetails, type RepresentativeScanDetails } from "../data/lead-representation-api";
import { EMPTY_REPRESENTATIVE_DETAILS, fillEmptyRepresentativeDetails, guardianCandidateDetails, pendingRepresentativeDetailsReady, representativeDetailsChanged, representativeDetailsErrors } from "../model/lead-representative-details";
import { saveLeadParentBillingRole } from "../data/lead-payer-api";
import {
  PARENT_BILLING_ROLES,
  isParentBillingRole,
  parentBillingRole,
  representativeCountsForRisk,
  parentBillingRoleBody,
  parentBillingRoleChip,
  parentBillingRoleErrorText,
  parentBillingRoleLabel,
  type ParentBillingRole,
} from "../model/parent-billing-role";
import { LeadConfirmDialog } from "./lead-confirm-dialog";
import { CONFIRMED_DISMISS_REASON, auxiliaryOverlayEscapedRecently } from "@/components/ui/dismissal-guard";
import { staffRecordedLabel } from "../model/lead-portal-consents";
import { LeadCustodySelect } from "./lead-custody-select";
import { LeadGwgSheetActions, gwgSheetBusyKey } from "./lead-gwg-sheet-actions";
import { LeadPayerDeclarationSection, LeadPayerSignatureFlow } from "./lead-payer-section";
import { LeadTemplateDocument } from "./lead-template-document";
import { createPayerAutosaveRegistry } from "../model/lead-payer-autosave";
import { LANGUAGE_OPTIONS, englishLanguageName, languageLabel } from "@/components/ui/language-multi-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { paymentStatusLabel } from "@/lib/payment-status";
import { formatMoneyLabel, formatMoneyRange, moneyInputText, moneyLineAmounts, parseDiscountPercent, roundCents, sameCents, toCents } from "@/lib/money";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey, appDateKeyOf, formatAppDate, isoToBerlinLocalInput, parseBerlinLocalInput, parseDateKey } from "@/lib/app-time-zone";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { PERSON_CITY_MAX, PERSON_NAME_MAX, isValidPersonPhone, oneLine, personPhoneAcceptable } from "@/lib/person-fields";
import { EmailDomainWarning, emailDomainWarningText, knownNoMailEmailError } from "@/components/email-domain-warning";
import { useEmailDomainStatus } from "@/lib/email-domain-check";
import { useDebouncedRealtimeSubscription, useRealtimeSubscription } from "@/lib/realtime";
import {
  LEAD_PURGED_EVENT,
  LEAD_TIME_REFRESH_EVENTS,
  isLeadPurgedEvent,
  leadPurgedText,
  leadPurgedTitle,
  touchesLeadTimeState,
} from "../model/lead-time-events";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  checkboxClass,
  CountBadge,
  EmptyCell,
  inputClass,
  Section as WorkspaceSection,
  selectClass,
  StatusBadge,
  textareaClass,
  tokens,
} from "@/components/ui-shell";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { uiText, useLang, type Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { NEW_LEAD_COUNTER_REFRESH_EVENT } from "@/lib/use-nav-counters";
import type { LeadDetail } from "@/lib/api/types";
import { cn } from "@/lib/utils";
import {
  completeCaseIntake,
  fetchCaseDetail,
  fetchCases,
  saveCaseOverview,
} from "@/pages/cases/data/case-api";
import {
  createContract,
  createQuote,
  fetchAgencyServices,
  fetchContract,
  fetchContracts,
  fetchQuotes,
  updateContractStatus,
  updateQuoteStatus,
} from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem, ContractItem, QuoteItem } from "@/pages/contracts/model/types";
import {
  listAgencyServicePriceChoices,
} from "@/pages/contracts/model/contracts-model";
import {
  createDocumentPreviewObjectUrl,
  documentPreviewSandbox,
  deleteStoredDocumentFile,
  downloadDocumentFile,
  fetchDocuments,
  generateDocument,
  markDocumentSigned,
  revokeDocumentPreviewObjectUrl,
  uploadDocument,
  type DocumentComplianceKind,
} from "@/pages/documents/data/document-api";
import { signatureGateErrorText } from "@/pages/documents/data/document-signature-api";
import {
  AML_ASSET_ORIGIN_EVIDENCE_ART,
  parseAssetOriginEvidence,
  type AssetOriginEvidence,
} from "@/pages/documents/model/asset-origin-evidence";
import { AssetOriginEvidenceField } from "@/pages/documents/ui/asset-origin-evidence-field";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { ConsentChoiceChangedNote, PaperSignatureConfirmButton } from "@/pages/documents/ui/paper-signature-confirm";
import { currentEstimateDocument, estimateConfirmationStep } from "../model/estimate-confirmation";
import { agencyCatalogItemName, agencyServiceLineDisplayName, germanDocumentUnitLabel } from "@/lib/agency-service-labels";
import { DocumentReviewStatus } from "@/pages/documents/ui/document-review-status";
import { BulkClassifyBar, BulkClassifyDialog } from "@/pages/documents/ui/bulk-classify-dialog";
import { isUnspecificDocumentArt } from "@/pages/documents/model/document-model";
import { SignatureDocumentPreview } from "@/pages/documents/ui/signature-document-preview";
import {
  canSignWizardDocument,
  inLeadIntakeSigningPackage,
  documentSignedFor,
  documentVersionExistsErrorText,
  leadConsentFormTemplate,
  orderClientSignatureState,
  shouldReloadDocumentsAfterGenerationError,
  signatureNeedsProof,
  signedDocumentsRowState,
  isMedicalUpload,
  isReplaceableFormVersion,
} from "../model/wizard-document-signing";
import {
  daysUntilRetentionDeadline,
  retentionCountdownHint,
  retentionDeadlineNotice,
  withFinalPeriod,
} from "../appearance/status-appearance";
import type { DocumentItem } from "@/pages/documents/model/types";
import {
  createOrder,
  createOrderLeistung,
  fetchOrder,
  fetchOrders,
  syncLeadWizardOrderLeistungen,
  updateOrderCommercialBasis,
} from "@/pages/orders/data/order-api";
import {
  documentMatchesOrderTerms,
  signedTermsChangeConfirmText,
  SignedTermsChangeCancelled,
  withSignedTermsConfirmation,
} from "@/pages/orders/model/client-signature";
import type { Leistung, OrderSummary } from "@/pages/orders/model/types";
import {
  fetchAllDoctors,
  fetchPatientClinical,
  savePatientClinicalWarnings,
  savePatientDiagnoses,
  savePatientMedications,
  savePatientNarrative,
  type AllDoctorOption,
  type ClinicalDiagnosis,
  type ClinicalMedication,
  type ClinicalNarrative,
  type PatientClinicalProfile,
  type ClinicalWarning,
} from "@/pages/patients/data/patient-clinical";
import type { PatientDetail } from "@/pages/patients/model/list-model";
import { fetchProviders, fetchSpecializations } from "@/pages/providers/data/provider-api";
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary, SpecializationItem } from "@/pages/providers/model/types";
import { SanctionsLeadBanner, SanctionsLiveCheckNotice } from "@/pages/sanctions/components";
import { isSanctionsGateError, liveCheckInput } from "@/pages/sanctions/model";
import {
  fetchSpecializationWorkTypes,
  type SpecializationWorkType,
} from "@/pages/specializations/data/specialization-work-types-api";
import {
  LEAD_WIZARD_SERVICE_OPTIONS,
  leadConversionRunnable,
  leadOpenBlockingReasons,
  leadIntakeTypeFromLead,
  isLeadConvertedError,
  leadErrorBlockingReasons,
  SANCTIONS_CONFIRMED_REASON,
  UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON,
  sanctionsConfirmedReasonText,
  uncountedParentUnacknowledgedReasonText,
  leadErrorMessage,
  leadServerContactError,
  leadServerFieldError,
  normalizeLeadServiceSelection,
  normalizeLeadServiceValue,
  leadPassportNameError,
  passportNameRuleText,
  updateLeadServiceSelection,
  useLeadLabels,
} from "@/pages/leads/model/leads-model";
import { contractStartEditable } from "@/pages/leads/model/lead-contract-start";

import {
  LeadWizardDocumentMetadata,
  sortWizardDocumentsNewestFirst,
  wizardArchivedDocumentTitle,
  wizardDocumentIsArchived,
} from "./lead-wizard-document-metadata";
import { LeadGwgStatements } from "./lead-gwg-statements";
import { ClientFormEditButton, ClientFormEditContext, LeadClientFormDialog } from "./lead-client-form-dialog";
import { ClientVisibleNote, ServicesInternalNoteField } from "./lead-wizard-visibility";
import { CLIENT_FORM_SERVICE_DRAFT_KEYS } from "../model/lead-client-form-steps";
import type { StepId as ClientFormStepId } from "@/pages/patient-lead/lead-request-steps";
import { LeadAmlPepReviews } from "./lead-aml-pep-reviews";
import {
  parsePepReviews,
  PEP_SUBJECT_PATIENT,
  pepPersons,
  type PepReviews,
  withoutPepReviewStamp,
  withPepReview,
} from "../model/pep-review";
import { enhancedFundsProofOutstanding } from "../model/lead-gwg-statements";
import { LeadRiskAssessmentPanel } from "./lead-risk-assessment-panel";
import {
  CONSENT_RECIPIENT_SCOPES,
  checkedScopeCodes,
  normalizeScopeCodes,
  scopeOptionLabel,
  staffScopeSummary,
  toggleScopeCode,
  type ConsentRecipientScope,
} from "@/lib/consent-recipient-scope";
import { CabinetPersonActions, CabinetPersonDetails, CabinetPersonRow, CabinetRecipientBadge, ConsentFormBadge, type CabinetPersonEditTarget } from "./lead-cabinet-person-row";
import { ReceivesInformationToggle, StaffTrustedPersonDialog, type StaffTrustedPersonTarget } from "./lead-staff-trusted-person-dialog";
import { actsForLeadRelation, trustedPersonDraftFromContact, trustedPersonDraftFromStored } from "../model/lead-staff-trusted-person";
import { cabinetPeople, consentFormRecipients, mergeLeadPeople, personNameKey, type CabinetPerson } from "../model/lead-people";
import { PortalConsentChoiceView } from "./lead-portal-consent-choices";
import { LeadIdentityDocumentData } from "./lead-identity-document-data";
import {
  identityDocumentDraft,
  identityDocumentFieldErrors,
  identityDocumentStatus,
  identityDocumentStatusText,
} from "../model/lead-identity-document-data";
import { LeadRepresentativeDetailsForm, PendingRepresentativeDetailsForm } from "./lead-representative-details";
import { LeadRepresentativeUploads, representativeFileOrigin } from "./lead-representative-uploads";
import { LeadPatientConcern } from "./lead-patient-concern";
import { useLeadRiskAssessment } from "../model/use-lead-risk-assessment";
import { gwgSheetSignatureNotice, representativeDocumentFieldsMissing, representativeDocumentFocus, representativeDocumentSlot, representativeMissingText, riskGateErrorText } from "../model/lead-risk-assessment";
import { LeadIdentificationStatus } from "./lead-identification-status";
import { LeadQuestionnaireFacts } from "./lead-questionnaire-facts";
import { PortalCredentialsDialog, type PortalCredentials } from "./lead-portal-access";
import {
  legalSexOptionElements,
  PatientDataPendingNotice,
  PatientUpdatedBanner,
  PortalMarkerKindsContext,
  portalUploadsTitle,
  PortalInquiryConsentLine,
  PortalHealthConsentLine,
  PortalUploadsProvider,
  Step1FillModeSwitch,
  Step1PortalFieldNote,
  Step1PortalProvider,
  Step1PortalSummary,
  useStep1PortalField,
} from "./lead-wizard-portal-intake";
import { useLeadStep1Portal } from "../model/use-lead-step1-portal";
import { leadDisplayName } from "../model/lead-display-name";
import {
  LEAD_FAILURE_REASONS,
  LEAD_FAILURE_REASON_MAX_LENGTH,
  LEAD_FAILURE_REASON_OTHER,
  leadFailureReasonDraft,
  leadFailureReasonError,
  leadFailureReasonLabel,
  leadFailureReasonOtherLabel,
  leadFailureReasonValue,
  type LeadFailureReasonDraft,
} from "../model/lead-failure-reasons";
import { filterPatientsBySearch, patientSearchText } from "../model/lead-referrer-search";
import {
  PATIENT_FILLED_KEYS,
  PORTAL_FIELD_BY_DRAFT_KEY,
  mergePatientUpdates,
  patientDataPending,
  patientDataPendingFields,
  relaxMasterErrors,
  withPatientDataPending,
} from "../model/lead-portal-intake";
import { LeadPayerPapersHint } from "./lead-payer-papers-hint";
import { LeadPackageSignatureMark, LeadSigningPackageSendButton } from "./lead-signing-package-panel";
import { narrativeForIntakeSave } from "./lead-wizard.clinical-state";
import {
  WizardDocumentRowError,
  WizardDocumentRowErrorProvider,
  type WizardDocumentRowErrorState,
} from "./wizard-document-row-error";
import { WizardLoadError } from "./wizard-load-error";
import {
  agencyOrderConfirmationBlocked,
  discoveryReferrerMissing,
  insuranceAnswerFromStored,
  intakeAsksDiscoverySource,
  isMinor,
  isRepeatIntakeLead,
  offeredPreferredLanguage,
  preferredLanguageOptions,
  patientInsuranceCoversGermany,
  prepaymentDueAtPatch,
  repeatIntakePatientId,
  repeatIntakePatientNumber,
  validCostThresholdInput,
  validMoneyInput,
  wizardMoneyForApi,
  type LeadWizardEntryPoint,
} from "../model/lead-wizard.model";

import {
  createLead,
  createLeadProspect,
  downloadLeadAttachment,
  fetchLeadDetail,
  fetchLeadReferrerPatients,
  checkLeadContactEmail,
  fetchLeadGuardianCandidates,
  type ContactEmailLoginOwner,
  type LeadAttachmentImportRefusal,
  type LeadGuardianCandidate,
  importLeadAttachments,
  resolveFailedLead,
  updateLeadStatus,
  updateLeadWizard,
  wizardConvertLead,
  type ProspectDuplicateCandidate,
  type LeadReferrerPatientOption,
} from "../data/leads-api";
import { refusedLeadAttachments } from "../model/lead-attachment-import";
import { LeadAttachmentImportNotice } from "./lead-attachment-import-notice";
import { nameNeedsLatinSpelling } from "@/pages/patient-lead/name-transliteration";

type Tx = (ru: string, de: string) => string;
type StepId = WizardStepId;
type CaseListItem = { id: string };

type LeadWizardProps = {
  leadId: string | null;
  open: boolean;
  createMode?: boolean;
  entryPoint: LeadWizardEntryPoint;
  creationKey?: string;
  existingPatient?: PatientDetail | null;
  /**
   * Create mode only: the relation / contact the new lead is prefilled from
   * («Новая заявка для этого человека»). Sent as `source_person`; the server
   * copies identity data into the empty fields and names them back.
   */
  sourcePerson?: LeadSourcePerson | null;
  /** Offered on a representative of an open lead; the host opens a create-mode wizard with the source. */
  onNewRequestForPerson?: (source: LeadSourcePerson) => void;
  onOpenChange: (open: boolean) => void;
  onCreated?: (leadId: string) => void;
  onContactsSaved?: () => void;
  onConverted?: (patientId: string) => void;
  onArchived?: () => void;
  onShowDetails?: (leadId: string) => void;
  onOrderCreated?: (orderId: string) => void;
};

type TrustedContactDraft = {
  id: string;
  relatedPatientId: string;
  relatedPatientLabel: string;
  name: string;
  phone: string;
  email: string;
  relation: string;
  birthDate: string;
  address: string;
  /** Scope of information printed on the consent form next to the contact (owner 2026-10-26). */
  scopeCodes?: ConsentRecipientScope[];
  /** A representative's citizenships / birth data changed in the dialog, sent with the contact (F-11). */
  representativeDetails?: TrustedContactRepresentativeDetails;
};

/** What a person picked in the contact dialog brought (see `changeGuardianPatient`). */
type GuardianCandidatePrefill = {
  /** `${source}:${id}`: a new pick is a new key. */
  key: string;
  /** Empty when the person brought no details: the previous pick's values then leave. */
  values: RepresentativeDetails;
  hasDetails: boolean;
  source: "patient" | "lead" | "contact";
  displayId: string | null;
  /**
   * The patient card's identity document (a linked parent's GwG data take it
   * after the save), or the document another lead holds for the person
   * (`contact`, owner 2026-11-04): written to the new parent after the save.
   */
  document: {
    type: string | null;
    number: string | null;
    validUntil: string | null;
    issuingAuthority?: string | null;
    issuingCountry?: string | null;
    issuedOn?: string | null;
  } | null;
};

type AmlRiskTier = "high_risk" | "blacklist";

type AmlEnhancedDueDiligenceDraft = {
  internalRiskAnalysis: boolean;
  individualReview: boolean;
  riskReason: string;
  assetOrigin: string;
  /** Uploaded proofs of the origin of the assets (§ 15 Abs. 4 Nr. 2 GwG). */
  assetOriginEvidence: AssetOriginEvidence[];
  pepContractPartner: boolean;
  pepBeneficialOwner: boolean;
  /** Staff checked the PEP status (owner 2026-10-09: the lead is asked only with the enhanced check). */
  pepStatusChecked: boolean;
  /**
   * Staff's PEP review of each representative and of the payer, and the
   * server's day and reviewer of every review (owner decision 2026-10-23).
   */
  pepReviews: PepReviews;
  pepOfficeFunction: string;
  pepAssetOrigin: string;
  /** Links to sanctioned persons the lead (block J) or the payer stated. */
  sanctionsLinks: string;
  highRiskCountryTransaction: boolean;
  highRiskCountryResident: boolean;
  affectedThirdCountry: string;
  additionalContractPartnerInfo: string;
  additionalBeneficialOwnerInfo: string;
  intendedBusinessRelationshipInfo: string;
  contractPartnerAssetInfo: string;
  beneficialOwnerAssetInfo: string;
  transactionReasons: string;
  plannedAssetUse: string;
  managerApprovalName: string;
  unusualComplexOrLarge: boolean;
  unusualPattern: boolean;
  noLawfulPurpose: boolean;
  investigationResults: string;
  continuousMonitoring: string;
  additionalMeasures: string;
  reviewerName: string;
  reviewDate: string;
};

type Draft = {
  firstName: string;
  middleName: string;
  lastName: string;
  suffix: string;
  birthDate: string;
  legalSex: string;
  email: string;
  phone: string;
  addressSupplement: string;
  street: string;
  city: string;
  state: string;
  zip: string;
  country: string;
  /** ISO codes (several citizenships), stored as `leads.citizenships` only. */
  citizenships: string[];
  passportExpiry: string;
  amlEnhancedDueDiligence: AmlEnhancedDueDiligenceDraft;
  language: string;
  whatsappNumber: string;
  hasInsurance: "" | "yes" | "no";
  insuranceCoversGermany: string;
  insuranceType: string;
  insuranceProvider: string;
  insuranceNumber: string;
  trustedContacts: TrustedContactDraft[];
  concern: string;
  anamnese: string;
  narrative: ClinicalNarrative | null;
  diagnoses: ClinicalDiagnosis[];
  medications: ClinicalMedication[];
  allergies: ClinicalWarning[];
  caves: ClinicalWarning[];
  serviceNeeds: string[];
  serviceComments: Record<string, string>;
  discoverySource: string;
  discoverySourceOther: string;
  referrerPatientId: string;
  referrerPatientLabel: string;
  referrer: string;
  serviceNotes: string;
  /** Staff-only comment of the services step (`leads.services_internal_note`): the client never sees it. */
  servicesInternalNote: string;
  specialties: string[];
  selectedSpecializationWorkTypeIds: string[];
  costEstimateAdditionalLanguage: CostEstimateAdditionalLanguage;
  programDateFrom: string;
  programDateTo: string;
  frameworkContractId: string;
  contractValidFrom: string;
  costThreshold: string;
  privacyConsent: boolean;
  healthcareConsent: boolean;
};

export type { ServiceLine } from "@/pages/orders/model/order-service-line";

type AutosaveStatus = "idle" | "dirty" | "saving" | "saved" | "error";
type WizardDocumentKind =
  | "identity"
  | "confidentiality_release"
  | "privacy_information"
  | "privacy_consents"
  | "enhanced_due_diligence"
  | "gwg_identification"
  | "lead_self_disclosure";
type CommercialDocumentKind =
  | "framework_contract"
  | "single_order"
  | "order_cost_estimate"
  | "cost_estimate";

/** The documents issued again when the contract start date changes (owner 2026-11-30). */
const CONTRACT_START_DOCUMENTS: readonly CommercialDocumentKind[] = [
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "cost_estimate",
];

type AutosaveSnapshot = {
  draft: Draft;
  lines: ServiceLine[];
  paidAmount: string;
  prepayment: boolean;
  prepaymentAmount: string;
  step: StepId;
};

type StoredCommercialDraft = {
  lines: ServiceLine[];
  /** When the wizard saved the draft; absent on drafts saved before 2026-10-11. */
  savedAt: string | null;
  paidAmount: string;
  prepayment: boolean;
  prepaymentAmount: string;
};

type CommercialFlagsPatch = {
  signed_patient?: boolean;
  signed_agency?: boolean;
  prepayment_required?: boolean;
  prepayment_amount?: string;
  prepayment_due_at?: string;
};

type CommercialFlagKey = keyof CommercialFlagsPatch;

const ESTIMATED_OUTLAYS_DESCRIPTION = "Voraussichtliche Auslagen";
const ESTIMATED_OUTLAYS_REFERENCE_SUFFIX = ":estimated-outlays";

// Owner rule 2026-10-07: only the black list (with a confirmed sanctions
// match, decided by the server) requires the enhanced check; the longer
// high-risk list is an amber hint for staff. Both lists are the server's
// risk configuration (`useRiskCountryLists`), never hardcoded here.
/** What a duplicate candidate shares with the lead (QA 2026-11-01, Z2 BUG-4). */
function prospectMatchLabel(matchedOn: string[] | undefined, tx: (ru: string, de: string) => string) {
  const labels: Record<string, string> = {
    name_birth_date: tx("имя и дата рождения", "Name und Geburtsdatum"),
    email: tx("e-mail", "E-Mail"),
    phone: tx("телефон", "Telefon"),
  };
  return (matchedOn ?? ["name_birth_date"]).map((key) => labels[key] ?? key).join(", ");
}

/** The question of the duplicate dialog: only the same name and birth date can be attached (QA 2026-11-01, W2 N7). */
function prospectDuplicateQuestion(
  candidates: { matched_on?: string[] }[] | null,
  tx: (ru: string, de: string) => string,
) {
  return (candidates ?? []).some((candidate) => candidate.matched_on?.includes("name_birth_date") !== false)
    ? tx(
      "Данные совпадают с существующей карточкой: что именно, указано у пациента. Привязать обращение к ней или создать нового пациента?",
      "Angaben stimmen mit einer bestehenden Patientenakte überein: was genau, steht beim Patienten. Anfrage mit ihr verknüpfen oder einen neuen Patienten anlegen?",
    )
    : tx(
      "Совпадают только контактные данные: что именно, указано у пациента. Привязать можно лишь при том же имени и дате рождения. Создать нового пациента?",
      "Nur Kontaktdaten stimmen überein: was genau, steht beim Patienten. Verknüpfen geht nur bei gleichem Namen und Geburtsdatum. Neuen Patienten anlegen?",
    );
}

function amlRiskForCountries(
  lists: RiskCountryLists,
  ...values: Array<string | null | undefined>
): {
  tier: AmlRiskTier;
  countries: string[];
} | null {
  // A stored value may be a country name of an older row.
  const countries = [...new Set(values.map((value) => countryCodeFromStoredValue(value)).filter(Boolean))]
    .filter((code) => isRiskCountry(code, lists));
  if (countries.length === 0) return null;
  return {
    tier: countries.some((code) => isBlacklistCountry(code, lists)) ? "blacklist" : "high_risk",
    countries,
  };
}

/**
 * The country boxes of the § 15 form (QA 2026-10-10 B4): "Vertragspartner ist
 * dort niedergelassen oder wohnhaft" only when the patient lives there; a
 * citizenship of the patient and every country of a third-party payer
 * (residence, seat, citizenship) tick "Transaktion mit Bezug zu einem
 * Drittstaat mit hohem Risiko" — the payer is not the contract partner.
 */
function amlCountryBoxes(
  lists: RiskCountryLists,
  country: string | null | undefined,
  citizenships: readonly string[],
  payerCountries: readonly string[],
): { resident: boolean; transaction: boolean } {
  return {
    resident: amlRiskForCountries(lists, country) !== null,
    transaction: amlRiskForCountries(lists, ...citizenships, ...payerCountries) !== null,
  };
}

/**
 * Why the enhanced check is required (owner rule 2026-10-07): the server's
 * reasons with the black-list countries, or a black-list country the wizard
 * shows before it is saved; "" while nothing requires it. Required by the
 * risk level alone, it points to the risk assessment: the level label itself
 * is not shown (owner 2026-10-19), but a required check never stands there
 * without a reason. An unsaved black-list country names itself before the
 * level the server still reports.
 */
function amlEnhancedCheckRequiredText(
  check: LeadEnhancedCheck | null,
  blacklistCountries: readonly string[],
  tx: Tx,
  lang: Lang,
): string {
  const triggers = enhancedCheckTriggers(check);
  const ruleTriggers = triggers.filter((reason) => reason !== RISK_ASSESSMENT_REASON);
  const reasons = ruleTriggers.length > 0
    ? enhancedCheckReasonsText(ruleTriggers, tx)
    : blacklistCountries.length > 0
      ? tx("страна из чёрного списка", "Land auf der Blacklist")
      : enhancedCheckReasonsText(triggers, tx);
  if (!reasons) return "";
  const countries = [...new Set([...(check?.countries ?? []), ...blacklistCountries])]
    .map((code) => countryLabel(code, lang))
    .join(", ");
  return countries ? `${reasons} (${countries})` : reasons;
}

/**
 * Whether the server judged the enhanced check for good: loaded (the lead
 * exists) and no possible sanctions match waits. Only then may the wizard say
 * "not required" (QA 2026-10-10: before the lead existed it said so next to a
 * flagged name).
 */
function amlCheckSettled(check: LeadEnhancedCheck | null): boolean {
  return Boolean(check) && !check?.reasons.includes(SANCTIONS_REVIEW_PENDING);
}

/** Information next to the check, never a requirement: an open sanctions match, a high-risk country, a PEP. */
function amlEnhancedCheckHints({
  check,
  required,
  highRiskCountries,
  pep,
  tx,
  lang,
}: {
  check: LeadEnhancedCheck | null;
  /** The check is required (the server's answer or an unsaved black-list country). */
  required: boolean;
  highRiskCountries: readonly string[];
  pep: boolean;
  tx: Tx;
  lang: Lang;
}): string[] {
  const hints: string[] = [];
  if (check?.reasons.includes(SANCTIONS_REVIEW_PENDING)) {
    hints.push(enhancedCheckReasonsText([SANCTIONS_REVIEW_PENDING], tx));
  }
  // "Decided separately" would contradict a required check (level 2 and more,
  // QA 2026-10-10; also an unsaved black-list country next to a listed one).
  if (highRiskCountries.length > 0 && !required) {
    hints.push(
      highRiskCountryHint(highRiskCountries.map((code) => countryLabel(code, lang)).join(", "), tx, amlCheckSettled(check)),
    );
  }
  if (pep) hints.push(pepEnhancedCheckHint(tx));
  return hints;
}

function blankAmlEnhancedDueDiligence(): AmlEnhancedDueDiligenceDraft {
  return {
    // Ticked only when the enhanced check is required (see `openAmlSheet`):
    // a voluntary check is the finding of the individual review (QA 2026-10-11).
    internalRiskAnalysis: false,
    individualReview: false,
    riskReason: "",
    assetOrigin: "",
    assetOriginEvidence: [],
    pepContractPartner: false,
    pepBeneficialOwner: false,
    pepStatusChecked: false,
    pepReviews: {},
    pepOfficeFunction: "",
    pepAssetOrigin: "",
    sanctionsLinks: "",
    highRiskCountryTransaction: false,
    highRiskCountryResident: false,
    affectedThirdCountry: "",
    additionalContractPartnerInfo: "",
    additionalBeneficialOwnerInfo: "",
    intendedBusinessRelationshipInfo: "",
    contractPartnerAssetInfo: "",
    beneficialOwnerAssetInfo: "",
    transactionReasons: "",
    plannedAssetUse: "",
    managerApprovalName: "",
    unusualComplexOrLarge: false,
    unusualPattern: false,
    noLawfulPurpose: false,
    investigationResults: "",
    continuousMonitoring: "",
    additionalMeasures: "",
    reviewerName: "",
    reviewDate: appDateKey(),
  };
}

type MasterFieldKey =
  | "referrerPatientId"
  | "guardian"
  | "firstName"
  | "lastName"
  | "middleName"
  | "birthDate"
  | "legalSex"
  | "email"
  | "phone"
  | "street"
  | "city"
  | "zip"
  | "insuranceType"
  | "insuranceProvider"
  | "insuranceNumber";

type MasterValidationErrors = Partial<Record<MasterFieldKey, string>>;

type ValidationIssue = {
  key: string;
  step: StepId;
  subtab?: OrderDocsSubtab;
  message: string;
  fieldId?: string;
};

type ValidationContext =
  | { kind: "master" }
  /** `qualification`: only what the server's qualification asks for (the rest blocks the conversion alone). */
  | { kind: "documents"; scope?: "qualification" }
  | { kind: "order" }
  | { kind: "server"; reasons: string[] };

type WizardDocumentPreview = {
  contentType: string;
  id: string;
  kind: "image" | "pdf";
  title: string;
  url: string;
};

const ignoreDocumentPreviewReady = () => undefined;

const AUTOSAVE_DELAY_MS = 800;
/** The first save of a new lead found an existing patient with the same name and birth date. */
class ProspectDuplicateError extends Error {}
const MAX_DOCUMENT_FILE_SIZE = 25 * 1024 * 1024;
const LeadMedicalIntakeForm = lazy(() =>
  import("./lead-medical-intake-form").then((module) => ({
    default: module.LeadMedicalIntakeForm,
  })),
);
const WizardPortalAccessDialog = lazy(() =>
  import("./wizard/wizard-portal-access-dialog").then((module) => ({
    default: module.WizardPortalAccessDialog,
  })),
);
const SERVICE_CONCERN_ID = "lead-wizard-concern";
const SERVICE_NOTES_ID = "lead-wizard-service-notes";
const SERVICES_INTERNAL_NOTE_ID = "lead-wizard-services-internal-note";
const RISK_ASSESSMENT_SECTION_ID = "lead-wizard-risk-assessment";
const GWG_SHEETS_SECTION_ID = "lead-wizard-gwg-sheets";
const ENHANCED_CHECK_SECTION_ID = "lead-wizard-enhanced-check";
/** The preview's refusal leads to the risk assessment instead of a person's identity data. */
const PREVIEW_JUMP_RISK = "risk-assessment";
/** The preview's refusal of an organisation's GwG sheet leads to "who pays". */
const PREVIEW_JUMP_PAYER = "payer-declaration";
/** Suffix of a preview jump to a person's proof of authority (DEV 2026-10-27). */
const AUTHORITY_JUMP = "#authority";
const SERVICE_SPECIALTIES_ID = "lead-wizard-specialties";
const MEDICAL_ANAMNESE_ID = "lead-wizard-anamnese";
const ORDER_DATE_FROM_ID = "lead-wizard-program-date-from";
const ORDER_DATE_TO_ID = "lead-wizard-program-date-to";
const ORDER_SERVICE_SELECT_ID = "lead-wizard-order-service-select";
const PREPAYMENT_AMOUNT_ID = "lead-wizard-prepayment-amount";
const PRIVACY_CONSENT_ID = "lead-wizard-privacy-consent";
const HEALTHCARE_CONSENT_ID = "lead-wizard-healthcare-consent";
const CONFIDENTIALITY_RELEASE_ID = "lead-wizard-confidentiality-release";
const SELF_DISCLOSURE_SECTION_ID = "lead-wizard-self-disclosure";
/** Server blocking reason (crates/server/src/routes/leads.rs `SELF_DISCLOSURE_UNSIGNED`). */
const SELF_DISCLOSURE_UNSIGNED_REASON = "Patient form is not signed";
/**
 * Server conversion reason: the contract data of the representatives (birth
 * place, address, citizenships, identity document …) is incomplete. The
 * readiness names the keys in `contract_details_missing` (`rep1_birth_place`,
 * `rep2_id_valid_until` …; the same keys as `representative_details_incomplete`).
 */
const CONTRACT_DETAILS_MISSING_REASON = "Contract details of the representatives are missing";
const PRIVACY_DOCUMENT_ID = "lead-wizard-privacy-document";
const IDENTITY_DOCUMENT_ID = "lead-wizard-identity-document";
const FRAMEWORK_DOCUMENT_ID = "lead-wizard-framework-document";
const COST_THRESHOLD_ID = "lead-wizard-cost-threshold";
const ORDER_DOCUMENT_ID = "lead-wizard-order-document";
const ORDER_COST_ESTIMATE_DOCUMENT_ID = "lead-wizard-order-cost-estimate-document";
const QUOTE_SECTION_ID = "lead-wizard-quote";
const COST_ESTIMATE_DOCUMENT_ID = "lead-wizard-cost-estimate-document";
const COST_ESTIMATE_WORK_TYPES_ID = "lead-wizard-cost-estimate-work-types";
/** Server readiness reason (crates/server/src/routes/leads.rs): the VKS lists medical work types only. */
const COST_ESTIMATE_WORK_TYPES_REASON = "Medical work types are not selected";
const COST_ESTIMATE_OUTDATED_REASON = "Preliminary cost calculation document is missing";
const COST_ESTIMATE_WORK_TYPES_STEP = { ru: "Заказ и документы", de: "Auftrag & Dokumente" };
const DELETE_REASON_MIN_CHARS = 5;
const WIZARD_DOCUMENT_SECTION_CLASS = "min-w-0 space-y-2 rounded-xl border border-border bg-card p-3";

/** Each wizard group sits on its own card against the shared muted canvas. */
function Section({ className, ...props }: ComponentProps<typeof WorkspaceSection>) {
  return <WorkspaceSection {...props} className={cn(WIZARD_DOCUMENT_SECTION_CLASS, className)} />;
}

const DISCOVERY_SOURCE_OPTIONS = [
  { value: "customer_referral", ru: "Рекомендация клиента", de: "Empfehlung eines Kunden" },
  { value: "online", ru: "Онлайн", de: "Online" },
  { value: "employee_referral", ru: "Рекомендация сотрудника", de: "Empfehlung eines Mitarbeiters" },
  { value: "medical_referral", ru: "Рекомендация врача или клиники", de: "Empfehlung eines Arztes oder einer Klinik" },
  { value: "partner_referral", ru: "Партнёр или агентство", de: "Partner oder Agentur" },
  { value: "insurance_referral", ru: "Страховая компания", de: "Versicherung" },
  { value: "social_media", ru: "Социальные сети", de: "Soziale Medien" },
  { value: "advertising", ru: "Реклама", de: "Werbung" },
  { value: "event", ru: "Мероприятие", de: "Veranstaltung" },
  { value: "other", ru: "Другое", de: "Sonstiges" },
] as const;

function referrerPatientOptionLabel(option: LeadReferrerPatientOption) {
  const name = [option.title, option.first_name, option.last_name]
    .map((value) => value?.trim())
    .filter(Boolean)
    .join(" ");
  return [option.patient_id, name].filter(Boolean).join(" · ");
}

const MASTER_FIELD_ORDER: MasterFieldKey[] = [
  "referrerPatientId",
  "guardian",
  "firstName",
  "lastName",
  "middleName",
  "birthDate",
  "legalSex",
  "email",
  "phone",
  "street",
  "zip",
  "city",
  "insuranceType",
  "insuranceProvider",
  "insuranceNumber",
];

/** The address country (QA2 S2-1: invoices need it, asked before the conversion). */
const ADDRESS_COUNTRY_FIELD_ID = "lead-wizard-country";

const MASTER_FIELD_IDS: Record<MasterFieldKey, string> = {
  referrerPatientId: "lead-wizard-referrer-patient",
  guardian: "lead-wizard-guardian",
  firstName: "lead-wizard-first-name",
  lastName: "lead-wizard-last-name",
  middleName: "lead-wizard-middle-name",
  birthDate: "lead-wizard-birth-date",
  legalSex: "lead-wizard-legal-sex",
  email: "lead-wizard-email",
  phone: "lead-wizard-phone",
  street: "lead-wizard-street",
  city: "lead-wizard-city",
  zip: "lead-wizard-zip",
  insuranceType: "lead-wizard-insurance-type",
  insuranceProvider: "lead-wizard-insurance-provider",
  insuranceNumber: "lead-wizard-insurance-number",
};

/** Lead columns a refusal of the server names (`field` of a 422), by wizard field. */
const SERVER_MASTER_FIELDS: Record<string, MasterFieldKey> = {
  first_name: "firstName",
  last_name: "lastName",
  date_of_birth: "birthDate",
  legal_sex: "legalSex",
  email: "email",
  phone: "phone",
};

/** Ids of the other step-1 controls, for their `<label for>` (QA 2026-10-11, N-01). */
const STEP1_CONTROL_IDS = {
  discoverySource: "lead-wizard-discovery-source",
  discoverySourceOther: "lead-wizard-discovery-source-other",
  middleName: "lead-wizard-middle-name",
  suffix: "lead-wizard-name-suffix",
  whatsapp: "lead-wizard-whatsapp",
  language: "lead-wizard-language",
  region: "lead-wizard-region",
  citizenships: "lead-wizard-citizenships",
  hasInsurance: "lead-wizard-has-insurance",
  insuranceCoversGermany: "lead-wizard-insurance-covers-germany",
} as const;

/** Error ids of the step-1 fields the patient portal knows (see `Step1PortalProvider`). */
const STEP1_PORTAL_ERROR_IDS: Record<string, string> = {
  firstName: `${MASTER_FIELD_IDS.firstName}-error`,
  lastName: `${MASTER_FIELD_IDS.lastName}-error`,
  birthDate: `${MASTER_FIELD_IDS.birthDate}-error`,
  legalSex: `${MASTER_FIELD_IDS.legalSex}-error`,
  phone: `${MASTER_FIELD_IDS.phone}-error`,
  street: `${MASTER_FIELD_IDS.street}-error`,
  city: `${MASTER_FIELD_IDS.city}-error`,
  zip: `${MASTER_FIELD_IDS.zip}-error`,
};

const STEPS = WIZARD_STEPS;

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

function inputString(value: unknown, fallback = "") {
  return typeof value === "string" || typeof value === "number"
    ? String(value)
    : fallback;
}

function inputStringArray(value: unknown) {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string" && item.trim().length > 0)
    : [];
}

function costEstimateAdditionalLanguage(value: unknown): CostEstimateAdditionalLanguage {
  const normalized = inputString(value).toLowerCase();
  return normalized === "ru" || normalized === "en" || normalized === "es"
    ? normalized
    : "";
}

function germanDocumentDate(value: string) {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value.trim());
  return match ? `${match[3]}.${match[2]}.${match[1]}` : value.trim();
}

function questionnairePayload(lead: LeadDetail) {
  const raw = asRecord(lead.raw_payload);
  return asRecord(raw?.["payload"]);
}

function questionnaireText(lead: LeadDetail, ...keys: string[]) {
  const payload = questionnairePayload(lead);
  for (const key of keys) {
    const value = payload?.[key];
    if (typeof value === "string" && value.trim()) return value.trim();
  }
  return "";
}

function emptyTrustedContact(): TrustedContactDraft {
  return {
    id: crypto.randomUUID(),
    relatedPatientId: "",
    relatedPatientLabel: "",
    name: "",
    phone: "",
    email: "",
    relation: "",
    birthDate: "",
    address: "",
  };
}

function trustedContactsFromLead(lead: LeadDetail): TrustedContactDraft[] {
  const storedContacts = Array.isArray(lead.trusted_contacts)
    ? lead.trusted_contacts.flatMap((contact) => {
        const name = contact.name?.trim();
        if (!name) return [];
        return [{
          id: contact.id || crypto.randomUUID(),
          relatedPatientId: contact.related_patient_id ?? "",
          relatedPatientLabel: name,
          name,
          phone: contact.phone ?? "",
          email: contact.email ?? "",
          relation: contact.relation ?? "",
          birthDate: contact.birth_date ?? "",
          address: contact.address ?? "",
          scopeCodes: normalizeScopeCodes(contact.scope_codes ?? []),
        }];
      })
    : [];
  if (storedContacts.length > 0) return storedContacts;

  const legacyName = lead.trusted_contact_name
    ?? questionnaireText(lead, "emergencyContactName", "trustedContactName");
  if (!legacyName.trim()) return [];
  return [{
    id: crypto.randomUUID(),
    relatedPatientId: "",
    relatedPatientLabel: "",
    name: legacyName.trim(),
    phone: lead.trusted_contact_phone
      ?? questionnaireText(lead, "emergencyContactPhone", "trustedContactPhone"),
    email: lead.trusted_contact_email
      ?? questionnaireText(lead, "emergencyContactEmail", "trustedContactEmail"),
    relation: lead.trusted_contact_relation
      ?? questionnaireText(lead, "emergencyContactRelation", "trustedContactRelation"),
    birthDate: lead.trusted_contact_birth_date ?? "",
    address: lead.trusted_contact_address
      ?? questionnaireText(lead, "emergencyContactAddress", "trustedContactAddress"),
  }];
}

function storedCommercialDraftFromLead(lead: LeadDetail): StoredCommercialDraft | null {
  const stored = asRecord(lead.wizard_state?.["commercial_draft"]);
  if (!stored) return null;

  const lines = Array.isArray(stored.lines)
    ? stored.lines.flatMap((value, index) => {
        const line = asRecord(value);
        if (!line) return [];
        return [{
          id: inputString(line.id, `stored-line-${index + 1}`),
          agencyServiceId:
            typeof line.agency_service_id === "string" ? line.agency_service_id : null,
          agencyServicePriceVersionId:
            typeof line.agency_service_price_version_id === "string"
              ? line.agency_service_price_version_id
              : null,
          clientReference:
            typeof line.client_reference === "string" ? line.client_reference : null,
          managedByWizard: line.managed_by_wizard !== false,
          isCostPassthrough: line.is_cost_passthrough === true,
          description: inputString(line.description),
          catalogDescription: inputString(line.catalog_description),
          catalogDescriptionItems: serviceDescriptionItems(
            Array.isArray(line.catalog_description_items) ? line.catalog_description_items as ServiceDescriptionItem[] : undefined,
            inputString(line.catalog_description),
          ),
          catalogUnitLabel: inputString(line.catalog_unit_label),
          currency: inputString(line.currency, "EUR"),
          quantity: inputString(line.quantity, "1"),
          price: inputString(line.price),
          vat: inputString(line.vat, "19"),
          discount: inputString(line.discount),
        }];
      })
    : [];

  return {
    lines,
    savedAt: typeof stored.saved_at === "string" ? stored.saved_at : null,
    paidAmount: inputString(stored.paid_amount),
    prepayment: stored.prepayment === true,
    prepaymentAmount: inputString(stored.prepayment_amount),
  };
}

/** Technical line under the autosave error: which request failed and what the server said. */
function autosaveErrorDetailText(stage: string, error: unknown) {
  const status = error instanceof ApiRequestError && error.status ? ` · HTTP ${error.status}` : "";
  const message = error instanceof Error ? error.message.trim().slice(0, 200) : "";
  return `${stage}${status}${message ? ` · ${message}` : ""}`;
}

function autosaveSnapshotSignature(snapshot: AutosaveSnapshot) {
  // Moving between tabs is UI navigation, not a data change. Persist the
  // current tab with the next real save without issuing a write for each click.
  return JSON.stringify({
    draft: snapshot.draft,
    lines: snapshot.lines,
    paidAmount: snapshot.paidAmount,
    prepayment: snapshot.prepayment,
    prepaymentAmount: snapshot.prepaymentAmount,
  });
}

/**
 * A new request nobody has touched yet takes an automatic prefill (the
 * patient's framework contract, a minor's parents) as its starting state: the
 * signature that counts as saved from then on, or null when staff already
 * changed something (QA F-C6: closing an untouched «Повторное обращение»
 * asked «Закрыть без сохранения?»).
 */
function untouchedPrefillSignature(
  snapshot: AutosaveSnapshot | null,
  savedSignature: string,
  nextDraft: (draft: Draft) => Draft,
) {
  if (!snapshot || autosaveSnapshotSignature(snapshot) !== savedSignature) return null;
  return autosaveSnapshotSignature({ ...snapshot, draft: nextDraft(snapshot.draft) });
}

/**
 * The answers the client's form writes too (insurance, phone, middle name),
 * as the wizard sends them. The wizard sends the whole lead on every save: a
 * value staff entered in the client's form was overwritten by the wizard's
 * older draft (QA 2026-11-10: «Есть ли страховка: Нет» became «Не указано»).
 * A value equal to the last one loaded or sent is left out — the server keeps
 * what is stored.
 */
const CLIENT_FORM_PAYLOAD_KEYS = [
  "has_insurance",
  "insurance_covers_germany",
  "insurance_type",
  "insurance_provider",
  "insurance_number",
  "phone",
  "middle_name",
] as const;

function clientFormPayloadValues(draft: Draft): Record<(typeof CLIENT_FORM_PAYLOAD_KEYS)[number], unknown> {
  return {
    has_insurance: draft.hasInsurance ? draft.hasInsurance === "yes" : null,
    insurance_covers_germany: draft.insuranceCoversGermany,
    insurance_type: draft.insuranceType || null,
    insurance_provider: draft.insuranceProvider.trim(),
    insurance_number: draft.insuranceNumber.trim(),
    phone: draft.phone.trim(),
    middle_name: draft.middleName.trim(),
  };
}

/** `payload` without the client's-form answers that equal `known` (see {@link CLIENT_FORM_PAYLOAD_KEYS}). */
export function withoutUnchangedClientFormAnswers<T extends Record<string, unknown>>(
  payload: T,
  known: Partial<Record<string, unknown>> | null,
): T {
  if (!known) return payload;
  const next: Record<string, unknown> = { ...payload };
  for (const key of CLIENT_FORM_PAYLOAD_KEYS) {
    if (key in next && key in known && JSON.stringify(next[key]) === JSON.stringify(known[key])) delete next[key];
  }
  return next as T;
}

function autosavePayload(
  snapshot: AutosaveSnapshot,
  previousWizardState: Record<string, unknown>,
  includeClinicalDraft = true,
  /** False for a lead attached to an existing patient: the anamnesis shown is the patient's, not the lead's text. */
  includeLeadAnamnese = true,
) {
  const { draft, lines, paidAmount, prepayment, prepaymentAmount, step } = snapshot;
  const payload: Record<string, unknown> & { wizard_state: Record<string, unknown> } = {
    date_of_birth: draft.birthDate || undefined,
    legal_sex: draft.legalSex || undefined,
    email: draft.email.trim(),
    phone: draft.phone.trim(),
    middle_name: draft.middleName.trim(),
    suffix: draft.suffix.trim(),
    whatsapp_number: draft.whatsappNumber.trim(),
    // Cleared answers persist (owner decision 2026-10-23): `null` / empty clears the stored
    // value; left out, it stayed. The required date of birth and sex above stay left out when empty.
    has_insurance: draft.hasInsurance ? draft.hasInsurance === "yes" : null,
    // Empty clears the stored answer (self-pay resets it); left out, it stayed.
    insurance_covers_germany: draft.insuranceCoversGermany,
    insurance_type: draft.insuranceType || null,
    insurance_provider: draft.insuranceProvider.trim(),
    insurance_number: draft.insuranceNumber.trim(),
    trusted_contacts: draft.trustedContacts.map((contact) => ({
      id: contact.id,
      related_patient_id: contact.relatedPatientId || null,
      name: contact.name.trim(),
      phone: contact.phone.trim() || null,
      email: contact.email.trim() || null,
      relation: contact.relation.trim() || null,
      birth_date: contact.birthDate || null,
      address: contact.address.trim() || null,
    })),
    address_supplement: draft.addressSupplement.trim(),
    street_address: draft.street.trim(),
    city: draft.city.trim(),
    state: draft.state.trim(),
    zip_code: draft.zip.trim(),
    country: draft.country.trim(),
    citizenships: normalizeCitizenships(draft.citizenships),
    primary_language: draft.language.trim(),
    primary_concern_text: draft.concern.trim(),
    additional_concerns: draft.anamnese.trim(),
    services: draft.serviceNeeds,
    needs_interpreter: draft.serviceNeeds.includes("interpreter_support"),
    notes: draft.serviceNotes.trim(),
    services_internal_note: draft.servicesInternalNote.trim(),
    requested_specialties: draft.specialties,
    consent_privacy_practices: draft.privacyConsent,
    consent_healthcare: draft.healthcareConsent,
    referrer_patient_id: draft.discoverySource === "customer_referral"
      ? draft.referrerPatientId
      : "",
    wizard_state: {
      ...previousWizardState,
      step,
      onboarding_version: 3,
      discovery_source: draft.discoverySource,
      discovery_source_other: draft.discoverySource === "other"
        ? draft.discoverySourceOther
        : "",
      referrer_patient_id: draft.discoverySource === "customer_referral"
        ? draft.referrerPatientId || null
        : null,
      referrer_patient_label: draft.discoverySource === "customer_referral"
        ? draft.referrerPatientLabel
        : "",
      referrer: draft.referrer,
      program_date_from: draft.programDateFrom,
      program_date_to: draft.programDateTo,
      framework_contract_id: draft.frameworkContractId || null,
      contract_valid_from: draft.contractValidFrom,
      // A threshold the field refuses is not sent: the stored one stays (the server refuses
      // the whole save for it, QA 2026-11-11 V-13); an older unreadable one is dropped.
      cost_threshold: validCostThresholdInput(draft.costThreshold)
        ? draft.costThreshold
        : typeof previousWizardState.cost_threshold === "string" && validCostThresholdInput(previousWizardState.cost_threshold)
          ? previousWizardState.cost_threshold
          : "",
      // `citizenships` is the one source; the legacy key of older leads is
      // dropped (undefined is left out of the JSON body).
      registration_country: undefined,
      // The identity document data entered from the scan is the one place of
      // "valid until" (2026-10-24); the wizard's old key is dropped the same way.
      passport_expiry: undefined,
      aml_enhanced_due_diligence: draft.amlEnhancedDueDiligence,
      selected_specialization_work_type_ids:
        draft.selectedSpecializationWorkTypeIds,
      cost_estimate_additional_language:
        draft.costEstimateAdditionalLanguage || null,
      service_comments: draft.serviceNeeds.reduce<Record<string, string>>((comments, value) => {
        const comment = draft.serviceComments[value];
        if (comment?.trim()) comments[value] = comment;
        return comments;
      }, {}),
      clinical_draft: includeClinicalDraft
        ? {
            narrative: draft.narrative,
            diagnoses: draft.diagnoses,
            medications: draft.medications,
            allergies: draft.allergies,
            caves: draft.caves,
          }
        : null,
      commercial_draft: {
        lines: lines.map((line) => ({
          id: line.id,
          agency_service_id: line.agencyServiceId,
          agency_service_price_version_id: line.agencyServicePriceVersionId,
          client_reference: line.clientReference,
          managed_by_wizard: line.managedByWizard !== false,
          is_cost_passthrough: line.isCostPassthrough === true,
          description: line.description,
          catalog_description: line.catalogDescription,
          catalog_description_items: serviceDescriptionItems(line.catalogDescriptionItems, line.catalogDescription),
          catalog_unit_label: line.catalogUnitLabel,
          currency: line.currency,
          quantity: line.quantity,
          price: line.price,
          vat: line.vat,
          discount: line.discount ?? "",
        })),
        paid_amount: paidAmount,
        prepayment,
        prepayment_amount: prepaymentAmount,
        saved_at: new Date().toISOString(),
      },
    },
  };

  if (draft.firstName.trim()) payload.first_name = draft.firstName.trim();
  if (draft.lastName.trim()) payload.last_name = draft.lastName.trim();

  if (!includeLeadAnamnese) delete payload.additional_concerns;
  return payload;
}

function recordFromUnknown(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : {};
}

function firstString(record: Record<string, unknown>, ...keys: string[]) {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "string" && value.trim()) return value;
  }
  return "";
}

function nullableString(record: Record<string, unknown>, ...keys: string[]) {
  return firstString(record, ...keys).trim() || null;
}

function firstBoolean(record: Record<string, unknown>, ...keys: string[]) {
  return keys.some((key) => record[key] === true);
}

function amlEnhancedDueDiligenceFromLead(lead: LeadDetail): AmlEnhancedDueDiligenceDraft {
  const stored = recordFromUnknown(lead.wizard_state?.["aml_enhanced_due_diligence"]);
  const defaults = blankAmlEnhancedDueDiligence();
  return {
    internalRiskAnalysis: stored["internalRiskAnalysis"] === true,
    individualReview: stored["individualReview"] === true,
    riskReason: inputString(stored["riskReason"]),
    assetOrigin: inputString(stored["assetOrigin"]),
    assetOriginEvidence: parseAssetOriginEvidence(stored["assetOriginEvidence"]),
    pepContractPartner: stored["pepContractPartner"] === true,
    pepBeneficialOwner: stored["pepBeneficialOwner"] === true,
    pepStatusChecked: stored["pepStatusChecked"] === true,
    pepReviews: parsePepReviews(stored["pepReviews"]),
    pepOfficeFunction: inputString(stored["pepOfficeFunction"]),
    pepAssetOrigin: inputString(stored["pepAssetOrigin"]),
    sanctionsLinks: inputString(stored["sanctionsLinks"]),
    highRiskCountryTransaction: stored["highRiskCountryTransaction"] === true,
    highRiskCountryResident: stored["highRiskCountryResident"] === true,
    affectedThirdCountry: inputString(stored["affectedThirdCountry"]),
    additionalContractPartnerInfo: inputString(stored["additionalContractPartnerInfo"]),
    additionalBeneficialOwnerInfo: inputString(stored["additionalBeneficialOwnerInfo"]),
    intendedBusinessRelationshipInfo: inputString(stored["intendedBusinessRelationshipInfo"]),
    contractPartnerAssetInfo: inputString(stored["contractPartnerAssetInfo"]),
    beneficialOwnerAssetInfo: inputString(stored["beneficialOwnerAssetInfo"]),
    transactionReasons: inputString(stored["transactionReasons"]),
    plannedAssetUse: inputString(stored["plannedAssetUse"]),
    managerApprovalName: inputString(stored["managerApprovalName"]),
    unusualComplexOrLarge: stored["unusualComplexOrLarge"] === true,
    unusualPattern: stored["unusualPattern"] === true,
    noLawfulPurpose: stored["noLawfulPurpose"] === true,
    investigationResults: inputString(stored["investigationResults"]),
    continuousMonitoring: inputString(stored["continuousMonitoring"]),
    additionalMeasures: inputString(stored["additionalMeasures"]),
    reviewerName: inputString(stored["reviewerName"]),
    reviewDate: inputString(stored["reviewDate"], defaults.reviewDate),
  };
}

function serviceCommentsFromLead(lead: LeadDetail) {
  const stored = recordFromUnknown(lead.wizard_state?.["service_comments"]);
  return Object.entries(stored).reduce<Record<string, string>>((comments, [value, comment]) => {
    if (typeof comment !== "string" || !value.trim()) return comments;
    comments[normalizeLeadServiceValue(value)] = comment;
    return comments;
  }, {});
}

function normalizedLanguageCode(value: string | null | undefined) {
  const key = value?.trim().toLowerCase().replaceAll("_", "-");
  if (!key) return "";
  const aliases: Record<string, string> = {
    deutsch: "de",
    german: "de",
    englisch: "en",
    english: "en",
    russisch: "ru",
    russian: "ru",
    "русский": "ru",
    ukrainisch: "uk",
    ukrainian: "uk",
    "українська": "uk",
    arabisch: "ar",
    arabic: "ar",
    portugiesisch: "pt",
    portuguese: "pt",
    "französisch": "fr",
    french: "fr",
    spanisch: "es",
    spanish: "es",
    italienisch: "it",
    italian: "it",
    "türkisch": "tr",
    turkish: "tr",
    polnisch: "pl",
    polish: "pl",
    tschechisch: "cs",
    czech: "cs",
    "dänisch": "da",
    danish: "da",
    griechisch: "el",
    greek: "el",
    lettisch: "lv",
    latvian: "lv",
    chinesisch: "zh",
    chinese: "zh",
    persisch: "fa",
    persian: "fa",
    farsi: "fa",
    urdu: "ur",
  };
  const normalized = aliases[key] ?? key.split("-")[0] ?? "";
  return LANGUAGE_OPTIONS.some((option) => option.value === normalized) ? normalized : "";
}

/**
 * A Ukrainian preferred language saved before (owner 2026-12-09, QA T9-15): the
 * wizard shows none and keeps the stored one until staff pick another.
 */
function storedUkrainianLanguage(value: string | null | undefined) {
  return Boolean(value?.trim()) && (offeredPreferredLanguage(value) === "" || normalizedLanguageCode(value) === "uk");
}

/** The autosave `payload` without an empty language that would clear a stored Ukrainian one (QA T9-15). */
export function withoutClearedUkrainianLanguage<T extends Record<string, unknown>>(
  payload: T,
  storedLanguage: string | null | undefined,
): T {
  if (payload.primary_language !== "" || !storedUkrainianLanguage(storedLanguage)) return payload;
  const next: Record<string, unknown> = { ...payload };
  delete next.primary_language;
  return next as T;
}

function clinicalRowsFromLead(lead: LeadDetail) {
  const clinical = recordFromUnknown(lead.wizard_state?.["clinical_draft"]);
  const rows = <T,>(key: string, map: (row: Record<string, unknown>, index: number) => T) => (
    Array.isArray(clinical[key])
      ? (clinical[key] as unknown[]).map((item, index) => map(recordFromUnknown(item), index))
      : []
  );
  const narrativeRow = asRecord(clinical["narrative"]);
  const fallbackAnamnese = lead.additional_concerns?.trim() || null;
  const narrative: ClinicalNarrative | null = narrativeRow || fallbackAnamnese
      ? {
        id: narrativeRow && typeof narrativeRow.id === "string" ? narrativeRow.id : null,
        case_id: narrativeRow
          ? nullableString(narrativeRow, "case_id", "caseId")
          : null,
        anamnese_aktuelle: narrativeRow
          ? nullableString(narrativeRow, "anamnese_aktuelle") ?? fallbackAnamnese
          : fallbackAnamnese,
        anamnese_vorgeschichte: narrativeRow
          ? nullableString(narrativeRow, "anamnese_vorgeschichte")
          : null,
        anamnese_vegetative: narrativeRow
          ? nullableString(narrativeRow, "anamnese_vegetative")
          : null,
        anamnese_sozial: narrativeRow
          ? nullableString(narrativeRow, "anamnese_sozial")
          : null,
        anamnese_familie: narrativeRow
          ? nullableString(narrativeRow, "anamnese_familie")
          : null,
        beurteilung: narrativeRow ? nullableString(narrativeRow, "beurteilung") : null,
        anamnese_at: narrativeRow
          ? nullableString(narrativeRow, "anamnese_at", "anamneseAt")
          : null,
        is_active: narrativeRow?.is_active !== false,
        created_at: narrativeRow ? nullableString(narrativeRow, "created_at") : null,
        updated_at: narrativeRow ? nullableString(narrativeRow, "updated_at") : null,
      }
    : null;

  return {
    narrative,
    diagnoses: rows("diagnoses", (row, index): ClinicalDiagnosis => {
      const kindValue = firstString(row, "kind");
      const certaintyValue = firstString(row, "certainty");
      const chronificationValue = firstString(row, "chronifizierung", "chronification");
      const statusValue = firstString(row, "status");
      const sourceMode = firstString(row, "source_mode", "sourceMode");
      return {
        id: null,
        case_id: nullableString(row, "case_id", "caseId"),
        cid: firstString(row, "cid", "id") || `lead-diagnosis-${index + 1}`,
        parent_cid: nullableString(row, "parent_cid", "parentCid", "parent_id"),
        parent_id: null,
        kind: ["main", "secondary", "prozedur"].includes(kindValue)
          ? kindValue as ClinicalDiagnosis["kind"]
          : index === 0 ? "main" : "secondary",
        label: firstString(row, "label"),
        certainty: ["verdacht", "bestaetigt", "zustand_nach"].includes(certaintyValue)
          ? certaintyValue as ClinicalDiagnosis["certainty"]
          : "bestaetigt",
        chronifizierung: ["akut", "chronisch", "rezidivierend"].includes(chronificationValue)
          ? chronificationValue as ClinicalDiagnosis["chronifizierung"]
          : null,
        icd_code: nullableString(row, "icd_code", "icdCode"),
        ops_code: nullableString(row, "ops_code", "opsCode"),
        diagnosed_on: nullableString(row, "diagnosed_on", "diagnosedOn"),
        note: nullableString(row, "note"),
        source_mode: sourceMode === "extern" ? "extern" : "intern",
        provider_id: nullableString(row, "provider_id", "providerId"),
        provider_name: nullableString(row, "provider_name", "providerName"),
        doctor_id: nullableString(row, "doctor_id", "doctorId"),
        doctor_name: nullableString(row, "doctor_name", "doctorName"),
        doctor_title: nullableString(row, "doctor_title", "doctorTitle"),
        doctor_fachbereich: nullableString(row, "doctor_fachbereich", "doctorFachbereich"),
        external_clinic: nullableString(row, "external_clinic", "externalClinic"),
        external_doctor: nullableString(row, "external_doctor", "externalDoctor"),
        external_country: nullableString(row, "external_country", "externalCountry"),
        treating_doctor_id: nullableString(row, "treating_doctor_id", "treatingDoctorId"),
        treating_doctor_name: nullableString(row, "treating_doctor_name", "treatingDoctorName"),
        treating_doctor_title: nullableString(row, "treating_doctor_title", "treatingDoctorTitle"),
        treating_none: firstBoolean(row, "treating_none", "treatingNone"),
        status: ["active", "chronic", "resolved"].includes(statusValue)
          ? statusValue as ClinicalDiagnosis["status"]
          : chronificationValue === "chronisch" ? "chronic" : "active",
      };
    }),
    medications: rows("medications", (row, index): ClinicalMedication => {
      const categoryValue = firstString(row, "category");
      const statusValue = firstString(row, "status");
      const legacyStrength = [firstString(row, "dose"), firstString(row, "doseUnit")]
        .filter(Boolean)
        .join(" ");
      return {
        id: firstString(row, "id") || `lead-medication-${index + 1}`,
        provider_id: nullableString(row, "provider_id", "providerId"),
        provider_name: nullableString(row, "provider_name", "providerName"),
        doctor_id: nullableString(row, "doctor_id", "doctorId", "prescriberId"),
        doctor_name: nullableString(row, "doctor_name", "doctorName", "prescriber"),
        doctor_title: nullableString(row, "doctor_title", "doctorTitle"),
        doctor_fachbereich: nullableString(row, "doctor_fachbereich", "doctorFachbereich"),
        category: ["dauer", "besondere", "selbst"].includes(categoryValue)
          ? categoryValue as ClinicalMedication["category"]
          : firstString(row, "medicationType") === "permanent" ? "dauer" : "besondere",
        wirkstoff:
          nullableString(row, "wirkstoff", "activeIngredient") ??
          nullableString(row, "handelsname", "name"),
        handelsname: firstString(row, "handelsname", "name"),
        staerke: (nullableString(row, "staerke") ?? legacyStrength) || null,
        form: nullableString(row, "form"),
        einnahmeform: nullableString(row, "einnahmeform", "route"),
        dose_morgens: nullableString(row, "dose_morgens", "doseMorning"),
        dose_mittags: nullableString(row, "dose_mittags", "doseNoon"),
        dose_abends: nullableString(row, "dose_abends", "doseEvening"),
        dose_nachts: nullableString(row, "dose_nachts", "doseNight"),
        einheit: nullableString(row, "einheit", "unit"),
        hinweis: nullableString(row, "hinweis", "schedule", "note"),
        grund: nullableString(row, "grund", "reason"),
        verordnet_am: nullableString(row, "verordnet_am", "prescribedOn"),
        einnahme_von: nullableString(row, "einnahme_von", "since"),
        einnahme_bis: nullableString(row, "einnahme_bis", "expiryDate"),
        status: ["aktiv", "pausiert", "abgesetzt", "geplant"].includes(statusValue)
          ? statusValue as ClinicalMedication["status"]
          : "aktiv",
        apothekenpflichtig: firstBoolean(row, "apothekenpflichtig", "pharmacyOnly"),
        rezeptpflichtig: firstBoolean(row, "rezeptpflichtig", "prescriptionOnly"),
        btm: firstBoolean(row, "btm"),
        aut_idem_sperre: firstBoolean(row, "aut_idem_sperre", "autIdemBlocked"),
        abgabebeschraenkung: firstBoolean(row, "abgabebeschraenkung", "dispensingRestricted"),
        sonstige_vermerke: nullableString(row, "sonstige_vermerke", "otherNotes"),
        on_hold: firstBoolean(row, "on_hold", "onHold"),
        hold_from: nullableString(row, "hold_from", "holdFrom"),
        hold_until: nullableString(row, "hold_until", "holdUntil"),
        hold_note: nullableString(row, "hold_note", "holdNote"),
      };
    }),
    allergies: rows("allergies", (row, index): ClinicalWarning => ({
      id: firstString(row, "id") || `lead-allergy-${index + 1}`,
      kind: "allergie",
      label: firstString(row, "label"),
      reaction: nullableString(row, "reaction"),
      severity: nullableString(row, "severity"),
      note: nullableString(row, "note"),
    })),
    caves: rows("caves", (row, index): ClinicalWarning => ({
      id: firstString(row, "id") || `lead-cave-${index + 1}`,
      kind: "cave",
      label: firstString(row, "label"),
      reaction: null,
      severity: null,
      note: nullableString(row, "note"),
    })),
  };
}

const CLINICAL_UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

function clinicalText(value: string | null | undefined) {
  return value?.trim().toLowerCase().replace(/\s+/g, " ") ?? "";
}

function isPersistedClinicalId(value: string | null | undefined): value is string {
  return Boolean(value && CLINICAL_UUID_PATTERN.test(value));
}

function diagnosisMergeKey(item: ClinicalDiagnosis) {
  return [
    item.kind,
    clinicalText(item.label),
    clinicalText(item.icd_code),
    clinicalText(item.ops_code),
    item.diagnosed_on ?? "",
  ].join("|");
}

function medicationMergeKey(item: ClinicalMedication) {
  return [
    item.category,
    clinicalText(item.wirkstoff),
    clinicalText(item.handelsname),
    clinicalText(item.staerke),
    clinicalText(item.form),
    clinicalText(item.einnahmeform),
    clinicalText(item.dose_morgens),
    clinicalText(item.dose_mittags),
    clinicalText(item.dose_abends),
    clinicalText(item.dose_nachts),
    item.einnahme_von ?? "",
  ].join("|");
}

function warningMergeKey(item: ClinicalWarning) {
  return [item.kind, clinicalText(item.label)].join("|");
}

function mergeDiagnoses(
  persisted: ClinicalDiagnosis[],
  local: ClinicalDiagnosis[],
  caseId: string,
) {
  const merged: ClinicalDiagnosis[] = persisted.map((item) => ({
    ...item,
    cid: item.cid ?? item.id ?? undefined,
    parent_cid: item.parent_cid ?? item.parent_id ?? null,
  }));
  const persistedById = new Map<string, number>();
  const persistedByKey = new Map<string, number>();
  merged.forEach((item, index) => {
    if (isPersistedClinicalId(item.id)) persistedById.set(item.id, index);
    persistedByKey.set(diagnosisMergeKey(item), index);
  });

  for (const item of local) {
    const idMatch = isPersistedClinicalId(item.id)
      ? persistedById.get(item.id)
      : undefined;
    if (idMatch !== undefined) {
      const serverItem = merged[idMatch]!;
      merged[idMatch] = {
        ...serverItem,
        ...item,
        id: serverItem.id,
        case_id: serverItem.case_id ?? null,
      };
      continue;
    }
    if (persistedByKey.has(diagnosisMergeKey(item))) continue;
    const next = {
      ...item,
      id: null,
      case_id: caseId,
    };
    merged.push(next);
    persistedByKey.set(diagnosisMergeKey(next), merged.length - 1);
  }
  return merged;
}

function mergeMedications(
  persisted: ClinicalMedication[],
  local: ClinicalMedication[],
) {
  const merged = persisted.map((item) => ({ ...item }));
  const persistedById = new Map<string, number>();
  const persistedByKey = new Set<string>();
  merged.forEach((item, index) => {
    if (isPersistedClinicalId(item.id)) persistedById.set(item.id, index);
    persistedByKey.add(medicationMergeKey(item));
  });

  for (const item of local) {
    const idMatch = isPersistedClinicalId(item.id)
      ? persistedById.get(item.id)
      : undefined;
    if (idMatch !== undefined) {
      const serverItem = merged[idMatch]!;
      merged[idMatch] = { ...serverItem, ...item, id: serverItem.id };
      continue;
    }
    const key = medicationMergeKey(item);
    if (persistedByKey.has(key)) continue;
    const newItem: ClinicalMedication = { ...item };
    delete newItem.id;
    merged.push(newItem);
    persistedByKey.add(key);
  }
  return merged;
}

function mergeWarnings(
  persisted: ClinicalWarning[],
  local: ClinicalWarning[],
) {
  const merged = persisted.map((item) => ({ ...item }));
  const persistedById = new Map<string, number>();
  const persistedByKey = new Set<string>();
  merged.forEach((item, index) => {
    if (isPersistedClinicalId(item.id)) persistedById.set(item.id, index);
    persistedByKey.add(warningMergeKey(item));
  });

  for (const item of local) {
    const idMatch = isPersistedClinicalId(item.id)
      ? persistedById.get(item.id)
      : undefined;
    if (idMatch !== undefined) {
      const serverItem = merged[idMatch]!;
      merged[idMatch] = { ...serverItem, ...item, id: serverItem.id };
      continue;
    }
    const key = warningMergeKey(item);
    if (persistedByKey.has(key)) continue;
    const newItem: ClinicalWarning = { ...item };
    delete newItem.id;
    merged.push(newItem);
    persistedByKey.add(key);
  }
  return merged;
}

const NARRATIVE_FIELDS = [
  "anamnese_aktuelle",
  "anamnese_vorgeschichte",
  "anamnese_vegetative",
  "anamnese_sozial",
  "anamnese_familie",
  "beurteilung",
] as const;

function mergeNarrative(
  persisted: ClinicalNarrative | null,
  local: ClinicalNarrative | null,
  caseId: string,
) {
  if (!persisted) {
    return local ? {
      ...local,
      id: null,
      case_id: local.case_id ?? caseId,
    } : null;
  }
  if (!local) return persisted;
  if (isPersistedClinicalId(local.id) && local.id === persisted.id) {
    return {
      ...persisted,
      ...local,
      id: persisted.id,
      case_id: persisted.case_id ?? null,
    };
  }

  const hasIncomingChanges = NARRATIVE_FIELDS.some((field) => (
    clinicalText(local[field])
    && clinicalText(local[field]) !== clinicalText(persisted[field])
  ));
  if (!hasIncomingChanges) return persisted;

  return {
    ...persisted,
    ...Object.fromEntries(NARRATIVE_FIELDS.map((field) => [
      field,
      local[field]?.trim() ? local[field] : persisted[field],
    ])),
    id: null,
    case_id: caseId,
    anamnese_at: local.anamnese_at ?? new Date().toISOString(),
    is_active: true,
    created_at: null,
    updated_at: null,
  } as ClinicalNarrative;
}

/**
 * The wizard's rows without those the record changed or removed since the wizard read it: the
 * record's version stands for them, the wizard's own edits of untouched rows go through
 * (QA 2026-10-30: «Завершить приём» brought back a deleted allergy and an old diagnosis code).
 */
export function withoutOutdatedRows<T extends { id?: string | null }>(
  local: T[],
  readByWizard: readonly { id?: string | null }[],
  latest: readonly { id?: string | null }[],
): T[] {
  const byId = (rows: readonly { id?: string | null }[]) => new Map(
    rows.flatMap((row) => (row.id ? [[row.id, JSON.stringify(row)] as const] : [])),
  );
  const before = byId(readByWizard);
  const now = byId(latest);
  return local.filter((item) => !item.id || !before.has(item.id) || now.get(item.id) === before.get(item.id));
}

function withoutOutdatedClinicalRows(draft: Draft, readByWizard: PatientClinicalProfile, latest: PatientClinicalProfile): Draft {
  return {
    ...draft,
    diagnoses: withoutOutdatedRows(draft.diagnoses, readByWizard.diagnoses, latest.diagnoses),
    medications: withoutOutdatedRows(draft.medications, readByWizard.medications, latest.medications),
    allergies: withoutOutdatedRows(draft.allergies, readByWizard.allergien, latest.allergien),
    caves: withoutOutdatedRows(draft.caves, readByWizard.cave, latest.cave),
  };
}

function mergePatientClinicalDraft(
  draft: Draft,
  persisted: PatientClinicalProfile,
  caseId: string,
): Draft {
  const narrative = mergeNarrative(persisted.narrative, draft.narrative, caseId);
  return {
    ...draft,
    anamnese: narrative?.anamnese_aktuelle ?? draft.anamnese,
    narrative,
    diagnoses: mergeDiagnoses(persisted.diagnoses, draft.diagnoses, caseId),
    medications: mergeMedications(persisted.medications, draft.medications),
    allergies: mergeWarnings(persisted.allergien, draft.allergies),
    caves: mergeWarnings(persisted.cave, draft.caves),
  };
}

type LeadClinicalDraftSection =
  | "narrative"
  | "diagnoses"
  | "medications"
  | "allergies"
  | "caves";

const LEAD_CLINICAL_DRAFT_SECTIONS: readonly LeadClinicalDraftSection[] = [
  "narrative",
  "diagnoses",
  "medications",
  "allergies",
  "caves",
];

function applyPersistedClinicalSection(
  draft: Draft,
  persisted: PatientClinicalProfile,
  section: LeadClinicalDraftSection,
): Draft {
  switch (section) {
    case "narrative":
      return {
        ...draft,
        anamnese: persisted.narrative?.anamnese_aktuelle ?? "",
        narrative: persisted.narrative,
      };
    case "diagnoses":
      return { ...draft, diagnoses: persisted.diagnoses };
    case "medications":
      return { ...draft, medications: persisted.medications };
    case "allergies":
      return { ...draft, allergies: persisted.allergien };
    case "caves":
      return { ...draft, caves: persisted.cave };
  }
}

function applyPersistedClinicalProfile(
  draft: Draft,
  persisted: PatientClinicalProfile,
): Draft {
  return LEAD_CLINICAL_DRAFT_SECTIONS.reduce(
    (current, section) => applyPersistedClinicalSection(current, persisted, section),
    draft,
  );
}

function draftFromLead(lead: LeadDetail): Draft {
  const clinical = clinicalRowsFromLead(lead);
  return {
    firstName: lead.first_name ?? "",
    middleName: lead.middle_name ?? "",
    lastName: lead.last_name ?? "",
    suffix: lead.suffix ?? "",
    birthDate: lead.date_of_birth ?? "",
    legalSex: lead.legal_sex ?? "",
    email: lead.email ?? "",
    phone: lead.phone ?? "",
    addressSupplement: lead.address_supplement ?? "",
    street: lead.street_address ?? "",
    city: lead.city ?? "",
    state: lead.state ?? "",
    zip: lead.zip_code ?? "",
    // An older lead may hold a written-out name: the next save stores the code.
    country: countryCodeFromStoredValue(lead.country),
    citizenships: lead.citizenships?.length
      ? normalizeCitizenships(lead.citizenships)
      : normalizeCitizenships([countryCodeFromStoredValue(inputString(lead.wizard_state?.["registration_country"]))]),
    passportExpiry: inputString(lead.wizard_state?.["passport_expiry"]),
    amlEnhancedDueDiligence: amlEnhancedDueDiligenceFromLead(lead),
    // A Ukrainian one counts as none (owner 2026-12-09, QA T9-15).
    language: storedUkrainianLanguage(lead.primary_language)
      ? ""
      : normalizedLanguageCode(lead.primary_language) || offeredPreferredLanguage(normalizedLanguageCode(lead.locale)),
    whatsappNumber: lead.whatsapp_number ?? "",
    hasInsurance: insuranceAnswerFromStored({
      hasInsurance: lead.has_insurance,
      insuranceType: lead.insurance_type,
      insuranceProvider: lead.insurance_provider,
      insuranceNumber: lead.insurance_number,
    }),
    insuranceCoversGermany: lead.insurance_covers_germany ?? "",
    insuranceType: lead.insurance_type ?? "",
    // A self payer has no insurer or policy (the «Нет, самооплата» choice clears them too).
    insuranceProvider: lead.insurance_type === "self_pay" ? "" : lead.insurance_provider ?? "",
    insuranceNumber: lead.insurance_type === "self_pay" ? "" : lead.insurance_number ?? "",
    trustedContacts: trustedContactsFromLead(lead),
    concern: lead.primary_concern_text ?? "",
    anamnese: clinical.narrative?.anamnese_aktuelle ?? lead.additional_concerns ?? "",
    narrative: clinical.narrative,
    diagnoses: clinical.diagnoses,
    medications: clinical.medications,
    allergies: clinical.allergies,
    caves: clinical.caves,
    serviceNeeds: normalizeLeadServiceSelection([
      ...(lead.services ?? []),
      ...(lead.needs_interpreter ? ["interpreter_support"] : []),
    ]),
    serviceComments: serviceCommentsFromLead(lead),
    discoverySource: inputString(lead.wizard_state?.["discovery_source"]) || questionnaireText(lead, "discoverySource", "howDidYouHearAboutUs", "referralSource"),
    discoverySourceOther: inputString(lead.wizard_state?.["discovery_source_other"]),
    // The column is authoritative: it is nulled when the referrer patient is deleted,
    // while the wizard_state mirror would keep a stale ID that blocks every autosave.
    referrerPatientId: lead.referrer_patient_id ?? "",
    referrerPatientLabel: lead.referrer_patient_id
      ? lead.referrer_patient_name
        ? [lead.referrer_patient_pid, lead.referrer_patient_name].filter(Boolean).join(" · ")
        : inputString(lead.wizard_state?.["referrer_patient_label"])
      : "",
    referrer: inputString(lead.wizard_state?.["referrer"]),
    serviceNotes: lead.notes ?? "",
    servicesInternalNote: lead.services_internal_note ?? "",
    specialties: lead.requested_specialties ?? [],
    selectedSpecializationWorkTypeIds: inputStringArray(
      lead.wizard_state?.["selected_specialization_work_type_ids"]
      ?? lead.wizard_state?.["selectedSpecializationWorkTypeIds"],
    ),
    costEstimateAdditionalLanguage: costEstimateAdditionalLanguage(
      lead.wizard_state?.["cost_estimate_additional_language"]
      ?? lead.wizard_state?.["costEstimateAdditionalLanguage"],
    ),
    programDateFrom: inputString(lead.wizard_state?.["program_date_from"]),
    programDateTo: inputString(lead.wizard_state?.["program_date_to"]),
    frameworkContractId: inputString(lead.wizard_state?.["framework_contract_id"]),
    contractValidFrom: inputString(lead.wizard_state?.["contract_valid_from"]) || appDateKey(),
    costThreshold: inputString(lead.wizard_state?.["cost_threshold"]),
    privacyConsent: lead.consent_privacy_practices,
    healthcareConsent: lead.consent_healthcare,
  };
}

function blankDraft(): Draft {
  return {
    firstName: "",
    middleName: "",
    lastName: "",
    suffix: "",
    birthDate: "",
    legalSex: "",
    email: "",
    phone: "",
    addressSupplement: "",
    street: "",
    city: "",
    state: "",
    zip: "",
    country: "",
    citizenships: [],
    passportExpiry: "",
    amlEnhancedDueDiligence: blankAmlEnhancedDueDiligence(),
    language: "",
    whatsappNumber: "",
    hasInsurance: "",
    insuranceCoversGermany: "",
    insuranceType: "",
    insuranceProvider: "",
    insuranceNumber: "",
    trustedContacts: [],
    concern: "",
    anamnese: "",
    narrative: null,
    diagnoses: [],
    medications: [],
    allergies: [],
    caves: [],
    serviceNeeds: [],
    serviceComments: {},
    discoverySource: "",
    discoverySourceOther: "",
    referrerPatientId: "",
    referrerPatientLabel: "",
    referrer: "",
    serviceNotes: "",
    servicesInternalNote: "",
    specialties: [],
    selectedSpecializationWorkTypeIds: [],
    costEstimateAdditionalLanguage: "",
    programDateFrom: "",
    programDateTo: "",
    frameworkContractId: "",
    contractValidFrom: appDateKey(),
    costThreshold: "",
    privacyConsent: false,
    healthcareConsent: false,
  };
}

function patientLegalSex(value: string | null | undefined) {
  const normalized = value?.trim().toLowerCase();
  if (["male", "m", "mann", "männlich", "м", "мужской"].includes(normalized ?? "")) {
    return "male";
  }
  if (["female", "f", "frau", "weiblich", "ж", "женский"].includes(normalized ?? "")) {
    return "female";
  }
  if (["diverse", "divers", "other", "другое"].includes(normalized ?? "")) {
    return "diverse";
  }
  return "";
}

export function draftFromExistingPatient(patient: PatientDetail): Draft {
  const draft = blankDraft();
  const insuranceProvider = patient.insurance_provider?.trim() ?? "";
  const insuranceNumber = patient.insurance_number?.trim() ?? "";
  const insuranceType = patient.insurance_type?.trim() ?? "";

  return {
    ...draft,
    firstName: patient.first_name?.trim() ?? "",
    lastName: patient.last_name?.trim() ?? "",
    birthDate: patient.birth_date?.trim() ?? "",
    legalSex: patientLegalSex(patient.gender),
    email: patient.email?.trim() ?? "",
    phone: patient.phone_primary?.trim() ?? "",
    addressSupplement: patient.address_supplement?.trim() ?? "",
    street: patient.address_street?.trim() ?? "",
    city: patient.address_city?.trim() ?? "",
    zip: patient.address_zip?.trim() ?? "",
    // The patient file writes the country out ("Ukraine"); the lead keeps the
    // ISO code, as the server's repeat intake stores it, so the first save
    // does not overwrite "UA" with the name.
    country: countryCodeForDisplay(patient.address_country) || countryCodeForDisplay(patient.residence_country),
    citizenships: patient.citizenships?.length
      ? normalizeCitizenships(patient.citizenships)
      : normalizeCitizenships([nationalityCountryCode(patient.nationality)]),
    // Not taken from the patient card any more: staff enter "valid until"
    // with the document data from the scan (2026-10-24).
    passportExpiry: "",
    language: offeredPreferredLanguage(normalizedLanguageCode(patient.languages?.[0])),
    hasInsurance: insuranceAnswerFromStored({
      hasInsurance: null,
      insuranceType,
      insuranceProvider,
      insuranceNumber,
    }),
    // The patient file keeps the coverage only in the intake of the first
    // request; a repeat request showed "Не указано" (live QA 2026-10-24).
    insuranceCoversGermany: patientInsuranceCoversGermany(patient.intake_profile),
    // Consents are never taken over from the card (owner rule 2026-10-25):
    // the box starts unticked and nothing is stored until staff tick it for
    // this request (QA 2026-11-11 L3).
    privacyConsent: false,
    insuranceType,
    insuranceProvider: insuranceType === "self_pay" ? "" : insuranceProvider,
    insuranceNumber: insuranceType === "self_pay" ? "" : insuranceNumber,
  };
}

function intakeTypeLabel(lead: LeadDetail, tx: Tx) {
  switch (leadIntakeTypeFromLead(lead)) {
    case "questionnaire":
      return tx("Опросник", "Fragebogen");
    case "form":
      return tx("Форма", "Formular");
    default:
      return tx("Внутреннее обращение", "Interne Anfrage");
  }
}

function intakeTypeTone(lead: LeadDetail) {
  switch (leadIntakeTypeFromLead(lead)) {
    case "questionnaire":
      return "brand" as const;
    case "form":
      return "warning" as const;
    default:
      return "info" as const;
  }
}

function intakeFlowLabel(value: string | null | undefined, tx: Tx) {
  const normalized = value?.trim().toLowerCase().replace(/[\s-]+/g, "_");
  const labels: Record<string, [string, string]> = {
    medical: ["Медицинский", "Medizinisch"],
    contact: ["Контактная форма", "Kontaktformular"],
    standard: ["Стандартный", "Standard"],
    website_wizard: ["Опросник на сайте", "Website-Fragebogen"],
    repeat_patient: ["Повторное обращение", "Erneute Anfrage"],
  };
  const label = normalized ? labels[normalized] : null;
  return label ? tx(label[0], label[1]) : value || tx("Не указано", "Nicht angegeben");
}

function yesNoValue(value: boolean | null, tx: Tx) {
  if (value == null) return tx("Не указано", "Nicht angegeben");
  return value ? tx("Да", "Ja") : tx("Нет", "Nein");
}

function phoneTypeLabel(value: string | null | undefined, tx: Tx) {
  const labels: Record<string, [string, string]> = {
    mobile: ["Мобильный", "Mobil"],
    home: ["Домашний", "Privat"],
    private: ["Личный", "Privat"],
    work: ["Рабочий", "Geschäftlich"],
    other: ["Другой", "Sonstige"],
  };
  const normalized = value?.trim().toLowerCase();
  const label = normalized ? labels[normalized] : null;
  return label ? tx(label[0], label[1]) : value || tx("Не указано", "Nicht angegeben");
}

function serviceNeedLabel(value: string, tx: Tx) {
  const normalized = value.trim().toLowerCase().replace(/[\s-]+/g, "_");
  const labels: Record<string, [string, string]> = {
    medical: ["Медицинское сопровождение", "Medizinische Betreuung"],
    medical_support: ["Медицинское сопровождение", "Medizinische Betreuung"],
    treatment: ["Организация лечения", "Behandlungsorganisation"],
    driver: ["Водитель", "Fahrer"],
    chauffeur: ["Водитель", "Fahrer"],
    transfer: ["Трансфер", "Transfer"],
    airport_transfer: ["Трансфер из аэропорта", "Flughafentransfer"],
    concierge: ["Консьерж", "Concierge"],
    concierge_support: ["Консьерж", "Concierge"],
    interpreter: ["Переводчик", "Dolmetscher"],
  };
  const label = labels[normalized];
  return label ? tx(label[0], label[1]) : value;
}

function newLine(index = 1): ServiceLine {
  return {
    id: "line-" + Date.now().toString(36) + "-" + index,
    agencyServiceId: null,
    agencyServicePriceVersionId: null,
    clientReference: null,
    managedByWizard: true,
    isCostPassthrough: false,
    description: "",
    catalogDescription: "",
    catalogUnitLabel: "",
    currency: "EUR",
    quantity: "1",
    price: "",
    vat: "19",
  };
}

export function isEstimatedOutlaysLine(line: ServiceLine) {
  return line.isCostPassthrough === true && (
    line.description.trim() === ESTIMATED_OUTLAYS_DESCRIPTION
    || line.clientReference?.endsWith(ESTIMATED_OUTLAYS_REFERENCE_SUFFIX) === true
  );
}

export function withEstimatedOutlaysLast(serviceLines: ServiceLine[]) {
  return serviceLines.toSorted((left, right) => (
    Number(isEstimatedOutlaysLine(left)) - Number(isEstimatedOutlaysLine(right))
  ));
}


type CostEstimateDocumentLanguage = "de" | "ru" | "de-ru";
type CostEstimateAdditionalLanguage = "" | "ru" | "en" | "es";

function costEstimateDocumentLanguage(
  additionalLanguage: CostEstimateAdditionalLanguage,
): CostEstimateDocumentLanguage {
  return additionalLanguage === "ru" ? "de-ru" : "de";
}

function costEstimateLanguageBlock(
  item: SpecializationWorkType,
  language: Exclude<CostEstimateAdditionalLanguage, ""> | "de",
) {
  const names = {
    de: item.name_de,
    ru: item.name_ru,
    en: item.name_en,
    es: item.name_es,
  };
  const name = names[language].trim() || item.name_de.trim() || item.code;
  const descriptions = item.descriptions
    .filter((description) => (
      description.is_active
      && description.language_code.split(/[-_]/)[0]?.toLowerCase() === language
      && description.body.trim()
    ))
    .toSorted((left, right) => left.sort_order - right.sort_order)
    .map((description) => description.body.trim());
  return descriptions.length > 0
    ? `${name}: ${descriptions.join(" ")}`
    : name;
}

function costEstimateWorkTypeDescription(
  item: SpecializationWorkType,
  additionalLanguage: CostEstimateAdditionalLanguage,
) {
  const german = costEstimateLanguageBlock(item, "de");
  return additionalLanguage
    ? `${german} / ${costEstimateLanguageBlock(item, additionalLanguage)}`
    : german;
}

// A catalog price is the price of the whole service. Its duration is
// informational: an operation of 15 hours is not 15 times its price.
function costEstimateWorkTypeRange(item: SpecializationWorkType) {
  return `${formatMoneyValue(item.min_price_eur, "de")} - ${formatMoneyValue(item.max_price_eur, "de")} €`;
}

function costEstimateServiceLines(
  workTypes: SpecializationWorkType[],
  additionalLanguage: CostEstimateAdditionalLanguage,
) {
  return workTypes.map((item) => ({
    description: costEstimateWorkTypeDescription(item, additionalLanguage),
    quantity: `${Math.max(1, item.duration_hours)} Std.`,
    fee: costEstimateWorkTypeRange(item),
    line_total: costEstimateWorkTypeRange(item),
  }));
}

function costEstimateTotalRange(
  workTypes: SpecializationWorkType[],
) {
  const total = workTypes.reduce(
    (result, item) => ({
      minimum: result.minimum + item.min_price_eur,
      maximum: result.maximum + item.max_price_eur,
    }),
    { minimum: 0, maximum: 0 },
  );
  return `${formatMoneyValue(total.minimum, "de")} - ${formatMoneyValue(total.maximum, "de")} €`;
}


function validLine(line: ServiceLine): boolean {
  // An outlays line opened and left empty is no position: it printed «Voraussichtliche
  // Auslagen 0,00 €» in the order terms (QA 2026-10-31).
  if (isEstimatedOutlaysLine(line) && money(line.price) <= 0) return false;
  return line.description.trim().length > 0 && money(line.quantity) > 0 && money(line.price) >= 0 && money(line.vat) >= 0 && money(line.vat) <= 100;
}

/** Order totals rounded per line, half away from zero, exactly like the server quote. */
export function calculateServiceLineEstimate(serviceLines: ServiceLine[]) {
  let net = 0;
  let vat = 0;
  let gross = 0;
  // «1.500» is no amount yet: it is refused at the save and never counts as 1,50 (QA 2026-10-31).
  serviceLines.filter((line) => validLine(line) && validMoneyInput(String(line.price ?? ""))).forEach((line) => {
    const amounts = moneyLineAmounts(
      money(line.quantity),
      money(line.price),
      line.isCostPassthrough ? 0 : money(line.vat),
      serviceLineDiscount(line),
    );
    net += amounts.net;
    vat += amounts.vat;
    gross += amounts.gross;
  });
  return {
    net: roundCents(net),
    vat: roundCents(vat),
    gross: roundCents(gross),
  };
}

function specializationValue(item: SpecializationItem) {
  return item.code || item.name_en;
}

function quoteLineSignature(
  description: string,
  quantity: unknown,
  unitPrice: unknown,
  vatRate: unknown,
  isCostPassthrough: unknown,
  discountPercent: unknown = 0,
) {
  return JSON.stringify([
    description.trim(),
    money(quantity).toFixed(4),
    money(unitPrice).toFixed(4),
    money(vatRate).toFixed(4),
    isCostPassthrough === true,
    money(discountPercent).toFixed(2),
  ]);
}

function quoteMatchesServiceLines(quote: QuoteItem, lines: ServiceLine[]) {
  if (!Array.isArray(quote.line_items)) return false;
  const currentLines = lines
    .filter(validLine)
    .map((line) => quoteLineSignature(
      line.description,
      line.quantity,
      line.price,
      line.vat,
      line.isCostPassthrough,
      serviceLineDiscount(line),
    ))
    .sort();
  const quotedLines = quote.line_items
    .map((line) => quoteLineSignature(
      line.description,
      line.quantity,
      line.unit_price,
      line.vat_rate,
      line.is_cost_passthrough,
      (line as { discount_percent?: unknown }).discount_percent ?? 0,
    ))
    .sort();
  return currentLines.length === quotedLines.length
    && currentLines.every((line, index) => line === quotedLines[index]);
}

export function quoteMatchesCurrentServices(
  quote: QuoteItem,
  lines: ServiceLine[],
  totalGross: number,
) {
  return sameCents(money(quote.total_gross), totalGross)
    && quoteMatchesServiceLines(quote, lines);
}

export function mergeCommercialQuoteReadiness(
  clientReady: boolean,
  serverQuoteAccepted: boolean | undefined,
  _serverPrepaymentReady: boolean | undefined,
) {
  // Payment readiness is informative and never gates commercial progress.
  void _serverPrepaymentReady;
  return clientReady && serverQuoteAccepted !== false;
}

/** The refusal of an amount with a thousands separator, the same for every amount field. */
function unreadableAmountText(value: string, tx: Tx) {
  return tx(
    `Сумма «${value}» указана неверно: введите её без разделителя тысяч, например 1234,56`,
    `Der Betrag „${value}“ ist ungültig: ohne Tausendertrennzeichen eingeben, z. B. 1234,56`,
  );
}

/** The `datetime-local` value of a deadline, in Berlin time. */
function localDeadline(value: string | null | undefined) {
  return isoToBerlinLocalInput(value);
}

/** Whether the wizard's positions are not the ones the order holds; no order positions known: no. */
export function orderLinesDifferFromOrder(lines: ServiceLine[], orderLeistungen: Leistung[] | undefined) {
  if (orderLeistungen === undefined) return false;
  const signature = (line: ServiceLine) => quoteLineSignature(
    line.description,
    line.quantity,
    line.price,
    line.isCostPassthrough ? 0 : line.vat,
    line.isCostPassthrough,
    serviceLineDiscount(line),
  );
  const stored = orderLeistungen.map(lineFromOrderLeistung).filter(validLine).map(signature).sort();
  const current = lines.filter(validLine).map(signature).sort();
  return stored.length !== current.length || stored.some((line, index) => line !== current[index]);
}

function lineFromOrderLeistung(item: Leistung): ServiceLine {
  return {
    id: item.id,
    agencyServiceId: item.agency_service_id ?? null,
    agencyServicePriceVersionId: item.agency_service_price_version_id ?? null,
    clientReference: item.client_reference ?? null,
    managedByWizard: item.client_reference?.startsWith("lead-wizard:") ?? false,
    isCostPassthrough: item.is_cost_passthrough === true,
    description: item.description,
    catalogDescriptionItems: serviceDescriptionItems(
      item.agency_service_description_items_snapshot,
      item.agency_service_description_snapshot ?? item.agency_service_description,
    ),
    catalogDescription:
      item.agency_service_description_snapshot
      ?? item.agency_service_description
      ?? "",
    catalogUnitLabel:
      item.agency_service_unit_label_snapshot
      ?? item.agency_service_unit_label
      ?? "",
    currency: item.currency_snapshot ?? item.currency ?? "EUR",
    quantity: String(item.quantity ?? "1"),
    price: String(item.unit_price_snapshot ?? item.unit_price ?? ""),
    discount: money(item.discount_percent) > 0 ? String(money(item.discount_percent)) : "",
    taxProfileId: item.tax_profile_id ?? null,
    taxProfileName: item.tax_profile_name ?? null,
    vat: String(
      item.is_cost_passthrough
        ? 0
        : item.vat_rate_snapshot ?? item.vat_rate ?? "19",
    ),
  };
}

export function preferPersistedCommercialLines(
  storedLines: ServiceLine[],
  orderLeistungen: Leistung[] | undefined,
  draftSavedAt: string | null = null,
  orderUpdatedAt: string | null = null,
) {
  // An empty order wins over stale draft lines, but not over lines the wizard
  // saved after the order last changed (DEV check 2026-10-11: a service picked
  // before "Сохранить договор и заказ" vanished when the wizard was reopened).
  const draftIsNewer = orderLeistungen !== undefined
    && orderLeistungen.length === 0
    && storedLines.length > 0
    && draftSavedAt !== null
    && orderUpdatedAt !== null
    && Date.parse(draftSavedAt) > Date.parse(orderUpdatedAt);
  return withEstimatedOutlaysLast(orderLeistungen !== undefined && !draftIsNewer
    ? orderLeistungen.map(lineFromOrderLeistung)
    : storedLines);
}

function wizardDocumentKind(item: DocumentItem): WizardDocumentKind | null {
  // A proof of the origin of assets belongs to the due-diligence form, whatever its file is called.
  if (item.art === AML_ASSET_ORIGIN_EVIDENCE_ART) return null;
  // What was uploaded for another person — in the lead cabinet for a person
  // who acts for the lead (a parent's passport, a proof of authority), on the
  // payer link by the payer (the payer's passport, the proof of funds) — is
  // never the lead's own identity document, although its category and name
  // say "identity".
  if (isOtherPersonUploadArt(item.art)) return null;
  const templateId = item.generated_template_id?.trim().toLowerCase();
  if (templateId === "privacy_information") return "privacy_information";
  if (templateId === "enhanced_due_diligence") return "enhanced_due_diligence";
  if (templateId === GWG_IDENTIFICATION_TEMPLATE) return "gwg_identification";
  if (templateId === LEAD_SELF_DISCLOSURE_TEMPLATE) return "lead_self_disclosure";

  const complianceKind = item.compliance_kind?.trim().toLowerCase();
  if (complianceKind === "identity" || complianceKind === "confidentiality_release") {
    return complianceKind;
  }
  if (complianceKind === "dsgvo") return "privacy_consents";

  if (templateId === "confidentiality_release") return "confidentiality_release";
  if (
    templateId === "privacy_consents"
    || templateId === "consent_data_release_child"
    || templateId === "consent_data_release_single"
  ) {
    return "privacy_consents";
  }

  // Guessing by the file name is for staff scans of the forms only.
  if (isMedicalUpload(item)) return null;
  const classification = [item.art, item.category, item.auto_name, item.original_filename]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  if (classification.includes("identity") || classification.includes("passport") || classification.includes("ausweis")) {
    return "identity";
  }
  if (classification.includes("schweigepflicht")) {
    return "confidentiality_release";
  }
  if (classification.includes("dsgvo") || classification.includes("datenschutz") || classification.includes("einwilligung")) {
    return "privacy_consents";
  }
  return null;
}

function wizardDocumentFilename(document: DocumentItem) {
  const filename = document.original_filename || document.auto_name || "document";
  const mimeType = document.mime_type?.split(";", 1)[0]?.trim().toLowerCase();
  if (mimeType !== "application/pdf" || /\.pdf$/i.test(filename)) return filename;
  const filenameWithoutExtension = filename.replace(/\.[a-z0-9]{1,10}$/i, "");
  return `${filenameWithoutExtension || "document"}.pdf`;
}

function wizardDocumentComplianceKind(document: DocumentItem): DocumentComplianceKind | null {
  if (document.generated_template_id === "framework_contract") return "framework_contract";
  // The payer's Kostenübernahmeerklärung is confirmed (paper scan) like every other signed document (QA 2026-10-25).
  if (document.generated_template_id === "cost_coverage_declaration") return "cost_coverage_declaration";
  const kind = wizardDocumentKind(document);
  if (kind === "privacy_consents") return "dsgvo";
  // An internal GwG record or the lead's patient form touches no compliance flag of the lead.
  if (kind === "gwg_identification" || kind === "lead_self_disclosure") return "other";
  return kind === "privacy_information" ? null : kind;
}

function wizardDocumentPreviewKind(document: DocumentItem): "image" | "pdf" | null {
  const mimeType = document.mime_type?.trim().toLowerCase() ?? "";
  const filename = wizardDocumentFilename(document).toLowerCase();
  if (mimeType.startsWith("image/") || /\.(?:avif|bmp|gif|jpe?g|png|webp)$/.test(filename)) {
    return "image";
  }
  if (mimeType === "application/pdf" || filename.endsWith(".pdf")) return "pdf";
  return null;
}

/** The lead has its patient: the wizard shows its data and changes nothing (QA 2026-10-25). */
function isConvertedLead(lead: Pick<LeadDetail, "converted_patient_id" | "qualification_status"> | null | undefined): boolean {
  return Boolean(lead && (lead.converted_patient_id || lead.qualification_status === "converted"));
}

const COMMERCIAL_DOCUMENT_TEMPLATE_IDS: ReadonlySet<string> = new Set<CommercialDocumentKind>([
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "cost_estimate",
]);

/**
 * The documents a converted lead shows: conversion moves them to the patient
 * (`lead_id` cleared), so its own list misses the set it produced. The
 * generated documents of the set its order holds are added (release QA
 * 2026-11-30: «Смета к заказу (KV) — Не создана» on a finished request whose
 * KV was signed).
 */
export function withConvertedOrderDocuments(own: DocumentItem[], orderDocuments: DocumentItem[]): DocumentItem[] {
  const seen = new Set(own.map((item) => item.id));
  const moved = orderDocuments.filter((item) => {
    if (seen.has(item.id) || !item.generated_template_id) return false;
    seen.add(item.id);
    return COMMERCIAL_DOCUMENT_TEMPLATE_IDS.has(item.generated_template_id) || wizardDocumentKind(item) !== null;
  });
  return moved.length > 0 ? [...own, ...moved] : own;
}

async function addConvertedLeadOrderDocuments(
  leadId: string,
  own: DocumentItem[],
  knownOrders?: readonly { id: string }[] | null,
): Promise<DocumentItem[]> {
  const orders = knownOrders ?? await fetchOrders("/orders?lead_id=" + encodeURIComponent(leadId)).catch(() => []);
  const orderDocuments = await Promise.all(orders.map((order) => fetchDocuments(
    "/documents?order_id=" + encodeURIComponent(order.id) + "&include_archived_versions=true",
  ).catch(() => [])));
  return withConvertedOrderDocuments(own, orderDocuments.flat());
}

/** Whether the optional service step holds anything: a program period, a requested service, a note. */
function serviceStepHasContent(
  draft: Pick<Draft, "programDateFrom" | "programDateTo" | "serviceNeeds" | "serviceComments" | "serviceNotes">,
): boolean {
  return Boolean(
    draft.programDateFrom
    || draft.programDateTo
    || draft.serviceNeeds.length > 0
    || draft.serviceNotes.trim()
    || Object.values(draft.serviceComments).some((comment) => comment.trim()),
  );
}

/** Saves a downloaded file under its name (a refused questionnaire upload). */
function saveBlobAs(blob: Blob, fileName: string) {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

/**
 * 409 of a paper signature: the order document or the estimate is older than
 * the order (`order_document_outdated`, `estimate_document_outdated`), in
 * words; `null` for other errors.
 */
function outdatedDocumentSignErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.error ?? error.body?.code ?? error.code;
  if (code === "order_document_outdated") {
    return tx(
      "Документ заказа устарел: заказ изменился после его создания. Создайте новую версию документа заказа и подпишите её.",
      "Der Einzelauftrag ist veraltet: Der Auftrag wurde nach seiner Erstellung geändert. Erstellen Sie eine neue Version des Einzelauftrags und lassen Sie diese unterschreiben.",
    );
  }
  if (code === "estimate_document_outdated") {
    return tx(
      "Смета устарела: заказ изменился после её создания. Пересчитайте смету, создайте новую версию документа и подпишите её.",
      "Der Kostenvoranschlag ist veraltet: Der Auftrag wurde nach seiner Erstellung geändert. Berechnen Sie ihn neu, erstellen Sie eine neue Version und lassen Sie diese unterschreiben.",
    );
  }
  if (code === "framework_document_outdated") {
    return tx(
      "Рамочный договор устарел: заказчик изменился после его создания. Создайте новую версию договора и подпишите её.",
      "Der Rahmenvertrag ist veraltet: Der Auftraggeber wurde nach seiner Erstellung geändert. Erstellen Sie eine neue Version und lassen Sie diese unterschreiben.",
    );
  }
  return null;
}

/** The id of a commercial document's error block (scrolled into view after a refused action). */
function commercialDocumentErrorId(templateId: string): string {
  return `lead-commercial-document-error-${templateId}`;
}

/**
 * Confirming the framework contract's signature makes the contract signed,
 * which GMED countersigns only after the client signed the order (409
 * `payer_gate_blocked`, reason `client_order_signature_missing`): the next
 * step in words. Other refusals keep their own text (`null`).
 */
function frameworkContractSignErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError) || error.body?.error !== "payer_gate_blocked") return null;
  const reasons = Array.isArray(error.body.reasons) ? error.body.reasons : [];
  if (reasons.length !== 1 || reasons[0] !== "client_order_signature_missing") return null;
  return tx(
    "Подпись рамочного договора подтверждается после подписи заказа: сначала загрузите скан подписанного документа заказа («Подписано на бумаге» в блоке «Подписи») или подпишите его электронно, затем подтвердите подпись договора.",
    "Die Unterschrift des Rahmenvertrags wird nach der Unterschrift des Auftrags bestätigt: zuerst den Scan des unterschriebenen Einzelauftrags hochladen („Auf Papier unterschrieben“ unter „Unterschriften“) oder ihn elektronisch unterschreiben lassen, dann die Vertragsunterschrift bestätigen.",
  );
}

/** Why a paper signature of a wizard document was refused, when the wizard knows better than the generic text. */
function wizardSignatureErrorText(error: unknown, tx: Tx): string | null {
  return frameworkContractSignErrorText(error, tx)
    ?? payerGateErrorText(error, tx)
    ?? riskGateErrorText(error, tx)
    ?? outdatedDocumentSignErrorText(error, tx)
    // The paying organisation's sheet is confirmed only with the scan (QA 2026-11-13 F-x7):
    // the paper dialog names its missing data as the one-click confirmation did.
    ?? gwgSheetErrorText(error, tx);
}

function errorText(error: unknown, tx: Tx): string {
  const payerGate = payerGateErrorText(error, tx) ?? riskGateErrorText(error, tx) ?? outdatedDocumentSignErrorText(error, tx);
  if (payerGate) return payerGate;
  const representation = gwgSheetErrorText(error, tx)
    ?? identificationErrorText(error, tx)
    ?? leadSelfDisclosureErrorText(error, tx)
    ?? documentVersionExistsErrorText(error, tx);
  if (representation) return representation;
  if (error instanceof Error && error.message === "Generate the current order document before confirming its signatures") {
    return tx("Сначала создайте актуальную версию документа заказа, затем подтвердите подписи", "Erstellen Sie zuerst die aktuelle Auftragsversion und bestätigen Sie anschließend die Unterschriften");
  }
  return leadErrorMessage(error, tx);
}

function readinessStepLabel(key: string, tx: Tx, repeatIntake = false) {
  return wizardStepLabel(normalizeWizardStep(key), tx, repeatIntake);
}

/** The signature was refused by the risk assessment (it waits for a decision or rejected the lead). */
function riskGateRefusal(error: unknown): boolean {
  if (!(error instanceof ApiRequestError)) return false;
  return (error.body?.error ?? error.body?.code ?? error.code) === "risk_review_required";
}

/** "Identity document is not verified" for a minor: the contracting parents or the guardian are identified, not the child. */
function minorIdentityReasonLabel(tx: Tx) {
  return tx(
    "Подтвердите документы, удостоверяющие личность родителей или опекуна",
    "Ausweisdokumente der Eltern bzw. des Vormunds bestätigen",
  );
}

function estimateDocumentOutdatedText(tx: Tx) {
  return tx("Смета к заказу устарела — создайте новую версию", "Kostenvoranschlag zum Auftrag veraltet – neue Version erstellen");
}

function readinessReasonLabel(reason: string, tx: Tx, minor = false) {
  // A minor is identified through the parents or the guardian, never the child.
  if (minor && reason === "Identity document is not verified") return minorIdentityReasonLabel(tx);
  const labels: Record<string, string> = {
    "Lead must be qualified before conversion": tx("Подтвердите данные обращения", "Angaben zum Anliegen bestätigen"),
    // Both mean the same fact: the signed DSGVO package (the generated consent
    // form, Anlage 1) is missing (owner naming 2026-10-23). The consents given in the cabinet do not replace the
    // signed form, and the optional disclosure to third parties is no part of it.
    "Compliance is not signed yet": tx("Нет подписанного пакета DSGVO (форма согласия, приложение 1)", "Unterschriebenes DSGVO-Paket fehlt (Einverständniserklärung, Anlage 1)"),
    // An open GwG sheet of the payer keeps the compliance open (owner 2026-10-30).
    "Payer GwG sheet is not signed": tx("Подпишите лист идентификации GwG плательщика", "GwG-Identifizierungsbogen des Zahlers unterschreiben"),
    "Birth date is missing": tx("Укажите дату рождения", "Geburtsdatum angeben"),
    "Legal sex is missing": tx("Укажите пол по документам", "Geschlecht laut Ausweisdokument angeben"),
    "Email or phone is required": tx("Укажите электронную почту или телефон", "E-Mail-Adresse oder Telefonnummer angeben"),
    "Privacy practices consent is missing": tx("Получите согласие на обработку запроса (в кабинете или на бумаге)", "Einwilligung zur Bearbeitung der Anfrage einholen (Kundenkabinett oder Papier)"),
    "Healthcare consent is missing": tx("Получите согласие на обработку медицинских данных", "Einwilligung zur Verarbeitung von Gesundheitsdaten einholen"),
    "Complete street, city and postal code": tx("Заполните улицу, город и почтовый индекс", "Straße, Ort und Postleitzahl vollständig angeben"),
    "Complete city and postal code": tx("Заполните город и почтовый индекс", "Ort und Postleitzahl vollständig angeben"),
    "Requested specialty is missing": tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
    "Identity document is not verified": tx("Подтвердите документ, удостоверяющий личность", "Ausweisdokument bestätigen"),
    "Signed DSGVO document is missing": tx("Нет подписанного пакета DSGVO (форма согласия, приложение 1)", "Unterschriebenes DSGVO-Paket fehlt (Einverständniserklärung, Anlage 1)"),
    "Signed confidentiality release is missing": tx("Нужно подписанное освобождение от медицинской тайны", "Unterzeichnete Schweigepflichtsentbindung erforderlich"),
    [SELF_DISCLOSURE_UNSIGNED_REASON]: tx("Анкета пациента не подписана — обязательна при первичном оформлении нового пациента", "Patientenformular nicht unterschrieben – Pflicht bei der Erstaufnahme eines neuen Patienten"),
    "Enhanced due diligence document is missing": tx("Заполните усиленную AML-проверку и создайте документ", "Verstärkte AML-Sorgfaltsprüfung ausfüllen und Dokument erstellen"),
    "Enhanced due diligence document is not signed": tx("Получите подпись на документе усиленной AML-проверки", "Unterschrift für die verstärkte AML-Sorgfaltsprüfung einholen"),
    "Risk assessment waits for a staff decision": tx("Нужно решение по оценке риска (Оплата и проверки → «Оценка риска»)", "Entscheidung zur Risikobewertung nötig (Zahlung & Prüfung → „Risikobewertung“)"),
    "Framework contract is not signed": tx("Подпишите рамочный договор", "Rahmenvertrag unterzeichnen"),
    "Framework contract was terminated; create a new contract": tx("Рамочный договор расторгнут — оформите новый договор", "Rahmenvertrag wurde gekündigt – neuen Vertrag erstellen"),
    "Framework contract document is missing": tx("Создайте документ рамочного договора", "Rahmenvertragsdokument erstellen"),
    "Onboarding order is missing": tx("Создайте заказ", "Auftrag erstellen"),
    "Order needs at least one valid service": tx("Добавьте в заказ хотя бы одну услугу", "Mindestens eine Leistung zum Auftrag hinzufügen"),
    "Order document is missing": tx("Создайте документ заказа", "Einzelauftrag erstellen"),
    "Order cost estimate document is missing": tx("Создайте смету к заказу", "Kostenvoranschlag zum Einzelauftrag erstellen"),
    "Customer order signature is missing": tx("Получите подпись клиента на заказе", "Unterschrift des Kunden für den Auftrag einholen"),
    "Agency order signature is missing": tx("Подтвердите заказ со стороны агентства", "Auftrag durch die Agentur bestätigen"),
    "Quote is not accepted": tx("Получите подпись клиента на смете (электронно или скан)", "Unterschrift des Kunden auf dem Kostenvoranschlag einholen (elektronisch oder Scan)"),
    "Cost estimate document is missing": tx("Создайте предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation erstellen"),
    "Preliminary cost calculation document is missing": tx("Создайте предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation erstellen"),
    [COST_ESTIMATE_WORK_TYPES_REASON]: tx("Выберите медицинские виды работ для предварительного расчёта", "Medizinische Leistungsarten für die vorläufige Kostenkalkulation auswählen"),
    "Required prepayment is not complete": tx("Предоплата получена не полностью", "Vorauszahlung noch nicht vollständig eingegangen"),
    "Lead is already converted": tx("Пациент уже создан", "Patient wurde bereits angelegt"),
    [CONTRACT_DETAILS_MISSING_REASON]: tx("Данные представителей для договора неполные", "Angaben der Vertreter für den Vertrag unvollständig"),
    // QA 2026-11-10: a confirmed sanctions match (E F-5) and the parent who waits for
    // «Принято к сведению» (C-F4) are named, never «Проверьте незавершённые данные».
    [SANCTIONS_CONFIRMED_REASON]: sanctionsConfirmedReasonText(tx),
    [UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON]: uncountedParentUnacknowledgedReasonText(tx),
    // QA3 A S3-10: the readiness names the field, never only «Проверьте незавершённые данные».
    "Address country is missing": tx("Укажите страну в адресе", "Land in der Anschrift angeben"),
    "Preferred language is missing": tx("Укажите предпочитаемый язык", "Bevorzugte Sprache angeben"),
    "First and last name are required": tx("Укажите имя и фамилию", "Vor- und Nachnamen angeben"),
    "Cost assumption declaration is missing": tx("Создайте заявление о принятии расходов", "Kostenübernahmeerklärung erstellen"),
    "Cost assumption declaration is not signed": tx("Получите подпись на заявлении о принятии расходов", "Unterschrift auf der Kostenübernahmeerklärung einholen"),
    "Payer declaration is missing": tx("Нет заявления плательщика", "Erklärung des Zahlers fehlt"),
    "Source of funds is missing": tx("Укажите происхождение средств", "Mittelherkunft angeben"),
    ...payerReadinessReasonLabels(tx),
  };
  // An unknown reason is shown as the server states it, so the field is named.
  return labels[reason] ?? tx(`Проверьте данные: ${reason}`, `Angaben prüfen: ${reason}`);
}

/** The optional readiness field with the missing contract keys of the representatives; `[]` on an older server. */
function contractDetailsMissingOf(readiness: unknown): string[] {
  const value = readiness && typeof readiness === "object" ? (readiness as { contract_details_missing?: unknown }).contract_details_missing : null;
  return Array.isArray(value) ? value.filter((key): key is string => typeof key === "string") : [];
}

/**
 * The reason as the lists show it: the label, and for the representatives'
 * contract data also who lacks what and where staff enter it (the person's
 * card under the identity document, or the contact's card in «Данные клиента»).
 */
function readinessReasonText(reason: string, tx: Tx, minor: boolean, readiness: unknown, estimateDocumentExists = false): string {
  // The server says «missing» for an outdated KV too (`order_cost_estimate_document_generated`):
  // «Создайте смету» stood beside the KV and its «Новая версия» (QA 2026-11-01, U-5).
  if (reason === "Order cost estimate document is missing" && estimateDocumentExists) return estimateDocumentOutdatedText(tx);
  const label = readinessReasonLabel(reason, tx, minor);
  if (reason !== CONTRACT_DETAILS_MISSING_REASON) return label;
  const missing = contractDetailsMissingOf(readiness);
  const detail = representativeMissingText(missing, tx);
  if (!detail) return label;
  const where = representativeDocumentFieldsMissing(missing)
    ? tx(
      "Вносится на шаге «Клиент» в блоке «Документы, удостоверяющие личность», в карточке этого лица.",
      "Wird im Schritt „Kunde“ im Block „Ausweisdokumente“ in der Karte dieser Person erfasst.",
    )
    : tx("Вносится в карточке представителя на шаге «Клиент».", "Wird in der Vertreterkarte im Schritt „Kunde“ erfasst.");
  return `${label}. ${detail} ${where}`;
}

function readinessReasonStep(reason: string): StepId {
  return readinessReasonWizardStep(reason);
}

export type CommercialSaveFeedback = {
  tone: "error" | "success" | "warning";
  message: string;
  /** The message follows the lead's live readiness instead of the save moment. */
  followsReadiness?: boolean;
  /** «Отмена» on the signature-reset question: gone once the estimate is signed anew or the step changes (QA F-C3). */
  signatureKept?: boolean;
};

/**
 * What the "Договор и смета" step still needs, from the lead's current
 * readiness. The hint shown after "Сохранить договор и заказ" is recomputed
 * from it, so creating or signing the contract, the order document or the
 * quote afterwards removes the finished items instead of leaving a stale list.
 */
export function commercialReadinessFeedback(
  readiness: Pick<LeadDetail["readiness"], "blocking_reasons" | "steps"> | null | undefined,
  tx: Tx,
): CommercialSaveFeedback {
  const commercialReady = readiness?.steps.some(
    (item) => item.key === "commercial" && item.ready,
  ) ?? false;
  if (commercialReady) {
    return {
      tone: "success",
      message: tx(
        "Договор и заказ сохранены и завершены",
        "Vertrag und Auftrag wurden gespeichert und abgeschlossen",
      ),
    };
  }
  const remaining = (readiness?.blocking_reasons ?? [])
    .filter((reason) => isOrderOrSigningReason(reason) || reason === COST_ESTIMATE_WORK_TYPES_REASON)
    .map((reason) => readinessReasonLabel(reason, tx));
  return {
    tone: "warning",
    message: remaining.length > 0
      ? tx("Данные сохранены. Для завершения: ", "Daten gespeichert. Zum Abschluss: ")
        + remaining.join("; ")
      : tx(
          "Данные сохранены. Этап ещё не завершён — проверьте документы, подписи и смету.",
          "Daten gespeichert. Der Schritt ist noch nicht abgeschlossen – prüfen Sie Dokumente, Unterschriften und Kostenvoranschlag.",
        ),
  };
}

/**
 * Signatures are recorded in the rows of step 4's document set (owner
 * 2026-11-30): their blockers still count on step 5, but a jump leads to the row.
 */
const SIGNATURE_ROW_REASONS: Readonly<Record<string, string>> = {
  "Framework contract is not signed": FRAMEWORK_DOCUMENT_ID,
  "Customer order signature is missing": ORDER_DOCUMENT_ID,
  "Agency order signature is missing": ORDER_DOCUMENT_ID,
};

function readinessReasonJumpStep(reason: string): StepId {
  return SIGNATURE_ROW_REASONS[reason] ? "order_docs" : readinessReasonStep(reason);
}

function readinessReasonJumpSubtab(reason: string): OrderDocsSubtab | undefined {
  return SIGNATURE_ROW_REASONS[reason] ? "docs" : readinessReasonOrderSubtab(reason);
}

function readinessReasonFieldId(reason: string, draft: Draft | null) {
  return SIGNATURE_ROW_REASONS[reason] ?? readinessReasonTargetFieldId(reason, draft, MASTER_FIELD_IDS);
}

function masterValidationIssues(errors: MasterValidationErrors, tx: Tx): ValidationIssue[] {
  const labels: Record<MasterFieldKey, string> = {
    referrerPatientId: tx("Рекомендовавший клиент", "Empfehlender Kunde"),
    guardian: tx("Родитель или законный представитель", "Elternteil oder gesetzlicher Vertreter"),
    firstName: tx("Имя", "Vorname"),
    lastName: tx("Фамилия", "Nachname"),
    middleName: tx("Отчество / второе имя", "Zweiter Vorname"),
    birthDate: tx("Дата рождения", "Geburtsdatum"),
    legalSex: tx("Пол согласно документам", "Geschlecht laut Ausweisdokument"),
    email: tx("Электронная почта", "E-Mail-Adresse"),
    phone: tx("Телефон", "Telefonnummer"),
    street: tx("Улица и дом", "Straße und Hausnummer"),
    city: tx("Город", "Ort"),
    zip: tx("Почтовый индекс", "Postleitzahl"),
    insuranceType: tx("Тип страхования", "Versicherungsart"),
    insuranceProvider: tx("Страховая компания", "Versicherer"),
    insuranceNumber: tx("Номер полиса", "Versicherungsnummer"),
  };
  const sharedContactError = errors.email && errors.email === errors.phone
    ? errors.email
    : null;

  return MASTER_FIELD_ORDER.flatMap((field) => {
    const message = errors[field];
    if (!message) return [];
    if (field === "phone" && sharedContactError) return [];
    if (field === "email" && sharedContactError) {
      return [{
        key: "primary-contact",
        step: "client" as const,
        message: sharedContactError,
        fieldId: MASTER_FIELD_IDS.email,
      }];
    }
    return [{
      key: field,
      step: "client" as const,
      message: `${labels[field]}: ${message}`,
      fieldId: MASTER_FIELD_IDS[field],
    }];
  });
}

function orderValidationIssues(draft: Draft | null, tx: Tx): ValidationIssue[] {
  if (!draft) return [];
  const issues: ValidationIssue[] = [];
  if (draft.specialties.length === 0) {
    issues.push({
      key: "specialties",
      step: "request",
      message: tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
      fieldId: SERVICE_SPECIALTIES_ID,
    });
  }
  if (!draft.programDateFrom && draft.programDateTo) {
    issues.push({
      key: "program-date-from",
      step: "order_docs",
      subtab: "services",
      message: tx("Укажите дату начала программы", "Startdatum des Programms angeben"),
      fieldId: ORDER_DATE_FROM_ID,
    });
  }
  if (draft.programDateFrom && !draft.programDateTo) {
    issues.push({
      key: "program-date-to",
      step: "order_docs",
      subtab: "services",
      message: tx("Укажите дату окончания программы", "Enddatum des Programms angeben"),
      fieldId: ORDER_DATE_TO_ID,
    });
  } else if (
    draft.programDateFrom
    && draft.programDateTo
    && draft.programDateTo < draft.programDateFrom
  ) {
    issues.push({
      key: "program-date-range",
      step: "order_docs",
      subtab: "services",
      message: tx(
        "Дата окончания не может быть раньше даты начала",
        "Das Enddatum darf nicht vor dem Startdatum liegen",
      ),
      fieldId: ORDER_DATE_TO_ID,
    });
  }
  return issues;
}


/**
 * The documents-step issues the server's qualification asks for
 * (`qualification_reasons`: the signed consent form, the two consents, the
 * risk decision). The signed confidentiality release, the confirmed identity
 * document and the signed enhanced check block the conversion only (DEV
 * 2026-10-24: the wizard refused to qualify without them).
 */
const QUALIFICATION_DOCUMENT_ISSUE_KEYS: ReadonlySet<string> = new Set([
  "risk-assessment",
  "privacy-consent",
  "healthcare-consent",
  "privacy-document",
]);

function qualificationDocumentIssues(issues: ValidationIssue[]): ValidationIssue[] {
  return issues.filter((issue) => QUALIFICATION_DOCUMENT_ISSUE_KEYS.has(issue.key));
}

function documentsValidationIssues(
  draft: Draft | null,
  documents: Record<WizardDocumentKind, DocumentItem[]>,
  tx: Tx,
  existingChecks?: Map<string, boolean>,
  /** Owner rule 2026-10-07: the server's enhanced check (or an unsaved black-list country). */
  amlRequired = false,
  demoChecks: readonly string[] = [],
  /** Consents given in the cabinet count like the staff's toggles (server readiness). */
  cabinet: CabinetConsents = NO_CABINET_CONSENTS,
  /** The server's check `risk_assessment_released` failed: qualification waits for the staff decision. */
  riskHeld = false,
  /** The server's check `identity_document_verified` passed (also a minor's parents' copies). */
  identityVerifiedByServer = false,
): ValidationIssue[] {
  if (!draft) return [];
  const issues: ValidationIssue[] = [];
  if (riskHeld) {
    issues.push({
      key: "risk-assessment",
      step: "payer_compliance",
      message: readinessReasonLabel("Risk assessment waits for a staff decision", tx),
      fieldId: RISK_ASSESSMENT_SECTION_ID,
    });
  }
  if (!draft.privacyConsent && !cabinet.privacy) {
    issues.push({
      key: "privacy-consent",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Privacy practices consent is missing", tx),
      fieldId: PRIVACY_CONSENT_ID,
    });
  }
  if (!draft.healthcareConsent && !cabinet.healthcare) {
    issues.push({
      key: "healthcare-consent",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Healthcare consent is missing", tx),
      fieldId: HEALTHCARE_CONSENT_ID,
    });
  }
  if (!demoChecks.includes("confidentiality_release_signed") && !existingChecks?.get("confidentiality_release_signed") && !documents.confidentiality_release.some((document) => (
    document.signed_at && document.compliance_kind === "confidentiality_release"
  )) && !documents.privacy_consents.some((document) => (
    // The minor's consent form carries the Schweigepflichtsentbindung (owner decision 2026-10-12).
    document.signed_at
    && ["consent_data_release_child", "consent_data_release_single"].includes(document.generated_template_id ?? "")
  ))) {
    issues.push({
      key: "confidentiality-release",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Signed confidentiality release is missing", tx),
      fieldId: CONFIDENTIALITY_RELEASE_ID,
    });
  }
  if (!demoChecks.includes("dsgvo_document_signed") && !existingChecks?.get("dsgvo_document_signed") && !documents.privacy_consents.some((document) => (
    document.signed_at && document.compliance_kind === "dsgvo"
  ))) {
    issues.push({
      key: "privacy-document",
      step: "order_docs",
      subtab: "docs",
      message: readinessReasonLabel("Signed DSGVO document is missing", tx),
      fieldId: PRIVACY_DOCUMENT_ID,
    });
  }
  // A minor is identified through the contracting parents or guardian (the
  // server's check passes with their reviewed identity copies).
  if (!existingChecks?.get("identity_document_verified") && !identityVerifiedByServer && !documents.identity.some((document) => (
    document.signed_at && document.compliance_kind === "identity"
  ))) {
    issues.push({
      key: "identity-document",
      step: "client",
      message: isMinor(draft.birthDate, new Date())
        ? minorIdentityReasonLabel(tx)
        : readinessReasonLabel("Identity document is not verified", tx),
      fieldId: IDENTITY_DOCUMENT_ID,
    });
  }
  // A PEP or a country of the high-risk list no longer requires the check.
  if (amlRequired && !demoChecks.includes("enhanced_due_diligence_document_signed") && !documents.enhanced_due_diligence.some((document) => (
    document.signed_at && document.compliance_kind === "enhanced_due_diligence"
  ))) {
    const documentGenerated = documents.enhanced_due_diligence.length > 0;
    issues.push({
      key: "enhanced-due-diligence-document",
      step: "payer_compliance",
      message: readinessReasonLabel(
        documentGenerated
          ? "Enhanced due diligence document is not signed"
          : "Enhanced due diligence document is missing",
        tx,
      ),
      // The list item leads to the section with the form and its document (QA 2026-10-22: it led nowhere).
      fieldId: ENHANCED_CHECK_SECTION_ID,
    });
  }
  return issues;
}

/**
 * A minor's own e-mail is optional: a minor gets no patient login, the
 * parents get their own access (the server accepts a minor without one).
 */
/** The earliest date of birth staff may store (the lead cabinet's bar too). */
const EARLIEST_BIRTH_DATE = "1900-01-01";

function minorEmailOptional(draft: Pick<Draft, "birthDate">): boolean {
  return isMinor(draft.birthDate, new Date());
}

/** The stored names, city and phone of the lead (shared rules: a change only). */
type StoredPersonFields = { firstName?: string | null; lastName?: string | null; middleName?: string | null; city?: string | null; phone?: string | null; email?: string | null };

function validateMasterDraft(
  draft: Draft | null,
  tx: Tx,
  repeatIntake: boolean,
  // The server found in DNS that the e-mail domain receives no mail.
  emailNoMail = false,
  // The health-data consent given in the cabinet needs the address like the toggle.
  cabinetHealthcare = false,
  // What the server has: the shared rules check a new or changed value only.
  stored: StoredPersonFields = {},
): MasterValidationErrors {
  if (!draft) return {};

  const errors: MasterValidationErrors = {};
  const required = tx("Обязательное поле", "Pflichtfeld");
  if (discoveryReferrerMissing(draft, repeatIntake)) {
    errors.referrerPatientId = required;
  }
  const changedValue = (value: string, before: string | null | undefined) => oneLine(value) !== oneLine(before);
  const nameTooLong = tx(`Не более ${PERSON_NAME_MAX} символов`, `Höchstens ${PERSON_NAME_MAX} Zeichen`);
  if (!draft.firstName.trim()) errors.firstName = required;
  else if (changedValue(draft.firstName, stored.firstName) && oneLine(draft.firstName).length > PERSON_NAME_MAX) errors.firstName = nameTooLong;
  if (!draft.lastName.trim()) errors.lastName = required;
  else if (changedValue(draft.lastName, stored.lastName) && oneLine(draft.lastName).length > PERSON_NAME_MAX) errors.lastName = nameTooLong;
  // The names as the lead cabinet takes them: Latin letters as in the passport,
  // like a parent's name in this wizard (QA T9-13, T6-19). A repeat request
  // keeps the name of the patient record it continues.
  if (!repeatIntake) {
    const passportName = {
      firstName: leadPassportNameError(draft.firstName, stored.firstName, tx),
      lastName: leadPassportNameError(draft.lastName, stored.lastName, tx),
      middleName: leadPassportNameError(draft.middleName, stored.middleName, tx),
    };
    if (!errors.firstName && passportName.firstName) errors.firstName = passportName.firstName;
    if (!errors.lastName && passportName.lastName) errors.lastName = passportName.lastName;
    if (passportName.middleName) errors.middleName = passportName.middleName;
  }
  if (changedValue(draft.city, stored.city) && oneLine(draft.city).length > PERSON_CITY_MAX) {
    errors.city = tx(`Не более ${PERSON_CITY_MAX} символов`, `Höchstens ${PERSON_CITY_MAX} Zeichen`);
  }
  if (!draft.birthDate) {
    errors.birthDate = required;
  } else if (draft.birthDate > appDateKey()) {
    errors.birthDate = tx(
      "Дата рождения не может быть в будущем",
      "Das Geburtsdatum darf nicht in der Zukunft liegen",
    );
  } else if (draft.birthDate < EARLIEST_BIRTH_DATE) {
    // The server refuses it too (`plausible_birth_date` in leads.rs).
    errors.birthDate = tx(
      "Дата рождения не может быть раньше 01.01.1900",
      "Das Geburtsdatum darf nicht vor dem 01.01.1900 liegen",
    );
  }
  if (isMinor(draft.birthDate, new Date())) {
    const guardian = draft.trustedContacts.find((contact) => (
      isParentOrGuardianRelation(contact.relation)
      && contact.name.trim()
      && (contact.email.trim() || contact.phone.trim())
    ));
    if (!guardian) {
      errors.guardian = tx(
        "Для несовершеннолетнего укажите мать, отца или законного представителя с контактными данными",
        "Für Minderjährige Elternteil oder gesetzlichen Vertreter mit Kontaktdaten angeben",
      );
    }
  }
  if (!draft.legalSex) errors.legalSex = required;

  const email = draft.email.trim();
  const phone = draft.phone.trim();
  if (!repeatIntake && !email && !minorEmailOptional(draft)) {
    // A new lead gets a patient login, the address is its user name
    // (owner decision 2026-10-03). A minor gets none: the parents get their
    // own access, so the child's address is optional (QA 2026-10-06, B1-a).
    errors.email = tx(
      "Обязательное поле — это логин пациента в портале",
      "Pflichtfeld – Login des Patienten im Portal",
    );
    if (phone && changedValue(phone, stored.phone) && !isValidPersonPhone(phone)) {
      errors.phone = tx(
        "Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .",
        "Gültige Telefonnummer eingeben: mindestens 6 Ziffern, nur Ziffern, +, Leerzeichen, ( ) - / .",
      );
    }
  } else if (repeatIntake && !email && !phone && !minorEmailOptional(draft)) {
    // A minor is reached through the parents, in a repeat request as at the
    // first intake (QA 2026-11-13, D-03).
    const contactRequired = tx(
      "Укажите электронную почту или телефон",
      "E-Mail oder Telefonnummer angeben",
    );
    errors.email = contactRequired;
    errors.phone = contactRequired;
  } else {
    if (email && !isValidEmailAddress(email)) {
      errors.email = tx(
        "Введите корректный адрес электронной почты",
        "Gültige E-Mail-Adresse eingeben",
      );
    } else if (email && emailNoMail && emailChangedOnSave(email, stored.email)) {
      // Only an address set or changed now is judged by its domain, as on the
      // server: the stored one never blocks saving another field (B-1a).
      errors.email = emailDomainWarningText(email, tx("ru", "de"));
    }
    if (phone && changedValue(phone, stored.phone) && !isValidPersonPhone(phone)) {
      errors.phone = tx(
        "Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .",
        "Gültige Telefonnummer eingeben: mindestens 6 Ziffern, nur Ziffern, +, Leerzeichen, ( ) - / .",
      );
    }
  }

  if (draft.healthcareConsent || cabinetHealthcare) {
    if (!draft.street.trim()) errors.street = required;
    if (!draft.city.trim()) errors.city = required;
    if (!draft.zip.trim()) errors.zip = required;
  }
  // A self payer names no insurer or policy, even with an older «Да» (F-W7).
  if (draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay") {
    if (!draft.insuranceType) errors.insuranceType = required;
    if (!draft.insuranceProvider.trim()) errors.insuranceProvider = required;
    if (!draft.insuranceNumber.trim()) errors.insuranceNumber = required;
  }
  return errors;
}

function Field({
  label,
  children,
  className,
  keepMarkerInline = false,
  error,
  errorId,
  required = false,
  portalField,
  htmlFor,
  note,
}: {
  label: ReactNode;
  children: ReactNode;
  /** A marker on the label's line, e.g. that the client sees the field in the cabinet. */
  note?: ReactNode;
  keepMarkerInline?: boolean;
  className?: string;
  error?: string;
  errorId?: string;
  required?: boolean;
  /** Lead column the patient fills in the portal (step 1), for fields without an error id. */
  portalField?: string;
  /**
   * Id of the control: the caption becomes its `<label for>`, so the control
   * is named by the caption alone, without the patient's marker or the error
   * (QA 2026-10-11, N-01).
   */
  htmlFor?: string;
}) {
  // In "the patient fills it in" mode the field is optional and says so —
  // unless the check still asks for it.
  const { patientFills, marker } = useStep1PortalField(errorId, portalField);
  const singleLine = keepMarkerInline && Boolean(marker);
  const caption = (
    <>
      {label}
      {required && (!patientFills || Boolean(error)) ? <span aria-hidden="true" className="ml-0.5 text-destructive">*</span> : null}
    </>
  );
  // The patient's marker and hint sit on the label's line, at its right end (wrapping only when narrow).
  const content = (
    <>
      <span className={singleLine ? "contents" : "flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1"}>
        {htmlFor ? (
          <label htmlFor={htmlFor} data-wizard-field-label className={cn(tokens.text.label, "block font-mono", singleLine && "wizard-provenance-label tracking-tight")}>{caption}</label>
        ) : (
          <span data-wizard-field-label className={cn(tokens.text.label, "block font-mono")}>{caption}</span>
        )}
        <span className={cn("ml-auto flex min-w-0 flex-wrap items-center justify-end gap-x-2 gap-y-1", singleLine && "wizard-provenance-note")}>
          {note}
          <Step1PortalFieldNote errorId={errorId} portalField={portalField} compact={singleLine} />
        </span>
      </span>
      {singleLine ? <div className="wizard-provenance-control min-w-0">{children}</div> : children}
      {error ? (
        <span id={errorId} role="alert" className="block text-xs leading-4 text-destructive">
          {error}
        </span>
      ) : null}
    </>
  );
  return htmlFor ? (
    <div data-wizard-field className={cn("min-w-0", singleLine ? "@container" : "space-y-1", className)}>
      {singleLine ? <div className="wizard-provenance-layout">{content}</div> : content}
    </div>
  ) : (
    <label data-wizard-field className={cn("min-w-0 space-y-1", className)}>{content}</label>
  );
}

function StateMark({ done, label }: { done: boolean; label: string }) {
  return (
    <span className={cn("inline-flex items-center gap-1 text-xs", done ? "text-emerald-700" : "text-muted-foreground")}>
      {done ? <Check className="size-3.5" /> : <span className="size-3.5 rounded-full border border-current" />}
      {label}
    </span>
  );
}

function ToggleRow({
  id,
  checked,
  label,
  onChange,
  disabled,
  withDivider = true,
}: {
  id?: string;
  checked: boolean;
  label: string;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  withDivider?: boolean;
}) {
  return (
    <label className={cn(
      "flex min-h-10 items-center gap-2 py-2",
      disabled ? "cursor-not-allowed" : "cursor-pointer",
      withDivider && "border-b border-border/70 last:border-b-0",
    )}>
      <input id={id} type="checkbox" aria-label={label} checked={checked} disabled={disabled} onChange={(event) => onChange(event.target.checked)} className={checkboxClass} />
      <span className="min-w-0">
        <span className="block text-sm text-foreground">{label}</span>
      </span>
    </label>
  );
}

/** The consent forms that carry the person's own choice (the server's `consent_choices::needs_own_choice`). */
function consentChoiceDocument(document: DocumentItem) {
  return ["privacy_consents", "consent_data_release_child", "consent_data_release_single"]
    .includes(document.generated_template_id ?? "");
}

/** Where a refused paper signature leads (DEV 2026-10-27, owner: «навігації передивись»). */
type WizardSignatureJump = (error: unknown) => { label: string; onClick: () => void } | null;
const WizardSignatureJumpContext = createContext<WizardSignatureJump | null>(null);

function WizardDocumentRows({
  documents,
  complianceKind,
  showSignatureStatus = true,
  emptyLabel,
  lang,
  busy,
  disabled,
  tx,
  onOpen,
  onDownload,
  onSign,
  onDelete,
  onChanged,
  documentNote,
  signBlockedReason = null,
  renderPaperSignature,
  selectable = false,
}: {
  documents: DocumentItem[];
  complianceKind?: DocumentComplianceKind;
  showSignatureStatus?: boolean;
  emptyLabel: string;
  lang: Lang;
  busy: string | null;
  disabled: boolean;
  tx: Tx;
  onOpen: (document: DocumentItem) => void;
  onDownload: (document: DocumentItem) => void;
  onSign?: (document: DocumentItem, kind: DocumentComplianceKind) => void;
  onDelete: (document: DocumentItem) => void;
  onChanged?: () => void;
  /** A short note in the metadata line, e.g. who uploaded a representative's file. */
  documentNote?: (document: DocumentItem) => ReactNode;
  /** Why these documents cannot be signed or confirmed now (the button is off, the reason shows at the row). */
  signBlockedReason?: string | null;
  /** The signature action of a current document, the same one another place of the wizard offers (step 4 signs where the documents are, owner 2026-11-30). */
  renderPaperSignature?: (document: DocumentItem) => ReactNode;
  /** Current documents can be picked and classified together (owner 2026-11-30; CEO and patient manager). */
  selectable?: boolean;
}) {
  const signatureJump = useContext(WizardSignatureJumpContext);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [protectedDocumentIds, setProtectedDocumentIds] = useState<Set<string>>(() => new Set());
  const canClassify = useCan("documents.manage") && selectable;
  const [selectedIds, setSelectedIds] = useState<ReadonlySet<string>>(() => new Set());
  const [classifyOpen, setClassifyOpen] = useState(false);
  if (documents.length === 0) {
    return emptyLabel ? <p className="text-xs text-muted-foreground">{emptyLabel}</p> : null;
  }
  const sortedDocuments = sortWizardDocumentsNewestFirst(documents);
  // An old version, or a document the server put aside (status `archived`,
  // e.g. the previous payer's identity copy after a payer change; QA
  // 2026-10-24, C-7): both go to the archive group, and a put-aside document
  // is listed by the name the server gave it ("Früherer Zahler – …").
  const latestDocuments = sortedDocuments.filter((document) => document.is_latest_version && !wizardDocumentIsArchived(document));
  const archivedDocuments = sortedDocuments.filter((document) => !document.is_latest_version || wizardDocumentIsArchived(document));
  const archiveHasPutAside = archivedDocuments.some(wizardDocumentIsArchived);
  const selectedDocuments = canClassify ? latestDocuments.filter((document) => selectedIds.has(document.id)) : [];
  const toggleSelected = (id: string, checked: boolean) => setSelectedIds((current) => {
    const next = new Set(current);
    if (checked) next.add(id);
    else next.delete(id);
    return next;
  });

  const renderDocument = (document: DocumentItem, archived: boolean) => {
    const signed = documentSignedFor(document, complianceKind);
    const putAside = wizardDocumentIsArchived(document);
    const title = putAside ? wizardArchivedDocumentTitle(document) : wizardDocumentFilename(document);
    return (
      <div key={document.id} className="grid grid-cols-[1rem_minmax(0,1fr)] items-start gap-x-2 gap-y-1 px-2.5 py-2 sm:grid-cols-[1rem_minmax(0,1fr)_auto]" data-document-row={document.id} data-document-archived={putAside ? "true" : undefined}>
        {archived
          ? <History aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
          : canClassify
            ? <input type="checkbox" aria-label={title} checked={selectedIds.has(document.id)} disabled={disabled} onChange={(event) => toggleSelected(document.id, event.target.checked)} className={cn(checkboxClass, "mt-0.5")} data-document-select={document.id} />
            : <FileText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />}
        <div className="min-w-0 flex-1">
          <button
            type="button"
            title={title}
            disabled={disabled}
            className="block max-w-full truncate text-left text-sm font-medium text-foreground underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50"
            onClick={() => { rememberPreviewList(latestDocuments); onOpen(document); }}
          >
            {title}
          </button>
          <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
            <LeadWizardDocumentMetadata document={document} lang={lang} />
            {canClassify && !archived && !isUnspecificDocumentArt(document.art) ? (
              <Badge variant="outline" className="text-[11px] font-normal" data-document-type={document.id}>
                {localizeDocumentCode(document.art, (key) => uiText(key, lang))}
              </Badge>
            ) : null}
            {documentNote?.(document)}
            {/* The order changed after this PDF was made (`terms_current`, documents.rs):
                it cannot be signed or confirmed any more (QA 2026-10-25, F-W3). */}
            {!archived && !putAside && document.terms_current === false ? (
              <Badge
                variant="outline"
                className="border-amber-300 bg-amber-50 text-[11px] font-semibold text-amber-800 dark:border-amber-700 dark:bg-amber-950/40 dark:text-amber-200"
                title={document.generated_template_id === "framework_contract"
                  ? tx("Платящий родитель изменился после создания договора — создайте новую версию", "Der zahlende Elternteil wurde nach der Erstellung geändert – neue Version erstellen")
                  : tx("Заказ изменился после создания документа — создайте новую версию", "Der Auftrag wurde nach der Erstellung geändert – neue Version erstellen")}
                data-testid={`lead-document-outdated-${document.id}`}
              >
                {document.generated_template_id === "order_cost_estimate" ? tx("Устарела", "Veraltet") : tx("Устарел", "Veraltet")}
              </Badge>
            ) : null}
            {putAside ? (
              <Badge variant="outline" className="border-border/70 bg-muted/40 text-[11px] font-normal text-muted-foreground" data-testid={`lead-document-archived-${document.id}`}>
                {tx("архив", "Archiv")}
              </Badge>
            ) : archived ? (
              <Badge variant="outline" className="font-mono text-[11px]">
                {tx("Версия", "Version")} {document.version_number}
              </Badge>
            ) : renderPaperSignature ? (
              renderPaperSignature(document)
            ) : complianceKind && !signed && onSign && signatureNeedsProof(document, complianceKind) ? (
              // Owner decision 2026-10-11: "signed" only with proof — the scan of the
              // signed copy (or a QES through the signature action), never one click.
              <PaperSignatureConfirmButton
                documentId={document.id}
                title={wizardDocumentFilename(document)}
                lang={lang}
                disabled={disabled || Boolean(signBlockedReason)}
                consentChoiceForm={consentChoiceDocument(document)}
                errorText={(error) => wizardSignatureErrorText(error, tx)}
                errorAction={signatureJump ?? undefined}
                onDone={() => {
                  setProtectedDocumentIds((current) => new Set(current).add(document.id));
                  onChanged?.();
                }}
              />
            ) : complianceKind && !signed && onSign ? (
              <Button
                type="button"
                variant="default"
                size="xs"
                aria-busy={busy === `sign-${document.id}`}
                disabled={disabled || Boolean(signBlockedReason)}
                title={signBlockedReason ?? undefined}
                onClick={() => onSign(document, complianceKind)}
              >
                {busy === `sign-${document.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FileCheck2 aria-hidden="true" className="size-3.5" />}
                {busy === `sign-${document.id}` ? tx("Подтверждение…", "Wird bestätigt…") : complianceKind === "identity" ? tx("Подтвердить документ", "Dokument bestätigen") : tx("Подтвердить подпись", "Unterschrift bestätigen")}
              </Button>
            ) : complianceKind && showSignatureStatus ? (
              <StateMark
                done={signed}
                label={complianceKind === "identity" ? signed ? tx("Проверен", "Geprüft") : tx("Ожидает проверки", "Prüfung offen") : signed ? tx("Подписан", "Unterzeichnet") : tx("Ожидает подписи", "Unterschrift offen")}
              />
            ) : null}
          </div>
          {!archived && ["privacy_information", "cost_estimate"].includes(document.generated_template_id ?? "") ? (
            <DocumentReviewStatus
              key={document.id}
              documentId={document.id}
              disabled={disabled}
              onProtected={() => setProtectedDocumentIds((current) => {
                if (current.has(document.id)) return current;
                const next = new Set(current);
                next.add(document.id);
                return next;
              })}
            />
          ) : null}
          {!archived && !putAside && !signed && !document.signed_at && signBlockedReason ? (
            <p className="mt-1 text-xs text-amber-800 dark:text-amber-300" data-testid={`lead-document-sign-blocked-${document.id}`}>
              {signBlockedReason}
            </p>
          ) : null}
          {!archived && !putAside && !signed && consentChoiceDocument(document) ? (
            <ConsentChoiceChangedNote documentId={document.id} lang={lang} className="mt-1" />
          ) : null}
          {!archived ? <WizardDocumentRowError documentId={document.id} /> : null}
        </div>
        <div className="col-start-2 flex items-center gap-1 sm:col-start-3 sm:row-start-1">
          {!archived && !putAside && inLeadIntakeSigningPackage(document) ? (
            document.terms_current !== false ? <LeadPackageSignatureMark document={document} /> : null
          ) : !archived && canSignWizardDocument(document) && document.terms_current !== false ? (
            <DocumentSignatureAction
              documentId={document.id}
              title={wizardDocumentFilename(document)}
              iconOnly
              disabled={disabled || Boolean(signBlockedReason)}
              signed={signed}
              onDone={() => {
                setProtectedDocumentIds((current) => {
                  if (current.has(document.id)) return current;
                  const next = new Set(current);
                  next.add(document.id);
                  return next;
                });
                onChanged?.();
              }}
            />
          ) : null}
          {wizardDocumentPreviewKind(document) ? (
            <Button type="button" variant="ghost" size="icon-sm" title={tx("Просмотреть", "Vorschau")} aria-label={tx("Просмотреть", "Vorschau")} disabled={disabled} onClick={() => { rememberPreviewList(latestDocuments); onOpen(document); }}>
              {busy === `preview-${document.id}` ? <LoaderCircle className="size-3.5 animate-spin" /> : <Eye className="size-3.5" />}
            </Button>
          ) : null}
          <Button type="button" variant="ghost" size="icon-sm" title={tx("Скачать", "Herunterladen")} aria-label={tx("Скачать", "Herunterladen")} disabled={disabled} onClick={() => onDownload(document)}>
            {busy === `download-${document.id}` ? <LoaderCircle className="size-3.5 animate-spin" /> : <Download className="size-3.5" />}
          </Button>
          {!archived && !document.deletion_protected && !protectedDocumentIds.has(document.id) ? (
            <Button type="button" variant="ghost" size="icon-sm" className="text-destructive hover:text-destructive" title={tx("Удалить", "Löschen")} aria-label={tx("Удалить", "Löschen")} disabled={disabled} onClick={() => onDelete(document)}>
              <Trash2 className="size-3.5" />
            </Button>
          ) : null}
        </div>
      </div>
    );
  };

  return (
    <div className="space-y-2">
      {canClassify && (latestDocuments.length > 1 || selectedDocuments.length > 0) ? (
        <div className="flex min-h-8 flex-wrap items-center gap-2">
          {latestDocuments.length > 1 ? (
            <label className="flex items-center gap-2 px-2.5 text-xs text-muted-foreground">
              <input
                type="checkbox"
                className={checkboxClass}
                checked={selectedDocuments.length === latestDocuments.length}
                disabled={disabled}
                onChange={(event) => setSelectedIds(event.target.checked ? new Set(latestDocuments.map((document) => document.id)) : new Set())}
              />
              {tx("Выбрать все", "Alle auswählen")}
            </label>
          ) : null}
          <BulkClassifyBar
            className="min-w-0 flex-1"
            count={selectedDocuments.length}
            disabled={disabled}
            onClassify={() => setClassifyOpen(true)}
            onClear={() => setSelectedIds(new Set())}
          />
        </div>
      ) : null}
      <div className="divide-y divide-border/70 border-y border-border/70">
        {latestDocuments.map((document) => renderDocument(document, false))}
      </div>
      {archivedDocuments.length > 0 ? (
        <div className={cn("overflow-hidden rounded-lg", tokens.surface.card)}>
          <button
            type="button"
            className="flex w-full items-center justify-between gap-3 px-3 py-2 text-left text-xs font-medium text-muted-foreground hover:bg-muted/50"
            aria-expanded={archiveOpen}
            onClick={() => setArchiveOpen((current) => !current)}
          >
            <span className="flex items-center gap-2">
              <Archive aria-hidden="true" className="size-3.5" />
              {archiveHasPutAside ? tx("Архив", "Archiv") : tx("Архив версий", "Versionsarchiv")}
            </span>
            <CountBadge>{archivedDocuments.length}</CountBadge>
          </button>
          {archiveOpen ? (
            <div className="divide-y divide-border/70 border-t border-border/70">
              {archivedDocuments.map((document) => renderDocument(document, true))}
            </div>
          ) : null}
        </div>
      ) : null}
      {canClassify ? (
        <BulkClassifyDialog
          open={classifyOpen}
          documents={selectedDocuments}
          onOpenChange={setClassifyOpen}
          onApplied={(failedIds) => {
            setSelectedIds(new Set(failedIds));
            onChanged?.();
          }}
        />
      ) : null}
    </div>
  );
}

async function fetchWizardContracts(lead: LeadDetail): Promise<ContractItem[]> {
  const contracts = await fetchContracts(`/framework-contracts?lead_id=${encodeURIComponent(lead.id)}`);
  const selectedId = inputString(lead.wizard_state?.["framework_contract_id"]);
  if (!selectedId || contracts.some(item => item.id === selectedId)) return contracts;
  // Keep an already selected agreement when the same intake is reopened from Leads.
  // Loading this agreement does not start a patient-wide document review.
  const selected = await fetchContract(selectedId).catch(() => null);
  return selected ? [...contracts, selected] : contracts;
}

export function LeadWizard({
  leadId: requestedLeadId,
  open,
  createMode = false,
  entryPoint,
  creationKey,
  existingPatient = null,
  sourcePerson = null,
  onNewRequestForPerson,
  onOpenChange,
  onCreated,
  onContactsSaved,
  onConverted,
  onArchived,
  onShowDetails,
  onOrderCreated,
}: LeadWizardProps) {
  const onContactsSavedRef = useRef(onContactsSaved);
  useEffect(() => { onContactsSavedRef.current = onContactsSaved; }, [onContactsSaved]);
  const {
    knownLeadProgramServiceLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadPreferredLocationLabel,
    leadProgramServiceLabel,
    leadSourceLabel,
    leadVisitTimingLabel,
  } = useLeadLabels();
  const { user } = useAuth();
  const canIssuePortalAccess = canIssueLeadPortalPassword(user?.role);
  const [portalAccessOpen, setPortalAccessOpen] = useState(false);
  const [portalAccessVersion, setPortalAccessVersion] = useState(0);
  const { lang, t } = useLang();
  const tx: Tx = useCallback((ru, de) => (lang === "de" ? de : ru), [lang]);
  // The client's wording of the services step (cabinet), in the wizard's two languages.
  const serviceWording = servicesText(lang === "de" ? "de" : "ru");
  // Fields whose text the client sees in the lead cabinet carry this marker (owner 2026-11-02).
  const clientVisibleNote = <ClientVisibleNote tx={tx} />;
  const [createdLeadId, setCreatedLeadId] = useState<string | null>(null);
  const leadId = requestedLeadId ?? createdLeadId;
  const activePayerLeadIdRef = useRef(leadId);
  activePayerLeadIdRef.current = leadId;
  const [lead, setLead] = useState<LeadDetail | null>(null);
  // A converted lead is read, not edited: the server answers 409
  // `lead_converted` to every change, the wizard shows the patient instead
  // (QA 2026-10-25). `convertedByServer` holds such an answer until the
  // reloaded lead carries `converted_patient_id`.
  const [convertedByServer, setConvertedByServer] = useState(false);
  const leadConverted = convertedByServer || isConvertedLead(lead);
  const [convertedPatient, setConvertedPatient] = useState<{ id: string; name: string; number: string } | null>(null);
  // The questionnaire files the import refused on this load (the lead's attachments carry the stored ones).
  const [attachmentImportRefused, setAttachmentImportRefused] = useState<LeadAttachmentImportRefusal[]>([]);
  const refusedAttachments = useMemo(
    () => refusedLeadAttachments(lead?.attachments, attachmentImportRefused),
    [attachmentImportRefused, lead?.attachments],
  );
  // Whether the electronic signature (Skribble) is connected, as the payer package state says; null until known.
  const [signatureEnabled, setSignatureEnabled] = useState<boolean | null>(null);
  // The retention sweep deleted the lead while the wizard was open
  // (`lead.purged`, owner request 2026-10-26): the wizard says so instead of
  // failing every save and load against the deleted lead.
  const [purgedByRetention, setPurgedByRetention] = useState(false);
  useEffect(() => {
    setConvertedByServer(false);
    setAttachmentImportRefused([]);
    setPurgedByRetention(false);
  }, [leadId]);
  useEffect(() => {
    const patientId = lead?.converted_patient_id ?? null;
    if (!open || !patientId) {
      setConvertedPatient(null);
      return;
    }
    let cancelled = false;
    void apiFetch<PatientDetail>(`/patients/${encodeURIComponent(patientId)}`)
      .then((patient) => {
        if (cancelled) return;
        setConvertedPatient({
          id: patientId,
          name: [patient.first_name, patient.last_name].filter(Boolean).join(" "),
          number: patient.patient_id ?? "",
        });
      })
      .catch(() => {
        if (!cancelled) setConvertedPatient({ id: patientId, name: "", number: "" });
      });
    return () => {
      cancelled = true;
    };
  }, [lead?.converted_patient_id, open]);
  // "Кто платит": the payer declaration feeds the AML country risk, the
  // documents step and the signing order of the commercial step. It follows
  // every lead refresh (order signatures, documents, readiness).
  const payer = useLeadPayerDeclaration(open ? leadId : null);
  // One payer term everywhere (owner 2026-11-10).
  const goToPayerLabel = tx("Перейти к плательщику", "Zur zahlenden Person");
  const [payerAutosaveRegistry] = useState(createPayerAutosaveRegistry);
  const registerPayerAutosave = useCallback(
    (flush: () => Promise<boolean>) => payerAutosaveRegistry.register(leadId, flush),
    [leadId, payerAutosaveRegistry],
  );
  // The third-party payer's own link and answers (phase 3a); sent, revoked and estimated with leads.edit.
  const payerLink = useLeadPayerLink(open ? leadId : null);
  const canEditPayerLink = useCan("leads.edit");
  const payerCountries = useMemo(() => payerAmlCountries(payer.data), [payer.data]);
  const reloadPayer = payer.reload;
  const payerSyncKey = lead ? `${lead.id}:${lead.updated_at ?? ""}` : "";
  useEffect(() => {
    if (payerSyncKey) void reloadPayer();
  }, [payerSyncKey, reloadPayer]);
  // Owner rule 2026-10-07: whether the enhanced check is required is the
  // server's (black-list countries of the patient and the payer, confirmed
  // sanctions matches). Loaded again after every lead refresh, every "Кто
  // платит" save and on `lead.portal_updated`.
  const enhancedCheckVersion = useMemo(() => [lead, payer.data], [lead, payer.data]);
  const enhancedCheckState = useLeadEnhancedCheck(open ? leadId : null, enhancedCheckVersion);
  const enhancedCheck = enhancedCheckState.check;
  const riskCountryLists = useRiskCountryLists(open);
  const reloadEnhancedCheck = enhancedCheckState.reload;
  const retentionDeadline = lead?.retention_deadline_at ?? null;
  const retentionDays = daysUntilRetentionDeadline(retentionDeadline);
  // A repeat intake (lead opened for an existing patient) keeps its patient
  // review even when reopened from the leads registry, so the patient's valid
  // documents and contracts are reused instead of recreated. A first intake
  // that has already created its patient only has prospect_patient_id.
  const isRepeatIntake = isRepeatIntakeLead(entryPoint, lead);
  const repeatPatientId = repeatIntakePatientId(open && isRepeatIntake, existingPatient?.id, lead);
  const repeatPatientNumber = isRepeatIntake
    ? repeatIntakePatientNumber(existingPatient?.patient_id, lead)
    : null;
  // A repeat intake starts "Кто платит" from the declaration fixed when the
  // patient's last request was converted (QA B-18, 2026-10-11): the form is
  // prefilled, staff check and save it.
  const knownRepeatPayerLeadId = useMemo(
    () => (isRepeatIntake ? patientDeclarationLeadId(existingPatient) : null),
    [existingPatient, isRepeatIntake],
  );
  const [fetchedRepeatPayerLead, setFetchedRepeatPayerLead] = useState<{
    patientId: string;
    leadId: string | null;
  } | null>(null);
  useEffect(() => {
    if (!open || !isRepeatIntake || !repeatPatientId || knownRepeatPayerLeadId) return;
    let active = true;
    void apiFetch<PatientDetail>(`/patients/${repeatPatientId}`)
      .then((patient) => {
        if (active) setFetchedRepeatPayerLead({ patientId: repeatPatientId, leadId: patientDeclarationLeadId(patient) });
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [isRepeatIntake, knownRepeatPayerLeadId, open, repeatPatientId]);
  const repeatPayerLeadId = knownRepeatPayerLeadId
    ?? (fetchedRepeatPayerLead?.patientId === repeatPatientId ? fetchedRepeatPayerLead.leadId : null);
  const previousPayer = useLeadPayerDeclaration(
    open && repeatPayerLeadId && repeatPayerLeadId !== leadId ? repeatPayerLeadId : null,
  );
  const payerPrefill = isRepeatIntake ? previousPayer.data?.declaration ?? null : null;
  // Read by callbacks created before the lead is loaded (e.g. the clinical
  // loader), so they follow the lead's repeat mode without being recreated.
  const isRepeatIntakeRef = useRef(isRepeatIntake);
  useEffect(() => {
    isRepeatIntakeRef.current = isRepeatIntake;
  }, [isRepeatIntake]);
  const patientReview = useRepeatPatientReview(repeatPatientId);
  const previousRequests = usePreviousRequests(repeatPatientId, lead?.id ?? null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [referrerSearch, setReferrerSearch] = useState("");
  const deferredReferrerSearch = useDeferredValue(referrerSearch);
  const [referrerPatients, setReferrerPatients] = useState<LeadReferrerPatientOption[]>([]);
  const [referrerPatientsLoading, setReferrerPatientsLoading] = useState(false);
  const [referrerPatientsError, setReferrerPatientsError] = useState("");
  const [guardianSearch, setGuardianSearch] = useState("");
  const deferredGuardianSearch = useDeferredValue(guardianSearch);
  const [guardianPatients, setGuardianPatients] = useState<LeadGuardianCandidate[]>([]);
  const [selectedGuardianCandidate, setSelectedGuardianCandidate] = useState("");
  const [guardianPatientsLoading, setGuardianPatientsLoading] = useState(false);
  const [guardianPatientsError, setGuardianPatientsError] = useState("");
  const [step, setStep] = useState<StepId>("client");
  const [orderDocsSubtab, setOrderDocsSubtab] = useState<OrderDocsSubtab>("services");
  // The step "Обновить" keeps (QA 2026-10-11 C-07: refreshing jumped back to step 1).
  const currentStepRef = useRef<StepId>("client");
  useEffect(() => {
    currentStepRef.current = step;
  }, [step]);
  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [, setCases] = useState<CaseListItem[]>([]);
  const [contracts, setContracts] = useState<ContractItem[]>([]);
  const [orders, setOrders] = useState<OrderSummary[]>([]);
  const [quotes, setQuotes] = useState<QuoteItem[]>([]);
  const [specialties, setSpecialties] = useState<SpecializationItem[]>([]);
  const [workTypesBySpecialization, setWorkTypesBySpecialization] = useState<
    Record<string, SpecializationWorkType[]>
  >({});
  const [workTypesLoading, setWorkTypesLoading] = useState(false);
  const [workTypesError, setWorkTypesError] = useState("");
  const [agencyServices, setAgencyServices] = useState<AgencyServiceItem[]>([]);
  const [clinicalProviders, setClinicalProviders] = useState<ProviderSummary[]>([]);
  const [allDoctors, setAllDoctors] = useState<AllDoctorOption[]>([]);
  const [medicalLookupsLoading, setMedicalLookupsLoading] = useState(false);
  const [commercialLookupsLoading, setCommercialLookupsLoading] = useState(false);
  const [lines, setLines] = useState<ServiceLine[]>([]);
  /** The positions as the order holds them, for what `lines` changed since (undefined: not read). */
  const [persistedOrderLeistungen, setPersistedOrderLeistungen] = useState<Leistung[] | undefined>(undefined);
  const [prepayment, setPrepayment] = useState(false);
  const [signedPatient, setSignedPatient] = useState(false);
  const [signedAgency, setSignedAgency] = useState(false);
  const [paidAmount, setPaidAmount] = useState("");
  const [prepaymentAmount, setPrepaymentAmount] = useState("");
  const [prepaymentDeadline, setPrepaymentDeadline] = useState("");
  const [commercialFlagsBusyCount, setCommercialFlagsBusyCount] = useState(0);
  // Typed prepayment values committed on blur; shown as saving, never blocking.
  const [commercialFlagsBackgroundCount, setCommercialFlagsBackgroundCount] = useState(0);
  const [conversionConfirmed, setConversionConfirmed] = useState(false);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  // A refused "Подтвердить подпись" is shown under the row whose button was pressed.
  const [documentRowError, setDocumentRowError] = useState<WizardDocumentRowErrorState>(null);
  const [commercialSaveFeedback, setCommercialSaveFeedback] =
    useState<CommercialSaveFeedback | null>(null);
  const [commercialDocumentErrors, setCommercialDocumentErrors] = useState<
    Partial<Record<CommercialDocumentKind, string>>
  >({});
  const [commercialQuoteError, setCommercialQuoteError] = useState("");
  const [autosaveStatus, setAutosaveStatus] = useState<AutosaveStatus>("idle");
  // One-time password of the patient login created with the lead; shown once.
  const [issuedPortalAccess, setIssuedPortalAccess] = useState<(PortalCredentials & { language: string }) | null>(null);
  const [autosaveError, setAutosaveError] = useState("");
  const [existingParentPatientId, setExistingParentPatientId] = useState<string | null>(null);
  // What `POST /leads` copied from the source person, for the step-1 notice
  // and the PEP hint (read-only; the cabinet asks PEP / sanctions again).
  const [prefilledFromSource, setPrefilledFromSource] = useState<{ leadId: string; notice: string | null; pep: boolean } | null>(null);
  // The child's name for the notice, known once the seed is loaded.
  const sourcePersonNameRef = useRef<string | null>(null);
  const [autosaveErrorDetail, setAutosaveErrorDetail] = useState("");
  const [archiveConfirmOpen, setArchiveConfirmOpen] = useState(false);
  // «Не подходит» asks for a reason first (QA 2026-10-11, A-39a); null while the dialog is closed.
  const [notQualifiedReason, setNotQualifiedReason] = useState<LeadFailureReasonDraft | null>(null);
  const [notQualifiedError, setNotQualifiedError] = useState("");
  const [serviceReportOpen, setServiceReportOpen] = useState(false);
  const [collapsedWorkTypeSpecializationIds, setCollapsedWorkTypeSpecializationIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [workTypesExpanded, setWorkTypesExpanded] = useState(true);
  const [reportWorkTypesExpanded, setReportWorkTypesExpanded] = useState(true);
  const [deleteServiceLine, setDeleteServiceLine] = useState<ServiceLine | null>(null);
  const [deleteDocument, setDeleteDocument] = useState<DocumentItem | null>(null);
  // The contact whose GwG data staff want to remove: the question is asked first.
  const [gwgDataRemoval, setGwgDataRemoval] = useState<TrustedContactDraft | null>(null);
  const [trustedContactRemoval, setTrustedContactRemoval] = useState<TrustedContactDraft | null>(null);
  const [deleteReason, setDeleteReason] = useState("");
  const [deleteError, setDeleteError] = useState("");
  const [trustedContactEditor, setTrustedContactEditor] = useState<TrustedContactDraft | null>(null);
  // A trusted person staff add or change (owner 2026-11-18); `fromContact`: the wizard
  // contact it replaces, removed once the person is stored.
  const [staffPersonTarget, setStaffPersonTarget] = useState<(StaffTrustedPersonTarget & { fromContact?: TrustedContactDraft }) | null>(null);
  /** The contact editor was reached from «Добавить лицо» with «Получает информацию» off (owner 2026-11-30). */
  const [trustedContactFromPeople, setTrustedContactFromPeople] = useState(false);
  const [trustedContactEditorError, setTrustedContactEditorError] = useState("");
  const [trustedContactRelationError, setTrustedContactRelationError] = useState("");
  // A new minor's custody, stated before the lead exists and sent with its
  // creation: a guardian (Vormund) can be named only under "guardian".
  const [newLeadCustody, setNewLeadCustody] = useState<LeadCustody | "">("");
  const [trustedContactEmailError, setTrustedContactEmailError] = useState("");
  const [trustedContactPhoneError, setTrustedContactPhoneError] = useState("");
  const [trustedContactBirthDateError, setTrustedContactBirthDateError] = useState("");
  // Whose login the typed address already is (DEV QA V-A6): a warning, never a gate.
  const [trustedContactLoginOwner, setTrustedContactLoginOwner] = useState<ContactEmailLoginOwner | null>(null);
  // Whether the editor was opened from the minor's parent / legal representative block.
  const [trustedContactEditorGuardian, setTrustedContactEditorGuardian] = useState(false);
  // Address, birth data and citizenships of a parent the server does not know
  // yet (a new card): kept per contact id and written once the parent is on
  // file (walk-through 2026-10-24, mode «Заполняю сам»).
  const [trustedContactPendingDetails, setTrustedContactPendingDetails] = useState<RepresentativeDetails>(EMPTY_REPRESENTATIVE_DETAILS);
  // The person picked in the open contact dialog (DEV 2026-10-26): their
  // address, birth data and citizenships go into the empty fields of the GwG
  // block, and the dialog says where they come from.
  const [trustedContactCandidatePrefill, setTrustedContactCandidatePrefill] = useState<GuardianCandidatePrefill | null>(null);
  // The details form of a representative on file in the open contact dialog:
  // its values go with the dialog's own «Сохранить» (F-11).
  const trustedContactDetailsDraftRef = useRef<{ contactId: string; draft: RepresentativeDetails; loaded: RepresentativeDetails } | null>(null);
  const pendingRepresentativeDetailsRef = useRef(new Map<string, RepresentativeDetails>());
  // The identity document a parent picked from another lead brings: written once the parent is on file.
  const pendingRepresentativeDocumentsRef = useRef(new Map<string, IdentityDocumentDataInput>());
  // Whether a parent receives the invoice and/or pays (owner 2026-11-02): the
  // dialog's choice, and for a parent not on file yet the choice written once
  // the autosave has created the parent.
  const [trustedContactBillingRole, setTrustedContactBillingRole] = useState<ParentBillingRole | "">("");
  const [trustedContactBillingRoleError, setTrustedContactBillingRoleError] = useState("");
  const pendingBillingRolesRef = useRef(new Map<string, ParentBillingRole>());
  const [pendingBillingRolesVersion, setPendingBillingRolesVersion] = useState(0);
  // A document generation in flight (the busy state shows a render later).
  const documentGenerationRef = useRef(false);
  const [pendingRepresentativeDetailsVersion, setPendingRepresentativeDetailsVersion] = useState(0);
  // The trusted contacts as the server stores them, as far as this wizard
  // knows. A save sends the contacts only when staff changed them: a parent
  // added in the lead cabinet meanwhile must not be overwritten by an older list.
  const [trustedContactsBase, setTrustedContactsBase] = useState<TrustedContactPayload[]>([]);
  const trustedContactsBaseRef = useRef(trustedContactsBase);
  const lastSentTrustedContactsRef = useRef<TrustedContactPayload[] | null>(null);
  // Counts the saves that changed who represents the lead (the contacts, or
  // the date of birth crossing the age of majority): the portal state and the
  // identification status are loaded again after each.
  const [representationVersion, setRepresentationVersion] = useState(0);
  const savedMinorRef = useRef(false);
  const [amlSheetOpen, setAmlSheetOpen] = useState(false);
  const [amlSheetError, setAmlSheetError] = useState("");
  // The prospect patient's medical record did not load: saving a section would replace its rows
  // with the wizard's incomplete copy (QA 2026-10-30), so it waits for «Обновить».
  const clinicalLoadFailedRef = useRef(false);
  const [clinicalLoadFailed, setClinicalLoadFailed] = useState(false);
  // The text of the wizard's last error: a sheet over the wizard repeats it in place.
  const lastWizardErrorRef = useRef("");
  // The enhanced AML block shows the payer form's own interest and source of funds (owner 2026-10-19).
  const [payerAmlSlot, setPayerAmlSlot] = useState<HTMLDivElement | null>(null);
  // "Bearbeiter/in": the staff who may carry out the check (owner 2026-10-19).
  const [amlReviewers, setAmlReviewers] = useState<{ id: string; name: string }[]>([]);
  // Staff set the boxes of section 1 ("Interne Risikoanalyse", "Individuelle
  // Prüfung") themselves while the wizard is open: opening the check again
  // keeps that choice.
  const amlRiskFindingTouchedRef = useRef(false);
  const [documentPreview, setDocumentPreview] = useState<WizardDocumentPreview | null>(null);
  // When the preview last closed: the same Escape reaches the wizard right after (QA 2026-10-30).
  const documentPreviewClosedAtRef = useRef(0);
  // «Изменить подписанные условия?» in the app's own dialog, never the browser's confirm().
  const [signedTermsAsk, setSignedTermsAsk] = useState<{ text: string; resolve: (yes: boolean) => void } | null>(null);
  // One conversion at a time: `busy` is free between its steps.
  const convertInFlightRef = useRef(false);
  /** The lead whose first order the sanctions gate refused: not asked again on a reload. */
  const orderBootstrapRefusedRef = useRef<string | null>(null);
  const [documentPreviewError, setDocumentPreviewError] = useState("");
  // The documents the preview pages through: the list it was opened from.
  const [previewList, setPreviewList] = useState<readonly DocumentItem[] | null>(null);
  // The person whose document data a refused signature names: the banner
  // leads straight to that person's document form (DEV 2026-10-22).
  const [documentPreviewJump, setDocumentPreviewJump] = useState<string | null>(null);
  const [touchedMasterFields, setTouchedMasterFields] = useState<Set<MasterFieldKey>>(
    () => new Set(),
  );
  const [masterValidationAttempted, setMasterValidationAttempted] = useState(false);
  // A field the server refused on the last save (422 with `field`), shown at the field.
  const [serverMasterError, setServerMasterError] = useState<{ field: MasterFieldKey; message: string } | null>(null);
  // A trusted contact the server refused on the last save (422 with `contact_id`), shown at the contact.
  const [serverContactError, setServerContactError] = useState<{ contactId: string; message: string } | null>(null);
  // Why the birth-date picker did not take what was typed (see `onPickerValidation`).
  const [birthDateEntryError, setBirthDateEntryError] = useState<string | null>(null);
  const [orderValidationAttempted, setOrderValidationAttempted] = useState(false);
  const [validationContext, setValidationContext] = useState<ValidationContext | null>(null);
  const hydrated = useRef<string | null>(null);
  const stepNavRef = useRef<HTMLElement | null>(null);
  const stepPanelRef = useRef<HTMLElement | null>(null);
  const stepTabsRef = useRef<HTMLDivElement | null>(null);
  const stepPillRef = useRef<HTMLSpanElement | null>(null);
  const stepPillReadyRef = useRef(false);
  const wizardStateBaseRef = useRef<Record<string, unknown>>({});
  const currentAutosaveSignatureRef = useRef("");
  const lastSavedAutosaveSignatureRef = useRef("");
  // The client's-form answers as last loaded or sent (`withoutUnchangedClientFormAnswers`).
  const knownClientFormAnswersRef = useRef<Record<string, unknown> | null>(null);
  useEffect(() => {
    knownClientFormAnswersRef.current = lead ? clientFormPayloadValues(draftFromLead(lead)) : null;
  }, [lead]);
  const saveQueueRef = useRef<Promise<void>>(Promise.resolve());
  // Saves the lead's pending autosave now (not after the debounce) and waits
  // for the save under way; set below once `persistSnapshot` exists.
  const flushLeadAutosaveRef = useRef<() => Promise<void>>(async () => {});
  const creationKeyRef = useRef(creationKey ?? crypto.randomUUID());
  const clinicalBaselineRef = useRef<PatientClinicalProfile | null>(null);
  const [clinicalAccessDenied, setClinicalAccessDenied] = useState(false);
  const pendingClinicalEditsRef = useRef(new Map<string, { expected_revision: number; operation_id: string; remove_ids?: string }>());
  const loadPatientClinical = useCallback(async (patientId: string) => {
    try {
      const profile = await fetchPatientClinical(patientId);
      clinicalBaselineRef.current = profile;
      setClinicalAccessDenied(false);
      return profile;
    } catch (cause) {
      // An existing patient's record may be closed to this role; a repeat
      // intake then continues without the medical step, from either entry point.
      const repeatIntake = entryPoint === "repeat-patient" || isRepeatIntakeRef.current;
      if (!repeatIntake || !(cause instanceof ApiRequestError) || cause.status !== 403) throw cause;
      setClinicalAccessDenied(true);
      clinicalBaselineRef.current = null;
      return { diagnoses: [], medications: [], examinations: [], procedures: [], verlauf: [], narrative: null, allergien: [], cave: [] } satisfies PatientClinicalProfile;
    }
  }, [entryPoint]);
  const medicalSaveQueueRef = useRef<Promise<void>>(Promise.resolve());
  const stepNavigationInFlightRef = useRef(false);
  const commercialGenerationInFlightRef = useRef(false);
  const reloadVersionRef = useRef(0);
  // Every load of the lead state (reload, documents/commercial refresh) takes
  // a number; a background refresh answered after a newer load started does
  // not write its older lead, quotes or orders over it (QA 2026-10-25, M F-2:
  // «Принято» next to «Смета не соответствует текущему заказу» right after
  // confirming — a refresh begun before the confirmation landed last).
  const stateLoadVersionRef = useRef(0);
  // The lead object alone is written by more loads than those (the lead-only
  // refresh, the cabinet's step-1 merge, the first autosave): every one takes
  // a ticket here and an older answer never replaces a newer one's lead.
  const leadLoadGuardRef = useRef<NewestLoadGuard>(createNewestLoadGuard());
  const lookupSessionVersionRef = useRef(0);
  const commercialLookupUiVersionRef = useRef(0);
  const medicalLookupsRequestRef = useRef<
    Promise<[ProviderSummary[], AllDoctorOption[]]> | null
  >(null);
  const specialtiesRequestRef = useRef<Promise<SpecializationItem[]> | null>(null);
  const agencyServicesRequestRef = useRef<Promise<AgencyServiceItem[]> | null>(null);
  const medicalLookupsLoadedRef = useRef(false);
  const specialtiesLoadedRef = useRef(false);
  const agencyServicesLoadedRef = useRef(false);
  const caseIdRef = useRef<string | null>(null);
  const prospectPatientIdRef = useRef<string | null>(null);
  const prospectMergeOnlyRef = useRef(false);
  const hydrateClinicalDraft = useCallback((value: Draft, profile: PatientClinicalProfile, caseId: string) => (
    prospectMergeOnlyRef.current ? applyPersistedClinicalProfile(value, profile) : mergePatientClinicalDraft(value, profile, caseId)
  ), []);
  const [prospectCandidates, setProspectCandidates] = useState<
    ProspectDuplicateCandidate[] | null
  >(null);
  const [prospectResolutionBusy, setProspectResolutionBusy] = useState(false);
  // Saves of a step-1 dialog (an allergy, a diagnosis, …) that found a
  // duplicate patient wait for staff's choice and are saved after
  // «Привязать» / «Создать нового пациента» (QA 2026-10-25, F-F8).
  const prospectWaitersRef = useRef<((resolved: boolean) => void)[]>([]);
  const resumeConversionRef = useRef(false);
  const convertRef = useRef<() => Promise<void>>(async () => undefined);
  const settleProspectWaiters = useCallback((resolved: boolean) => {
    const waiters = prospectWaitersRef.current;
    prospectWaitersRef.current = [];
    waiters.forEach((waiter) => waiter(resolved));
  }, []);
  useEffect(() => () => settleProspectWaiters(false), [leadId, settleProspectWaiters]);
  const documentPreviewUrlRef = useRef<string | null>(null);
  const lastPersistedLeadIdRef = useRef<string | null>(null);
  const pendingParentProfileLeadRef = useRef<string | null>(null);
  // Service options that were present when the draft was hydrated. Kept so that
  // unchecking a lead-supplied service (one outside the fixed questionnaire options)
  // leaves its row in place instead of removing it and making it unrecoverable.
  const initialServiceOptionsRef = useRef<string[]>([]);
  const commercialFlagRequestVersionRef = useRef<Record<CommercialFlagKey, number>>({
    signed_patient: 0,
    signed_agency: 0,
    prepayment_required: 0,
    prepayment_amount: 0,
    prepayment_due_at: 0,
  });

  useEffect(() => {
    if (
      !open
      || !intakeAsksDiscoverySource(isRepeatIntake)
      || draft?.discoverySource !== "customer_referral"
    ) {
      setReferrerPatients([]);
      setReferrerPatientsLoading(false);
      setReferrerPatientsError("");
      return;
    }

    let active = true;
    setReferrerPatientsLoading(true);
    setReferrerPatientsError("");
    void fetchLeadReferrerPatients(deferredReferrerSearch)
      .then((patients) => {
        if (active) setReferrerPatients(patients);
      })
      .catch(() => {
        if (!active) return;
        setReferrerPatients([]);
        setReferrerPatientsError(tx(
          "Не удалось загрузить список клиентов",
          "Kundenliste konnte nicht geladen werden",
        ));
      })
      .finally(() => {
        if (active) setReferrerPatientsLoading(false);
      });

    return () => {
      active = false;
    };
  }, [deferredReferrerSearch, draft?.discoverySource, isRepeatIntake, open, tx]);

  useEffect(() => {
    if (!open || !trustedContactEditor) {
      setGuardianPatients([]);
      setGuardianPatientsLoading(false);
      setGuardianPatientsError("");
      return;
    }

    let active = true;
    setGuardianPatientsLoading(true);
    setGuardianPatientsError("");
    void fetchLeadGuardianCandidates(deferredGuardianSearch, leadId)
      .then((patients) => {
        if (active) setGuardianPatients(patients);
      })
      .catch(() => {
        if (!active) return;
        setGuardianPatients([]);
        setGuardianPatientsError(tx(
          "Не удалось загрузить список представителей",
          "Vertreterliste konnte nicht geladen werden",
        ));
      })
      .finally(() => {
        if (active) setGuardianPatientsLoading(false);
      });

    return () => {
      active = false;
    };
  }, [deferredGuardianSearch, leadId, open, trustedContactEditor?.id, tx]);
  useEffect(() => {
    setSelectedGuardianCandidate("");
  }, [trustedContactEditor?.id]);
  // DEV QA V-A6: 400 ms after the e-mail of the open contact changes, ask
  // whether it is another person's login. The stored address of a saved
  // contact is not asked about, so opening the editor sends nothing.
  const trustedContactEditorId = trustedContactEditor?.id ?? null;
  const trustedContactEditorEmail = trustedContactEditor?.email ?? "";
  const trustedContactEditorPatientId = trustedContactEditor?.relatedPatientId ?? "";
  useEffect(() => {
    if (!open || !leadId || !trustedContactEditorId) {
      setTrustedContactLoginOwner(null);
      return;
    }
    const check = createContactEmailLoginCheck(
      (email) => checkLeadContactEmail(leadId, email, trustedContactEditorId, trustedContactEditorPatientId || null),
      setTrustedContactLoginOwner,
    );
    const storedEmail = trustedContactsBaseRef.current.find((contact) => contact.id === trustedContactEditorId)?.email;
    check.update(trustedContactEditorEmail, storedEmail);
    return check.cancel;
  }, [leadId, open, trustedContactEditorEmail, trustedContactEditorId, trustedContactEditorPatientId]);
  const selectedSpecializationItems = useMemo(() => {
    const values = new Set(draft?.specialties ?? []);
    return specialties.filter((item) => values.has(specializationValue(item)));
  }, [draft?.specialties, specialties]);

  useEffect(() => {
    if (!open || selectedSpecializationItems.length === 0) {
      setWorkTypesBySpecialization({});
      setWorkTypesLoading(false);
      setWorkTypesError("");
      return;
    }
    if (step !== "order_docs") return;

    let active = true;
    setWorkTypesLoading(true);
    setWorkTypesError("");
    void Promise.all(
      selectedSpecializationItems.map(async (specialization) => {
        const items = await fetchSpecializationWorkTypes(specialization.id);
        return [
          specialization.id,
          items.filter((item) => item.is_active),
        ] as const;
      }),
    )
      .then((groups) => {
        if (active) {
          setWorkTypesBySpecialization(Object.fromEntries(groups));
        }
      })
      .catch((nextError) => {
        if (active) {
          setWorkTypesBySpecialization({});
          setWorkTypesError(errorText(nextError, tx));
        }
      })
      .finally(() => {
        if (active) {
          setWorkTypesLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [open, selectedSpecializationItems, step, tx]);

  useEffect(() => {
    if (!open) return;
    // These catalogues are large and only used by their respective steps.
    // Keep one request per wizard session and load it on first use.
    const sessionVersion = lookupSessionVersionRef.current;
    const isCurrentSession = () => lookupSessionVersionRef.current === sessionVersion;
    const loadSpecialties = () => {
      specialtiesRequestRef.current ??= fetchSpecializations(false, true).catch(() => []);
      return specialtiesRequestRef.current;
    };

    if (step === "request") {
      if (medicalLookupsLoadedRef.current && specialtiesLoadedRef.current) {
        setMedicalLookupsLoading(false);
        return;
      }
      medicalLookupsRequestRef.current ??= Promise.all([
        fetchProviders("/providers?active_only=true&provider_type=medical").catch(() => []),
        fetchAllDoctors().catch(() => []),
      ]);
      setMedicalLookupsLoading(true);
      void Promise.all([medicalLookupsRequestRef.current, loadSpecialties()])
        .then(([[nextProviders, nextAllDoctors], nextSpecialties]) => {
          if (!isCurrentSession()) return;
          setClinicalProviders(nextProviders.filter((item) => item.provider_type === "medical"));
          setAllDoctors(nextAllDoctors);
          setSpecialties(nextSpecialties);
          medicalLookupsLoadedRef.current = true;
          specialtiesLoadedRef.current = true;
        })
        .finally(() => {
          if (isCurrentSession()) setMedicalLookupsLoading(false);
        });
      return;
    }

    if (step === "order_docs") {
      if (specialtiesLoadedRef.current && agencyServicesLoadedRef.current) {
        setCommercialLookupsLoading(false);
        return;
      }
      const uiRequestVersion = commercialLookupUiVersionRef.current + 1;
      commercialLookupUiVersionRef.current = uiRequestVersion;
      agencyServicesRequestRef.current ??= fetchAgencyServices(
        "/agency-services?active_only=true",
        { forceFresh: true },
      ).catch(() => []);
      setCommercialLookupsLoading(true);
      void Promise.all([loadSpecialties(), agencyServicesRequestRef.current])
        .then(([nextSpecialties, nextAgencyServices]) => {
          if (!isCurrentSession()) return;
          setSpecialties(nextSpecialties);
          setAgencyServices(nextAgencyServices.filter((item) => item.is_active));
          specialtiesLoadedRef.current = true;
          agencyServicesLoadedRef.current = true;
        })
        .finally(() => {
          if (
            isCurrentSession()
            && commercialLookupUiVersionRef.current === uiRequestVersion
          ) {
            setCommercialLookupsLoading(false);
          }
        });
    }
  }, [open, step]);
  const selectedWorkTypeIdSet = useMemo(
    () => new Set(draft?.selectedSpecializationWorkTypeIds ?? []),
    [draft?.selectedSpecializationWorkTypeIds],
  );
  const selectedCostEstimateWorkTypes = useMemo(
    () => {
      const uniqueWorkTypes = new Map<string, SpecializationWorkType>();
      for (const specialization of selectedSpecializationItems) {
        for (const item of workTypesBySpecialization[specialization.id] ?? []) {
          if (item.is_active && selectedWorkTypeIdSet.has(item.id)) {
            uniqueWorkTypes.set(item.id, item);
          }
        }
      }
      return [...uniqueWorkTypes.values()].toSorted(
        (left, right) =>
          left.sort_order - right.sort_order ||
          left.code.localeCompare(right.code),
      );
    },
    [
      selectedSpecializationItems,
      selectedWorkTypeIdSet,
      workTypesBySpecialization,
    ],
  );
  // The VKS lists medical work types only; agency services never stand in for them.
  const costEstimateStatus = costEstimateWorkTypeStatus({
    specializationCount: draft?.specialties.length ?? 0,
    availableWorkTypeCount: selectedSpecializationItems.reduce(
      (count, specialization) => count + (workTypesBySpecialization[specialization.id]?.length ?? 0),
      0,
    ),
    selectedWorkTypeCount: selectedCostEstimateWorkTypes.length,
    loading: !workTypesError && (
      workTypesLoading
      || commercialLookupsLoading
      || selectedSpecializationItems.some((specialization) => !(specialization.id in workTypesBySpecialization))
    ),
    failed: Boolean(workTypesError),
  });
  const costEstimateHint = costEstimateWorkTypeHint(costEstimateStatus, tx, COST_ESTIMATE_WORK_TYPES_STEP);
  // § 2 of the framework contract prints the threshold; it is an amount of at least 0 or nothing.
  const costThresholdError = draft && !validCostThresholdInput(draft.costThreshold)
    ? tx(
        "Укажите сумму в евро не меньше 0, например 500 или 1.500,00 — без букв и знака минус",
        "Geben Sie einen Betrag in Euro ab 0 an, z. B. 500 oder 1.500,00 — ohne Buchstaben und Minuszeichen",
      )
    : undefined;
  const selectedSpecializationLabelById = useMemo(
    () => new Map(
      selectedSpecializationItems.map((specialization) => [
        specialization.id,
        lang === "de"
          ? specialization.name_de || specialization.name_en || specialization.name_ru || specialization.code
          : specialization.name_ru || specialization.name_de || specialization.name_en || specialization.code,
      ]),
    ),
    [lang, selectedSpecializationItems],
  );
  const estimatedOutlaysLine = lines.find(isEstimatedOutlaysLine) ?? null;
  const positionTaxProfiles = usePositionTaxProfiles(lines.length > 0);
  const orderServiceLines = useMemo(
    () => lines.filter((line) => !isEstimatedOutlaysLine(line)),
    [lines],
  );
  const orderPositionCount = orderServiceLines.length + selectedCostEstimateWorkTypes.length;

  const showWizardError = useCallback((nextError: unknown) => {
    lastWizardErrorRef.current = errorText(nextError, tx);
    if (isLeadConvertedError(nextError)) {
      // 409 `lead_converted`: the banner says it instead of a generic error.
      setConvertedByServer(true);
      setError("");
      setValidationContext(null);
      if (leadId) void fetchLeadDetail(leadId).then(setLead).catch(() => undefined);
      return;
    }
    const reasons = leadErrorBlockingReasons(nextError);
    if (reasons.length > 0) {
      const firstReason = reasons[0];
      if (!firstReason) return;
      lastWizardErrorRef.current = readinessReasonText(firstReason, tx, false, null);
      setError("");
      setValidationContext({ kind: "server", reasons });
      const targetStep = readinessReasonJumpStep(firstReason);
      setStep(targetStep);
      const targetSubtab = readinessReasonJumpSubtab(firstReason);
      if (targetSubtab) setOrderDocsSubtab(targetSubtab);
      const fieldId = readinessReasonFieldId(firstReason, null);
      if (fieldId) {
        window.requestAnimationFrame(() => document.getElementById(fieldId)?.focus());
      }
      return;
    }
    setValidationContext(null);
    setError(errorText(nextError, tx));
  }, [leadId, tx]);

  const clearServerValidation = useCallback(() => {
    setValidationContext((current) => current?.kind === "server" ? null : current);
  }, []);

  const replaceDocumentPreview = useCallback((nextPreview: WizardDocumentPreview | null) => {
    const currentUrl = documentPreviewUrlRef.current;
    if (currentUrl && currentUrl !== nextPreview?.url) {
      revokeDocumentPreviewObjectUrl(currentUrl);
    }
    documentPreviewUrlRef.current = nextPreview?.url ?? null;
    if (!nextPreview) documentPreviewClosedAtRef.current = Date.now();
    setDocumentPreview(nextPreview);
    setDocumentPreviewError("");
    setDocumentPreviewJump(null);
  }, []);

  useEffect(() => () => {
    if (documentPreviewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
      documentPreviewUrlRef.current = null;
    }
  }, []);

  const reload = useCallback(async (
    hydrateDraft: boolean,
    hydrateCommercial = false,
    readOnly = false,
    keepStep = false,
  ) => {
    if (!leadId) return;
    const reloadVersion = reloadVersionRef.current + 1;
    reloadVersionRef.current = reloadVersion;
    // A reload supersedes every load begun before it: their lead, quotes and
    // orders are not written once it started.
    stateLoadVersionRef.current += 1;
    const leadTicket = leadLoadGuardRef.current.begin();
    const isCurrentReload = () => reloadVersionRef.current === reloadVersion;
    const commercialVersions = { ...commercialFlagRequestVersionRef.current };
    setLoading(true);
    setError("");
    setValidationContext(null);
    replaceDocumentPreview(null);
    try {
      const leadPromise = fetchLeadDetail(leadId);
      const initialDocumentsPromise = fetchDocuments(
        "/documents?lead_id=" + encodeURIComponent(leadId) + "&include_archived_versions=true",
      ).catch(() => []);
      const documentsPromise = leadPromise.then(async (nextLead) => {
        let attachmentImportError: unknown = null;
        let refused: LeadAttachmentImportRefusal[] = [];
        let nextDocuments = await initialDocumentsPromise;
        // A converted lead imports nothing more; a file the import refused is not tried again on every load.
        if (
          !readOnly
          && !isConvertedLead(nextLead)
          && nextLead.attachments?.some((attachment) => !attachment.imported_at && !attachment.import_refused_at)
        ) {
          try {
            const imported = await importLeadAttachments(leadId);
            refused = imported?.refused ?? [];
            nextDocuments = await fetchDocuments(
              "/documents?lead_id=" + encodeURIComponent(leadId) + "&include_archived_versions=true",
            ).catch(() => nextDocuments);
          } catch (nextError) {
            attachmentImportError = nextError;
          }
        }
        if (isConvertedLead(nextLead)) nextDocuments = await addConvertedLeadOrderDocuments(leadId, nextDocuments);
        return { attachmentImportError, documents: nextDocuments, refused };
      });
      const leadOrdersPath = "/orders?lead_id=" + encodeURIComponent(leadId);
      const ordersPromise = Promise.all([
        leadPromise,
        fetchOrders(leadOrdersPath).catch(() => []),
      ]).then(async ([orderLead, existingOrders]) => {
          if (
            readOnly
            ||
            existingOrders.length > 0
            || !["new", "in_progress", "qualified"].includes(orderLead.qualification_status)
            // A confirmed sanctions match refuses every order (409): the banner
            // says so, the wizard does not ask again (release QA E F-6).
            || (orderLead.readiness?.blocking_reasons ?? []).includes(SANCTIONS_CONFIRMED_REASON)
            || orderBootstrapRefusedRef.current === leadId
          ) {
            return { bootstrapError: null, orders: existingOrders };
          }
          try {
            await createOrder({ source_lead_id: leadId });
            return {
              bootstrapError: null,
              orders: await fetchOrders(leadOrdersPath),
            };
          } catch (bootstrapError) {
            // A sanctions or country block has its own banner.
            if (isSanctionsGateError(bootstrapError)) {
              orderBootstrapRefusedRef.current = leadId;
              return { bootstrapError: null, orders: existingOrders };
            }
            return { bootstrapError, orders: existingOrders };
          }
        });

      const [
        nextLead,
        nextDocumentState,
        nextCases,
        nextContracts,
        nextOrderState,
        nextQuotes,
      ] = await Promise.all([
        leadPromise,
        documentsPromise,
        fetchCases("/cases?lead_id=" + encodeURIComponent(leadId)).catch(() => []),
        leadPromise.then(fetchWizardContracts).catch(() => []),
        ordersPromise,
        fetchQuotes("/quotes?lead_id=" + encodeURIComponent(leadId)).catch(() => []),
      ]);
      if (!isCurrentReload()) return;
      const nextOrders = nextOrderState.orders;
      setDocuments(nextDocumentState.documents);
      setAttachmentImportRefused(nextDocumentState.refused);
      if (nextDocumentState.attachmentImportError) {
        setError(
          `${tx("Не удалось импортировать файлы опросника", "Fragebogendateien konnten nicht importiert werden")}: ${errorText(nextDocumentState.attachmentImportError, tx)}`,
        );
      }
      if (nextOrderState.bootstrapError) {
        // A patient manager sees only its own orders (owner 2026-12-09, QA
        // T2-39): the order another manager prepares is refused.
        const foreignOrder =
          nextOrderState.bootstrapError instanceof ApiRequestError
          && nextOrderState.bootstrapError.code === "lead_order_of_another_manager";
        setError(
          foreignOrder
            ? tx(
                "Заказ этого обращения ведёт другой менеджер: услуги и смета вам недоступны.",
                "Den Auftrag dieser Anfrage führt ein anderer Patientenmanager: Leistungen und KV sind für Sie nicht zugänglich.",
              )
            : `${tx("Не удалось создать заказ для лида", "Auftrag für den Lead konnte nicht erstellt werden")}: ${errorText(nextOrderState.bootstrapError, tx)}`,
        );
      }
      const nextOrder = nextOrders[0] ?? null;
      const prospectId = nextLead.intake_model === "patient_first"
        ? nextLead.prospect_patient_id
        : null;
      const prospectCaseId = nextLead.intake_model === "patient_first"
        ? nextLead.prospect_case_id
        : null;
      const nextCase = prospectCaseId
        ? { id: prospectCaseId } as CaseListItem
        : nextCases[0] as CaseListItem | undefined;
      // The patient's record could not be read: a section saved now would replace what it holds.
      let clinicalLoadFailed = false;
      const [nextCaseDetail, nextOrderDetail, prospectClinical] = await Promise.all([
        nextCase && hydrateDraft
          ? fetchCaseDetail(nextCase.id).catch(() => null)
          : Promise.resolve(null),
        nextOrder && (hydrateDraft || hydrateCommercial)
          ? fetchOrder(nextOrder.id).catch(() => null)
          : Promise.resolve(null),
        prospectId && hydrateDraft
          ? loadPatientClinical(prospectId).catch(() => {
            clinicalLoadFailed = true;
            return null;
          })
          : Promise.resolve(null),
      ]);
      if (!isCurrentReload()) return;
      if (hydrateDraft) {
        clinicalLoadFailedRef.current = clinicalLoadFailed;
        setClinicalLoadFailed(clinicalLoadFailed);
      }
      const paymentQuote = nextOrder
        ? nextQuotes.find((item) => item.order_id === nextOrder.id)
        : nextQuotes[0];
      const storedCommercialDraft = storedCommercialDraftFromLead(nextLead);
      const storedLeadDraft = draftFromLead(nextLead);
      const leadDraft: Draft = {
        ...storedLeadDraft,
        programDateFrom: storedLeadDraft.programDateFrom || nextOrder?.date_from || "",
        programDateTo: storedLeadDraft.programDateTo || nextOrder?.date_to || "",
      };
      const caseDraft: Draft = {
        ...leadDraft,
        concern: nextCaseDetail?.hauptanfragegrund || leadDraft.concern,
        referrer: nextCaseDetail?.zuweiser || leadDraft.referrer,
      };
      prospectMergeOnlyRef.current = nextLead.prospect_patient_lifecycle === "active" || nextLead.prospect_patient_lifecycle === "inactive";
      // The lead's text stands in for an anamnesis only while the record has none: a newer one
      // written on the patient card is never replaced by it (QA 2026-10-30).
      const leadOwnNarrative = Object.keys(recordFromUnknown(recordFromUnknown(nextLead.wizard_state?.["clinical_draft"])["narrative"])).length > 0;
      const recordDraft = prospectClinical?.narrative && !leadOwnNarrative ? { ...caseDraft, narrative: null } : caseDraft;
      const nextDraft = prospectClinical && prospectCaseId
        ? hydrateClinicalDraft(recordDraft, prospectClinical, prospectCaseId)
        : caseDraft;
      // A refresh of the open wizard stays on its step; opening a lead starts at step 1.
      const nextStep: StepId = keepStep && hydrated.current === leadId
        ? currentStepRef.current
        : "client";
      const nextLines = preferPersistedCommercialLines(
        storedCommercialDraft?.lines ?? [],
        nextOrderDetail?.leistungen,
        storedCommercialDraft?.savedAt ?? null,
        nextOrderDetail?.updated_at ?? null,
      );
      const nextPrepayment = nextOrder
        ? Boolean(nextOrder.prepayment_required)
        : storedCommercialDraft?.prepayment ?? false;
      const nextPrepaymentAmount = nextOrder?.prepayment_amount != null
        ? moneyInputText(nextOrder.prepayment_amount)
        : storedCommercialDraft?.prepaymentAmount
          || (nextPrepayment && paymentQuote ? moneyInputText(paymentQuote.total_gross) : "");
      const nextPaidAmount = paymentQuote
        ? String(paymentQuote.paid_amount ?? "")
        : "";

      if (leadLoadGuardRef.current.claim(leadTicket)) setLead(nextLead);
      setCases(nextCase ? [nextCase] : nextCases as CaseListItem[]);
      caseIdRef.current = nextCase?.id ?? null;
      prospectPatientIdRef.current = prospectId ?? null;
      prospectMergeOnlyRef.current = nextLead.prospect_patient_lifecycle === "active"
        || nextLead.prospect_patient_lifecycle === "inactive";
      setContracts(nextContracts);
      setOrders(nextOrders);
      setQuotes(nextQuotes);
      wizardStateBaseRef.current = nextLead.wizard_state ?? {};
      if (hydrateDraft || hydrated.current !== leadId) {
        hydrated.current = leadId;
        lastPersistedLeadIdRef.current = leadId;
        setDraft(nextDraft);
        setTrustedContactsBase(trustedContactsPayload(
          storedTrustedContactDrafts(nextLead.trusted_contacts, nextDraft.trustedContacts),
        ));
        lastSentTrustedContactsRef.current = null;
        savedMinorRef.current = isMinor(nextDraft.birthDate, new Date());
        initialServiceOptionsRef.current = nextDraft.serviceNeeds;
        setStep(nextStep);
        if (!keepStep) setOrderDocsSubtab(initialOrderDocsSubtab(nextLead.wizard_state?.["step"]));
        setTouchedMasterFields(new Set());
        setMasterValidationAttempted(false);
        setServerMasterError(null);
        setBirthDateEntryError(null);
        setOrderValidationAttempted(false);
            setValidationContext(null);
      }
      if (hydrateDraft || hydrateCommercial) {
        setLines(nextLines);
        setPersistedOrderLeistungen(nextOrderDetail?.leistungen);
        if (commercialVersions.prepayment_required === commercialFlagRequestVersionRef.current.prepayment_required) setPrepayment(nextPrepayment);
        if (commercialVersions.prepayment_amount === commercialFlagRequestVersionRef.current.prepayment_amount) setPrepaymentAmount(nextPrepaymentAmount);
        if (commercialVersions.prepayment_due_at === commercialFlagRequestVersionRef.current.prepayment_due_at) setPrepaymentDeadline(localDeadline(nextOrder?.prepayment_due_at));
        if (commercialVersions.signed_patient === commercialFlagRequestVersionRef.current.signed_patient) setSignedPatient(Boolean(nextOrder?.signed_patient));
        if (commercialVersions.signed_agency === commercialFlagRequestVersionRef.current.signed_agency) setSignedAgency(Boolean(nextOrder?.signed_agency));
        setPaidAmount(nextPaidAmount);
      }
      if (hydrateDraft) {
        const signature = autosaveSnapshotSignature({
          draft: nextDraft,
          lines: nextLines,
          paidAmount: nextPaidAmount,
          prepayment: nextPrepayment,
          prepaymentAmount: nextPrepaymentAmount,
          step: nextStep,
        });
        currentAutosaveSignatureRef.current = signature;
        lastSavedAutosaveSignatureRef.current = signature;
        setAutosaveError("");
        setAutosaveStatus("saved");
      }
      return nextLead;
    } catch (nextError) {
      if (isCurrentReload()) showWizardError(nextError);
    } finally {
      if (isCurrentReload()) setLoading(false);
    }
  }, [hydrateClinicalDraft, leadId, loadPatientClinical, replaceDocumentPreview, showWizardError, tx]);

  const refreshLeadState = useCallback(async () => {
    if (!leadId) return null;
    const ticket = leadLoadGuardRef.current.begin();
    const nextLead = await fetchLeadDetail(leadId);
    if (hydrated.current === leadId && leadLoadGuardRef.current.claim(ticket)) {
      setLead(nextLead);
    }
    return nextLead;
  }, [leadId]);

  const refreshDocumentsState = useCallback(async () => {
    if (!leadId) return;
    const loadVersion = ++stateLoadVersionRef.current;
    const leadTicket = leadLoadGuardRef.current.begin();
    const commercialVersions = { ...commercialFlagRequestVersionRef.current };
    const [nextLead, leadDocuments, nextOrders] = await Promise.all([
      fetchLeadDetail(leadId),
      fetchDocuments("/documents?lead_id=" + encodeURIComponent(leadId) + "&include_archived_versions=true"),
      fetchOrders("/orders?lead_id=" + encodeURIComponent(leadId)).catch(() => null),
      patientReview.refresh(),
    ]);
    const nextDocuments = isConvertedLead(nextLead)
      ? await addConvertedLeadOrderDocuments(leadId, leadDocuments, nextOrders)
      : leadDocuments;
    // A paper or electronic signature also signs the framework contract or the
    // order on the server: their chips follow without reopening the wizard
    // (QA 2026-10-11 C-07).
    const nextContracts = await fetchWizardContracts(nextLead).catch(() => null);
    if (hydrated.current !== leadId) return;
    if (stateLoadVersionRef.current !== loadVersion) return;
    if (leadLoadGuardRef.current.claim(leadTicket)) setLead(nextLead);
    setDocuments(nextDocuments);
    if (nextContracts) setContracts(nextContracts);
    if (nextOrders) {
      setOrders(nextOrders);
      const nextOrder = nextOrders[0] ?? null;
      if (commercialVersions.signed_patient === commercialFlagRequestVersionRef.current.signed_patient) setSignedPatient(Boolean(nextOrder?.signed_patient));
      if (commercialVersions.signed_agency === commercialFlagRequestVersionRef.current.signed_agency) setSignedAgency(Boolean(nextOrder?.signed_agency));
    }
  }, [leadId, patientReview.refresh]);

  // Patient portal (owner decision 2026-10-03): the patient's step-1 changes
  // are taken into fields staff have not edited since the last load.
  const step1PortalLeadRef = useRef<LeadDetail | null>(null);
  useEffect(() => {
    step1PortalLeadRef.current = lead;
  }, [lead]);
  useEffect(() => {
    trustedContactsBaseRef.current = trustedContactsBase;
  }, [trustedContactsBase]);
  // `keys`: the draft fields taken over (the patient's step-1 fields by default).
  const mergeCabinetChanges = useCallback(async (keys?: readonly string[]) => {
    if (!leadId) return;
    // A save under way reaches the server first, so the fresh lead knows it.
    await saveQueueRef.current;
    clearApiCache(`/leads/${leadId}`);
    const ticket = leadLoadGuardRef.current.begin();
    const fresh = await fetchLeadDetail(leadId).catch(() => null);
    if (!fresh || hydrated.current !== leadId) return;
    // An older lead than the one shown would merge stale cabinet values back.
    if (!leadLoadGuardRef.current.claim(ticket)) return;
    const previous = step1PortalLeadRef.current;
    const next = draftFromLead(fresh);
    if (previous) {
      const base = draftFromLead(previous);
      setDraft((current) => (current ? mergePatientUpdates(current, base, next, keys) ?? current : current));
    }
    // The cabinet changes trusted contacts too (a second parent, a corrected
    // name): they replace the contacts staff have not edited.
    const freshContacts = storedTrustedContactDrafts(fresh.trusted_contacts, next.trustedContacts);
    const storedContacts = trustedContactsBaseRef.current;
    setTrustedContactsBase(trustedContactsPayload(freshContacts));
    lastSentTrustedContactsRef.current = null;
    setDraft((current) => {
      if (!current) return current;
      const merged = mergeTrustedContacts(current.trustedContacts, storedContacts, freshContacts);
      return JSON.stringify(merged) === JSON.stringify(current.trustedContacts)
        ? current
        : { ...current, trustedContacts: merged };
    });
    setLead(fresh);
  }, [leadId]);
  const mergePatientStep1 = useCallback(
    () => mergeCabinetChanges([...Object.keys(PORTAL_FIELD_BY_DRAFT_KEY), ...CLIENT_FORM_SERVICE_DRAFT_KEYS]),
    [mergeCabinetChanges],
  );
  const step1Portal = useLeadStep1Portal({ leadId, open, onPatientDataChanged: mergePatientStep1 });
  // Who entered each part of the client's form: staff's own entries are not the patient's (owner 2026-10-30).
  const portalMarkerKinds = useMemo(() => step1Portal.intake?.marker_kinds ?? {}, [step1Portal.intake]);
  /** The reason the lead wrote in the cabinet (trigger flow 13.1); "" without one or without medical access. */
  const patientRequestReason = step1Portal.intake?.request_reason?.text.trim() ?? "";
  // Who signs and pays (for a minor the legal representatives): shown on Step 3
  // and used by the GwG sheet buttons on Step 4B and signing tracker on Step 5.
  const complianceStepActive = step === "payer_compliance" || step === "order_docs" || step === "signing_release";
  const identification = useLeadIdentificationStatus(
    open && complianceStepActive ? leadId : null,
    documents,
    payer.data?.declaration?.updated_at ?? null,
    representationVersion,
  );
  // Trigger flow 2026-10-07: points, level, blocks and staff decisions of the lead's risk assessment.
  const risk = useLeadRiskAssessment(open && complianceStepActive ? leadId : null, enhancedCheckVersion);
  // The acting representatives' citizenships and residence count for the
  // enhanced check like the payer's (QA 2026-11-10: T1 fired on a Betreuerin's
  // Iranian citizenship, the EDD form said «Betroffener Drittstaat —»). A
  // minor's parent who neither pays nor receives the invoices does not count
  // (owner 2026-11-02): the server lists that parent as uncounted.
  const uncountedParentIds = useMemo(
    () => new Set((risk.assessment?.uncounted_parents ?? []).map((parent) => parent.representative_id)),
    [risk.assessment],
  );
  // On every step, before the assessment is loaded, the parent's role decides it too.
  const payerDeclarationForRisk = payer.data ? payer.data.declaration ?? null : undefined;
  const representativeAmlCountries = useMemo(() => {
    const intake = step1Portal.intake && step1Portal.intake.lead_id === leadId ? step1Portal.intake : null;
    const representation = intake?.representation;
    const minor = Boolean(representation && representation.custody !== null);
    return (representation?.representatives ?? [])
      .filter((person) => person.slot !== null && !uncountedParentIds.has(person.id))
      .filter((person) => representativeCountsForRisk(person.id, minor, intake ? intake.billing ?? null : undefined, payerDeclarationForRisk, person) !== false)
      .flatMap((person) => [...person.citizenships, ...(person.country ? [person.country] : [])]);
  }, [step1Portal.intake, leadId, uncountedParentIds, payerDeclarationForRisk]);
  // A decision or a request of block D lifts the risk hold of the payer link: its panel follows.
  const riskPayerLinkKey = risk.assessment
    ? [risk.assessment.level, risk.assessment.status, risk.assessment.requested_blocks.join("")].join("|")
    : "";
  // The follow-up blocks the lead is asked: "Данные от пациента" leaves out the unasked questions.
  const riskAskedBlocks = useMemo(() => {
    const assessment = risk.assessment;
    if (!assessment) return [];
    return [...new Set([...assessment.blocks.filter((block) => block.open).map((block) => block.key), ...assessment.requested_blocks])];
  }, [risk.assessment]);
  const reloadPayerLink = payerLink.reload;
  useEffect(() => {
    if (riskPayerLinkKey) void reloadPayerLink();
  }, [riskPayerLinkKey, reloadPayerLink]);
  // «Принято к сведению» for a parent who is not counted lifts its entry of
  // «Что осталось заполнить» (QA 2026-11-10, C-F4): the readiness follows the click.
  const acknowledgedParentsKey = (risk.assessment?.uncounted_parents ?? [])
    .filter((parent) => parent.acknowledged_at)
    .map((parent) => `${parent.representative_id}:${parent.acknowledged_at}`)
    .join("|");
  useEffect(() => {
    if (acknowledgedParentsKey) void refreshLeadState();
  }, [acknowledgedParentsKey, refreshLeadState]);
  // A level of 2 or more requires the enhanced check: "Начать оценку", a
  // restart or a decision changes it at once, not only after reopening the
  // wizard (QA 2026-10-10).
  const riskEnhancedCheckKey = risk.assessment
    ? [risk.assessment.started_at ?? "", risk.assessment.level, risk.assessment.status ?? "", risk.assessment.decisions.length].join("|")
    : "";
  const riskEnhancedCheckKeyRef = useRef("");
  useEffect(() => {
    const previous = riskEnhancedCheckKeyRef.current;
    riskEnhancedCheckKeyRef.current = riskEnhancedCheckKey;
    // The first load of the assessment comes with the enhanced check's own load.
    if (previous && riskEnhancedCheckKey && previous !== riskEnhancedCheckKey) void reloadEnhancedCheck();
  }, [riskEnhancedCheckKey, reloadEnhancedCheck]);
  const canReviewPortalUploads = Boolean(step1Portal.intake?.can_review_uploads);
  // The patient form is filled from the sent request, or — staff enter the data
  // themselves and nothing was sent — from the data GMED recorded (owner decision 2026-10-23).
  const selfDisclosureIntake = step1Portal.intake ? { ...step1Portal.intake, fill_mode: step1Portal.mode } : step1Portal.intake;
  const leadRequestSent = leadSelfDisclosureAvailable(selfDisclosureIntake);
  const leadFormUnavailableHint = leadSelfDisclosureUnavailableHint(selfDisclosureIntake, tx);
  const leadFormSourceNote = leadSelfDisclosureSourceNote(selfDisclosureIntake, tx);
  // Owner decision 2026-10-23, decided by the server: required in a new
  // patient's first onboarding, optional for a repeat order.
  // A converted lead's readiness is the patient's (a repeat order): it says
  // nothing about the finished request (release QA 2026-11-30).
  const selfDisclosureRequirement = leadConverted ? null : leadSelfDisclosureRequirement(lead?.readiness.checks);
  const patientUploadDocuments = useMemo(() => {
    const ids = new Set(step1Portal.intake?.uploads.map((upload) => upload.document_id) ?? []);
    return documents.filter((item) => ids.has(item.id) && !item.file_deleted_at && item.has_stored_file !== false);
  }, [documents, step1Portal.intake]);
  const reloadStep1PortalState = step1Portal.reload;
  const reloadStep1Portal = useCallback(() => {
    void reloadStep1PortalState();
  }, [reloadStep1PortalState]);
  // The client's form in a dialog of the wizard (owner decision 2026-10-29):
  // staff fill in everything the client fills in, without another browser tab.
  const [clientForm, setClientForm] = useState<{ open: boolean; step: ClientFormStepId; version: number }>(
    { open: false, step: "person", version: 0 },
  );
  const canEditClientForm = Boolean(leadId) && canEditPayerLink && !leadConverted;
  const openClientForm = useCallback((formStep: ClientFormStepId) => {
    // The wizard's own pending entry reaches the server first: the form shows it.
    // The lead read after it is the base the close compares with: a field staff saved in the
    // wizard and then changed in the form takes the form's value (QA 2026-10-30).
    void flushLeadAutosaveRef.current()
      .then(() => refreshLeadState())
      .catch(() => undefined)
      .then(() => setClientForm((current) => ({ open: true, step: formStep, version: current.version + 1 })));
  }, [refreshLeadState]);
  const clientFormEdit = useMemo(
    () => (canEditClientForm ? { open: openClientForm, tx } : null),
    [canEditClientForm, openClientForm, tx],
  );
  const reloadIdentification = identification.reload;
  const clientFormClosedAtRef = useRef(0);
  const closeClientForm = useCallback(() => {
    clientFormClosedAtRef.current = Date.now();
    setClientForm((current) => ({ ...current, open: false }));
    // What staff entered shows in the wizard's read-only blocks and its untouched fields.
    void reloadStep1PortalState();
    void reloadPayer();
    void reloadIdentification();
    void mergeCabinetChanges([...Object.keys(PORTAL_FIELD_BY_DRAFT_KEY), ...CLIENT_FORM_SERVICE_DRAFT_KEYS])
      // After the merge: it compares with the lead as it was, which this read replaces.
      .then(() => refreshDocumentsState())
      .catch(() => undefined);
  }, [mergeCabinetChanges, reloadIdentification, refreshDocumentsState, reloadPayer, reloadStep1PortalState]);
  // A save that changed the contacts or the lead's age changes who represents the lead.
  useEffect(() => {
    if (representationVersion > 0) void reloadStep1PortalState();
  }, [representationVersion, reloadStep1PortalState]);
  // A new parent's card is on file after the autosave: its address, birth data
  // and citizenships are written then, as the saved card's form would.
  const pendingDetailsRepresentation = step1Portal.intake && step1Portal.intake.lead_id === leadId
    ? step1Portal.intake.representation
    : null;
  const applyStep1Representation = step1Portal.applyRepresentation;
  const autosaveSettled = autosaveStatus !== "dirty" && autosaveStatus !== "saving";
  useEffect(() => {
    const pending = pendingRepresentativeDetailsRef.current;
    if (!leadId || !pendingDetailsRepresentation || !autosaveSettled || pending.size === 0) return;
    const ready = pendingRepresentativeDetailsReady(pending, pendingDetailsRepresentation.representatives);
    for (const person of pendingDetailsRepresentation.representatives) pending.delete(person.id);
    for (const item of ready) {
      void updateLeadRepresentativeDetails(leadId, item.id, item.values, item.base).then(
        (representation) => applyStep1Representation(representation),
        (cause) => setError(errorText(cause, tx)),
      );
    }
  }, [leadId, pendingDetailsRepresentation, autosaveSettled, pendingRepresentativeDetailsVersion, applyStep1Representation, tx]);
  // The role of a parent: the recipient and the payer the server stores, read
  // back so the row and the dialog show what the screening follows.
  const applyParentBillingRole = useCallback((contactId: string, role: ParentBillingRole) => {
    if (!leadId) return Promise.resolve();
    return saveLeadParentBillingRole(leadId, contactId, parentBillingRoleBody(role)).then(
      () => {
        void reloadPayer();
        void reloadStep1PortalState();
      },
      (cause: unknown) => {
        setServerContactError({ contactId, message: parentBillingRoleErrorText(cause, tx) ?? errorText(cause, tx) });
        void reloadPayer();
        void reloadStep1PortalState();
      },
    );
  }, [leadId, reloadPayer, reloadStep1PortalState, tx]);
  // A new parent picked from another lead gets that lead's identity document once on file.
  useEffect(() => {
    const pending = pendingRepresentativeDocumentsRef.current;
    if (!leadId || !pendingDetailsRepresentation || !autosaveSettled || pending.size === 0) return;
    for (const person of pendingDetailsRepresentation.representatives) {
      const document = pending.get(person.id);
      if (!document) continue;
      pending.delete(person.id);
      void saveRepresentativeIdentityDocumentData(leadId, person.id, document).then(
        () => void reloadStep1PortalState(),
        (cause: unknown) => setServerContactError({ contactId: person.id, message: errorText(cause, tx) }),
      );
    }
  }, [leadId, pendingDetailsRepresentation, autosaveSettled, pendingBillingRolesVersion, reloadStep1PortalState, tx]);
  // A new parent gets the chosen role once the autosave has created it.
  useEffect(() => {
    const pending = pendingBillingRolesRef.current;
    if (!leadId || !pendingDetailsRepresentation || !autosaveSettled || pending.size === 0) return;
    for (const person of pendingDetailsRepresentation.representatives) {
      const role = pending.get(person.id);
      if (!role) continue;
      pending.delete(person.id);
      void applyParentBillingRole(person.id, role);
    }
  }, [leadId, pendingDetailsRepresentation, autosaveSettled, pendingBillingRolesVersion, applyParentBillingRole]);
  useEffect(() => {
    wizardStateBaseRef.current = { ...wizardStateBaseRef.current, step1_fill_mode: step1Portal.mode };
  }, [step1Portal.mode]);

  // Files added from the patient card or the documents page while the wizard
  // was open show up when navigating across steps.
  useEffect(() => {
    if (step !== "request" && step !== "payer_compliance" && step !== "order_docs" && step !== "signing_release") return;
    void refreshDocumentsState().catch(() => {});
  }, [step, refreshDocumentsState]);

  const refreshCommercialState = useCallback(async () => {
    if (!leadId) return [];
    const targetLeadId = leadId;
    const loadVersion = ++stateLoadVersionRef.current;
    const leadTicket = leadLoadGuardRef.current.begin();
    const signatureVersions = { ...commercialFlagRequestVersionRef.current };
    const leadPromise = fetchLeadDetail(targetLeadId);
    const [nextLead, leadDocuments, nextContracts, nextOrders, nextQuotes] = await Promise.all([
      leadPromise,
      fetchDocuments(`/documents?lead_id=${encodeURIComponent(targetLeadId)}&include_archived_versions=true`),
      leadPromise.then(fetchWizardContracts),
      fetchOrders(`/orders?lead_id=${encodeURIComponent(targetLeadId)}`),
      fetchQuotes(`/quotes?lead_id=${encodeURIComponent(targetLeadId)}`),
    ]);
    const nextDocuments = isConvertedLead(nextLead)
      ? await addConvertedLeadOrderDocuments(targetLeadId, leadDocuments, nextOrders)
      : leadDocuments;
    if (hydrated.current !== targetLeadId) return [];
    // A newer load is on its way: its state wins; the caller still gets the documents.
    if (stateLoadVersionRef.current !== loadVersion) return nextDocuments;
    if (leadLoadGuardRef.current.claim(leadTicket)) setLead(nextLead);
    setDocuments(nextDocuments);
    setContracts(nextContracts);
    setOrders(nextOrders);
    setQuotes(nextQuotes);
    const nextOrder = nextOrders[0];
    const nextOrderId = nextOrder?.id;
    if (prospectMergeOnlyRef.current && nextOrder) {
      if (signatureVersions.signed_patient === commercialFlagRequestVersionRef.current.signed_patient) setSignedPatient(Boolean(nextOrder.signed_patient));
      if (signatureVersions.signed_agency === commercialFlagRequestVersionRef.current.signed_agency) setSignedAgency(Boolean(nextOrder.signed_agency));
    }
    if (nextOrder) {
      if (signatureVersions.prepayment_required === commercialFlagRequestVersionRef.current.prepayment_required) setPrepayment(Boolean(nextOrder.prepayment_required));
      if (signatureVersions.prepayment_amount === commercialFlagRequestVersionRef.current.prepayment_amount) setPrepaymentAmount(moneyInputText(nextOrder.prepayment_amount));
      if (signatureVersions.prepayment_due_at === commercialFlagRequestVersionRef.current.prepayment_due_at) setPrepaymentDeadline(localDeadline(nextOrder.prepayment_due_at));
    }
    const nextQuote = nextQuotes.find((item) => !nextOrderId || item.order_id === nextOrderId);
    setPaidAmount(nextQuote ? String(nextQuote.paid_amount ?? "") : "");
    return nextDocuments;
  }, [leadId]);

  useDebouncedRealtimeSubscription(["lead.payment_status_changed"], (_event, events) => {
    if (!open || !leadId || !events.some((event) => event.entity_id === leadId)) return;
    clearApiCache("/quotes");
    clearApiCache("/orders");
    clearApiCache(`/leads/${leadId}`);
    void refreshCommercialState().catch(() => undefined);
  }, 250);

  useRealtimeSubscription([LEAD_PURGED_EVENT], (event) => {
    if (open && isLeadPurgedEvent(event, leadId)) setPurgedByRetention(true);
  });
  // The deletion warning (the countdown in the header) and the 18th birthday
  // (the parents' access) change the lead behind the wizard: read it again.
  useDebouncedRealtimeSubscription(LEAD_TIME_REFRESH_EVENTS, (_event, events) => {
    if (!open || !leadId || !touchesLeadTimeState(events, leadId)) return;
    clearApiCache(`/leads/${leadId}`);
    void refreshLeadState().catch(() => undefined);
  }, 250);

  useEffect(() => {
    if (!open || !createMode || leadId || hydrated.current === "__new__") return;

    const nextDraft = existingPatient
      ? draftFromExistingPatient(existingPatient)
      : blankDraft();
    const signature = autosaveSnapshotSignature({
      draft: nextDraft,
      lines: [],
      paidAmount: "",
      prepayment: false,
      prepaymentAmount: "",
      step: "client",
    });

    hydrated.current = "__new__";
    setLead(null);
    setDraft(nextDraft);
    setPrefilledFromSource(null);
    sourcePersonNameRef.current = null;
    setTrustedContactsBase([]);
    setNewLeadCustody("");
    lastSentTrustedContactsRef.current = null;
    savedMinorRef.current = false;
    setStep("client");
    setOrderDocsSubtab("services");
    setDocuments([]);
    setCases([]);
    setContracts([]);
    setOrders([]);
    setQuotes([]);
    setSpecialties([]);
    setWorkTypesBySpecialization({});
    setWorkTypesLoading(false);
    setWorkTypesError("");
    setAgencyServices([]);
    setClinicalProviders([]);
    setAllDoctors([]);
    setMedicalLookupsLoading(false);
    setCommercialLookupsLoading(false);
    setLines([]);
    setPrepayment(false);
    setPrepaymentAmount("");
    setPrepaymentDeadline("");
    setSignedPatient(false);
    setSignedAgency(false);
    setPaidAmount("");
    setLoading(false);
    setError("");
    setCommercialDocumentErrors({});
    setCommercialQuoteError("");
    setAutosaveError("");
    setAutosaveStatus("idle");
    setTouchedMasterFields(new Set());
    setMasterValidationAttempted(false);
    setServerMasterError(null);
    setBirthDateEntryError(null);
    setOrderValidationAttempted(false);
    setValidationContext(null);
    wizardStateBaseRef.current = {};
    currentAutosaveSignatureRef.current = signature;
    lastSavedAutosaveSignatureRef.current = signature;
    caseIdRef.current = null;
    prospectPatientIdRef.current = null;
    prospectMergeOnlyRef.current = false;
    clinicalBaselineRef.current = null;
    pendingClinicalEditsRef.current.clear();
    setClinicalAccessDenied(false);
    initialServiceOptionsRef.current = [];
  }, [createMode, existingPatient, leadId, open]);

  // «Новая заявка для этого человека»: the name and contact data the frontend
  // already holds about the relation / contact seed the empty step-1 fields, so
  // staff see whom the request is for before the first save; the server merges
  // the rest (birth date, citizenships, identity document) at creation.
  useEffect(() => {
    if (!open || !createMode || leadId || !sourcePerson) return;
    let active = true;
    const run = async () => {
      if ("patient_id" in sourcePerson) {
        const [patient, relations] = await Promise.all([
          apiFetch<PatientDetail>(`/patients/${sourcePerson.patient_id}`),
          apiFetch<RelationItem[]>(`/patients/${sourcePerson.patient_id}/relations`),
        ]);
        const relation = relations.find((item) => item.id === sourcePerson.relation_id);
        return {
          name: [patient.first_name, patient.last_name].filter(Boolean).join(" ").trim(),
          seed: relation ? seedFromPatientRelation(relation) : null,
        };
      }
      const [child, childPortal] = await Promise.all([
        fetchLeadDetail(sourcePerson.lead_id),
        // The representative on file holds the address, birth date and
        // citizenships staff should see before the lead exists (M F-7).
        fetchLeadPortalIntake(sourcePerson.lead_id).catch(() => null),
      ]);
      const contact = child.trusted_contacts?.find((item) => item.id === sourcePerson.contact_id);
      const representative = childPortal?.representation?.representatives
        .find((item) => item.id === sourcePerson.contact_id) ?? null;
      return {
        name: [child.first_name, child.last_name].filter(Boolean).join(" ").trim(),
        seed: contact ? seedFromTrustedContact(contact, representative) : null,
      };
    };
    void run()
      .then(({ name, seed }) => {
        if (!active || hydrated.current !== "__new__") return;
        sourcePersonNameRef.current = name || null;
        if (seed) setDraft((current) => current ? fillMissingFromSeed(current, seed) : current);
      })
      .catch(() => undefined);
    return () => { active = false; };
  }, [createMode, leadId, open, sourcePerson]);

  // A minor's repeat intake: the parents of the patient record are shown
  // before the request exists, under the relation ids the server takes them
  // over with, so staff do not add them again (QA 2026-11-11, F2).
  useEffect(() => {
    if (!open || !createMode || leadId || !existingPatient?.id) return;
    if (!isMinor(existingPatient.birth_date?.trim() ?? "", new Date())) return;
    let active = true;
    void apiFetch<PatientRelationForContact[]>(`/patients/${existingPatient.id}/relations`)
      .then((relations) => {
        if (!active || hydrated.current !== "__new__") return;
        const parents = repeatIntakeParentContacts(relations);
        if (parents.length === 0) return;
        const snapshot = autosaveSnapshotRef.current;
        if (snapshot && snapshot.draft.trustedContacts.length === 0) {
          const baseline = untouchedPrefillSignature(
            snapshot,
            lastSavedAutosaveSignatureRef.current,
            (current) => ({ ...current, trustedContacts: parents }),
          );
          if (baseline !== null) lastSavedAutosaveSignatureRef.current = baseline;
        }
        setDraft((current) => current && current.trustedContacts.length === 0
          ? { ...current, trustedContacts: parents }
          : current);
      })
      .catch(() => undefined);
    return () => { active = false; };
  }, [createMode, existingPatient?.id, existingPatient?.birth_date, leadId, open]);

  useEffect(() => {
    if (!open || !leadId) return;
    void reload(hydrated.current !== leadId);
  }, [leadId, open, reload]);

  // Opening the wizard on a brand-new lead moves it into "in progress"
  // (see docs/lead-status-strategy-ua.md). Guarded to fire once per lead.
  const promotedInProgressRef = useRef<string | null>(null);
  useEffect(() => {
    if (!open || !leadId || lead?.qualification_status !== "new") return;
    if (promotedInProgressRef.current === leadId) return;
    promotedInProgressRef.current = leadId;
    void updateLeadStatus(leadId, "in_progress")
      .then(() => {
        window.dispatchEvent(new Event(NEW_LEAD_COUNTER_REFRESH_EVENT));
        return refreshLeadState();
      })
      .catch(() => undefined);
  }, [open, leadId, lead?.qualification_status, refreshLeadState]);

  useEffect(() => {
    if (open) return;
    reloadVersionRef.current += 1;
    lookupSessionVersionRef.current += 1;
    commercialLookupUiVersionRef.current += 1;
    medicalLookupsRequestRef.current = null;
    specialtiesRequestRef.current = null;
    agencyServicesRequestRef.current = null;
    medicalLookupsLoadedRef.current = false;
    specialtiesLoadedRef.current = false;
    agencyServicesLoadedRef.current = false;
    setCreatedLeadId(null);
    hydrated.current = null;
    setLead(null);
    setDraft(null);
    setDocuments([]);
    setCases([]);
    setContracts([]);
    setOrders([]);
    setQuotes([]);
    setSpecialties([]);
    setWorkTypesBySpecialization({});
    setWorkTypesLoading(false);
    setWorkTypesError("");
    setAgencyServices([]);
    setClinicalProviders([]);
    setAllDoctors([]);
    setError("");
    setCommercialDocumentErrors({});
    setCommercialQuoteError("");
    setAutosaveError("");
    setAutosaveStatus("idle");
    setMedicalLookupsLoading(false);
    setCommercialLookupsLoading(false);
    setArchiveConfirmOpen(false);
    setServiceReportOpen(false);
    setWorkTypesExpanded(true);
    setReportWorkTypesExpanded(true);
    setDeleteServiceLine(null);
    setDeleteDocument(null);
    setDeleteReason("");
    setDeleteError("");
    setTrustedContactEditor(null);
    setTrustedContactEditorError("");
    setTrustedContactRemoval(null);
    setGwgDataRemoval(null);
    setNotQualifiedReason(null);
    setStaffPersonTarget(null);
    setConversionConfirmed(false);
    setPortalAccessOpen(false);
    setStep("client");
    setOrderDocsSubtab("services");
    setAmlSheetOpen(false);
    setAmlSheetError("");
    replaceDocumentPreview(null);
    setTouchedMasterFields(new Set());
    setMasterValidationAttempted(false);
    setServerMasterError(null);
    setBirthDateEntryError(null);
    setOrderValidationAttempted(false);
    setValidationContext(null);
    currentAutosaveSignatureRef.current = "";
    lastSavedAutosaveSignatureRef.current = "";
    wizardStateBaseRef.current = {};
    caseIdRef.current = null;
    prospectPatientIdRef.current = null;
    prospectMergeOnlyRef.current = false;
    clinicalBaselineRef.current = null;
    pendingClinicalEditsRef.current.clear();
    setClinicalAccessDenied(false);
    lastPersistedLeadIdRef.current = null;
    pendingParentProfileLeadRef.current = null;
    initialServiceOptionsRef.current = [];
  }, [open, replaceDocumentPreview]);

  useEffect(() => {
    if (!open) {
      stepPillReadyRef.current = false;
      if (stepTabsRef.current) delete stepTabsRef.current.dataset.pillReady;
      return;
    }
    const stepNav = stepNavRef.current;
    const stepTabs = stepTabsRef.current;
    const stepPill = stepPillRef.current;
    if (!stepNav || !stepTabs || !stepPill) return;

    const activeStep = () => stepTabs.querySelector<HTMLElement>(`[data-step="${step}"]`);
    const movePill = (animate: boolean) => {
      const active = activeStep();
      if (!active) return;
      if (!animate) {
        const previousTransition = stepPill.style.transition;
        stepPill.style.transition = "none";
        stepPill.style.transform = `translateX(${active.offsetLeft}px)`;
        stepPill.style.width = `${active.offsetWidth}px`;
        void stepPill.offsetWidth;
        stepPill.style.transition = previousTransition;
        return;
      }
      stepPill.style.transform = `translateX(${active.offsetLeft}px)`;
      stepPill.style.width = `${active.offsetWidth}px`;
    };

    const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const animationFrame = window.requestAnimationFrame(() => {
      movePill(stepPillReadyRef.current && !reduceMotion);
      stepPillReadyRef.current = true;
      // From now on the pill alone marks the active step; the tab's own
      // background stays only as the first-frame fallback. Both together
      // showed two highlighted steps while the pill slid (QA B-17).
      stepTabs.dataset.pillReady = "true";

      centerActiveStep(reduceMotion ? "auto" : "smooth");
    });
    // On a phone the bar scrolls: the active step stays in view also after
    // the window changes size (rotation) or a tab changes width (QA 2026-10-22).
    function centerActiveStep(behavior: ScrollBehavior) {
      const active = activeStep();
      if (!active || !stepNav) return;
      const navRect = stepNav.getBoundingClientRect();
      const activeRect = active.getBoundingClientRect();
      stepNav.scrollTo({
        behavior,
        left: stepNav.scrollLeft
          + activeRect.left
          - navRect.left
          - (stepNav.clientWidth - activeRect.width) / 2,
      });
    }
    // The bar takes its narrow layout only after the resize event: measure
    // two frames later, or the centring uses the wide layout (CI 2026-10-22).
    let resizeFrame = 0;
    const handleResize = () => {
      window.cancelAnimationFrame(resizeFrame);
      resizeFrame = window.requestAnimationFrame(() => {
        resizeFrame = window.requestAnimationFrame(() => {
          movePill(false);
          centerActiveStep("auto");
        });
      });
    };
    window.addEventListener("resize", handleResize);
    // A tab changes width without a window resize (a step turns done and its
    // number becomes a check mark): keep the pill on the active tab.
    // The first report only states the current sizes; acting on it would cut
    // the slide to the newly chosen step short.
    let initialSizesReported = false;
    const tabsObserver = typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver(() => {
          if (!initialSizesReported) {
            initialSizesReported = true;
            return;
          }
          if (stepPillReadyRef.current) {
            movePill(false);
            centerActiveStep("auto");
          }
        });
    tabsObserver?.observe(stepTabs);
    for (const tab of stepTabs.querySelectorAll<HTMLElement>("[data-step]")) {
      tabsObserver?.observe(tab);
    }
    return () => {
      window.cancelAnimationFrame(animationFrame);
      window.cancelAnimationFrame(resizeFrame);
      window.removeEventListener("resize", handleResize);
      tabsObserver?.disconnect();
    };
  }, [lang, open, step]);

  useEffect(() => {
    const panel = stepPanelRef.current;
    if (panel) leadWizardStepScroller(panel).scroller.scrollTo({ top: 0 });
  }, [open, step]);

  const order = orders[0] ?? null;
  const contract = draft?.frameworkContractId
    ? [...contracts, ...patientReview.contracts].find(item => item.id === draft.frameworkContractId) ?? null
    : contracts.find((item) => item.status !== "terminated" && item.status !== "expired") ?? null;
  const attachedPatientId = existingPatient?.id ?? lead?.prospect_patient_id;
  const inheritedContract = Boolean(contract?.patient_id && contract.patient_id === attachedPatientId);
  const periodWarnings = draft ? orderPeriodWarnings(draft.programDateFrom, draft.programDateTo) : [];
  const periodWarningBanner = periodWarnings.length ? (
    <Banner tone="warning">
      <ul data-testid="order-period-warnings" className="space-y-1 text-xs leading-5">
        {periodWarnings.map((item) => <li key={item.key}>{lang === "de" ? item.de : item.ru}</li>)}
      </ul>
    </Banner>
  ) : null;
  // Repeat intake: preselect the patient's latest signed framework contract.
  // Framework contracts are open-ended until terminated, so the new order
  // attaches to it instead of silently creating a second contract.
  const autoContractRef = useRef(false);
  useEffect(() => {
    if (!isRepeatIntake || !draft || draft.frameworkContractId || autoContractRef.current) return;
    if (contracts.length > 0 || patientReview.contracts.length === 0) return;
    const preferred = patientReview.contracts
      .filter(isContractUsable)
      .sort((left, right) => (right.signed_at ?? right.created_at).localeCompare(left.signed_at ?? left.created_at))[0];
    if (!preferred) return;
    autoContractRef.current = true;
    if (createMode && !leadId) {
      const baseline = untouchedPrefillSignature(
        { draft, lines, paidAmount, prepayment, prepaymentAmount, step },
        lastSavedAutosaveSignatureRef.current,
        (current) => ({ ...current, frameworkContractId: preferred.id }),
      );
      if (baseline !== null) lastSavedAutosaveSignatureRef.current = baseline;
    }
    setDraft((current) => current ? { ...current, frameworkContractId: preferred.id } : current);
  }, [contracts.length, createMode, draft, isRepeatIntake, leadId, lines, paidAmount, patientReview.contracts, prepayment, prepaymentAmount, step]);
  const currentPatientEvidence = useMemo(() => patientReview.documents.filter(item => item.is_latest_version && item.status === "active" && !item.file_deleted_at
    && ["identity", "confidentiality_release", "privacy_information", "privacy_consents"].includes(wizardDocumentKind(item) ?? "")), [patientReview.documents]);
  const estimate = useMemo(() => calculateServiceLineEstimate(lines), [lines]);
  const orderServicesEstimate = useMemo(
    () => calculateServiceLineEstimate(orderServiceLines),
    [orderServiceLines],
  );
  // A quote closed by a newer quote of the order is never the current one.
  const orderQuotes = useMemo(
    () => quotes.filter((item) => (!order || item.order_id === order.id) && item.status !== "superseded"),
    [order, quotes],
  );
  const quote = orderQuotes[0] ?? null;
  // Countries of the high-risk list (with the black list) among the
  // residence, the citizenships and the payer's countries: facts for the
  // forms and an amber hint. A PEP is a hint too.
  const amlRisk = useMemo(
    () => draft ? amlRiskForCountries(riskCountryLists, draft.country, ...draft.citizenships, ...payerCountries, ...representativeAmlCountries) : null,
    [riskCountryLists, draft?.country, draft?.citizenships, payerCountries, representativeAmlCountries],
  );
  // Step-1 fields that hold a value: no "the patient fills it in" hint over them.
  const step1FilledDraftKeys = useMemo(() => {
    if (!draft) return [];
    const values = draft as unknown as Record<string, unknown>;
    return Object.keys(PORTAL_FIELD_BY_DRAFT_KEY).filter((key) => {
      const value = values[key];
      if (Array.isArray(value)) return value.length > 0;
      if (typeof value === "string") return value.trim() !== "";
      return value !== null && value !== undefined;
    });
  }, [draft]);
  // Staff's conclusion "PEP" for the patient or any other person (2026-10-23).
  const amlPepTriggered = Boolean(
    draft?.amlEnhancedDueDiligence.pepContractPartner
    || draft?.amlEnhancedDueDiligence.pepBeneficialOwner
    || Object.values(draft?.amlEnhancedDueDiligence.pepReviews ?? {}).some((review) => review.isPep),
  );
  // Owner rule 2026-10-07: only the server's check requires the enhanced
  // check — or a black-list country shown here before it is saved.
  const amlBlacklistCountries = useMemo(
    () => amlRisk?.countries.filter((code) => isBlacklistCountry(code, riskCountryLists)) ?? [],
    [amlRisk, riskCountryLists],
  );
  const amlRequired = enhancedCheckRequired(enhancedCheck, amlBlacklistCountries);
  const amlRequiredText = amlEnhancedCheckRequiredText(enhancedCheck, amlBlacklistCountries, tx, lang);
  const amlHints = amlEnhancedCheckHints({
    check: enhancedCheck,
    required: amlRequired,
    highRiskCountries: amlRisk?.countries.filter((code) => !isBlacklistCountry(code, riskCountryLists)) ?? [],
    pep: amlPepTriggered,
    tx,
    lang,
  });
  const amlDocumentRiskTier = enhancedCheckRiskTier({
    check: enhancedCheck,
    blacklistHit: amlBlacklistCountries.length > 0,
    highRiskHint: Boolean(amlRisk),
    pep: amlPepTriggered,
  });
  // The EDD form asks the country fields for a country tier (the server checks the same).
  const amlTriggeredCountries = useMemo(
    () => [...new Set([...(amlRisk?.countries ?? []), ...(enhancedCheck?.countries ?? [])])],
    [amlRisk, enhancedCheck],
  );
  // As the server (aml_required_fields_missing): a triggering country asks the country fields too.
  const amlCountryFieldsRequired = amlDocumentRiskTier === "blacklist" || amlDocumentRiskTier === "high_risk"
    || amlTriggeredCountries.length > 0;
  const agencyServiceById = useMemo(
    () => new Map(agencyServices.map((service) => [service.id, service])),
    [agencyServices],
  );
  const wizardDocuments = useMemo(() => {
    const grouped: Record<WizardDocumentKind, DocumentItem[]> = {
      identity: [],
      confidentiality_release: [],
      privacy_information: [],
      privacy_consents: [],
      enhanced_due_diligence: [],
      gwg_identification: [],
      lead_self_disclosure: [],
    };
    const seenDocumentIds = new Set<string>();
    [...currentPatientEvidence, ...documents].forEach((item) => {
      if (item.file_deleted_at || item.has_stored_file === false) return;
      if (seenDocumentIds.has(item.id)) return;
      const kind = wizardDocumentKind(item);
      if (kind) {
        seenDocumentIds.add(item.id);
        grouped[kind].push(item);
      }
    });
    return grouped;
  }, [documents, currentPatientEvidence]);
  const commercialDocuments = useMemo(() => {
    const grouped: Record<CommercialDocumentKind, DocumentItem[]> = {
      framework_contract: [],
      single_order: [],
      order_cost_estimate: [],
      cost_estimate: [],
    };
    documents.forEach((item) => {
      if (item.file_deleted_at || item.has_stored_file === false) return;
      const templateId = item.generated_template_id as CommercialDocumentKind | null;
      if (templateId && templateId in grouped) grouped[templateId].push(item);
    });
    return grouped;
  }, [documents]);
  // The current KV PDF states older terms than the order (`terms_current: false`):
  // the quote is not confirmed on it (409 `estimate_document_outdated`, F-W3/F-W4).
  const estimateDocumentOutdated = commercialDocuments.order_cost_estimate.some(
    (item) => item.is_latest_version && !wizardDocumentIsArchived(item) && item.terms_current === false,
  );
  // Medical files of the client: uploaded and listed in the medical step.
  const medicalDocuments = useMemo(
    () => documents.filter((item) => (
      !item.file_deleted_at
      && item.has_stored_file !== false
      && item.is_medical
      && !item.generated_template_id
      && !wizardDocumentKind(item)
    )),
    [documents],
  );
  const hasMedicalRecords = lead?.has_medical_records === "yes" || medicalDocuments.length > 0;
  // A representative's own uploads are listed under that person's ID card, not as "other documents".
  const representativeDocumentIds = useMemo(
    () => new Set(
      (step1Portal.intake?.representation?.representatives ?? []).flatMap((person) =>
        [...person.identity_documents, ...person.authority_documents].map((item) => item.id),
      ),
    ),
    [step1Portal.intake],
  );
  const supplementaryDocuments = useMemo(
    () => documents.filter((item) => (
      !item.file_deleted_at
      && item.has_stored_file !== false
      && !representativeDocumentIds.has(item.id)
      && !wizardDocumentKind(item)
      && !(item.is_medical && !item.generated_template_id)
      && !["framework_contract", "single_order", "order_cost_estimate", "cost_estimate", "cost_coverage_declaration"].includes(item.generated_template_id ?? "")
      // The payer's signature package lists its own documents (phase 3b).
      && !(PAYER_PACKAGE_TEMPLATE_IDS as readonly string[]).includes(item.generated_template_id ?? "")
    )),
    [documents, representativeDocumentIds],
  );
  // The third-party payer's Kostenübernahmeerklärung (payer section).
  const costAssumptionDocuments = useMemo(
    () => documents.filter((item) => (
      !item.file_deleted_at
      && item.has_stored_file !== false
      && item.generated_template_id === "cost_coverage_declaration"
    )),
    [documents],
  );
  const previewedDocument = [...currentPatientEvidence, ...documents].find((item) => item.id === documentPreview?.id);
  const previewPageIndex = documentPreview && previewList ? previewList.findIndex((item) => item.id === documentPreview.id) : -1;
  const previewPage = previewList && previewPageIndex >= 0 ? { index: previewPageIndex, total: previewList.length } : null;
  const pagePreview = (delta: number) => {
    if (!previewList || previewPageIndex < 0 || busy) return;
    const next = previewList[(previewPageIndex + delta + previewList.length) % previewList.length];
    void openOrDownloadDocument(next, false, previewList);
  };
  const pagePreviewRef = useRef(pagePreview);
  pagePreviewRef.current = pagePreview;
  const previewPageable = Boolean(previewPage);
  useEffect(() => {
    if (!previewPageable) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (target && (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))) return;
      event.preventDefault();
      pagePreviewRef.current(event.key === "ArrowLeft" ? -1 : 1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [previewPageable]);
  // A version opened from «Архив версий» is read, never signed (the server refuses it).
  const previewCurrentVersion = Boolean(previewedDocument && previewedDocument.is_latest_version !== false && !wizardDocumentIsArchived(previewedDocument));
  const previewComplianceKind = previewedDocument ? wizardDocumentComplianceKind(previewedDocument) : null;
  const previewDocumentSigned = Boolean(
    previewedDocument && documentSignedFor(previewedDocument, previewComplianceKind),
  );
  const intakeType = lead ? leadIntakeTypeFromLead(lead) : null;
  const isQuestionnaireLead = intakeType === "questionnaire";
  const isExternalIntakeLead = intakeType === "questionnaire" || intakeType === "form";
  const readinessChecks = useMemo(
    () => new Map((lead?.readiness.checks ?? []).map((item) => [item.key, item.passed])),
    [lead?.readiness.checks],
  );
  const quoteIsCurrent = useMemo(() => Boolean(
    quote
    && quoteMatchesCurrentServices(quote, lines, estimate.gross)
  ), [estimate.gross, lines, quote]);
  const acceptedQuote = quote?.status === "accepted" && quoteIsCurrent ? quote : null;
  // Owner decision 2026-11-11: the estimate is confirmed by the client's
  // signature on its document (electronic, or on paper with the scan), which
  // accepts the quote on the server; a click alone no longer does.
  const estimateDocument = currentEstimateDocument(
    commercialDocuments.order_cost_estimate.filter((item) => item.is_latest_version && !wizardDocumentIsArchived(item)),
  );
  const estimateStep = estimateConfirmationStep(Boolean(acceptedQuote), estimateDocument);
  const quoteTotal = quote ? money(quote.total_gross) : 0;
  const persistedPrepayment = quote ? money(quote.paid_amount) : 0;
  const enteredPrepayment = money(paidAmount);
  const requiredPrepayment = prepayment ? money(prepaymentAmount) || quoteTotal : 0;
  const requiredPrepaymentValid = !prepayment || (
    validMoneyInput(prepaymentAmount)
    && requiredPrepayment > 0
    && toCents(requiredPrepayment) <= toCents(quoteTotal)
  );
  const prepaymentRemaining = Math.max(requiredPrepayment - enteredPrepayment, 0);
  const serverQuoteAccepted = readinessChecks.get("quote_accepted");
  // A repeat order covered by a package needs no quote: the server's check
  // passes then, and the step counter follows it.
  const clientQuoteAndPrepaymentReady = Boolean(acceptedQuote) || serverQuoteAccepted === true;
  const serverPrepaymentReady = readinessChecks.get("prepayment_ready");
  const quoteAndPrepaymentReady = mergeCommercialQuoteReadiness(
    clientQuoteAndPrepaymentReady,
    serverQuoteAccepted,
    serverPrepaymentReady,
  );
  // «Изменение не сохранено: подпись клиента сохранена» speaks of the moment of
  // the «Отмена»: another step, or another estimate accepted, ends it (QA F-C3).
  // The same estimate accepted again after the «Отмена» (its positions came back) is no new one.
  const acceptedQuoteKey = acceptedQuote ? `${acceptedQuote.id}:${acceptedQuote.current_version_number ?? ""}` : null;
  const lastAcceptedQuoteKeyRef = useRef(acceptedQuoteKey);
  useEffect(() => {
    if (!acceptedQuoteKey) return;
    const previous = lastAcceptedQuoteKeyRef.current;
    lastAcceptedQuoteKeyRef.current = acceptedQuoteKey;
    if (previous === acceptedQuoteKey) return;
    setCommercialSaveFeedback((current) => (current?.signatureKept ? null : current));
  }, [acceptedQuoteKey]);
  useEffect(() => {
    setCommercialSaveFeedback((current) => (current?.signatureKept ? null : current));
  }, [step]);
  const quoteStateLabel = !quote
    ? tx("Смета ещё не рассчитана", "Kostenvoranschlag noch nicht berechnet")
    : !quoteIsCurrent
      ? tx("Услуги изменены — пересчитайте смету", "Leistungen geändert — Kostenvoranschlag neu berechnen")
      : estimateDocumentOutdated
        ? estimateDocumentOutdatedText(tx)
      : quote.status !== "accepted"
        ? tx("Смета ожидает подписи клиента", "Kostenvoranschlag wartet auf die Unterschrift des Kunden")
        : serverQuoteAccepted === false
          ? tx("Смета не соответствует текущему заказу — пересчитайте", "Kostenvoranschlag stimmt nicht mit dem aktuellen Auftrag überein — neu berechnen")
        : prepayment && (
            !requiredPrepaymentValid
            || toCents(persistedPrepayment) < toCents(requiredPrepayment)
            || serverPrepaymentReady === false
          )
          ? tx("Смета подтверждена, ожидается предоплата", "Kostenvoranschlag angenommen, Vorauszahlung ausstehend")
          : tx("Смета и предоплата актуальны", "Kostenvoranschlag und Vorauszahlung sind aktuell");
  // A refusal of an earlier attempt does not stand next to a current, confirmed
  // estimate (QA F-C3: «Не удалось обновить смету» stayed beside «Смета и
  // предоплата актуальны»).
  const commercialQuoteSettled = quoteAndPrepaymentReady && !estimateDocumentOutdated;
  useEffect(() => {
    if (commercialQuoteSettled) setCommercialQuoteError("");
  }, [commercialQuoteSettled]);

  const commercialDocumentTitle = (templateId: CommercialDocumentKind) => ({
    framework_contract: tx("Рамочный договор", "Rahmenvertrag"),
    single_order: tx("Документ заказа", "Einzelauftrag"),
    order_cost_estimate: tx("Смета к заказу", "Kostenvoranschlag zum Einzelauftrag"),
    cost_estimate: tx("Предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation"),
  })[templateId];

  const renderCommercialDocumentError = (templateId: CommercialDocumentKind) => {
    const message = commercialDocumentErrors[templateId];
    if (!message) return null;
    const clientName = lead
      ? [lead.first_name, lead.last_name].filter(Boolean).join(" ")
      : "";
    // The VKS total is the medical work-type range; the agency order total never applies.
    const totalLabel = templateId !== "cost_estimate"
      ? formatMoneyLabel(estimate.gross)
      : selectedCostEstimateWorkTypes.length > 0
        ? costEstimateTotalRange(selectedCostEstimateWorkTypes)
        : null;
    const prepaymentLabel = !prepayment
      ? tx("не требуется", "nicht erforderlich")
      : prepaymentAmount.trim()
        ? formatMoneyLabel(money(prepaymentAmount))
        : tx("требуется, сумма не указана", "erforderlich, Betrag fehlt");

    const prepaymentExceedsTotal = templateId !== "cost_estimate"
      && prepayment && validMoneyInput(prepaymentAmount.trim())
      && toCents(money(prepaymentAmount)) > toCents(estimate.gross);

    return (
      <div
        id={commercialDocumentErrorId(templateId)}
        role="alert"
        aria-live="polite"
        className="mt-3 space-y-3 rounded-xl border border-destructive/25 bg-card p-3"
      >
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex min-w-0 flex-1 basis-80 items-start gap-2">
            <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-destructive" />
            <div className="min-w-0 space-y-1 text-sm leading-6">
              <p className="font-semibold text-destructive">
                {tx("Не удалось выполнить действие", "Aktion fehlgeschlagen")}: {commercialDocumentTitle(templateId)}
              </p>
              <p className="text-foreground">{message}</p>
            </div>
          </div>
          {prepaymentExceedsTotal ? (
            <Button type="button" size="sm" className="h-8 shrink-0 bg-[var(--brand)] text-primary-foreground hover:brightness-95"
              onClick={() => openValidationIssue({ key: "prepayment-amount", step: "order_docs", subtab: "services", message: "", fieldId: PREPAYMENT_AMOUNT_ID })}>
              {tx("К предоплате", "Zur Vorauszahlung")}<ArrowRight aria-hidden="true" className="size-3.5" />
            </Button>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {clientName ? (
            <StatusChip tone="warning"><UserRound aria-hidden="true" />{tx("Клиент", "Kunde")}: {clientName}</StatusChip>
          ) : null}
          <StatusChip className="border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-900/50 dark:bg-violet-950/40 dark:text-violet-200">
            <FileText aria-hidden="true" />{tx("Заказ", "Auftrag")}: {order?.order_number || tx("ещё не создан", "noch nicht erstellt")}
          </StatusChip>
          {totalLabel ? (
            <StatusChip tone="info"><ReceiptText aria-hidden="true" />{tx("Итого", "Gesamt")}: <span className="font-mono font-semibold tabular-nums">{totalLabel}</span></StatusChip>
          ) : null}
          {templateId !== "cost_estimate" ? (
            <StatusChip tone={prepaymentExceedsTotal ? "error" : "warning"}>
              {prepaymentExceedsTotal ? <CircleAlert aria-hidden="true" /> : <ReceiptText aria-hidden="true" />}
              {tx("Предоплата", "Vorauszahlung")}: <span className="font-mono font-semibold tabular-nums">{prepaymentLabel}</span>
            </StatusChip>
          ) : null}
        </div>
      </div>
    );
  };
  const masterEmailNoMail = useEmailDomainStatus(draft?.email ?? "") === "no_mail";
  const cabinetConsents = useMemo(() => cabinetConsentsOf(lead?.readiness), [lead?.readiness]);
  const storedPerson = useMemo<StoredPersonFields>(
    () => ({ firstName: lead?.first_name, lastName: lead?.last_name, middleName: lead?.middle_name, city: lead?.city, phone: lead?.phone, email: lead?.email }),
    [lead?.first_name, lead?.last_name, lead?.middle_name, lead?.city, lead?.phone, lead?.email],
  );
  const strictMasterErrors = useMemo(
    () => validateMasterDraft(draft, tx, isRepeatIntake, masterEmailNoMail, cabinetConsents.healthcare, storedPerson),
    [draft, isRepeatIntake, masterEmailNoMail, tx, cabinetConsents.healthcare, storedPerson],
  );
  // "The patient fills it in": only names and e-mail are needed for the lead.
  const masterErrors = useMemo(
    () => relaxMasterErrors(strictMasterErrors, step1Portal.mode, (key) => {
      const value = draft?.[key as keyof Draft];
      return typeof value === "string" ? value.trim() !== "" : Boolean(value);
    }),
    [draft, step1Portal.mode, strictMasterErrors],
  );
  const waitingForPatientData = patientDataPending(step1Portal.mode, draft);
  // What keeps step 1 of a saved lead open, by field. The cabinet can leave a
  // field empty that the stepper counts while the server's release list does
  // not (QA 2026-10-24, A-4: "Данные клиента — не завершено" with no marker
  // in the step); the step names these fields itself.
  // In «Заполнит пациент» mode date of birth and legal sex are not required to
  // save the lead, but the step stays open without them (owner 2026-10-26):
  // the medical part waits for both, so the step names them too.
  const masterOpenIssues = useMemo(
    () => (leadId ? masterValidationIssues(withPatientDataPending(masterErrors, strictMasterErrors, waitingForPatientData), tx) : []),
    [leadId, masterErrors, strictMasterErrors, tx, waitingForPatientData],
  );
  const orderIssues = useMemo(() => orderValidationIssues(draft, tx), [draft, tx]);
  const validationIssues = useMemo<ValidationIssue[]>(() => {
    if (!validationContext) return [];
    if (validationContext.kind === "master") {
      return masterValidationIssues(masterErrors, tx);
    }
    if (validationContext.kind === "documents") {
      const issues = documentsValidationIssues(draft, wizardDocuments, tx, isRepeatIntake ? readinessChecks : undefined, amlRequired, lead?.readiness.demo_onboarding?.credited_checks, cabinetConsents, readinessChecks.get("risk_assessment_released") === false, readinessChecks.get("identity_document_verified") === true);
      return validationContext.scope === "qualification" ? qualificationDocumentIssues(issues) : issues;
    }
    if (validationContext.kind === "order") {
      return orderIssues;
    }
    return validationContext.reasons.map((reason) => ({
      key: reason,
      step: readinessReasonJumpStep(reason),
      subtab: readinessReasonJumpSubtab(reason),
      message: readinessReasonText(reason, tx, Boolean(draft && isMinor(draft.birthDate, new Date())), lead?.readiness, commercialDocuments.order_cost_estimate.length > 0),
      fieldId: readinessReasonFieldId(reason, draft),
    }));
  }, [draft, masterErrors, orderIssues, tx, validationContext, wizardDocuments, isRepeatIntake, readinessChecks, amlRequired, lead?.readiness, cabinetConsents]);
  const visibleOrderErrors = orderValidationAttempted ? orderIssues : [];
  const orderFieldError = (...keys: string[]) =>
    visibleOrderErrors.find((issue) => keys.includes(issue.key))?.message;
  // An end before the start is said at once and stays in the field: with `min` the
  // picker dropped it without a word (QA 2026-10-31).
  const programEndError = orderFieldError("program-date-to", "program-date-range")
    ?? orderIssues.find((issue) => issue.key === "program-date-range")?.message;
  const autosaveSnapshot = useMemo<AutosaveSnapshot | null>(
    () => draft ? { draft, lines, paidAmount, prepayment, prepaymentAmount, step } : null,
    [draft, lines, paidAmount, prepayment, prepaymentAmount, step],
  );

  // The confirmation covers what staff reviewed on the release step. Data is
  // only edited on the other steps, so leaving the release step (or switching
  // the lead) asks for it again. Saves and refreshes while staying there, e.g.
  // completing the intake from the "Подтвердите данные обращения" blocker,
  // replace the draft, document and quote objects without changing what was
  // reviewed, and must not clear the tick.
  useEffect(() => {
    setConversionConfirmed(false);
  }, [leadId, step]);

  const ensureProspect = useCallback(async (
    medicalDraft: Draft,
    options?: { attachPatientId?: string; forceCreate?: boolean },
  ) => {
    if (!leadId) throw new Error("Lead is not selected");
    if (!options && prospectPatientIdRef.current && caseIdRef.current) {
      return { patientId: prospectPatientIdRef.current, caseId: caseIdRef.current };
    }
    // The prospect patient is made from the stored lead: a legal sex or birth
    // date just chosen (the step-2 notice, step 1) reaches the server first
    // (owner 2026-10-26).
    await flushLeadAutosaveRef.current();
    const response = await createLeadProspect(leadId, {
      attach_patient_id: existingPatient?.id ?? options?.attachPatientId,
      force_create: existingPatient ? false : options?.forceCreate,
      hauptanfragegrund: medicalDraft.concern.trim(),
      zuweiser: medicalDraft.referrer.trim(),
    });
    if (response.duplicate_candidates?.length) {
      // The conversion that ran into the check goes on after staff's choice.
      resumeConversionRef.current = convertInFlightRef.current;
      setProspectCandidates(response.duplicate_candidates);
      throw new ProspectDuplicateError(tx(
        "Найден существующий пациент с теми же данными — выберите: привязать или создать нового",
        "Vorhandener Patient mit denselben Stammdaten gefunden — bitte verknüpfen oder neu anlegen",
      ));
    }
    if (!response.patient_id || !response.case_id
      || (existingPatient && response.patient_id !== existingPatient.id)) {
      throw new Error(tx(
        "Не удалось создать карточку пациента",
        "Patientenakte konnte nicht angelegt werden",
      ));
    }
    prospectPatientIdRef.current = response.patient_id;
    caseIdRef.current = response.case_id;
    prospectMergeOnlyRef.current = response.attached === true
      || response.lifecycle_status === "active"
      || response.lifecycle_status === "inactive";
    setCases([{ id: response.case_id }]);
    setLead((current) => current ? {
      ...current,
      intake_model: "patient_first",
      prospect_patient_id: response.patient_id!,
      prospect_case_id: response.case_id!,
    } : current);
    return { patientId: response.patient_id, caseId: response.case_id };
  }, [existingPatient, leadId, tx]);

  const hydrateProspectClinical = useCallback(async (
    patientId: string,
    caseId: string,
    fallbackDraft: Draft,
  ) => {
    let clinical: PatientClinicalProfile;
    try {
      clinical = await loadPatientClinical(patientId);
    } catch (nextError) {
      throw new Error(tx(
        `Не удалось безопасно загрузить медицинскую карту пациента: ${errorText(nextError, tx)}`,
        `Die Patientenakte konnte nicht sicher geladen werden: ${errorText(nextError, tx)}`,
      ), { cause: nextError });
    }
    const hydrated = hydrateClinicalDraft(fallbackDraft, clinical, caseId);
    setDraft((current) => current
      ? hydrateClinicalDraft(current, clinical, caseId)
      : hydrated);
    return hydrated;
  }, [hydrateClinicalDraft, loadPatientClinical, tx]);

  const persistMedicalDraft = useCallback(async (medicalDraft: Draft) => {
    const run = async () => {
      if (!leadId) throw new Error("Lead is not selected");
      const { patientId, caseId } = await ensureProspect(medicalDraft);
      if (prospectMergeOnlyRef.current) {
        await saveCaseOverview(caseId, { hauptanfragegrund: medicalDraft.concern.trim(), zuweiser: medicalDraft.referrer.trim() });
        return caseId;
      }
      const clinicalReadByWizard = clinicalBaselineRef.current;
      const latestClinical = await loadPatientClinical(patientId).catch((nextError) => {
        throw new Error(tx(
          `Не удалось проверить актуальные медицинские данные перед сохранением: ${errorText(nextError, tx)}`,
          `Die aktuellen medizinischen Daten konnten vor dem Speichern nicht geprüft werden: ${errorText(nextError, tx)}`,
        ));
      });
      const safeDraft = hydrateClinicalDraft(
        clinicalReadByWizard ? withoutOutdatedClinicalRows(medicalDraft, clinicalReadByWizard, latestClinical) : medicalDraft,
        latestClinical,
        caseId,
      );
      const saveMode = prospectMergeOnlyRef.current ? "merge" : "replace";
      await saveCaseOverview(caseId, {
        hauptanfragegrund: safeDraft.concern.trim(),
        zuweiser: safeDraft.referrer.trim(),
      });
      await Promise.all([
        savePatientClinicalWarnings(
          patientId,
          "allergie",
          safeDraft.allergies.filter((item) => item.label.trim()),
          saveMode,
        ),
        savePatientClinicalWarnings(
          patientId,
          "cave",
          safeDraft.caves.filter((item) => item.label.trim()),
          saveMode,
        ),
        savePatientDiagnoses(
          patientId,
          safeDraft.diagnoses.filter((item) => item.label.trim()),
          saveMode,
        ),
        savePatientMedications(
          patientId,
          safeDraft.medications.filter((item) => item.wirkstoff?.trim()),
          saveMode,
        ),
      ]);
      const narrative = safeDraft.narrative;
      const hasNarrativeContent = Boolean(narrative && [
        narrative.anamnese_aktuelle,
        narrative.anamnese_vorgeschichte,
        narrative.anamnese_vegetative,
        narrative.anamnese_sozial,
        narrative.anamnese_familie,
        narrative.beurteilung,
      ].some((field) => field?.trim()));
      if (narrative && (narrative.id || hasNarrativeContent)
        && (!narrative.id || narrative.case_id === caseId)) {
        const saved = await savePatientNarrative(patientId, {
          ...narrative,
          case_id: caseId,
          is_active: true,
        });
        safeDraft.narrative = saved;
      }
      const persistedClinical = await loadPatientClinical(patientId);
      setDraft((previous) => previous
        ? applyPersistedClinicalProfile(previous, persistedClinical)
        : applyPersistedClinicalProfile(safeDraft, persistedClinical));
      return caseId;
    };
    const queued = medicalSaveQueueRef.current.then(run, run);
    medicalSaveQueueRef.current = queued.then(() => undefined, () => undefined);
    return queued;
  }, [ensureProspect, hydrateClinicalDraft, leadId, loadPatientClinical, tx]);

  const persistClinicalDraftSection = useCallback(async (
    section: LeadClinicalDraftSection,
    medicalDraft: Draft,
  ) => {
    const run = async () => {
      if (!leadId) throw new Error("Lead is not selected");
      if (clinicalLoadFailedRef.current) {
        throw new Error(tx(
          "Медицинская карта пациента не загрузилась. Нажмите «Обновить» вверху окна и повторите — иначе сохранение заменило бы её записи.",
          "Die Patientenakte wurde nicht geladen. Klicken Sie oben auf „Aktualisieren“ und versuchen Sie es erneut – sonst würde das Speichern ihre Einträge ersetzen.",
        ));
      }
      const { patientId, caseId } = await ensureProspect(medicalDraft);
      const saveMode = prospectMergeOnlyRef.current ? "merge" : "replace";

      const baseline = clinicalBaselineRef.current;
      const field = section === "allergies" ? "allergien" : section === "caves" ? "cave" : section;
      const nextValue = section === "narrative" ? medicalDraft.narrative : medicalDraft[section];
      const requestKey = JSON.stringify([section, nextValue]);
      let guard = pendingClinicalEditsRef.current.get(requestKey);
      if (prospectMergeOnlyRef.current && !guard) {
        if (baseline?.revision == null) throw new Error(tx("Обновите медицинскую карту перед сохранением", "Aktualisieren Sie die Patientenakte vor dem Speichern"));
        const nextIds = new Set(Array.isArray(nextValue) ? nextValue.map(item => item.id) : []);
        const previous = baseline[field];
        const removedIds = Array.isArray(previous) ? previous.flatMap(item => item.id && !nextIds.has(item.id) ? [item.id] : []) : [];
        guard = { expected_revision: baseline.revision, operation_id: crypto.randomUUID(), ...(removedIds.length ? {remove_ids: removedIds.join(",")} : {}) };
        pendingClinicalEditsRef.current.set(requestKey, guard);
      }

      try {
      switch (section) {
        case "narrative":
          if (!medicalDraft.narrative) {
            throw new Error(tx("Анамнез не заполнен", "Anamnese ist nicht ausgefüllt"));
          }
          await savePatientNarrative(patientId, narrativeForIntakeSave(medicalDraft.narrative, caseId), guard);
          break;
        case "diagnoses":
          await savePatientDiagnoses(
            patientId,
            medicalDraft.diagnoses.filter((item) => item.label.trim()),
            saveMode,
            guard,
          );
          break;
        case "medications":
          await savePatientMedications(
            patientId,
            medicalDraft.medications.filter((item) => item.wirkstoff?.trim()),
            saveMode,
            guard,
          );
          break;
        case "allergies":
          await savePatientClinicalWarnings(
            patientId,
            "allergie",
            medicalDraft.allergies.filter((item) => item.label.trim()),
            saveMode,
            guard,
          );
          break;
        case "caves":
          await savePatientClinicalWarnings(
            patientId,
            "cave",
            medicalDraft.caves.filter((item) => item.label.trim()),
            saveMode,
            guard,
          );
          break;
      }

      } catch (cause) {
        if (cause instanceof ApiRequestError && cause.status === 409) {
          pendingClinicalEditsRef.current.delete(requestKey);
          clinicalBaselineRef.current = null;
          throw new Error(tx("Медицинская карта изменена другим пользователем. Обновите обращение и проверьте изменения перед сохранением.", "Die Patientenakte wurde zwischenzeitlich geändert. Aktualisieren Sie die Anfrage und prüfen Sie die Änderungen vor dem Speichern."), { cause });
        }
        throw cause;
      }
      const persistedClinical = await loadPatientClinical(patientId);
      setDraft((previous) => prospectMergeOnlyRef.current
        ? applyPersistedClinicalProfile(previous ?? medicalDraft, persistedClinical)
        : applyPersistedClinicalSection(previous ?? medicalDraft, persistedClinical, section));
      pendingClinicalEditsRef.current.delete(requestKey);
      return persistedClinical;
    };

    const queued = medicalSaveQueueRef.current.then(run, run);
    medicalSaveQueueRef.current = queued.then(() => undefined, () => undefined);
    return queued;
  }, [ensureProspect, leadId, loadPatientClinical, tx]);

  async function saveClinicalDraftChange<S extends LeadClinicalDraftSection>(
    section: S,
    nextDraft: Draft,
  ): Promise<NonNullable<Draft[S]>> {
    setError("");
    clearServerValidation();
    let toSave = nextDraft;
    let profile: PatientClinicalProfile;
    try {
      profile = await persistClinicalDraftSection(section, toSave);
    } catch (cause) {
      if (!(cause instanceof ProspectDuplicateError)) throw cause;
      // The value stays in its dialog while staff choose in «Найден
      // существующий пациент»; once attached (or a new patient created) it is
      // saved into that record beside what is already there (QA 2026-10-25, F-F8).
      const resolved = await new Promise<boolean>((resolve) => {
        prospectWaitersRef.current.push(resolve);
      });
      const persisted = clinicalBaselineRef.current;
      const caseId = caseIdRef.current;
      if (!resolved || !persisted || !caseId) throw cause;
      const merged = mergePatientClinicalDraft(nextDraft, persisted, caseId);
      toSave = section === "narrative"
        ? { ...nextDraft, narrative: merged.narrative, anamnese: merged.anamnese }
        : { ...nextDraft, [section]: merged[section] };
      profile = await persistClinicalDraftSection(section, toSave);
    }
    const saved = applyPersistedClinicalProfile(toSave, profile)[section];
    if (saved == null) throw new Error(tx("Не удалось загрузить сохранённую запись", "Der gespeicherte Eintrag konnte nicht geladen werden"));
    return saved as NonNullable<Draft[S]>;
  }

  const persistSnapshot = useCallback((
    snapshot: AutosaveSnapshot,
    force = false,
    knownSignature?: string,
  ) => {
    const signature = knownSignature ?? autosaveSnapshotSignature(snapshot);
    const previousWizardState = wizardStateBaseRef.current;
    const knownClientFormAnswers = knownClientFormAnswersRef.current;
    const payload = withoutClearedUkrainianLanguage(withoutUnchangedClientFormAnswers(autosavePayload(
      snapshot,
      previousWizardState,
      !lead?.prospect_patient_id,
      !prospectMergeOnlyRef.current,
    ), knownClientFormAnswers), lead?.primary_language);

    const run = async () => {
      if (!force && currentAutosaveSignatureRef.current !== signature) return;
      // A flush (the step-2 notice, a prospect patient) saved it already.
      if (!force && lastSavedAutosaveSignatureRef.current === signature) return;

      let targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
      let stage = "lead-create";
      let inheritedDraft = snapshot.draft;
      const initializing = !leadId;
      if (
        (hydrated.current === targetLeadId || (!targetLeadId && hydrated.current === "__new__")) &&
        currentAutosaveSignatureRef.current === signature
      ) {
        setAutosaveError("");
        setAutosaveStatus("saving");
      }

      try {
        if (!targetLeadId) {
          setExistingParentPatientId(null);
          const created = await createLead({
            creation_key: creationKeyRef.current,
            ...(existingPatient?.id ? { repeat_patient_id: existingPatient.id } : {}),
            ...(sourcePerson ? { source_person: sourcePerson } : {}),
            first_name: snapshot.draft.firstName.trim(),
            last_name: snapshot.draft.lastName.trim(),
            email: snapshot.draft.email.trim() || null,
            phone: snapshot.draft.phone.trim() || null,
            date_of_birth: snapshot.draft.birthDate || null,
            trusted_contacts: snapshot.draft.trustedContacts.map((contact) => ({
              id: contact.id,
              related_patient_id: contact.relatedPatientId || null,
              name: contact.name.trim(),
              phone: contact.phone.trim() || null,
              email: contact.email.trim() || null,
              relation: contact.relation.trim() || null,
              birth_date: contact.birthDate || null,
              address: contact.address.trim() || null,
            })),
            source: "manual",
            country: snapshot.draft.country.trim() || null,
            ...(newLeadCustody && isMinor(snapshot.draft.birthDate, new Date()) ? { custody: newLeadCustody } : {}),
            // Only staff's own comment goes with the new lead; the client-visible wishes
            // (`notes`) are written by the update that follows (QA 2026-11-10, C-F1).
            internal_note: snapshot.draft.servicesInternalNote.trim() || null,
          });
          targetLeadId = created.id;
          hydrated.current = targetLeadId;
          lastPersistedLeadIdRef.current = targetLeadId;
          const portalPassword = created.portal_account?.one_time_password;
          if (created.portal_account?.reused) {
            pendingParentProfileLeadRef.current = created.id;
            toast.success(lang === "de" ? "Bestehender Elternzugang verknüpft. Passwort und Zugang zu den Kindern bleiben erhalten." : "Подключён существующий аккаунт родителя. Пароль и доступ к детям сохранены.");
          }
          if (created.portal_account && portalPassword) {
            setIssuedPortalAccess({
              email: created.portal_account.email,
              password: portalPassword,
              firstName: snapshot.draft.firstName.trim(),
              language: snapshot.draft.language,
              leadId: created.id,
              userId: created.portal_account.user_id,
            });
          }
          if (created.prefilled_from_source) {
            // The server filled the empty fields from the source person: the
            // draft takes them before the first update (which sends every field).
            pendingParentProfileLeadRef.current = created.id;
            const notice = prefilledFromSourceNotice(created.prefilled_from_source, sourcePersonNameRef.current, tx);
            setPrefilledFromSource({ leadId: created.id, notice, pep: sourcePepHint(created.prefilled_from_source) });
            if (notice) toast.success(notice);
          }
        }

        // Creation can succeed while the profile GET fails. Keep this boundary
        // pending across Retry so its first update cannot erase inherited data.
        if (pendingParentProfileLeadRef.current === targetLeadId) {
          const profile = await fetchLeadDetail(targetLeadId);
          inheritedDraft = fillMissingIdentityNames(fillMissingParentProfile(snapshot.draft, profile), profile);
          Object.assign(payload, autosavePayload({ ...snapshot, draft: inheritedDraft }, previousWizardState, !lead?.prospect_patient_id));
          setDraft((current) => hydrated.current === targetLeadId && current
            ? fillMissingIdentityNames(fillMissingParentProfile(current, profile), profile)
            : current);
        }

        lastPersistedLeadIdRef.current = targetLeadId;
        stage = "lead-update";
        // The contacts go out only when staff changed them since they were
        // loaded. The list this wizard sent last is what the server has, even
        // before the next render knows it.
        const update = leadUpdateWithChangedContacts(
          payload,
          snapshot.draft.trustedContacts,
          lastSentTrustedContactsRef.current ?? trustedContactsBase,
        );
        await updateLeadWizard(targetLeadId, update.body);
        if (update.contacts) onContactsSavedRef.current?.();
        if (pendingParentProfileLeadRef.current === targetLeadId) pendingParentProfileLeadRef.current = null;
        if (hydrated.current !== targetLeadId) return;
        if (update.contacts) {
          lastSentTrustedContactsRef.current = update.contacts;
          setTrustedContactsBase(update.contacts);
        }
        const savedMinor = isMinor(snapshot.draft.birthDate, new Date());
        if (update.contacts || savedMinor !== savedMinorRef.current) {
          savedMinorRef.current = savedMinor;
          setRepresentationVersion((version) => version + 1);
        }

        let savedDraft = inheritedDraft;
        if (
          existingPatient?.id
          && !prospectPatientIdRef.current
          && !lead?.prospect_patient_id
        ) {
          stage = "prospect";
          const prospect = await createLeadProspect(targetLeadId, {
            attach_patient_id: existingPatient.id,
            hauptanfragegrund: snapshot.draft.concern.trim(),
            zuweiser: snapshot.draft.referrer.trim(),
          });
          if (prospect.patient_id !== existingPatient.id || !prospect.case_id) {
            throw new Error(tx(
              "Не удалось привязать повторное обращение к пациенту",
              "Die erneute Anfrage konnte dem Patienten nicht zugeordnet werden",
            ));
          }
          prospectPatientIdRef.current = prospect.patient_id;
          caseIdRef.current = prospect.case_id;
          prospectMergeOnlyRef.current = true;
          setCases([{ id: prospect.case_id }]);
        }

        if (initializing) {
          if (existingPatient?.id && caseIdRef.current) {
            const clinical = await loadPatientClinical(existingPatient.id);
            savedDraft = hydrateClinicalDraft(snapshot.draft, clinical, caseIdRef.current);
          }
          stage = "order-create";
          await createOrder({ source_lead_id: targetLeadId });
        }

        wizardStateBaseRef.current = payload.wizard_state;
        knownClientFormAnswersRef.current = { ...knownClientFormAnswers, ...clientFormPayloadValues(snapshot.draft) };
        if (initializing) {
          const freshTicket = leadLoadGuardRef.current.begin();
          const fresh = await fetchLeadDetail(targetLeadId);
          // A minor's repeat intake starts with the patient's parents as
          // trusted contacts (server prefill): the draft takes them, so the
          // representatives, "Кто платит" and a later contact save see them
          // instead of an empty list that would remove them.
          const freshContacts = storedTrustedContactDrafts(fresh.trusted_contacts, draftFromLead(fresh).trustedContacts);
          if (snapshot.draft.trustedContacts.length === 0 && freshContacts.length > 0) {
            const base = trustedContactsPayload(freshContacts);
            lastSentTrustedContactsRef.current = base;
            setTrustedContactsBase(base);
            savedDraft = { ...savedDraft, trustedContacts: freshContacts };
            setDraft((current) => current && current.trustedContacts.length === 0 && hydrated.current === targetLeadId
              ? { ...current, trustedContacts: freshContacts }
              : current);
            setRepresentationVersion((version) => version + 1);
          }
          if (leadLoadGuardRef.current.claim(freshTicket)) setLead(fresh);
        }
        lastSavedAutosaveSignatureRef.current = signature;
        setServerMasterError(null);
        setServerContactError(null);
        if (currentAutosaveSignatureRef.current === signature) {
          if (savedDraft !== snapshot.draft) {
            const savedSignature = autosaveSnapshotSignature({ ...snapshot, draft: savedDraft });
            setDraft(savedDraft);
            currentAutosaveSignatureRef.current = savedSignature;
            lastSavedAutosaveSignatureRef.current = savedSignature;
          }
          setAutosaveError("");
          setAutosaveStatus("saved");
        } else {
          setAutosaveStatus("dirty");
        }
        // Publish the ID only after bootstrap completes. Otherwise the reload
        // triggered by onCreated races with attachment and hides save failures.
        if (initializing) {
          setCreatedLeadId(targetLeadId);
          onCreated?.(targetLeadId);
        }
      } catch (nextError) {
        if (
          (hydrated.current === targetLeadId || (!targetLeadId && hydrated.current === "__new__")) &&
          currentAutosaveSignatureRef.current === signature
        ) {
          if (isLeadConvertedError(nextError)) {
            // The lead got its patient meanwhile: nothing to save here any more (QA 2026-10-25).
            setConvertedByServer(true);
            setAutosaveError("");
            setAutosaveStatus("saved");
            if (targetLeadId) void fetchLeadDetail(targetLeadId).then(setLead).catch(() => undefined);
            throw nextError;
          }
          setExistingParentPatientId(existingParentPatientFromError(nextError)?.patientId ?? null);
          const refusedField = SERVER_MASTER_FIELDS[leadServerFieldError(nextError) ?? ""];
          const refusalText = (sourcePerson ? knownPersonContactRefusal(nextError, tx) : null)
            ?? errorText(nextError, tx);
          setServerMasterError(refusedField ? { field: refusedField, message: refusalText } : null);
          const refusedContact = leadServerContactError(nextError);
          setServerContactError(refusedContact ? { contactId: refusedContact.contactId, message: errorText(nextError, tx) } : null);
          setAutosaveError(refusalText);
          setAutosaveErrorDetail(autosaveErrorDetailText(stage, nextError));
          setAutosaveStatus("error");
        }
        throw nextError;
      }
    };

    const queued = saveQueueRef.current.then(run, run);
    saveQueueRef.current = queued.then(
      () => undefined,
      () => undefined,
    );
    return queued;
  }, [existingPatient?.id, hydrateClinicalDraft, lead?.primary_language, lead?.prospect_patient_id, leadId, loadPatientClinical, newLeadCustody, onCreated, sourcePerson, trustedContactsBase, tx]);

  useEffect(() => {
    if (!open || !autosaveSnapshot || loading) return;
    // Nothing is saved for a converted lead (the server would answer 409 `lead_converted`).
    if (leadConverted) return;

    const signature = autosaveSnapshotSignature(autosaveSnapshot);
    currentAutosaveSignatureRef.current = signature;

    if (signature === lastSavedAutosaveSignatureRef.current) {
      setAutosaveError("");
      setAutosaveStatus("saved");
      return;
    }

    setAutosaveError("");
    setAutosaveStatus("dirty");
    if (!leadId) return;
    const timer = window.setTimeout(() => {
      void persistSnapshot(autosaveSnapshot, false, signature).catch(() => undefined);
    }, AUTOSAVE_DELAY_MS);

    return () => window.clearTimeout(timer);
  }, [
    autosaveSnapshot,
    leadConverted,
    leadId,
    loading,
    open,
    persistSnapshot,
  ]);

  const autosaveSnapshotRef = useRef<AutosaveSnapshot | null>(autosaveSnapshot);
  useEffect(() => {
    autosaveSnapshotRef.current = autosaveSnapshot;
  }, [autosaveSnapshot]);
  useEffect(() => {
    flushLeadAutosaveRef.current = async () => {
      await saveQueueRef.current;
      const snapshot = autosaveSnapshotRef.current;
      if (!snapshot || !leadId || leadConverted) return;
      const signature = autosaveSnapshotSignature(snapshot);
      if (signature === lastSavedAutosaveSignatureRef.current) return;
      currentAutosaveSignatureRef.current = signature;
      await persistSnapshot(snapshot, true, signature);
    };
  }, [leadConverted, leadId, persistSnapshot]);

  const patch = <K extends keyof Draft>(key: K, value: Draft[K]) => {
    setError("");
    clearServerValidation();
    setServerMasterError((current) => current?.field === key ? null : current);
    setDraft((current) => current ? { ...current, [key]: value } : current);
  };

  const changeDiscoverySource = (value: string) => {
    setError("");
    clearServerValidation();
    setReferrerSearch("");
    setDraft((current) => current ? {
      ...current,
      discoverySource: value,
      ...(value === "customer_referral"
        ? {}
        : { referrerPatientId: "", referrerPatientLabel: "" }),
      ...(value === "other" ? {} : { discoverySourceOther: "" }),
    } : current);
  };

  const changeReferrerPatient = (patientId: string) => {
    const selected = referrerPatients.find((patient) => patient.id === patientId);
    setError("");
    clearServerValidation();
    setDraft((current) => current ? {
      ...current,
      referrerPatientId: patientId,
      referrerPatientLabel: selected ? referrerPatientOptionLabel(selected) : "",
    } : current);
  };

  const patchAml = <K extends keyof AmlEnhancedDueDiligenceDraft>(
    key: K,
    value: AmlEnhancedDueDiligenceDraft[K],
  ) => {
    setAmlSheetError("");
    if (key === "internalRiskAnalysis" || key === "individualReview") {
      amlRiskFindingTouchedRef.current = true;
    }
    setDraft((current) => current ? {
      ...current,
      amlEnhancedDueDiligence: {
        ...current.amlEnhancedDueDiligence,
        [key]: value,
      },
    } : current);
  };

  /**
   * Residence, every citizenship and a third-party payer's countries are the
   * facts of the AML forms. Owner rule 2026-10-07: only a new black-list
   * country requires the check — it fills the reason and opens the review
   * sheet; a country of the longer high-risk list stays a hint.
   */
  function handleAmlCountryChange(change: {
    country?: string | null;
    citizenships?: string[];
    payerCountries?: readonly string[];
  }) {
    const country = change.country !== undefined ? change.country : draft?.country;
    const citizenships = change.citizenships ?? draft?.citizenships ?? [];
    const nextPayerCountries = [...(change.payerCountries ?? payerCountries), ...representativeAmlCountries];
    const nextRisk = amlRiskForCountries(
      riskCountryLists,
      country,
      ...citizenships,
      ...nextPayerCountries,
    );
    const boxes = amlCountryBoxes(riskCountryLists, country, citizenships, nextPayerCountries);
    const newBlacklistCountry = nextRisk?.countries.some((code) => (
      isBlacklistCountry(code, riskCountryLists) && !amlRisk?.countries.includes(code)
    )) ?? false;
    const affectedThirdCountry = nextRisk?.countries
      .map((code) => countryLabel(code, "de"))
      .join(", ") ?? "";
    // A new black-list country requires the check: the internal risk
    // analysis established the risk (see `openAmlSheet`).
    const internalRiskByRule = newBlacklistCountry
      && !amlRiskFindingTouchedRef.current
      && wizardDocuments.enhanced_due_diligence.length === 0;
    setError("");
    clearServerValidation();
    setDraft((current) => current ? {
      ...current,
      ...(change.country !== undefined ? { country: change.country ?? "" } : {}),
      ...(change.citizenships ? { citizenships: normalizeCitizenships(change.citizenships) } : {}),
      amlEnhancedDueDiligence: nextRisk ? {
        ...current.amlEnhancedDueDiligence,
        ...(internalRiskByRule ? { internalRiskAnalysis: true } : {}),
        affectedThirdCountry,
        highRiskCountryResident: boxes.resident,
        highRiskCountryTransaction: boxes.transaction || current.amlEnhancedDueDiligence.highRiskCountryTransaction,
        // A stated reason answers "erhöhtes Risiko" on the GwG sheet: only
        // the black list fills it by itself.
        riskReason: current.amlEnhancedDueDiligence.riskReason || (
          nextRisk.tier === "blacklist"
            ? AUTOMATIC_BLACKLIST_RISK_REASON
            : ""
        ),
      } : {
        ...current.amlEnhancedDueDiligence,
        affectedThirdCountry: "",
        highRiskCountryResident: false,
        // The country tick goes with the country it was set for.
        highRiskCountryTransaction: current.amlEnhancedDueDiligence.affectedThirdCountry
          ? false
          : current.amlEnhancedDueDiligence.highRiskCountryTransaction,
      },
    } : current);
    // Only for an existing lead: before the lead is created the form has no
    // patient to attach the check to — the banner informs instead (QA 2026-10-10).
    if (newBlacklistCountry && leadId) {
      setAmlSheetError("");
      setAmlSheetOpen(true);
      void prefillAmlFromLeadAnswers();
    }
  }

  /**
   * The lead's and the payer's answers fill the empty fields of the check
   * (source of funds, PEP details, sanctions links, proofs of the funds;
   * QA 2026-10-10). What staff typed stays; a failed load changes nothing.
   */
  async function prefillAmlFromLeadAnswers(options: { fresh?: boolean } = {}) {
    const targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
    if (!targetLeadId) return;
    let intake: Awaited<ReturnType<typeof fetchLeadPortalIntake>>;
    const freshPayerLink = options.fresh ? reloadPayerLink() : null;
    try {
      intake = await fetchLeadPortalIntake(targetLeadId);
    } catch {
      intake = null;
    }
    const payerState = (freshPayerLink ? await freshPayerLink : null) ?? payerLink.data;
    const prefill = amlPrefillFromLeadAnswers({
      identification: intake?.identification_hidden ? null : intake?.identification,
      enhancedDetails: intake?.enhanced_details,
      payer: payerState?.questionnaire,
      countryName: (code) => countryLabel(code, "de"),
    });
    setDraft((current) => current ? {
      ...current,
      amlEnhancedDueDiligence: applyAmlLeadPrefill(current.amlEnhancedDueDiligence, prefill),
    } : current);
  }

  /** Opens the enhanced check: required by the rule, or filled voluntarily. */
  function openAmlSheet() {
    const affectedThirdCountry = amlRisk?.countries
      .map((code) => countryLabel(code, "de"))
      .join(", ") ?? "";
    // "Interne Risikoanalyse" is ticked only when the enhanced check is
    // required; a voluntary check is the finding of the individual review
    // (QA 2026-10-11, as the server prints it). Until a check document
    // exists — and unless staff set the boxes themselves — they follow the rule.
    const riskFindingFollowsRule = !amlRiskFindingTouchedRef.current
      && wizardDocuments.enhanced_due_diligence.length === 0;
    setDraft((current) => {
      if (!current) return current;
      // Residence only for the patient's own country (QA 2026-10-10 B4).
      const boxes = amlCountryBoxes(riskCountryLists, current.country, current.citizenships, [...payerCountries, ...representativeAmlCountries]);
      // What the form once filled in for a listed country that no longer counts (a parent
      // who stopped paying) goes with it; a recorded check keeps its form (QA 2026-11-10, C-F3).
      // Only once the server's check and the country lists are known: nothing is dropped on a guess.
      const rulesKnown = Boolean(enhancedCheck) && riskCountryLists.blacklist.length + riskCountryLists.highRisk.length > 0;
      const stale = rulesKnown && !amlRisk && !amlRequired && wizardDocuments.enhanced_due_diligence.length === 0
        ? withoutStaleCountryFindings(current.amlEnhancedDueDiligence, riskCountryLists, countryCodeFromStoredValue)
        : null;
      return {
        ...current,
        amlEnhancedDueDiligence: {
          ...(stale ?? current.amlEnhancedDueDiligence),
          ...(riskFindingFollowsRule
            ? {
                internalRiskAnalysis: amlRequired,
                individualReview: !amlRequired || current.amlEnhancedDueDiligence.individualReview,
              }
            : {}),
          affectedThirdCountry: (stale ?? current.amlEnhancedDueDiligence).affectedThirdCountry || affectedThirdCountry,
          ...(amlRisk ? {
            highRiskCountryResident: boxes.resident,
            highRiskCountryTransaction: boxes.transaction || current.amlEnhancedDueDiligence.highRiskCountryTransaction,
          } : {}),
        },
      };
    });
    setAmlSheetError("");
    setAmlSheetOpen(true);
    // The payer may have sent the own link while the wizard was open: the
    // form shows the payer's sent funds and occupation, not a stale empty
    // choice (QA 2026-11-10 C-2, owner decision 2026-11-10).
    void reloadPayer();
    void prefillAmlFromLeadAnswers({ fresh: true });
    void loadAmlReviewers();
  }

  /** The reviewers to choose from; the one who opened the check fills an empty field. */
  async function loadAmlReviewers() {
    if (!leadId) return;
    try {
      const response = await apiFetch<{ reviewers?: { id: string; name: string }[]; me?: string }>(
        `/leads/${leadId}/aml-reviewers`,
      );
      const reviewers = (response.reviewers ?? []).filter((reviewer) => reviewer.name);
      setAmlReviewers(reviewers);
      const me = reviewers.find((reviewer) => reviewer.id === response.me);
      if (me) {
        setDraft((current) => current && !current.amlEnhancedDueDiligence.reviewerName.trim()
          ? { ...current, amlEnhancedDueDiligence: { ...current.amlEnhancedDueDiligence, reviewerName: me.name } }
          : current);
      }
    } catch {
      // The field stays free text.
    }
  }

  /**
   * A PEP is a fact (row b of the GwG sheet) and an amber hint: since the
   * owner's rule of 2026-10-07 it neither requires the enhanced check nor
   * fills its reason — staff decide and open the check themselves.
   */
  function handleAmlPepChange(
    key: "pepContractPartner" | "pepBeneficialOwner" | "pepStatusChecked",
    checked: boolean,
  ) {
    setError("");
    clearServerValidation();
    setDraft((current) => current ? {
      ...current,
      amlEnhancedDueDiligence: {
        ...current.amlEnhancedDueDiligence,
        [key]: checked,
        // The stored day and reviewer describe the old decision; the server stamps the saved one.
        pepReviews: withoutPepReviewStamp(current.amlEnhancedDueDiligence.pepReviews, PEP_SUBJECT_PATIENT),
      },
    } : current);
  }

  /** Staff's PEP review of a representative or the payer (owner decision 2026-10-23). */
  function handleAmlPepReviewChange(subject: string, patch: { checked?: boolean; isPep?: boolean }) {
    setError("");
    clearServerValidation();
    setDraft((current) => current ? {
      ...current,
      amlEnhancedDueDiligence: {
        ...current.amlEnhancedDueDiligence,
        pepReviews: withPepReview(current.amlEnhancedDueDiligence.pepReviews, subject, patch),
      },
    } : current);
  }

  const toggleSpecializationWorkType = (workTypeId: string, checked: boolean) => {
    setError("");
    clearServerValidation();
    setDraft((current) => {
      if (!current) return current;
      const selected = new Set(current.selectedSpecializationWorkTypeIds);
      if (checked) selected.add(workTypeId);
      else selected.delete(workTypeId);
      return {
        ...current,
        selectedSpecializationWorkTypeIds: [...selected],
      };
    });
  };

  // Work types of a specialty removed before its list loaded leave the selection once the lists
  // are known: the cost estimate prints every selected id (QA 2026-10-30).
  useEffect(() => {
    if (!draft) return;
    const chosen = draft.specialties.map((value) => specialties.find((item) => specializationValue(item) === value));
    if (chosen.some((item) => !item || !workTypesBySpecialization[item.id])) return;
    const allowed = new Set(chosen.flatMap((item) => (item ? workTypesBySpecialization[item.id] ?? [] : []).map((workType) => workType.id)));
    if (draft.selectedSpecializationWorkTypeIds.every((id) => allowed.has(id))) return;
    setDraft((current) => current
      ? { ...current, selectedSpecializationWorkTypeIds: current.selectedSpecializationWorkTypeIds.filter((id) => allowed.has(id)) }
      : current);
  }, [draft, specialties, workTypesBySpecialization]);

  const removeSpecializationSelection = (value: string) => {
    const specialization = specialties.find(
      (item) => specializationValue(item) === value,
    );
    const removedWorkTypeIds = new Set(
      specialization
        ? (workTypesBySpecialization[specialization.id] ?? []).map((item) => item.id)
        : [],
    );
    setError("");
    clearServerValidation();
    setDraft((current) => {
      if (!current) return current;
      const remainingSpecialties = current.specialties.filter(
        (item) => item !== value,
      );
      const stillAvailableWorkTypeIds = new Set(
        remainingSpecialties.flatMap((specialtyValue) => {
          const remainingSpecialization = specialties.find(
            (item) => specializationValue(item) === specialtyValue,
          );
          return remainingSpecialization
            ? (workTypesBySpecialization[remainingSpecialization.id] ?? []).map(
                (item) => item.id,
              )
            : [];
        }),
      );
      return {
        ...current,
        specialties: remainingSpecialties,
        selectedSpecializationWorkTypeIds:
          current.selectedSpecializationWorkTypeIds.filter(
            (id) =>
              !removedWorkTypeIds.has(id) ||
              stillAvailableWorkTypeIds.has(id),
          ),
      };
    });
  };

  // `guardian`: opened from the block "Родитель или законный представитель" of
  // a minor — the editor asks explicitly for mother, father or guardian.
  const openNewTrustedContact = (guardian = false) => {
    setTrustedContactEditorError("");
    setTrustedContactRelationError("");
    setTrustedContactEmailError("");
    setTrustedContactPhoneError("");
    setTrustedContactBirthDateError("");
    setGuardianSearch("");
    setTrustedContactEditorGuardian(guardian);
    setTrustedContactFromPeople(false);
    setTrustedContactPendingDetails(EMPTY_REPRESENTATIVE_DETAILS);
    setTrustedContactCandidatePrefill(null);
    setTrustedContactBillingRole("");
    setTrustedContactBillingRoleError("");
    setTrustedContactEditor(emptyTrustedContact());
  };

  // What a parent is for the invoices: the choice still to be written, else as stored.
  const storedParentBillingRole = (contactId: string) => {
    const intake = step1Portal.intake && step1Portal.intake.lead_id === leadId ? step1Portal.intake : null;
    return parentBillingRole(
      contactId,
      intake ? intake.billing ?? null : undefined,
      payer.data ? payer.data.declaration ?? null : undefined,
      intake?.representation?.representatives.find((person) => person.id === contactId),
    );
  };
  const parentBillingRoleOfContact = (contactId: string) =>
    pendingBillingRolesRef.current.get(contactId) ?? storedParentBillingRole(contactId);

  const openTrustedContact = (contact: TrustedContactDraft, guardian = false) => {
    setTrustedContactEditorError("");
    setTrustedContactRelationError("");
    setTrustedContactEmailError("");
    setTrustedContactPhoneError("");
    setTrustedContactBirthDateError("");
    setGuardianSearch("");
    setTrustedContactEditorGuardian(guardian);
    setTrustedContactPendingDetails(pendingRepresentativeDetailsRef.current.get(contact.id) ?? EMPTY_REPRESENTATIVE_DETAILS);
    setTrustedContactCandidatePrefill(null);
    setTrustedContactBillingRole(guardian ? parentBillingRoleOfContact(contact.id) ?? "" : "");
    setTrustedContactBillingRoleError("");
    setTrustedContactEditor({ ...contact });
  };

  // Whether the server knows the contact as a representative of this lead.
  const representativeOnFile = (contactId: string) => Boolean(
    leadId
    && step1Portal.intake?.lead_id === leadId
    && step1Portal.intake.representation?.representatives.some((person) => person.id === contactId),
  );

  const closeTrustedContactEditor = () => {
    trustedContactDetailsDraftRef.current = null;
    setTrustedContactCandidatePrefill(null);
    setTrustedContactEditor(null);
    setTrustedContactEditorError("");
    setTrustedContactRelationError("");
    setTrustedContactEmailError("");
    setTrustedContactPhoneError("");
    setTrustedContactBirthDateError("");
  };

  const patchTrustedContactEditor = <K extends keyof TrustedContactDraft>(
    key: K,
    value: TrustedContactDraft[K],
  ) => {
    if (key === "name" && trustedContactEditorError) setTrustedContactEditorError("");
    if (key === "relation") setTrustedContactRelationError("");
    if (key === "email") setTrustedContactEmailError("");
    if (key === "phone" || key === "email") setTrustedContactPhoneError("");
    if (key === "birthDate") setTrustedContactBirthDateError("");
    setTrustedContactEditor((current) => current ? { ...current, [key]: value } : current);
  };

  const guardianCandidateLabel = (candidate: LeadGuardianCandidate) => [
    candidate.source === "lead"
      ? tx("Лид", "Lead")
      : candidate.source === "contact"
        ? tx("Представитель из другой заявки", "Vertreter aus einer anderen Anfrage")
        : candidate.display_id,
    [candidate.first_name, candidate.last_name].filter(Boolean).join(" "),
    candidate.email,
  ].filter(Boolean).join(" · ");

  const changeGuardianPatient = (candidateId: string) => {
    const selected = guardianPatients.find((patient) => `${patient.source}:${patient.id}` === candidateId);
    setSelectedGuardianCandidate(candidateId);
    // The GwG block takes what the system holds for the person, in its empty
    // fields only (DEV 2026-10-26: a father picked from the patients left it
    // empty and staff typed his address again). A field still holding the
    // previous pick's value follows the new pick.
    const details = selected ? guardianCandidateDetails(selected) : null;
    const idDocument = (selected?.source === "patient" || selected?.source === "contact") && !selected.contact_hidden && (selected.id_document_number || selected.id_document_type)
      ? {
          type: selected.id_document_type ?? null,
          number: selected.id_document_number ?? null,
          validUntil: selected.id_valid_until ?? null,
          issuingAuthority: selected.id_issuing_authority ?? null,
          issuingCountry: selected.id_issuing_country ?? null,
          issuedOn: selected.id_issued_on ?? null,
        }
      : null;
    const previous = trustedContactCandidatePrefill?.values ?? null;
    if (details || previous) {
      setTrustedContactPendingDetails((current) => (
        fillEmptyRepresentativeDetails(current, details ?? EMPTY_REPRESENTATIVE_DETAILS, previous).details
      ));
    }
    setTrustedContactCandidatePrefill(selected && (details || idDocument || previous) ? {
      key: candidateId,
      values: details ?? EMPTY_REPRESENTATIVE_DETAILS,
      hasDetails: Boolean(details),
      source: selected.source,
      displayId: selected.display_id,
      document: idDocument,
    } : null);
    setTrustedContactEditor((current) => current ? {
      ...current,
      relatedPatientId: selected?.patient_record_id ?? "",
      relatedPatientLabel: selected ? guardianCandidateLabel(selected) : "",
      ...(selected ? {
        name: [selected.first_name, selected.last_name].filter(Boolean).join(" "),
      } : {}),
      // Without `patients.view` (Sales) a patient row carries only the name and
      // number (owner 2026-10-23): what staff typed for the contact stays.
      ...(selected && !selected.contact_hidden ? {
        email: selected.email ?? "",
        phone: selected.phone ?? "",
        birthDate: selected.birth_date ?? "",
        address: selected.address ?? "",
      } : {}),
    } : current);
  };

  const saveTrustedContact = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!trustedContactEditor) return;
    const name = trustedContactEditor.name.trim();
    if (!name) {
      setTrustedContactEditorError(tx("Укажите имя контактного лица", "Name der Kontaktperson angeben"));
      return;
    }
    // The cabinet's passport-name rule, here too: the server refuses the same (422 `trusted_contact_name_invalid`).
    if (nameNeedsLatinSpelling(name)) {
      setTrustedContactEditorError(passportNameRuleText(tx));
      return;
    }
    // The same person once only (QA 2026-11-11, F2: a repeat request held every parent twice).
    const twin = duplicateTrustedContact({ ...trustedContactEditor, name }, draft?.trustedContacts ?? []);
    if (twin) {
      setTrustedContactEditorError(tx(
        `${twin.name} уже есть в списке — откройте эту запись вместо новой`,
        `${twin.name} ist bereits in der Liste — bitte diesen Eintrag öffnen statt einen neuen anzulegen`,
      ));
      return;
    }
    if (trustedContactEditorGuardian && !["mother", "father", "guardian"].includes(trustedContactEditor.relation)) {
      setTrustedContactRelationError(tx("Укажите, кто представляет ребёнка: мать, отец или опекун", "Bitte Mutter, Vater oder Vormund auswählen"));
      return;
    }
    // What the server has for this contact: an older value it keeps is not
    // checked again (owner 2026-10-22), as on the server.
    const storedContact = trustedContactsBaseRef.current.find((contact) => contact.id === trustedContactEditor.id);
    if (trustedContactEditor.email.trim() && !isValidEmailAddress(trustedContactEditor.email)) {
      setTrustedContactEmailError(tx("Введите корректный адрес электронной почты", "Gültige E-Mail-Adresse eingeben"));
      return;
    }
    // Only an address set or changed on this card is judged by its domain, as
    // on the server (B-1a): the stored one never blocks saving another field.
    const trustedContactNoMail = emailChangedOnSave(trustedContactEditor.email, storedContact?.email)
      ? knownNoMailEmailError(trustedContactEditor.email, lang)
      : null;
    if (trustedContactNoMail) {
      setTrustedContactEmailError(trustedContactNoMail);
      return;
    }
    const contactPhone = trustedContactEditor.phone.trim();
    if (!personPhoneAcceptable(contactPhone, storedContact?.phone)) {
      setTrustedContactPhoneError(tx(
        "Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .",
        "Gültige Telefonnummer eingeben: mindestens 6 Ziffern, nur Ziffern, +, Leerzeichen, ( ) - / .",
      ));
      return;
    }
    // A parent is reached and gets the access through these (the minor's check asks for one).
    if (trustedContactEditorGuardian && !contactPhone && !trustedContactEditor.email.trim()) {
      setTrustedContactPhoneError(tx("Укажите e-mail или телефон представителя", "E-Mail oder Telefonnummer der Vertretung angeben"));
      return;
    }
    const contactBirthDate = trustedContactEditor.birthDate;
    if (contactBirthDate && (contactBirthDate > appDateKey() || contactBirthDate < EARLIEST_BIRTH_DATE)) {
      setTrustedContactBirthDateError(tx(
        "Дата рождения не может быть в будущем или раньше 01.01.1900",
        "Das Geburtsdatum darf nicht in der Zukunft oder vor dem 01.01.1900 liegen",
      ));
      return;
    }
    // A parent, guardian or representative is of full age, as in the cabinet and on
    // the server (owner 2026-10-24); a stored entry keeps saving as it is.
    if (representativeMinorOnSave(
      trustedContactEditor,
      storedContact ? { relation: storedContact.relation ?? "", birthDate: storedContact.birth_date ?? "" } : undefined,
      appDateKey(),
    )) {
      setTrustedContactBirthDateError(tx(
        "Родитель или представитель должен быть совершеннолетним (18+)",
        "Ein Elternteil oder eine Vertretung muss volljährig sein (18+)",
      ));
      return;
    }
    // A guardian (Vormund) of a minor needs the custody "guardian" (owner
    // 2026-10-22, the server refuses it too); a contact stored as guardian
    // before keeps saving as it is. While the portal state is still loading
    // the custody is unknown here: the server decides (DEV 2026-10-24: the
    // editor refused «Опекун» before the state arrived).
    const knownCustody = leadId ? step1Portal.intake?.representation?.custody : newLeadCustody;
    if (
      draft
      && isMinor(draft.birthDate, new Date())
      && isLegalGuardianRelation(trustedContactEditor.relation)
      && !isLegalGuardianRelation(storedContact?.relation ?? "")
      && (!leadId || step1Portal.intake?.representation != null)
      && knownCustody !== "guardian"
    ) {
      setTrustedContactRelationError(tx(
        "Опекун возможен только при опеке по решению суда; для родителя выберите Мать или Отец",
        "Vormund ist nur bei gerichtlich angeordneter Vormundschaft möglich; für einen Elternteil Mutter oder Vater wählen",
      ));
      return;
    }
    // A paying parent stops paying only once someone else is the payer (the
    // server refuses it too, 409 `payer_still_this_parent`).
    const storedBillingRole = trustedContactEditorGuardian ? storedParentBillingRole(trustedContactEditor.id) : null;
    if (
      trustedContactBillingRole
      && (storedBillingRole === "recipient_and_payer" || storedBillingRole === "payer")
      && trustedContactBillingRole !== "recipient_and_payer"
      && trustedContactBillingRole !== "payer"
    ) {
      setTrustedContactBillingRoleError(tx(
        "Этот родитель сейчас плательщик. Сначала назначьте плательщиком другого родителя или третье лицо.",
        "Dieser Elternteil ist derzeit Zahler. Bitte zuerst den anderen Elternteil oder eine dritte Person als Zahler festlegen.",
      ));
      return;
    }

    // A representative on file: the citizenships and birth data typed in the
    // details form go with the contact in the wizard save, so the GwG row and
    // the country triggers follow (F-11, QA 2026-10-25: «Сохранить» dropped
    // them); changed address parts are written on their own endpoint.
    const detailsDraft = leadId && trustedContactDetailsDraftRef.current?.contactId === trustedContactEditor.id
      ? trustedContactDetailsDraftRef.current
      : null;
    // A value the details form marks as too long stops the save, as its own button did (V-A4).
    if (detailsDraft && Object.keys(representativeDetailsErrors(detailsDraft.draft, detailsDraft.loaded)).length > 0) {
      // The field itself says what is wrong; the name field is not the place for it.
      toast.error(tx(
        "Исправьте отмеченные поля в блоке «Адрес и данные для анкеты GwG»",
        "Bitte die markierten Felder unter „Anschrift und Angaben für den GwG-Bogen“ korrigieren",
      ));
      return;
    }
    const changedDetails = detailsDraft ? changedRepresentativeDetails(detailsDraft.draft, detailsDraft.loaded) : undefined;
    const normalizedContact: TrustedContactDraft = {
      ...trustedContactEditor,
      name,
      phone: trustedContactEditor.phone.trim(),
      email: trustedContactEditor.email.trim(),
      relation: trustedContactEditor.relation.trim(),
      address: trustedContactEditor.address.trim(),
      ...(changedDetails
        ? { representativeDetails: { ...trustedContactEditor.representativeDetails, ...changedDetails } }
        : {}),
    };
    if (leadId && detailsDraft) {
      const { draft: typed, loaded } = detailsDraft;
      const addressChanged = (["address_supplement", "street", "zip", "city", "country"] as const)
        .some((key) => (typed[key] ?? "").trim() !== (loaded[key] ?? "").trim());
      if (addressChanged) {
        const addressOnly: RepresentativeDetails = {
          ...loaded,
          address_supplement: typed.address_supplement ?? "",
          street: typed.street,
          zip: typed.zip,
          city: typed.city,
          country: typed.country,
        };
        try {
          const representation = await updateLeadRepresentativeDetails(leadId, trustedContactEditor.id, addressOnly, loaded);
          if (representation) step1Portal.applyRepresentation(representation);
        } catch (cause: unknown) {
          setServerContactError({ contactId: trustedContactEditor.id, message: errorText(cause, tx) });
        }
      }
    }
    // A parent not on file yet: the address and citizenships entered on the
    // card are written once the autosave has created the parent.
    if (trustedContactEditorGuardian && !representativeOnFile(normalizedContact.id)) {
      if (representativeDetailsChanged(trustedContactPendingDetails, EMPTY_REPRESENTATIVE_DETAILS)) {
        pendingRepresentativeDetailsRef.current.set(normalizedContact.id, trustedContactPendingDetails);
      } else {
        pendingRepresentativeDetailsRef.current.delete(normalizedContact.id);
      }
      setPendingRepresentativeDetailsVersion((version) => version + 1);
    }
    // A parent picked from another lead brings that lead's identity document
    // (owner 2026-11-04): written to the new parent once it is on file.
    const pickedDocument = trustedContactCandidatePrefill?.source === "contact"
      ? trustedContactCandidatePrefill.document
      : null;
    if (trustedContactEditorGuardian && pickedDocument && !representativeOnFile(normalizedContact.id)) {
      pendingRepresentativeDocumentsRef.current.set(normalizedContact.id, {
        id_document_type: pickedDocument.type,
        id_document_number: pickedDocument.number,
        id_issuing_authority: pickedDocument.issuingAuthority ?? null,
        id_issuing_country: pickedDocument.issuingCountry ?? null,
        id_issued_on: pickedDocument.issuedOn ?? null,
        id_valid_until: pickedDocument.validUntil,
        id_document_unreadable: false,
      });
      setPendingBillingRolesVersion((version) => version + 1);
    }
    // The parent's role for the invoices (owner 2026-11-02): written to the
    // lead's recipient and payer at once, or after the autosave for a new parent.
    if (
      trustedContactEditorGuardian
      && leadId
      && trustedContactBillingRole
      && trustedContactBillingRole !== storedParentBillingRole(normalizedContact.id)
    ) {
      if (representativeOnFile(normalizedContact.id)) {
        pendingBillingRolesRef.current.delete(normalizedContact.id);
        void applyParentBillingRole(normalizedContact.id, trustedContactBillingRole);
      } else {
        pendingBillingRolesRef.current.set(normalizedContact.id, trustedContactBillingRole);
        setPendingBillingRolesVersion((version) => version + 1);
      }
    }
    setError("");
    clearServerValidation();
    setServerContactError((current) => current?.contactId === normalizedContact.id ? null : current);
    setDraft((current) => {
      if (!current) return current;
      const exists = current.trustedContacts.some((contact) => contact.id === normalizedContact.id);
      return {
        ...current,
        trustedContacts: exists
          ? current.trustedContacts.map((contact) => (
              contact.id === normalizedContact.id ? normalizedContact : contact
            ))
          : [...current.trustedContacts, normalizedContact],
      };
    });
    closeTrustedContactEditor();
  };

  const removeTrustedContact = async (contact: TrustedContactDraft) => {
    setBusy(`remove-contact-${contact.id}`);
    setError("");
    clearServerValidation();
    try {
      // Serialize removal with autosave. A new contact not saved yet only
      // leaves the draft; unrelated unfinished fields need not be valid.
      const run = async () => {
        const stored = lastSentTrustedContactsRef.current ?? trustedContactsBaseRef.current;
        if (leadId && stored.some((item) => item.id === contact.id)) {
          step1Portal.applyRepresentation(await removeLeadTrustedContact(leadId, contact.id));
        }
        const remaining = (autosaveSnapshot?.draft.trustedContacts ?? [])
          .filter((item) => item.id !== contact.id);
        const baseline = stored.filter((item) => item.id !== contact.id);
        trustedContactsBaseRef.current = baseline;
        lastSentTrustedContactsRef.current = baseline;
        setTrustedContactsBase(baseline);
        if (autosaveSnapshot) {
          const signature = autosaveSnapshotSignature({
            ...autosaveSnapshot,
            draft: { ...autosaveSnapshot.draft, trustedContacts: remaining },
          });
          currentAutosaveSignatureRef.current = signature;
          if (leadId && lastSavedAutosaveSignatureRef.current === autosaveSnapshotSignature(autosaveSnapshot)) {
            lastSavedAutosaveSignatureRef.current = signature;
          }
        }
        setDraft((current) => current ? {
          ...current,
          trustedContacts: current.trustedContacts.filter((item) => item.id !== contact.id),
        } : current);
        setRepresentationVersion((version) => version + 1);
        setTrustedContactRemoval(null);
        toast.success(tx(`Контакт «${contact.name}» удалён из обращения`, `Kontakt „${contact.name}“ aus der Anfrage entfernt`));
      };
      const queued = saveQueueRef.current.then(run, run);
      saveQueueRef.current = queued.then(() => undefined, () => undefined);
      await queued;
    } catch (nextError) {
      setTrustedContactRemoval(null);
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  };

  /**
   * A contact whose GwG data were entered in the lead cabinet cannot simply be
   * removed through a list save (the server keeps it). This optional action
   * clears only those data; the contact and uploaded documents stay.
   */
  const removeRepresentativeGwgData = async (contact: TrustedContactDraft) => {
    if (!leadId) return;
    setBusy(`remove-gwg-data-${contact.id}`);
    setError("");
    try {
      step1Portal.applyRepresentation(await removeLeadRepresentativeData(leadId, contact.id));
      setRepresentationVersion((version) => version + 1);
      setGwgDataRemoval(null);
      toast.success(tx(`Данные GwG у контакта «${contact.name}» удалены`, `GwG-Angaben von „${contact.name}“ entfernt`));
    } catch (nextError) {
      setGwgDataRemoval(null);
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  };

  const toggleServiceNeed = (value: string, checked: boolean) => {
    setError("");
    clearServerValidation();
    setDraft((current) => {
      if (!current) return current;
      const serviceNeeds = updateLeadServiceSelection(current.serviceNeeds, value, checked);
      // Keep any comment in local draft if unchecked & rechecked within this session;
      // autosavePayload still persists comments only for currently checked services.
      return {
        ...current,
        serviceNeeds,
      };
    });
  };

  const patchServiceComment = (value: string, comment: string) => {
    const normalized = normalizeLeadServiceValue(value);
    setError("");
    clearServerValidation();
    setDraft((current) => current ? {
      ...current,
      serviceComments: {
        ...current.serviceComments,
        [normalized]: comment,
      },
    } : current);
  };

  const touchMasterField = (field: MasterFieldKey) => {
    setTouchedMasterFields((current) => {
      if (current.has(field)) return current;
      const nextFields = new Set(current);
      nextFields.add(field);
      return nextFields;
    });
  };

  const visibleMasterError = (field: MasterFieldKey) =>
    (masterValidationAttempted || touchedMasterFields.has(field) ? masterErrors[field] : undefined)
    // What the server refused stays at the field until it is changed.
    ?? (serverMasterError?.field === field ? serverMasterError.message : undefined);
  // A typed date the picker does not take keeps the stored one: say why at the field.
  const birthDateEntryText = !birthDateEntryError || !touchedMasterFields.has("birthDate")
    ? undefined
    : birthDateEntryError === "maxDate" || birthDateEntryError === "disableFuture"
      ? tx("Дата рождения не может быть в будущем", "Das Geburtsdatum darf nicht in der Zukunft liegen")
      : birthDateEntryError === "minDate"
        ? tx("Дата рождения не может быть раньше 01.01.1900", "Das Geburtsdatum darf nicht vor dem 01.01.1900 liegen")
        // 31.02.1990 is complete but does not exist: the same words as the cabinet (QA 2026-11-11 V-03).
        : tx(
            "Такой даты нет, или дата введена не полностью. Проверьте день, месяц и год (ДД.ММ.ГГГГ).",
            "Dieses Datum gibt es nicht oder es ist unvollständig. Bitte prüfen Sie Tag, Monat und Jahr (TT.MM.JJJJ).",
          );
  const birthDateError = birthDateEntryText ?? visibleMasterError("birthDate");

  const ensureMasterDataReady = () => {
    const firstInvalid = MASTER_FIELD_ORDER.find((field) => masterErrors[field]);
    if (!firstInvalid) {
      setValidationContext((current) => current?.kind === "master" ? null : current);
      return true;
    }
    setError("");
    setValidationContext({ kind: "master" });
    setMasterValidationAttempted(true);
    setStep("client");
    window.requestAnimationFrame(() => {
      document.getElementById(MASTER_FIELD_IDS[firstInvalid])?.focus();
    });
    return false;
  };

  async function flushPayerAutosave(): Promise<boolean> {
    try {
      const saved = await payerAutosaveRegistry.flush(leadId);
      if (activePayerLeadIdRef.current !== leadId) return false;
      if (saved) return true;
      const message = tx(
        "Данные плательщика не сохранены. Проверьте блок «Кто платит» и повторите сохранение.",
        "Die Zahlerangaben sind nicht gespeichert. Prüfen Sie „Wer zahlt“ und versuchen Sie das Speichern erneut.",
      );
      lastWizardErrorRef.current = message;
      if (hydrated.current === leadId) setError(message);
    } catch (nextError) {
      lastWizardErrorRef.current = errorText(nextError, tx);
      if (hydrated.current === leadId) setError(lastWizardErrorRef.current);
    }
    return false;
  }

  async function save(target = step, trackBusy = true, draftOverride?: Draft): Promise<boolean> {
    const source = draftOverride ?? draft;
    if (!source || (!leadId && !createMode)) return false;
    if (!(await flushPayerAutosave())) return false;
    if (trackBusy) setBusy("save");
    setError("");
    setValidationContext(null);
    try {
      const snapshot: AutosaveSnapshot = {
        draft: source,
        lines,
        paidAmount,
        prepayment,
        prepaymentAmount,
        step: target,
      };
      currentAutosaveSignatureRef.current = autosaveSnapshotSignature(snapshot);
      await persistSnapshot(snapshot, true);
      return true;
    } catch (nextError) {
      showWizardError(nextError);
      return false;
    } finally {
      if (trackBusy) setBusy(null);
    }
  }

  /** `draftOverride`: the draft `finishIntake` saved just before, newer than this render's. */
  async function finishOrder(targetStep: StepId, draftOverride?: Draft): Promise<boolean> {
    if (!leadId || !draft) return false;
    if (!(await flushPayerAutosave())) return false;
    const issues = orderIssues;
    if (issues.length > 0) {
      setError("");
      setValidationContext({ kind: "order" });
      setOrderValidationAttempted(true);
      openValidationIssue(issues[0]);
      return false;
    }
    const saved = await save(targetStep, true, draftOverride);
    if (saved) setOrderValidationAttempted(false);
    return saved;
  }

  async function completeMedicalIntake(source: Draft) {
    const id = await persistMedicalDraft(source);
    await completeCaseIntake(id, true, {
      hauptanfragegrund: source.concern.trim(),
    });
  }

  /** Completes the intake and saves; the draft it saved, or null when it stopped. */
  async function finishIntake(targetStep: StepId): Promise<Draft | null> {
    if (!leadId || !draft) return null;
    if (!(await flushPayerAutosave())) return null;
    setError("");
    if (
      step1Portal.mode === "patient"
      && Object.keys(masterErrors).length === 0
      && Object.keys(strictMasterErrors).length > 0
    ) {
      // Completing the intake needs the full master data the patient has not sent yet.
      setError(tx(
        "Ждём данные пациента: заполните данные клиента или дождитесь, пока пациент заполнит их в портале.",
        "Warten auf die Daten des Patienten: Personendaten ausfüllen oder warten, bis der Patient sie im Portal einträgt.",
      ));
      setStep("client");
      return null;
    }
    if (!ensureMasterDataReady()) return null;
    // The lead's own reason from the cabinet is taken into the empty staff
    // field (QA 2026-10-10). The reason is optional since 2026-10-19 (owner):
    // an empty one never sends staff back to the medical step.
    let intakeDraft = draft;
    if (!draft.concern.trim() && patientRequestReason) {
      intakeDraft = { ...draft, concern: patientRequestReason };
      setDraft((current) => current && !current.concern.trim() ? { ...current, concern: patientRequestReason } : current);
    }
    // Qualification asks for what the server's `qualification_reasons` hold;
    // the conversion-level documents stay in the release list only.
    const documentIssues = qualificationDocumentIssues(documentsValidationIssues(intakeDraft, wizardDocuments, tx, isRepeatIntake ? readinessChecks : undefined, amlRequired, lead?.readiness.demo_onboarding?.credited_checks, cabinetConsents, readinessChecks.get("risk_assessment_released") === false, readinessChecks.get("identity_document_verified") === true));
    if (documentIssues.length > 0) {
      setValidationContext({ kind: "documents", scope: "qualification" });
      openValidationIssue(documentIssues[0]);
      return null;
    }
    setBusy("intake");
    setValidationContext(null);
    try {
      await completeMedicalIntake(intakeDraft);
      const saved = await save(targetStep, false, intakeDraft);
      if (saved && lead?.qualification_status !== "qualified") {
        await updateLeadStatus(leadId, "qualified");
      }
      if (saved) await refreshLeadState();
      return saved ? intakeDraft : null;
    } catch (nextError) {
      showWizardError(nextError);
      return null;
    } finally {
      setBusy(null);
    }
  }

  async function upload(kind: "identity" | "medical", files: File[]) {
    if (!leadId || files.length === 0) return;
    setBusy("upload-" + kind);
    setError("");
    try {
      // Each file on its own: a refused file does not stop the others, and
      // the ones uploaded are shown (QA 2026-10-24).
      const result = await uploadEach(files, async (file) => {
        const form = new FormData();
        form.set("lead_id", leadId);
        form.set("file", file);
        if (kind === "identity") {
          // German like every document name of the lead (QA 2026-10-10).
          form.set("auto_name", "Ausweisdokument");
          form.set("art", "identity");
          form.set("category", "identity");
        } else {
          form.set("auto_name", file.name);
          form.set("art", "medical_report");
          form.set("category", "medical_report");
          form.set("is_medical", "true");
        }
        await uploadDocument(form);
      }, MAX_DOCUMENT_FILE_SIZE);
      if (result.uploaded.length > 0) {
        // Uploaded medical files answer the "documents exist" question.
        if (kind === "medical" && lead?.has_medical_records !== "yes") {
          await updateLeadWizard(leadId, { has_medical_records: "yes" });
        }
        await refreshDocumentsState();
      }
      const firstFailure = result.failed[0];
      if (result.uploaded.length === 0 && result.tooLarge.length === 0 && result.failed.length === 1 && firstFailure) {
        showWizardError(firstFailure.error);
      } else if (result.tooLarge.length > 0 || result.failed.length > 0) {
        setError([
          ...result.tooLarge.map((file) => `${file.name}: ${tx("размер файла не должен превышать 25 МБ", "die Datei darf höchstens 25 MB groß sein")}`),
          ...result.failed.map(({ file, error }) => `${file.name}: ${errorText(error, tx)}`),
        ].join(" · "));
      }
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function setHasMedicalRecords(value: boolean) {
    if (!leadId) return;
    setBusy("medical-records");
    setError("");
    try {
      await updateLeadWizard(leadId, { has_medical_records: value ? "yes" : "no" });
      await refreshLeadState();
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function downloadDocument(document: DocumentItem, fromPreview = false) {
    setBusy(`download-${document.id}`);
    setError("");
    if (fromPreview) setDocumentPreviewError("");
    try {
      await downloadDocumentFile(
        document.id,
        wizardDocumentFilename(document),
      );
    } catch (nextError) {
      if (fromPreview) setDocumentPreviewError(errorText(nextError, tx));
      else showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function openOrDownloadDocument(
    document: DocumentItem,
    generatedNow = false,
    list: readonly DocumentItem[] | null = takePreviewList(),
  ) {
    const previewKind = wizardDocumentPreviewKind(document);
    const pageable = list?.filter((item) => wizardDocumentPreviewKind(item)) ?? [];
    setPreviewList(pageable.length > 1 && pageable.some((item) => item.id === document.id) ? pageable : null);
    if (!previewKind) {
      await downloadDocument(document);
      return;
    }

    setBusy(`preview-${document.id}`);
    setError("");
    try {
      const preview = await createDocumentPreviewObjectUrl(document.id);
      replaceDocumentPreview({
        ...preview,
        id: document.id,
        kind: previewKind,
        title: wizardDocumentFilename(document),
      });
    } catch {
      setValidationContext(null);
      setError(generatedNow
        ? tx(
            "Документ создан, но предпросмотр не открылся. Скачайте PDF из списка документов.",
            "Das Dokument wurde erstellt, die Vorschau konnte jedoch nicht geöffnet werden. Laden Sie die PDF-Datei aus der Dokumentenliste herunter.",
          )
        : tx(
            "Не удалось открыть предпросмотр. Скачайте PDF из списка документов.",
            "Die Vorschau konnte nicht geöffnet werden. Laden Sie die PDF-Datei aus der Dokumentenliste herunter.",
          ));
    } finally {
      setBusy(null);
    }
  }

  async function deleteWizardDocument() {
    if (!deleteDocument) return;
    const reason = deleteReason.trim();
    // «ab» explains nothing in the audit trail (QA 2026-10-31, D-12).
    if (reason.length < DELETE_REASON_MIN_CHARS) {
      setDeleteError(tx(
        `Укажите причину удаления: минимум ${DELETE_REASON_MIN_CHARS} знаков`,
        `Löschgrund angeben: mindestens ${DELETE_REASON_MIN_CHARS} Zeichen`,
      ));
      return;
    }

    setBusy(`delete-${deleteDocument.id}`);
    setDeleteError("");
    try {
      await deleteStoredDocumentFile(deleteDocument.id, reason);
      setDeleteDocument(null);
      setDeleteReason("");
      await refreshDocumentsState();
    } catch (nextError) {
      setDeleteError(errorText(nextError, tx));
    } finally {
      setBusy(null);
    }
  }

  async function signDocument(id: string, kind: DocumentComplianceKind, fromPreview = false) {
    setBusy("sign-" + id);
    setError("");
    setDocumentRowError(null);
    if (fromPreview) setDocumentPreviewError("");
    try {
      await markDocumentSigned(id, kind);
      await refreshDocumentsState();
    } catch (nextError) {
      // A lead gate names its reason (risk assessment, sanctions, blocked country).
      const gate = signatureGateErrorText(nextError, tx);
      const slot = representativeDocumentSlot(nextError);
      const focus = representativeDocumentFocus(nextError);
      const representativeId = slot
        ? step1Portal.intake?.representation?.representatives.find((person) => person.slot === slot)?.id ?? null
        : null;
      // The sheet for legal entities names the paying organisation's data (owner 2026-10-22).
      const payerSheet = isGwgPayerSheetIncomplete(nextError);
      if (fromPreview) {
        setDocumentPreviewError(gate ?? errorText(nextError, tx));
        setDocumentPreviewJump(riskGateRefusal(nextError)
          ? PREVIEW_JUMP_RISK
          : payerSheet ? PREVIEW_JUMP_PAYER : slot === "patient" ? "patient"
            : representativeId ? (focus === "authority" ? `${representativeId}${AUTHORITY_JUMP}` : representativeId) : null);
      } else if (gate || leadErrorBlockingReasons(nextError).length === 0) {
        // Next to the pressed button, not at the bottom of the step (DEV 2026-10-19),
        // with the way to what blocks it (QA 2026-10-22: the text named the
        // risk assessment, but staff had to find the section themselves).
        setValidationContext(null);
        setDocumentRowError({
          documentId: id,
          text: gate ?? errorText(nextError, tx),
          action: riskGateRefusal(nextError)
            ? {
                label: tx("Перейти к оценке риска", "Zur Risikobewertung"),
                onClick: () => {
                  setDocumentRowError(null);
                  openValidationIssue({ key: "risk-assessment", step: "payer_compliance", message: "", fieldId: RISK_ASSESSMENT_SECTION_ID });
                },
              }
            : payerSheet
              ? {
                  label: goToPayerLabel,
                  onClick: () => {
                    setDocumentRowError(null);
                    openValidationIssue({ key: "payer-declaration", step: "payer_compliance", message: "", fieldId: PAYER_SECTION_ID });
                  },
                }
            : representativeId || slot === "patient"
              ? {
                  label: focus === "authority" && representativeId
                    ? tx("Загрузить подтверждение полномочий", "Vertretungsnachweis hochladen")
                    : tx("Перейти к данным документа", "Zu den Ausweisdaten"),
                  onClick: () => {
                    setDocumentRowError(null);
                    openRepresentativeIdData(representativeId ?? "patient", representativeId ? focus : null);
                  },
                }
              : null,
        });
      } else showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  /**
   * The GwG identification sheet of the patient, of the third-party payer or
   * — for a minor — of one legal representative. The server fills it from the
   * lead, so the wizard is saved first; a new sheet replaces the current one
   * of the same person as its next version.
   */
  async function generateGwgIdentificationSheet({ subject }: GwgSheetButton) {
    if (!draft) return;
    setBusy(gwgSheetBusyKey(subject));
    setError("");
    try {
      if (!(await save("order_docs", false))) return;
      const targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
      if (!targetLeadId) return;
      const generated = await generateDocument(
        gwgSheetRequest({
          leadId: targetLeadId,
          subject,
          orderId: order?.id,
          orderNumber: order?.order_number,
          replaceDocument: currentGwgSheet(wizardDocuments.gwg_identification, subject),
        }),
      );
      const nextDocuments = await fetchDocuments(`/documents?lead_id=${encodeURIComponent(targetLeadId)}&include_archived_versions=true`);
      setDocuments(nextDocuments);
      const generatedDocument = nextDocuments.find((document) => document.id === generated.id);
      if (generatedDocument) await openOrDownloadDocument(generatedDocument, true);
      // Named now, not first when the signature is confirmed.
      const notice = gwgSheetSignatureNotice(generated.signature_details, tx);
      if (notice) setError(notice);
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function generateLeadComplianceDocument(
    templateId:
      | "confidentiality_release"
      | "privacy_information"
      | "privacy_consents"
      | "enhanced_due_diligence"
      // Filled by the server from the sent request only; the bindings below change nothing in it.
      | typeof LEAD_SELF_DISCLOSURE_TEMPLATE,
  ): Promise<boolean> {
    if (!draft) return false;
    // One generation at a time: a second click before the busy state shows
    // (or after a network error) made a second v1 (DEV 2026-10-24).
    if (documentGenerationRef.current) {
      lastWizardErrorRef.current = tx("Документ уже создаётся — дождитесь окончания", "Das Dokument wird bereits erstellt – bitte warten");
      return false;
    }
    documentGenerationRef.current = true;
    setBusy(`generate-${templateId}`);
    setError("");
    try {
      // The AML form edits the one record of the source of funds itself
      // (owner decision 2026-10-23): save it first; the server prints the
      // funds of the person who pays from that record, never a copy kept in
      // the wizard state.
      if (templateId === "enhanced_due_diligence" && !(await flushPayerAutosave())) return false;
      if (!(await save(templateId === "enhanced_due_diligence" ? "payer_compliance" : "order_docs", false))) {
        return false;
      }
      const targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
      if (!targetLeadId) return false;
      // For a minor the parents or the guardian declare on the child's form
      // (QA 2026-10-12, A2-06); a new version replaces the same form, also
      // when the date of birth or the custody changed its variant (round 3).
      const generatedTemplateId = templateId === "privacy_consents"
        ? leadConsentFormTemplate(
          isMinor(draft.birthDate, new Date()),
          step1Portal.intake?.representation?.custody,
        )
        : templateId;
      // The version it replaces is this lead's own (a repeat intake lists the patient's forms
      // too, which the server refuses as a replacement) and keeps its order context, also when
      // the order came after it (QA 2026-10-30: «Создать новую версию» failed with 422).
      const replaced = sortWizardDocumentsNewestFirst(
        wizardDocuments[templateId].filter((document) => (
          document.lead_id === targetLeadId && isReplaceableFormVersion(document, generatedTemplateId)
        )),
      ).find((document) => document.is_latest_version);
      const patientSignsSelf = !isMinor(draft.birthDate, new Date())
        && !step1Portal.intake?.representation?.under_guardianship
        && !(step1Portal.intake?.representation?.representatives ?? []).some(
          (person) => person.role === "legal_guardian",
        );
      const generated = await generateDocument({
        template_id: generatedTemplateId,
        lead_id: targetLeadId,
        order_id: replaced ? replaced.order_id ?? undefined : order?.id,
        replace_document_id: replaced?.id,
        language: "de",
        document_language: "de",
        document_direction: "outgoing",
        document_variant: "original",
        access_category: "patient",
        status: "active",
        bindings: {
          order_number: order?.order_number,
          party_city: draft.city.trim() || undefined,
          party_sign_place: patientSignsSelf ? (draft.city.trim() || undefined) : undefined,
          // The consent form's boxes are never preset by staff: only the
          // person's own choice from the cabinet ticks them (2026-10-12).
          // Required by the rule or carried out voluntarily: the tier names why.
          ...(templateId === "enhanced_due_diligence"
            ? {
                aml_enhanced_due_diligence: {
                  ...draft.amlEnhancedDueDiligence,
                  riskTier: amlDocumentRiskTier,
                  triggeredCountries: amlTriggeredCountries,
                },
              }
            : {}),
        },
      });
      const nextDocuments = await fetchDocuments(`/documents?lead_id=${encodeURIComponent(targetLeadId)}&include_archived_versions=true`);
      setDocuments(nextDocuments);
      const generatedDocument = nextDocuments.find((document) => document.id === generated.id);
      if (generatedDocument) await openOrDownloadDocument(generatedDocument, true);
      return true;
    } catch (nextError) {
      showWizardError(nextError);
      // The server may have stored the document although the answer was lost:
      // the list shows it, so the next click makes a new version of it.
      if (shouldReloadDocumentsAfterGenerationError(nextError)) void refreshDocumentsState();
      return false;
    } finally {
      documentGenerationRef.current = false;
      setBusy(null);
    }
  }

  async function submitAmlEnhancedDueDiligence(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft) return;
    setAmlSheetError("");
    lastWizardErrorRef.current = "";
    const generated = await generateLeadComplianceDocument("enhanced_due_diligence");
    if (generated) {
      setAmlSheetOpen(false);
      await refreshLeadState();
    } else {
      // The reason itself: the wizard banner sits behind this sheet (QA 2026-10-30).
      const generic = tx(
        "Не удалось сохранить проверку и создать документ",
        "Prüfung konnte nicht gespeichert und das Dokument nicht erstellt werden",
      );
      setAmlSheetError(lastWizardErrorRef.current ? `${generic}: ${lastWizardErrorRef.current}` : generic);
    }
  }

  function commercialNeedsDescription() {
    if (!draft) return "";
    const serviceCommentLines = draft.serviceNeeds.flatMap((value) => {
      const comment = draft.serviceComments[value]?.trim();
      if (!comment) return [];
      const label = knownLeadProgramServiceLabel(value, t) ?? serviceNeedLabel(value, tx);
      return [`- ${label}: ${comment}`];
    });

    return [
      draft.concern.trim(),
      lead?.message ? `${tx("Комментарий клиента", "Kundennachricht")}: ${lead.message.trim()}` : "",
      draft.serviceNeeds.length > 0
        ? `${tx("Запрошенные услуги", "Gewünschte Leistungen")}: ${draft.serviceNeeds.map((value) => knownLeadProgramServiceLabel(value, t) ?? serviceNeedLabel(value, tx)).join(", ")}`
        : "",
      serviceCommentLines.length > 0
        ? `${tx("Комментарии к услугам", "Kommentare zu Leistungen")}:
${serviceCommentLines.join("\n")}`
        : "",
      lead?.location_detailed
        ? `${tx("Текущее местонахождение", "Aktueller Aufenthaltsort")}: ${leadLocationDetailedLabel(lead.location_detailed, t)}`
        : lead?.location
          ? `${tx("Текущее местонахождение", "Aktueller Aufenthaltsort")}: ${leadLocationLabel(lead.location, t)}`
          : "",
      lead?.preferred_location
        ? `${tx("Предпочитаемое место лечения", "Bevorzugter Behandlungsort")}: ${leadPreferredLocationLabel(lead.preferred_location, t)}`
        : "",
      lead?.visit_timing
        ? `${tx("Желаемый срок", "Gewünschter Zeitraum")}: ${leadVisitTimingLabel(lead.visit_timing, t)}`
        : "",
      lead?.needs_interpreter
        ? tx("Нужен переводчик", "Dolmetscher benötigt")
        : "",
      lead?.can_travel != null
        ? `${tx("Может приехать", "Kann anreisen")}: ${yesNoValue(lead.can_travel, tx)}`
        : "",
      lead?.has_travel_documents != null
        ? `${tx("Проездные документы", "Reisedokumente")}: ${yesNoValue(lead.has_travel_documents, tx)}`
        : "",
    ].filter(Boolean).join("\n");
  }

  /** `draftOverride`: a draft saved just before, newer than this render's (the conversion's). */
  async function ensureCommercial(
    flags: CommercialFlagsPatch = {},
    syncOrderServiceLines = true,
    draftOverride?: Draft,
  ) {
    if (!leadId || !draft) throw new Error(tx("Обращение не выбрано", "Kein Lead ausgewählt"));
    if (syncOrderServiceLines && !lines.some(validLine)) {
      throw new Error(
        tx(
          "Добавьте корректную услугу",
          "Mindestens eine gültige Leistung ist erforderlich",
        ),
      );
    }
    // An amount like «1.500» or «1.234,56» is no number the order can take: it would be saved as 1,50 or 0.
    const unreadablePrice = lines.find((line) => validLine(line) && !validMoneyInput(String(line.price ?? "")));
    if (unreadablePrice) {
      throw new Error(unreadableAmountText(unreadablePrice.price, tx));
    }
    if (!(await save("order_docs", false, draftOverride))) throw new Error(tx("Не удалось сохранить обращение", "Lead konnte nicht gespeichert werden"));
    if (draft.frameworkContractId && !contract) throw new Error(tx("Выбранный договор недоступен. Обновите проверку документов.", "Der gewählte Vertrag ist nicht verfügbar. Aktualisieren Sie die Dokumentenprüfung."));
    if (inheritedContract && contract && !isContractUsable(contract)) {
      throw new Error(tx("Сохранённый договор не подписан или расторгнут. Выберите подписанный договор или оформите новый.", "Der gespeicherte Vertrag ist nicht unterzeichnet oder wurde gekündigt. Wählen Sie einen unterzeichneten Vertrag oder erstellen Sie einen neuen."));
    }
    let contractId = contract?.id;
    if (!contractId) {
      if (!parseDateKey(draft.contractValidFrom)) {
        throw new Error(tx("Укажите корректную дату начала действия договора", "Geben Sie ein gültiges Datum für den Vertragsbeginn an"));
      }
      contractId = (await createContract({
        lead_id: leadId,
        status: "sent",
        valid_from: draft.contractValidFrom,
        client_reference: "lead-onboarding:" + leadId + ":framework",
      })).id;
    }
    let orderId = order?.id;
    const needsDescription = commercialNeedsDescription();
    if (!orderId) {
      orderId = (await createOrder({
        source_lead_id: leadId,
        contract_id: contractId,
        needs_description: needsDescription,
        date_from: draft.programDateFrom,
        date_to: draft.programDateTo,
      })).id;
    }
    const requestedPrepaymentAmount = flags.prepayment_amount
      ?? (prepayment ? prepaymentAmount : undefined);
    const normalizedPrepaymentAmount = requestedPrepaymentAmount?.trim();
    const prepaymentAmountForApi = wizardMoneyForApi(normalizedPrepaymentAmount ?? "");
    // The typed deadline travels with every commercial save, like the typed
    // amount: its field commits only on blur, and an action started without
    // that blur would otherwise reload the order's empty deadline over it.
    const prepaymentDueAt = flags.prepayment_due_at ?? prepaymentDueAtPatch(
      flags.prepayment_required ?? prepayment,
      prepaymentDeadline,
      order?.prepayment_due_at,
    );
    const targetOrderId = orderId;
    // QA C3-01: the client's signature covers the services and the period it
    // was given for. A change of a signed order is refused until the user
    // confirms the reset; the dialog names the signed and the new total.
    const persistCommercialTerms = async (confirmSignatureReset: boolean) => {
      await updateOrderCommercialBasis(targetOrderId, {
        ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
        contract_id: contractId,
        prepayment_required: flags.prepayment_required ?? prepayment,
        ...(prepaymentDueAt !== undefined ? { prepayment_due_at: prepaymentDueAt } : {}),
        ...(!syncOrderServiceLines && prepaymentAmountForApi
          ? { prepayment_amount: prepaymentAmountForApi }
          : {}),
        // Existing repeat signatures are changed only by the explicit signature action.
        // Sending cached checkboxes here would restore signatures invalidated by a service edit.
        // The client's signature follows the signed order document only (owner
        // decision 2026-10-12): never sent from the cached state, which would
        // undo a scan or QES recorded meanwhile.
        signed_patient: flags.signed_patient,
        // The agency mark is sent only by its own checkbox (`saveFlags`): a
        // cached `false` sent with the next commercial save (confirming the
        // quote, «Сохранить договор и заказ») unticked a mark stored meanwhile
        // (QA 2026-10-25, M F-6 / F-G9; the server keeps it when left out).
        signed_agency: flags.signed_agency,
        // A repeat draft's purpose comes from its intake form, and its documents
        // print it: the text built here from the lead would differ, so every
        // save asked to reset the signature with equal totals (QA 2026-10-31, R3-5).
        // Until the client signed, the reason given in this repeat request is the
        // order's purpose; without it the order said «Основная потребность: Не
        // указано» (QA 2026-11-11, F5).
        ...(lead?.repeat_patient_id && order?.signed_patient ? {} : { needs_description: needsDescription }),
        date_from: draft.programDateFrom,
        date_to: draft.programDateTo,
      });

      let persistedServiceLines = withEstimatedOutlaysLast(lines.filter(validLine));
      if (syncOrderServiceLines) {
        const currentServiceLines = withEstimatedOutlaysLast(
          lines.filter((line) => validLine(line) && line.managedByWizard !== false),
        ).map((line) => ({
          line,
          clientReference:
            line.clientReference ?? `lead-wizard:${leadId}:${line.id}`,
        }));
        // An unreadable discount is refused, never sent as none (owner 2026-11-18).
        const badDiscount = currentServiceLines.find(({ line }) => !line.isCostPassthrough && parseDiscountPercent(line.discount ?? "") === null);
        if (badDiscount) {
          throw new Error(tx(
            `Скидка «${badDiscount.line.discount}» указана неверно: от 0 до 100 % с не более чем двумя знаками после запятой`,
            `Rabatt „${badDiscount.line.discount}“ ist ungültig: 0 bis 100 % mit höchstens zwei Nachkommastellen`,
          ));
        }
        await Promise.all(
          currentServiceLines.map(({ line, clientReference }) =>
            createOrderLeistung(targetOrderId, {
              agency_service_id: line.agencyServiceId,
              agency_service_price_version_id: requestedAgencyServicePriceId(line),
              description: line.description.trim(),
              quantity: money(line.quantity),
              unit_price: money(line.price),
              vat_rate: money(line.vat),
              discount_percent: serviceLineDiscount(line),
              is_cost_passthrough: line.isCostPassthrough === true,
              // The profile staff chose; none: the server keeps the catalogue's (owner 2026-11-19).
              ...(line.taxProfileId ? { tax_profile_id: line.taxProfileId } : {}),
              client_reference: clientReference,
              confirm_signature_reset: confirmSignatureReset,
            }),
          ),
        );
        await syncLeadWizardOrderLeistungen(
          targetOrderId,
          leadId,
          currentServiceLines.map((item) => item.clientReference),
          confirmSignatureReset,
        );
        const persistedOrder = await fetchOrder(targetOrderId);
        setPersistedOrderLeistungen(persistedOrder.leistungen);
        persistedServiceLines = withEstimatedOutlaysLast(
          persistedOrder.leistungen.map(lineFromOrderLeistung).filter(validLine),
        );
        if (persistedServiceLines.length === 0) {
          throw new Error(tx(
            "Заказ не сохранил ни одной корректной услуги",
            "Der Auftrag enthält nach dem Speichern keine gültige Leistung",
          ));
        }
        const persistedEstimate = calculateServiceLineEstimate(persistedServiceLines);
        if (
          normalizedPrepaymentAmount
          && validMoneyInput(normalizedPrepaymentAmount)
          && toCents(money(normalizedPrepaymentAmount)) > toCents(persistedEstimate.gross)
        ) {
          throw new Error(tx(
            "Необходимая предоплата превышает пересчитанную сумму заказа. Обновите сумму предоплаты.",
            "Die erforderliche Vorauszahlung übersteigt den neu berechneten Auftragsbetrag. Passen Sie die Vorauszahlung an.",
          ));
        }
        await updateOrderCommercialBasis(targetOrderId, {
          // The prepayment is part of the signed terms (QA 2026-10-31).
          ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
          total_estimated: persistedEstimate.gross.toFixed(2),
          ...(prepaymentAmountForApi ? { prepayment_amount: prepaymentAmountForApi } : {}),
        });
        setLines(persistedServiceLines);
      }
      return persistedServiceLines;
    };
    const persistedServiceLines = await withSignedTermsConfirmation(
      persistCommercialTerms,
      (refusal) => new Promise<boolean>((resolve) => setSignedTermsAsk({
        text: signedTermsChangeConfirmText(
          refusal,
          syncOrderServiceLines
            ? calculateServiceLineEstimate(withEstimatedOutlaysLast(lines.filter(validLine))).gross
            : null,
        ),
        resolve,
      })).then((confirmed) => {
        // «Отмена» keeps the signed period: the field and the stored draft go back
        // to it, autosave follows (QA 2026-10-31).
        if (!confirmed && order) {
          setDraft((current) => current && {
            ...current,
            programDateFrom: appDateKeyOf(order.date_from),
            programDateTo: appDateKeyOf(order.date_to),
          });
        }
        // The positions too: a rejected amount (the estimated outlays) does not
        // stay in its field as if it were saved (QA F-C3).
        if (!confirmed) restoreSignedOrderLines();
        return confirmed;
      }),
    );
    return { contractId, orderId, serviceLines: persistedServiceLines };
  }

  /** The order's stored positions back in the wizard, after «Отмена» on the signature reset. */
  function restoreSignedOrderLines() {
    if (!persistedOrderLeistungen || persistedOrderLeistungen.length === 0) return;
    setLines(withEstimatedOutlaysLast(persistedOrderLeistungen.map(lineFromOrderLeistung)));
  }

  async function prepareCommercial() {
    setCommercialSaveFeedback(null);
    if (!lines.some(validLine)) {
      const message = tx(
        "Выберите услугу и укажите количество больше нуля",
        "Wählen Sie eine Leistung und geben Sie eine Menge größer als null ein",
      );
      setCommercialSaveFeedback({ tone: "error", message });
      window.requestAnimationFrame(() => {
        document.getElementById(ORDER_SERVICE_SELECT_ID)?.focus();
      });
      return;
    }
    setBusy("commercial");
    try {
      await ensureCommercial();
      const nextLead = await reload(false, true);
      const feedback = commercialReadinessFeedback(nextLead?.readiness, tx);
      // A pending list keeps following the lead's readiness (see render).
      setCommercialSaveFeedback(
        feedback.tone === "warning" ? { ...feedback, followsReadiness: true } : feedback,
      );
    } catch (nextError) {
      // Keeping the client's signature is a choice, not a failure (QA C3-01).
      setCommercialSaveFeedback(nextError instanceof SignedTermsChangeCancelled
        ? { tone: "warning", message: nextError.message, signatureKept: true }
        : { tone: "error", message: errorText(nextError, tx) });
      setValidationContext(null);
      setError("");
    } finally {
      setBusy(null);
    }
  }

  // The start date of a contract that is not signed yet is changed in the
  // contract itself, and the documents already made for it are issued again
  // as new versions (owner 2026-11-30); the server keeps the status.
  async function saveContractStart(target: ContractItem, value: string) {
    if (!value || value === target.valid_from) return;
    setBusy("contract-valid-from");
    setError("");
    let saved = false;
    try {
      const updated = await updateContractStatus(target.id, { status: target.status, valid_from: value });
      setContracts((current) => current.map((item) => (item.id === target.id ? { ...item, ...updated } : item)));
      saved = true;
    } catch (nextError) {
      setError(errorText(nextError, tx));
    } finally {
      setBusy(null);
    }
    if (!saved) return;
    for (const kind of CONTRACT_START_DOCUMENTS) {
      if (commercialDocuments[kind].length > 0) await generateCommercialDocument(kind);
    }
  }

  async function signContract(documentId: string, fromPreview = false) {
    setBusy("sign-" + documentId);
    setError("");
    if (fromPreview) setDocumentPreviewError("");
    setCommercialDocumentErrors((current) => ({ ...current, framework_contract: "" }));
    try {
      const result = await ensureCommercial();
      // The signed document is the proof the contract status needs (owner
      // decision 2026-10-11); both steps check the payer gate of a lead.
      await markDocumentSigned(documentId, "framework_contract");
      await updateContractStatus(result.contractId, { status: "signed" });
      if (fromPreview) await refreshCommercialState();
      else await reload(false, true);
    } catch (nextError) {
      setValidationContext(null);
      // QA 2026-10-10: the refusal (the client signs the order first) went unnoticed.
      const message = frameworkContractSignErrorText(nextError, tx)
        ?? signatureGateErrorText(nextError, tx)
        ?? errorText(nextError, tx);
      if (fromPreview) setDocumentPreviewError(message);
      else {
        setCommercialDocumentErrors((current) => ({
          ...current,
          framework_contract: message,
        }));
        window.requestAnimationFrame(() => {
          document.getElementById(commercialDocumentErrorId("framework_contract"))
            ?.scrollIntoView({ block: "nearest", behavior: "smooth" });
        });
      }
    } finally {
      setBusy(null);
    }
  }

  /**
   * Persists commercial flags on the order. A `background` save commits a
   * typed value when its field loses focus: it keeps the other controls
   * enabled, because that blur usually comes from a click on the next control,
   * and disabling it between mousedown and click swallowed that first click.
   * Actions started meanwhile send the same typed values via ensureCommercial,
   * and the per-flag request versions keep a stale response from winning.
   */
  async function saveFlags(
    patchValue: CommercialFlagsPatch,
    rollbackValue: CommercialFlagsPatch,
    { background = false }: { background?: boolean } = {},
  ) {
    const existingOrderId = order?.id;
    // Without an order the save creates it first, which must block the wizard.
    const blocking = !background || !existingOrderId;
    const setFlagsCount = blocking
      ? setCommercialFlagsBusyCount
      : setCommercialFlagsBackgroundCount;
    setFlagsCount((current) => current + 1);
    const flagKeys = Object.keys(patchValue) as CommercialFlagKey[];
    const requestVersions = new Map(
      flagKeys.map((key) => {
        const version = commercialFlagRequestVersionRef.current[key] + 1;
        commercialFlagRequestVersionRef.current[key] = version;
        return [key, version] as const;
      }),
    );
    const targetLeadId = leadId;
    if (!existingOrderId) setBusy("flags");
    // Clearing a shown error moves the footer; a background save does it only
    // after the click that caused the blur has landed.
    if (blocking) setError("");
    try {
      if (existingOrderId) {
        // A changed prepayment of a signed order asks first (QA 2026-10-31).
        const saved = await withSignedTermsConfirmation(
          (confirmSignatureReset) => updateOrderCommercialBasis(existingOrderId, {
            ...patchValue,
            ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
          }),
          (refusal) => new Promise<boolean>((resolve) => setSignedTermsAsk({
            text: signedTermsChangeConfirmText(refusal, null),
            resolve,
          })),
        );
        if (!blocking && hydrated.current === targetLeadId) setError("");
        flagKeys.forEach((key) => {
          if (commercialFlagRequestVersionRef.current[key] === requestVersions.get(key)) {
            commercialFlagRequestVersionRef.current[key] += 1;
          }
        });
        setOrders((current) => current.map((item) => (
          item.id === existingOrderId ? { ...item, ...patchValue, prepayment_due_at: saved.prepayment_due_at } : item
        )));
        if (hydrated.current === targetLeadId && patchValue.prepayment_required === false) {
          setPrepaymentDeadline("");
        }

        if (targetLeadId) {
          void refreshCommercialState().catch(() => undefined);
        }
      } else {
        await ensureCommercial(patchValue);
        await reload(false, true);
      }
    } catch (nextError) {
      if (hydrated.current === targetLeadId) {
        showWizardError(nextError);
        flagKeys.forEach((key) => {
          if (commercialFlagRequestVersionRef.current[key] !== requestVersions.get(key)) return;
          const rollback = rollbackValue[key];
          if (rollback === undefined) return;
          if (key === "signed_patient" && typeof rollback === "boolean") {
            setSignedPatient(rollback);
          }
          if (key === "signed_agency" && typeof rollback === "boolean") {
            setSignedAgency(rollback);
          }
          if (key === "prepayment_required" && typeof rollback === "boolean") {
            setPrepayment(rollback);
          }
          // A refused amount (e.g. above the order total) stays in the field next
          // to the server's reason so it can be corrected (QA 2026-10-11 C-07).
          const refusedInput = nextError instanceof ApiRequestError && nextError.status === 422;
          if (key === "prepayment_amount" && typeof rollback === "string" && !refusedInput) {
            setPrepaymentAmount(rollback);
          }
          if (key === "prepayment_due_at" && typeof rollback === "string") {
            setPrepaymentDeadline(localDeadline(rollback));
          }
        });
      }
    } finally {
      if (!existingOrderId) setBusy(null);
      setFlagsCount((current) => Math.max(0, current - 1));
    }
  }

  async function createOrAcceptQuote(accept: boolean) {
    if (accept && (!quote || !quoteIsCurrent)) {
      setError("");
      setCommercialQuoteError(tx(
        "Сначала пересчитайте смету по текущим услугам",
        "Berechnen Sie zuerst den Kostenvoranschlag für die aktuellen Leistungen neu",
      ));
      return;
    }
    if (
      prepayment
      && (
        !validMoneyInput(prepaymentAmount)
        || requiredPrepayment <= 0
        || (accept && !requiredPrepaymentValid)
      )
    ) {
      setError("");
      setCommercialQuoteError(!validMoneyInput(prepaymentAmount) ? unreadableAmountText(prepaymentAmount.trim(), tx) : tx(
        "Укажите необходимую предоплату больше нуля и не больше суммы сметы",
        "Geben Sie eine erforderliche Vorauszahlung größer als null und nicht höher als den Kostenvoranschlag an",
      ));
      return;
    }

    setBusy(accept ? "accept" : "quote");
    setError("");
    setCommercialQuoteError("");
    try {
      const result = await ensureCommercial();
      const persistedEstimate = calculateServiceLineEstimate(result.serviceLines);
      if (prepayment && toCents(requiredPrepayment) > toCents(persistedEstimate.gross)) {
        await reload(false, true);
        setCommercialQuoteError(tx(
          "Необходимая предоплата превышает пересчитанную сумму заказа. Обновите сумму предоплаты.",
          "Die erforderliche Vorauszahlung übersteigt den neu berechneten Auftragsbetrag. Passen Sie die Vorauszahlung an.",
        ));
        return;
      }
      if (
        accept
        && (!quote || !quoteMatchesCurrentServices(quote, result.serviceLines, persistedEstimate.gross))
      ) {
        await reload(false, true);
        setCommercialQuoteError(tx(
          "Цены заказа изменились по периоду программы. Пересчитайте смету перед подтверждением.",
          "Die Auftragspreise haben sich für den Programmzeitraum geändert. Berechnen Sie den Kostenvoranschlag vor der Annahme neu.",
        ));
        return;
      }
      if (!accept) {
        const created = await createQuote(result.orderId, {});
        const createdQuote: QuoteItem = {
          id: created.id,
          order_id: created.order_id,
          order_number: order?.order_number ?? "",
          contract_id: created.contract_id ?? result.contractId,
          patient_id: created.patient_id ?? null,
          lead_id: created.lead_id ?? leadId,
          patient_name: lead ? [lead.first_name, lead.last_name].filter(Boolean).join(" ") : "",
          patient_pid: "",
          quote_number: created.quote_number,
          status: created.status,
          total_net: created.total_net,
          total_vat: created.total_vat,
          total_gross: created.total_gross,
          valid_until: created.valid_until ?? null,
          paid_amount: created.paid_amount ?? "0",
          paid_at: created.paid_at ?? null,
          notes: created.notes ?? null,
          version_count: created.version_count,
          current_version_number: created.current_version_number,
          created_at: created.created_at,
          updated_at: created.updated_at,
          line_items: created.line_items,
        };
        setPaidAmount(String(createdQuote.paid_amount ?? ""));
        setQuotes((current) => [createdQuote, ...current.filter((item) => item.id !== createdQuote.id)]);
      } else if (quote) {
        const accepted = await updateQuoteStatus(quote.id, {
          status: "accepted",
        });
        setPaidAmount(String(accepted.paid_amount ?? ""));
        setQuotes((current) => [accepted, ...current.filter((item) => item.id !== accepted.id)]);
        // One reload after the confirmation supersedes every load begun before
        // it (QA 2026-10-25, M F-2): none of their older leads, with the
        // readiness of before, is written after it — and none is reused.
        if (leadId) {
          clearApiCache(`/leads/${leadId}`);
          clearApiCache("/quotes");
          clearApiCache("/orders");
        }
      }
      await reload(false, true);
    } catch (nextError) {
      setValidationContext(null);
      // «Отмена» on the signature-reset question keeps the signed order: no
      // failure to show; the positions went back already (QA F-C3).
      if (nextError instanceof SignedTermsChangeCancelled) {
        setCommercialQuoteError("");
        setCommercialSaveFeedback({ tone: "warning", message: nextError.message, signatureKept: true });
        return;
      }
      // 409 `estimate_document_outdated`: the KV PDF is older than the order.
      setCommercialQuoteError(outdatedDocumentSignErrorText(nextError, tx) ?? errorText(nextError, tx));
      if (outdatedDocumentSignErrorText(nextError, tx)) void refreshDocumentsState();
    } finally {
      setBusy(null);
    }
  }

  async function generateCommercialDocument(templateId: CommercialDocumentKind) {
    if (!leadId || !draft || commercialGenerationInFlightRef.current) return;
    const validServiceLines = lines.filter(validLine);
    // The VKS lists the selected medical work types only, never the agency's services.
    if (templateId === "cost_estimate" && costEstimateHint) {
      setError("");
      setCommercialDocumentErrors((current) => ({ ...current, cost_estimate: costEstimateHint }));
      return;
    }
    // The framework contract prints the threshold: never one the field refuses (QA 2026-11-11 V-13).
    if (templateId === "framework_contract" && costThresholdError) {
      setError("");
      setCommercialDocumentErrors((current) => ({ ...current, framework_contract: costThresholdError }));
      document.getElementById(COST_THRESHOLD_ID)?.focus();
      return;
    }
    const normalizedPrepaymentAmount = prepaymentAmount.trim();
    const invalidRequiredPrepayment = prepayment && (
      !normalizedPrepaymentAmount
      || !validMoneyInput(normalizedPrepaymentAmount)
      || money(normalizedPrepaymentAmount) <= 0
    );
    if (invalidRequiredPrepayment) {
      setValidationContext(null);
      setError("");
      setCommercialDocumentErrors((current) => ({
        ...current,
        [templateId]: normalizedPrepaymentAmount && !validMoneyInput(normalizedPrepaymentAmount)
          ? unreadableAmountText(normalizedPrepaymentAmount, tx)
          : tx(
              "Укажите необходимую предоплату больше нуля и не больше суммы сметы",
              "Geben Sie eine erforderliche Vorauszahlung größer als null und nicht höher als den Kostenvoranschlag an",
            ),
      }));
      return;
    }
    commercialGenerationInFlightRef.current = true;
    setBusy(`generate-${templateId}`);
    setError("");
    setCommercialDocumentErrors((current) => ({ ...current, [templateId]: "" }));
    try {
      const documentLanguage = templateId === "cost_estimate"
        ? costEstimateDocumentLanguage(draft.costEstimateAdditionalLanguage)
        : "de";
      const commercial = await ensureCommercial(
        {},
        templateId !== "cost_estimate" || validServiceLines.length > 0,
      );
      const commercialServiceLines = withEstimatedOutlaysLast(
        commercial.serviceLines.filter(validLine),
      );
      const commercialEstimate = calculateServiceLineEstimate(commercialServiceLines);
      const documentServiceLines = commercialServiceLines.filter((line) => (
        templateId === "order_cost_estimate" || !isEstimatedOutlaysLine(line)
      ));
      const documentEstimate = calculateServiceLineEstimate(documentServiceLines);
      if (
        prepayment
        && commercialServiceLines.length > 0
        && toCents(requiredPrepayment) > toCents(commercialEstimate.gross)
      ) {
        await reload(false, true);
        setCommercialDocumentErrors((current) => ({
          ...current,
          [templateId]: tx(
            "Необходимая предоплата превышает пересчитанную сумму заказа. Обновите сумму предоплаты.",
            "Die erforderliche Vorauszahlung übersteigt den neu berechneten Auftragsbetrag. Passen Sie die Vorauszahlung an.",
          ),
        }));
        return;
      }
      // The quotes as the server holds them now, never the list of the last
      // render: a list read before the quote of the previous document made a
      // second quote, and the Einzelauftrag named another Kostenvoranschlag
      // than the one printed after it (DEV, 2026-11-10).
      const needsQuote = templateId !== "framework_contract" && templateId !== "cost_estimate";
      const currentQuotes = needsQuote
        ? await fetchQuotes(`/quotes?lead_id=${encodeURIComponent(leadId)}`)
        : quotes;
      const latestOrderQuote = currentQuotes.find(
        (item) => item.order_id === commercial.orderId && item.status !== "superseded",
      );
      const latestQuoteIsCurrent = Boolean(
        latestOrderQuote
        && quoteMatchesCurrentServices(
          latestOrderQuote,
          commercialServiceLines,
          commercialEstimate.gross,
        ),
      );
      if (needsQuote && !latestQuoteIsCurrent) {
        await createQuote(commercial.orderId, {});
      }
      const patientSignsSelf = !isMinor(draft.birthDate, new Date())
        && !step1Portal.intake?.representation?.under_guardianship
        && !(step1Portal.intake?.representation?.representatives ?? []).some(
          (person) => person.role === "legal_guardian",
        );
      const generated = await generateDocument({
        template_id: templateId,
        lead_id: leadId,
        order_id: commercial.orderId,
        replace_document_id: sortWizardDocumentsNewestFirst(
          commercialDocuments[templateId],
        ).find((document) => document.is_latest_version)?.id,
        language: documentLanguage,
        document_language: documentLanguage,
        document_direction: "outgoing",
        document_variant: "original",
        access_category: ["order_cost_estimate", "cost_estimate"].includes(templateId)
          ? "financial"
          : "patient",
        status: "active",
        bindings: {
          cost_threshold: (validCostThresholdInput(draft.costThreshold) && draft.costThreshold.trim()) || undefined,
          party_city: draft.city.trim() || undefined,
          party_sign_place: patientSignsSelf ? (draft.city.trim() || undefined) : undefined,
          specialties: draft.specialties.map((value) => specialtyDocumentLabel(value)).join(", "),
          period_from: draft.programDateFrom || undefined,
          period_to: draft.programDateTo || undefined,
          // German amounts, "1.234,56 €", as the document is German (QA 2026-10-10: no
          // "550.00 EUR"; owner rule: the euro sign, never "EUR").
          estimate_total: templateId === "cost_estimate"
            ? costEstimateTotalRange(selectedCostEstimateWorkTypes)
            : `${formatMoneyValue(documentEstimate.gross, "de")} €`,
          service_lines: templateId === "cost_estimate"
            ? costEstimateServiceLines(
                selectedCostEstimateWorkTypes,
                draft.costEstimateAdditionalLanguage,
              )
            : documentServiceLines.map((line) => ({
                description: serviceDocumentDescription(line),
                quantity: line.quantity,
                fee: serviceDocumentFee(line),
                line_total: `${formatMoneyValue(moneyLineAmounts(money(line.quantity), money(line.price), 0, serviceLineDiscount(line)).net, "de")} €`,
                // With a discount the server prints the fee and amount from
                // these (owner 2026-11-18).
                unit_price: money(line.price),
                unit: serviceDocumentUnit(line),
                discount_percent: serviceLineDiscount(line),
                vat_rate: line.vat,
                // A 0 % pass-through cost is a durchlaufender Posten, not tax-exempt medical care.
                is_cost_passthrough: line.isCostPassthrough === true,
                // Its tax profile prints its own reason for 0 % (QA3 B S2-2).
                ...(line.taxProfileId ? { tax_profile_id: line.taxProfileId } : {}),
                note: serviceDocumentNote(line),
                description_items: resolvedServiceCatalogItems(line),
              })),
        },
      });
      let nextDocuments: DocumentItem[];
      try {
        nextDocuments = await refreshCommercialState();
      } catch {
        setValidationContext(null);
        const message = tx(
          "Документ создан, но список документов не обновился. Закройте и снова откройте обращение.",
          "Das Dokument wurde erstellt, die Dokumentenliste konnte jedoch nicht aktualisiert werden. Schließen und öffnen Sie den Lead erneut.",
        );
        setCommercialDocumentErrors((current) => ({
          ...current,
          [templateId]: message,
        }));
        return;
      }
      const generatedDocument = nextDocuments.find((document) => document.id === generated.id);
      if (generatedDocument) {
        await openOrDownloadDocument(generatedDocument, true);
      } else {
        setValidationContext(null);
        const message = tx(
          "Документ создан, но пока не появился в списке. Обновите обращение и откройте его из документов.",
          "Das Dokument wurde erstellt, ist aber noch nicht in der Liste verfügbar. Aktualisieren Sie den Lead und öffnen Sie es über die Dokumente.",
        );
        setCommercialDocumentErrors((current) => ({
          ...current,
          [templateId]: message,
        }));
      }
    } catch (nextError) {
      setValidationContext(null);
      setCommercialDocumentErrors((current) => ({
        ...current,
        [templateId]: errorText(nextError, tx),
      }));
    } finally {
      commercialGenerationInFlightRef.current = false;
      setBusy(null);
    }
  }

  convertRef.current = convert;
  async function convert() {
    if (!leadId) return;
    if (!conversionConfirmed) {
      setError(tx(
        "Подтвердите, что данные проверены и пациента можно создать",
        "Bestätigen Sie, dass die Daten geprüft wurden und der Patient angelegt werden kann",
      ));
      return;
    }
    if (convertInFlightRef.current) return;
    // The order's own issues first: the intake step qualifies the lead, which
    // should not happen for a conversion that then stops at the period.
    if (orderIssues.length > 0) {
      setError("");
      setValidationContext({ kind: "order" });
      setOrderValidationAttempted(true);
      openValidationIssue(orderIssues[0]);
      return;
    }
    convertInFlightRef.current = true;
    try {
      const intakeDraft = await finishIntake("signing_release");
      if (!intakeDraft) return;
      if (!(await finishOrder("signing_release", intakeDraft))) return;
      setBusy("convert");
      try {
        // The draft the intake saved (with the cabinet's reason), never this render's older one.
        await ensureCommercial({}, true, intakeDraft);
        const result = await wizardConvertLead(leadId, true);
        if (isRepeatIntake && order?.id && onOrderCreated) onOrderCreated(order.id);
        else if (onConverted) onConverted(result.patient_id);
        else onOpenChange(false);
      } catch (nextError) {
        await reload(false);
        showWizardError(nextError);
      } finally {
        setBusy(null);
      }
    } finally {
      convertInFlightRef.current = false;
    }
  }

  async function archiveLead() {
    if (!leadId) return;
    if (!(await flushPayerAutosave())) return;
    setBusy("archive");
    setError("");
    try {
      await resolveFailedLead(leadId, {
        resolution: "archive",
        // The reason chosen with «Не подходит»; without one the lead does not fit the service.
        reason: lead?.failed_outcome?.reason?.trim() || "not_our_lead",
      });
      setArchiveConfirmOpen(false);
      if (onArchived) onArchived();
      else onOpenChange(false);
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  function openNotQualified() {
    setNotQualifiedError("");
    setNotQualifiedReason(leadFailureReasonDraft(lead?.failed_outcome?.reason));
  }

  /** «Не подходит» with the chosen reason; the server keeps it as the lead's failure reason. */
  async function markNotQualified() {
    if (!leadId || !notQualifiedReason) return;
    if (!(await flushPayerAutosave())) return;
    const reason = leadFailureReasonValue(notQualifiedReason);
    if (!reason) {
      setNotQualifiedError(leadFailureReasonError(notQualifiedReason, tx) ?? "");
      return;
    }
    setBusy("not_qualified");
    setNotQualifiedError("");
    try {
      await updateLeadStatus(leadId, "not_qualified", reason);
    } catch (nextError) {
      setNotQualifiedError(errorText(nextError, tx));
      setBusy(null);
      return;
    }
    setNotQualifiedReason(null);
    try {
      await refreshLeadState();
    } catch (nextError) {
      setError(errorText(nextError, tx));
    } finally {
      setBusy(null);
    }
  }

  async function createLeadAndNavigate(target: StepId) {
    try {
      if (!ensureMasterDataReady()) return;
      if (await save(target)) setStep(target);
    } finally {
      stepNavigationInFlightRef.current = false;
    }
  }

  async function prepareReleaseAndNavigate() {
    try {
      if (!leadId || !draft) return;
      if (!(await flushPayerAutosave())) return;
      setBusy("intake");
      if (!(await save("signing_release", false))) return;
      await refreshLeadState();
      setStep("signing_release");
    } finally {
      setBusy(null);
      stepNavigationInFlightRef.current = false;
    }
  }

  async function navigateToStep(target: StepId) {
    if (target === step || loading || isBusy || stepNavigationInFlightRef.current) return;
    stepNavigationInFlightRef.current = true;
    try {
      if (!(await flushPayerAutosave())) return;
      setError("");
      setValidationContext(null);
      setOrderValidationAttempted(false);
      if (!leadId && createMode) await createLeadAndNavigate(target);
      else if (target === "signing_release") await prepareReleaseAndNavigate();
      else setStep(target);
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      stepNavigationInFlightRef.current = false;
    }
  }

  function updateLine(id: string, patchValue: Partial<ServiceLine>) {
    setLines((current) => current.map((line) => line.id === id ? { ...line, ...patchValue } : line));
  }

  function addEstimatedOutlays() {
    if (!leadId) return;
    setCommercialSaveFeedback(null);
    setLines((current) => {
      if (current.some(isEstimatedOutlaysLine)) return current;
      return withEstimatedOutlaysLast([
        ...current,
        {
          ...newLine(current.length + 1),
          clientReference: `lead-wizard:${leadId}${ESTIMATED_OUTLAYS_REFERENCE_SUFFIX}`,
          isCostPassthrough: true,
          description: ESTIMATED_OUTLAYS_DESCRIPTION,
          quantity: "1",
          price: "",
          vat: "0",
        },
      ]);
    });
  }

  function servicePriceChoiceLabel(
    price: ReturnType<typeof listAgencyServicePriceChoices>[number],
  ) {
    const period = `${germanDateLabel(price.valid_from)} — ${
      price.valid_to
        ? germanDateLabel(price.valid_to)
        : tx("бессрочно", "unbefristet")
    }`;
    return [
      formatMoneyLabel(money(inputString(price.unit_price)), price.currency),
      priceVersionDisplayName(price),
      period,
      price.is_effective ? tx("рекомендуемая", "empfohlen") : "",
    ].filter(Boolean).join(" · ");
  }

  function applyAgencyServicePrice(
    lineId: string,
    service: AgencyServiceItem,
    priceVersionId: string,
  ) {
    const price = listAgencyServicePriceChoices(
      service,
      draft?.programDateFrom || undefined,
    ).find((candidate) => candidate.id === priceVersionId);
    if (!price || price.currency.toUpperCase() !== "EUR") {
      return;
    }
    setCommercialSaveFeedback(null);
    updateLine(lineId, {
      agencyServicePriceVersionId: price.id || null,
      currency: price.currency || "EUR",
      price: inputString(price.unit_price),
      vat: inputString(price.vat_rate, "19"),
    });
  }

  function selectedAgencyServicePriceId(line: ServiceLine, service: AgencyServiceItem) {
    if (line.agencyServicePriceVersionId) return line.agencyServicePriceVersionId;
    const choices = listAgencyServicePriceChoices(
      service,
      draft?.programDateFrom || undefined,
    );
    const matchingSnapshot = choices.find((candidate) => (
      candidate.currency === line.currency
      && Math.abs(money(candidate.unit_price) - money(line.price)) < 0.005
      && Math.abs(money(candidate.vat_rate) - money(line.vat)) < 0.005
    ));
    return matchingSnapshot?.id
      ?? choices.find((candidate) => candidate.is_effective)?.id
      ?? "";
  }

  function requestedAgencyServicePriceId(line: ServiceLine) {
    if (!line.agencyServiceId) return null;
    const service = agencyServiceById.get(line.agencyServiceId);
    return service
      ? selectedAgencyServicePriceId(line, service) || null
      : line.agencyServicePriceVersionId;
  }

  function addAgencyService(selection: string) {
    const parsedSelection = parseServicePriceOptionValue(selection);
    if (!parsedSelection) return;
    const service = agencyServiceById.get(parsedSelection.serviceId);
    if (!service) return;
    const selectedPrice = listAgencyServicePriceChoices(
      service,
      draft?.programDateFrom || undefined,
    ).find((candidate) => candidate.id === parsedSelection.priceVersionId);
    if (
      !selectedPrice
      || selectedPrice.currency.toUpperCase() !== "EUR"
    ) return;
    setCommercialSaveFeedback(null);
    setLines((current) => {
      if (current.some((line) => line.agencyServiceId === service.id)) return current;
      return withEstimatedOutlaysLast([
        ...current,
        {
          ...newLine(current.length + 1),
          agencyServiceId: service.id,
          agencyServicePriceVersionId: selectedPrice.id || null,
          description: service.service_name,
          catalogDescription: service.description?.trim() ?? "",
          catalogDescriptionItems: serviceDescriptionItems(service.description_items, service.description),
          catalogUnitLabel: service.unit_label?.trim() ?? "",
          currency: selectedPrice.currency || "EUR",
          price: inputString(selectedPrice.unit_price),
          vat: inputString(selectedPrice.vat_rate, "19"),
        },
      ]);
    });
  }

  function inferOrderDocsSubtab(fieldId?: string): OrderDocsSubtab | undefined {
    if (!fieldId) return undefined;
    if ([
      ORDER_DATE_FROM_ID,
      ORDER_DATE_TO_ID,
      ORDER_SERVICE_SELECT_ID,
      PREPAYMENT_AMOUNT_ID,
      QUOTE_SECTION_ID,
      COST_ESTIMATE_WORK_TYPES_ID,
    ].includes(fieldId)) return "services";
    if ([
      FRAMEWORK_DOCUMENT_ID,
      COST_THRESHOLD_ID,
      ORDER_DOCUMENT_ID,
      ORDER_COST_ESTIMATE_DOCUMENT_ID,
      COST_ESTIMATE_DOCUMENT_ID,
      PRIVACY_CONSENT_ID,
      HEALTHCARE_CONSENT_ID,
      PRIVACY_DOCUMENT_ID,
      CONFIDENTIALITY_RELEASE_ID,
      SELF_DISCLOSURE_SECTION_ID,
      GWG_SHEETS_SECTION_ID,
    ].includes(fieldId)) return "docs";
    return undefined;
  }

  function openValidationIssue(issue: ValidationIssue) {
    setStep(issue.step);
    if (issue.step === "order_docs") {
      const targetSubtab = issue.subtab ?? inferOrderDocsSubtab(issue.fieldId);
      if (targetSubtab) setOrderDocsSubtab(targetSubtab);
    }
    const fieldId = issue.fieldId;
    if (!fieldId) return;
    // The target step may still be mounting (lazy sections), so retry for a few frames.
    let attempts = 0;
    const focusField = () => {
      // The card «Документ плательщика» stands only once the payer sent the
      // answers on the link: otherwise the payer section (qa-fix-117).
      const field = document.getElementById(fieldId)
        ?? (fieldId === PAYER_ID_DATA_CARD_ID && attempts >= 10 ? document.getElementById(PAYER_SECTION_ID) : null);
      const panel = stepPanelRef.current;
      if (field && panel?.contains(field)) {
        // scrollIntoView also scrolls the overflow-hidden modal, which can move
        // its header and entire body out of view. Only the step scroller moves.
        scrollLeadWizardStepTo(panel, field);
        field.focus({ preventScroll: true });
        window.requestAnimationFrame(() => keepFocus(field, 0));
      } else if (++attempts < 30) {
        window.requestAnimationFrame(focusField);
      }
    };
    // A jump pressed on a control that then goes away (the refusal under a
    // document row) makes the dialog take the focus back a frame later: keep
    // it on the target for a few frames, unless the user moved on.
    const keepFocus = (field: HTMLElement, frames: number) => {
      const active = document.activeElement;
      if (active !== field && (active === document.body || active?.getAttribute("role") === "dialog")) {
        field.focus({ preventScroll: true });
      }
      if (frames < 10) window.requestAnimationFrame(() => keepFocus(field, frames + 1));
    };
    window.requestAnimationFrame(focusField);
  }

  /** The identity document data of a person who acts for the lead, on Step 1 («Клиент»). */
  function openRepresentativeIdData(representativeId: string, focus: "identity" | "authority" | null = null) {
    setStep("client");
    // The person's card is a <details>: open it, then go to its first field —
    // or to the proof of authority when that is what is missing (DEV 2026-10-27).
    window.requestAnimationFrame(() => window.requestAnimationFrame(() => {
      const authority = focus === "authority" && representativeId !== "patient"
        ? document.querySelector<HTMLElement>(`[data-testid="lead-representative-upload-authority-${representativeId}"]`)
        : null;
      // Without an upload place for the proof (the card does not ask it), the person's card.
      const form = authority ?? document.querySelector<HTMLElement>(
        representativeId === "patient" ? '[data-testid="lead-id-data"]'
          : `[data-testid="lead-representative-id-data-${representativeId}"]`,
      );
      const card = form?.closest("details");
      if (card) card.open = true;
      const panel = stepPanelRef.current;
      if (!form || !panel?.contains(form)) return;
      // Scroll only the step body. Scrolling/focusing through the modal's
      // ancestors can push its header and footer out of their fixed positions.
      const field = authority
        ? form.querySelector<HTMLElement>("button, label[for]")
        : form.querySelector<HTMLElement>("select, input");
      scrollLeadWizardStepTo(panel, field ?? form);
      field?.focus({ preventScroll: true });
    }));
  }

  const draftIsMinor = useMemo(
    () => Boolean(draft && isMinor(draft.birthDate, new Date())),
    [draft?.birthDate],
  );

  function openReadinessReason(reason: string) {
    if (reason === "Lead must be qualified before conversion") {
      void finishIntake("signing_release");
      return;
    }
    openValidationIssue({
      key: reason,
      step: readinessReasonJumpStep(reason),
      subtab: readinessReasonJumpSubtab(reason),
      message: readinessReasonText(reason, tx, draftIsMinor, lead?.readiness, commercialDocuments.order_cost_estimate.length > 0),
      fieldId: readinessReasonFieldId(reason, draft),
    });
  }

  function specialtyLabel(value: string) {
    const specialty = specialties.find(
      (item) => specializationValue(item) === value,
    );
    // The catalogue loads lazily and may not hold an old code: the built-in
    // names keep "cardiology" from showing as a raw code (QA B-18).
    if (!specialty) return specializationLabelForValue(value, [], lang === "de" ? "de" : "ru");
    return lang === "de"
      ? specialty.name_de || specialty.name_en
      : specialty.name_ru || specialty.name_de || specialty.name_en;
  }

  function specialtyDocumentLabel(value: string) {
    const specialty = specialties.find(
      (item) => specializationValue(item) === value,
    );
    return specialty?.name_de || specialty?.name_en || specialty?.name_ru || value;
  }

  function serviceDocumentDescription(line: ServiceLine) {
    const catalogService = line.agencyServiceId
      ? agencyServiceById.get(line.agencyServiceId)
      : undefined;
    return line.description.trim() || catalogService?.service_name.trim() || "";
  }

  function resolvedServiceCatalogItems(line: ServiceLine) {
    const items = serviceDescriptionItems(line.catalogDescriptionItems, line.catalogDescription);
    return resolveServiceDescriptionItems(items, {
      dateFrom: draft?.programDateFrom ?? "",
      dateTo: draft?.programDateTo ?? "",
      specialties: (draft?.specialties ?? []).map((value) => specialtyDocumentLabel(value)),
    });
  }

  function resolvedServiceCatalogDescription(line: ServiceLine) {
    return serviceDescriptionText(resolvedServiceCatalogItems(line));
  }

  function serviceDocumentNote(line: ServiceLine) {
    return resolvedServiceCatalogDescription(line) || undefined;
  }

  function serviceDocumentUnit(line: ServiceLine) {
    const catalogService = line.agencyServiceId
      ? agencyServiceById.get(line.agencyServiceId)
      : undefined;
    return germanDocumentUnitLabel(line.catalogUnitLabel.trim() || catalogService?.unit_label?.trim());
  }

  function serviceDocumentFee(line: ServiceLine) {
    const unit = serviceDocumentUnit(line);
    // German document: "550,00 € / Stück", never the raw catalogue unit "EUR/item" (QA 2026-10-11).
    const currency = (line.currency || "EUR").toUpperCase();
    const amount = `${formatMoneyValue(money(line.price), "de")} ${currency === "EUR" ? "€" : currency}`;
    return unit ? `${amount} / ${unit}` : amount;
  }

  const isBusy = busy !== null || commercialFlagsBusyCount > 0;
  // The prepayment deadline is stored on the order when its field loses focus
  // or with the next commercial action; until then it is not saved.
  const prepaymentDeadlineUnsaved = Boolean(order)
    && prepaymentDueAtPatch(prepayment, prepaymentDeadline, order?.prepayment_due_at) !== undefined;
  // The positions live on the order: the wizard's own copy is only a draft
  // until «Сохранить договор и заказ», and the order wins on reopening
  // (QA 2026-10-31, D-02: an added line vanished under «Данные сохранены»).
  const orderLinesUnsaved = !leadConverted && Boolean(order) && orderLinesDifferFromOrder(lines, persistedOrderLeistungen);
  // The table above checks the patient card; step 4 is closed only by this
  // request's own consents and documents, which are never inherited. These rows
  // show the same things the server checks, so a green table means a done step.
  const consentReasons = ["Privacy practices consent is missing", "Healthcare consent is missing"];
  // A consent given in the cabinet counts like the toggle (server readiness).
  const privacyConsentGiven = Boolean(draft?.privacyConsent) || cabinetConsents.privacy;
  const healthcareConsentGiven = Boolean(draft?.healthcareConsent) || cabinetConsents.healthcare;
  const missingConsentField = draft && !privacyConsentGiven ? PRIVACY_CONSENT_ID : draft && !healthcareConsentGiven ? HEALTHCARE_CONSENT_ID : null;
  const requestReviewRows: RequestReviewRow[] = draft && lead ? [
    {
      key: "request:consents",
      label: tx("Согласия в этом обращении", "Einwilligungen in dieser Anfrage"),
      ready: !missingConsentField,
      // The status names exactly what is still unticked: "not ticked" only
      // when neither consent is (QA 2026-10-12 B3-01).
      status: requestConsentStatus(privacyConsentGiven, healthcareConsentGiven, tx),
      detail: [
        `${tx("Согласие на обработку запроса", "Einwilligung zur Bearbeitung der Anfrage")}: ${cabinetConsents.privacy ? cabinetConsentSummaryValue(cabinetConsents.privacyRecorded, tx) : draft.privacyConsent ? tx("да (на бумаге)", "ja (Papier)") : tx("нет", "nein")}`,
        `${tx("Медицинские данные", "Gesundheitsdaten")}: ${cabinetConsents.healthcare ? cabinetConsentSummaryValue(cabinetConsents.healthcareRecorded, tx) : draft.healthcareConsent ? tx("да", "ja") : tx("нет", "nein")}`,
      ].join(" · "),
      action: missingConsentField ? {
        label: tx("Отметить согласия", "Einwilligungen bestätigen"),
        onClick: () => openValidationIssue({ key: "request-consents", step: "order_docs", subtab: "docs", message: readinessReasonLabel(missingConsentField === PRIVACY_CONSENT_ID ? consentReasons[0] : consentReasons[1], tx), fieldId: missingConsentField }),
      } : undefined,
    },
    ...leadOpenBlockingReasons(lead.readiness, lead.qualification_status)
      .filter((reason) => readinessReasonStep(reason) === "order_docs" && !consentReasons.includes(reason))
      .map((reason): RequestReviewRow => ({
        key: `request:${reason}`,
        label: tx("В этом обращении", "In dieser Anfrage"),
        ready: false,
        status: readinessReasonText(reason, tx, draftIsMinor, lead.readiness, commercialDocuments.order_cost_estimate.length > 0),
        detail: "—",
        action: { label: tx("Исправить", "Beheben"), onClick: () => openReadinessReason(reason) },
      })),
  ] : [];
  const patientDocumentReview = repeatPatientId ? <>
    {patientReview.error ? <Banner tone="error"><p>{tx("Не удалось проверить документы пациента", "Patientendokumente konnten nicht geprüft werden")}: {patientReview.error}</p><Button type="button" variant="default" size="sm" onClick={() => void patientReview.refresh().catch(() => undefined)}>{tx("Повторить", "Erneut versuchen")}</Button></Banner> : null}
    {patientReview.loading ? <p role="status" className="text-xs text-muted-foreground">{tx("Проверка документов пациента…", "Patientendokumente werden geprüft…")}</p> : null}
    {patientReview.readiness ? <OrderPatientDocumentReview readiness={patientReview.readiness} documents={[...patientReview.documents, ...documents]} dateTo={draft?.programDateTo || null} lang={lang} busy={isBusy || patientReview.loading} requestRows={requestReviewRows}
      // The new document verified in this request counts at once (QA final-B F-B7).
      renewedPassportExpiry={readinessChecks.get("identity_document_verified") ? step1Portal.intake?.identification?.id_valid_until ?? null : null}
      onRefresh={() => void Promise.all([patientReview.refresh(), refreshLeadState()]).catch(showWizardError)}
      onOpenDocuments={() => { setStep("order_docs"); setOrderDocsSubtab("docs"); window.requestAnimationFrame(() => document.getElementById(CONFIDENTIALITY_RELEASE_ID)?.focus()); }}
      onSaveExpiry={async expiry => { setBusy("passport-expiry"); setError(""); try { return await patientReview.saveExpiry(expiry); } catch (cause) { showWizardError(cause); return false; } finally { setBusy(null); } }} /> : null}
  </> : null;
  // Contracts signed in this request stay lead-owned until the request is
  // completed, so the patient list alone would hide them.
  const reviewContracts = [...contracts.filter((item) => item.lead_id && !patientReview.contracts.some((known) => known.id === item.id)), ...patientReview.contracts];
  const patientContractReview = repeatPatientId && draft ? <Section icon={Archive} title={tx("Сохранённые договоры пациента", "Gespeicherte Patientenverträge")}>
    {periodWarningBanner ? <div className="mb-3">{periodWarningBanner}</div> : null}
    <OrderExistingContractsTable contracts={reviewContracts} selectedId={contract?.id ?? null} lang={lang} busy={isBusy || patientReview.loading}
      onSelect={id => { if (reviewContracts.some(item => item.id === id)) setDraft(current => current ? { ...current, frameworkContractId: id } : current); }} />
    {inheritedContract ? <Button type="button" size="sm" variant="default" disabled={isBusy} onClick={() => setDraft(current => current ? { ...current, frameworkContractId: "" } : current)}>{tx("Оформить договор для этого обращения", "Vertrag für diese Anfrage erstellen")}</Button> : null}
  </Section> : null;
  // "Кто платит" in the documents step; its own interest and source of funds
  // are edited in the AML form (owner 2026-10-19). With `amlPartOnly` only
  // that part, for the AML form opened from another step (one instance on
  // the page at any time, so no input is doubled).
  const renderPayerDeclarationSection = (amlPartOnly: boolean) => leadId && draft ? (
    <LeadPayerDeclarationSection
      leadId={leadId}
      data={payer.data}
      loading={payer.loading}
      loadError={payer.error}
      disabled={isBusy}
      canEdit
      lang={lang}
      tx={tx}
      patientMarker={step1Portal.intake?.patient_payer ?? null}
      portalIntake={step1Portal.intake}
      enhancedDetails={step1Portal.intake?.enhanced_details ?? null}
      amlSlot={payerAmlSlot}
      amlPartHidden
      amlPartOnly={amlPartOnly}
      prefill={payerPrefill}
      prefillRepresentative={payerPrefill ? previousPayer.data?.status.payer_representative ?? null : null}
      payerLink={payerLink}
      payerLinkCanEdit={canEditPayerLink}
      leadLanguage={draft.language}
      onPayerLinkSent={() => void payer.reload()}
      // The archived copy of a previous payer's questionnaire opens in the
      // wizard's preview like every other document (map item 95).
      onOpenPayerDocument={(documentId, title) => {
        const document = documents.find((item) => item.id === documentId);
        if (document) void openOrDownloadDocument(document);
        else void downloadDocumentFile(documentId, `${title}.pdf`).catch(showWizardError);
      }}
      registerAutosave={registerPayerAutosave}
      errorText={(nextError) => errorText(nextError, tx)}
      onSave={async (form) => {
        const targetLeadId = leadId;
        const saved = await payer.save(form);
        if (hydrated.current !== targetLeadId) return;
        handleAmlCountryChange({ payerCountries: payerAmlCountries(saved) });
        // Another payer or e-mail clears the payment route the payer stated:
        // "Данные от пациента" is read afresh, not left stale.
        void reloadStep1PortalState();
        await refreshCommercialState().catch(() => undefined);
      }}
    />
  ) : null;
  // The estimate, the prepayment and the lead's update time: the payer package
  // is loaded again when they change in this session (QA 2026-10-25).
  const payerPackageRefreshKey = [
    quote?.id ?? "",
    quote?.status ?? "",
    quote?.updated_at ?? "",
    String(order?.prepayment_required ?? ""),
    order?.prepayment_amount ?? "",
    lead?.updated_at ?? "",
  ].join("|");
  // Client → payer → GMED, with the payer's Kostenübernahmeerklärung; the
  // payer's signature package (phase 3b) has its panel in the commercial step.
  const renderPayerSignatureFlow = (packagePanel: boolean) => leadId ? (
    <LeadPayerSignatureFlow
      leadId={leadId}
      sequenceHidden
      demoChecks={lead?.readiness.demo_onboarding?.credited_checks}
      signatureDocumentId={sortWizardDocumentsNewestFirst(commercialDocuments.single_order)[0]?.id
        ?? (inheritedContract ? undefined : sortWizardDocumentsNewestFirst(commercialDocuments.framework_contract)[0]?.id)}
      status={payer.data?.status ?? null}
      documents={costAssumptionDocuments}
      disabled={isBusy}
      canGenerate
      tx={tx}
      errorText={(nextError) => errorText(nextError, tx)}
      onChanged={() => { void refreshDocumentsState().catch(showWizardError); }}
      payerPackage={{
        panel: packagePanel,
        canEdit: canEditPayerLink,
        refreshKey: payerPackageRefreshKey,
        onState: (state) => setSignatureEnabled(state.signature_enabled),
        onOpenDocument: (documentId, title) => {
          const document = documents.find((item) => item.id === documentId);
          if (document) void openOrDownloadDocument(document);
          else void downloadDocumentFile(documentId, `${title}.pdf`).catch(showWizardError);
        },
        onChanged: () => {
          void reloadPayer();
          void refreshDocumentsState().catch(showWizardError);
        },
      }}
      renderDocuments={(items) => (
        <WizardDocumentRows
          documents={items}
          complianceKind="cost_coverage_declaration"
          emptyLabel=""
          lang={lang}
          busy={busy}
          disabled={isBusy}
          tx={tx}
          onOpen={(document) => void openOrDownloadDocument(document)}
          onDownload={(document) => void downloadDocument(document)}
          onSign={(document, kind) => void signDocument(document.id, kind)}
          onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
          // The signed scan (owner decision 2026-10-11) also changes the payer's state.
          onChanged={() => { void reloadPayer(); void refreshDocumentsState(); }}
        />
      )}
    />
  ) : null;
  const stepIndex = STEPS.findIndex((item) => item.id === step);
  const previousStep = STEPS[stepIndex - 1];
  const nextStep = STEPS[stepIndex + 1];
  const demoSignatureChecks = lead?.readiness.demo_onboarding?.credited_checks ?? [];
  // The conversion qualifies the lead itself: that blocker alone keeps nothing disabled (owner decision 2026-10-23).
  const visibleCommercialSaveFeedback = commercialSaveFeedback?.followsReadiness
    ? commercialReadinessFeedback(lead?.readiness, tx)
    : commercialSaveFeedback;
  // What staff still have to do: the qualification is no step of its own (the conversion does it).
  const openBlockingReasons = leadOpenBlockingReasons(lead?.readiness, lead?.qualification_status);
  // The program period belongs to the order: an end date added after the client
  // signed the order resets that signature (manual DEV run 2026-10-30), so the
  // release list names it before anything is signed.
  const periodIssues = orderIssues.filter((issue) => issue.key.startsWith("program-date"));
  // Step 1 is checked by «Создать пациента» first (`finishIntake`): an open
  // required field there must not let the footer say "ready" (QA C S3-2).
  const masterDataComplete = Object.keys(masterErrors).length === 0
    && !(step1Portal.mode === "patient" && Object.keys(strictMasterErrors).length > 0);
  // The button stays usable without it: a press leads to the open field.
  const conversionRunnable = leadConversionRunnable(lead?.readiness, lead?.qualification_status)
    && quoteAndPrepaymentReady
    && periodIssues.length === 0;
  const conversionReady = conversionRunnable && masterDataComplete;
  // The order document carries the period: with no date at all it is not made either.
  const orderDocumentPeriodIssues: ValidationIssue[] = periodIssues.length > 0 || !draft || draft.programDateFrom || draft.programDateTo
    ? periodIssues
    : [{
      key: "program-date-from",
      step: "order_docs",
      subtab: "services",
      message: tx("Укажите период программы", "Programmzeitraum angeben"),
      fieldId: ORDER_DATE_FROM_ID,
    }];
  const completionBlockerCount = openBlockingReasons.length + periodIssues.length
    + (!quoteAndPrepaymentReady && !(lead?.readiness.blocking_reasons ?? []).some((reason) => ["Quote is not accepted", "Required prepayment is not complete"].includes(reason)) ? 1 : 0);
  const requestTabHasContent = Boolean(
    draft
    && (
      medicalStepHasContent({
        ...draft,
        hasMedicalRecords,
        medicalDocumentCount: medicalDocuments.length,
      })
      || serviceStepHasContent(draft)
      || draft.specialties.length > 0
    ),
  );
  const amlSigned = readinessChecks.get("enhanced_due_diligence_signed") === true
    || wizardDocuments.enhanced_due_diligence.some((item) => Boolean(item.signed_at))
    || demoSignatureChecks.includes("enhanced_due_diligence_signed");
  const riskHeld = readinessChecks.get("risk_assessment_released") === false
    || risk.assessment?.status === "review_required"
    || risk.assessment?.status === "rejected";
  const payerLinkWaiting = Boolean(
    payerLink.data?.link
    && ["prepared", "sent", "opened", "verified"].includes(payerLink.data.link.status)
    && !payerLink.data.questionnaire?.submitted_at,
  );
  const wizardStatusInput = {
    leadId,
    leadConverted,
    isRepeatIntake,
    isMinor: draftIsMinor,
    masterErrorCount: Object.keys(masterErrors).length,
    waitingForPatientData,
    portalSubmitted: Boolean(step1Portal.intake?.submitted_at),
    requestHasContent: requestTabHasContent,
    hasSpecialties: Boolean(draft && draft.specialties.length > 0),
    riskHeld,
    riskLevel: risk.assessment?.level ?? null,
    riskStatus: risk.assessment?.status ?? null,
    payerLinkWaiting,
    amlPending: amlRequired && !amlSigned,
    orderLinesUnsaved,
    periodIssueCount: periodIssues.length,
    quoteAndPrepaymentReady,
    openBlockingReasons,
    conversionReady,
  };
  const wizardStepStatuses = computeWizardStepStatuses(wizardStatusInput, tx);
  const leadNextAction = draft ? computeLeadNextAction(wizardStatusInput, tx) : null;
  const wizardHeaderBadges: WizardHeaderBadge[] = [];
  if (draftIsMinor) {
    wizardHeaderBadges.push({ key: "minor", label: tx("Несовершеннолетний", "Minderjährig"), tone: "info" });
  }
  if (isRepeatIntake) {
    wizardHeaderBadges.push({
      key: "repeat",
      label: repeatPatientNumber ? `${tx("Повторное", "Erneut")} · ${repeatPatientNumber}` : tx("Повторное обращение", "Erneute Anfrage"),
      tone: "info",
    });
  }
  if (payer.data?.declaration?.payer_kind === "third_party" && payer.data?.status.paying_parent !== true) {
    wizardHeaderBadges.push({
      key: "payer",
      label: payer.data.declaration.payer_type === "organisation"
        ? tx("Плательщик: организация", "Zahler: Organisation")
        : tx("Сторонний плательщик", "Dritter Zahler"),
      tone: "neutral",
    });
  }
  if (risk.assessment && (risk.assessment.level >= 2 || risk.assessment.status === "rejected" || risk.assessment.status === "review_required")) {
    wizardHeaderBadges.push({
      key: "risk",
      label: risk.assessment.status === "rejected"
        ? tx("Риск: отклонён", "Risiko: abgelehnt")
        : tx(`Риск: уровень ${risk.assessment.level}`, `Risiko: Stufe ${risk.assessment.level}`),
      tone: risk.assessment.status === "rejected" || risk.assessment.level >= 3 ? "error" : "warning",
    });
  }
  const orderServicesAttentionCount = periodIssues.length
    + (orderLinesUnsaved ? 1 : 0)
    + openBlockingReasons.filter((reason) => readinessReasonOrderSubtab(reason) === "services").length
    + (!quoteAndPrepaymentReady && !openBlockingReasons.some((reason) => ["Quote is not accepted", "Required prepayment is not complete"].includes(reason)) ? 1 : 0);
  const orderDocsAttentionCount = openBlockingReasons.filter((reason) => readinessReasonOrderSubtab(reason) === "docs").length;
  const nonMedicalPatientUploads = patientUploadDocuments.filter(
    (item) => !medicalDocuments.some((medical) => medical.id === item.id),
  );
  // Why «Подписано на бумаге» would be refused now (409 `*_document_outdated`
  // of the paper signature): the button waits and the reason stands beside
  // it instead of a refusal after the scan (QA 2026-10-25).
  // The server tells per document whether its terms are still current
  // (`terms_current`, documents.rs); a readiness check of the same name is
  // honoured too should one appear. A stale PDF cannot be signed on paper
  // (409 order_document_outdated / estimate_document_outdated).
  // QA 2026-10-31 (D-02): the document would be signed without the added line.
  const orderLinesUnsavedText = orderLinesUnsaved
    ? tx(
        "Позиции заказа изменены и ещё не сохранены: нажмите «Сохранить договор и заказ» и создайте новую версию документа",
        "Auftragspositionen geändert und noch nicht gespeichert: „Vertrag und Auftrag speichern“ klicken und eine neue Dokumentversion erstellen",
      )
    : null;
  const paperSignatureBlocker = (document: Pick<DocumentItem, "generated_template_id" | "terms_current">): string | null => {
    if (orderLinesUnsavedText && ["single_order", "order_cost_estimate"].includes(document.generated_template_id ?? "")) {
      return orderLinesUnsavedText;
    }
    const checks = lead?.readiness.checks ?? [];
    const failing = (key: string) => document.terms_current === false
      || checks.some((check) => check.key === key && !check.passed);
    const template = document.generated_template_id ?? "";
    if (template === "single_order" && failing("order_document_outdated")) {
      return tx("Документ заказа устарел — создайте новую версию и подпишите её", "Einzelauftrag veraltet – neue Version erstellen und unterschreiben lassen");
    }
    if (template === "order_cost_estimate" && failing("estimate_document_outdated")) {
      return tx("Документ сметы создан до последнего изменения сумм или предоплаты — создайте новую версию", "Kostenvoranschlag vor der letzten Änderung von Beträgen oder Vorauszahlung erstellt – neue Version erstellen");
    }
    if (template === "framework_contract" && document.terms_current === false) {
      return tx("Договор называет другого заказчика — создайте новую версию и подпишите её", "Der Vertrag nennt einen anderen Auftraggeber – neue Version erstellen und unterschreiben lassen");
    }
    return null;
  };

  if (!leadId && !createMode) return null;
  const autosaveIsDirty = autosaveStatus === "dirty"
    || autosaveStatus === "saving"
    || autosaveStatus === "error";
  const saveInProgress = isBusy || autosaveStatus === "saving";
  // A create-mode form with typed data and no lead yet: closing it loses that data.
  const createModeUnsaved = createMode && !leadId && !saveInProgress && autosaveIsDirty;
  // QA 2026-10-31: a document confirmed with empty fields counted as identified.
  // Unknown data (still loading, or a role that may not read them) leave the
  // decision to the server.
  const identityConfirmBlocked = (() => {
    const intake = step1Portal.intake;
    if (!draft || !intake || intake.identification_hidden || !intake.identification) return null;
    const today = appDateKey();
    const document = identityDocumentDraft(intake.identification, draft.passportExpiry);
    const status = identityDocumentStatus(document, {
      today,
      scans: null,
      errors: identityDocumentFieldErrors(document, { today, birthDate: draft.birthDate || null }),
    });
    if (status.kind === "complete") return null;
    // The form right below lists the missing fields itself: the same sentence stood twice (QA 2026-11-10).
    return status.kind === "incomplete"
      ? tx("Сначала заполните данные документа в форме ниже", "Zuerst die Ausweisdaten im Formular unten ausfüllen")
      : identityDocumentStatusText(status, tx);
  })();
  // «Данные заполнены из записи …» belongs to the creating session; the PEP
  // hint stays until the person answers the PEP question (QA 2026-10-25).
  const sessionPrefill = prefilledFromSource && prefilledFromSource.leadId === (leadId ?? createdLeadId)
    ? prefilledFromSource
    : null;
  const showSourcePepHint = sourcePepHintActive(lead, {
    sessionHint: Boolean(sessionPrefill?.pep),
    pepAnswer: step1Portal.intake?.identification?.pep_self,
  });
  const editingTrustedContact = Boolean(
    trustedContactEditor
    && draft?.trustedContacts.some((contact) => contact.id === trustedContactEditor.id),
  );
  // Who represents the lead, as the server knows it: the sheets of a minor are
  // made per legal representative, an adult's representative and legal
  // guardian get one each beside the adult's, and a contact with GwG data
  // keeps them.
  const portalRepresentation = step1Portal.intake?.representation ?? null;
  // PEP and sanctions answers per person and staff's review per person (owner
  // decision 2026-10-23): the patient, each person who acts for the lead, the
  // third-party payer — never one person's answer for another.
  const amlPayerQuestionnaire = payerLink.data?.questionnaire ?? null;
  const amlPayerSent = amlPayerQuestionnaire && amlPayerQuestionnaire.source !== "cabinet"
    && (amlPayerQuestionnaire.submitted_at || amlPayerQuestionnaire.state === "submitted")
    ? amlPayerQuestionnaire
    : null;
  const amlPayerDeclaration = payer.data?.declaration ?? null;
  const amlPepPersons = draft ? pepPersons({
    fields: draft.amlEnhancedDueDiligence,
    patientName: `${draft.firstName} ${draft.lastName}`,
    patientAnswers: step1Portal.intake?.identification_hidden ? null : step1Portal.intake?.identification ?? null,
    representatives: portalRepresentation?.representatives ?? [],
    // A third-party row of before that names a parent is the parent's card
    // (the server's `paying_parent`), never a second person.
    thirdPartyPayer: amlPayerDeclaration?.payer_kind === "third_party" && payer.data?.status.paying_parent !== true,
    payerName: amlPayerSent?.answers.organisation_name?.trim()
      || [amlPayerSent?.answers.first_name, amlPayerSent?.answers.last_name].filter(Boolean).join(" ")
      || amlPayerDeclaration?.organisation_name?.trim()
      || [amlPayerDeclaration?.first_name, amlPayerDeclaration?.last_name].filter(Boolean).join(" "),
    payerAnswers: amlPayerSent?.answers ?? null,
  }) : [];
  // A representative's own files of one kind (QA 2026-10-10: they sat under
  // "Другие документы"), with who uploaded each — the cabinet or staff.
  const representativeFileRows = (person: LeadRepresentative, kind: RepresentativeUploadKind) => {
    const uploads = kind === "authority" ? person.authority_documents : person.identity_documents;
    const byId = new Map(uploads.map((item) => [item.id, item]));
    const files = documents.filter((item) => byId.has(item.id) && !item.file_deleted_at);
    // A parent who is a patient: the passport of the patient record counts here;
    // it is not one of this lead's documents, so it is named, not managed (DEV 2026-10-27).
    // A repeat request: the parent's checked copy of the same valid document on the
    // earlier request counts the same way (owner 2026-11-13).
    const fromRecord = uploads.filter((item) => (item.from_patient_record || item.from_earlier_request) && !files.some((file) => file.id === item.id));
    if (files.length === 0 && fromRecord.length === 0) return null;
    return (
      <>
      {fromRecord.map((item) => (
        <div
          key={item.id}
          className="flex flex-wrap items-center gap-2 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm"
          data-testid={item.from_earlier_request ? "representative-file-from-earlier-request" : "representative-file-from-patient-record"}
        >
          <FileText aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
          <span className="min-w-0 break-all">{item.file_name || tx("Документ", "Dokument")}</span>
          <StatusChip tone="success">
            {item.from_earlier_request
              ? tx("Из прежней заявки", "Aus der früheren Anfrage")
              : tx("Из карточки пациента", "Aus der Patientenakte")}
          </StatusChip>
        </div>
      ))}
      {files.length > 0 ? <WizardDocumentRows
        documents={files}
        emptyLabel=""
        lang={lang}
        busy={busy}
        disabled={isBusy}
        tx={tx}
        onOpen={(document) => void openOrDownloadDocument(document)}
        onDownload={(document) => void downloadDocument(document)}
        onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
        onChanged={() => { void refreshDocumentsState(); }}
        documentNote={(document) => {
          const upload = byId.get(document.id);
          return upload ? <StatusChip tone="neutral">{representativeFileOrigin(upload, tx)}</StatusChip> : null;
        }}
      /> : null}
      </>
    );
  };
  const afterRepresentativeUpload = () => {
    void reloadStep1PortalState();
    void risk.controller.reload();
    void refreshDocumentsState();
  };
  const gwgDataContactIds = new Set(
    (portalRepresentation?.representatives ?? []).flatMap((person) => (person.has_data ? [person.id] : [])),
  );
  const gwgSheets = gwgSheetPlan({
    minor: identification.status?.minor
      ?? step1Portal.intake?.minor
      ?? (draft ? isMinor(draft.birthDate, new Date()) : false),
    representatives: identification.status
      ? identification.status.representatives
      // Before the status answers: the persons who act for the child, as the server lists them.
      : (portalRepresentation?.representatives ?? []).filter((person) => person.slot !== null).map((person) => ({
          id: person.id,
          name: representativeName(person),
        })),
    actingPersons: adultActingPersons(portalRepresentation?.representatives).map((person) => ({
      id: person.id,
      name: representativeName(person),
    })),
    payer: payer.data?.declaration,
    payerSamePersonName: payerSamePerson(identification.status)?.name ?? null,
    payerSamePersonUnknown: !identification.loaded,
  });
  if (purgedByRetention) {
    // Nothing is left to save or to show: only the notice and the way out.
    return (
      <Dialog open={open} onOpenChange={(nextOpen) => { if (!nextOpen) onOpenChange(false); }}>
        <DialogContent className="sm:max-w-md" data-testid="lead-wizard-purged">
          <DialogHeader>
            <DialogTitle>{leadPurgedTitle(lang === "de" ? "de" : "ru")}</DialogTitle>
            <DialogDescription>{leadPurgedText(lang === "de" ? "de" : "ru")}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              {tx("Закрыть", "Schließen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    );
  }
  // Where a refused paper signature leads: the payer's section, the risk
  // assessment or the person's card (DEV 2026-10-27).
  const signatureErrorJump: WizardSignatureJump = (error) => {
    if (error instanceof ApiRequestError && error.body?.error === "payer_gate_blocked") {
      const reasons = Array.isArray(error.body.reasons) ? error.body.reasons : [];
      if (reasons.length === 1 && reasons[0] === "client_order_signature_missing") return null;
      return {
        label: goToPayerLabel,
        onClick: () => openValidationIssue({ key: "payer-declaration", step: "payer_compliance", message: "", fieldId: PAYER_SECTION_ID }),
      };
    }
    if (isGwgPayerSheetIncomplete(error)) {
      // A person who pays: straight to «Документ плательщика» (qa-fix-117).
      const fieldId = error instanceof ApiRequestError && error.body?.scope === "payer_person"
        ? PAYER_ID_DATA_CARD_ID
        : PAYER_SECTION_ID;
      return {
        label: goToPayerLabel,
        onClick: () => openValidationIssue({ key: "payer-declaration", step: "payer_compliance", message: "", fieldId }),
      };
    }
    if (riskGateRefusal(error)) {
      return {
        label: tx("Перейти к оценке риска", "Zur Risikobewertung"),
        onClick: () => openValidationIssue({ key: "risk-assessment", step: "payer_compliance", message: "", fieldId: RISK_ASSESSMENT_SECTION_ID }),
      };
    }
    const slot = representativeDocumentSlot(error);
    const focus = representativeDocumentFocus(error);
    const representativeId = slot && slot !== "patient"
      ? step1Portal.intake?.representation?.representatives.find((person) => person.slot === slot)?.id ?? null
      : null;
    if (slot === "patient" || representativeId) {
      return {
        label: focus === "authority" && representativeId
          ? tx("Загрузить подтверждение полномочий", "Vertretungsnachweis hochladen")
          : tx("Перейти к данным документа", "Zu den Ausweisdaten"),
        onClick: () => openRepresentativeIdData(representativeId ?? "patient", representativeId ? focus : null),
      };
    }
    return null;
  };

  // The client's paper signature of the Einzelauftrag and of the KV, and
  // GMED's confirmation of the order: one action each, offered in the row of
  // the document in step 4 and where it stood before (owner 2026-11-30).
  const orderClientSignature = orderClientSignatureState(
    commercialDocuments.single_order.filter((document) => (
      Boolean(document.signed_at)
      || documentMatchesOrderTerms(document.created_at, order?.client_signature?.terms_changed_at)
    )),
    signedPatient,
  );
  const renderOrderPaperSignature = (document: DocumentItem, size: "xs" | "sm" = "sm") => (
    <PaperSignatureConfirmButton
      documentId={document.id}
      title={wizardDocumentFilename(document)}
      lang={lang}
      size={size}
      label={tx("Подписано на бумаге", "Auf Papier unterschrieben")}
      disabled={isBusy || Boolean(paperSignatureBlocker(document))}
      errorText={(error) => wizardSignatureErrorText(error, tx)}
      errorAction={signatureErrorJump}
      onDone={() => {
        setSignedPatient(true);
        void refreshDocumentsState();
      }}
    />
  );
  const renderEstimatePaperSignature = (document: DocumentItem, label: string, size: "xs" | "sm" = "sm") => (
    <PaperSignatureConfirmButton
      documentId={document.id}
      title={wizardDocumentFilename(document)}
      lang={lang}
      size={size}
      label={label}
      disabled={isBusy || !quote || !quoteIsCurrent || Boolean(paperSignatureBlocker(document))}
      errorText={(error) => wizardSignatureErrorText(error, tx)}
      errorAction={signatureErrorJump}
      onDone={() => {
        if (leadId) {
          clearApiCache(`/leads/${leadId}`);
          clearApiCache("/quotes");
          clearApiCache("/orders");
        }
        void refreshDocumentsState();
        void reload(false, true);
      }}
    />
  );
  const renderAgencyOrderConfirmation = (withDivider = true) => (
    <ToggleRow
      checked={signedAgency}
      disabled={isBusy || agencyOrderConfirmationBlocked(signedPatient, signedAgency)}
      onChange={(checked) => {
        setSignedAgency(checked);
        void saveFlags({ signed_agency: checked }, { signed_agency: signedAgency });
      }}
      label={tx("Агентство подтвердило заказ", "Auftrag von der Agentur bestätigt")}
      withDivider={withDivider}
    />
  );
  // The payer's papers (Kostenübernahmeerklärung and the documents of the
  // payer's package) are also signed in step 4, in their own row.
  const payerSigningDocuments = documents.filter((item) => (
    !item.file_deleted_at
    && item.has_stored_file !== false
    && (PAYER_PACKAGE_TEMPLATE_IDS as readonly string[]).includes(item.generated_template_id ?? "")
  ));

  return (
    <WizardSignatureJumpContext.Provider value={signatureErrorJump}>
    <WizardDocumentRowErrorProvider value={documentRowError}>
    <PortalUploadsProvider
      intake={step1Portal.intake}
      canReview={canReviewPortalUploads}
      onReviewed={reloadStep1Portal}
    >
      <Dialog
        open={open}
        modal={!documentPreview}
        // Pending edits are saved on close (below); only a save that failed asks
        // before discarding — and a new lead not created yet, whose typed data
        // nothing can save on close (QA 2026-10-25, F-W1/F-G8: Escape or a click
        // outside lost the whole form without a question).
        // Also positions added to the order and not saved: closing loses them (D-02).
        // Not while the client form lies over the wizard: its Escape asks nothing here.
        dirty={!clientForm.open && ((!saveInProgress && autosaveStatus === "error") || createModeUnsaved || orderLinesUnsaved)}
        onOpenChange={(nextOpen, details) => {
          // Escape over a document preview closes the preview only, never the
          // whole wizard (QA 2026-10-30: one Escape closed both).
          if (
            !nextOpen
            && details.reason === "escape-key"
            && (documentPreview || Date.now() - documentPreviewClosedAtRef.current < 500)
          ) {
            details.cancel();
            if (documentPreview) replaceDocumentPreview(null);
            return;
          }
          // The client form, a list or a popover over the wizard: the key is theirs
          // (QA 2026-10-31: Escape in the form closed both, the form is a sibling
          // dialog and the wizard hears the same key).
          if (
            !nextOpen
            && details.reason === "escape-key"
            && (clientForm.open
              || Date.now() - clientFormClosedAtRef.current < 500
              || auxiliaryOverlayEscapedRecently())
          ) {
            details.cancel();
            return;
          }
          if (!nextOpen && saveInProgress) {
            details.cancel();
            return;
          }
          // Staff chose to discard: no further save (QA 2026-10-30: a save that
          // failed again kept the wizard open after «не сохранять»).
          if (!nextOpen && String(details.reason) === CONFIRMED_DISMISS_REASON) {
            onOpenChange(false);
            return;
          }
          if (!nextOpen) {
            details.cancel();
            const targetLeadId = leadId;
            // A pick made just before Escape (a second specialisation, a
            // checkbox) is saved first, not lost with the close (QA 2026-10-25).
            // The snapshot itself decides too: a pick whose autosave status was not
            // marked yet (a background reload under way) was lost with the close
            // (QA F-C2: a citizenship picked right before Escape).
            const pendingDraft = Boolean(targetLeadId) && !leadConverted && (
              autosaveIsDirty
              || (autosaveSnapshot !== null
                && autosaveSnapshotSignature(autosaveSnapshot) !== lastSavedAutosaveSignatureRef.current)
            );
            void (async () => {
              if (!(await flushPayerAutosave())) return;
              if (pendingDraft && !(await save(step, false))) return;
              if (activePayerLeadIdRef.current === targetLeadId
                && (hydrated.current === targetLeadId || (!targetLeadId && hydrated.current === "__new__"))) {
                onOpenChange(false);
              }
            })();
            return;
          }
          onOpenChange(nextOpen);
        }}
      >
      <DialogContent
        overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
        showOverlay={!documentPreview}
        showCloseButton={!saveInProgress}
        className="lead-wizard-dialog flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-clip rounded-lg p-0 [&_dt]:font-mono [&_[data-wizard-field-label]]:font-mono sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),68rem)] sm:w-[91vw] sm:max-w-[91vw] sm:pb-0"
      >
        <DialogTitle className="sr-only">{tx("Оформление обращения", "Lead-Aufnahme")}</DialogTitle>
        <LeadWizardHeader
          title={
            lead
              ? leadDisplayName(lead, tx)
              : existingPatient
                ? [existingPatient.first_name, existingPatient.last_name].filter(Boolean).join(" ")
                : createMode
                  ? tx("Новый лид", "Neuer Lead")
                  : tx("Оформление обращения", "Lead-Aufnahme")
          }
          badges={wizardHeaderBadges}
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
                {withFinalPeriod(retentionDeadlineNotice(retentionDeadline, retentionDays, lang))}
              </StatusChip>
            ) : null
          }
          canMarkNotQualified={Boolean(leadId && lead && ["new", "in_progress", "qualified"].includes(lead.qualification_status))}
          canReopen={Boolean(leadId && lead && ["not_qualified", "archived"].includes(lead.qualification_status))}
          canArchive={Boolean(
            leadId && !(lead && (
              ["archived", "deleted"].includes(lead.qualification_status)
              || (lead.failed_outcome?.status ?? "none") !== "none"
              || isConvertedLead(lead)
            )),
          )}
          canShowDetails={Boolean(onShowDetails && leadId)}
          canRefresh={Boolean(leadId)}
          loading={loading}
          disabled={isBusy}
          tx={tx}
          onNotQualified={openNotQualified}
          onReopen={() => {
            if (!leadId) return;
            void updateLeadStatus(leadId, "in_progress")
              .then(() => refreshLeadState())
              .catch((nextError) => setError(errorText(nextError, tx)));
          }}
          onArchive={() => setArchiveConfirmOpen(true)}
          onShowDetails={() => {
            if (!onShowDetails || !leadId) return;
            void flushLeadAutosaveRef.current().then(() => onShowDetails(leadId)).catch(showWizardError);
          }}
          onRefresh={() => {
            void flushLeadAutosaveRef.current()
              .then(() => Promise.all([reload(true, false, false, true), patientReview.refresh()]))
              .catch(showWizardError);
          }}
        />

        {/* No «Сотруднику: …» prose (owner 2026-11-30): the step badges and step 5's list name what is open. */}
        <LeadWizardNextActionBar
          action={leadNextAction?.actor === "staff" && leadNextAction.tone === "brand" ? null : leadNextAction}
          currentStep={step}
          disabled={loading || isBusy}
          onJump={(targetStep, targetSubtab, targetFieldId) => {
            if (targetStep === "signing_release" && step !== "signing_release" && !targetFieldId) {
              void navigateToStep("signing_release");
              return;
            }
            if (targetStep !== step && !leadId && createMode) {
              void navigateToStep(targetStep);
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
          statuses={wizardStepStatuses}
          isRepeatIntake={isRepeatIntake}
          disabled={loading || isBusy}
          tx={tx}
          stepNavRef={stepNavRef}
          stepTabsRef={stepTabsRef}
          stepPillRef={stepPillRef}
          onSelect={(target) => void navigateToStep(target)}
        />

        <main ref={stepPanelRef} id="lead-wizard-step-panel" role="tabpanel" aria-labelledby={`lead-wizard-tab-${step}`} tabIndex={-1} aria-busy={loading || isBusy} className="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-scroll overscroll-contain bg-muted p-3 outline-none [scrollbar-gutter:stable]">
          <SanctionsLeadBanner leadId={leadId} refreshKey={lead} className="mb-2" />
          {leadConverted ? (
            <div
              role="status"
              data-testid="lead-converted-banner"
              className="mb-2 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-violet-200 bg-violet-50 px-3 py-2 text-sm text-violet-950 dark:border-violet-900 dark:bg-violet-950/30 dark:text-violet-100"
            >
              <UserRoundCheck aria-hidden="true" className="size-4 shrink-0" />
              <span className="min-w-0 flex-1">
                <span className="font-medium">{tx("Пациент создан", "Patient angelegt")}</span>
                {convertedPatient && (convertedPatient.name || convertedPatient.number)
                  ? `: ${[convertedPatient.name, convertedPatient.number].filter(Boolean).join(", ")}`
                  : ""}
                {" — "}
                {tx(
                  "данные обращения только для чтения; изменения вносятся в карточке пациента.",
                  "die Angaben sind nur noch lesbar; Änderungen erfolgen in der Patientenakte.",
                )}
              </span>
              {lead?.converted_patient_id ? (
                <StaffLink
                  to={`/patients/${encodeURIComponent(lead.converted_patient_id)}`}
                  className={cn(buttonVariants({ size: "sm" }), "shrink-0")}
                  data-testid="lead-converted-open-patient"
                  onClick={() => onOpenChange(false)}
                >
                  {tx("Открыть карточку пациента", "Patientenakte öffnen")}
                  <ArrowRight aria-hidden="true" className="size-3.5" />
                </StaffLink>
              ) : null}
            </div>
          ) : null}
          {/* Read-only for a converted lead: every control inside is off, the tabs and Step 4 subtab switcher stay usable (QA 2026-10-25). */}
          <fieldset disabled={leadConverted && step !== "order_docs"} aria-readonly={leadConverted || undefined} data-readonly={leadConverted ? "true" : undefined} className="m-0 min-w-0 border-0 p-0">
          {/* The fieldset turns native controls off; the scope turns off the shared
              ones it cannot reach (date pickers, lists in portals) — QA 2026-10-25, F-W8. */}
          <ClientFormEditContext.Provider value={clientFormEdit}>
          <PortalMarkerKindsContext.Provider value={portalMarkerKinds}>
          <ReadOnlyScope active={leadConverted} banner={false}>
          {validationIssues.length > 0 ? (
            <div role="alert" aria-live="assertive" className="mb-2">
              <Banner tone="error">
                <div className="flex items-center gap-2 font-medium">
                  <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
                  {tx("Требуют внимания", "Bitte prüfen")}
                </div>
                <ul className="mt-2 space-y-1.5">
                  {validationIssues.map((issue) => (
                    <li key={issue.key}>
                      <button
                        type="button"
                        className="w-full text-left text-xs leading-5 underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        onClick={() => openValidationIssue(issue)}
                      >
                        <span className="font-medium">{readinessStepLabel(issue.step, tx, isRepeatIntake)}:</span>{" "}
                        {issue.message}
                      </button>
                    </li>
                  ))}
                </ul>
              </Banner>
            </div>
          ) : null}
          {loading && !lead ? <div role="status" aria-live="polite" className="flex items-center gap-2 py-12 text-sm text-muted-foreground"><LoaderCircle aria-hidden="true" className="size-4 animate-spin" />{tx("Загрузка…", "Wird geladen…")}</div> : null}

          {draft && step === "client" ? (
            <section className="min-w-0 space-y-2.5">
              {sessionPrefill?.notice || showSourcePepHint ? (
                <div
                  data-testid="lead-prefilled-from-source"
                  className="flex flex-col gap-2 rounded-xl border border-border/50 bg-muted/30 px-3.5 py-3 text-xs leading-5 text-muted-foreground"
                >
                  {sessionPrefill?.notice ? (
                    <p className="text-foreground">
                      {sessionPrefill.notice}
                    </p>
                  ) : null}
                  {showSourcePepHint ? (
                    <StatusChip tone="warning" data-testid="lead-source-pep-hint">
                      <CircleAlert aria-hidden="true" />
                      <span>{sourcePepHintText(tx)}</span>
                    </StatusChip>
                  ) : null}
                </div>
              ) : null}
              {lead?.message ? (
                <div className="flex items-start gap-2.5 rounded-xl border border-amber-200 bg-amber-50/80 px-3.5 py-2.5 text-xs leading-5 text-amber-950 dark:border-amber-900 dark:bg-amber-950/30 dark:text-amber-100" data-testid="lead-wizard-client-message">
                  <MessageSquareText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
                  <div className="min-w-0 flex-1">
                    <span className="font-mono text-[11px] font-medium opacity-80">
                      <span>{tx("Комментарий клиента", "Kundennachricht")}</span>:
                    </span>{" "}
                    <span className="whitespace-pre-wrap break-words">{lead.message}</span>
                  </div>
                </div>
              ) : null}
              {lead ? (
                <WizardCollapsibleCard
                  testId="lead-wizard-questionnaire-facts"
                  title={tx("Данные опросника", "Fragebogendaten")}
                  badge={<StatusBadge tone={intakeTypeTone(lead)}>{intakeTypeLabel(lead, tx)}</StatusBadge>}
                  summary={[
                    lead.source ? leadSourceLabel(lead.source, t) : null,
                    intakeFlowLabel(lead.flow, tx),
                  ].filter(Boolean).join(" · ")}
                  defaultOpen={false}
                >
                  <LeadQuestionnaireFacts
                    items={[
                      { label: tx("Канал поступления", "Eingangskanal"), value: lead.source ? leadSourceLabel(lead.source, t) : tx("Не указано", "Nicht angegeben") },
                      { label: tx("Тип формы", "Formulartyp"), value: intakeFlowLabel(lead.flow, tx) },
                      ...(isExternalIntakeLead ? [{
                        label: tx("Язык заполнения", "Eingabesprache"),
                        value: normalizedLanguageCode(lead.locale)
                          ? languageLabel(normalizedLanguageCode(lead.locale), lang)
                          : lead.locale || tx("Не указано", "Nicht angegeben"),
                      }] : []),
                      ...(isExternalIntakeLead ? [
                        { label: tx("Тип основного телефона", "Typ der Hauptnummer"), value: phoneTypeLabel(lead.primary_phone_type, tx) },
                        ...(lead.phones?.length
                          ? lead.phones.map((item, index, all) => ({
                              label: all.length > 1
                                ? `${tx("Телефон из опросника", "Telefon aus dem Fragebogen")} ${index + 1}`
                                : tx("Телефон из опросника", "Telefon aus dem Fragebogen"),
                              value: `${item.number} · ${phoneTypeLabel(item.type, tx)}`,
                            }))
                          : [{
                              label: tx("Телефоны из опросника", "Telefonnummern aus dem Fragebogen"),
                              value: tx("Не указано", "Nicht angegeben"),
                            }]),
                      ] : []),
                    ]}
                  />
                </WizardCollapsibleCard>
              ) : null}
              <Step1PortalProvider
                mode={step1Portal.mode}
                intake={step1Portal.intake}
                errorIdByDraftKey={STEP1_PORTAL_ERROR_IDS}
                patientFilledKeys={PATIENT_FILLED_KEYS}
                portalFieldByDraftKey={PORTAL_FIELD_BY_DRAFT_KEY}
                filledDraftKeys={step1FilledDraftKeys}
                tx={tx}
              >
              <Section
                icon={draftIsMinor ? Baby : SquareUserRound}
                title={draftIsMinor ? tx("Личные данные ребёнка", "Persönliche Daten des Kindes") : tx("Личные данные", "Persönliche Daten")}
                // A repeat order of a known patient offers the same choice:
                // the patient fills the request in the cabinet (owner 2026-12-11).
                accessory={(
                  <div className="flex flex-wrap items-center justify-end gap-2">
                    {leadId && !leadConverted ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-8 gap-1.5"
                        data-testid="lead-wizard-portal-access"
                        disabled={isBusy}
                        onClick={() => setPortalAccessOpen(true)}
                      >
                        <KeyRound aria-hidden="true" className="size-3.5" />
                        {tx("Доступ к кабинету", "Zugang zum Kabinett")}
                      </Button>
                    ) : null}
                    <Step1FillModeSwitch mode={step1Portal.mode} onChange={step1Portal.setMode} disabled={isBusy} tx={tx} />
                    {/* Everything the client fills in, staff fill in too: the client's own form (owner 2026-10-29). */}
                    {canEditClientForm || (!leadId && canEditPayerLink) ? (
                      <span className="inline-flex" data-testid="lead-wizard-client-form-wrapper" title={canEditClientForm ? undefined : tx(
                        "Сначала заполните имя, дату рождения, пол и e-mail и нажмите «Далее» — после создания обращения анкету можно заполнить за клиента",
                        "Zuerst Name, Geburtsdatum, Geschlecht und E-Mail ausfüllen und «Weiter» klicken – danach kann das Formular für den Kunden ausgefüllt werden",
                      )}>
                        <Button type="button" variant="outline" size="sm" className="h-8 gap-1.5" data-testid="lead-wizard-client-form"
                          aria-label={tx("Заполнить анкету за клиента", "Formular für den Kunden ausfüllen")}
                          disabled={!canEditClientForm} onClick={() => openClientForm("person")}>
                          <FileText className="size-3.5" />
                          {tx("Заполнить анкету", "Formular ausfüllen")}
                        </Button>
                      </span>
                    ) : null}
                  </div>
                )}
              >
              {step1Portal.modeFailed ? (
                <p role="alert" className="mb-3 text-xs font-medium text-destructive" data-testid="step1-fill-mode-error">
                  {tx("Выбор «кто заполняет» не сохранён. Попробуйте ещё раз.", "Die Auswahl, wer ausfüllt, wurde nicht gespeichert. Bitte erneut versuchen.")}
                </p>
              ) : null}
              {step1Portal.patientUpdatedAt ? (
                <PatientUpdatedBanner at={step1Portal.patientUpdatedAt} onClose={step1Portal.dismissPatientUpdate} tx={tx} />
              ) : null}
              <Step1PortalSummary intake={step1Portal.intake} tx={tx} />
              {masterOpenIssues.length > 0 && validationContext?.kind !== "master" && !masterValidationAttempted ? (
                // The fields the stepper counts as open, named here (A-4); "Показать
                // поля" marks each of them and leads to the first.
                <div
                  role="status"
                  data-testid="lead-master-data-open-fields"
                  className="wizard-notice mb-2 flex flex-wrap items-start gap-x-3 gap-y-1.5 rounded-lg border border-amber-200 bg-amber-50/80 px-3 py-2 text-xs leading-5 text-amber-950 dark:border-amber-900 dark:bg-amber-950/30 dark:text-amber-100"
                >
                  <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
                  <span className="min-w-0 flex-1">
                    <span className="font-medium">{tx("Шаг не завершён. ", "Schritt noch offen. ")}</span>
                    {masterOpenIssues.map((issue) => issue.message).join(" · ")}
                  </span>
                  <Button
                    type="button"
                    variant="default"
                    size="xs"
                    className="shrink-0"
                    disabled={isBusy}
                    onClick={() => {
                      setValidationContext({ kind: "master" });
                      setMasterValidationAttempted(true);
                      const firstFieldId = masterOpenIssues.find((issue) => issue.fieldId)?.fieldId;
                      if (firstFieldId) {
                        window.requestAnimationFrame(() => {
                          document.getElementById(firstFieldId)?.focus();
                        });
                      }
                    }}
                  >
                    {tx("Показать поля", "Felder anzeigen")}
                  </Button>
                </div>
              ) : null}
              <div className="wizard-form-grid grid gap-x-3 gap-y-2 md:grid-cols-2">
                {intakeAsksDiscoverySource(isRepeatIntake) ? (
                // A row of its own: the person's fields below pair up (first | last name, street | postal code).
                <div className="grid gap-x-3 gap-y-2 md:col-span-2 md:grid-cols-2">
                  <Field label={tx("Откуда вы о нас узнали?", "Wie sind Sie auf uns aufmerksam geworden?")} htmlFor={STEP1_CONTROL_IDS.discoverySource}>
                    <NativeComboboxSelect
                      id={STEP1_CONTROL_IDS.discoverySource}
                      aria-label={tx("Откуда вы о нас узнали?", "Wie sind Sie auf uns aufmerksam geworden?")}
                      name="discovery_source"
                      value={draft.discoverySource}
                      onChange={(event) => changeDiscoverySource(event.target.value)}
                      className={selectClass}
                    >
                      <option value="">{tx("Выберите источник", "Quelle auswählen")}</option>
                      {draft.discoverySource && !DISCOVERY_SOURCE_OPTIONS.some((option) => option.value === draft.discoverySource) ? (
                        <option value={draft.discoverySource}>
                          {tx("Текущее значение", "Aktueller Wert")}: {draft.discoverySource}
                        </option>
                      ) : null}
                      {DISCOVERY_SOURCE_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {lang === "de" ? option.de : option.ru}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  {draft.discoverySource === "customer_referral" ? (
                    <Field
                      label={tx("Рекомендовавший клиент", "Empfehlender Kunde")}
                      required
                      error={visibleMasterError("referrerPatientId")}
                      errorId={`${MASTER_FIELD_IDS.referrerPatientId}-error`}
                      htmlFor={MASTER_FIELD_IDS.referrerPatientId}
                    >
                      <NativeComboboxSelect
                        id={MASTER_FIELD_IDS.referrerPatientId}
                        name="referrer_patient_id"
                        value={draft.referrerPatientId}
                        required
                        aria-invalid={Boolean(visibleMasterError("referrerPatientId"))}
                        aria-describedby={visibleMasterError("referrerPatientId")
                          ? `${MASTER_FIELD_IDS.referrerPatientId}-error`
                          : undefined}
                        className={cn(selectClass, visibleMasterError("referrerPatientId") && "border-destructive")}
                        searchPlaceholder={tx("Найти клиента по имени или PID", "Kunde nach Name oder PID suchen")}
                        onSearchChange={setReferrerSearch}
                        missingValueLabel={() => draft.referrerPatientLabel || draft.referrerPatientId}
                        onBlur={() => touchMasterField("referrerPatientId")}
                        onChange={(event) => changeReferrerPatient(event.target.value)}
                      >
                        <option value="">{tx("Выберите клиента", "Kunden auswählen")}</option>
                        {/* Filtered by what is typed now, whatever the server answered last (QA 2026-10-11, N-16). */}
                        {filterPatientsBySearch(referrerPatients, referrerSearch).map((patient) => (
                          <option key={patient.id} value={patient.id} data-search-text={patientSearchText(patient)}>
                            {referrerPatientOptionLabel(patient)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                      {referrerPatientsError || referrerPatientsLoading ? (
                        <p className={cn(
                          "mt-1.5 text-[11.5px] leading-tight",
                          referrerPatientsError ? "text-destructive" : "text-muted-foreground",
                        )}>
                          {referrerPatientsError || tx("Загрузка клиентов…", "Kunden werden geladen…")}
                        </p>
                      ) : null}
                    </Field>
                  ) : null}
                  {draft.discoverySource === "other" ? (
                    <Field label={tx("Укажите источник", "Andere Quelle angeben")} htmlFor={STEP1_CONTROL_IDS.discoverySourceOther}>
                      <Input
                        id={STEP1_CONTROL_IDS.discoverySourceOther}
                        name="discovery_source_other"
                        autoComplete="off"
                        className={inputClass}
                        value={draft.discoverySourceOther}
                        placeholder={tx("Введите источник вручную", "Quelle manuell eingeben")}
                        onChange={(event) => patch("discoverySourceOther", event.target.value)}
                      />
                    </Field>
                  ) : null}
                </div>
                ) : null}
                <Field
                  label={tx("Имя", "Vorname")}
                  note={clientVisibleNote}
                  required
                  error={visibleMasterError("firstName")}
                  errorId={`${MASTER_FIELD_IDS.firstName}-error`}
                  htmlFor={MASTER_FIELD_IDS.firstName}
                >
                  <Input
                    id={MASTER_FIELD_IDS.firstName}
                    name="first_name"
                    autoComplete="given-name"
                    required
                    aria-invalid={Boolean(visibleMasterError("firstName"))}
                    aria-describedby={visibleMasterError("firstName") ? `${MASTER_FIELD_IDS.firstName}-error` : undefined}
                    className={inputClass}
                    value={draft.firstName}
                    onBlur={() => touchMasterField("firstName")}
                    onChange={(event) => patch("firstName", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Фамилия", "Nachname")}
                  note={clientVisibleNote}
                  required
                  error={visibleMasterError("lastName")}
                  errorId={`${MASTER_FIELD_IDS.lastName}-error`}
                  htmlFor={MASTER_FIELD_IDS.lastName}
                >
                  <Input
                    id={MASTER_FIELD_IDS.lastName}
                    name="last_name"
                    autoComplete="family-name"
                    required
                    aria-invalid={Boolean(visibleMasterError("lastName"))}
                    aria-describedby={visibleMasterError("lastName") ? `${MASTER_FIELD_IDS.lastName}-error` : undefined}
                    className={inputClass}
                    value={draft.lastName}
                    onBlur={() => touchMasterField("lastName")}
                    onChange={(event) => patch("lastName", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Отчество / второе имя", "Zweiter Vorname")}
                  note={clientVisibleNote}
                  portalField="middle_name"
                  error={visibleMasterError("middleName")}
                  errorId={`${MASTER_FIELD_IDS.middleName}-error`}
                  htmlFor={STEP1_CONTROL_IDS.middleName}
                >
                  <Input
                    id={STEP1_CONTROL_IDS.middleName}
                    className={inputClass}
                    name="middle_name"
                    autoComplete="additional-name"
                    aria-invalid={Boolean(visibleMasterError("middleName"))}
                    aria-describedby={visibleMasterError("middleName") ? `${MASTER_FIELD_IDS.middleName}-error` : undefined}
                    value={draft.middleName}
                    onBlur={() => touchMasterField("middleName")}
                    onChange={(event) => patch("middleName", event.target.value)}
                  />
                </Field>
                <Field label={tx("Дополнение к имени", "Namenszusatz")} htmlFor={STEP1_CONTROL_IDS.suffix}>
                  <Input
                    id={STEP1_CONTROL_IDS.suffix}
                    className={inputClass}
                    name="name_suffix"
                    value={draft.suffix}
                    onChange={(event) => patch("suffix", event.target.value)}
                  />
                </Field>
                <SanctionsLiveCheckNotice
                  className="mt-1 md:col-span-2"
                  input={liveCheckInput({
                    firstName: draft.firstName,
                    lastName: draft.lastName,
                    middleName: draft.middleName,
                    birthDate: draft.birthDate,
                    citizenships: draft.citizenships,
                    leadId,
                  })}
                  saved={!autosaveIsDirty}
                />

                <Field
                  label={tx("Дата рождения", "Geburtsdatum")}
                  required
                  error={birthDateError}
                  errorId={`${MASTER_FIELD_IDS.birthDate}-error`}
                  htmlFor={MASTER_FIELD_IDS.birthDate}
                >
                  <Input
                    id={MASTER_FIELD_IDS.birthDate}
                    name="birth_date"
                    autoComplete="bday"
                    type="date"
                    min={EARLIEST_BIRTH_DATE}
                    max={appDateKey()}
                    onPickerValidation={setBirthDateEntryError}
                    required
                    aria-invalid={Boolean(birthDateError)}
                    aria-describedby={birthDateError ? `${MASTER_FIELD_IDS.birthDate}-error` : undefined}
                    className={inputClass}
                    value={draft.birthDate}
                    onBlur={() => touchMasterField("birthDate")}
                    onChange={(event) => patch("birthDate", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Пол согласно документам", "Geschlecht laut Ausweisdokument")}
                  required
                  error={visibleMasterError("legalSex")}
                  errorId={`${MASTER_FIELD_IDS.legalSex}-error`}
                  htmlFor={MASTER_FIELD_IDS.legalSex}
                >
                  <NativeComboboxSelect
                    id={MASTER_FIELD_IDS.legalSex}
                    name="legal_sex"
                    value={draft.legalSex}
                    required
                    aria-invalid={Boolean(visibleMasterError("legalSex"))}
                    aria-describedby={visibleMasterError("legalSex") ? `${MASTER_FIELD_IDS.legalSex}-error` : undefined}
                    onBlur={() => touchMasterField("legalSex")}
                    onChange={(event) => patch("legalSex", event.target.value)}
                    className={cn(selectClass, visibleMasterError("legalSex") && "border-destructive")}
                  >
                    {legalSexOptionElements(tx)}
                  </NativeComboboxSelect>
                </Field>
                <Field
                  label="E-Mail"
                  required={isRepeatIntake ? !draft.phone.trim() && !minorEmailOptional(draft) : !minorEmailOptional(draft)}
                  error={visibleMasterError("email")}
                  errorId={`${MASTER_FIELD_IDS.email}-error`}
                  htmlFor={MASTER_FIELD_IDS.email}
                >
                  <Input
                    id={MASTER_FIELD_IDS.email}
                    name="email"
                    autoComplete="email"
                    spellCheck={false}
                    type="email"
                    aria-required={isRepeatIntake ? !draft.phone.trim() && !minorEmailOptional(draft) : !minorEmailOptional(draft)}
                    aria-invalid={Boolean(visibleMasterError("email"))}
                    aria-describedby={[
                      visibleMasterError("email") ? `${MASTER_FIELD_IDS.email}-error` : "",
                    ].filter(Boolean).join(" ") || undefined}
                    className={inputClass}
                    placeholder={minorEmailOptional(draft) ? tx("Не нужен — вход у родителей", "Nicht nötig – Zugang über die Eltern") : undefined}
                    value={draft.email}
                    onBlur={() => touchMasterField("email")}
                    onChange={(event) => patch("email", event.target.value)}
                  />
                  {visibleMasterError("email") ? null : <EmailDomainWarning email={draft.email} lang={lang} />}
                </Field>
                <Field
                  label={tx("Телефон", "Telefon")}
                  note={clientVisibleNote}
                  required={isRepeatIntake && !draft.email.trim() && !minorEmailOptional(draft)}
                  error={visibleMasterError("phone")}
                  errorId={`${MASTER_FIELD_IDS.phone}-error`}
                  htmlFor={MASTER_FIELD_IDS.phone}
                >
                  <Input
                    id={MASTER_FIELD_IDS.phone}
                    name="phone"
                    autoComplete="tel"
                    type="tel"
                    aria-required={isRepeatIntake && !draft.email.trim() && !minorEmailOptional(draft)}
                    aria-invalid={Boolean(visibleMasterError("phone"))}
                    aria-describedby={visibleMasterError("phone") ? `${MASTER_FIELD_IDS.phone}-error` : undefined}
                    className={inputClass}
                    value={draft.phone}
                    onBlur={() => touchMasterField("phone")}
                    onChange={(event) => patch("phone", event.target.value)}
                  />
                </Field>
                <Field label="WhatsApp" htmlFor={STEP1_CONTROL_IDS.whatsapp}>
                  <Input
                    id={STEP1_CONTROL_IDS.whatsapp}
                    className={inputClass}
                    name="whatsapp_number"
                    autoComplete="tel"
                    type="tel"
                    value={draft.whatsappNumber}
                    onChange={(event) => patch("whatsappNumber", event.target.value)}
                  />
                </Field>
                <Field label={tx("Предпочитаемый язык", "Bevorzugte Sprache")} portalField="primary_language" htmlFor={STEP1_CONTROL_IDS.language}>
                  <NativeComboboxSelect id={STEP1_CONTROL_IDS.language} name="primary_language" value={draft.language} className={selectClass} onChange={(event) => patch("language", event.target.value)}>
                    <option value="">{tx("Выберите", "Auswählen")}</option>
                    {/* Only languages with a name in the UI language; a stored code without one stays visible. */}
                    {/* The languages GMED serves (owner 2026-10-29); a stored other language stays visible. */}
                    {draft.language && !preferredLanguageOptions(LANGUAGE_OPTIONS, draft.language).some((item) => item.value === draft.language) ? <option value={draft.language}>{draft.language}</option> : null}
                    {preferredLanguageOptions(LANGUAGE_OPTIONS, draft.language).map((item) => <option key={item.value} value={item.value} data-search-text={`${item.value} ${languageLabel(item.value, "ru")} ${languageLabel(item.value, "de")} ${englishLanguageName(item.value)}`}>{languageLabel(item.value, lang)}</option>)}
                  </NativeComboboxSelect>
                </Field>
                <Field
                  className="md:col-span-2"
                  label={tx("Доп. строка адреса", "Adresszusatz")}
                  note={clientVisibleNote}
                  portalField="address_supplement"
                  htmlFor="lead-wizard-address-supplement"
                >
                  <Input
                    id="lead-wizard-address-supplement"
                    name="address_supplement"
                    autoComplete="address-line2"
                    placeholder={tx("напр. название школы, клиника и отделение, c/o", "z. B. Internat, Klinik & Abteilung, c/o")}
                    className={inputClass}
                    value={draft.addressSupplement}
                    onChange={(event) => patch("addressSupplement", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Улица и дом", "Straße und Hausnummer")}
                  note={clientVisibleNote}
                  required={draft.healthcareConsent || cabinetConsents.healthcare}
                  error={visibleMasterError("street")}
                  errorId={`${MASTER_FIELD_IDS.street}-error`}
                  htmlFor={MASTER_FIELD_IDS.street}
                >
                  <Input
                    id={MASTER_FIELD_IDS.street}
                    name="street_address"
                    autoComplete="street-address"
                    required={draft.healthcareConsent || cabinetConsents.healthcare}
                    aria-invalid={Boolean(visibleMasterError("street"))}
                    aria-describedby={visibleMasterError("street") ? `${MASTER_FIELD_IDS.street}-error` : undefined}
                    className={inputClass}
                    value={draft.street}
                    onBlur={() => touchMasterField("street")}
                    onChange={(event) => patch("street", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Почтовый индекс", "Postleitzahl")}
                  note={clientVisibleNote}
                  required={draft.healthcareConsent || cabinetConsents.healthcare}
                  error={visibleMasterError("zip")}
                  errorId={`${MASTER_FIELD_IDS.zip}-error`}
                  htmlFor={MASTER_FIELD_IDS.zip}
                >
                  <Input
                    id={MASTER_FIELD_IDS.zip}
                    name="postal_code"
                    autoComplete="postal-code"
                    required={draft.healthcareConsent || cabinetConsents.healthcare}
                    aria-invalid={Boolean(visibleMasterError("zip"))}
                    aria-describedby={visibleMasterError("zip") ? `${MASTER_FIELD_IDS.zip}-error` : undefined}
                    className={inputClass}
                    value={draft.zip}
                    onBlur={() => touchMasterField("zip")}
                    onChange={(event) => patch("zip", event.target.value)}
                  />
                </Field>
                <Field
                  label={tx("Город", "Ort")}
                  note={clientVisibleNote}
                  required={draft.healthcareConsent || cabinetConsents.healthcare}
                  error={visibleMasterError("city")}
                  errorId={`${MASTER_FIELD_IDS.city}-error`}
                  htmlFor={MASTER_FIELD_IDS.city}
                >
                  <Input
                    id={MASTER_FIELD_IDS.city}
                    name="city"
                    autoComplete="address-level2"
                    required={draft.healthcareConsent || cabinetConsents.healthcare}
                    aria-invalid={Boolean(visibleMasterError("city"))}
                    aria-describedby={visibleMasterError("city") ? `${MASTER_FIELD_IDS.city}-error` : undefined}
                    className={inputClass}
                    value={draft.city}
                    onBlur={() => touchMasterField("city")}
                    onChange={(event) => patch("city", event.target.value)}
                  />
                </Field>
                <Field label={tx("Регион / область", "Region / Bundesland")} htmlFor={STEP1_CONTROL_IDS.region}>
                  <Input
                    id={STEP1_CONTROL_IDS.region}
                    className={inputClass}
                    name="address_region"
                    autoComplete="address-level1"
                    value={draft.state}
                    onChange={(event) => patch("state", event.target.value)}
                  />
                </Field>
                <Field htmlFor={ADDRESS_COUNTRY_FIELD_ID} label={tx("Страна проживания", "Wohnsitzland")} portalField="country">
                  <CountrySelect
                    id={ADDRESS_COUNTRY_FIELD_ID}
                    value={draft.country}
                    lang={lang}
                    className={selectClass}
                    aria-label={tx("Страна проживания", "Wohnsitzland")}
                    onChange={(value) => handleAmlCountryChange({ country: value })}
                  />
                </Field>
                <Field label={tx(CITIZENSHIP_FIELD_LABELS.ru, CITIZENSHIP_FIELD_LABELS.de)} portalField="citizenships" htmlFor={STEP1_CONTROL_IDS.citizenships} keepMarkerInline>
                  <CitizenshipMultiSelect
                    id={STEP1_CONTROL_IDS.citizenships}
                    value={draft.citizenships}
                    className={selectClass}
                    onChange={(next) => handleAmlCountryChange({ citizenships: next })}
                  />
                </Field>
              </div>
              {/* The enhanced AML check lives in «Документы» only (owner 2026-10-29: it was shown twice). */}
              </Section>
              {isMinor(draft.birthDate, new Date()) ? (
                <Section
                  icon={UsersRound}
                  title={tx("Родитель или законный представитель", "Elternteil oder gesetzlicher Vertreter")}
                  accessory={(
                    <div className="flex items-center gap-1.5">
                      <Button type="button" size="sm" variant="default" onClick={() => openNewTrustedContact(true)}>
                        <Plus aria-hidden="true" className="size-3.5" />
                        {tx("Добавить", "Hinzufügen")}
                      </Button>
                    </div>
                  )}
                >
                  <div
                    id={MASTER_FIELD_IDS.guardian}
                    tabIndex={-1}
                    className={cn(
                      "space-y-3 rounded-lg focus:outline-none",
                      visibleMasterError("guardian") && "ring-1 ring-destructive/50",
                    )}
                  >

                    {visibleMasterError("guardian") ? (
                      <p role="alert" className="text-xs font-medium text-destructive">
                        {visibleMasterError("guardian")}
                      </p>
                    ) : null}
                    {leadId && portalRepresentation ? (
                      <LeadCustodySelect
                        leadId={leadId}
                        representation={portalRepresentation}
                        disabled={isBusy}
                        tx={tx}
                        errorText={(nextError) => errorText(nextError, tx)}
                        // The server must know the date of birth of a minor before it takes the custody.
                        beforeSave={step1Portal.intake?.minor ? undefined : () => save(step, false)}
                        onSaved={step1Portal.applyRepresentation}
                      />
                    ) : !leadId && isRepeatIntake ? (
                      // A repeat request takes the custody over from the
                      // patient file when it is created (owner decision
                      // 2026-11-13 #4, QA final-B F-B3): no empty choice here.
                      <div className="max-w-md space-y-1.5" data-testid="lead-repeat-custody">
                        <span data-wizard-field-label className="block font-mono text-xs font-medium text-muted-foreground">{tx("Кто представляет ребёнка", "Wer vertritt das Kind")}</span>
                        <p className="text-sm text-muted-foreground">
                          {tx("Как в прежнем обращении: берётся из карточки пациента", "Wie in der früheren Anfrage: aus der Patientenakte übernommen")}
                        </p>
                      </div>
                    ) : !leadId ? (
                      // Before the lead exists: sent with its creation, so a
                      // child under guardianship can name the guardian at once.
                      <label className="block max-w-md space-y-1.5" data-testid="lead-new-custody">
                        <span data-wizard-field-label className="block font-mono text-xs font-medium text-muted-foreground">{tx("Кто представляет ребёнка", "Wer vertritt das Kind")}</span>
                        <NativeComboboxSelect
                          value={newLeadCustody}
                          className={selectClass}
                          disabled={isBusy}
                          aria-label={tx("Кто представляет ребёнка", "Wer vertritt das Kind")}
                          onChange={(event) => setNewLeadCustody(LEAD_CUSTODY_VALUES.find((item) => item === event.target.value) ?? "")}
                        >
                          <option value="">{tx("Выберите", "Bitte wählen")}</option>
                          {LEAD_CUSTODY_VALUES.map((item) => (
                            <option key={item} value={item}>{custodyLabel(item, tx)}</option>
                          ))}
                        </NativeComboboxSelect>
                      </label>
                    ) : (
                      <div className="flex items-center gap-2 text-xs text-muted-foreground" role="status" data-testid="lead-custody-loading">
                        <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                        <span>{tx("Загружается статус опеки и представителей…", "Sorgerecht und Vertreter werden geladen…")}</span>
                      </div>
                    )}
                    {draft.trustedContacts.filter((contact) => isParentOrGuardianRelation(contact.relation)).length === 0 ? (
                      <EmptyCell>{tx("Представитель не указан", "Kein Vertreter angegeben")}</EmptyCell>
                    ) : (
                      <ul className={cn("divide-y divide-border/70 rounded-lg", tokens.surface.card)}>
                        {draft.trustedContacts
                          .filter((contact) => isParentOrGuardianRelation(contact.relation))
                          .map((contact) => (
                            <li key={contact.id} className="flex items-center gap-1 px-3 py-1.5">
                              <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                                  <span className="break-words text-sm font-medium text-foreground">{contact.name}</span>
                                  <TrustedContactRole relation={contact.relation} tx={tx} />
                                  {(() => {
                                    const chip = parentBillingRoleChip(parentBillingRoleOfContact(contact.id), tx);
                                    return chip ? (
                                      <StatusChip tone="info" data-testid="trusted-contact-billing-role-chip">{chip}</StatusChip>
                                    ) : null;
                                  })()}
                                  {/* On file, but not one of the persons who act for the child
                                      (a second parent under sole custody, a third one): no
                                      contract, signature or GwG sheet is made for that person. */}
                                  {portalRepresentation?.representatives.some((person) => person.id === contact.id && person.slot === null) ? (
                                    <span className="text-amber-700 dark:text-amber-300" data-testid="trusted-contact-not-representing">
                                      {tx("Не представляет ребёнка", "Vertritt das Kind nicht")}
                                    </span>
                                  ) : null}
                                  {contact.email ? <StatusChip tone="neutral" className="max-w-full"><Mail aria-hidden="true" /><span className="min-w-0 break-all">{contact.email}</span></StatusChip> : null}
                                  {contact.phone ? <StatusChip tone="neutral"><Phone aria-hidden="true" /><span className="whitespace-nowrap">{contact.phone}</span></StatusChip> : null}
                                  {(() => {
                                    // The parent's citizenships on the card itself (QA round 14), not only in the dialog.
                                    const codes = normalizeCitizenships(
                                      contact.representativeDetails?.citizenships
                                        ?? portalRepresentation?.representatives.find((person) => person.id === contact.id)?.citizenships
                                        ?? pendingRepresentativeDetailsRef.current.get(contact.id)?.citizenships
                                        ?? [],
                                    );
                                    return codes.length > 0 ? (
                                      <span className="break-words text-foreground/80" data-testid="trusted-contact-citizenships">
                                        {`${tx("Гражданство", "Staatsangehörigkeit")}: ${codes.map((code) => countryLabel(code, lang)).join(", ")}`}
                                      </span>
                                    ) : null;
                                  })()}
                                </div>
                                {serverContactError?.contactId === contact.id ? (
                                  <p role="alert" className="mt-1 text-xs font-medium text-destructive" data-testid="trusted-contact-server-error">
                                    {serverContactError.message}
                                  </p>
                                ) : null}
                              </div>
                              <Button type="button" variant="ghost" size="icon-sm" onClick={() => openTrustedContact(contact, true)} aria-label={`${tx("Редактировать представителя", "Vertreter bearbeiten")}: ${contact.name}`}>
                                <Pencil aria-hidden="true" className="size-3.5" />
                              </Button>
                              <Button
                                type="button"
                                variant="ghost"
                                size="icon-sm"
                                className="shrink-0 text-destructive hover:text-destructive"
                                disabled={isBusy}
                                title={tx("Удалить представителя", "Vertreter entfernen")}
                                aria-label={`${tx("Удалить представителя", "Vertreter entfernen")}: ${contact.name}`}
                                onClick={() => setTrustedContactRemoval(contact)}
                              >
                                <Trash2 aria-hidden="true" className="size-3.5" />
                              </Button>
                            </li>
                          ))}
                      </ul>
                    )}
                  </div>
                </Section>
              ) : null}
              {leadId ? (
                <div id={IDENTITY_DOCUMENT_ID} tabIndex={-1} className="focus:outline-none">
                  <Section
                    icon={IdCard}
                    className={WIZARD_DOCUMENT_SECTION_CLASS}
                    title={draftIsMinor
                      ? tx("Документы, удостоверяющие личность (представители и ребёнок)", "Ausweisdokumente (Vertreter und Kind)")
                      : tx("Документ, удостоверяющий личность", "Ausweisdokument")}
                    accessory={(
                      <span className="inline-flex flex-wrap items-center justify-end gap-2">
                        <span className="text-[11px] text-muted-foreground">
                          {tx("PDF, JPG или PNG · до 25 МБ", "PDF, JPG oder PNG · bis 25 MB")}
                        </span>
                        <input
                          id="lead-file-identity"
                          type="file"
                          className="peer sr-only"
                          accept={LEAD_UPLOAD_ACCEPT}
                          disabled={isBusy}
                          onChange={(event) => {
                            const file = event.currentTarget.files?.[0];
                            if (file) {
                              void upload("identity", [file]);
                              event.currentTarget.value = "";
                            }
                          }}
                        />
                        <label
                          htmlFor="lead-file-identity"
                          className={cn(
                            buttonVariants({ variant: wizardDocuments.identity.length > 0 ? "outline" : "default", size: "sm" }),
                            "h-8 rounded-lg peer-focus-visible:ring-2 peer-focus-visible:ring-ring",
                            isBusy && "pointer-events-none opacity-50",
                          )}
                        >
                          {busy === "upload-identity" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Upload aria-hidden="true" className="size-3.5" />}
                          {busy === "upload-identity" ? tx("Загрузка…", "Wird hochgeladen…") : wizardDocuments.identity.length > 0 ? tx("Добавить файл", "Datei hinzufügen") : tx("Загрузить файл", "Datei hochladen")}
                        </label>
                      </span>
                    )}
                  >
                    {/* Trigger flow 2026-10-07: staff enter the document data from the scan; the lead only uploads it. */}
                    {(() => {
                      const cabinetScanIds = new Set((step1Portal.intake?.identity_documents ?? []).map((file) => file.id));
                      const hasCabinetScan = [...cabinetScanIds].some((id) => !wizardDocuments.identity.some((document) => document.id === id));
                      const patientScans = (
                        <WizardDocumentRows
                          documents={wizardDocuments.identity}
                          complianceKind="identity"
                          emptyLabel={hasCabinetScan ? "" : tx("Файл не загружен", "Keine Datei hochgeladen")}
                          lang={lang}
                          busy={busy}
                          disabled={isBusy}
                          tx={tx}
                          onOpen={(document) => void openOrDownloadDocument(document)}
                          onDownload={(document) => void downloadDocument(document)}
                          onSign={(document, kind) => void signDocument(document.id, kind)}
                          onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                          onChanged={() => { void refreshDocumentsState(); }}
                          signBlockedReason={identityConfirmBlocked}
                        />
                      );
                      return (
                        <>
                          {step1Portal.error ? (
                            <WizardLoadError
                              message={tx("Не удалось загрузить данные кабинета (документ и представители)", "Portaldaten (Ausweis und Vertretung) konnten nicht geladen werden")}
                              detail={errorText(step1Portal.error, tx)}
                              onRetry={() => void reloadStep1PortalState()}
                              tx={tx}
                              testId="lead-portal-intake-load-error"
                            />
                          ) : null}
                          <LeadIdentityDocumentData
                            leadId={leadId}
                            intake={step1Portal.intake}
                            fallbackValidUntil={draft.passportExpiry}
                            minor={draftIsMinor}
                            tx={tx}
                            lang={lang}
                            disabled={isBusy}
                            patientScans={patientScans}
                            patientScanIds={wizardDocuments.identity.map((document) => document.id)}
                            // Read file by file, named as the rows above; the archive is not offered.
                            patientScanFiles={sortWizardDocumentsNewestFirst(wizardDocuments.identity)
                              .filter((document) => document.is_latest_version && !wizardDocumentIsArchived(document))
                              .map((document) => ({ id: document.id, name: wizardDocumentFilename(document) }))}
                            patientBirthDate={draft.birthDate || null}
                            patientScanConfirmed={readinessChecks.get("identity_document_verified") ?? null}
                            patientHolder={{
                              lastName: draft.lastName,
                              firstName: draft.firstName,
                              birthDate: draft.birthDate,
                              legalSex: draft.legalSex,
                              citizenships: draft.citizenships,
                            }}
                            // What staff ticked in the scan's proposal goes into the
                            // wizard's own fields and is stored with the lead as usual.
                            onApplyPatientHolder={(next) => {
                              if (next.lastName) patch("lastName", next.lastName);
                              if (next.firstName) patch("firstName", next.firstName);
                              if (next.birthDate) patch("birthDate", next.birthDate);
                              if (next.legalSex) patch("legalSex", next.legalSex);
                              if (next.citizenship && !draft.citizenships.includes(next.citizenship)) {
                                handleAmlCountryChange({ citizenships: [...draft.citizenships, next.citizenship] });
                              }
                            }}
                            // A representative's ticked name and birth date go into the
                            // contact (stored with the lead's autosave, as the contact
                            // dialog would); a citizenship is added to the person's data
                            // at once (owner 2026-11-10: the scan fills, not only compares).
                            onApplyRepresentativeHolder={(person, next) => {
                              if (next.lastName || next.firstName || next.birthDate) {
                                const first = next.firstName ?? person.first_name ?? "";
                                const last = next.lastName ?? person.last_name ?? "";
                                setDraft((current) => current ? {
                                  ...current,
                                  trustedContacts: current.trustedContacts.map((contact) => contact.id === person.id
                                    ? {
                                      ...contact,
                                      name: [first.trim(), last.trim()].filter(Boolean).join(" ") || contact.name,
                                      birthDate: next.birthDate ?? contact.birthDate,
                                    }
                                    : contact),
                                } : current);
                              }
                              const loaded: RepresentativeScanDetails = {
                                first_name: person.first_name ?? "",
                                last_name: person.last_name ?? "",
                                citizenships: [...person.citizenships],
                              };
                              const values: RepresentativeScanDetails = {
                                first_name: next.firstName ?? loaded.first_name,
                                last_name: next.lastName ?? loaded.last_name,
                                citizenships: next.citizenship && !person.citizenships.includes(next.citizenship)
                                  ? [...person.citizenships, next.citizenship]
                                  : loaded.citizenships,
                              };
                              if (leadId && JSON.stringify(values) !== JSON.stringify(loaded)) {
                                void updateLeadRepresentativeFromScan(leadId, person.id, values, loaded).then(
                                  (representation) => {
                                    applyStep1Representation(representation);
                                    void risk.controller.reload();
                                  },
                                  (cause) => setError(errorText(cause, tx)),
                                );
                              }
                            }}
                            representativeFiles={representativeFileRows}
                            onSaved={() => {
                              void reloadStep1PortalState();
                              void risk.controller.reload();
                            }}
                            onUploaded={afterRepresentativeUpload}
                          />
                        </>
                      );
                    })()}
                  </Section>
                </div>
              ) : null}
              {/* Inside the portal state too: the lead fills the insurance in the cabinet, its
                  fields carry the «от пациента» marker like the personal ones (QA 2026-10-11, N-03). */}
              <Section icon={ShieldHalf} title={tx("Страхование", "Versicherung")}>
              <div className="wizard-form-grid grid gap-x-3 gap-y-2 md:grid-cols-2">
                <Field label={tx("Есть ли медицинская страховка", "Krankenversicherung vorhanden")} portalField="has_insurance" htmlFor={STEP1_CONTROL_IDS.hasInsurance}>
                  <NativeComboboxSelect
                    id={STEP1_CONTROL_IDS.hasInsurance}
                    name="has_insurance"
                    value={draft.hasInsurance}
                    className={selectClass}
                    onChange={(event) => {
                      const value = event.target.value as Draft["hasInsurance"];
                      clearServerValidation();
                      setDraft((current) => current ? {
                        ...current,
                        hasInsurance: value,
                        ...(value === "no" ? {
                          insuranceType: "self_pay",
                          insuranceProvider: "",
                          insuranceNumber: "",
                          insuranceCoversGermany: "",
                        } : {}),
                      } : current);
                    }}
                  >
                    <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                    <option value="yes">{tx("Да", "Ja")}</option>
                    <option value="no">{tx("Нет, самооплата", "Nein, Selbstzahler")}</option>
                  </NativeComboboxSelect>
                </Field>
                {draft.hasInsurance !== "no" ? (
                  <>
                    <Field
                      label={tx("Тип страхования", "Versicherungsart")}
                      portalField="insurance_type"
                      required={draft.hasInsurance === "yes"}
                      error={visibleMasterError("insuranceType")}
                      errorId={`${MASTER_FIELD_IDS.insuranceType}-error`}
                      htmlFor={MASTER_FIELD_IDS.insuranceType}
                    >
                      <NativeComboboxSelect
                        id={MASTER_FIELD_IDS.insuranceType}
                        name="insurance_type"
                        value={draft.insuranceType}
                        required={draft.hasInsurance === "yes"}
                        aria-invalid={Boolean(visibleMasterError("insuranceType"))}
                        aria-describedby={visibleMasterError("insuranceType") ? `${MASTER_FIELD_IDS.insuranceType}-error` : undefined}
                        className={cn(selectClass, visibleMasterError("insuranceType") && "border-destructive")}
                        onBlur={() => touchMasterField("insuranceType")}
                        onChange={(event) => patch("insuranceType", event.target.value)}
                      >
                        <option value="">{tx("Выберите", "Auswählen")}</option>
                        <option value="private">{tx("Частное", "Privat")}</option>
                        <option value="public">{tx("Государственное", "Gesetzlich")}</option>
                        <option value="foreign">{tx("Иностранное", "Ausland")}</option>
                        <option value="self_pay">{tx("Самооплата", "Selbstzahler")}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field
                      label={tx("Страховая компания", "Versicherer")}
                      note={clientVisibleNote}
                      portalField="insurance_provider"
                      required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                      error={visibleMasterError("insuranceProvider")}
                      errorId={`${MASTER_FIELD_IDS.insuranceProvider}-error`}
                      htmlFor={MASTER_FIELD_IDS.insuranceProvider}
                    >
                      <Input
                        id={MASTER_FIELD_IDS.insuranceProvider}
                        name="insurance_provider"
                        required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                        aria-invalid={Boolean(visibleMasterError("insuranceProvider"))}
                        aria-describedby={visibleMasterError("insuranceProvider") ? `${MASTER_FIELD_IDS.insuranceProvider}-error` : undefined}
                        className={inputClass}
                        value={draft.insuranceProvider}
                        onBlur={() => touchMasterField("insuranceProvider")}
                        onChange={(event) => patch("insuranceProvider", event.target.value)}
                      />
                    </Field>
                    <Field
                      label={tx("Номер полиса", "Versicherungsnummer")}
                      note={clientVisibleNote}
                      portalField="insurance_number"
                      required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                      error={visibleMasterError("insuranceNumber")}
                      errorId={`${MASTER_FIELD_IDS.insuranceNumber}-error`}
                      htmlFor={MASTER_FIELD_IDS.insuranceNumber}
                    >
                      <Input
                        id={MASTER_FIELD_IDS.insuranceNumber}
                        name="insurance_number"
                        autoComplete="off"
                        required={draft.hasInsurance === "yes" && draft.insuranceType !== "self_pay"}
                        aria-invalid={Boolean(visibleMasterError("insuranceNumber"))}
                        aria-describedby={visibleMasterError("insuranceNumber") ? `${MASTER_FIELD_IDS.insuranceNumber}-error` : undefined}
                        className={inputClass}
                        value={draft.insuranceNumber}
                        onBlur={() => touchMasterField("insuranceNumber")}
                        onChange={(event) => patch("insuranceNumber", event.target.value)}
                      />
                    </Field>
                    <Field label={tx("Покрывает лечение в Германии", "Deckung in Deutschland")} portalField="insurance_covers_germany" htmlFor={STEP1_CONTROL_IDS.insuranceCoversGermany}>
                      <NativeComboboxSelect
                        id={STEP1_CONTROL_IDS.insuranceCoversGermany}
                        name="insurance_covers_germany"
                        value={draft.insuranceCoversGermany}
                        className={selectClass}
                        onChange={(event) => patch("insuranceCoversGermany", event.target.value)}
                      >
                        <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                        <option value="yes">{tx("Да", "Ja")}</option>
                        <option value="no">{tx("Нет", "Nein")}</option>
                        <option value="not_sure">{tx("Не уверен", "Nicht sicher")}</option>
                      </NativeComboboxSelect>
                    </Field>
                  </>
                ) : null}
              </div>
              </Section>
              </Step1PortalProvider>
            </section>
          ) : null}

          {draft && lead && step === "request" ? (
            <section className="min-w-0 space-y-2.5">
              {clinicalLoadFailed ? (
                <Banner tone="error" data-testid="lead-wizard-clinical-load-failed">
                  {tx(
                    "Медицинская карта пациента не загрузилась: изменения в ней сейчас не сохраняются. Нажмите «Обновить» вверху окна.",
                    "Die Patientenakte wurde nicht geladen: Änderungen daran werden gerade nicht gespeichert. Klicken Sie oben auf „Aktualisieren“.",
                  )}
                </Banner>
              ) : null}
              <Section icon={MessageSquareText} title={tx("Обращение и специализация", "Anliegen & Fachrichtung")}>
                <div className="wizard-form-grid grid gap-x-3 gap-y-2 md:grid-cols-2">
                  <Field
                    label={tx("Специализации", "Fachrichtungen")}
                    required
                    error={orderFieldError("specialties")}
                    errorId={`${SERVICE_SPECIALTIES_ID}-error`}
                  >
                    <NativeComboboxSelect
                      id={SERVICE_SPECIALTIES_ID}
                      aria-label={tx("Добавить специализацию", "Fachrichtung hinzufügen")}
                      aria-invalid={Boolean(orderFieldError("specialties"))}
                      aria-describedby={orderFieldError("specialties") ? `${SERVICE_SPECIALTIES_ID}-error` : undefined}
                      name="specialty"
                      value=""
                      selectedValues={selectedSpecializationItems.map((item) => item.id)}
                      showValueIndicator={false}
                      hidePlaceholderOption
                      selectedLabel={
                        draft.specialties.length > 0
                          ? `${tx("Выбрано", "Ausgewählt")}: ${draft.specialties.map((value) => specialtyLabel(value)).join(", ")}`
                          : undefined
                      }
                      title={draft.specialties.map((value) => specialtyLabel(value)).join(", ") || undefined}
                      onChange={(event) => {
                        const selected = specialties.find((item) => item.id === event.target.value);
                        if (!selected) return;
                        const value = specializationValue(selected);
                        if (draft.specialties.includes(value)) removeSpecializationSelection(value);
                        else patch("specialties", [...draft.specialties, value]);
                      }}
                      className={cn(selectClass, orderFieldError("specialties") && "border-destructive")}
                    >
                      <option value="">{tx("Добавить специализацию", "Fachrichtung hinzufügen")}</option>
                      {specialties.map((item) => (
                        <option key={item.id} value={item.id}>
                          {lang === "de" ? item.name_de || item.name_en : item.name_ru || item.name_de || item.name_en}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    {draft.specialties.length > 0 ? (
                      <div className="mt-2 flex flex-wrap gap-1.5" data-testid="lead-wizard-selected-specialties">
                        {draft.specialties.map((value) => (
                          <span
                            key={value}
                            className="inline-flex items-center gap-1 rounded-full border border-border/70 bg-muted/50 px-2.5 py-0.5 text-xs font-medium text-foreground"
                          >
                            <span>{specialtyLabel(value)}</span>
                            <button
                              type="button"
                              className="rounded-full p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                              aria-label={`${tx("Удалить специализацию", "Fachrichtung entfernen")}: ${specialtyLabel(value)}`}
                              onClick={() => removeSpecializationSelection(value)}
                            >
                              <X aria-hidden="true" className="size-3" />
                            </button>
                          </span>
                        ))}
                      </div>
                    ) : null}
                  </Field>
                  <Field label={tx("Направивший врач", "Zuweisender Arzt")}>
                    <Input className={inputClass} value={draft.referrer} onChange={(event) => patch("referrer", event.target.value)} />
                  </Field>
                </div>
                <PreviousRequestsPanel
                  requests={previousRequests.requests}
                  currentConcern={draft.concern}
                  tx={tx}
                  specialtyLabel={specialtyLabel}
                  onUse={(concern) => patch("concern", concern)}
                />
                {/* Trigger flow 13.2: what the lead wrote in the cabinet; uploads live once below in Medical Documents. */}
                <LeadPatientConcern
                  reason={step1Portal.intake?.request_reason}
                  documents={[]}
                  currentConcern={draft.concern}
                  onTransfer={(text) => patch("concern", text)}
                  onOpen={(document) => void openOrDownloadDocument(document)}
                  onDownload={(document) => void downloadDocument(document)}
                  tx={tx}
                  disabled={isBusy}
                />
                <Field label={tx("Причина обращения", "Anliegen")}>
                  <textarea
                    id={SERVICE_CONCERN_ID}
                    className={cn(textareaClass, "min-h-20 resize-y bg-card")}
                    value={draft.concern}
                    onChange={(event) => patch("concern", event.target.value)}
                  />
                </Field>
              </Section>
              {medicalLookupsLoading || commercialLookupsLoading ? (
                <div
                  role="status"
                  className={cn("flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-muted-foreground", tokens.surface.mutedCard)}
                >
                  <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                  {tx("Загружаются справочники врачей, клиник и специализаций…", "Kataloge für Ärzte, Kliniken und Fachrichtungen werden geladen…")}
                </div>
              ) : null}
              <Suspense
                fallback={(
                  <div role="status" className="flex items-center gap-2 py-8 text-sm text-muted-foreground">
                    <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                    {tx("Загрузка медицинской формы…", "Medizinisches Formular wird geladen…")}
                  </div>
                )}
              >
                {clinicalAccessDenied ? <Banner tone="warning">{tx("У вашей роли нет доступа к медицинской карте. Медицинскую часть заполняет уполномоченный сотрудник; остальные этапы обращения доступны.", "Ihre Rolle hat keinen Zugriff auf die Patientenakte. Den medizinischen Teil bearbeitet eine berechtigte Person; die übrigen Schritte bleiben verfügbar.")}</Banner> : waitingForPatientData ? <PatientDataPendingNotice
                  onOpenStep1={() => setStep("client")}
                  tx={tx}
                  missing={patientDataPendingFields(draft)}
                  patientCanFill={step1Portal.mode === "patient"}
                  disabled={isBusy}
                  legalSex={draft.legalSex}
                  onLegalSexChange={(value) => {
                    touchMasterField("legalSex");
                    patch("legalSex", value);
                    void save(step, false, { ...draft, legalSex: value });
                  }}
                  birthDate={draft.birthDate}
                  onBirthDateChange={(value) => {
                    patch("birthDate", value);
                    void save(step, false, { ...draft, birthDate: value });
                  }}
                  onBirthDateBlur={() => touchMasterField("birthDate")}
                  onBirthDatePickerValidation={setBirthDateEntryError}
                  birthDateError={birthDateError}
                  birthDateMin={EARLIEST_BIRTH_DATE}
                  birthDateMax={appDateKey()}
                /> : <LeadMedicalIntakeForm
                  lead={lead}
                  tx={tx}
                  lang={lang}
                  anamneseId={MEDICAL_ANAMNESE_ID}
                  narrative={draft.narrative}
                  diagnoses={draft.diagnoses}
                  medications={draft.medications}
                  allergies={draft.allergies}
                  caves={draft.caves}
                  providers={clinicalProviders}
                  allDoctors={allDoctors}
                  specializations={specialties}
                  onNarrativeChange={(value) => saveClinicalDraftChange("narrative", {
                    ...draft,
                    narrative: value,
                    anamnese: value.anamnese_aktuelle ?? "",
                  })}
                  onDiagnosesChange={(value) => saveClinicalDraftChange("diagnoses", { ...draft, diagnoses: value })}
                  onMedicationsChange={(value) => saveClinicalDraftChange("medications", { ...draft, medications: value })}
                  onAllergiesChange={(value) => saveClinicalDraftChange("allergies", { ...draft, allergies: value })}
                  onCavesChange={(value) => saveClinicalDraftChange("caves", { ...draft, caves: value })}
                />}
              </Suspense>
              <LeadAttachmentImportNotice
                refused={refusedAttachments}
                tx={tx}
                canDownload={Boolean(leadId) && lead?.medical_fields_hidden !== true}
                onDownload={(file) => {
                  if (!leadId) return;
                  void downloadLeadAttachment(leadId, file.id)
                    .then((blob) => saveBlobAs(blob, file.file_name))
                    .catch(showWizardError);
                }}
              />
              {leadId && !clinicalAccessDenied ? (
                <Section
                  icon={FolderHeart}
                  className={WIZARD_DOCUMENT_SECTION_CLASS}
                  title={tx("Медицинские документы", "Medizinische Unterlagen")}
                  accessory={hasMedicalRecords ? (
                    <span className="inline-flex flex-wrap items-center justify-end gap-2">
                      <span className="text-[11px] text-muted-foreground">
                        {tx("PDF, JPG или PNG · до 25 МБ · можно выбрать несколько файлов", "PDF, JPG oder PNG · bis 25 MB · mehrere Dateien möglich")}
                      </span>
                      <input
                        id="lead-file-medical"
                        type="file"
                        multiple
                        className="peer sr-only"
                        accept={LEAD_UPLOAD_ACCEPT}
                        disabled={isBusy}
                        onChange={(event) => {
                          const files = Array.from(event.currentTarget.files ?? []);
                          event.currentTarget.value = "";
                          void upload("medical", files);
                        }}
                      />
                      <label
                        htmlFor="lead-file-medical"
                        className={cn(
                          buttonVariants({ variant: medicalDocuments.length === 0 ? "default" : "outline", size: "sm" }),
                          "h-8 rounded-lg peer-focus-visible:ring-2 peer-focus-visible:ring-ring",
                          isBusy && "pointer-events-none opacity-50",
                        )}
                      >
                        {busy === "upload-medical" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Upload aria-hidden="true" className="size-3.5" />}
                        {busy === "upload-medical" ? tx("Загрузка…", "Wird hochgeladen…") : tx("Загрузить файлы", "Dateien hochladen")}
                      </label>
                    </span>
                  ) : undefined}
                >
                  <label className="flex items-center gap-2 text-sm text-foreground">
                    <input
                      type="checkbox"
                      name="has_medical_records"
                      className="size-4 rounded border-border accent-orange-500"
                      checked={hasMedicalRecords}
                      // Uploaded files are the answer; it can change once they are removed.
                      disabled={isBusy || medicalDocuments.length > 0}
                      onChange={(event) => void setHasMedicalRecords(event.target.checked)}
                    />
                    {tx("У клиента есть медицинские документы", "Der Kunde hat medizinische Unterlagen")}
                  </label>
                  {hasMedicalRecords ? (
                    <WizardDocumentRows
                      documents={medicalDocuments}
                      selectable
                      emptyLabel={tx("Файлы не загружены", "Keine Dateien hochgeladen")}
                      lang={lang}
                      busy={busy}
                      disabled={isBusy}
                      tx={tx}
                      onOpen={(document) => void openOrDownloadDocument(document)}
                      onDownload={(document) => void downloadDocument(document)}
                      onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                      onChanged={() => { void refreshDocumentsState(); }}
                    />
                  ) : null}
                  {nonMedicalPatientUploads.length > 0 ? (
                    <div className="space-y-2 border-t border-border/50 pt-3">
                      <p className="text-xs font-medium text-muted-foreground">
                        {portalUploadsTitle(step1Portal.intake?.uploads ?? [], nonMedicalPatientUploads.map((item) => item.id), tx)}
                      </p>
                      <WizardDocumentRows
                        documents={nonMedicalPatientUploads}
                        emptyLabel=""
                        lang={lang}
                        busy={busy}
                        disabled={isBusy}
                        tx={tx}
                        onOpen={(document) => void openOrDownloadDocument(document)}
                        onDownload={(document) => void downloadDocument(document)}
                        onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                        onChanged={() => { void refreshDocumentsState(); }}
                      />
                    </div>
                  ) : null}
                </Section>
              ) : nonMedicalPatientUploads.length > 0 ? (
                <Section icon={FolderHeart} className={WIZARD_DOCUMENT_SECTION_CLASS} title={portalUploadsTitle(step1Portal.intake?.uploads ?? [], nonMedicalPatientUploads.map((item) => item.id), tx)}>
                  <WizardDocumentRows
                    documents={nonMedicalPatientUploads}
                    emptyLabel=""
                    lang={lang}
                    busy={busy}
                    disabled={isBusy}
                    tx={tx}
                    onOpen={(document) => void openOrDownloadDocument(document)}
                    onDownload={(document) => void downloadDocument(document)}
                    onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                    onChanged={() => { void refreshDocumentsState(); }}
                  />
                </Section>
              ) : null}
              <Section
                icon={ConciergeBell}
                title={serviceWording.services}
                accessory={(
                  <div className="flex items-center gap-2">
                    {/* The client's own questionnaire of services (programme start, wishes): its step of the client's form. */}
                    <ClientFormEditButton section="services" />
                    <CountBadge>{draft.serviceNeeds.length}</CountBadge>
                  </div>
                )}
              >
                {(draft.programDateFrom || draft.programDateTo) ? (
                  <div
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/35 px-3 py-2 text-xs"
                    data-testid="lead-wizard-wished-period-hint"
                  >
                    <span className="inline-flex items-center gap-2 text-foreground">
                      <CalendarDays aria-hidden="true" className="size-3.5 text-muted-foreground" />
                      <span>
                        <span className="text-muted-foreground">{serviceWording.period}:</span>{" "}
                        <span className="font-mono font-medium">
                          {draft.programDateFrom ? germanDateLabel(draft.programDateFrom) : "—"}
                          {draft.programDateTo ? ` — ${germanDateLabel(draft.programDateTo)}` : ""}
                        </span>
                      </span>
                    </span>
                    <button
                      type="button"
                      className="text-xs font-medium text-[var(--brand)] underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      onClick={() => openValidationIssue({
                        key: "program-date-from",
                        step: "order_docs",
                        subtab: "services",
                        message: "",
                        fieldId: ORDER_DATE_FROM_ID,
                      })}
                    >
                      {tx("Подтвердить период в заказе →", "Zeitraum im Auftrag bestätigen →")}
                    </button>
                  </div>
                ) : null}
                <div className="wizard-service-grid">
                  {Array.from(new Set([
                    ...LEAD_WIZARD_SERVICE_OPTIONS,
                    ...initialServiceOptionsRef.current,
                    ...draft.serviceNeeds,
                  ])).map((value, index) => {
                    const checked = draft.serviceNeeds.includes(value);
                    const known = (serviceWording.options as Record<string, string>)[value];
                    const label = known ?? knownLeadProgramServiceLabel(value, t) ?? serviceNeedLabel(value, tx);
                    const description = (serviceWording.descriptions as Record<string, string>)[value];
                    const fieldKey = `${index}-${value.replace(/[^a-z0-9_-]/gi, "-")}`;
                    const checkboxId = `lead-service-${fieldKey}`;
                    const commentId = `lead-service-comment-${fieldKey}`;
                    const commentLabel = tx("Комментарий к услуге", "Kommentar zur Leistung");
                    return (
                      <div
                        key={value}
                        className={cn(
                          "overflow-hidden rounded-lg border bg-card",
                          checked ? "border-primary/40" : "border-border/50",
                        )}
                      >
                        <div className="flex items-start gap-1 pr-1">
                          <label
                            htmlFor={checkboxId}
                            className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-center gap-2 px-2.5 py-1.5"
                          >
                            <input
                              id={checkboxId}
                              type="checkbox"
                              className={checkboxClass}
                              checked={checked}
                              onChange={(event) => toggleServiceNeed(value, event.target.checked)}
                            />
                            <span className="min-w-0 break-words text-sm text-foreground">{label}</span>
                          </label>
                          {/* The same «Подробнее» text the client reads in the cabinet (TASK-CD80). */}
                          {description ? (
                            <ServiceInfo title={label} text={description} more={serviceWording.more} close={serviceWording.close} />
                          ) : null}
                        </div>
                        {checked ? (
                          <div className="space-y-1 border-t border-border px-2.5 py-2">
                            <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                              <label
                                htmlFor={commentId}
                                className={cn(tokens.text.label, "block font-mono")}
                              >
                                {commentLabel}
                              </label>
                              {/* The cabinet shows the comments of its own services only (`lead_portal_intake/services.rs`). */}
                              {(LEAD_WIZARD_SERVICE_OPTIONS as readonly string[]).includes(normalizeLeadServiceValue(value)) ? (
                                <ClientVisibleNote tx={tx} className="ml-auto" />
                              ) : null}
                            </span>
                            <textarea
                              id={commentId}
                              aria-label={`${commentLabel}: ${label}`}
                              rows={2}
                              className={cn(textareaClass, "min-h-16 resize-y bg-card")}
                              value={draft.serviceComments[value] ?? ""}
                              onChange={(event) => patchServiceComment(value, event.target.value)}
                              placeholder={tx("Детали по этой услуге", "Details zu dieser Leistung")}
                            />
                          </div>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
                <div className="wizard-form-grid grid items-start gap-3 lg:grid-cols-2">
                  <Field label={serviceWording.notes} note={clientVisibleNote} htmlFor={SERVICE_NOTES_ID}>
                    <textarea
                      id={SERVICE_NOTES_ID}
                      rows={3}
                      className={cn(textareaClass, "min-h-20 resize-y bg-card")}
                      value={draft.serviceNotes}
                      onChange={(event) => patch("serviceNotes", event.target.value)}
                    />
                  </Field>
                  {/* Staff only (owner 2026-11-02): `leads.services_internal_note`, never sent to the cabinet or the payer link. */}
                  <ServicesInternalNoteField
                    id={SERVICES_INTERNAL_NOTE_ID}
                    value={draft.servicesInternalNote}
                    onChange={(value) => patch("servicesInternalNote", value)}
                    tx={tx}
                    labelClassName={cn(tokens.text.label, "font-mono")}
                    textareaClassName={cn(textareaClass, "min-h-20 resize-y bg-card")}
                  />
                </div>
              </Section>
              {isQuestionnaireLead ? (
                <WizardCollapsibleCard
                  testId="lead-wizard-questionnaire-travel"
                  title={tx("Данные опросника по поездке", "Reiseangaben aus dem Fragebogen")}
                  summary={[
                    lead.visit_timing ? leadVisitTimingLabel(lead.visit_timing, t) : null,
                    lead.preferred_location ? leadPreferredLocationLabel(lead.preferred_location, t) : null,
                  ].filter(Boolean).join(" · ")}
                  defaultOpen={false}
                >
                  <LeadQuestionnaireFacts
                    items={[
                      { label: tx("Нужен переводчик", "Dolmetscher benötigt"), value: yesNoValue(draft.serviceNeeds.includes("interpreter_support"), tx) },
                      { label: tx("Может приехать", "Kann anreisen"), value: yesNoValue(lead.can_travel, tx) },
                      { label: tx("Есть проездные документы", "Reisedokumente vorhanden"), value: yesNoValue(lead.has_travel_documents, tx) },
                      { label: tx("Регион нахождения", "Aufenthaltsregion"), value: lead.location ? leadLocationLabel(lead.location, t) : tx("Не указано", "Nicht angegeben") },
                      { label: tx("Детальная локация", "Detaillierter Standort"), value: lead.location_detailed ? leadLocationDetailedLabel(lead.location_detailed, t) : tx("Не указано", "Nicht angegeben") },
                      { label: tx("Предпочитаемое место лечения", "Bevorzugter Behandlungsort"), value: lead.preferred_location ? leadPreferredLocationLabel(lead.preferred_location, t) : tx("Не указано", "Nicht angegeben") },
                      { label: tx("Желаемый срок", "Gewünschter Zeitraum"), value: lead.visit_timing ? leadVisitTimingLabel(lead.visit_timing, t) : tx("Не указано", "Nicht angegeben") },
                      { label: tx("Интерес к программе", "Interesse an einem Programm"), value: yesNoValue(lead.wants_membership, tx) },
                      { label: tx("Выбранная программа", "Gewähltes Programm"), value: lead.selected_program ? leadProgramServiceLabel(lead.selected_program, t) : tx("Не указано", "Nicht angegeben") },
                    ]}
                  />
                </WizardCollapsibleCard>
              ) : null}
            </section>
          ) : null}

          {draft && step === "payer_compliance" ? (
            <section className="min-w-0 space-y-2.5">
              {leadId ? (
                <LeadPayerPapersHint
                  leadId={leadId}
                  tx={tx}
                  predate={payer.data?.status?.identification?.papers_predate_payer ?? false}
                />
              ) : null}
              {renderPayerDeclarationSection(false)}
              {leadId ? (
                <div id={RISK_ASSESSMENT_SECTION_ID} tabIndex={-1} className="focus:outline-none">
                  {risk.error ? (() => {
                    const line = (
                      <WizardLoadError
                        message={tx("Не удалось загрузить оценку риска", "Risikobewertung konnte nicht geladen werden")}
                        detail={errorText(risk.error, tx)}
                        onRetry={() => void risk.controller.reload()}
                        tx={tx}
                        testId="lead-risk-assessment-load-error"
                      />
                    );
                    return risk.assessment ? line : (
                      <Section icon={ShieldCheck} className={WIZARD_DOCUMENT_SECTION_CLASS} title={tx("Оценка риска", "Risikobewertung")}>
                        {line}
                      </Section>
                    );
                  })() : null}
                  <LeadRiskAssessmentPanel
                    assessment={risk.assessment}
                    controller={risk.controller}
                    tx={tx}
                    disabled={isBusy}
                    compactByDefault
                  />
                </div>
              ) : null}
              {/* Always here: required by the owner's rule (2026-10-07) or carried out voluntarily. */}
              <div
                id={ENHANCED_CHECK_SECTION_ID}
                tabIndex={-1}
                className="focus:outline-none"
                data-testid="lead-wizard-enhanced-check-section"
                data-required={amlRequired ? "true" : "false"}
              >
                <Section
                  icon={ScanSearch}
                  className={WIZARD_DOCUMENT_SECTION_CLASS}
                  title={(
                    <span className="flex flex-wrap items-center gap-2" data-testid="lead-wizard-enhanced-check-status">
                      <span className="text-sm font-semibold text-foreground">{enhancedCheckTitle(tx)}</span>
                      <StatusChip tone={amlSigned ? "success" : amlRequired ? "error" : "neutral"} className="whitespace-normal">
                        {amlSigned ? <Check aria-hidden="true" /> : <ShieldCheck aria-hidden="true" />}
                        {amlSigned ? tx("Выполнено", "Erledigt") : enhancedCheckRequirementLabel(amlRequired, tx)}
                      </StatusChip>
                    </span>
                  )}
                  accessory={(
                    <Button
                      type="button"
                      variant={amlRequired && !amlSigned ? "default" : "outline"}
                      size="sm"
                      className="h-8 rounded-lg"
                      disabled={isBusy}
                      onClick={openAmlSheet}
                    >
                      <ShieldCheck className="size-3.5" />
                      {wizardDocuments.enhanced_due_diligence.length > 0
                        ? tx("Создать новую версию", "Neue Version erstellen")
                        : tx("Заполнить проверку", "Prüfung ausfüllen")}
                    </Button>
                  )}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    {amlRequired && !amlSigned && amlRequiredText ? <p className="text-xs leading-5 text-rose-700 dark:text-rose-300">{amlRequiredText}</p> : null}
                    {amlHints.map((hint) => (
                      <StatusChip key={hint} tone="warning" data-testid="lead-wizard-enhanced-check-hint">
                        <CircleAlert aria-hidden="true" />
                        <span>{hint}</span>
                      </StatusChip>
                    ))}
                    {amlRequired && enhancedFundsProofOutstanding(step1Portal.intake?.enhanced_details) ? (
                      <StatusChip tone="warning" data-testid="lead-wizard-self-funds-proof-missing">
                        <CircleAlert aria-hidden="true" />
                        <span>{tx(
                          "Подтверждение источника средств пациента ещё не загружено",
                          "Der Nachweis der Herkunft der Mittel des Patienten fehlt noch",
                        )}</span>
                      </StatusChip>
                    ) : null}
                  </div>
                  <WizardDocumentRows
                    documents={wizardDocuments.enhanced_due_diligence}
                    complianceKind="enhanced_due_diligence"
                    emptyLabel=""
                    lang={lang}
                    busy={busy}
                    disabled={isBusy}
                    tx={tx}
                    onOpen={(document) => void openOrDownloadDocument(document)}
                    onDownload={(document) => void downloadDocument(document)}
                    onSign={(document, kind) => void signDocument(document.id, kind)}
                    onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                    onChanged={() => { void refreshDocumentsState(); }}
                  />
                </Section>
              </div>
              {leadId ? (
                <Section
                  icon={Fingerprint}
                  className={WIZARD_DOCUMENT_SECTION_CLASS}
                  title={tx("Идентификация и сведения по GwG", "Identifizierung & GwG-Angaben")}
                >
                  {identification.error ? (
                    <WizardLoadError
                      message={tx("Не удалось загрузить статус идентификации", "Identifizierungsstatus konnte nicht geladen werden")}
                      detail={errorText(identification.error, tx)}
                      onRetry={() => void identification.reload()}
                      tx={tx}
                      testId="lead-identification-load-error"
                    />
                  ) : null}
                  <LeadIdentificationStatus
                    identification={identification}
                    canEdit
                    disabled={isBusy}
                    tx={tx}
                    errorText={(nextError) => errorText(nextError, tx)}
                    paymentRoute={step1Portal.intake?.billing ?? null}
                  />
                  <LeadGwgStatements
                    intake={step1Portal.intake}
                    defaultOpen={false}
                    onDownloadDocument={(document) => void downloadDocumentFile(document.id, document.file_name).catch(showWizardError)}
                    onMoveDocument={canReviewPortalUploads && leadId ? (document, target) => {
                      setError("");
                      void moveLeadPortalUpload(leadId, document.id, target.kind, target.representativeId)
                        .then(() => reloadStep1PortalState())
                        .catch(showWizardError);
                    } : undefined}
                    payer={payer.data?.declaration ?? null}
                    payerLink={payerLink.data}
                    askedBlocks={riskAskedBlocks}
                    tx={tx}
                    lang={lang}
                  />
                </Section>
              ) : null}
            </section>
          ) : null}

          {draft && step === "order_docs" ? (
            <section className="min-w-0 space-y-2.5">
              <div
                role="group"
                aria-label={tx("Разделы шага «Заказ и документы»", "Bereiche von „Auftrag & Dokumente“")}
                data-testid="lead-wizard-order-subtabs"
                className="flex flex-wrap items-center justify-center gap-1.5 rounded-xl border border-border/60 bg-card p-1.5"
              >
                <button
                  type="button"
                  id="lead-wizard-order-subtab-services"
                  data-testid="lead-wizard-order-subtab-services"
                  aria-pressed={orderDocsSubtab === "services"}
                  onClick={() => setOrderDocsSubtab("services")}
                  className={cn(
                    "inline-flex flex-1 items-center justify-center gap-2 rounded-lg px-3 py-2 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-none",
                    orderDocsSubtab === "services"
                      ? "bg-foreground text-background shadow-sm"
                      : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
                  )}
                >
                  <span>{tx("Услуги и расчёт", "Leistungen & Kalkulation")}</span>
                  {orderServicesAttentionCount > 0 && !leadConverted ? (
                    <span
                      className={cn(
                        "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] leading-none",
                        orderDocsSubtab === "services"
                          ? "bg-background/20 text-background"
                          : "bg-amber-100 font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-200",
                      )}
                    >
                      {orderServicesAttentionCount}
                    </span>
                  ) : null}
                </button>
                <button
                  type="button"
                  id="lead-wizard-order-subtab-docs"
                  data-testid="lead-wizard-order-subtab-docs"
                  aria-pressed={orderDocsSubtab === "docs"}
                  onClick={() => setOrderDocsSubtab("docs")}
                  className={cn(
                    "inline-flex flex-1 items-center justify-center gap-2 rounded-lg px-3 py-2 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-none",
                    orderDocsSubtab === "docs"
                      ? "bg-foreground text-background shadow-sm"
                      : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
                  )}
                >
                  <span>{isRepeatIntake ? tx("Договор и проверка документов", "Vertrag & Dokumentenprüfung") : tx("Договор и документы", "Vertrag & Dokumente")}</span>
                  {orderDocsAttentionCount > 0 && !leadConverted ? (
                    <span
                      className={cn(
                        "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] leading-none",
                        orderDocsSubtab === "docs"
                          ? "bg-background/20 text-background"
                          : "bg-amber-100 font-semibold text-amber-800 dark:bg-amber-950/60 dark:text-amber-200",
                      )}
                    >
                      {orderDocsAttentionCount}
                    </span>
                  ) : null}
                </button>
              </div>

              {orderDocsSubtab === "services" ? (
                <fieldset disabled={leadConverted} className="m-0 min-w-0 space-y-2.5 border-0 p-0">
                  {commercialLookupsLoading ? (
                    <div
                      role="status"
                      className={cn("flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-muted-foreground", tokens.surface.mutedCard)}
                    >
                      <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                      {tx("Загружаются каталоги специализаций и услуг…", "Fachrichtungs- und Leistungskataloge werden geladen…")}
                    </div>
                  ) : null}
                  <Section
                    icon={CalendarDays}
                    className={WIZARD_DOCUMENT_SECTION_CLASS}
                    title={tx("Период программы", "Programmzeitraum")}
                  >
                    <div className="wizard-short-grid wizard-program-period grid gap-x-3 gap-y-2 sm:grid-cols-2">
                      {/* The client's wished start (owner TASK-46F1, also in the wizard 2026-11-03); staff may enter a past one. */}
                      <Field
                        label={serviceWording.period}
                        required={Boolean(draft.programDateTo)}
                        error={orderFieldError("program-date-from")}
                        errorId={`${ORDER_DATE_FROM_ID}-error`}
                      >
                        <Input
                          id={ORDER_DATE_FROM_ID}
                          name="program_date_from"
                          type="date"
                          required={Boolean(draft.programDateTo)}
                          aria-invalid={Boolean(orderFieldError("program-date-from"))}
                          aria-describedby={orderFieldError("program-date-from") ? `${ORDER_DATE_FROM_ID}-error` : undefined}
                          className={inputClass}
                          value={draft.programDateFrom}
                          onChange={(event) => patch("programDateFrom", event.target.value)}
                        />
                      </Field>
                      <Field
                        label={tx("Окончание программы", "Programmende")}
                        required={Boolean(draft.programDateFrom)}
                        error={programEndError}
                        errorId={`${ORDER_DATE_TO_ID}-error`}
                      >
                        <Input
                          id={ORDER_DATE_TO_ID}
                          name="program_date_to"
                          type="date"
                          required={Boolean(draft.programDateFrom)}
                          aria-invalid={Boolean(programEndError)}
                          aria-describedby={programEndError ? `${ORDER_DATE_TO_ID}-error` : undefined}
                          className={inputClass}
                          value={draft.programDateTo}
                          onChange={(event) => patch("programDateTo", event.target.value)}
                        />
                      </Field>
                    </div>
                    {periodWarningBanner ? <div className="mt-2">{periodWarningBanner}</div> : null}
                  </Section>

                  <div id={COST_ESTIMATE_WORK_TYPES_ID} tabIndex={-1} className="wizard-work-types focus:outline-none">
                    <Section
                      icon={Stethoscope}
                      className={WIZARD_DOCUMENT_SECTION_CLASS}
                      title={tx("Медицинские виды работ и языки расчёта", "Medizinische Leistungsarten & Kalkulationssprachen")}
                      accessory={(
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 text-xs text-muted-foreground hover:text-foreground"
                          onClick={() => openValidationIssue({
                            key: "specialties",
                            step: "request",
                            message: "",
                            fieldId: SERVICE_SPECIALTIES_ID,
                          })}
                        >
                          {draft.specialties.length > 0
                            ? tx("Изменить специализации", "Fachrichtungen ändern")
                            : tx("Выбрать специализацию", "Fachrichtung wählen")}
                        </Button>
                      )}
                    >
                      {draft.specialties.length === 0 ? (
                        <StatusChip tone="warning" className="wizard-notice w-fit max-w-full items-start rounded-lg px-2.5 py-1.5" data-testid="lead-order-work-types-needs-specialty">
                          <CircleAlert aria-hidden="true" className="mt-[3px]" />
                          <span className="min-w-0 leading-5">
                            {tx(
                              "Сначала выберите специализацию на шаге «Обращение» — от неё зависят виды работ для предварительного расчёта.",
                              "Bitte zuerst im Schritt „Anliegen“ eine Fachrichtung wählen – davon hängen die Leistungsarten ab.",
                            )}
                            <button
                              type="button"
                              className="ml-2 rounded-sm font-medium underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                              onClick={() => openValidationIssue({
                                key: "specialties",
                                step: "request",
                                message: tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
                                fieldId: SERVICE_SPECIALTIES_ID,
                              })}
                            >
                              {tx("К специализации", "Zur Fachrichtung")}
                            </button>
                          </span>
                        </StatusChip>
                      ) : (
                        <>
                          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-y border-border/60 py-2">
                            <p className="font-mono text-xs font-medium text-muted-foreground">
                              {tx("Языки документа", "Dokumentsprachen")}
                            </p>
                            <div className="flex flex-wrap gap-x-4 gap-y-2">
                              <label className="flex items-center gap-2 text-sm font-medium text-foreground">
                                <input type="checkbox" checked disabled className={checkboxClass} />
                                Deutsch
                              </label>
                              {([
                                { code: "ru", label: "Русский" },
                                { code: "en", label: "English" },
                                { code: "es", label: "Español" },
                              ] satisfies Array<{
                                code: Exclude<CostEstimateAdditionalLanguage, "">;
                                label: string;
                              }>).map((languageOption) => (
                                <label
                                  key={languageOption.code}
                                  className="flex cursor-pointer items-center gap-2 text-sm text-foreground"
                                >
                                  <input
                                    type="checkbox"
                                    name="cost_estimate_additional_language"
                                    checked={draft.costEstimateAdditionalLanguage === languageOption.code}
                                    onChange={(event) =>
                                      patch(
                                        "costEstimateAdditionalLanguage",
                                        event.target.checked ? languageOption.code : "",
                                      )
                                    }
                                    className={checkboxClass}
                                  />
                                  {languageOption.label}
                                </label>
                              ))}
                            </div>
                          </div>
                          {selectedSpecializationItems.length > 0 ? (
                            <div className="pt-1">
                              <div className="mb-2 flex items-center justify-between gap-3">
                                <div className="flex flex-wrap items-center gap-2">
                                  <p className="font-mono text-xs font-semibold text-foreground">
                                    {tx("Виды работ", "Leistungsarten")}
                                  </p>
                                  {selectedCostEstimateWorkTypes.length > 0 ? (
                                    <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                                      <span>{tx("Выбрано:", "Ausgewählt:")}</span>
                                      <span className="inline-flex min-w-5 items-center justify-center rounded-full border border-border bg-muted/40 px-1.5 font-mono tabular-nums text-foreground">
                                        {selectedCostEstimateWorkTypes.length}
                                      </span>
                                    </p>
                                  ) : null}
                                </div>
                                {workTypesLoading ? (
                                  <LoaderCircle
                                    aria-label={tx("Загрузка видов работ", "Leistungsarten werden geladen")}
                                    className="size-3.5 animate-spin text-muted-foreground motion-reduce:animate-none"
                                  />
                                ) : null}
                              </div>
                              {workTypesError ? <p className="mb-2 text-xs text-destructive">{workTypesError}</p> : null}
                              {costEstimateStatus === "no_catalog_work_types" && costEstimateHint ? (
                                <StatusChip tone="warning" role="status" className="mb-2 wizard-notice w-fit max-w-full items-start rounded-lg px-2.5 py-1.5">
                                  <CircleAlert aria-hidden="true" className="mt-[3px]" />
                                  <span className="min-w-0 leading-5">{costEstimateHint}</span>
                                </StatusChip>
                              ) : null}
                              {!workTypesLoading && !workTypesError ? (
                                <div
                                  data-testid="lead-wizard-specialization-list"
                                  role="region"
                                  aria-label={tx("Выбранные специализации и виды работ", "Ausgewählte Fachrichtungen und Leistungsarten")}
                                  tabIndex={0}
                                  className="max-h-[clamp(16rem,42dvh,26rem)] space-y-2 overflow-y-scroll overscroll-contain pr-1 outline-none [scrollbar-gutter:stable] focus-visible:ring-2 focus-visible:ring-ring"
                                >
                                  {selectedSpecializationItems.map((specialization) => {
                                    const specialtyIcon = specializationIcons.get(specialization.code);
                                    const label = specialtyLabel(specializationValue(specialization));
                                    const specializationWorkTypes = workTypesBySpecialization[specialization.id] ?? [];
                                    const selectedInSpecialization = specializationWorkTypes.filter((workType) =>
                                      selectedWorkTypeIdSet.has(workType.id),
                                    ).length;
                                    const isExpanded = !collapsedWorkTypeSpecializationIds.has(specialization.id);
                                    return (
                                      <div
                                        key={specialization.id}
                                        className="t-acc min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
                                        data-open={String(isExpanded)}
                                      >
                                        <div className="flex items-center gap-1 bg-muted/35 px-1.5">
                                          <button
                                            type="button"
                                            className="t-acc-head flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2 py-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                                            aria-expanded={isExpanded}
                                            onClick={() => {
                                              setCollapsedWorkTypeSpecializationIds((current) => {
                                                const next = new Set(current);
                                                if (next.has(specialization.id)) next.delete(specialization.id);
                                                else next.add(specialization.id);
                                                return next;
                                              });
                                            }}
                                          >
                                            <span className="t-acc-chevron flex size-5 shrink-0 items-center justify-center text-muted-foreground">
                                              <ChevronDown aria-hidden="true" className="size-4" />
                                            </span>
                                            <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
                                              {specialtyIcon ? (
                                                <SectionHeading icon={specialtyIcon}>{label}</SectionHeading>
                                              ) : (
                                                <span className="min-w-0 break-words text-[13px] font-semibold leading-5 tracking-tight">{label}</span>
                                              )}
                                              <span className="text-xs text-muted-foreground">
                                                {selectedInSpecialization > 0
                                                  ? tx(
                                                      `${selectedInSpecialization} из ${specializationWorkTypes.length} выбрано`,
                                                      `${selectedInSpecialization} von ${specializationWorkTypes.length} ausgewählt`,
                                                    )
                                                  : tx(
                                                      `${specializationWorkTypes.length} доступно`,
                                                      `${specializationWorkTypes.length} verfügbar`,
                                                    )}
                                              </span>
                                            </span>
                                          </button>
                                          <div className="shrink-0 border-l border-border/60 pl-1">
                                            <Button
                                              type="button"
                                              variant="ghost"
                                              size="icon-sm"
                                              className="size-7"
                                              title={tx("Удалить специализацию", "Fachrichtung entfernen")}
                                              aria-label={tx("Удалить специализацию", "Fachrichtung entfernen")}
                                              onClick={() => removeSpecializationSelection(specializationValue(specialization))}
                                            >
                                              <X aria-hidden="true" className="size-3.5" />
                                            </Button>
                                          </div>
                                        </div>
                                        <div className="t-acc-panel" aria-hidden={!isExpanded}>
                                          <div className="t-acc-panel-inner">
                                            {specializationWorkTypes.length > 0 ? (
                                              <div className="divide-y divide-border/50 border-t border-border/60">
                                                {specializationWorkTypes.map((workType) => {
                                                  const selected = selectedWorkTypeIdSet.has(workType.id);
                                                  const durationHours = Math.max(1, workType.duration_hours);
                                                  return (
                                                    <label
                                                      key={workType.id}
                                                      className="flex cursor-pointer items-start gap-2 px-3 py-2 transition-colors hover:bg-muted/45 motion-reduce:transition-none"
                                                    >
                                                      <input
                                                        type="checkbox"
                                                        name="selected_specialization_work_type_ids"
                                                        checked={selected}
                                                        onChange={(event) => toggleSpecializationWorkType(workType.id, event.target.checked)}
                                                        className={cn(checkboxClass, "mt-0.5")}
                                                      />
                                                      <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
                                                        <span className={cn(
                                                          "min-w-0 flex-1 basis-48 break-words text-sm leading-5",
                                                          selected ? "font-medium text-foreground" : "text-foreground/85",
                                                        )}>
                                                          {lang === "de"
                                                            ? workType.name_de || workType.name_en || workType.name_ru || workType.name_es || workType.code
                                                            : workType.name_ru || workType.name_de || workType.name_en || workType.name_es || workType.code}
                                                        </span>
                                                        <span className="flex flex-wrap items-center gap-1.5 text-xs">
                                                          <span className="inline-flex items-center rounded-full border border-border bg-muted/40 px-2 py-0.5 font-mono text-muted-foreground">
                                                            {workTypeDurationLabel(durationHours, tx)}
                                                          </span>
                                                          <span className="inline-flex items-center rounded-full border border-border bg-card px-2 py-0.5 font-mono font-medium tabular-nums text-foreground">
                                                            {formatMoneyRange(workType.min_price_eur, workType.max_price_eur)}
                                                          </span>
                                                        </span>
                                                      </span>
                                                    </label>
                                                  );
                                                })}
                                              </div>
                                            ) : (
                                              <p className="border-t border-border/60 px-3 py-3 text-xs text-muted-foreground">
                                                {tx("Нет активных видов работ", "Keine aktiven Leistungsarten")}
                                              </p>
                                            )}
                                          </div>
                                        </div>
                                      </div>
                                    );
                                  })}
                                </div>
                              ) : null}
                            </div>
                          ) : null}
                        </>
                      )}
                    </Section>
                  </div>

                  <Section
                    icon={Rows3}
                    className={WIZARD_DOCUMENT_SECTION_CLASS}
                    title={tx("Позиции заказа", "Auftragspositionen")}
                    accessory={(
                      <div className="flex items-center gap-2">
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          className="size-7 rounded-lg"
                          disabled={orderPositionCount === 0}
                          title={tx("Открыть полный отчёт", "Vollständige Übersicht öffnen")}
                          aria-label={tx("Открыть полный отчёт по позициям заказа", "Vollständige Übersicht der Auftragspositionen öffnen")}
                          onClick={() => setServiceReportOpen(true)}
                        >
                          <Eye aria-hidden="true" className="size-3.5" />
                        </Button>
                        <CountBadge>{orderPositionCount}</CountBadge>
                      </div>
                    )}
                  >
                    {draft.serviceNeeds.length > 0 ? (
                      <LeadQuestionnaireFacts
                        items={[
                          {
                            label: tx("Запрос клиента", "Kundenbedarf"),
                            value: (
                              <span className="flex items-start gap-2 font-normal text-foreground">
                                <MessageSquareText
                                  aria-hidden="true"
                                  className="mt-0.5 size-4 shrink-0 text-muted-foreground"
                                />
                                <span className="min-w-0 whitespace-pre-wrap break-words">
                                  {draft.serviceNeeds
                                    .map((value) =>
                                      knownLeadProgramServiceLabel(value, t)
                                      ?? serviceNeedLabel(value, tx),
                                    )
                                    .join(", ")}
                                </span>
                              </span>
                            ),
                            wide: true,
                          },
                        ]}
                      />
                    ) : null}
                    {selectedCostEstimateWorkTypes.length > 0 ? (
                      <div className="t-acc" data-open={String(workTypesExpanded)}>
                        <button
                          type="button"
                          className="t-acc-head flex w-full items-center justify-between gap-3 rounded-lg px-1 py-1.5 text-left outline-none hover:bg-muted/45 focus-visible:ring-2 focus-visible:ring-ring"
                          aria-expanded={workTypesExpanded}
                          onClick={() => setWorkTypesExpanded((current) => !current)}
                        >
                          <SectionHeading icon={Clock3}>{tx("Виды работ и часы", "Leistungsarten und Stunden")}</SectionHeading>
                          <span className="flex shrink-0 items-center gap-2">
                            <CountBadge>{selectedCostEstimateWorkTypes.length}</CountBadge>
                            <span className="t-acc-chevron text-muted-foreground">
                              <ChevronDown aria-hidden="true" className="size-4" />
                            </span>
                          </span>
                        </button>
                        <div className="t-acc-panel" aria-hidden={!workTypesExpanded}>
                          <div className="t-acc-panel-inner">
                            <div className="space-y-2 pt-1">
                              <SelectedWorkTypesSummary
                                workTypes={selectedCostEstimateWorkTypes}
                                specializationLabels={selectedSpecializationLabelById}
                                lang={lang}
                                tx={tx}
                              />
                            </div>
                          </div>
                        </div>
                      </div>
                    ) : null}
                    <div className="space-y-1.5">
                      <label
                        htmlFor={ORDER_SERVICE_SELECT_ID}
                        className="flex items-center gap-2 font-mono text-xs font-semibold text-foreground"
                      >
                        <SectionHeading icon={ListPlus}>{tx("Добавить услугу из каталога", "Leistung aus dem Katalog hinzufügen")}</SectionHeading>
                      </label>
                      {draft.specialties.length === 0 ? (
                        <StatusChip tone="warning" className="wizard-notice w-fit max-w-full items-start rounded-lg px-2.5 py-1.5" data-testid="lead-order-service-needs-specialty">
                          <CircleAlert aria-hidden="true" className="mt-[3px]" />
                          <span className="min-w-0 leading-5">
                            {tx(
                              "Сначала выберите специализацию: от неё зависят услуги и смета.",
                              "Bitte zuerst eine Fachrichtung auswählen: Leistungen und Kostenvoranschlag hängen davon ab.",
                            )}
                            <button
                              type="button"
                              className="ml-2 rounded-sm font-medium underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                              onClick={() => openValidationIssue({
                                key: "specialties",
                                step: "request",
                                message: tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
                                fieldId: SERVICE_SPECIALTIES_ID,
                              })}
                            >
                              {tx("К специализации", "Zur Fachrichtung")}
                            </button>
                          </span>
                        </StatusChip>
                      ) : null}
                      <NativeComboboxSelect
                        id={ORDER_SERVICE_SELECT_ID}
                        aria-label={tx("Выбрать услугу из каталога", "Leistung aus dem Katalog auswählen")}
                        name="agency_service"
                        value=""
                        hidePlaceholderOption
                        onChange={(event) => addAgencyService(event.target.value)}
                        className={cn(selectClass, "w-full md:max-w-2xl")}
                      >
                        <option value="">{tx("Выберите услугу и цену", "Leistung und Preis auswählen")}</option>
                        {agencyServices.map((service) => {
                          const priceChoices = listAgencyServicePriceChoices(
                            service,
                            draft.programDateFrom || undefined,
                          );
                          const alreadySelected = lines.some((line) => line.agencyServiceId === service.id);
                          return (
                            <optgroup key={service.id} label={agencyCatalogItemName(service, t, lang)} data-variant="pill">
                              {priceChoices.map((price) => (
                                <option
                                  key={price.id || `${service.id}-catalog-price`}
                                  value={servicePriceOptionValue(service.id, price.id)}
                                  data-variant="catalog-price"
                                  data-picked={alreadySelected}
                                  disabled={
                                    alreadySelected
                                    || (!price.id && !price.is_effective)
                                    || price.currency.toUpperCase() !== "EUR"
                                  }
                                >
                                  {servicePriceChoiceLabel(price)} / {serviceBillingUnitLabel(service.unit_label, tx)}
                                </option>
                              ))}
                            </optgroup>
                          );
                        })}
                      </NativeComboboxSelect>
                    </div>
                    {orderServiceLines.length > 0 ? (
                      <OrderCatalogServicesTable
                        lines={orderServiceLines}
                        catalogById={agencyServiceById}
                        effectiveOn={draft.programDateFrom || undefined}
                        lang={lang}
                        tx={tx}
                        disabled={isBusy}
                        describe={resolvedServiceCatalogDescription}
                        selectedPriceId={selectedAgencyServicePriceId}
                        onQuantityChange={(line, quantity) => { setCommercialSaveFeedback(null); updateLine(line.id, { quantity }); }}
                        onDiscountChange={(line, discount) => { setCommercialSaveFeedback(null); updateLine(line.id, { discount }); }}
                        taxProfiles={positionTaxProfiles}
                        onTaxProfileChange={(line, profile) => {
                          setCommercialSaveFeedback(null);
                          // The profile's rate is the position's VAT (owner 2026-11-19).
                          updateLine(line.id, profile
                            ? { taxProfileId: profile.id, taxProfileName: profile.name, vat: String(Number(profile.vat_rate)) }
                            : { taxProfileId: null, taxProfileName: null });
                        }}
                        onPriceChange={(line, service, priceId) => applyAgencyServicePrice(line.id, service, priceId)}
                        onDelete={setDeleteServiceLine}
                        totals={orderServicesEstimate}
                        lineLocked={(line) => line.managedByWizard === false}
                      />
                    ) : null}
                  </Section>

                  <div id={QUOTE_SECTION_ID} tabIndex={-1} className="focus:outline-none">
                    <Section
                      icon={BanknoteArrowUp}
                      className={WIZARD_DOCUMENT_SECTION_CLASS}
                      title={tx("Смета и предоплата", "Kostenvoranschlag und Vorauszahlung")}
                      accessory={(
                        <Button
                          type="button"
                          variant={quote ? "outline" : "default"}
                          size="sm"
                          className="h-8 rounded-lg"
                          disabled={isBusy || !lines.some(validLine)}
                          title={quote
                            ? tx("Обновить смету по текущим услугам и ценам", "Kostenvoranschlag mit aktuellen Leistungen und Preisen aktualisieren")
                            : tx("Сформировать смету по текущим услугам и ценам", "Kostenvoranschlag aus aktuellen Leistungen und Preisen erstellen")}
                          onClick={() => void createOrAcceptQuote(false)}
                        >
                          {busy === "quote" ? <LoaderCircle className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
                          {quote ? tx("Пересчитать", "Neu berechnen") : tx("Сформировать смету", "Kostenvoranschlag erstellen")}
                        </Button>
                      )}
                    >
                      <div className="max-w-5xl border-b border-border/60 pb-2">
                        {estimatedOutlaysLine ? (
                          <div className="flex flex-wrap items-end gap-x-3 gap-y-2">
                            <Field
                              className="w-full min-w-0 sm:w-56"
                              label={tx("Предполагаемые расходы", ESTIMATED_OUTLAYS_DESCRIPTION)}
                            >
                              <div className="relative">
                                <Input
                                  id="lead-wizard-estimated-outlays"
                                  aria-label={tx("Предполагаемые расходы", ESTIMATED_OUTLAYS_DESCRIPTION)}
                                  className={cn(inputClass, "h-9 bg-card pr-10 font-mono tabular-nums text-foreground")}
                                  inputMode="decimal"
                                  min="0"
                                  step="0.01"
                                  value={estimatedOutlaysLine.price}
                                  onChange={(event) => {
                                    setCommercialSaveFeedback(null);
                                    updateLine(estimatedOutlaysLine.id, { price: event.target.value });
                                  }}
                                  disabled={isBusy}
                                  placeholder="0.00"
                                  aria-invalid={!validMoneyInput(String(estimatedOutlaysLine.price ?? "")) || undefined}
                                />
                                <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center font-mono text-xs text-muted-foreground">
                                  €
                                </span>
                              </div>
                              {!validMoneyInput(String(estimatedOutlaysLine.price ?? "")) ? (
                                <p className="mt-1 text-xs text-destructive" data-testid="lead-wizard-estimated-outlays-invalid">
                                  {tx("Введите сумму без разделителя тысяч, например 1234,56", "Betrag ohne Tausendertrennzeichen eingeben, z. B. 1234,56")}
                                </p>
                              ) : null}
                            </Field>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-sm"
                              className="size-9 text-destructive hover:bg-destructive/10 hover:text-destructive"
                              disabled={isBusy}
                              title={tx("Удалить предполагаемые расходы", "Voraussichtliche Auslagen entfernen")}
                              aria-label={tx("Удалить предполагаемые расходы", "Voraussichtliche Auslagen entfernen")}
                              onClick={() => setDeleteServiceLine(estimatedOutlaysLine)}
                            >
                              <Trash2 aria-hidden="true" className="size-4" />
                            </Button>
                            {signedPatient ? (
                              <StatusChip tone="neutral" className="mb-0.5 max-w-full whitespace-normal">
                                <Info aria-hidden="true" />
                                <span>
                                  {tx(
                                    "Заказ уже подписан клиентом: изменение суммы сбросит подпись клиента и подтверждение GMED.",
                                    "Der Kunde hat den Auftrag bereits unterschrieben: Eine Änderung des Betrags setzt die Unterschrift des Kunden und die Bestätigung durch GMED zurück.",
                                  )}
                                </span>
                              </StatusChip>
                            ) : null}
                          </div>
                        ) : (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={isBusy || !leadId}
                            onClick={addEstimatedOutlays}
                          >
                            <Plus aria-hidden="true" className="size-3.5" />
                            {tx("Добавить предполагаемые расходы", "Voraussichtliche Auslagen hinzufügen")}
                          </Button>
                        )}
                      </div>
                      {quote ? (
                        <dl className="grid max-w-5xl grid-cols-2 gap-x-4 gap-y-2 border-b border-border/60 pb-2 lg:grid-cols-4">
                          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                            <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Статус", "Status")}</dt>
                            <dd className="text-xs font-medium text-foreground">
                              <StatusChip tone={quote.status === "accepted" ? "success" : quote.status === "sent" ? "info" : quote.status === "rejected" ? "error" : quote.status === "draft" || quote.status === "expired" ? "warning" : "neutral"}>
                                {(
                                  {
                                    draft: t.revenue_quote_status_draft,
                                    sent: t.revenue_quote_status_sent,
                                    accepted: t.revenue_quote_status_accepted,
                                    rejected: t.revenue_quote_status_rejected,
                                    expired: t.revenue_quote_status_expired,
                                    superseded: t.revenue_quote_status_superseded,
                                  } as Record<string, string>
                                )[quote.status] ?? quote.status}
                              </StatusChip>
                            </dd>
                          </div>
                          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                            <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Сумма", "Betrag")}</dt>
                            <dd className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums text-foreground">
                              {formatMoneyLabel(quoteTotal)}
                            </dd>
                          </div>
                          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                            <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Предоплата", "Vorauszahlung")}</dt>
                            <dd className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums text-foreground">
                              {formatMoneyLabel(persistedPrepayment)}
                            </dd>
                          </div>
                          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                            <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Остаток", "Restbetrag")}</dt>
                            <dd className={cn("whitespace-nowrap font-mono text-sm font-semibold tabular-nums", quoteTotal > persistedPrepayment ? "text-amber-900 dark:text-amber-200" : "text-emerald-800 dark:text-emerald-300")}>
                              {formatMoneyLabel(Math.max(quoteTotal - persistedPrepayment, 0))}
                            </dd>
                          </div>
                        </dl>
                      ) : null}

                      <div className="max-w-5xl space-y-2">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <ToggleRow
                            checked={prepayment}
                            disabled={isBusy}
                            onChange={(checked) => {
                              setPrepayment(checked);
                              const nextAmount = checked
                                ? prepaymentAmount || (quote ? moneyInputText(quoteTotal) : "")
                                : prepaymentAmount;
                              if (checked && nextAmount !== prepaymentAmount) {
                                setPrepaymentAmount(nextAmount);
                              }
                              const nextAmountForApi = wizardMoneyForApi(nextAmount);
                              void saveFlags(
                                {
                                  prepayment_required: checked,
                                  ...(checked && nextAmountForApi ? { prepayment_amount: nextAmountForApi } : {}),
                                },
                                {
                                  prepayment_required: prepayment,
                                  prepayment_amount: prepaymentAmount,
                                },
                              );
                            }}
                            label={tx("Требуется предоплата", "Vorauszahlung erforderlich")}
                          />
                          {prepayment && quote ? (
                            <StatusChip tone="warning">
                              <ReceiptText aria-hidden="true" />
                              <span>{tx("Осталось получить", "Noch zu erhalten")}:</span>
                              <span className="font-mono font-semibold tabular-nums">{formatMoneyLabel(prepaymentRemaining, quote.currency)}</span>
                            </StatusChip>
                          ) : null}
                        </div>

                        <div className="flex flex-wrap items-end gap-2">
                          {prepayment ? (
                            <Field className="w-full sm:w-56" label={tx("Необходимая предоплата", "Erforderliche Vorauszahlung")}>
                              <Input
                                id={PREPAYMENT_AMOUNT_ID}
                                className={cn(inputClass, "h-9 bg-card font-mono tabular-nums text-foreground")}
                                inputMode="decimal"
                                min="0.01"
                                max={quote ? quoteTotal : undefined}
                                step="0.01"
                                value={prepaymentAmount}
                                onChange={(event) => setPrepaymentAmount(event.target.value)}
                                onBlur={() => {
                                  const normalizedAmount = wizardMoneyForApi(prepaymentAmount);
                                  if (order?.id && normalizedAmount) {
                                    void saveFlags(
                                      { prepayment_amount: normalizedAmount },
                                      { prepayment_amount: String(order.prepayment_amount ?? "") },
                                      { background: true },
                                    );
                                  }
                                }}
                                disabled={isBusy}
                                placeholder="0,00"
                              />
                            </Field>
                          ) : null}
                          {prepayment ? (
                            <Field className="w-full sm:w-56" label={tx("Внести предоплату до", "Vorauszahlung fällig bis")}>
                              <Input
                                type="datetime-local"
                                id="lead-wizard-prepayment-deadline"
                                aria-label={tx("Внести предоплату до", "Vorauszahlung fällig bis")}
                                value={prepaymentDeadline}
                                className={cn(inputClass, "h-9 bg-card text-foreground")}
                                onChange={(event) => setPrepaymentDeadline(event.target.value)}
                                onBlur={() => {
                                  const deadline = prepaymentDeadline ? parseBerlinLocalInput(prepaymentDeadline) : null;
                                  if (prepaymentDeadline && !deadline) return;
                                  const nextDueAt = deadline?.toISOString() ?? "";
                                  if (localDeadline(order?.prepayment_due_at) === prepaymentDeadline) return;
                                  void saveFlags(
                                    { prepayment_due_at: nextDueAt },
                                    { prepayment_due_at: order?.prepayment_due_at ?? "" },
                                    { background: true },
                                  );
                                }}
                                disabled={isBusy}
                              />
                            </Field>
                          ) : null}
                          {estimateStep === "confirm_signed" ? (
                            <div className="flex w-full items-center sm:w-auto">
                              <Button
                                type="button"
                                size="sm"
                                className="h-8 w-fit"
                                disabled={isBusy || !quote || !quoteIsCurrent || estimateDocumentOutdated}
                                aria-describedby={estimateDocumentOutdated ? "lead-wizard-estimate-outdated" : undefined}
                                onClick={() => void createOrAcceptQuote(true)}
                              >
                                {busy === "accept" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Check className="size-3.5" />}
                                {tx("Подтвердить смету", "Kostenvoranschlag annehmen")}
                              </Button>
                            </div>
                          ) : null}
                          {estimateStep === "sign" && estimateDocument ? (
                            <div className="flex w-full flex-wrap items-center gap-2 sm:w-auto" data-testid="lead-wizard-estimate-paper-signature">
                              {renderEstimatePaperSignature(estimateDocument, tx("Смета подписана на бумаге", "Kostenvoranschlag auf Papier unterschrieben"))}
                            </div>
                          ) : null}
                        </div>
                        {estimateStep === "needs_document" ? (
                          <StatusChip data-testid="lead-wizard-estimate-signature-hint" role="status" tone="warning" className="flex w-fit max-w-full items-start whitespace-normal">
                            <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" />
                            <span>
                              {tx("Сначала создайте документ сметы к заказу.", "Erstellen Sie zuerst den Kostenvoranschlag zum Einzelauftrag.")}
                              <button
                                type="button"
                                className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                                onClick={() => openValidationIssue({
                                  key: "order-cost-estimate",
                                  step: "order_docs",
                                  subtab: "docs",
                                  message: "",
                                  fieldId: ORDER_COST_ESTIMATE_DOCUMENT_ID,
                                })}
                              >
                                {tx("К комплекту документов", "Zum Dokumentenpaket")}
                              </button>
                            </span>
                          </StatusChip>
                        ) : null}

                        {!acceptedQuote && estimateDocumentOutdated ? (
                          <div id="lead-wizard-estimate-outdated" className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2.5 text-sm leading-6 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200">
                            <span className="flex min-w-0 flex-1 basis-80 items-start gap-2"><Info aria-hidden="true" className="mt-1 size-4 shrink-0" /><span>{tx("Документ сметы создан до последнего изменения сумм или предоплаты — создайте новую версию документа.", "Das Dokument des Kostenvoranschlags stammt von vor der letzten Änderung der Beträge oder der Vorauszahlung – erstellen Sie eine neue Version.")}</span></span>
                            <Button type="button" variant="default" size="sm" className="h-8 shrink-0" disabled={isBusy || !lines.some(validLine)} data-testid="lead-wizard-estimate-new-version"
                              onClick={() => void generateCommercialDocument("order_cost_estimate")}>
                              {busy === "generate-order_cost_estimate" ? <LoaderCircle className="size-3 animate-spin" /> : <FileText className="size-3" />}
                              {tx("Создать новую версию", "Neue Version erstellen")}
                            </Button>
                          </div>
                        ) : null}
                        <div className="flex flex-wrap items-center gap-2" role="status">
                          {prepayment && order?.payment_tracking ? (
                            <StatusChip tone="info"><CalendarDays aria-hidden="true" />
                              {paymentStatusLabel(order.payment_tracking.status, lang)}
                            </StatusChip>
                          ) : null}
                          <StatusChip tone={quoteAndPrepaymentReady && !estimateDocumentOutdated ? "success" : "warning"}>
                            {quoteAndPrepaymentReady && !estimateDocumentOutdated ? <Check aria-hidden="true" /> : <Info aria-hidden="true" />}
                            {quoteStateLabel}
                          </StatusChip>
                        </div>
                      </div>
                      {commercialQuoteError ? (
                        <div role="alert" aria-live="polite" className="space-y-3 rounded-xl border border-destructive/25 bg-card p-3">
                          <div className="flex items-start gap-2">
                            <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-destructive" />
                            <div className="min-w-0 space-y-1 text-sm leading-6">
                              <p className="font-semibold text-destructive">
                                {tx("Не удалось обновить смету", "Kostenvoranschlag konnte nicht aktualisiert werden")}
                              </p>
                              <p className="text-foreground">{commercialQuoteError}</p>
                            </div>
                          </div>
                          <div className="flex flex-wrap items-center gap-2">
                            <StatusChip className="border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-900/50 dark:bg-violet-950/40 dark:text-violet-200">
                              <FileText aria-hidden="true" />{tx("Смета", "Kostenvoranschlag")}: {quote?.quote_number || tx("ещё не создана", "noch nicht erstellt")}
                            </StatusChip>
                            <StatusChip tone="info">
                              <ReceiptText aria-hidden="true" />{tx("Итого", "Gesamt")}: <span className="font-mono font-semibold tabular-nums">{formatMoneyLabel(quote ? quoteTotal : estimate.gross)}</span>
                            </StatusChip>
                            <StatusChip tone={prepayment && validMoneyInput(prepaymentAmount.trim()) && toCents(money(prepaymentAmount)) > toCents(estimate.gross) ? "error" : "warning"}>
                              <ReceiptText aria-hidden="true" />{tx("Предоплата", "Vorauszahlung")}: <span className="font-mono font-semibold tabular-nums">{prepayment
                                ? prepaymentAmount.trim()
                                  ? validMoneyInput(prepaymentAmount) ? formatMoneyLabel(money(prepaymentAmount)) : tx("сумма указана неверно", "Betrag ungültig")
                                  : tx("сумма не указана", "Betrag fehlt")
                                : tx("не требуется", "nicht erforderlich")}</span>
                            </StatusChip>
                          </div>
                        </div>
                      ) : null}
                    </Section>
                  </div>
                </fieldset>
              ) : (
                <fieldset disabled={leadConverted} className="m-0 min-w-0 space-y-2.5 border-0 p-0">
                  {patientDocumentReview}
                  {patientContractReview}

                  <Section icon={BookOpenText} className={WIZARD_DOCUMENT_SECTION_CLASS} title={tx("Условия договора", "Vertragsbedingungen")}>
                    <div className="wizard-contract-grid grid gap-x-3 gap-y-2 sm:grid-cols-2">
                      <Field label={tx("Начало действия договора", "Vertragsbeginn")} htmlFor="lead-contract-valid-from">
                        <Input
                          id="lead-contract-valid-from"
                          type="date"
                          required
                          className={inputClass}
                          value={contract ? contract.valid_from ?? "" : draft.contractValidFrom}
                          disabled={isBusy || !contractStartEditable(contract)}
                          onChange={(event) => {
                            if (contract) void saveContractStart(contract, event.target.value);
                            else patch("contractValidFrom", event.target.value);
                          }}
                        />
                      </Field>
                      <Field
                        label={tx("Граница согласования превышения бюджета", "Mehrkosten-Freigabegrenze")}
                        htmlFor={COST_THRESHOLD_ID}
                        error={costThresholdError}
                        errorId={`${COST_THRESHOLD_ID}-error`}
                      >
                        <div className="relative">
                          <Input
                            id={COST_THRESHOLD_ID}
                            name="cost_threshold"
                            inputMode="decimal"
                            aria-invalid={Boolean(costThresholdError)}
                            aria-describedby={costThresholdError ? `${COST_THRESHOLD_ID}-error` : undefined}
                            className={cn(inputClass, "pr-12 font-mono tabular-nums")}
                            placeholder="500,00"
                            value={draft.costThreshold}
                            onChange={(event) => patch("costThreshold", event.target.value)}
                          />
                          <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center font-mono text-xs text-muted-foreground">
                            €
                          </span>
                        </div>
                      </Field>
                    </div>
                  </Section>

                  <Section icon={ShieldCheck} className={WIZARD_DOCUMENT_SECTION_CLASS} title={tx("Согласия и доверенные лица", "Einwilligungen & Vertrauenspersonen")}>
                    {step1Portal.intake ? (
                      <div className="space-y-1 rounded-lg border border-border/50 bg-muted/20 px-3 py-2 text-xs">
                        <PortalInquiryConsentLine intake={step1Portal.intake} tx={tx} />
                        <PortalHealthConsentLine intake={step1Portal.intake} tx={tx} />
                      </div>
                    ) : null}
                    <PortalConsentChoiceView intake={step1Portal.intake} tx={tx} />
                    {/* Both consents in the client's form: no read-only pair and no note (owner 2026-11-30). */}
                    {cabinetConsents.privacy && cabinetConsents.healthcare ? null : <div className="space-y-1 rounded-lg border border-border/70 bg-muted/10 px-3 py-2">
                      {isRepeatIntake && (!privacyConsentGiven || !healthcareConsentGiven) ? (
                        <p data-testid="repeat-consent-note" className="pb-1 text-xs leading-5 text-amber-800">
                          {repeatConsentNote(privacyConsentGiven, healthcareConsentGiven, tx)}
                        </p>
                      ) : null}
                      <ToggleRow id={PRIVACY_CONSENT_ID} checked={privacyConsentGiven} disabled={isBusy || cabinetConsents.privacy} withDivider={false} onChange={(checked) => patch("privacyConsent", checked)} label={privacyConsentToggleLabel(cabinetConsents, tx)} />
                      <ToggleRow id={HEALTHCARE_CONSENT_ID} checked={healthcareConsentGiven} disabled={isBusy || cabinetConsents.healthcare || lead?.medical_fields_hidden === true} withDivider={false} onChange={(checked) => patch("healthcareConsent", checked)} label={healthcareConsentToggleLabel(cabinetConsents, tx)} />
                      {cabinetConsentsNote(cabinetConsents, tx) ? (
                        <StatusChip tone="info" className="wizard-notice w-fit max-w-full items-start whitespace-normal rounded-lg px-2.5 py-1.5" data-testid="cabinet-consents-note">
                          <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                          <span className="min-w-0 leading-5">{cabinetConsentsNote(cabinetConsents, tx)}</span>
                        </StatusChip>
                      ) : null}
                    </div>}
                    {(() => {
                      const peopleRows = mergeLeadPeople(
                        draft.trustedContacts,
                        cabinetPeople(step1Portal.intake?.trusted_persons, step1Portal.intake?.consent_form),
                      );
                      const storedCabinetPersons = step1Portal.intake?.trusted_persons ?? [];
                      const cabinetEdit = (person: CabinetPerson): CabinetPersonEditTarget | null => {
                        const index = storedCabinetPersons.findIndex((stored) => personNameKey(stored.name) === personNameKey(person.name));
                        return index >= 0 && leadId
                          ? {
                            leadId,
                            index,
                            stored: storedCabinetPersons[index],
                            onChanged: reloadStep1Portal,
                            onFullEdit: lead?.medical_fields_hidden === true ? undefined : () => setStaffPersonTarget({
                              kind: "edit",
                              index,
                              stored: storedCabinetPersons[index],
                              draft: trustedPersonDraftFromStored(storedCabinetPersons[index]),
                            }),
                          }
                          : null;
                      };
                      const canAddTrustedPerson = Boolean(leadId) && lead?.medical_fields_hidden !== true
                        && storedCabinetPersons.length < MAX_CONSENT_RECIPIENTS;
                      const formRecipients = consentFormRecipients(
                        step1Portal.intake?.consent_form,
                        draft.trustedContacts,
                        draftIsMinor,
                      );
                      const formRecipientKeys = new Set(formRecipients.names.map(personNameKey));
                      const inConsentForm = (name: string) => formRecipientKeys.has(personNameKey(name));
                      return (
                        <div className="space-y-2 rounded-xl border border-border/60 bg-card p-3" data-testid="lead-people">
                          <div className="flex flex-wrap items-center justify-between gap-3">
                            <div className="min-w-0">
                              <div className="flex flex-wrap items-center gap-2">
                                <AdminSectionTitle icon={Network} className="text-sm">
                                  {tx("Лица и учреждения", "Personen und Einrichtungen")}
                                </AdminSectionTitle>
                                <CountBadge>{peopleRows.length}</CountBadge>
                                {formRecipients.names.length > 0 ? (
                                  <StatusChip tone={formRecipients.source === "cabinet" ? "info" : "neutral"} className="whitespace-normal" data-testid="consent-form-source">
                                    <FileText aria-hidden="true" />
                                    <span className="min-w-0">
                                      {tx("Форма согласия", "Einverständniserklärung")} · {formRecipients.source === "cabinet"
                                        ? staffRecordedLabel(step1Portal.intake?.consent_form, tx) ?? tx("по выбору клиента в кабинете", "nach Wahl des Kunden im Kundenkabinett")
                                        : tx("контакты GMED — клиент в кабинете не выбирал", "Kontakte von GMED – keine Wahl im Kundenkabinett")}
                                    </span>
                                  </StatusChip>
                                ) : null}
                              </div>
                            </div>
                            <div className="flex flex-wrap items-center gap-2">
                              {/* One add for every person (owner 2026-11-30): the dialog's switch says whether the person receives information. */}
                              <Button type="button" variant="outline" size="sm" data-testid="lead-person-add" disabled={isBusy}
                                onClick={() => {
                                  if (canAddTrustedPerson) setStaffPersonTarget({ kind: "add", draft: blankRecipient() });
                                  else openNewTrustedContact();
                                }}>
                                <Plus aria-hidden="true" className="size-3.5" />
                                {tx("Добавить лицо", "Person hinzufügen")}
                              </Button>
                            </div>
                          </div>
                          {peopleRows.length === 0 ? (
                            <EmptyCell>
                              {tx("Лица и учреждения пока не добавлены", "Noch keine Personen oder Einrichtungen hinzugefügt")}
                            </EmptyCell>
                          ) : (
                            <ul aria-label={tx("Лица и учреждения", "Personen und Einrichtungen")} className="space-y-2">
                              {peopleRows.map((row) => {
                                const contact = row.contact;
                                if (!contact) {
                                  return row.cabinet ? <CabinetPersonRow key={row.key} person={row.cabinet} tx={tx} lang={lang} edit={cabinetEdit(row.cabinet)} recordedBy={staffRecordedLabel(step1Portal.intake?.disclosure, tx)} inConsentForm={inConsentForm(row.cabinet.name)} /> : null;
                                }
                                return (
                                  <li key={row.key} className="flex flex-wrap items-start gap-3 rounded-xl border border-border/60 bg-card p-3">
                                    <div className="min-w-0 flex-1">
                                      <div className="flex flex-wrap items-center gap-2">
                                        <UserRound aria-hidden="true" className="size-4 shrink-0 text-foreground" />
                                        <span className="min-w-0 break-words text-sm font-semibold text-foreground">{contact.name}</span>
                                        {contact.relation ? (
                                          <StatusChip className={PARENT_ROLE_CHIP_CLASS}>{trustedContactRelationLabel(contact.relation, tx)}</StatusChip>
                                        ) : null}
                                        {gwgDataContactIds.has(contact.id) ? (
                                          <StatusChip tone="info" data-testid="trusted-contact-gwg-badge">
                                            {tx("Представитель (GwG)", "Vertreter/in (GwG)")}
                                          </StatusChip>
                                        ) : null}
                                        {row.cabinet ? <CabinetRecipientBadge tx={tx} inConsentForm={inConsentForm(contact.name)} />
                                          : inConsentForm(contact.name) ? <ConsentFormBadge tx={tx} /> : null}
                                      </div>
                                      <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 text-xs text-foreground">
                                        {contact.birthDate ? <StatusChip tone="info"><CalendarDays aria-hidden="true" />{germanDocumentDate(contact.birthDate)}</StatusChip> : null}
                                        {contact.email ? <StatusChip tone="neutral" className="whitespace-normal text-foreground"><Mail aria-hidden="true" /><span className="min-w-0 break-all">{contact.email}</span></StatusChip> : null}
                                        {contact.phone ? <StatusChip tone="neutral" className="text-foreground"><Phone aria-hidden="true" />{contact.phone}</StatusChip> : null}
                                        {contact.address ? <span className="inline-flex min-w-0 items-start gap-1.5 text-sm"><MapPin aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" /><span className="break-words">{contact.address}</span></span> : null}
                                        {contact.scopeCodes?.length ? (
                                          <div className="flex w-full flex-wrap items-center gap-2" data-testid="trusted-contact-scope-summary">
                                            <span className="font-mono text-xs text-foreground/80">{tx("Объём информации:", "Auskunftsumfang:")}</span>
                                            {normalizeScopeCodes(contact.scopeCodes).map((code) => <StatusChip key={code} tone="info">{staffScopeSummary([code], lang === "de" ? "de" : "ru")}</StatusChip>)}
                                          </div>
                                        ) : null}
                                      </div>
                                      {row.cabinet ? (() => {
                                        const edit = cabinetEdit(row.cabinet);
                                        return (
                                          <div className="flex items-start gap-2">
                                            <div className="min-w-0 flex-1"><CabinetPersonDetails person={row.cabinet} tx={tx} lang={lang} /></div>
                                            {edit ? <div className="mt-2"><CabinetPersonActions target={edit} tx={tx} /></div> : null}
                                          </div>
                                        );
                                      })() : null}
                                      {serverContactError?.contactId === contact.id ? (
                                        <p role="alert" className="mt-1 text-xs font-medium text-destructive" data-testid="trusted-contact-server-error">
                                          {serverContactError.message}
                                        </p>
                                      ) : null}
                                    </div>
                                    <div className="flex shrink-0 items-center gap-1">
                                      {leadId && onNewRequestForPerson && !contact.relatedPatientId ? (
                                        <Button
                                          type="button"
                                          variant="outline"
                                          size="icon-sm"
                                          title={newRequestForPersonLabel(tx)}
                                          aria-label={`${newRequestForPersonLabel(tx)}: ${contact.name}`}
                                          data-testid="trusted-contact-new-request"
                                          disabled={isBusy}
                                          onClick={() => void flushLeadAutosaveRef.current().then(() => onNewRequestForPerson({ lead_id: leadId, contact_id: contact.id })).catch(showWizardError)}
                                        >
                                          <UserRoundPlus aria-hidden="true" className="size-3.5" />
                                        </Button>
                                      ) : null}
                                      {canAddTrustedPerson && !row.cabinet && !actsForLeadRelation(contact.relation) ? (
                                        <Button
                                          type="button"
                                          variant="ghost"
                                          size="sm"
                                          className="h-7 text-xs"
                                          data-testid="trusted-contact-to-person"
                                          disabled={isBusy}
                                          onClick={() => setStaffPersonTarget({ kind: "add", draft: trustedPersonDraftFromContact(contact), fromContact: contact })}
                                        >
                                          <UserRoundPlus aria-hidden="true" className="size-3.5" />
                                          {tx("В доверенные лица", "Als Vertrauensperson")}
                                        </Button>
                                      ) : null}
                                      {row.cabinet && !actsForLeadRelation(contact.relation) ? null : (
                                        <Button
                                          type="button"
                                          variant="ghost"
                                          size="icon-sm"
                                          title={tx("Редактировать контакт", "Kontakt bearbeiten")}
                                          aria-label={`${tx("Редактировать контакт", "Kontakt bearbeiten")}: ${contact.name}`}
                                          onClick={() => openTrustedContact(contact)}
                                        >
                                          <Pencil aria-hidden="true" className="size-3.5" />
                                        </Button>
                                      )}
                                      {gwgDataContactIds.has(contact.id) ? (
                                        <Button
                                          type="button"
                                          variant="ghost"
                                          size="sm"
                                          className="h-7 text-xs text-destructive hover:text-destructive"
                                          disabled={isBusy}
                                          aria-label={`${tx("Убрать данные GwG", "GwG-Angaben entfernen")}: ${contact.name}`}
                                          onClick={() => setGwgDataRemoval(contact)}
                                        >
                                          {busy === `remove-gwg-data-${contact.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
                                          {tx("Убрать данные GwG", "GwG-Angaben entfernen")}
                                        </Button>
                                      ) : null}
                                      <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon-sm"
                                        className="text-destructive hover:text-destructive"
                                        title={tx("Удалить контакт", "Kontakt entfernen")}
                                        aria-label={`${tx("Удалить контакт", "Kontakt entfernen")}: ${contact.name}`}
                                        disabled={isBusy}
                                        onClick={() => setTrustedContactRemoval(contact)}
                                      >
                                        <Trash2 aria-hidden="true" className="size-3.5" />
                                      </Button>
                                    </div>
                                  </li>
                                );
                              })}
                            </ul>
                          )}
                        </div>
                      );
                    })()}
                  </Section>

                  {(() => {
                    const hasValidLine = lines.some(validLine);
                    const fwOutdated = commercialDocuments.framework_contract.some((item) => item.is_latest_version && !wizardDocumentIsArchived(item) && item.terms_current === false);
                    const orderOutdated = commercialDocuments.single_order.length > 0 && (readinessChecks.get("order_document_generated") === false || commercialDocuments.single_order.some((item) => item.is_latest_version && !wizardDocumentIsArchived(item) && item.terms_current === false));
                    const kvOutdated = commercialDocuments.order_cost_estimate.length > 0 && (estimateDocumentOutdated || (isRepeatIntake && readinessChecks.get("order_cost_estimate_document_generated") === false));
                    const vksOutdated = commercialDocuments.cost_estimate.length > 0 && (lead?.readiness.blocking_reasons.includes(COST_ESTIMATE_OUTDATED_REASON) ?? false);
                    const fwSigned = contract?.status === "signed";
                    // The current KV signed on paper or electronically reads «Подписана» like the other rows (release QA 2026-11-30).
                    const kvSigned = Boolean(sortWizardDocumentsNewestFirst(commercialDocuments.order_cost_estimate)
                      .find((item) => item.is_latest_version && !wizardDocumentIsArchived(item))?.signed_at);
                    const dsgvoSigned = wizardDocuments.privacy_consents.some((item) => Boolean(item.signed_at));
                    const confSigned = wizardDocuments.confidentiality_release.some((item) => Boolean(item.signed_at));
                    const selfSigned = wizardDocuments.lead_self_disclosure.some((item) => Boolean(item.signed_at));
                    const gwgSigned = wizardDocuments.gwg_identification.some((item) => Boolean(item.signed_at));

                    const packRows: DocumentPackRow[] = [
                      {
                        id: "framework_contract",
                        anchorId: FRAMEWORK_DOCUMENT_ID,
                        title: tx("Рамочный договор", "Rahmenvertrag"),
                        required: true,
                        state: inheritedContract
                          ? "inherited"
                          : fwOutdated
                            ? "outdated"
                            : fwSigned
                              ? "signed"
                              : demoSignatureChecks.includes("contract_signed")
                                ? "demo"
                                : commercialDocuments.framework_contract.length > 0
                                  ? "current"
                                  : !hasValidLine
                                    ? "blocked"
                                    : "missing",
                        stateLabel: inheritedContract
                          ? tx("Действующий договор", "Bestehender Vertrag")
                          : fwOutdated
                            ? tx("Устарел", "Veraltet")
                            : fwSigned
                              ? tx("Подписан", "Unterzeichnet")
                              : demoSignatureChecks.includes("contract_signed")
                                ? tx("DEMO-подпись", "DEMO-Unterschrift")
                                : commercialDocuments.framework_contract.length > 0
                                  ? tx("Создан", "Erstellt")
                                  : tx("Не создан", "Nicht erstellt"),
                        note: inheritedContract ? (
                          <span>{tx("Используется подписанный договор", "Unterzeichneter Vertrag wird verwendet")}: {contract?.contract_number} · {tx("Бессрочный", "Unbefristet")}</span>
                        ) : !hasValidLine ? (
                          <span id="lead-framework-contract-needs-position" data-testid="lead-framework-contract-needs-position">
                            {tx("Договор создаётся после добавления хотя бы одной услуги в «Позиции заказа».", "Der Vertrag wird erstellt, sobald mindestens eine Leistung unter „Auftragspositionen“ erfasst ist.")}
                            <button
                              type="button"
                              className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                              onClick={() => openValidationIssue({ key: "contract-services", step: "order_docs", subtab: "services", message: "", fieldId: ORDER_SERVICE_SELECT_ID })}
                            >
                              {tx("К позициям заказа", "Zu den Auftragspositionen")}
                            </button>
                          </span>
                        ) : undefined,
                        documents: commercialDocuments.framework_contract,
                        action: leadConverted || inheritedContract ? null : (
                          <DocumentPackActionButton
                            busy={busy === "generate-framework_contract"}
                            disabled={isBusy || !hasValidLine}
                            primary={commercialDocuments.framework_contract.length === 0 && hasValidLine}
                            ariaDescribedBy={!hasValidLine ? "lead-framework-contract-needs-position" : undefined}
                            label={commercialDocuments.framework_contract.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                            onClick={() => void generateCommercialDocument("framework_contract")}
                          />
                        ),
                        details: (
                          <>
                            {inheritedContract ? (
                              <p className="text-sm">{tx("Используется подписанный договор", "Unterzeichneter Vertrag wird verwendet")}: {contract?.contract_number} · {tx("Бессрочный", "Unbefristet")}</p>
                            ) : (
                              <WizardDocumentRows
                                documents={commercialDocuments.framework_contract}
                                complianceKind="framework_contract"
                                showSignatureStatus={false}
                                emptyLabel=""
                                lang={lang}
                                busy={busy}
                                disabled={isBusy}
                                tx={tx}
                                onOpen={(document) => void openOrDownloadDocument(document)}
                                onDownload={(document) => void downloadDocument(document)}
                                onSign={(document) => void signContract(document.id)}
                                onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                                onChanged={() => { void refreshDocumentsState(); }}
                              />
                            )}
                            {renderCommercialDocumentError("framework_contract")}
                          </>
                        ),
                      },
                      {
                        id: "single_order",
                        anchorId: ORDER_DOCUMENT_ID,
                        title: tx("Документ заказа", "Einzelauftrag"),
                        required: true,
                        state: orderOutdated
                          ? "outdated"
                          : signedPatient
                            ? "signed"
                            : demoSignatureChecks.includes("order_signed_patient")
                              ? "demo"
                              : commercialDocuments.single_order.length > 0
                                ? "current"
                                : (!hasValidLine || orderDocumentPeriodIssues.length > 0)
                                  ? "blocked"
                                  : "missing",
                        stateLabel: orderOutdated
                          ? tx("Устарел", "Veraltet")
                          : signedPatient
                            ? tx("Подписан", "Unterzeichnet")
                            : demoSignatureChecks.includes("order_signed_patient")
                              ? tx("DEMO-подпись", "DEMO-Unterschrift")
                              : commercialDocuments.single_order.length > 0
                                ? tx("Создан", "Erstellt")
                                : tx("Не создан", "Nicht erstellt"),
                        note: !leadConverted && hasValidLine && orderDocumentPeriodIssues.length > 0 ? (
                          <span id="lead-order-document-needs-period" data-testid="lead-order-document-needs-period">
                            {tx("Сначала укажите начало и окончание программы — после подписи период нельзя изменить без новой подписи.", "Geben Sie zuerst Beginn und Ende des Programms an – nach der Unterschrift lässt sich der Zeitraum nur mit neuer Unterschrift ändern.")}
                            <button
                              type="button"
                              className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                              onClick={() => openValidationIssue(orderDocumentPeriodIssues[0])}
                            >
                              {tx("К периоду программы", "Zum Programmzeitraum")}
                            </button>
                          </span>
                        ) : !leadConverted && !hasValidLine ? (
                          <span id="lead-order-document-needs-services" data-testid="lead-order-document-needs-services">
                            {lines.length > 0
                              ? tx("Проверьте позиции заказа: нужна хотя бы одна услуга с описанием, количеством больше нуля, корректной ценой и НДС.", "Prüfen Sie die Auftragspositionen: Mindestens eine Leistung mit Beschreibung, Menge > 0 sowie gültigem Preis und Steuersatz ist erforderlich.")
                              : tx("Добавьте хотя бы одну услугу в «Позиции заказа».", "Fügen Sie mindestens eine Leistung unter „Auftragspositionen“ hinzu.")}
                            <button
                              type="button"
                              className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                              onClick={() => openValidationIssue({
                                key: "order-service",
                                step: draft.specialties.length === 0 && lines.length === 0 ? "request" : "order_docs",
                                subtab: draft.specialties.length === 0 && lines.length === 0 ? undefined : "services",
                                message: "",
                                fieldId: draft.specialties.length === 0 && lines.length === 0 ? SERVICE_SPECIALTIES_ID : ORDER_SERVICE_SELECT_ID,
                              })}
                            >
                              {draft.specialties.length === 0 && lines.length === 0 ? tx("К специализации", "Zur Fachrichtung") : tx("К позициям заказа", "Zu den Auftragspositionen")}
                            </button>
                          </span>
                        ) : undefined,
                        documents: commercialDocuments.single_order,
                        action: leadConverted ? null : (
                          <DocumentPackActionButton
                            busy={busy === "generate-single_order"}
                            disabled={isBusy || !hasValidLine || orderDocumentPeriodIssues.length > 0}
                            primary={commercialDocuments.single_order.length === 0 && hasValidLine && orderDocumentPeriodIssues.length === 0}
                            ariaDescribedBy={!hasValidLine ? "lead-order-document-needs-services" : orderDocumentPeriodIssues.length > 0 ? "lead-order-document-needs-period" : undefined}
                            label={commercialDocuments.single_order.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                            onClick={() => void generateCommercialDocument("single_order")}
                          />
                        ),
                        details: (
                          <>
                            <WizardDocumentRows
                              documents={commercialDocuments.single_order}
                              signBlockedReason={orderLinesUnsavedText}
                              emptyLabel=""
                              lang={lang}
                              busy={busy}
                              disabled={isBusy}
                              tx={tx}
                              onOpen={(document) => void openOrDownloadDocument(document)}
                              onDownload={(document) => void downloadDocument(document)}
                              onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                              onChanged={() => { void refreshDocumentsState(); }}
                              renderPaperSignature={(document) => (
                                document.id === orderClientSignature.documentToSign?.id && !demoSignatureChecks.includes("order_signed_patient")
                                  ? renderOrderPaperSignature(document, "xs")
                                  : null
                              )}
                            />
                            {!agencyOrderConfirmationBlocked(signedPatient, signedAgency) && !demoSignatureChecks.includes("order_signed_agency") ? (
                              <div className="px-2.5" data-testid="lead-order-agency-confirmation-docs">
                                {renderAgencyOrderConfirmation(false)}
                              </div>
                            ) : null}
                            {commercialDocuments.single_order.length > 0 && readinessChecks.get("order_document_generated") === false ? (
                              <Banner tone="warning">{tx("Заказ изменён. Создайте актуальную версию документа и подтвердите подписи заново.", "Der Auftrag wurde geändert. Erstellen Sie die aktuelle Dokumentversion und bestätigen Sie die Unterschriften erneut.")}</Banner>
                            ) : null}
                            {renderCommercialDocumentError("single_order")}
                          </>
                        ),
                      },
                      {
                        id: "order_cost_estimate",
                        anchorId: ORDER_COST_ESTIMATE_DOCUMENT_ID,
                        title: tx("Смета к заказу (KV)", "Kostenvoranschlag zum Einzelauftrag"),
                        required: true,
                        state: kvOutdated
                          ? "outdated"
                          : kvSigned
                            ? "signed"
                            : commercialDocuments.order_cost_estimate.length > 0
                              ? "current"
                              : !hasValidLine
                                ? "blocked"
                                : "missing",
                        stateLabel: kvOutdated
                          ? tx("Устарела", "Veraltet")
                          : kvSigned
                            ? tx("Подписана", "Unterzeichnet")
                            : commercialDocuments.order_cost_estimate.length > 0
                              ? tx("Создана", "Erstellt")
                              : tx("Не создана", "Nicht erstellt"),
                        note: commercialDocuments.order_cost_estimate.length === 0 ? (
                          <span data-testid="lead-order-estimate-not-created">
                            {tx("Смета к заказу ещё не создана.", "Kostenvoranschlag zum Einzelauftrag wurde noch nicht erstellt.")}
                          </span>
                        ) : undefined,
                        documents: commercialDocuments.order_cost_estimate,
                        action: leadConverted ? null : (
                          <DocumentPackActionButton
                            busy={busy === "generate-order_cost_estimate"}
                            disabled={isBusy || !hasValidLine}
                            primary={commercialDocuments.order_cost_estimate.length === 0 && hasValidLine}
                            label={commercialDocuments.order_cost_estimate.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                            onClick={() => void generateCommercialDocument("order_cost_estimate")}
                          />
                        ),
                        details: (
                          <>
                            <WizardDocumentRows
                              documents={commercialDocuments.order_cost_estimate}
                              signBlockedReason={orderLinesUnsavedText}
                              emptyLabel=""
                              lang={lang}
                              busy={busy}
                              disabled={isBusy}
                              tx={tx}
                              onOpen={(document) => void openOrDownloadDocument(document)}
                              onDownload={(document) => void downloadDocument(document)}
                              onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                              onChanged={() => { void refreshDocumentsState(); }}
                              renderPaperSignature={(document) => (
                                estimateStep === "sign" && document.id === estimateDocument?.id
                                  ? renderEstimatePaperSignature(document, tx("Подписано на бумаге", "Auf Papier unterschrieben"), "xs")
                                  : null
                              )}
                            />
                            {isRepeatIntake && commercialDocuments.order_cost_estimate.length > 0 && readinessChecks.get("order_cost_estimate_document_generated") === false ? (
                              <Banner tone="warning">{tx("Смета к заказу устарела. Создайте актуальную версию.", "Der Kostenvoranschlag zum Auftrag ist veraltet. Erstellen Sie eine aktuelle Version.")}</Banner>
                            ) : null}
                            {renderCommercialDocumentError("order_cost_estimate")}
                          </>
                        ),
                      },
                      {
                        id: "cost_estimate",
                        anchorId: COST_ESTIMATE_DOCUMENT_ID,
                        title: tx("Предварительный расчёт медицинских расходов (VKS)", "Vorläufige medizinische Kostenkalkulation"),
                        required: true,
                        state: vksOutdated
                          ? "outdated"
                          : commercialDocuments.cost_estimate.length > 0
                            ? "current"
                            : costEstimateStatus !== "ready"
                              ? "blocked"
                              : "missing",
                        stateLabel: vksOutdated
                          ? tx("Устарел", "Veraltet")
                          : commercialDocuments.cost_estimate.length > 0
                            ? tx("Создан", "Erstellt")
                            : tx("Не создан", "Nicht erstellt"),
                        note: costEstimateHint ? (
                          <span id={`${COST_ESTIMATE_DOCUMENT_ID}-hint`}>
                            {costEstimateHint}
                            {costEstimateStatus !== "loading" ? (
                              <button
                                type="button"
                                className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                                onClick={() => openReadinessReason(COST_ESTIMATE_WORK_TYPES_REASON)}
                              >
                                {tx("Перейти к видам работ", "Zu den Leistungsarten")}
                              </button>
                            ) : null}
                          </span>
                        ) : undefined,
                        documents: commercialDocuments.cost_estimate,
                        action: leadConverted ? null : (
                          <DocumentPackActionButton
                            busy={busy === "generate-cost_estimate"}
                            disabled={isBusy || costEstimateStatus !== "ready"}
                            ariaDescribedBy={costEstimateHint ? `${COST_ESTIMATE_DOCUMENT_ID}-hint` : undefined}
                            label={commercialDocuments.cost_estimate.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                            onClick={() => void generateCommercialDocument("cost_estimate")}
                          />
                        ),
                        details: (
                          <>
                            <WizardDocumentRows
                              documents={commercialDocuments.cost_estimate}
                              emptyLabel=""
                              lang={lang}
                              busy={busy}
                              disabled={isBusy}
                              tx={tx}
                              onOpen={(document) => void openOrDownloadDocument(document)}
                              onDownload={(document) => void downloadDocument(document)}
                              onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                              onChanged={() => { void refreshDocumentsState(); }}
                            />
                            {vksOutdated ? (
                              <Banner tone="warning">
                                {tx(
                                  "Предварительный расчёт не отражает выбранные медицинские виды работ. Создайте новую версию.",
                                  "Die vorläufige Kostenkalkulation enthält die gewählten medizinischen Leistungsarten nicht. Erstellen Sie eine neue Version.",
                                )}
                              </Banner>
                            ) : null}
                            {renderCommercialDocumentError("cost_estimate")}
                          </>
                        ),
                      },
                      {
                        id: "privacy_consents",
                        anchorId: PRIVACY_DOCUMENT_ID,
                        title: draftIsMinor
                          ? tx("Согласие на передачу данных ребёнка и освобождение от тайны", "Einverständniserklärung (Kind)")
                          : tx("Согласие на использование и передачу персональных и медицинских данных", "Einverständniserklärung zur Datenübermittlung"),
                        required: true,
                        state: dsgvoSigned
                          ? "signed"
                          : demoSignatureChecks.includes("dsgvo_signed")
                            ? "demo"
                            : wizardDocuments.privacy_consents.length > 0
                              ? "current"
                              : "missing",
                        stateLabel: dsgvoSigned
                          ? tx("Подписано", "Unterzeichnet")
                          : demoSignatureChecks.includes("dsgvo_signed")
                            ? tx("DEMO-подпись", "DEMO-Unterschrift")
                            : wizardDocuments.privacy_consents.length > 0
                              ? tx("Создано", "Erstellt")
                              : tx("Не создано", "Nicht erstellt"),
                        documents: wizardDocuments.privacy_consents,
                        action: leadConverted ? null : (
                          <DocumentPackActionButton
                            busy={busy === "generate-privacy_consents"}
                            disabled={isBusy}
                            label={wizardDocuments.privacy_consents.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                            onClick={() => void generateLeadComplianceDocument("privacy_consents")}
                          />
                        ),
                        details: (
                          <WizardDocumentRows
                            documents={wizardDocuments.privacy_consents}
                            complianceKind="dsgvo"
                            emptyLabel=""
                            lang={lang}
                            busy={busy}
                            disabled={isBusy}
                            tx={tx}
                            onOpen={(document) => void openOrDownloadDocument(document)}
                            onDownload={(document) => void downloadDocument(document)}
                            onSign={(document, kind) => void signDocument(document.id, kind)}
                            onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                            onChanged={() => { void refreshDocumentsState(); }}
                          />
                        ),
                      },
                    ];

                    if (!draftIsMinor || wizardDocuments.confidentiality_release.length > 0) {
                      packRows.push({
                        id: "confidentiality_release",
                        anchorId: CONFIDENTIALITY_RELEASE_ID,
                        title: tx("Освобождение от медицинской тайны", "Schweigepflichtsentbindung"),
                        required: !draftIsMinor,
                        state: confSigned
                          ? "signed"
                          : demoSignatureChecks.includes("confidentiality_release_signed")
                            ? "demo"
                            : wizardDocuments.confidentiality_release.length > 0
                              ? "current"
                              : "missing",
                        stateLabel: confSigned
                          ? tx("Подписано", "Unterzeichnet")
                          : demoSignatureChecks.includes("confidentiality_release_signed")
                            ? tx("DEMO-подпись", "DEMO-Unterschrift")
                            : wizardDocuments.confidentiality_release.length > 0
                              ? tx("Создано", "Erstellt")
                              : tx("Не создано", "Nicht erstellt"),
                        note: (
                          <span data-testid="lead-wizard-confidentiality-release-note">
                            {draftIsMinor
                              ? tx("Для несовершеннолетнего освобождение от тайны входит в согласие для ребёнка выше.", "Bei Minderjährigen ist die Schweigepflichtsentbindung Teil der Einverständniserklärung für das Kind oben.")
                              : tx("Разрешение врачам и клиникам раскрывать сведения, составляющие медицинскую тайну.", "Entbindung der behandelnden Ärzte und Kliniken von der Schweigepflicht.")}
                          </span>
                        ),
                        documents: wizardDocuments.confidentiality_release,
                        action: leadConverted || draftIsMinor ? null : (
                          <DocumentPackActionButton
                            busy={busy === "generate-confidentiality_release"}
                            disabled={isBusy}
                            label={wizardDocuments.confidentiality_release.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                            onClick={() => void generateLeadComplianceDocument("confidentiality_release")}
                          />
                        ),
                        details: (
                          <WizardDocumentRows
                            documents={wizardDocuments.confidentiality_release}
                            complianceKind="confidentiality_release"
                            emptyLabel=""
                            lang={lang}
                            busy={busy}
                            disabled={isBusy}
                            tx={tx}
                            onOpen={(document) => void openOrDownloadDocument(document)}
                            onDownload={(document) => void downloadDocument(document)}
                            onSign={(document, kind) => void signDocument(document.id, kind)}
                            onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                            onChanged={() => { void refreshDocumentsState(); }}
                          />
                        ),
                      });
                    }

                    if (leadId) {
                      packRows.push({
                        id: "lead_self_disclosure",
                        anchorId: SELF_DISCLOSURE_SECTION_ID,
                        testId: "lead-wizard-self-disclosure-section",
                        dataAttrs: {
                          "data-available": leadRequestSent ? "true" : "false",
                          "data-requirement": selfDisclosureRequirement ?? undefined,
                        },
                        title: tx("Анкета пациента", "Patientenformular"),
                        required: selfDisclosureRequirement === "required",
                        state: selfSigned
                          ? "signed"
                          : wizardDocuments.lead_self_disclosure.length > 0
                            ? "current"
                            : !leadRequestSent
                              ? "waiting"
                              : selfDisclosureRequirement === "required"
                                ? "missing"
                                : "optional",
                        stateLabel: selfSigned
                          ? tx("Подписана", "Unterzeichnet")
                          : wizardDocuments.lead_self_disclosure.length > 0
                            ? tx("Создана", "Erstellt")
                            : !leadRequestSent
                              ? tx("Ожидает отправки анкеты", "Wartet auf Formular")
                              : tx("Не создана", "Nicht erstellt"),
                        note: (
                          <div className="space-y-1.5">
                            {selfDisclosureRequirement ? (
                              <StatusChip
                                tone={selfDisclosureRequirement === "required" ? "info" : "neutral"}
                                className="w-fit"
                                data-testid="lead-wizard-self-disclosure-requirement"
                              >
                                {leadSelfDisclosureRequirementLabel(selfDisclosureRequirement, tx)}
                              </StatusChip>
                            ) : null}
                            <p data-testid="lead-wizard-self-disclosure-source">{leadFormSourceNote}</p>
                            {leadFormUnavailableHint ? (
                              <StatusChip tone="warning" className="wizard-notice w-fit max-w-full items-start whitespace-normal rounded-lg px-2.5 py-1.5" data-testid="lead-wizard-self-disclosure-hint">
                                <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                                <span>{leadFormUnavailableHint}</span>
                              </StatusChip>
                            ) : null}
                          </div>
                        ),
                        documents: wizardDocuments.lead_self_disclosure,
                        action: leadConverted ? null : (
                          <DocumentPackActionButton
                            busy={busy === `generate-${LEAD_SELF_DISCLOSURE_TEMPLATE}`}
                            disabled={isBusy || !leadRequestSent}
                            title={leadFormUnavailableHint ?? undefined}
                            label={wizardDocuments.lead_self_disclosure.length > 0 ? tx("Создать новую версию", "Neue Version erstellen") : tx("Создать документ", "Dokument erstellen")}
                            onClick={() => void generateLeadComplianceDocument(LEAD_SELF_DISCLOSURE_TEMPLATE)}
                          />
                        ),
                        details: (
                          <WizardDocumentRows
                            documents={wizardDocuments.lead_self_disclosure}
                            complianceKind="other"
                            emptyLabel=""
                            lang={lang}
                            busy={busy}
                            disabled={isBusy}
                            tx={tx}
                            onOpen={(document) => void openOrDownloadDocument(document)}
                            onDownload={(document) => void downloadDocument(document)}
                            onSign={(document, kind) => void signDocument(document.id, kind)}
                            onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                            onChanged={() => { void refreshDocumentsState(); }}
                          />
                        ),
                      });

                      packRows.push({
                        id: "gwg_identification",
                        anchorId: GWG_SHEETS_SECTION_ID,
                        title: gwgSheets.payerIsOrganisation
                          ? tx("Листы идентификации по GwG", "Dokumentationsbögen (GwG)")
                          : tx("Лист идентификации по GwG", "Dokumentationsbogen natürliche Personen (GwG)"),
                        required: true,
                        state: gwgSigned
                          ? "signed"
                          : wizardDocuments.gwg_identification.length > 0
                            ? "current"
                            : "missing",
                        stateLabel: gwgSigned
                          ? tx("Подписан", "Unterzeichnet")
                          : wizardDocuments.gwg_identification.length > 0
                            ? tx("Создан", "Erstellt")
                            : tx("Не создан", "Nicht erstellt"),
                        documents: wizardDocuments.gwg_identification,
                        action: leadConverted ? null : (
                          <LeadGwgSheetActions
                            plan={gwgSheets}
                            documents={wizardDocuments.gwg_identification}
                            busy={busy}
                            disabled={isBusy}
                            tx={tx}
                            onGenerate={(button) => void generateGwgIdentificationSheet(button)}
                          />
                        ),
                        details: (
                          <WizardDocumentRows
                            documents={wizardDocuments.gwg_identification}
                            complianceKind="other"
                            emptyLabel=""
                            lang={lang}
                            busy={busy}
                            disabled={isBusy}
                            tx={tx}
                            onOpen={(document) => void openOrDownloadDocument(document)}
                            onDownload={(document) => void downloadDocument(document)}
                            onSign={(document, kind) => void signDocument(document.id, kind)}
                            onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                            onChanged={() => { void refreshDocumentsState(); }}
                          />
                        ),
                      });
                    }

                    if (costAssumptionDocuments.length > 0 || payerSigningDocuments.length > 0) {
                      const payerRowState = signedDocumentsRowState([...costAssumptionDocuments, ...payerSigningDocuments]);
                      packRows.push({
                        id: "payer_documents",
                        testId: "lead-wizard-payer-documents-row",
                        title: tx("Документы плательщика", "Unterlagen des Zahlers"),
                        required: false,
                        state: payerRowState === "signed" ? "signed" : "current",
                        stateLabel: payerRowState === "signed" ? tx("Подписаны", "Unterzeichnet") : tx("Созданы", "Erstellt"),
                        documents: [...costAssumptionDocuments, ...payerSigningDocuments],
                        details: (
                          <>
                            <WizardDocumentRows
                              documents={costAssumptionDocuments}
                              complianceKind="cost_coverage_declaration"
                              emptyLabel=""
                              lang={lang}
                              busy={busy}
                              disabled={isBusy}
                              tx={tx}
                              onOpen={(document) => void openOrDownloadDocument(document)}
                              onDownload={(document) => void downloadDocument(document)}
                              onSign={(document, kind) => void signDocument(document.id, kind)}
                              onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                              onChanged={() => { void reloadPayer(); void refreshDocumentsState(); }}
                            />
                            <WizardDocumentRows
                              documents={payerSigningDocuments}
                              complianceKind="other"
                              emptyLabel=""
                              lang={lang}
                              busy={busy}
                              disabled={isBusy}
                              tx={tx}
                              onOpen={(document) => void openOrDownloadDocument(document)}
                              onDownload={(document) => void downloadDocument(document)}
                              onSign={canEditPayerLink ? (document, kind) => void signDocument(document.id, kind) : undefined}
                              onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                              onChanged={() => { void reloadPayer(); void refreshDocumentsState(); }}
                            />
                          </>
                        ),
                      });
                    }

                    if (wizardDocuments.enhanced_due_diligence.length > 0) {
                      packRows.push({
                        id: "enhanced_due_diligence",
                        testId: "lead-wizard-enhanced-check-row",
                        title: enhancedCheckTitle(tx),
                        required: amlRequired,
                        state: amlSigned ? "signed" : "current",
                        stateLabel: amlSigned ? tx("Подписан", "Unterzeichnet") : tx("Создан", "Erstellt"),
                        documents: wizardDocuments.enhanced_due_diligence,
                        details: (
                          <WizardDocumentRows
                            documents={wizardDocuments.enhanced_due_diligence}
                            complianceKind="enhanced_due_diligence"
                            emptyLabel=""
                            lang={lang}
                            busy={busy}
                            disabled={isBusy}
                            tx={tx}
                            onOpen={(document) => void openOrDownloadDocument(document)}
                            onDownload={(document) => void downloadDocument(document)}
                            onSign={(document, kind) => void signDocument(document.id, kind)}
                            onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                            onChanged={() => { void refreshDocumentsState(); }}
                          />
                        ),
                      });
                    }

                    packRows.push({
                      id: "privacy_information",
                      title: tx("Информационный лист о защите персональных данных", "Informationsblatt zum Datenschutz"),
                      required: false,
                      state: wizardDocuments.privacy_information.length > 0 ? "current" : "optional",
                      stateLabel: wizardDocuments.privacy_information.length > 0
                        ? tx("Создан", "Erstellt")
                        : tx("Необязательно", "Optional"),
                      documents: wizardDocuments.privacy_information,
                      action: leadConverted ? null : (
                        <DocumentPackActionButton
                          busy={busy === "generate-privacy_information"}
                          disabled={isBusy}
                          label={wizardDocuments.privacy_information.length > 0 ? tx("Новая версия", "Neue Version") : tx("Создать", "Erstellen")}
                          onClick={() => void generateLeadComplianceDocument("privacy_information")}
                        />
                      ),
                      details: (
                        <WizardDocumentRows
                          documents={wizardDocuments.privacy_information}
                          emptyLabel=""
                          lang={lang}
                          busy={busy}
                          disabled={isBusy}
                          tx={tx}
                          onOpen={(document) => void openOrDownloadDocument(document)}
                          onDownload={(document) => void downloadDocument(document)}
                          onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                          onChanged={() => { void refreshDocumentsState(); }}
                        />
                      ),
                    });

                    // Everything signed on paper: the same button re-signs the paper copies electronically.
                    const packageHasUnsigned = documents.some((item) => item.is_latest_version && inLeadIntakeSigningPackage(item)
                      && !wizardDocumentIsArchived(item) && item.terms_current !== false && !item.signed_at);
                    return <WizardDocumentsPackTable rows={packRows} tx={tx} headerAccessory={leadId && !leadConverted ? (
                      <LeadSigningPackageSendButton
                        leadId={leadId}
                        paperCopies={!packageHasUnsigned}
                        contractDocument={inheritedContract ? null : sortWizardDocumentsNewestFirst(commercialDocuments.framework_contract)[0] ?? null}
                        orderDocument={sortWizardDocumentsNewestFirst(commercialDocuments.single_order)[0] ?? null}
                        outdatedDocumentIds={documents.filter((item) => item.terms_current === false).map((item) => item.id)}
                        onDone={() => { void refreshDocumentsState(); }}
                      />
                    ) : undefined} />;
                  })()}

                  {leadId && !leadConverted ? (
                    <LeadTemplateDocument
                      leadId={leadId}
                      lang={lang}
                      disabled={isBusy}
                      onGenerated={() => { void refreshDocumentsState(); }}
                    />
                  ) : null}

                  {supplementaryDocuments.length > 0 ? (
                    <WizardCollapsibleCard
                      title={tx("Другие документы", "Weitere Dokumente")}
                      badge={<CountBadge>{supplementaryDocuments.length}</CountBadge>}
                      defaultOpen={false}
                    >
                      <WizardDocumentRows
                        documents={supplementaryDocuments}
                        emptyLabel=""
                        lang={lang}
                        busy={busy}
                        disabled={isBusy}
                        tx={tx}
                        onOpen={(document) => void openOrDownloadDocument(document)}
                        onDownload={(document) => void downloadDocument(document)}
                        onDelete={(document) => { setDeleteError(""); setDeleteReason(""); setDeleteDocument(document); }}
                        onChanged={() => { void refreshDocumentsState(); }}
                      />
                    </WizardCollapsibleCard>
                  ) : null}
                </fieldset>
              )}
            </section>
          ) : null}

          {lead && step === "signing_release" ? (
            <section className="min-w-0 space-y-2.5">
              {leadId ? (
                <LeadPayerPapersHint
                  leadId={leadId}
                  tx={tx}
                  predate={payer.data?.status?.identification?.papers_predate_payer ?? false}
                />
              ) : null}

              {(() => {
                // Step 5 is the final check only: every signature and document is
                // worked on in step 4's «Комплект документов» (owner 2026-11-30).
                const payerRequired = Boolean(payer.data?.status.cost_assumption.required);
                const payerSigned = Boolean(payer.data?.status.cost_assumption.signed);
                const clientDemo = demoSignatureChecks.includes("order_signed_patient");
                const payerDemo = demoSignatureChecks.includes("cost_assumption_signed");
                const agencyDemo = demoSignatureChecks.includes("order_signed_agency");
                // GMED may sign when the server says so (`agency_may_sign`, 409 otherwise).
                const agencyMaySign = payerSignatureSequence(payer.data?.status).agency !== "blocked";
                const openDocumentRow = (fieldId: string) => openValidationIssue({ key: `release-${fieldId}`, step: "order_docs", subtab: "docs", message: "", fieldId });
                const signatureItems: ReleaseSignatureItem[] = [
                  {
                    key: "client",
                    label: signedPatient
                      ? tx("Клиент подписал заказ", "Kunde hat den Auftrag unterzeichnet")
                      : clientDemo
                        ? tx("DEV · Клиент подписал тестовый заказ", "DEV · Kunde hat den Testauftrag unterzeichnet")
                        : tx("Ожидается подпись клиента", "Unterschrift des Kunden ausstehend"),
                    state: signedPatient ? "done" : clientDemo ? "demo" : "pending",
                    onOpen: () => openDocumentRow(ORDER_DOCUMENT_ID),
                  },
                  ...(payerRequired ? [{
                    key: "payer" as const,
                    label: payerSigned
                      ? tx("Плательщик подписал заявление о принятии расходов", "Zahler/in hat unterschrieben")
                      : payerDemo
                        ? tx("DEV · Тестовая подпись плательщика", "DEV · Testunterschrift der zahlenden Person")
                        : tx("Ожидается заявление о принятии расходов", "Unterschrift der zahlenden Person ausstehend"),
                    state: payerSigned ? "done" as const : payerDemo ? "demo" as const : "pending" as const,
                    onOpen: () => openValidationIssue({ key: "release-payer-signature", step: "signing_release", message: "", fieldId: WIZARD_ANCHOR_IDS.payerSigningFlow }),
                  }] : []),
                  {
                    key: "agency",
                    label: signedAgency
                      ? tx("GMED подписал заказ", "GMED hat den Auftrag unterzeichnet")
                      : agencyDemo
                        ? tx("DEV · GMED подписал тестовый заказ", "DEV · GMED hat den Testauftrag unterzeichnet")
                        : agencyMaySign
                          ? tx("GMED: можно подписывать", "GMED: Unterschrift möglich")
                          : tx("GMED: подпись пока недоступна", "GMED: Unterschrift noch gesperrt"),
                    state: signedAgency ? "done" : agencyDemo ? "demo" : agencyMaySign ? "pending" : "blocked",
                    onOpen: () => openDocumentRow(ORDER_DOCUMENT_ID),
                  },
                ];
                const contractDocument = inheritedContract ? null : sortWizardDocumentsNewestFirst(commercialDocuments.framework_contract)[0] ?? null;
                const orderDocument = sortWizardDocumentsNewestFirst(commercialDocuments.single_order)[0] ?? null;
                const packageSource = (contractDocument && !contractDocument.signed_at ? contractDocument : null)
                  ?? (orderDocument && !orderDocument.signed_at ? orderDocument : null)
                  ?? contractDocument
                  ?? orderDocument;
                const missingGroups = leadConverted ? [] : STEPS.flatMap((candidate) => {
                  const reasons = openBlockingReasons.filter((reason) => readinessReasonStep(reason) === candidate.id);
                  const quoteMissing = candidate.id === "order_docs" && !quoteAndPrepaymentReady
                    && !lead.readiness.blocking_reasons.some((reason) => ["Quote is not accepted", "Required prepayment is not complete"].includes(reason));
                  const stepPeriodIssues = periodIssues.filter((issue) => issue.step === candidate.id);
                  const status = wizardStepStatuses[candidate.id];
                  const stepOpen = lead.readiness.steps.length > 0 && candidate.id !== "signing_release"
                    && status.kind !== "done" && status.kind !== "optional";
                  if (!reasons.length && !quoteMissing && !stepPeriodIssues.length && !stepOpen) return [];
                  return [{ candidate, status, reasons, quoteMissing, stepPeriodIssues }];
                });
                return (
                  <Section icon={isRepeatIntake ? CircleCheckBig : ClipboardPlus} title={isRepeatIntake ? tx("Завершение обращения", "Anfrage abschließen") : tx("Создание пациента", "Patient anlegen")}>
                    <div id={WIZARD_ANCHOR_IDS.signingPackage} tabIndex={-1} className="space-y-3 focus:outline-none">
                      <WizardReleaseSignatures
                        items={signatureItems}
                        packageDocumentId={packageSource?.id}
                        disabled={isBusy}
                        tx={tx}
                        onOpenPackage={packageSource ? () => openDocumentRow(packageSource.id === contractDocument?.id ? FRAMEWORK_DOCUMENT_ID : ORDER_DOCUMENT_ID) : undefined}
                      />
                      {missingGroups.length > 0 ? (
                        <div className="space-y-2">
                          <div className="text-sm font-medium text-foreground">
                            {tx("Что осталось заполнить", "Was noch fehlt")}{completionBlockerCount > 0 ? `: ${completionBlockerCount}` : ""}
                          </div>
                          <div data-testid="completion-blockers" className="wizard-review-list space-y-2">
                            {missingGroups.map(({ candidate, status, reasons, quoteMissing, stepPeriodIssues }) => (
                              <div key={candidate.id}>
                                <button
                                  type="button"
                                  className="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none"
                                  disabled={isBusy || candidate.id === step}
                                  onClick={() => navigateToStep(candidate.id)}
                                >
                                  <span className="min-w-0 text-sm font-medium text-foreground [overflow-wrap:anywhere]">{readinessStepLabel(candidate.id, tx, isRepeatIntake)}</span>
                                  <span className="inline-flex shrink-0 items-center gap-2">
                                    <StateMark
                                      done={false}
                                      label={status.kind === "waiting" ? status.srLabel : tx("Не завершено", "Noch offen")}
                                    />
                                    {candidate.id === step ? null : <ArrowRight aria-hidden="true" className="size-3.5 text-muted-foreground" />}
                                  </span>
                                </button>
                                {reasons.length > 0 || stepPeriodIssues.length > 0 || quoteMissing ? (
                                  <ul className="mt-1 list-disc space-y-1 pl-7 text-xs leading-5">
                                    {reasons.map((reason) => (
                                      <li key={reason}>
                                        <button
                                          type="button"
                                          className="block text-left underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                                          disabled={isBusy}
                                          onClick={() => openReadinessReason(reason)}
                                        >
                                          {readinessReasonText(reason, tx, draftIsMinor, lead.readiness, commercialDocuments.order_cost_estimate.length > 0)}
                                        </button>
                                      </li>
                                    ))}
                                    {stepPeriodIssues.map((issue) => (
                                      <li key={issue.key}>
                                        <button type="button" className="block text-left underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" disabled={isBusy} onClick={() => openValidationIssue(issue)} data-testid={`completion-blocker-${issue.key}`}>
                                          {issue.message}
                                        </button>
                                      </li>
                                    ))}
                                    {quoteMissing ? (
                                      <li>
                                        <button type="button" className="block text-left underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" disabled={isBusy} onClick={() => openReadinessReason("Quote is not accepted")}>
                                          {quoteStateLabel}
                                        </button>
                                      </li>
                                    ) : null}
                                  </ul>
                                ) : null}
                              </div>
                            ))}
                          </div>
                        </div>
                      ) : leadConverted || !conversionReady ? null : (
                        <StatusChip tone="success" className="w-fit" data-testid="lead-release-ready">
                          <Check aria-hidden="true" />
                          {tx("Готово", "Bereit")}
                        </StatusChip>
                      )}
                    </div>
                  </Section>
                );
              })()}

              {renderPayerSignatureFlow(true)}
              {leadConverted ? null : (
                <label className="flex max-w-5xl items-start gap-2 rounded-lg border border-border bg-card px-3 py-2">
                  <input
                    type="checkbox"
                    className={cn(checkboxClass, "mt-0.5")}
                    checked={conversionConfirmed}
                    disabled={isBusy}
                    onChange={(event) => setConversionConfirmed(event.target.checked)}
                  />
                  <span className="text-sm leading-5 text-foreground">
                    {isRepeatIntake ? tx(
                      "Я проверил данные повторного обращения.",
                      "Ich habe die erneute Anfrage geprüft.",
                    ) : tx(
                      "Я проверил данные обращения и подтверждаю, что пациента можно создать.",
                      "Ich habe die Angaben geprüft und bestätige, dass der Patient angelegt werden kann.",
                    )}
                  </span>
                </label>
              )}
            </section>
          ) : null}
          </ReadOnlyScope>
          </PortalMarkerKindsContext.Provider>
          </ClientFormEditContext.Provider>
          </fieldset>
        </main>
        {draft ? (
          <footer className="lead-wizard-footer shrink-0 border-t border-border bg-card px-4 py-2 sm:py-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:px-5">
            {error || autosaveStatus === "error" ? (
              <div role="alert" className="mb-2 flex max-h-20 items-start sm:mb-3 sm:max-h-28 gap-2 overflow-y-auto rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive">
                <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <div className="min-w-0 flex-1">
                  {autosaveStatus === "error" ? (
                    <>
                      <p className="font-medium">{tx("Изменения не сохранены", "Änderungen nicht gespeichert")}</p>
                      {autosaveError || error ? <p className="mt-0.5">{autosaveError || error}</p> : null}
                      {/* QA C3-03: the user reads the translated text; the request and
                          the server's own words stay folded for support. */}
                      {autosaveErrorDetail ? (
                        <details data-testid="lead-autosave-error-detail" className="mt-1 text-[10px] opacity-70">
                          <summary className="cursor-pointer select-none">
                            {tx("Подробности для поддержки", "Details für den Support")}
                          </summary>
                          <p className="mt-0.5 break-all font-mono">{autosaveErrorDetail}</p>
                        </details>
                      ) : null}
                    </>
                  ) : error}
                  {existingParentPatientId ? <StaffLink to={`/patients/${encodeURIComponent(existingParentPatientId)}`} className={cn(buttonVariants({ variant: "outline", size: "sm" }), "mt-2")} onClick={() => onOpenChange(false)}>{tx("Открыть пациента", "Patientenakte öffnen")}</StaffLink> : null}
                </div>
                {autosaveStatus === "error" ? (
                  <Button type="button" variant="default" size="xs" disabled={isBusy || loading} onClick={() => void save()}>
                    <RefreshCw aria-hidden="true" className="size-3" />
                    {tx("Повторить", "Erneut versuchen")}
                  </Button>
                ) : null}
              </div>
            ) : null}
            {step === "order_docs" && visibleCommercialSaveFeedback ? (
              <div role={visibleCommercialSaveFeedback.tone === "error" ? "alert" : "status"} className="mb-2 max-h-20 overflow-y-auto text-xs sm:mb-3 sm:max-h-28">
                <div className={cn("rounded-lg border px-3 py-2", visibleCommercialSaveFeedback.tone === "error" ? "border-destructive/30 bg-destructive/10 text-destructive" : visibleCommercialSaveFeedback.tone === "warning" ? "border-amber-200 bg-amber-50 text-amber-700" : "border-emerald-200 bg-emerald-50 text-emerald-700")}>
                  {visibleCommercialSaveFeedback.message}
                </div>
              </div>
            ) : null}
            <div className="mb-1.5 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-[11px] text-muted-foreground sm:mb-2">
              <span className="inline-flex flex-wrap items-center gap-x-3">
                <span>{tx("Этап", "Schritt")} {stepIndex + 1} {tx("из", "von")} {STEPS.length}</span>
                {lead && !leadConverted && step !== "signing_release" && completionBlockerCount > 0 ? (
                  <button
                    type="button"
                    data-testid="completion-blocker-count"
                    className="font-medium text-amber-800 underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    disabled={loading || isBusy}
                    onClick={() => navigateToStep("signing_release")}
                  >
                    {isRepeatIntake ? tx("До завершения обращения осталось", "Bis zum Abschluss offen") : tx("До создания пациента осталось", "Bis zur Patientenanlage offen")}: {completionBlockerCount}
                  </button>
                ) : lead && !leadConverted && step !== "signing_release" && conversionReady ? (
                  <span className="font-medium text-emerald-700">{isRepeatIntake ? tx("Обращение можно завершить", "Anfrage kann abgeschlossen werden") : tx("Пациента можно создать", "Patient kann angelegt werden")}</span>
                ) : null}
              </span>
              <span role="status" className="inline-flex items-center gap-1.5">
                {leadConverted ? tx("Только чтение: пациент создан", "Nur Lesen: Patient angelegt")
                  : autosaveStatus === "error" ? null : autosaveStatus === "saving" || commercialFlagsBusyCount + commercialFlagsBackgroundCount > 0 ? (
                    <><LoaderCircle aria-hidden="true" className="size-3 animate-spin" />{tx("Сохранение…", "Wird gespeichert…")}</>
                  ) : !leadId ? tx("Обращение создастся при переходе далее", "Der Lead wird beim Weitergehen angelegt")
                  : orderLinesUnsaved ? (
                    // The positions are a draft until the order is saved: the note
                    // carries the action itself, on every step (QA F-C4: the note
                    // stood for minutes with nothing to press next to it).
                    <span data-testid="lead-order-lines-unsaved" className="inline-flex items-center gap-1.5">
                      {tx("Позиции заказа не сохранены", "Auftragspositionen nicht gespeichert")}
                      <button
                        type="button"
                        data-testid="lead-order-lines-save"
                        className="font-medium text-primary underline underline-offset-2 hover:no-underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
                        disabled={loading || isBusy}
                        onClick={() => void prepareCommercial()}
                      >
                        {tx("Сохранить заказ", "Auftrag speichern")}
                      </button>
                    </span>
                  )
                  : autosaveStatus === "dirty" || prepaymentDeadlineUnsaved ? tx("Есть несохранённые изменения", "Ungespeicherte Änderungen")
                    : autosaveStatus === "saved" ? (
                      <><Check aria-hidden="true" className="size-3 text-emerald-700" />{tx("Данные сохранены", "Daten gespeichert")}</>
                    ) : null}
              </span>
            </div>
            {/* On a phone the buttons keep one row: «Назад» and «Требуют внимания» show
                their icon (names stay for screen readers), so the step keeps the room (QA T8-20). */}
            <div className="flex items-center justify-between gap-2 max-sm:flex-nowrap sm:flex-wrap">
              <Button type="button" variant="outline" className="h-9 shrink-0 max-sm:px-2.5" disabled={!previousStep || loading || isBusy} onClick={() => previousStep && navigateToStep(previousStep.id)}>
                <ArrowLeft aria-hidden="true" className="size-3.5" />
                <span className="max-sm:sr-only">{tx("Назад", "Zurück")}</span>
              </Button>
              <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
                {validationIssues.length > 0 ? (
                  <Button type="button" variant="link" size="sm" className="text-destructive max-sm:px-1" disabled={isBusy} onClick={() => openValidationIssue(validationIssues[0])}>
                    <CircleAlert aria-hidden="true" className="size-3.5 sm:hidden" />
                    <span className="max-sm:sr-only">{tx("Требуют внимания", "Bitte prüfen")}: </span>
                    {validationIssues.length}
                  </Button>
                ) : null}
                {step === "order_docs" && !leadConverted ? (
                  <Button type="button" variant={orderLinesUnsaved ? "default" : "outline"} className="h-9" aria-label={tx("Сохранить договор и заказ", "Vertrag und Auftrag speichern")} disabled={loading || isBusy} onClick={() => void prepareCommercial()}>
                    {busy === "commercial" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <ShieldCheck aria-hidden="true" className="size-3.5" />}
                    <span className="sm:hidden">{tx("Сохранить", "Speichern")}</span>
                    <span className="hidden sm:inline">{tx("Сохранить договор и заказ", "Vertrag und Auftrag speichern")}</span>
                  </Button>
                ) : null}
                {nextStep ? (
                  <Button type="button" variant="default" className="h-9" aria-label={step === "order_docs" ? tx("К подписанию и готовности", "Zu Unterschrift & Abschluss") : undefined} disabled={loading || isBusy} onClick={() => navigateToStep(nextStep.id)}>
                    {busy === "save" || busy === "intake" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
                    {step === "order_docs" ? (
                      <>
                        <span className="sm:hidden">{tx("К подписанию", "Zu Unterschrift")}</span>
                        <span className="hidden sm:inline">{tx("К подписанию и готовности", "Zu Unterschrift & Abschluss")}</span>
                      </>
                    ) : tx("Далее", "Weiter")}
                    <ArrowRight aria-hidden="true" className="size-3.5" />
                  </Button>
                ) : leadConverted && lead?.converted_patient_id ? (
                  <StaffLink
                    to={`/patients/${encodeURIComponent(lead.converted_patient_id)}`}
                    className={cn(buttonVariants({ size: "sm" }), "h-9")}
                    data-testid="lead-wizard-open-patient"
                    onClick={() => onOpenChange(false)}
                  >
                    <UserRoundCheck aria-hidden="true" className="size-4" />
                    {tx("Открыть карточку пациента", "Patientenakte öffnen")}
                  </StaffLink>
                ) : (
                  <Button type="button" className="h-9" disabled={loading || isBusy || !conversionRunnable || !conversionConfirmed} onClick={() => void convert()}>
                    {busy === "convert" ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <UserRoundCheck aria-hidden="true" className="size-4" />}
                    {isRepeatIntake ? tx("Завершить обращение", "Anfrage abschließen") : tx("Создать пациента", "Patient anlegen")}
                  </Button>
                )}
              </div>
            </div>
          </footer>
        ) : error ? <div role="alert" className="shrink-0 border-t border-border p-4"><Banner tone="error">{error}</Banner></div> : null}
      </DialogContent>
      </Dialog>
      {/* The AML form opened from another step: the payer's funds part still reaches its slot. */}
      <Sheet open={amlSheetOpen} onOpenChange={setAmlSheetOpen}>
        <SheetContent
          side="right"
          className="w-full max-w-none gap-0 border-l border-border p-0 sm:max-w-3xl"
        >
          {draft ? (
            <form className="flex min-h-0 flex-1 flex-col" onSubmit={submitAmlEnhancedDueDiligence}>
              <AdminSheetScaffold
                title={enhancedCheckTitle(tx)}
                footer={(
                  <SheetFormFooter
                    cancelLabel={tx("Отмена", "Abbrechen")}
                    submitLabel={wizardDocuments.enhanced_due_diligence.length > 0
                      ? tx("Сохранить и создать новую версию", "Speichern und neue Version erstellen")
                      : tx("Сохранить и создать документ", "Speichern und Dokument erstellen")}
                    submittingLabel={tx("Создание документа", "Dokument wird erstellt")}
                    submitting={busy === "generate-enhanced_due_diligence"}
                    error={amlSheetError || undefined}
                    onCancel={() => setAmlSheetOpen(false)}
                  />
                )}
                bodyClassName="bg-muted/40"
                bodyWrapperClassName="space-y-3"
              >
                <div
                  className="space-y-2 rounded-xl border border-border/50 bg-card p-3.5"
                  data-testid="lead-aml-sheet-requirement"
                >
                  <StatusChip tone={amlRequired ? "error" : "neutral"}>
                    <ShieldCheck aria-hidden="true" />
                    {enhancedCheckRequirementLabel(amlRequired, tx)}
                  </StatusChip>
                  {amlRequiredText ? (
                    <p className="text-xs leading-5 text-muted-foreground">{amlRequiredText}</p>
                  ) : null}
                  {amlHints.map((hint) => (
                    <StatusChip key={hint} tone="warning">
                      <CircleAlert aria-hidden="true" />
                      <span>{hint}</span>
                    </StatusChip>
                  ))}
                </div>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={TriangleAlert}>
                    {tx("1. Установление повышенного риска", "1. Feststellung eines erhöhten Geldwäscherisikos")}
                  </AdminSectionTitle>
                  <div className="border-y border-border/70">
                    <ToggleRow
                      checked={draft.amlEnhancedDueDiligence.internalRiskAnalysis}
                      disabled={isBusy}
                      onChange={(checked) => patchAml("internalRiskAnalysis", checked)}
                      label={tx("Внутренний анализ рисков", "Interne Risikoanalyse")}
                    />
                    <ToggleRow
                      checked={draft.amlEnhancedDueDiligence.individualReview}
                      disabled={isBusy}
                      onChange={(checked) => patchAml("individualReview", checked)}
                      label={tx("Индивидуальная оценка конкретного случая", "Individuelle Prüfung des konkreten Einzelfalls")}
                    />
                  </div>
                  <Field required label={tx("Обоснование повышенного риска", "Begründung des erhöhten Risikos")}>
                    <textarea
                      className={textareaClass}
                      required
                      rows={3}
                      value={draft.amlEnhancedDueDiligence.riskReason}
                      onChange={(event) => patchAml("riskReason", event.target.value)}
                    />
                  </Field>
                  {/* One source of funds (owner 2026-10-19): entered in the AML block of the page, printed from there; one card with its proofs. */}
                  <div className="space-y-3 rounded-lg border border-border/60 bg-muted/20 p-3" data-testid="lead-aml-asset-origin-card">
                    <span className="text-[13px] font-medium text-foreground">{tx("Экономические интересы и происхождение средств", "Wirtschaftliches Interesse und Herkunft der Mittel")}</span>
                    {/* The payer form's own interest and source of funds live here (owner 2026-10-19); printed as "Herkunft der eingesetzten Vermögenswerte". */}
                    <div ref={setPayerAmlSlot} data-testid="lead-wizard-payer-aml-slot" />
                    {/* Opened from another step (e.g. a new black-list country in the personal data): "Кто платит" is not mounted there. */}
                    {step !== "payer_compliance" ? renderPayerDeclarationSection(true) : null}
                    <div className="border-t border-border/60 pt-3">
                      <AssetOriginEvidenceField
                        value={draft.amlEnhancedDueDiligence.assetOriginEvidence}
                        subject={{ leadId }}
                        lang={lang}
                        disabled={isBusy}
                        onChange={(next) => patchAml("assetOriginEvidence", next)}
                      />
                    </div>
                  </div>
                </section>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={Landmark}>
                    {tx("Политически значимое лицо (PEP)", "Politisch exponierte Person (PeP)")}
                  </AdminSectionTitle>
                  {/* Per person (owner 2026-10-23): who answered what, and staff's review of each person. */}
                  <LeadAmlPepReviews
                    persons={amlPepPersons}
                    patient={draft.amlEnhancedDueDiligence}
                    disabled={isBusy}
                    tx={tx}
                    Toggle={ToggleRow}
                    onPatientChange={handleAmlPepChange}
                    onReviewChange={handleAmlPepReviewChange}
                  />
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field required={amlPepTriggered} label={tx("Должность / функция", "Amt / Funktion")}>
                      <Input
                        className={inputClass}
                        required={amlPepTriggered}
                        value={draft.amlEnhancedDueDiligence.pepOfficeFunction}
                        onChange={(event) => patchAml("pepOfficeFunction", event.target.value)}
                      />
                    </Field>
                    <Field required={amlPepTriggered} label={tx("Происхождение активов PEP", "Herkunft der Vermögenswerte der PeP")}>
                      <Input
                        className={inputClass}
                        required={amlPepTriggered}
                        value={draft.amlEnhancedDueDiligence.pepAssetOrigin}
                        onChange={(event) => patchAml("pepAssetOrigin", event.target.value)}
                      />
                    </Field>
                  </div>
                </section>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={Cable}>
                    {tx("Связи с лицами под санкциями", "Verbindungen zu sanktionierten Personen")}
                  </AdminSectionTitle>
                  <Field label={tx("Сведения о связях с лицами под санкциями", "Angaben zu Verbindungen zu sanktionierten Personen")}>
                    <textarea
                      className={textareaClass}
                      rows={2}
                      data-testid="lead-aml-sanctions-links"
                      value={draft.amlEnhancedDueDiligence.sanctionsLinks}
                      onChange={(event) => patchAml("sanctionsLinks", event.target.value)}
                    />
                  </Field>
                </section>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={Globe}>
                    {tx("Третья страна с высоким риском", "Drittstaat mit hohem Risiko")}
                  </AdminSectionTitle>
                  <div className="border-y border-border/70">
                    <ToggleRow
                      checked={draft.amlEnhancedDueDiligence.highRiskCountryTransaction}
                      disabled={isBusy}
                      onChange={(checked) => patchAml("highRiskCountryTransaction", checked)}
                      label={tx("Операция связана с третьей страной высокого риска", "Transaktion steht im Zusammenhang mit einem Drittstaat mit hohem Risiko")}
                    />
                    <ToggleRow
                      checked={draft.amlEnhancedDueDiligence.highRiskCountryResident}
                      disabled={isBusy}
                      onChange={(checked) => patchAml("highRiskCountryResident", checked)}
                      label={tx("Контрагент проживает или зарегистрирован в такой стране", "Vertragspartner ist dort niedergelassen oder wohnhaft")}
                    />
                  </div>
                  <Field required={amlCountryFieldsRequired} label={tx("Затронутая третья страна", "Betroffener Drittstaat")}>
                    <Input
                      className={inputClass}
                      required={amlCountryFieldsRequired}
                      value={draft.amlEnhancedDueDiligence.affectedThirdCountry}
                      onChange={(event) => patchAml("affectedThirdCountry", event.target.value)}
                    />
                  </Field>
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field required={amlCountryFieldsRequired} label={tx("Дополнительная информация о контрагенте", "Zusätzliche Informationen zum Vertragspartner")}>
                      <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={draft.amlEnhancedDueDiligence.additionalContractPartnerInfo} onChange={(event) => patchAml("additionalContractPartnerInfo", event.target.value)} />
                    </Field>
                    <Field label={tx("Дополнительная информация о бенефициаре", "Zusätzliche Informationen zum wirtschaftlich Berechtigten")}>
                      <textarea className={textareaClass} rows={3} value={draft.amlEnhancedDueDiligence.additionalBeneficialOwnerInfo} onChange={(event) => patchAml("additionalBeneficialOwnerInfo", event.target.value)} />
                    </Field>
                    <Field required={amlCountryFieldsRequired} label={tx("Планируемый характер деловых отношений", "Angestrebte Art der Geschäftsbeziehung")}>
                      <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={draft.amlEnhancedDueDiligence.intendedBusinessRelationshipInfo} onChange={(event) => patchAml("intendedBusinessRelationshipInfo", event.target.value)} />
                    </Field>
                    <Field required={amlCountryFieldsRequired} label={tx("Активы контрагента", "Vermögenswerte des Vertragspartners")}>
                      <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={draft.amlEnhancedDueDiligence.contractPartnerAssetInfo} onChange={(event) => patchAml("contractPartnerAssetInfo", event.target.value)} />
                    </Field>
                    <Field label={tx("Активы бенефициарного владельца", "Vermögenswerte des wirtschaftlich Berechtigten")}>
                      <textarea className={textareaClass} rows={3} value={draft.amlEnhancedDueDiligence.beneficialOwnerAssetInfo} onChange={(event) => patchAml("beneficialOwnerAssetInfo", event.target.value)} />
                    </Field>
                    <Field required={amlCountryFieldsRequired} label={tx("Причины конкретной операции", "Gründe der konkreten Transaktion")}>
                      <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={draft.amlEnhancedDueDiligence.transactionReasons} onChange={(event) => patchAml("transactionReasons", event.target.value)} />
                    </Field>
                    <Field required={amlCountryFieldsRequired} label={tx("Планируемое использование активов", "Geplante Verwendung der eingesetzten Vermögenswerte")}>
                      <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={draft.amlEnhancedDueDiligence.plannedAssetUse} onChange={(event) => patchAml("plannedAssetUse", event.target.value)} />
                    </Field>
                    {/* Chosen like «Проверил» from the same people (owner 2026-10-29); never filled in by itself. */}
                    <Field required label={tx("Согласовавший руководитель", "Zustimmende Führungskraft")}>
                      <Input className={inputClass} required list="lead-aml-managers" autoComplete="off" data-testid="lead-aml-manager" value={draft.amlEnhancedDueDiligence.managerApprovalName} onChange={(event) => patchAml("managerApprovalName", event.target.value)} />
                      <datalist id="lead-aml-managers">
                        {amlReviewers.map((reviewer) => <option key={reviewer.id} value={reviewer.name} />)}
                      </datalist>
                    </Field>
                  </div>
                </section>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={BadgeAlert}>
                    {tx("Необычная операция", "Ungewöhnliche Transaktion")}
                  </AdminSectionTitle>
                  <div className="border-y border-border/70">
                    <ToggleRow checked={draft.amlEnhancedDueDiligence.unusualComplexOrLarge} disabled={isBusy} onChange={(checked) => patchAml("unusualComplexOrLarge", checked)} label={tx("Сложная или необычно крупная операция", "Komplexe oder ungewöhnlich große Transaktion")} />
                    <ToggleRow checked={draft.amlEnhancedDueDiligence.unusualPattern} disabled={isBusy} onChange={(checked) => patchAml("unusualPattern", checked)} label={tx("Необычная схема операции", "Ungewöhnliches Transaktionsmuster")} />
                    <ToggleRow checked={draft.amlEnhancedDueDiligence.noLawfulPurpose} disabled={isBusy} onChange={(checked) => patchAml("noLawfulPurpose", checked)} label={tx("Нет очевидной законной цели", "Kein offensichtlicher rechtmäßiger Zweck")} />
                  </div>
                  <Field label={tx("Результаты проверки", "Ergebnisse der Untersuchung")}>
                    <textarea className={textareaClass} rows={3} value={draft.amlEnhancedDueDiligence.investigationResults} onChange={(event) => patchAml("investigationResults", event.target.value)} />
                  </Field>
                </section>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={Radar}>
                    {tx("2. Усиленный мониторинг", "2. Verstärkte kontinuierliche Überwachung")}
                  </AdminSectionTitle>
                  <Field required label={tx("Меры постоянного мониторинга", "Maßnahmen der kontinuierlichen Überwachung")}>
                    <textarea className={textareaClass} required rows={3} value={draft.amlEnhancedDueDiligence.continuousMonitoring} onChange={(event) => patchAml("continuousMonitoring", event.target.value)} />
                  </Field>
                </section>

                <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
                  <AdminSectionTitle icon={ShieldPlus}>
                    {tx("3. Дополнительные меры", "3. Weitere verstärkte Sorgfaltspflichten")}
                  </AdminSectionTitle>
                  <Field label={tx("Принятые дополнительные меры", "Zusätzliche getroffene Maßnahmen")}>
                    <textarea className={textareaClass} rows={3} value={draft.amlEnhancedDueDiligence.additionalMeasures} onChange={(event) => patchAml("additionalMeasures", event.target.value)} />
                  </Field>
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field required label={tx("Проверил", "Bearbeiter/in")}>
                      <Input className={inputClass} required list="lead-aml-reviewers" autoComplete="off" data-testid="lead-aml-reviewer" value={draft.amlEnhancedDueDiligence.reviewerName} onChange={(event) => patchAml("reviewerName", event.target.value)} />
                      <datalist id="lead-aml-reviewers">
                        {amlReviewers.map((reviewer) => <option key={reviewer.id} value={reviewer.name} />)}
                      </datalist>
                    </Field>
                    <Field required label={tx("Дата проверки", "Prüfdatum")} htmlFor="lead-aml-review-date">
                      <Input id="lead-aml-review-date" className={inputClass} type="date" required value={draft.amlEnhancedDueDiligence.reviewDate} onChange={(event) => patchAml("reviewDate", event.target.value)} />
                    </Field>
                  </div>
                </section>
              </AdminSheetScaffold>
            </form>
          ) : null}
        </SheetContent>
      </Sheet>
      <Dialog
        open={Boolean(trustedContactEditor)}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) closeTrustedContactEditor();
        }}
      >
          {trustedContactEditor ? (
              <AdminDialogScaffold
                testId="trusted-contact-editor"
                maxWidthClassName="sm:max-w-[860px]"
                bodyClassName="trusted-contact-editor-body"
                onSubmit={saveTrustedContact}
                // The editor checks every field itself and says it at the field in the app's
                // words; the browser's own bubble came first for a mistyped e-mail (QA 2026-10-25, V-A5).
                noValidate
                title={trustedContactEditorGuardian
                  ? (editingTrustedContact
                      ? tx("Редактировать родителя или законного представителя", "Elternteil oder gesetzlichen Vertreter bearbeiten")
                      : tx("Добавить родителя или законного представителя", "Elternteil oder gesetzlichen Vertreter hinzufügen"))
                  : editingTrustedContact
                    ? tx("Редактировать контакт или представителя", "Kontakt oder Vertretung bearbeiten")
                    : tx("Добавить контакт или представителя", "Kontakt oder Vertretung hinzufügen")}
                footer={(
                  <SheetFormFooter
                    cancelLabel={tx("Отмена", "Abbrechen")}
                    submitLabel={editingTrustedContact ? tx("Сохранить", "Speichern") : tx("Добавить", "Hinzufügen")}
                    onCancel={closeTrustedContactEditor}
                  />
                )}
              >
                {trustedContactFromPeople && !editingTrustedContact && !trustedContactEditorGuardian && leadId ? (
                  <ReceivesInformationToggle tx={tx} checked={false} onChange={() => {
                    const typed = trustedContactEditor;
                    closeTrustedContactEditor();
                    setTrustedContactFromPeople(false);
                    setStaffPersonTarget({ kind: "add", draft: { ...blankRecipient(), name: typed.name, phone: typed.phone, birthDate: typed.birthDate } });
                  }} />
                ) : null}
                <AdminFormSection icon={ContactRound} title={tx("Данные представителя", "Angaben zur Person")} className="trusted-contact-person-section">
                <div className="grid gap-x-3 gap-y-2 sm:grid-cols-2 [&>div]:min-w-0">
                  <Field
                    className="min-w-0"
                    label={tx("Выбрать из пациентов или лидов", "Aus Patienten oder Leads auswählen")}
                    htmlFor="trusted-contact-candidate"
                  >
                    <NativeComboboxSelect
                      id="trusted-contact-candidate"
                      value={selectedGuardianCandidate || (trustedContactEditor.relatedPatientId ? `patient:${trustedContactEditor.relatedPatientId}` : "")}
                      className={selectClass}
                      searchPlaceholder={tx("Найти по имени, e-mail или PID", "Nach Name, E-Mail oder PID suchen")}
                      onSearchChange={setGuardianSearch}
                      missingValueLabel={() => trustedContactEditor.relatedPatientLabel || trustedContactEditor.relatedPatientId}
                      onChange={(event) => changeGuardianPatient(event.target.value)}
                    >
                      <option value="">{tx("Внести данные вручную", "Daten manuell eingeben")}</option>
                      {guardianPatients.map((patient) => (
                        <option key={`${patient.source}:${patient.id}`} value={`${patient.source}:${patient.id}`} data-search-text={`${guardianCandidateLabel(patient)} ${patient.phone ?? ""}`}>
                          {guardianCandidateLabel(patient)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    {guardianPatientsError || guardianPatientsLoading ? (
                      <p role="status" className={cn("text-xs", guardianPatientsError ? "text-destructive" : "text-muted-foreground")}>
                        {guardianPatientsError || tx("Загрузка представителей…", "Vertreter werden geladen…")}
                      </p>
                    ) : null}
                  </Field>
                  <Field
                    required
                    className="min-w-0"
                    label={tx("Имя и фамилия", "Vor- und Nachname")}
                    error={trustedContactEditorError || undefined}
                    errorId="trusted-contact-name-error"
                    htmlFor="trusted-contact-name"
                  >
                    <Input
                      id="trusted-contact-name"
                      name="name"
                      autoComplete="off"
                      className={inputClass}
                      autoFocus
                      required
                      value={trustedContactEditor.name}
                      aria-invalid={Boolean(trustedContactEditorError)}
                      aria-describedby={trustedContactEditorError ? "trusted-contact-name-error" : undefined}
                      onChange={(event) => patchTrustedContactEditor("name", event.target.value)}
                    />
                  </Field>
                  <Field label="E-Mail" error={trustedContactEmailError || undefined} errorId="trusted-contact-email-error" htmlFor="trusted-contact-email">
                    <Input
                      id="trusted-contact-email"
                      name="email"
                      className={inputClass}
                      type="email"
                      value={trustedContactEditor.email}
                      aria-invalid={Boolean(trustedContactEmailError)}
                      aria-describedby={trustedContactEmailError ? "trusted-contact-email-error" : undefined}
                      onChange={(event) => patchTrustedContactEditor("email", event.target.value)}
                    />
                    {trustedContactEmailError ? null : <EmailDomainWarning email={trustedContactEditor.email} lang={lang} />}
                    {(() => {
                      // The login of the lead just picked as this person is the person's own (QA T9-12).
                      const pickedLeadId = selectedGuardianCandidate.startsWith("lead:")
                        ? selectedGuardianCandidate.slice("lead:".length)
                        : null;
                      const warning = trustedContactEmailError
                        ? null
                        : contactEmailLoginWarning(trustedContactLoginOwner, tx, pickedLeadId);
                      return warning ? (
                        <span
                          role="status"
                          data-testid="trusted-contact-email-login-warning"
                          className="mt-1 block text-xs font-normal leading-5 text-amber-800 dark:text-amber-200"
                        >
                          {warning}
                        </span>
                      ) : null;
                    })()}
                  </Field>
                  <Field label={tx("Телефон", "Telefon")} error={trustedContactPhoneError || undefined} errorId="trusted-contact-phone-error" htmlFor="trusted-contact-phone">
                    <Input
                      id="trusted-contact-phone"
                      name="phone"
                      className={inputClass}
                      type="tel"
                      value={trustedContactEditor.phone}
                      aria-invalid={Boolean(trustedContactPhoneError)}
                      aria-describedby={trustedContactPhoneError ? "trusted-contact-phone-error" : undefined}
                      onChange={(event) => patchTrustedContactEditor("phone", event.target.value)}
                    />
                  </Field>
                  <Field
                    className="min-w-0"
                    label={trustedContactEditorGuardian ? tx("Кем приходится ребёнку", "Beziehung zum Kind") : tx("Кем приходится клиенту", "Beziehung zur Person")}
                    required={trustedContactEditorGuardian} error={trustedContactRelationError || undefined} errorId="trusted-contact-relation-error"
                    htmlFor="trusted-contact-relation"
                    note={trustedContactEditorGuardian ? (
                      <InfoHint label={tx("Как выбрать роль представителя", "Rolle der Vertretung wählen")}><span data-testid="trusted-contact-relation-hint">{tx(
                          "Для родителя выберите «Мать» или «Отец» — и тогда, когда ребёнка воспитывает один родитель (это указывается в поле «Кто представляет ребёнка»). «Опекун» — только человек, назначенный судом вместо родителей.",
                          "Für einen Elternteil „Mutter“ oder „Vater“ wählen – auch wenn ein Elternteil allein sorgeberechtigt ist (das steht im Feld „Wer vertritt das Kind“). „Vormund“ nur für eine vom Gericht bestellte Person anstelle der Eltern.",
                        )}</span></InfoHint>
                    ) : undefined}>
                    <NativeComboboxSelect
                      id="trusted-contact-relation"
                      className={selectClass}
                      value={trustedContactEditor.relation}
                      aria-invalid={Boolean(trustedContactRelationError)}
                      aria-describedby={trustedContactRelationError ? "trusted-contact-relation-error" : undefined}
                      onChange={(event) => patchTrustedContactEditor("relation", event.target.value)}
                    >
                      <option value="">{tx("Выберите", "Auswählen")}</option>
                      {trustedContactEditor.relation && !(TRUSTED_CONTACT_RELATIONS as readonly string[]).includes(trustedContactEditor.relation) ? (
                        <option value={trustedContactEditor.relation}>{trustedContactRelationLabel(trustedContactEditor.relation, tx)}</option>
                      ) : null}
                      {/* A parent block names the specific role; legacy values remain visible until clarified. */}
                      {/* A new contact is someone who acts for the client; a person who is only
                          told is a trusted person with the cabinet's fields (owner 2026-11-18). */}
                      {TRUSTED_CONTACT_RELATIONS.filter((relation) => (
                        (!trustedContactEditorGuardian
                          || relation === "mother"
                          || relation === "father"
                          || relation === "guardian"
                          || relation === trustedContactEditor.relation)
                        && (editingTrustedContact || actsForLeadRelation(relation) || relation === trustedContactEditor.relation)
                      )).map((relation) => (
                        <option key={relation} value={relation}>
                          {guardianRelationOptionLabel(relation, tx, trustedContactEditorGuardian || isMinor(draft?.birthDate ?? "", new Date()))}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    {trustedContactEditorGuardian
                      && trustedContactEditor.relation === "guardian"
                      && !(leadId
                        ? portalRepresentation?.custody_stated && portalRepresentation.custody === "guardian"
                        : newLeadCustody === "guardian") ? (
                      <p role="status" className="mt-1.5 text-[11.5px] leading-tight text-amber-700 dark:text-amber-300" data-testid="trusted-contact-guardian-warning">
                        {tx(
                          "В поле «Кто представляет ребёнка» не указан опекун — в документах человек будет назван опекуном (Vormund). Если это мать или отец, выберите «Мать» или «Отец».",
                          "Im Feld „Wer vertritt das Kind“ ist kein Vormund angegeben – in den Unterlagen wird die Person als Vormund bezeichnet. Handelt es sich um Mutter oder Vater, bitte „Mutter“ oder „Vater“ wählen.",
                        )}
                      </p>
                    ) : null}
                  </Field>
                  {trustedContactEditorGuardian && leadId ? (
                    // Owner 2026-11-02: the lead's one invoice recipient and payer. Every
                    // parent is screened; these roles also count for the risk triggers.
                    <Field
                      className="sm:col-span-2"
                      label={tx("Роль в оплате заявки", "Rolle bei der Bezahlung")}
                      error={trustedContactBillingRoleError || undefined}
                      errorId="trusted-contact-billing-role-error"
                      htmlFor="trusted-contact-billing-role"
                    >
                      <NativeComboboxSelect
                        id="trusted-contact-billing-role"
                        className={selectClass}
                        value={trustedContactBillingRole}
                        data-testid="trusted-contact-billing-role"
                        aria-invalid={Boolean(trustedContactBillingRoleError)}
                        aria-describedby={trustedContactBillingRoleError ? "trusted-contact-billing-role-error" : undefined}
                        onChange={(event) => {
                          setTrustedContactBillingRoleError("");
                          setTrustedContactBillingRole(isParentBillingRole(event.target.value) ? event.target.value : "");
                        }}
                      >
                        <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                        {PARENT_BILLING_ROLES.map((role) => (
                          <option key={role} value={role}>{parentBillingRoleLabel(role, tx)}</option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                  ) : null}
                  {/* `htmlFor`: inside a wrapping <label> a click on the day opened the calendar instead of the typing field. */}
                  <Field label={tx("Дата рождения", "Geburtsdatum")} error={trustedContactBirthDateError || undefined} errorId="trusted-contact-birth-date-error" htmlFor="trusted-contact-birth-date">
                    <Input
                      id="trusted-contact-birth-date"
                      name="birthDate"
                      className={inputClass}
                      type="date"
                      min={EARLIEST_BIRTH_DATE}
                      max={appDateKey()}
                      aria-invalid={Boolean(trustedContactBirthDateError)}
                      aria-describedby={trustedContactBirthDateError ? "trusted-contact-birth-date-error" : undefined}
                      value={trustedContactEditor.birthDate}
                      onChange={(event) => patchTrustedContactEditor("birthDate", event.target.value)}
                    />
                  </Field>
                  {(() => {
                    // A representative's address from the cabinet: the GwG sheet and the
                    // consent form print these parts, so the one-line address is not edited here.
                    const onFile = leadId && editingTrustedContact
                      ? portalRepresentation?.representatives.find((item) => item.id === trustedContactEditor.id)
                      : undefined;
                    const cabinetAddress = onFile
                      ? representativeCabinetAddress(onFile, (code) => countryLabel(code, lang))
                      : null;
                    // Said by its source: a parent GMED entered has nothing from the cabinet
                    // (QA 2026-10-25, V-A4).
                    const fromCabinet = Boolean(onFile && (onFile.has_login || onFile.contact_origin === "portal"));
                    // A representative takes the address in parts (street, postcode, city,
                    // country) below: a one-line address never reached the contract's check
                    // (walk-through 2026-10-24).
                    if (!cabinetAddress && (onFile || trustedContactEditorGuardian)) return null;
                    return (
                      <Field className="sm:col-span-2" label={tx("Адрес", "Adresse")} htmlFor="trusted-contact-address">
                        <Input
                          id="trusted-contact-address"
                          name="address"
                          className={cn(inputClass, cabinetAddress && "bg-muted/40 text-muted-foreground")}
                          value={cabinetAddress ?? trustedContactEditor.address}
                          readOnly={Boolean(cabinetAddress)}
                          aria-describedby={cabinetAddress ? "trusted-contact-address-cabinet" : undefined}
                          onChange={(event) => patchTrustedContactEditor("address", event.target.value)}
                        />
                        {cabinetAddress ? (
                          <p id="trusted-contact-address-cabinet" className="mt-1.5 text-[11.5px] leading-tight text-muted-foreground" data-testid="trusted-contact-address-cabinet">
                            {fromCabinet
                              ? tx(
                                  "Из кабинета. Исправить можно в блоке «Адрес и данные для анкеты GwG» ниже.",
                                  "Aus dem Kundenkabinett. Korrigieren unten unter „Anschrift und Angaben für den GwG-Bogen“.",
                                )
                              : tx(
                                  "Внесено сотрудниками GMED. Исправить можно в блоке «Адрес и данные для анкеты GwG» ниже.",
                                  "Von GMED erfasst. Korrigieren unten unter „Anschrift und Angaben für den GwG-Bogen“.",
                                )}
                          </p>
                        ) : null}
                      </Field>
                    );
                  })()}
                </div>
                {/* What the person may be told: printed on the consent form next to the
                    contact while the client named no recipients in the cabinet; the
                    same choices as the cabinet's trusted persons (owner 2026-10-26). */}
                </AdminFormSection>
                <AdminFormSection icon={ListFilter} title={tx("Объём информации", "Umfang der Auskunft")} className="trusted-contact-scope-section">
                <fieldset className="min-w-0" data-testid="trusted-contact-scope">
                  <legend className="sr-only">
                    {tx("Объём информации (для формы согласия)", "Umfang der Auskunft (für die Einverständniserklärung)")}
                  </legend>
                  <div className="grid gap-x-3 sm:grid-cols-2">
                  {CONSENT_RECIPIENT_SCOPES.map((code) => (
                    <ToggleRow
                      key={code}
                      id={`trusted-contact-scope-${code}`}
                      withDivider={false}
                      label={scopeOptionLabel(code, lang === "de" ? "de" : "ru")}
                      checked={checkedScopeCodes(trustedContactEditor.scopeCodes ?? []).includes(code)}
                      onChange={() => patchTrustedContactEditor("scopeCodes", toggleScopeCode(trustedContactEditor.scopeCodes ?? [], code))}
                    />
                  ))}
                  </div>
                </fieldset>
                </AdminFormSection>
                <div className="trusted-contact-details-section">
                {(() => {
                  // A representative on file: staff correct the parts the GwG sheet
                  // prints (owner 2026-10-24) and upload the identity document
                  // copy (and proof of authority) the contract gate asks for.
                  const person = leadId && editingTrustedContact
                    ? portalRepresentation?.representatives.find((item) => item.id === trustedContactEditor.id)
                    : undefined;
                  // Where the filled values come from (DEV 2026-10-26). The patient's
                  // document is not a field here: the saved parent's GwG data take it
                  // from the linked card, unless staff stated another document for them.
                  const prefill = trustedContactCandidatePrefill;
                  const prefillDocument = prefill?.document
                    && (!person?.id_document_number || person.id_document_number === prefill.document.number)
                    ? prefill.document
                    : null;
                  const prefillNote = prefill && (prefill.hasDetails || prefillDocument) ? (
                    <div className="mb-3 space-y-1 text-[11.5px] leading-tight text-muted-foreground" role="status" data-testid="trusted-contact-candidate-prefill">
                      {prefill.hasDetails ? (
                        <p>
                          {prefill.source === "patient"
                            ? tx(`Данные из карточки пациента ${prefill.displayId ?? ""}`.trim(), `Daten aus der Patientenakte ${prefill.displayId ?? ""}`.trim())
                            : tx("Данные из лида", "Daten aus dem Lead")}
                          {tx(" — подставлены в пустые поля.", " – in leere Felder übernommen.")}
                        </p>
                      ) : null}
                      {prefillDocument ? (
                        <p data-testid="trusted-contact-candidate-document">
                          {prefill?.source === "contact"
                            ? tx("Документ из другой заявки", "Ausweis aus einer anderen Anfrage")
                            : tx("Документ из карточки пациента", "Ausweis aus der Patientenakte")}
                          {": "}
                          {[
                            prefillDocument.type ? idDocumentTypeLabel(prefillDocument.type, tx) : null,
                            prefillDocument.number ? `№ ${prefillDocument.number}` : null,
                            prefillDocument.validUntil
                              ? tx(`действителен до ${formatAppDate(prefillDocument.validUntil)}`, `gültig bis ${formatAppDate(prefillDocument.validUntil)}`)
                              : null,
                          ].filter(Boolean).join(" · ")}
                          {tx(
                            ". После сохранения он будет в данных документа представителя.",
                            ". Nach dem Speichern steht er in den Ausweisdaten der Vertretung.",
                          )}
                        </p>
                      ) : null}
                    </div>
                  ) : null;
                  if (!leadId || !person) {
                    // A parent not on file yet (a new card): the same fields, written
                    // once the card is saved and the parent exists on the server.
                    if (!trustedContactEditorGuardian) return null;
                    return (
                      <div className="mt-4 border-t border-border/70 pt-3">
                        {prefillNote}
                        <PendingRepresentativeDetailsForm
                          value={trustedContactPendingDetails}
                          childAddress={draft ? { address_supplement: draft.addressSupplement, street: draft.street, zip: draft.zip, city: draft.city, country: draft.country } : undefined}
                          tx={tx}
                          lang={lang}
                          disabled={isBusy}
                          onChange={setTrustedContactPendingDetails}
                        />
                      </div>
                    );
                  }
                  return (
                    <>
                    <div className="mt-4 border-t border-border/70 pt-3">
                      {prefillNote}
                      <LeadRepresentativeDetailsForm
                        person={person}
                        childAddress={draft ? { address_supplement: draft.addressSupplement, street: draft.street, zip: draft.zip, city: draft.city, country: draft.country } : undefined}
                        tx={tx}
                        lang={lang}
                        disabled={isBusy}
                        prefill={prefill}
                        onDraftChange={(details, loaded) => {
                          trustedContactDetailsDraftRef.current = { contactId: person.id, draft: details, loaded };
                        }}
                      />
                    </div>
                    <div className="mt-4 space-y-2 border-t border-border/70 pt-3" data-testid="trusted-contact-representative-uploads">
                      <h4><SectionHeading icon={FolderOpen}>{tx("Документы представителя", "Unterlagen des Vertreters")}</SectionHeading></h4>
                      <LeadRepresentativeUploads
                        leadId={leadId}
                        person={person}
                        custody={portalRepresentation?.custody}
                        tx={tx}
                        disabled={isBusy}
                        renderFiles={representativeFileRows}
                        onUploaded={afterRepresentativeUpload}
                      />
                    </div>
                    </>
                  );
                })()}
                </div>
              </AdminDialogScaffold>
          ) : null}
      </Dialog>
      {leadId ? (
        <LeadClientFormDialog
          leadId={leadId}
          open={clientForm.open}
          step={clientForm.step}
          version={clientForm.version}
          tx={tx}
          onClose={closeClientForm}
        />
      ) : null}
      {leadId && portalAccessOpen ? (
        <Suspense fallback={null}>
          <WizardPortalAccessDialog
            open={portalAccessOpen}
            onOpenChange={setPortalAccessOpen}
            lead={lead}
            lang={lang}
            canIssue={canIssuePortalAccess}
            refreshVersion={portalAccessVersion}
            onChanged={() => {
              setPortalAccessVersion((version) => version + 1);
              void reloadStep1PortalState();
              void refreshLeadState();
            }}
          />
        </Suspense>
      ) : null}
      <Dialog
        open={serviceReportOpen}
        allowImplicitDismissal
        onOpenChange={setServiceReportOpen}
      >
        <DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-w-5xl">
          <DialogHeader className="border-b border-border/70 px-4 py-3 pr-14">
            <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
              <div className="min-w-0 space-y-1">
                <DialogTitle className="flex items-center gap-2">
                  <Eye aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                  {tx("Отчёт по позициям заказа", "Übersicht der Auftragspositionen")}
                </DialogTitle>
              </div>
              <Badge variant="outline" className="border-border bg-muted/40 text-[10px] text-muted-foreground">
                {tx("Только просмотр", "Nur Ansicht")}
              </Badge>
            </div>
          </DialogHeader>

          {draft ? (
            <div className="min-h-0 flex-1 space-y-2 overflow-y-auto bg-muted/15 p-3 sm:p-4">
              <Section
                icon={NotepadText}
                className={WIZARD_DOCUMENT_SECTION_CLASS}
                title={tx("Данные заказа", "Auftragsdaten")}
              >
              <dl className="grid overflow-hidden rounded-lg border border-border/70 bg-card sm:grid-cols-2 lg:grid-cols-4">
                {[
                  {
                    label: tx("Клиент", "Kunde"),
                    value: [draft.firstName, draft.lastName].filter(Boolean).join(" ") || "—",
                  },
                  {
                    label: tx("Период программы", "Programmzeitraum"),
                    value: draft.programDateFrom || draft.programDateTo
                      ? `${draft.programDateFrom ? germanDateLabel(draft.programDateFrom) : "—"} — ${draft.programDateTo ? germanDateLabel(draft.programDateTo) : "—"}`
                      : "—",
                  },
                  {
                    label: tx("Специализации", "Fachrichtungen"),
                    value: draft.specialties.map((value) => specialtyLabel(value)).join(", ") || "—",
                  },
                  {
                    label: tx("Позиций", "Positionen"),
                    value: String(orderPositionCount),
                  },
                ].map((item) => (
                  <div
                    key={item.label}
                    className="min-w-0 border-b border-border px-3 py-2 last:border-b-0 sm:border-r sm:[&:nth-child(2n)]:border-r-0 lg:border-b-0 lg:[&:nth-child(2n)]:border-r lg:last:border-r-0"
                  >
                    <dt className="font-mono text-xs text-muted-foreground">
                      {item.label}
                    </dt>
                    <dd className="mt-1 break-words text-sm font-medium text-foreground">{item.value}</dd>
                  </div>
                ))}
              </dl>
              </Section>

              {draft.serviceNeeds.length > 0 ? (
                <Section
                  icon={MessageCircleMore}
                  className={WIZARD_DOCUMENT_SECTION_CLASS}
                  title={tx("Запрос клиента", "Kundenbedarf")}
                >
                  <div className="flex items-start gap-2 text-sm text-foreground">
                    <MessageSquareText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                    <p className="min-w-0 whitespace-pre-wrap break-words">
                      {draft.serviceNeeds
                        .map((value) =>
                          knownLeadProgramServiceLabel(value, t)
                          ?? serviceNeedLabel(value, tx),
                        )
                        .join(", ")}
                    </p>
                  </div>
                </Section>
              ) : null}

              {selectedCostEstimateWorkTypes.length > 0 ? (
                <section
                  className={cn("t-acc", WIZARD_DOCUMENT_SECTION_CLASS)}
                  data-open={String(reportWorkTypesExpanded)}
                >
                  <button
                    type="button"
                    className="t-acc-head flex w-full items-center justify-between gap-3 rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    aria-expanded={reportWorkTypesExpanded}
                    onClick={() => setReportWorkTypesExpanded((current) => !current)}
                  >
                    <SectionHeading icon={Timer}>{tx("Виды работ и часы", "Leistungsarten und Stunden")}</SectionHeading>
                    <span className="flex shrink-0 items-center gap-2">
                      <CountBadge>{selectedCostEstimateWorkTypes.length}</CountBadge>
                      <span className="t-acc-chevron text-muted-foreground">
                        <ChevronDown aria-hidden="true" className="size-4" />
                      </span>
                    </span>
                  </button>
                  <div className="t-acc-panel" aria-hidden={!reportWorkTypesExpanded}>
                    <div className="t-acc-panel-inner">
                      <div className="pt-2.5">
                        <SelectedWorkTypesSummary
                          workTypes={selectedCostEstimateWorkTypes}
                          specializationLabels={selectedSpecializationLabelById}
                          lang={lang}
                          tx={tx}
                          compact
                        />
                      </div>
                    </div>
                  </div>
                </section>
              ) : null}

              <Section
                icon={ListCollapse}
                className={WIZARD_DOCUMENT_SECTION_CLASS}
                title={tx("Услуги и описания", "Leistungen und Beschreibungen")}
                accessory={<CountBadge>{lines.length}</CountBadge>}
              >
                <div className="space-y-2">
                  {lines.map((line) => {
                    const catalogService = line.agencyServiceId
                      ? agencyServiceById.get(line.agencyServiceId)
                      : undefined;
                    const rawUnit = line.catalogUnitLabel || catalogService?.unit_label;
                    const unit = serviceBillingUnitLabel(rawUnit, tx);
                    const descriptionItems = resolvedServiceCatalogItems(line);
                    const { net, gross: lineGross } = moneyLineAmounts(
                      money(line.quantity),
                      money(line.price),
                      line.isCostPassthrough ? 0 : money(line.vat),
                      serviceLineDiscount(line),
                    );
                    return (
                      <article
                        key={line.id}
                        className="overflow-hidden rounded-lg border border-border bg-card"
                      >
                        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-2">
                          <div className="flex min-w-0 items-start gap-2.5">
                            <div className="flex min-w-0 flex-wrap items-center gap-2">
                              <h4 className="break-words text-sm font-semibold leading-5 text-foreground">{agencyServiceLineDisplayName(line.description, catalogService, t, lang)}</h4>
                              {rawUnit ? (
                                <Badge
                                  variant="outline"
                                  className={cn(
                                    "w-fit text-xs font-medium",
                                    serviceBillingUnitBadgeClass(rawUnit),
                                  )}
                                >
                                  {serviceBillingUnitBadgeLabel(rawUnit, tx)}
                                </Badge>
                              ) : null}
                            </div>
                          </div>
                          <Badge
                            variant="outline"
                            className={cn(
                              "shrink-0 font-mono text-xs font-medium",
                              serviceBillingUnitBadgeClass(rawUnit),
                            )}
                          >
                            {line.quantity || "0"} {unit}
                          </Badge>
                        </header>
                        <div className="space-y-2 px-3 py-2">
                          <div className="min-w-0">
                            <p className="font-mono text-xs text-muted-foreground">
                              {tx("Полное описание", "Vollständige Beschreibung")}
                            </p>
                            {descriptionItems.length > 0 ? (
                              <ol className="mt-1 list-decimal space-y-1 pl-5 text-sm leading-5 text-foreground">
                                {descriptionItems.map((item) => (
                                  <li key={item.id} className="whitespace-pre-wrap break-words">{item.text}</li>
                                ))}
                              </ol>
                            ) : (
                              <p className="mt-1 text-sm text-muted-foreground">
                                {tx("Описание не указано", "Keine Beschreibung hinterlegt")}
                              </p>
                            )}
                          </div>
                          <dl className="grid grid-cols-2 gap-x-4 gap-y-2 border-t border-border pt-2 sm:grid-cols-3 lg:grid-cols-5">
                            {[
                              { label: tx("Объём", "Umfang"), value: `${line.quantity || "0"} ${unit}`, isTotal: false },
                              { label: tx("Ставка", "Satz"), value: `${formatMoneyLabel(money(line.price), line.currency)} / ${unit}`, isTotal: false },
                              { label: tx("НДС", "MwSt."), value: `${formatMoneyValue(money(line.vat), lang)}%`, isTotal: false },
                              { label: tx("Нетто", "Netto"), value: formatMoneyLabel(net, line.currency), isTotal: false },
                              { label: tx("Итого", "Gesamt"), value: formatMoneyLabel(lineGross, line.currency), isTotal: true },
                            ].map((item) => (
                              <div key={item.label} className="min-w-0">
                                <dt className="font-mono text-xs text-muted-foreground">{item.label}</dt>
                                <dd className="mt-0.5 break-words font-mono text-xs font-medium tabular-nums text-foreground">
                                  {item.isTotal ? (
                                    <Badge
                                      variant="outline"
                                      className="border-border bg-muted/40 font-mono text-xs font-semibold tabular-nums text-foreground"
                                    >
                                      {item.value}
                                    </Badge>
                                  ) : item.value}
                                </dd>
                              </div>
                            ))}
                          </dl>
                        </div>
                      </article>
                    );
                  })}
                </div>
              </Section>

              <Section
                icon={Sigma}
                className={WIZARD_DOCUMENT_SECTION_CLASS}
                title={tx("Итоги заказа", "Auftragssummen")}
              >
              <dl className="grid overflow-hidden rounded-lg border border-border/70 bg-muted/20 sm:grid-cols-3">
                {[
                  { label: tx("Нетто", "Netto"), value: estimate.net },
                  { label: tx("НДС", "MwSt."), value: estimate.vat },
                  { label: tx("Итого", "Gesamt"), value: estimate.gross, strong: true },
                ].map((item) => (
                  <div key={item.label} className="border-b border-border px-3 py-2 text-right last:border-b-0 sm:border-b-0 sm:border-r sm:last:border-r-0">
                    <dt className={item.strong ? "text-xs font-semibold text-foreground" : "font-mono text-xs text-muted-foreground"}>{item.label}</dt>
                    <dd className={cn("mt-0.5 whitespace-nowrap font-mono text-sm tabular-nums text-foreground", item.strong && "text-[15px] font-semibold")}>
                      {item.strong ? (
                        <Badge
                          variant="outline"
                          className="border-border bg-card px-2 py-0.5 font-mono text-sm font-semibold tabular-nums text-foreground"
                        >
                          {formatMoneyLabel(item.value)}
                        </Badge>
                      ) : formatMoneyLabel(item.value)}
                    </dd>
                  </div>
                ))}
              </dl>
              </Section>
            </div>
          ) : null}

          <DialogFooter className="mx-0 mb-0 border-t border-border bg-card px-4 py-2 pb-[max(0.5rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
            <Button type="button" onClick={() => setServiceReportOpen(false)}>
              {tx("Закрыть", "Schließen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog
        open={Boolean(deleteServiceLine)}
        allowImplicitDismissal
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setDeleteServiceLine(null);
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{tx("Удалить позицию заказа?", "Auftragsposition entfernen?")}</DialogTitle>
            <DialogDescription>
              {tx(
                "Позиция будет удалена, а итоговая сумма заказа пересчитается.",
                "Die Position wird entfernt und die Auftragssumme neu berechnet.",
              )}
            </DialogDescription>
          </DialogHeader>
          <div className="min-w-0 rounded-lg border border-border bg-muted/35 px-3 py-2 text-sm font-medium text-foreground">
            <span className="block truncate" title={deleteServiceLine?.description || undefined}>
              {deleteServiceLine?.description}
            </span>
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => setDeleteServiceLine(null)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              onClick={() => {
                if (!deleteServiceLine) return;
                setCommercialSaveFeedback(null);
                setLines((current) =>
                  current.filter((item) => item.id !== deleteServiceLine.id),
                );
                setDeleteServiceLine(null);
              }}
            >
              <Trash2 aria-hidden="true" className="size-3.5" />
              {tx("Удалить", "Entfernen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog
        open={Boolean(documentPreview)}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) replaceDocumentPreview(null);
        }}
      >
        <DialogContent
          className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[min(calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)),84rem)] sm:max-w-[84rem]"
        >
          <DialogHeader className="shrink-0 border-b border-border px-4 py-3 pr-14 sm:px-5 sm:pr-14">
            <div className="flex min-w-0 items-center justify-between gap-3">
              <div className="min-w-0">
                <DialogTitle title={documentPreview?.title} className="line-clamp-2 break-words text-sm [overflow-wrap:anywhere] sm:text-base">
                  {documentPreview?.title ?? tx("Просмотр документа", "Dokumentvorschau")}
                </DialogTitle>
                <DialogDescription className="sr-only">
                  {tx("Просмотр документа и действия с ним", "Dokumentvorschau und Dokumentaktionen")}
                </DialogDescription>
                {previewedDocument ? (
                  <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                    <LeadWizardDocumentMetadata document={previewedDocument} lang={lang} />
                  </div>
                ) : null}
              </div>
              {documentPreview ? (
                <div className="flex shrink-0 items-center gap-1">
                  {previewPage ? (
                    <div className="mr-2 flex items-center gap-1" data-testid="lead-document-preview-pager">
                      <Button type="button" variant="outline" size="icon-sm" className="pointer-coarse:min-h-11 pointer-coarse:min-w-11" title={tx("Предыдущий", "Vorheriges")} aria-label={tx("Предыдущий", "Vorheriges")} disabled={isBusy} onClick={() => pagePreview(-1)}>
                        <ChevronLeft aria-hidden="true" className="size-3.5" />
                      </Button>
                      <span className="min-w-12 text-center text-xs tabular-nums text-muted-foreground">{previewPage.index + 1} / {previewPage.total}</span>
                      <Button type="button" variant="outline" size="icon-sm" className="pointer-coarse:min-h-11 pointer-coarse:min-w-11" title={tx("Следующий", "Nächstes")} aria-label={tx("Следующий", "Nächstes")} disabled={isBusy} onClick={() => pagePreview(1)}>
                        <ChevronRight aria-hidden="true" className="size-3.5" />
                      </Button>
                    </div>
                  ) : null}
                  <DetachDocumentButton
                    documentId={documentPreview.id}
                    title={documentPreview.title}
                    list={previewList?.map((item) => ({ id: item.id, title: wizardDocumentFilename(item) }))}
                    onDetached={() => replaceDocumentPreview(null)}
                  />
                  {documentPreview.kind === "pdf" ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="icon-sm"
                      title={tx("Открыть PDF в новой вкладке", "PDF in neuem Tab öffnen")}
                      aria-label={tx("Открыть PDF в новой вкладке", "PDF in neuem Tab öffnen")}
                      onClick={() => {
                        setDocumentPreviewError("");
                        const previewWindow = window.open(documentPreview.url, "_blank");
                        if (previewWindow) {
                          previewWindow.opener = null;
                          trackSessionWindow(previewWindow);
                          return;
                        }
                        setDocumentPreviewError(tx(
                          "Браузер заблокировал новую вкладку. Разрешите всплывающие окна или скачайте PDF.",
                          "Der Browser hat den neuen Tab blockiert. Erlauben Sie Pop-ups oder laden Sie die PDF-Datei herunter.",
                        ));
                      }}
                    >
                      <ExternalLink aria-hidden="true" className="size-3.5" />
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    variant="outline"
                    size="icon-sm"
                    title={tx("Скачать файл", "Datei herunterladen")}
                    aria-label={tx("Скачать файл", "Datei herunterladen")}
                    aria-busy={busy === `download-${documentPreview.id}`}
                    disabled={isBusy || !previewedDocument}
                    onClick={() => { if (previewedDocument) void downloadDocument(previewedDocument, true); }}
                  >
                    {busy === `download-${documentPreview.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Download aria-hidden="true" className="size-3.5" />}
                  </Button>
                </div>
              ) : null}
            </div>
          </DialogHeader>
          <div className="flex min-h-0 flex-1 flex-col overflow-hidden bg-muted/30">
            {previewedDocument && previewCurrentVersion && canSignWizardDocument(previewedDocument) && documentPreview?.kind !== "image" ? (
              <div className="shrink-0 px-3 pt-3">
                {signatureEnabled === false ? (
                  // Skribble is off: no electronic signature to offer; the paper signature below stands (QA 2026-10-25).
                  <p className="text-xs leading-5 text-amber-800 dark:text-amber-300" data-testid="lead-wizard-esign-disabled">
                    {tx("Электронная подпись отключена — используйте бумажную подпись", "Elektronische Signatur ist deaktiviert – bitte die Unterschrift auf Papier verwenden")}
                  </p>
                ) : (
                  <DocumentSignatureAction documentId={previewedDocument.id} title={wizardDocumentFilename(previewedDocument)} signed={previewDocumentSigned} onDone={() => { void refreshDocumentsState(); }} />
                )}
              </div>
            ) : null}
            {documentPreview?.kind === "image" ? (
              <ZoomableImage key={documentPreview.url} src={documentPreview.url} alt={documentPreview.title} tx={tx} />
            ) : documentPreview?.kind === "pdf" ? (
              <SignatureDocumentPreview
                documentId={documentPreview.id}
                onReady={ignoreDocumentPreviewReady}
              />
            ) : documentPreview ? (
              <iframe
                title={documentPreview.title}
                src={documentPreview.url}
                sandbox={documentPreviewSandbox(documentPreview.contentType)}
                className="m-3 min-h-0 flex-1 border border-border bg-white"
              />
            ) : null}
          </div>
          {documentPreviewError ? (
            <div role="alert" className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 border-t border-destructive/20 bg-destructive/10 px-4 py-2 text-xs text-destructive sm:px-5">
              <span className="min-w-0 flex-1">{documentPreviewError}</span>
              {documentPreviewJump ? (
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  data-testid="lead-document-preview-jump"
                  onClick={() => {
                    const target = documentPreviewJump;
                    replaceDocumentPreview(null);
                    if (target === PREVIEW_JUMP_RISK) {
                      openValidationIssue({ key: "risk-assessment", step: "payer_compliance", message: "", fieldId: RISK_ASSESSMENT_SECTION_ID });
                    } else if (target === PREVIEW_JUMP_PAYER) {
                      openValidationIssue({ key: "payer-declaration", step: "payer_compliance", message: "", fieldId: PAYER_SECTION_ID });
                    } else if (target) {
                      const authority = target.endsWith(AUTHORITY_JUMP);
                      openRepresentativeIdData(authority ? target.slice(0, -AUTHORITY_JUMP.length) : target, authority ? "authority" : null);
                    }
                  }}
                >
                  {documentPreviewJump === PREVIEW_JUMP_RISK
                    ? tx("Перейти к оценке риска", "Zur Risikobewertung")
                    : documentPreviewJump === PREVIEW_JUMP_PAYER
                      ? goToPayerLabel
                      : documentPreviewJump.endsWith(AUTHORITY_JUMP)
                        ? tx("Загрузить подтверждение полномочий", "Vertretungsnachweis hochladen")
                        : tx("Перейти к данным документа", "Zu den Ausweisdaten")}
                </Button>
              ) : null}
            </div>
          ) : null}
          <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-t border-border px-4 py-3 sm:px-5">
            {previewComplianceKind ? (
              <span role="status">
                <StateMark
                  done={previewDocumentSigned}
                  // An old or archived version waits for nothing (QA 2026-10-31, D-10).
                  label={!previewCurrentVersion && !previewDocumentSigned ? tx("Архивная версия", "Archivierte Version")
                    : previewComplianceKind === "identity"
                    ? previewDocumentSigned ? tx("Проверен", "Geprüft") : tx("Ожидает проверки", "Prüfung offen")
                    : previewDocumentSigned ? tx("Подписан", "Unterzeichnet") : tx("Ожидает подписи", "Unterschrift offen")}
                />
              </span>
            ) : null}
            <div className="ml-auto flex flex-wrap justify-end gap-2">
              <Button type="button" variant="outline" size="sm" onClick={() => replaceDocumentPreview(null)}>
                {tx("К документам", "Zur Dokumentenliste")}
              </Button>
              {previewedDocument && previewCurrentVersion && previewComplianceKind && !previewDocumentSigned
                && signatureNeedsProof(previewedDocument, previewComplianceKind) ? (
                // "Signed" only with the scan of the signed copy (owner decision 2026-10-11).
                <PaperSignatureConfirmButton
                  documentId={previewedDocument.id}
                  title={wizardDocumentFilename(previewedDocument)}
                  lang={lang}
                  size="sm"
                  disabled={isBusy || Boolean(paperSignatureBlocker(previewedDocument))}
                  errorText={(error) => wizardSignatureErrorText(error, tx)}
                  errorAction={(error) => {
                    const jump = signatureErrorJump(error);
                    return jump ? { ...jump, onClick: () => { replaceDocumentPreview(null); jump.onClick(); } } : null;
                  }}
                  onDone={() => {
                    // The scan is a new version of the document: back to the list.
                    replaceDocumentPreview(null);
                    void refreshDocumentsState();
                  }}
                />
              ) : previewedDocument && previewCurrentVersion && previewComplianceKind && !previewDocumentSigned ? (
                <Button
                  type="button"
                  size="sm"
                  disabled={isBusy || (previewComplianceKind === "identity" && Boolean(identityConfirmBlocked))}
                  title={previewComplianceKind === "identity" ? identityConfirmBlocked ?? undefined : undefined}
                  aria-busy={busy === `sign-${previewedDocument.id}`}
                  onClick={() => {
                    if (previewComplianceKind === "framework_contract") void signContract(previewedDocument.id, true);
                    else void signDocument(previewedDocument.id, previewComplianceKind, true);
                  }}
                >
                  {busy === `sign-${previewedDocument.id}` ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FileCheck2 aria-hidden="true" className="size-3.5" />}
                  {busy === `sign-${previewedDocument.id}`
                    ? tx("Подтверждение…", "Wird bestätigt…")
                    : previewComplianceKind === "identity" ? tx("Подтвердить документ", "Dokument bestätigen") : tx("Подтвердить подпись", "Unterschrift bestätigen")}
                </Button>
              ) : null}
            </div>
          </div>
        </DialogContent>
      </Dialog>
      <Dialog
        open={Boolean(deleteDocument)}
        allowImplicitDismissal
        onOpenChange={(nextOpen) => {
          if (nextOpen) return;
          setDeleteDocument(null);
          setDeleteReason("");
          setDeleteError("");
        }}
      >
        <DialogContent className="min-w-0 overflow-hidden sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{tx("Удалить файл?", "Datei löschen?")}</DialogTitle>
            <DialogDescription className="min-w-0 break-all [overflow-wrap:anywhere]">
              {deleteDocument?.original_filename || deleteDocument?.auto_name}
            </DialogDescription>
          </DialogHeader>
          <form
            className="min-w-0 space-y-4"
            onSubmit={(event) => {
              event.preventDefault();
              void deleteWizardDocument();
            }}
          >
            <Field
              required
              label={tx("Причина удаления", "Löschgrund")}
              error={deleteError || undefined}
              errorId="lead-wizard-delete-reason-error"
            >
              <textarea
                className={cn(textareaClass, "min-h-20", deleteError && "border-destructive")}
                value={deleteReason}
                aria-invalid={Boolean(deleteError)}
                aria-describedby={deleteError ? "lead-wizard-delete-reason-error" : undefined}
                onChange={(event) => {
                  setDeleteReason(event.target.value);
                  if (deleteError) setDeleteError("");
                }}
              />
            </Field>
            <DialogFooter>
              <Button type="button" variant="outline" disabled={busy?.startsWith("delete-")} onClick={() => setDeleteDocument(null)}>
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button type="submit" variant="destructive" disabled={busy?.startsWith("delete-")}>
                {busy?.startsWith("delete-") ? <LoaderCircle className="size-3.5 animate-spin" /> : <Trash2 className="size-3.5" />}
                {tx("Удалить файл", "Datei löschen")}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
      <PortalCredentialsDialog
        credentials={issuedPortalAccess}
        created
        lang={lang}
        defaultLanguage={issuedPortalAccess?.language}
        onClose={() => setIssuedPortalAccess(null)}
      />
      {staffPersonTarget && leadId ? (
        <StaffTrustedPersonDialog
          leadId={leadId}
          target={staffPersonTarget}
          lang={lang}
          tx={tx}
          onClose={() => setStaffPersonTarget(null)}
          onAsContact={staffPersonTarget.kind === "add" && !staffPersonTarget.fromContact ? (person) => {
            setStaffPersonTarget(null);
            openNewTrustedContact();
            setTrustedContactFromPeople(true);
            setTrustedContactEditor({ ...emptyTrustedContact(), name: person.name, phone: person.phone, birthDate: person.birthDate });
          } : undefined}
          onSaved={() => {
            const replaced = staffPersonTarget.fromContact;
            reloadStep1Portal();
            // The person is now one record: the wizard's own copy goes.
            if (replaced) void removeTrustedContact(replaced);
          }}
        />
      ) : null}
      <LeadConfirmDialog
        open={Boolean(trustedContactRemoval)}
        testId="lead-contact-remove-dialog"
        title={tx(
          `Удалить «${trustedContactRemoval?.name ?? ""}» из обращения?`,
          `„${trustedContactRemoval?.name ?? ""}“ aus der Anfrage entfernen?`,
        )}
        description={tx(
          "Доступ этого контакта к заявке будет отозван.",
          "Der Zugang dieses Kontakts zur Anfrage wird widerrufen.",
        )}
        confirmLabel={tx("Удалить", "Entfernen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        busy={Boolean(trustedContactRemoval && busy === `remove-contact-${trustedContactRemoval.id}`)}
        onConfirm={() => {
          if (trustedContactRemoval) void removeTrustedContact(trustedContactRemoval);
        }}
        onCancel={() => setTrustedContactRemoval(null)}
      />
      <LeadConfirmDialog
        open={Boolean(gwgDataRemoval)}
        testId="lead-gwg-data-remove-dialog"
        title={tx(
          `Убрать данные GwG у контакта «${gwgDataRemoval?.name ?? ""}»?`,
          `GwG-Angaben von „${gwgDataRemoval?.name ?? ""}“ entfernen?`,
        )}
        description={tx(
          "Сам контакт и документы останутся.",
          "Der Kontakt und die Dokumente bleiben erhalten.",
        )}
        confirmLabel={tx("Убрать данные GwG", "GwG-Angaben entfernen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        busy={Boolean(gwgDataRemoval && busy === `remove-gwg-data-${gwgDataRemoval.id}`)}
        onConfirm={() => {
          if (gwgDataRemoval) void removeRepresentativeGwgData(gwgDataRemoval);
        }}
        onCancel={() => setGwgDataRemoval(null)}
      />
      <LeadConfirmDialog
        open={Boolean(signedTermsAsk)}
        testId="lead-signed-terms-change-dialog"
        title={tx("Изменить подписанные условия заказа?", "Unterschriebene Auftragsbedingungen ändern?")}
        description={signedTermsAsk?.text}
        confirmLabel={tx("Изменить, подпись сбросится", "Ändern, Unterschrift entfällt")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        onConfirm={() => {
          signedTermsAsk?.resolve(true);
          setSignedTermsAsk(null);
        }}
        onCancel={() => {
          signedTermsAsk?.resolve(false);
          setSignedTermsAsk(null);
        }}
      />
      <Dialog
        open={notQualifiedReason !== null}
        onOpenChange={(nextOpen) => {
          if (!nextOpen && busy !== "not_qualified") setNotQualifiedReason(null);
        }}
      >
        <DialogContent className="sm:max-w-md" data-testid="lead-not-qualified-dialog">
          <DialogHeader>
            <DialogTitle>{tx("Обращение не подходит?", "Lead nicht geeignet?")}</DialogTitle>
          </DialogHeader>
          {notQualifiedReason ? (
            <div className="space-y-3">
              <Field label={tx("Причина", "Grund")} required htmlFor="lead-not-qualified-reason">
                <NativeComboboxSelect
                  id="lead-not-qualified-reason"
                  value={notQualifiedReason.choice}
                  className={selectClass}
                  disabled={busy === "not_qualified"}
                  onChange={(event) => {
                    const choice = event.target.value as LeadFailureReasonDraft["choice"];
                    setNotQualifiedError("");
                    setNotQualifiedReason((current) => (current ? { ...current, choice } : current));
                  }}
                >
                  <option value="">{tx("Выберите причину", "Grund auswählen")}</option>
                  {LEAD_FAILURE_REASONS.map((reason) => (
                    <option key={reason.code} value={reason.code}>{tx(reason.ru, reason.de)}</option>
                  ))}
                  <option value={LEAD_FAILURE_REASON_OTHER}>{leadFailureReasonOtherLabel(tx)}</option>
                </NativeComboboxSelect>
              </Field>
              {notQualifiedReason.choice === LEAD_FAILURE_REASON_OTHER ? (
                <Field label={tx("Опишите причину", "Grund beschreiben")} required htmlFor="lead-not-qualified-reason-text">
                  <textarea
                    id="lead-not-qualified-reason-text"
                    className={cn(textareaClass, "min-h-20")}
                    maxLength={LEAD_FAILURE_REASON_MAX_LENGTH}
                    disabled={busy === "not_qualified"}
                    value={notQualifiedReason.text}
                    onChange={(event) => {
                      const text = event.target.value;
                      setNotQualifiedError("");
                      setNotQualifiedReason((current) => (current ? { ...current, text } : current));
                    }}
                  />
                </Field>
              ) : null}
              {notQualifiedError ? (
                <p role="alert" className="text-xs leading-4 text-destructive">{notQualifiedError}</p>
              ) : null}
            </div>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={busy === "not_qualified"}
              onClick={() => setNotQualifiedReason(null)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy === "not_qualified"}
              onClick={() => void markNotQualified()}
            >
              {busy === "not_qualified" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {tx("Не подходит", "Nicht geeignet")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog open={archiveConfirmOpen} onOpenChange={setArchiveConfirmOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{tx("Переместить обращение в архив?", "Lead archivieren?")}</DialogTitle>
            {leadFailureReasonLabel(lead?.failed_outcome?.reason, tx) ? (
              <DialogDescription data-testid="lead-archive-reason">
                {`${tx("Причина", "Grund")}: ${leadFailureReasonLabel(lead?.failed_outcome?.reason, tx)}`}
              </DialogDescription>
            ) : null}
          </DialogHeader>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={busy === "archive"}
              onClick={() => setArchiveConfirmOpen(false)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy === "archive"}
              onClick={() => void archiveLead()}
            >
              {busy === "archive" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Archive className="size-3.5" />}
              {tx("Архивировать", "Archivieren")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog
        open={prospectCandidates != null}
        onOpenChange={(open) => {
          if (!open && !prospectResolutionBusy) {
            setProspectCandidates(null);
            resumeConversionRef.current = false;
            settleProspectWaiters(false);
          }
        }}
      >
        <DialogContent className="sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              {tx("Найден существующий пациент", "Vorhandener Patient gefunden")}
            </DialogTitle>
            <DialogDescription>
              {prospectDuplicateQuestion(prospectCandidates, tx)}
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-2">
            {(prospectCandidates ?? []).map((candidate) => (
              <div
                key={candidate.id}
                className="flex items-center justify-between gap-3 rounded-lg border border-border p-3"
              >
                <div className="min-w-0">
                  <div className="truncate text-sm font-medium">
                    {candidate.first_name} {candidate.last_name}
                  </div>
                  <div className="truncate text-xs text-muted-foreground">
                    {candidate.patient_id}
                    {candidate.birth_date ? ` · ${formatAppDate(candidate.birth_date) || candidate.birth_date}` : ""}
                    {candidate.email ? ` · ${candidate.email}` : ""}
                  </div>
                  <div className="text-xs text-muted-foreground" data-testid="lead-prospect-candidate-match">
                    {tx("Совпадает", "Übereinstimmung")}: {prospectMatchLabel(candidate.matched_on, tx)}
                  </div>
                </div>
                {/* Only the same name and birth date of a patient in the caller's pool can be attached; the server refuses the rest. */}
                {candidate.matched_on?.includes("name_birth_date") !== false && candidate.accessible !== false ? <Button
                  type="button"
                  size="sm"
                  disabled={prospectResolutionBusy}
                  onClick={() => {
                    void (async () => {
                      if (!draft) return;
                      setProspectResolutionBusy(true);
                      setError("");
                      try {
                        const subject = await ensureProspect(draft, {
                          attachPatientId: candidate.id,
                        });
                        await hydrateProspectClinical(
                          subject.patientId,
                          subject.caseId,
                          draft,
                        );
                        setProspectCandidates(null);
                        // The dialog value that ran into the duplicate check is saved now.
                        settleProspectWaiters(true);
                        // The server made the lead a request of that patient: the header (no
                        // purge countdown), the step names and the repeat review follow at once,
                        // not after a reload (QA 2026-10-25, V-A1).
                        await refreshLeadState().catch(() => null);
                        if (resumeConversionRef.current) {
                          resumeConversionRef.current = false;
                          void convertRef.current();
                        }
                      } catch (nextError) {
                        showWizardError(nextError);
                      } finally {
                        setProspectResolutionBusy(false);
                      }
                    })();
                  }}
                >
                  {tx("Привязать", "Verknüpfen")}
                </Button> : null}
              </div>
            ))}
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={prospectResolutionBusy}
              onClick={() => {
                setProspectCandidates(null);
                resumeConversionRef.current = false;
                settleProspectWaiters(false);
              }}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              disabled={prospectResolutionBusy}
              onClick={() => {
                void (async () => {
                  if (!draft) return;
                  setProspectResolutionBusy(true);
                  setError("");
                    try {
                      await ensureProspect(draft, { forceCreate: true });
                      await persistMedicalDraft(draft);
                      setProspectCandidates(null);
                      settleProspectWaiters(true);
                      // «Создать пациента» went on to here: it continues (Z2 BUG-4).
                      if (resumeConversionRef.current) {
                        resumeConversionRef.current = false;
                        void convertRef.current();
                      }
                  } catch (nextError) {
                    showWizardError(nextError);
                  } finally {
                    setProspectResolutionBusy(false);
                  }
                })();
              }}
            >
              {prospectResolutionBusy
                ? <LoaderCircle className="size-3.5 animate-spin" />
                : <Plus className="size-3.5" />}
              {tx("Создать нового пациента", "Neuen Patienten anlegen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </PortalUploadsProvider>
    </WizardDocumentRowErrorProvider>
    </WizardSignatureJumpContext.Provider>
  );
}
