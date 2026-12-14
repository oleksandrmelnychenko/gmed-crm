import type { StepId } from "../../model/lead-wizard-types";

export const loadStepRequest = () => import("./step-request");
export const loadStepOrderDocs = () => import("./step-order-docs");
export const loadStepSigningRelease = () => import("./step-signing-release");

export function preloadWizardStep(step: StepId): void {
  if (step === "request") {
    void loadStepRequest();
  } else if (step === "order_docs") {
    void loadStepOrderDocs();
  } else if (step === "signing_release") {
    void loadStepSigningRelease();
  }
}
