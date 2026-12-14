import type { Dispatch, RefObject, SetStateAction } from "react";

import { PAYER_ID_DATA_CARD_ID, PAYER_SECTION_ID } from "../../model/lead-payer";
import type { OrderDocsSubtab } from "../../model/lead-wizard-steps";
import {
  CONFIDENTIALITY_RELEASE_ID,
  COST_ESTIMATE_DOCUMENT_ID,
  COST_ESTIMATE_WORK_TYPES_ID,
  COST_THRESHOLD_ID,
  FRAMEWORK_DOCUMENT_ID,
  GWG_SHEETS_SECTION_ID,
  HEALTHCARE_CONSENT_ID,
  ORDER_COST_ESTIMATE_DOCUMENT_ID,
  ORDER_DATE_FROM_ID,
  ORDER_DATE_TO_ID,
  ORDER_DOCUMENT_ID,
  ORDER_SERVICE_SELECT_ID,
  PREPAYMENT_AMOUNT_ID,
  PRIVACY_CONSENT_ID,
  PRIVACY_DOCUMENT_ID,
  QUOTE_SECTION_ID,
  SELF_DISCLOSURE_SECTION_ID,
  type StepId,
  type ValidationIssue,
} from "../../model/lead-wizard-types";
import { scrollLeadWizardStepTo } from "./lead-wizard-shell";

const ORDER_SERVICES_FIELD_IDS = new Set<string>([
  ORDER_DATE_FROM_ID,
  ORDER_DATE_TO_ID,
  ORDER_SERVICE_SELECT_ID,
  PREPAYMENT_AMOUNT_ID,
  QUOTE_SECTION_ID,
  COST_ESTIMATE_WORK_TYPES_ID,
]);

const ORDER_DOCS_FIELD_IDS = new Set<string>([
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
]);

export function inferOrderDocsSubtab(fieldId?: string): OrderDocsSubtab | undefined {
  if (!fieldId) return undefined;
  if (ORDER_SERVICES_FIELD_IDS.has(fieldId)) return "services";
  if (ORDER_DOCS_FIELD_IDS.has(fieldId)) return "docs";
  return undefined;
}

export interface WizardFocusTargets {
  setStep: Dispatch<SetStateAction<StepId>>;
  setOrderDocsSubtab: Dispatch<SetStateAction<OrderDocsSubtab>>;
  stepPanelRef: RefObject<HTMLElement | null>;
}

export function useWizardFocusHelpers({
  setStep,
  setOrderDocsSubtab,
  stepPanelRef,
}: WizardFocusTargets) {
  function openValidationIssue(issue: ValidationIssue) {
    setStep(issue.step);
    if (issue.step === "order_docs") {
      const targetSubtab = issue.subtab ?? inferOrderDocsSubtab(issue.fieldId);
      if (targetSubtab) setOrderDocsSubtab(targetSubtab);
    }
    const fieldId = issue.fieldId;
    if (!fieldId) return;
    let attempts = 0;
    const keepFocus = (field: HTMLElement, frames: number) => {
      const active = document.activeElement;
      if (
        active !== field &&
        (active === document.body || active?.getAttribute("role") === "dialog")
      ) {
        field.focus({ preventScroll: true });
      }
      if (frames < 10) {
        window.requestAnimationFrame(() => keepFocus(field, frames + 1));
      }
    };
    const focusField = () => {
      const field =
        document.getElementById(fieldId) ??
        (fieldId === PAYER_ID_DATA_CARD_ID && attempts >= 10
          ? document.getElementById(PAYER_SECTION_ID)
          : null);
      const panel = stepPanelRef.current;
      if (field && panel?.contains(field)) {
        scrollLeadWizardStepTo(panel, field);
        field.focus({ preventScroll: true });
        window.requestAnimationFrame(() => keepFocus(field, 0));
      } else if (++attempts < 120) {
        window.requestAnimationFrame(focusField);
      }
    };
    window.requestAnimationFrame(focusField);
  }

  function openRepresentativeIdData(
    representativeId: string,
    focus: "identity" | "authority" | null = null,
  ) {
    setStep("client");
    window.requestAnimationFrame(() =>
      window.requestAnimationFrame(() => {
        const authority =
          focus === "authority" && representativeId !== "patient"
            ? document.querySelector<HTMLElement>(
                `[data-testid="lead-representative-upload-authority-${representativeId}"]`,
              )
            : null;
        const form =
          authority ??
          document.querySelector<HTMLElement>(
            representativeId === "patient"
              ? '[data-testid="lead-id-data"]'
              : `[data-testid="lead-representative-id-data-${representativeId}"]`,
          );
        const card = form?.closest("details");
        if (card) card.open = true;
        const panel = stepPanelRef.current;
        if (!form || !panel?.contains(form)) return;
        const field = authority
          ? form.querySelector<HTMLElement>("button, label[for]")
          : form.querySelector<HTMLElement>("select, input");
        scrollLeadWizardStepTo(panel, field ?? form);
        field?.focus({ preventScroll: true });
      }),
    );
  }

  return { openValidationIssue, openRepresentativeIdData };
}
