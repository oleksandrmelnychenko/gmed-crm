import type { StepId } from "@/pages/patient-lead/lead-request-steps";

export type ClientFormSection =
  | "person"
  | "birth"
  | "representation"
  | "identity"
  | "economic_interest"
  | "enhanced_details"
  | "relationship_proof"
  | "follow_up"
  | "legal"
  | "disclosure"
  | "consents"
  | "billing"
  | "payer_organisation"
  | "services";

export function clientFormStepOf(section: ClientFormSection): StepId {
  switch (section) {
    case "person":
    case "representation":
      return "person";
    case "identity":
      return "identity";
    case "billing":
    case "payer_organisation":
      return "billing";
    case "services":
      return "services";
    case "disclosure":
      return "disclosure";
    case "consents":
      return "documents";
    case "birth":
    case "economic_interest":
    case "enhanced_details":
    case "relationship_proof":
    case "follow_up":
    case "legal":
      return "follow_up";
  }
}

export const CLIENT_FORM_SERVICE_DRAFT_KEYS = ["serviceNeeds", "serviceComments", "serviceNotes", "programDateFrom"] as const;
