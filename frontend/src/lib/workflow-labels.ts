type L = (key: string) => string;

const ITEM_TEXT_MAP: Record<string, string> = {
  profile_verification: "workflow_item_profile_verification",
  compliance_readiness: "workflow_item_compliance_readiness",
  document_pack_review: "workflow_item_document_pack_review",
  language_support_needs: "workflow_item_language_support_needs",
  scope_review: "workflow_item_scope_review",
  provider_shortlist: "workflow_item_provider_shortlist",
  intake_prerequisites: "workflow_item_intake_prerequisites",
  supporting_documents: "workflow_item_supporting_documents",
  leistungen_tracking: "workflow_item_leistungen_tracking",
  concierge_handoff: "workflow_item_concierge_handoff",
  closure_readiness: "workflow_item_closure_readiness",
  closure_notes: "workflow_item_closure_notes",
  followup_plan: "workflow_item_followup_plan",
  final_release: "workflow_item_final_release",
};

const CHECKLIST_GROUP_MAP: Record<string, string> = {
  patient_intake: "workflow_group_patient_intake",
  order_discovery: "workflow_group_order_discovery",
  order_intake: "workflow_group_order_intake",
  order_execution: "workflow_group_order_execution",
  order_closure: "workflow_group_order_closure",
  order_followup: "workflow_group_order_followup",
};

export function localizeWorkflowItemText(
  itemKey: string | null | undefined,
  fallbackText: string,
  l: L,
): string {
  if (!itemKey) return fallbackText;
  const entry = ITEM_TEXT_MAP[itemKey];
  if (entry) return l(entry);
  return fallbackText;
}

const ORDER_PHASE_TEXT_MAP: Record<string, string> = {
  discovery: "orders_bedarfsklarung",
  intake: "orders_aufnahme",
  execution: "orders_durchfuhrung",
  closure: "orders_abschluss",
  followup: "orders_nachsorge",
};

export function orderPhaseTextKey(phase: string | null | undefined): string | null {
  return phase ? (ORDER_PHASE_TEXT_MAP[phase] ?? null) : null;
}

export function localizeWorkflowGroupLabel(
  checklistKey: string | null | undefined,
  fallbackLabel: string,
  l: L,
): string {
  if (!checklistKey) return fallbackLabel;
  const entry = CHECKLIST_GROUP_MAP[checklistKey];
  if (entry) return l(entry);
  return fallbackLabel;
}
