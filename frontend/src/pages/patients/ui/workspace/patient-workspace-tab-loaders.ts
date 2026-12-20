export const loadPatientProfileTab = () => import("../sections/patient-profile-section");
export const loadPatientOperationalSpotlight = () => import("../sections/patient-operational-spotlight");
export const loadPatientOverviewCard = () => import("../sections/patient-overview-card");
export const loadCustomFieldsSection = () => import("@/components/custom-fields/custom-fields-section");
export const loadPatientCuratorsTab = () => import("../sections/patient-curators-tab");
export const loadPatientRelationsTab = () => import("../sections/patient-relations-tab");
export const loadPatientOrdersTab = () => import("../sections/patient-orders-tab");
export const loadPatientAppointmentsTab = () => import("../sections/patient-appointments-tab");
export const loadPatientClinicalTab = () => import("../sections/patient-clinical-tab");
export const loadPatientMedicationAiTab = () => import("../sections/patient-medication-ai-tab");
export const loadPatientImagingTab = () => import("../sections/patient-imaging-tab");
export const loadPatientDocumentsTab = () => import("../sections/patient-documents-tab");
export const loadPatientContractsTab = () => import("../sections/patient-contracts-tab");
export const loadPatientInvoicesTab = () => import("../sections/patient-invoices-tab");
export const loadPatientFinanceTab = () => import("../sections/patient-finance-tab");
export const loadPatientBillingTab = () => import("../sections/patient-billing-tab");
export const loadPatientWorkflowTab = () => import("../sections/patient-workflow-section");
export const loadPatientTimelineTab = () => import("../sections/patient-timeline-section");
export const loadRepeatIntakePicker = () => import("./repeat-intake-picker");
export const loadLeadWizard = () => import("@/pages/leads/ui/lead-wizard");

export function preloadPatientWorkspaceTab(tab: string) {
  switch (tab) {
    case "profile":
      void loadPatientProfileTab();
      void loadPatientOperationalSpotlight();
      void loadPatientOverviewCard();
      void loadCustomFieldsSection();
      break;
    case "curators":
      void loadPatientCuratorsTab();
      break;
    case "relations":
      void loadPatientRelationsTab();
      break;
    case "orders":
      void loadPatientOrdersTab();
      break;
    case "appointments":
      void loadPatientAppointmentsTab();
      break;
    case "clinical":
      void loadPatientClinicalTab();
      break;
    case "imaging":
      void loadPatientImagingTab();
      break;
    case "medication-ai":
      void loadPatientMedicationAiTab();
      break;
    case "documents":
      void loadPatientDocumentsTab();
      break;
    case "contracts":
      void loadPatientContractsTab();
      break;
    case "invoices":
      void loadPatientInvoicesTab();
      break;
    case "finance":
      void loadPatientFinanceTab();
      break;
    case "billing":
      void loadPatientBillingTab();
      break;
    case "workflow":
      void loadPatientWorkflowTab();
      break;
    case "timeline":
      void loadPatientTimelineTab();
      break;
    default:
      break;
  }
}
