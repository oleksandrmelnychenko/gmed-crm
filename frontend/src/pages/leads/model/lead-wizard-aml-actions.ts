import type { Dispatch, MutableRefObject, SetStateAction } from "react";

import { countryCodeFromStoredValue, countryLabel } from "@/components/ui/country-select";
import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { apiFetch } from "@/lib/api";
import type { DocumentItem } from "@/pages/documents/model/types";

import { fetchLeadPortalIntake } from "../data/lead-portal-intake-api";
import {
  AUTOMATIC_BLACKLIST_RISK_REASON,
  isBlacklistCountry,
  withoutStaleCountryFindings,
} from "./enhanced-check";
import { amlPrefillFromLeadAnswers, applyAmlLeadPrefill } from "./enhanced-check-prefill";
import { amlCountryBoxes, amlRiskForCountries } from "./lead-wizard-helpers";
import type {
  AmlEnhancedDueDiligenceDraft,
  Draft,
  WizardDocumentKind,
} from "./lead-wizard-types";
import type { useLeadEnhancedCheck } from "./use-lead-enhanced-check";
import type { useLeadPayerLink } from "./use-lead-payer-link";
import type { useRiskCountryLists } from "./use-risk-country-lists";
import { PEP_SUBJECT_PATIENT, withPepReview, withoutPepReviewStamp } from "./pep-review";

export interface LeadWizardAmlActionsContext {
  leadId: string | null;
  lastPersistedLeadIdRef: MutableRefObject<string | null>;
  draft: Draft | null;
  amlRisk: ReturnType<typeof amlRiskForCountries>;
  amlRequired: boolean;
  enhancedCheck: ReturnType<typeof useLeadEnhancedCheck>["check"];
  riskCountryLists: ReturnType<typeof useRiskCountryLists>;
  payerCountries: readonly string[];
  representativeAmlCountries: readonly string[];
  payerLink: ReturnType<typeof useLeadPayerLink>;
  reloadPayer: () => Promise<unknown>;
  reloadPayerLink: ReturnType<typeof useLeadPayerLink>["reload"];
  wizardDocuments: Record<WizardDocumentKind, DocumentItem[]>;
  amlRiskFindingTouchedRef: MutableRefObject<boolean>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setError: Dispatch<SetStateAction<string>>;
  setAmlSheetError: Dispatch<SetStateAction<string>>;
  setAmlSheetOpen: Dispatch<SetStateAction<boolean>>;
  setAmlReviewers: Dispatch<SetStateAction<{ id: string; name: string }[]>>;
  clearServerValidation: () => void;
}

export function useLeadWizardAmlActions(ctx: LeadWizardAmlActionsContext) {
  const {
    leadId,
    lastPersistedLeadIdRef,
    draft,
    amlRisk,
    amlRequired,
    enhancedCheck,
    riskCountryLists,
    payerCountries,
    representativeAmlCountries,
    payerLink,
    reloadPayer,
    reloadPayerLink,
    wizardDocuments,
    amlRiskFindingTouchedRef,
    setDraft,
    setError,
    setAmlSheetError,
    setAmlSheetOpen,
    setAmlReviewers,
    clearServerValidation,
  } = ctx;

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
    const previousAmlCountries = new Set(amlRisk?.countries ?? []);
    const newBlacklistCountry = nextRisk?.countries.some((code) => (
      isBlacklistCountry(code, riskCountryLists) && !previousAmlCountries.has(code)
    )) ?? false;
    const affectedThirdCountry = nextRisk?.countries
      .map((code) => countryLabel(code, "de"))
      .join(", ") ?? "";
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
        riskReason: current.amlEnhancedDueDiligence.riskReason || (
          nextRisk.tier === "blacklist"
            ? AUTOMATIC_BLACKLIST_RISK_REASON
            : ""
        ),
      } : {
        ...current.amlEnhancedDueDiligence,
        affectedThirdCountry: "",
        highRiskCountryResident: false,
        highRiskCountryTransaction: current.amlEnhancedDueDiligence.affectedThirdCountry
          ? false
          : current.amlEnhancedDueDiligence.highRiskCountryTransaction,
      },
    } : current);
    if (newBlacklistCountry && leadId) {
      setAmlSheetError("");
      setAmlSheetOpen(true);
      void prefillAmlFromLeadAnswers();
    }
  }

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
      void 0;
    }
  }

  function openAmlSheet() {
    const affectedThirdCountry = amlRisk?.countries
      .map((code) => countryLabel(code, "de"))
      .join(", ") ?? "";
    const riskFindingFollowsRule = !amlRiskFindingTouchedRef.current
      && wizardDocuments.enhanced_due_diligence.length === 0;
    setDraft((current) => {
      if (!current) return current;
      const boxes = amlCountryBoxes(riskCountryLists, current.country, current.citizenships, [...payerCountries, ...representativeAmlCountries]);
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
    void reloadPayer();
    void prefillAmlFromLeadAnswers({ fresh: true });
    void loadAmlReviewers();
  }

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
        pepReviews: withoutPepReviewStamp(current.amlEnhancedDueDiligence.pepReviews, PEP_SUBJECT_PATIENT),
      },
    } : current);
  }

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

  return {
    patchAml,
    handleAmlCountryChange,
    prefillAmlFromLeadAnswers,
    openAmlSheet,
    loadAmlReviewers,
    handleAmlPepChange,
    handleAmlPepReviewChange,
  };
}

export { useLeadWizardAmlActions as createLeadWizardAmlActions };
