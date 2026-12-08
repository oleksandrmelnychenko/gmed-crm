import type { UiTextValues } from "@/lib/i18n";

import type { OrderPlanningStep, OrderSectionKey } from "../sections";

export type OrderBlockingReasonTranslation = {
  key: string;
  values?: UiTextValues;
};

export type OrderReadinessGate =
  | "process"
  | "planning"
  | "execution"
  | "followup";

export function isOrderReadinessGateApplicable(
  phase: string | null | undefined,
  gate: OrderReadinessGate,
) {
  switch (gate) {
    case "process":
    case "planning":
      return phase === "intake";
    case "execution":
      return phase === "execution";
    case "followup":
      return phase === "closure";
  }
}

/** The server's reason for an outdated signed estimate (orders.rs `ESTIMATE_OUTDATED_REASON`). */
export const ESTIMATE_OUTDATED_REASON =
  "The signed cost estimate no longer matches the order; a new estimate must be signed";

/** The server's reason after a change reset the signatures (orders.rs `SIGNATURE_RESET_REASON`). */
export const SIGNATURE_RESET_REASON =
  "Services changed after signing: the Einzelauftrag and the cost estimate must be signed again";

/**
 * The reasons of the next step plus the process-gate reasons that hold every
 * phase: signatures reset by a change of the services must be renewed also
 * in «Уточнение потребности» and «Исполнение» (QA3 C S2-3), first in the list.
 */
export function withStandingBlockingReasons(
  reasons: readonly string[],
  processReasons: readonly string[] | null | undefined,
): string[] {
  const standing = (processReasons ?? []).filter(
    (reason) => reason === SIGNATURE_RESET_REASON && !reasons.includes(reason),
  );
  return [...standing, ...reasons];
}

const EXACT_REASON_KEYS: Record<string, string> = {
  "Order signatures are still incomplete":
    "orders_blocking_signatures_incomplete",
  // Owner 2026-11-19: services added to a signed order reset the signatures.
  [SIGNATURE_RESET_REASON]: "orders_blocking_signature_reset",
  // Owner 2026-11-11: execution starts on a current signed estimate.
  [ESTIMATE_OUTDATED_REASON]: "orders_blocking_estimate_outdated",
  "Advance invoice exists but payment is still missing":
    "orders_blocking_advance_invoice_missing_payment",
  "Treatment plan must be finalized before execution":
    "orders_blocking_treatment_plan_not_final",
  "At least one confirmed medical appointment is required":
    "orders_blocking_medical_appointment_required",
  "Required non-medical services still need a confirmed booking":
    "orders_blocking_non_medical_booking_required",
  "Interpreter is required but not assigned yet":
    "orders_blocking_interpreter_not_assigned",
  "Assigned interpreter has not confirmed yet":
    "orders_blocking_interpreter_not_confirmed",
  "Interpreter briefing is still pending":
    "orders_blocking_interpreter_briefing_pending",
  "Preparation documents still need to be sent":
    "orders_blocking_preparation_documents_pending",
  "Patient arrival or execution start is not recorded yet":
    "orders_blocking_patient_arrival_missing",
  "Medical execution must be completed and backed by delivered appointments or services":
    "orders_blocking_medical_execution_incomplete",
  "Required non-medical services still need execution confirmation":
    "orders_blocking_non_medical_execution_missing",
  "Interpreter-supported execution still needs completion or report confirmation":
    "orders_blocking_interpreter_execution_incomplete",
  "Execution deviations or incidents must be resolved or marked as not required":
    "orders_blocking_execution_deviations_unresolved",
  "Results, Arztbrief or final patient handoff still need to be released":
    "orders_blocking_results_handoff_unreleased",
  "Doctor-directed follow-up is required but not scheduled yet":
    "orders_blocking_doctor_followup_unscheduled",
  "1-week follow-up is not scheduled yet":
    "orders_blocking_1w_followup_unscheduled",
  "1-month follow-up is not scheduled yet":
    "orders_blocking_1m_followup_unscheduled",
  "6-month follow-up is not scheduled yet":
    "orders_blocking_6m_followup_unscheduled",
  "Package-end follow-up is required but not scheduled yet":
    "orders_blocking_package_end_followup_unscheduled",
  "No follow-up reminder, task or appointment has been launched yet":
    "orders_blocking_no_followup_launched",
  "Primary contact is missing": "orders_blocking_primary_contact_missing",
  "Residence or address country is missing": "orders_blocking_country_missing",
  "Preferred language is missing": "orders_blocking_preferred_language_missing",
  "Compliance status is not completed": "orders_blocking_compliance_incomplete",
  "DSGVO/compliance documents are not signed":
    "orders_blocking_compliance_documents_unsigned",
  // Existing-customer re-check (patients.rs `load_patient_recheck_readiness`).
  "Medical confidentiality release is not signed":
    "orders_blocking_confidentiality_release_unsigned",
  "Identity is not verified": "orders_blocking_identity_unverified",
  "Valid contract documentation is missing":
    "orders_blocking_contract_documentation_missing",
  "Patient is still in debt-management hold": "orders_blocking_debt_hold",
  "Existing-customer re-check is not required before the first operational order":
    "orders_blocking_existing_customer_recheck_not_required",
};

const OPEN_DEBT_REASON_KEYS: Record<string, string> = {
  "Debt-management review is still open": "orders_debt_reason_review_open",
  "Debt-management payment plan is still open":
    "orders_debt_reason_payment_plan_open",
  "Debt-management is still awaiting payment confirmation":
    "orders_debt_reason_awaiting_payment_open",
  "Debt-management escalation is still open":
    "orders_debt_reason_escalated_open",
};

const OVERDUE_DEBT_REASON_KEYS: Record<string, string> = {
  "require debt-management review": "orders_debt_reason_review_overdue",
  "are in payment-plan handling": "orders_debt_reason_payment_plan_overdue",
  "are awaiting payment confirmation":
    "orders_debt_reason_awaiting_payment_overdue",
  "are in escalated debt-management": "orders_debt_reason_escalated_overdue",
};

// Follow-up milestones in the server's blocking reasons (label -> key suffix).
const FOLLOWUP_MILESTONE_REASON_SUFFIX: Record<string, string> = {
  "Doctor follow-up": "doctor",
  "1-week follow-up": "1w",
  "1-month follow-up": "1m",
  "6-month follow-up": "6m",
  "Package-end follow-up": "package_end",
};
const FOLLOWUP_VISIT_OPEN_REASON =
  /^(Doctor follow-up|1-week follow-up|1-month follow-up|6-month follow-up|Package-end follow-up) visit on (\d{2}\.\d{2}\.\d{4}) is still open$/;
const FOLLOWUP_BEFORE_DATE_REASON =
  /^(1-week follow-up|1-month follow-up|6-month follow-up) cannot be completed before (\d{2}\.\d{2}\.\d{4})$/;

/**
 * A follow-up milestone that cannot count as completed yet: a visit of it is
 * still open (completion follows the visits) or its planned date is ahead.
 */
function followupCompletionReason(reason: string): OrderBlockingReasonTranslation | null {
  const openVisit = reason.match(FOLLOWUP_VISIT_OPEN_REASON);
  if (openVisit) {
    return {
      key: `orders_blocking_followup_visit_open_${FOLLOWUP_MILESTONE_REASON_SUFFIX[openVisit[1]]}`,
      values: { date: openVisit[2] },
    };
  }
  const beforeDate = reason.match(FOLLOWUP_BEFORE_DATE_REASON);
  if (beforeDate) {
    return {
      key: `orders_blocking_followup_before_date_${FOLLOWUP_MILESTONE_REASON_SUFFIX[beforeDate[1]]}`,
      values: { date: beforeDate[2] },
    };
  }
  return null;
}

// A consent the patient revoked (owner decision 2026-10-12): the re-check
// names the Berlin day of the revocation (patients.rs `consent_revocation_reason`).
const CONSENT_REVOKED_REASON =
  /^(DSGVO consent|Medical confidentiality release) was revoked on (\d{2}\.\d{2}\.\d{4})$/;
const CONSENT_REVOKED_REASON_KEYS: Record<string, string> = {
  "DSGVO consent": "orders_blocking_dsgvo_consent_revoked",
  "Medical confidentiality release": "orders_blocking_confidentiality_release_revoked",
};

export function resolveOrderBlockingReason(
  reason: string,
): OrderBlockingReasonTranslation | null {
  const exactKey = EXACT_REASON_KEYS[reason];
  if (exactKey) return { key: exactKey };

  const consentRevoked = reason.match(CONSENT_REVOKED_REASON);
  if (consentRevoked) {
    return {
      key: CONSENT_REVOKED_REASON_KEYS[consentRevoked[1]],
      values: { date: consentRevoked[2] },
    };
  }

  const followupCompletion = followupCompletionReason(reason);
  if (followupCompletion) return followupCompletion;

  const patientDebtHold = reason.match(
    /^(\d+) overdue invoice\(s\) keep the patient in debt-management hold$/,
  );
  if (patientDebtHold) {
    return {
      key: "orders_debt_reason_patient_hold",
      values: { count: Number(patientDebtHold[1]) },
    };
  }

  const overdueDebt = reason.match(
    /^(\d+) overdue invoice\(s\) (require debt-management review|are in payment-plan handling|are awaiting payment confirmation|are in escalated debt-management)(?:; next review .+)?$/,
  );
  if (overdueDebt) {
    return {
      key:
        OVERDUE_DEBT_REASON_KEYS[overdueDebt[2]] ??
        "orders_debt_reason_review_overdue",
      values: { count: Number(overdueDebt[1]) },
    };
  }

  const normalizedDebtReason = reason.replace(/; next review .+$/, "");
  const openDebtKey = OPEN_DEBT_REASON_KEYS[normalizedDebtReason];
  if (openDebtKey) return { key: openDebtKey };

  const executionChecklist = reason.match(
    /^(\d+) execution checklist item\(s\) remain open$/,
  );
  if (executionChecklist) {
    return {
      key: "orders_blocking_execution_checklist_open_count",
      values: { count: Number(executionChecklist[1]) },
    };
  }

  // Billing closure (owner decision 2026-09-28): approved services invoiced
  // and no open patient invoice before follow-up or completion.
  const approvedUninvoiced = reason.match(
    /^(\d+) approved service item\(s\) are not invoiced yet$/,
  );
  if (approvedUninvoiced) {
    return {
      key: "orders_blocking_approved_services_uninvoiced_count",
      values: { count: Number(approvedUninvoiced[1]) },
    };
  }
  const packageOverage = reason.match(/^(\d+) approved package overage\(s\) are not invoiced yet$/);
  if (packageOverage) {
    return {
      key: "orders_blocking_package_overage_uninvoiced_count",
      values: { count: Number(packageOverage[1]) },
    };
  }
  const overageNoQuote = reason.match(/^(\d+) approved package overage\(s\) have no quote to bill them$/);
  if (overageNoQuote) {
    return {
      key: "orders_blocking_package_overage_no_quote_count",
      values: { count: Number(overageNoQuote[1]) },
    };
  }
  const overageNoPrice = reason.match(/^(\d+) approved package overage\(s\) have no price$/);
  if (overageNoPrice) {
    return {
      key: "orders_blocking_package_overage_no_price_count",
      values: { count: Number(overageNoPrice[1]) },
    };
  }
  const pendingOverage = reason.match(/^(\d+) package overage\(s\) still await a decision$/);
  if (pendingOverage) {
    return {
      key: "orders_blocking_package_overage_pending_count",
      values: { count: Number(pendingOverage[1]) },
    };
  }
  const conciergeUninvoiced = reason.match(
    /^(\d+) billable concierge service\(s\) are not invoiced yet$/,
  );
  if (conciergeUninvoiced) {
    return {
      key: "orders_blocking_concierge_services_uninvoiced_count",
      values: { count: Number(conciergeUninvoiced[1]) },
    };
  }
  const draftInvoices = reason.match(/^(\d+) draft patient invoice\(s\) are not issued yet$/);
  if (draftInvoices) {
    return {
      key: "orders_blocking_draft_invoices_count",
      values: { count: Number(draftInvoices[1]) },
    };
  }
  const unpaidInvoice = reason.match(/^Patient invoice (.+) is not paid yet \((\w+)\)$/);
  if (unpaidInvoice) {
    return {
      key: "orders_blocking_patient_invoice_unpaid",
      values: { number: unpaidInvoice[1] },
    };
  }

  const missingDocuments = reason.match(
    /^(\d+) required patient document\(s\) are missing$/,
  );
  if (missingDocuments) {
    return {
      key: "orders_blocking_missing_required_patient_documents_count",
      values: { count: Number(missingDocuments[1]) },
    };
  }

  return null;
}

const PLANNING_REASONS = new Set([
  "Treatment plan must be finalized before execution",
  "At least one confirmed medical appointment is required",
  "Required non-medical services still need a confirmed booking",
  "Interpreter is required but not assigned yet",
  "Assigned interpreter has not confirmed yet",
  "Interpreter briefing is still pending",
  "Preparation documents still need to be sent",
]);

const EXECUTION_REASONS = new Set([
  "Patient arrival or execution start is not recorded yet",
  "Medical execution must be completed and backed by delivered appointments or services",
  "Required non-medical services still need execution confirmation",
  "Interpreter-supported execution still needs completion or report confirmation",
  "Execution deviations or incidents must be resolved or marked as not required",
]);

// Results handoff and the follow-up schedule are recorded in the follow-up
// section ("Наблюдение"), not in execution.
const FOLLOWUP_REASONS = new Set([
  "Results, Arztbrief or final patient handoff still need to be released",
  "Doctor-directed follow-up is required but not scheduled yet",
  "1-week follow-up is not scheduled yet",
  "1-month follow-up is not scheduled yet",
  "6-month follow-up is not scheduled yet",
  "Package-end follow-up is required but not scheduled yet",
  "No follow-up reminder, task or appointment has been launched yet",
]);

// Completion blockers of the last phase: the follow-up milestones are closed
// in the follow-up section as well.
const COMPLETION_FOLLOWUP_REASONS = new Set([
  "Follow-up state has not been prepared",
  "Doctor follow-up must be completed or marked not required",
  "1-week follow-up must be completed or marked not required",
  "1-month follow-up must be completed or marked not required",
  "6-month follow-up must be completed or marked not required",
  "Package-end follow-up must be completed or marked not required",
  "Results handoff must be completed or marked not required",
]);

// Follow-up milestones are planned in the milestone planner of the follow-up
// section, not in the calendar.
const FOLLOWUP_MILESTONE_REASONS = new Set([
  "1-week follow-up is not scheduled yet",
  "1-month follow-up is not scheduled yet",
  "6-month follow-up is not scheduled yet",
  "No follow-up reminder, task or appointment has been launched yet",
  "1-week follow-up must be completed or marked not required",
  "1-month follow-up must be completed or marked not required",
  "6-month follow-up must be completed or marked not required",
]);

/** DOM id of the follow-up milestone planner (see `OrderFollowupMilestones`). */
export const FOLLOWUP_MILESTONES_ANCHOR_ID = "order-followup-milestones";

/** DOM id of the compact readiness & gates block in the order overview. */
export const READINESS_GATES_ANCHOR_ID = "order-readiness-gates";

/**
 * DOM ids of the blocks of the planning section that resolve a planning
 * blocker: the appointments of the order, the plan agreement, the
 * interpreters and the planning controls (preparation documents, briefing).
 */
export const PLANNING_ANCHOR_IDS = {
  appointments: "order-planning-appointments",
  nonMedical: "order-planning-non-medical",
  planAgreement: "order-planning-plan-agreement",
  interpreters: "order-planning-interpreters",
  control: "order-planning-control",
} as const;

// A planning blocker opens the block where it is resolved, not the top of
// the section (QA 2026-11-10: all "Open" links led to the same place).
const PLANNING_REASON_ANCHORS: Record<string, string> = {
  "Treatment plan must be finalized before execution": PLANNING_ANCHOR_IDS.planAgreement,
  "At least one confirmed medical appointment is required": PLANNING_ANCHOR_IDS.appointments,
  "Required non-medical services still need a confirmed booking": PLANNING_ANCHOR_IDS.nonMedical,
  "Interpreter is required but not assigned yet": PLANNING_ANCHOR_IDS.interpreters,
  "Assigned interpreter has not confirmed yet": PLANNING_ANCHOR_IDS.interpreters,
  "Interpreter briefing is still pending": PLANNING_ANCHOR_IDS.control,
  "Preparation documents still need to be sent": PLANNING_ANCHOR_IDS.control,
};

const PLANNING_REASON_STEPS: Record<string, OrderPlanningStep> = {
  "At least one confirmed medical appointment is required": "appointments",
  "Required non-medical services still need a confirmed booking": "appointments",
  "Treatment plan must be finalized before execution": "plan",
  "Interpreter is required but not assigned yet": "interpreters",
  "Assigned interpreter has not confirmed yet": "interpreters",
  "Interpreter briefing is still pending": "interpreters",
  "Preparation documents still need to be sent": "interpreters",
};

/**
 * Planning sub-step that resolves a planning blocker (`appointments`, `plan`,
 * or `interpreters`), or null if the blocker is outside planning.
 */
export function orderBlockingReasonPlanningStep(reason: string): OrderPlanningStep | null {
  if (reason in PLANNING_REASON_STEPS) {
    return PLANNING_REASON_STEPS[reason];
  }
  if (/^\d+ required patient document\(s\) are missing$/.test(reason)) {
    return "interpreters";
  }
  return null;
}

/**
 * Sub-tab inside the target order workspace section (`services` / `invoices`
 * inside `commercial`, `milestones` / `tasks` inside `followup`), if any.
 */
export function orderBlockingReasonSubTab(reason: string): string | null {
  if (
    /^\d+ execution checklist item\(s\) remain open$/.test(reason) ||
    /^\d+ workflow checklist item\(s\) are still open$/.test(reason)
  ) {
    return "tasks";
  }
  if (
    reason === ESTIMATE_OUTDATED_REASON ||
    /^\d+ service item\(s\) are not approved or invoiced$/.test(reason) ||
    /^\d+ approved package overage\(s\) have no quote to bill them$/.test(reason)
  ) {
    return "services";
  }
  if (isPatientInvoiceBlockingReason(reason)) {
    return "invoices";
  }
  if (
    FOLLOWUP_REASONS.has(reason) ||
    COMPLETION_FOLLOWUP_REASONS.has(reason) ||
    followupCompletionReason(reason)
  ) {
    return "milestones";
  }
  return null;
}

/**
 * Element inside the target section that resolves the blocker, if any: the
 * "Open" link scrolls to it after opening the section.
 */
export function orderBlockingReasonAnchor(reason: string): string | null {
  const planningAnchor = PLANNING_REASON_ANCHORS[reason];
  if (planningAnchor) return planningAnchor;
  if (FOLLOWUP_MILESTONE_REASONS.has(reason)) return FOLLOWUP_MILESTONES_ANCHOR_ID;
  // The 1-week / 1-month / 6-month contacts are closed in the planner.
  const completion = reason.match(FOLLOWUP_VISIT_OPEN_REASON) ?? reason.match(FOLLOWUP_BEFORE_DATE_REASON);
  return completion && /^\d-(week|month) follow-up$/.test(completion[1])
    ? FOLLOWUP_MILESTONES_ANCHOR_ID
    : null;
}

/**
 * Order workspace section where a lifecycle blocker is resolved; the "Open"
 * link of the blocker list navigates there. Reasons are the server's texts.
 */
/**
 * Blockers about patient billing: approved services without an invoice,
 * draft or unpaid patient invoices. They are resolved inside the commercial
 * workspace's patient invoices sub-tab (or on the patient invoices page).
 */
export function isPatientInvoiceBlockingReason(reason: string): boolean {
  return (
    /^\d+ approved service item\(s\) are not invoiced yet$/.test(reason) ||
    /^\d+ approved package overage\(s\) are not invoiced yet$/.test(reason) ||
    /^\d+ draft patient invoice\(s\) are not issued yet$/.test(reason) ||
    /^Patient invoice .+ is not paid yet \(\w+\)$/.test(reason)
  );
}

/**
 * An approved overage without a price can only be declined, on the patient's
 * invoices tab (QA 2026-11-01, Z1 N2).
 */
export function isOverageDeclineBlockingReason(reason: string): boolean {
  return /^\d+ approved package overage\(s\) have no price$/.test(reason);
}

/** A pending overage is approved or declined on the patient's invoices tab. */
export function isPendingOverageBlockingReason(reason: string): boolean {
  return /^\d+ package overage\(s\) still await a decision$/.test(reason);
}

/** What the order gate shows beside the prepayment status: a paid one its amount, not the rest of 0. */
export function prepaymentGateAmount(tracking: { status: string; required_amount: string; remaining_amount: string }) {
  return tracking.status === "paid" ? tracking.required_amount : tracking.remaining_amount;
}

/** Reasons in one line; each text ends with its own full stop (QA 2026-11-01: «2.; 1 …»). */
export function joinBlockingReasons(reasons: string[]) {
  return reasons.map((reason) => reason.trim().replace(/\.$/, "")).join("; ");
}

export function orderBlockingReasonSection(reason: string): OrderSectionKey {
  if (
    PLANNING_REASONS.has(reason) ||
    /^\d+ required patient document\(s\) are missing$/.test(reason)
  ) {
    return "planning";
  }
  // Checklist items are worked off in the order task list ("Наблюдение и задачи" → "Чеклист и задачи").
  if (
    /^\d+ execution checklist item\(s\) remain open$/.test(reason) ||
    /^\d+ workflow checklist item\(s\) are still open$/.test(reason)
  ) {
    return "followup";
  }
  // A new estimate, unapproved services, overages without quote, or patient invoices live in the commercial hub.
  if (reason === ESTIMATE_OUTDATED_REASON) return "commercial";
  // The new versions of the Einzelauftrag and the estimate are made and
  // signed from the order overview (its «Устарел» banner).
  if (reason === SIGNATURE_RESET_REASON) return "overview";
  // Services still planned or delivered are approved, invoiced or cancelled
  // in the commercial hub's service list.
  if (/^\d+ service item\(s\) are not approved or invoiced$/.test(reason)) {
    return "commercial";
  }
  // Without a quote the service goes on the order first (QA 2026-11-01, Z1 N2).
  if (/^\d+ approved package overage\(s\) have no quote to bill them$/.test(reason)) {
    return "commercial";
  }
  // Open billing is closed in the commercial hub's patient invoices sub-tab.
  if (isPatientInvoiceBlockingReason(reason)) {
    return "commercial";
  }
  if (EXECUTION_REASONS.has(reason)) return "execution";
  if (
    FOLLOWUP_REASONS.has(reason) ||
    COMPLETION_FOLLOWUP_REASONS.has(reason) ||
    followupCompletionReason(reason)
  ) {
    return "followup";
  }
  return "overview";
}
