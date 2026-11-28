import { describe, expect, it } from "vitest";

import { PAYER_ID_DATA_CARD_ID, PAYER_READINESS_REASON_CODES } from "./lead-payer";
import {
  ADDRESS_COUNTRY_MISSING_REASON,
  CONTRACT_DETAILS_MISSING_REASON,
  COST_ESTIMATE_OUTDATED_REASON,
  COST_ESTIMATE_WORK_TYPES_REASON,
  SANCTIONS_CONFIRMED_REASON,
  SELF_DISCLOSURE_UNSIGNED_REASON,
  UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON,
  WIZARD_ANCHOR_IDS,
  WIZARD_STEPS,
  initialOrderDocsSubtab,
  normalizeWizardStep,
  readinessReasonOrderSubtab,
  readinessReasonTargetFieldId,
  readinessReasonWizardStep,
} from "./lead-wizard-steps";
import {
  computeLeadNextAction,
  computeWizardStepStatuses,
  type WizardStatusInput,
} from "./lead-wizard-next-action";

const tx = (ru: string) => ru;

const MASTER_IDS = {
  birthDate: "lead-wizard-birth-date",
  legalSex: "lead-wizard-legal-sex",
  email: "lead-wizard-email",
  street: "lead-wizard-street",
  city: "lead-wizard-city",
  zip: "lead-wizard-zip",
};

function baseStatusInput(patch: Partial<WizardStatusInput> = {}): WizardStatusInput {
  return {
    leadId: "lead-1",
    leadConverted: false,
    isRepeatIntake: false,
    isMinor: false,
    masterErrorCount: 0,
    waitingForPatientData: false,
    portalSubmitted: true,
    requestHasContent: true,
    hasSpecialties: true,
    riskHeld: false,
    riskLevel: 1,
    riskStatus: "released",
    payerLinkWaiting: false,
    amlPending: false,
    orderLinesUnsaved: false,
    periodIssueCount: 0,
    quoteAndPrepaymentReady: true,
    openBlockingReasons: [],
    conversionReady: false,
    signingPendingExternal: false,
    ...patch,
  };
}

describe("lead-wizard-steps", () => {
  it("defines exactly 5 steps in logical intake order", () => {
    expect(WIZARD_STEPS.map((s) => s.id)).toEqual([
      "client",
      "request",
      "payer_compliance",
      "order_docs",
      "signing_release",
    ]);
  });

  it("migrates all legacy 7-step IDs cleanly to the 5-step model", () => {
    expect(normalizeWizardStep("master_data")).toBe("client");
    expect(normalizeWizardStep("medical")).toBe("request");
    expect(normalizeWizardStep("service")).toBe("request");
    expect(normalizeWizardStep("documents")).toBe("payer_compliance");
    expect(normalizeWizardStep("order")).toBe("order_docs");
    expect(normalizeWizardStep("commercial")).toBe("order_docs");
    expect(normalizeWizardStep("release")).toBe("signing_release");
    expect(normalizeWizardStep("unknown")).toBe("client");
    expect(normalizeWizardStep(undefined)).toBe("client");
  });

  it("picks the right Step 4 subtab from legacy or saved subtab", () => {
    expect(initialOrderDocsSubtab("order")).toBe("services");
    expect(initialOrderDocsSubtab("commercial")).toBe("docs");
    expect(initialOrderDocsSubtab("order_docs", "docs")).toBe("docs");
    expect(initialOrderDocsSubtab("order_docs", "services")).toBe("services");
  });

  it("maps every known server readiness blocker to the right step, subtab and field anchor", () => {
    const stepExpectations: Array<[string, string, string | undefined, string | undefined]> = [
      ["Birth date is missing", "client", undefined, MASTER_IDS.birthDate],
      ["Legal sex is missing", "client", undefined, MASTER_IDS.legalSex],
      ["Email or phone is required", "client", undefined, MASTER_IDS.email],
      ["Complete street, city and postal code", "client", undefined, MASTER_IDS.street],
      [ADDRESS_COUNTRY_MISSING_REASON, "client", undefined, WIZARD_ANCHOR_IDS.addressCountry],
      ["Identity document is not verified", "client", undefined, WIZARD_ANCHOR_IDS.identityDocument],
      [CONTRACT_DETAILS_MISSING_REASON, "client", undefined, WIZARD_ANCHOR_IDS.identityDocument],
      ["Requested specialty is missing", "request", undefined, WIZARD_ANCHOR_IDS.serviceSpecialties],
      ["Risk assessment waits for a staff decision", "payer_compliance", undefined, WIZARD_ANCHOR_IDS.riskAssessmentSection],
      [SANCTIONS_CONFIRMED_REASON, "payer_compliance", undefined, WIZARD_ANCHOR_IDS.riskAssessmentSection],
      [UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON, "payer_compliance", undefined, WIZARD_ANCHOR_IDS.riskAssessmentSection],
      ["Enhanced due diligence document is missing", "payer_compliance", undefined, WIZARD_ANCHOR_IDS.enhancedCheckSection],
      ["Enhanced due diligence document is not signed", "payer_compliance", undefined, WIZARD_ANCHOR_IDS.enhancedCheckSection],
      ["Payer declaration is missing", "payer_compliance", undefined, WIZARD_ANCHOR_IDS.payerSection],
      ["Third-party payer is not identified", "payer_compliance", undefined, WIZARD_ANCHOR_IDS.payerPaperPath],
      ["Payer identity document data are not entered", "payer_compliance", undefined, PAYER_ID_DATA_CARD_ID],
      ["Payer identity document has expired", "payer_compliance", undefined, PAYER_ID_DATA_CARD_ID],
      ["Order needs at least one valid service", "order_docs", "services", WIZARD_ANCHOR_IDS.orderServiceSelect],
      [COST_ESTIMATE_WORK_TYPES_REASON, "order_docs", "services", WIZARD_ANCHOR_IDS.costEstimateWorkTypes],
      ["Quote is not accepted", "order_docs", "services", WIZARD_ANCHOR_IDS.quoteSection],
      ["Privacy practices consent is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.privacyConsent],
      ["Healthcare consent is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.healthcareConsent],
      ["Signed DSGVO document is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.privacyDocument],
      ["Signed confidentiality release is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.confidentialityRelease],
      [SELF_DISCLOSURE_UNSIGNED_REASON, "order_docs", "docs", WIZARD_ANCHOR_IDS.selfDisclosureSection],
      ["Payer GwG sheet is not signed", "order_docs", "docs", WIZARD_ANCHOR_IDS.gwgSheetsSection],
      ["Framework contract document is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.frameworkDocument],
      ["Order document is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.orderDocument],
      ["Order cost estimate document is missing", "order_docs", "docs", WIZARD_ANCHOR_IDS.orderCostEstimateDocument],
      [COST_ESTIMATE_OUTDATED_REASON, "order_docs", "docs", WIZARD_ANCHOR_IDS.costEstimateDocument],
      ["Framework contract is not signed", "signing_release", undefined, WIZARD_ANCHOR_IDS.signingPackage],
      ["Customer order signature is missing", "signing_release", undefined, WIZARD_ANCHOR_IDS.orderSignatures],
      ["Agency order signature is missing", "signing_release", undefined, WIZARD_ANCHOR_IDS.orderSignatures],
      ["Cost assumption declaration is missing", "signing_release", undefined, WIZARD_ANCHOR_IDS.payerSigningFlow],
      ["Cost assumption declaration is not signed", "signing_release", undefined, WIZARD_ANCHOR_IDS.payerSigningFlow],
    ];

    for (const [reason, expectedStep, expectedSubtab, expectedField] of stepExpectations) {
      expect(readinessReasonWizardStep(reason), reason).toBe(expectedStep);
      expect(readinessReasonOrderSubtab(reason), reason).toBe(expectedSubtab);
      expect(
        readinessReasonTargetFieldId(reason, { street: "", city: "", specialties: ["cardiology"] }, MASTER_IDS),
        reason,
      ).toBe(expectedField);
    }

    // Ensure every payer readiness reason is explicitly mapped.
    for (const payerReason of Object.keys(PAYER_READINESS_REASON_CODES)) {
      const target = readinessReasonWizardStep(payerReason);
      expect(["payer_compliance", "signing_release"]).toContain(target);
    }
  });
});

describe("lead-wizard-next-action", () => {
  it("marks waiting on client portal as 'waiting' (info), NOT an error, and suggests parallel work", () => {
    const input = baseStatusInput({
      waitingForPatientData: true,
      portalSubmitted: false,
      hasSpecialties: false,
      openBlockingReasons: ["Birth date is missing", "Legal sex is missing", "Requested specialty is missing"],
    });
    const statuses = computeWizardStepStatuses(input, tx);
    expect(statuses.client.kind).toBe("waiting");
    const next = computeLeadNextAction(input, tx);
    expect(next.tone).toBe("info");
    expect(next.actor).toBe("client");
    expect(next.targetStep).toBe("request");
  });

  it("marks waiting on third-party payer link as 'waiting' and guides staff to Step 4A services", () => {
    const input = baseStatusInput({
      payerLinkWaiting: true,
      openBlockingReasons: ["Third-party payer is not identified", "Order needs at least one valid service"],
      quoteAndPrepaymentReady: false,
    });
    const statuses = computeWizardStepStatuses(input, tx);
    expect(statuses.payer_compliance.kind).toBe("waiting");
    expect(statuses.order_docs.kind).toBe("attention");
    const next = computeLeadNextAction(input, tx);
    expect(next.tone).toBe("info");
    expect(next.actor).toBe("payer");
    expect(next.targetStep).toBe("order_docs");
    expect(next.targetSubtab).toBe("services");
  });

  it("prioritizes risk review hold as an error pointing straight to Step 3 risk assessment", () => {
    const input = baseStatusInput({
      riskHeld: true,
      riskLevel: 2,
      riskStatus: "review_required",
      openBlockingReasons: ["Risk assessment waits for a staff decision"],
    });
    const statuses = computeWizardStepStatuses(input, tx);
    expect(statuses.payer_compliance.kind).toBe("attention");
    const next = computeLeadNextAction(input, tx);
    expect(next.tone).toBe("error");
    expect(next.actor).toBe("reviewer");
    expect(next.targetStep).toBe("payer_compliance");
    expect(next.targetFieldId).toBe(WIZARD_ANCHOR_IDS.riskAssessmentSection);
  });

  it("marks empty optional Step 2 cleanly when specialty is chosen and no medical notes entered", () => {
    const input = baseStatusInput({
      requestHasContent: false,
      hasSpecialties: true,
      conversionReady: true,
    });
    const statuses = computeWizardStepStatuses(input, tx);
    expect(statuses.request.kind).toBe("optional");
    expect(statuses.signing_release.kind).toBe("done");
    const next = computeLeadNextAction(input, tx);
    expect(next.tone).toBe("success");
    expect(next.targetStep).toBe("signing_release");
  });

  it("marks converted leads as read-only done across all steps", () => {
    const input = baseStatusInput({ leadConverted: true });
    const statuses = computeWizardStepStatuses(input, tx);
    expect(statuses.client.kind).toBe("done");
    expect(statuses.payer_compliance.kind).toBe("done");
    expect(statuses.order_docs.kind).toBe("done");
    expect(statuses.signing_release.kind).toBe("done");
    const next = computeLeadNextAction(input, tx);
    expect(next.tone).toBe("success");
    expect(next.actor).toBe("done");
  });
});
