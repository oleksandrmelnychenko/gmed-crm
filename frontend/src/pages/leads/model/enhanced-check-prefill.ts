import type { AssetOriginEvidence } from "@/pages/documents/model/asset-origin-evidence";

import type { LeadGwgIdentification, LeadPortalEnhancedDetails } from "../data/lead-portal-intake-api";
import type { StaffPayerQuestionnaire } from "../data/lead-payer-link-api";

export type AmlLeadAnswers = {
  identification: LeadGwgIdentification | null | undefined;
  enhancedDetails: LeadPortalEnhancedDetails | null | undefined;
  payer: StaffPayerQuestionnaire | null | undefined;
  countryName: (code: string) => string;
};

export type AmlPrefillTarget = {
  assetOriginEvidence: AssetOriginEvidence[];
  additionalContractPartnerInfo: string;
  pepContractPartner: boolean;
  pepStatusChecked: boolean;
  pepOfficeFunction: string;
  pepAssetOrigin: string;
  sanctionsLinks: string;
};

export type AmlLeadPrefill = {
  evidence: AssetOriginEvidence[];
  contractPartnerInfo: string;
  pepSelf: boolean;
  pepOfficeFunction: string;
  pepAssetOrigin: string;
  sanctionsLinks: string;
};

const clean = (value: string | null | undefined) => value?.trim() ?? "";
const joined = (parts: readonly (string | null | undefined)[], separator: string) =>
  parts.map(clean).filter(Boolean).join(separator);

function sanctionsLinkKindLabel(kind: string | null | undefined): string {
  switch (kind) {
    case "family":
      return "familiär";
    case "business":
      return "geschäftlich";
    case "ownership":
      return "Beteiligung / Eigentum";
    case "other":
      return "sonstige Verbindung";
    default:
      return clean(kind);
  }
}

function sentPayer(payer: StaffPayerQuestionnaire | null | undefined) {
  return payer && (payer.submitted_at || payer.state === "submitted") ? payer : null;
}

function payerName(payer: StaffPayerQuestionnaire) {
  const answers = payer.answers;
  return clean(answers.organisation_name) || joined([answers.first_name, answers.last_name], " ");
}

export function amlPrefillFromLeadAnswers(input: AmlLeadAnswers): AmlLeadPrefill {
  const identification = input.identification ?? null;
  const details = input.enhancedDetails ?? null;
  const payer = sentPayer(input.payer);

  const patientInfo = details
    ? joined([
        details.answers.occupation ? `Beruf: ${clean(details.answers.occupation)}` : "",
        details.answers.sector ? `Branche: ${clean(details.answers.sector)}` : "",
      ], "; ")
    : "";
  const payerInfo = payer
    ? joined([
        payer.answers.occupation ? `Beruf: ${clean(payer.answers.occupation)}` : "",
        payer.answers.industry ? `Branche: ${clean(payer.answers.industry)}` : "",
      ], "; ")
    : "";
  const payerLabel = payer ? payerName(payer) : "";
  const contractPartnerInfo = payerInfo
    ? joined([
        patientInfo ? `Patient/in: ${patientInfo}` : "",
        `Zahler/in${payerLabel ? ` (${payerLabel})` : ""}: ${payerInfo}`,
      ], "\n")
    : patientInfo;

  const evidence: AssetOriginEvidence[] = [];
  const addEvidence = (documents: readonly { id: string; file_name: string }[] | undefined) => {
    for (const document of documents ?? []) {
      if (!document.id || evidence.some((item) => item.documentId === document.id)) continue;
      evidence.push({ documentId: document.id, filename: document.file_name });
    }
  };
  addEvidence(details?.funds_proof_documents);
  addEvidence(payer?.funds_proof_documents);

  const pepSelf = identification?.pep_self === true;
  const pepRelated = identification?.pep_related === true;
  let pepOfficeFunction = "";
  if (pepSelf || pepRelated) {
    const office = joined([
      identification?.pep_office,
      identification?.pep_country ? input.countryName(identification.pep_country) : "",
      identification?.pep_period,
    ], ", ") || joined([pepSelf ? identification?.pep_self_details : identification?.pep_related_details], "");
    const relationship = !pepSelf && pepRelated
      ? `Familienmitglied / nahestehende Person einer PeP${identification?.pep_relationship ? ` (${clean(identification.pep_relationship)})` : ""}`
      : "";
    pepOfficeFunction = joined([relationship, office], ": ");
  }
  const pepAssetOrigin = pepSelf || pepRelated ? clean(identification?.pep_wealth_origin) : "";

  const sanctionsLines: string[] = [];
  if (identification?.sanctions_links === true) {
    const link = joined([
      identification.sanctions_link_name,
      identification.sanctions_link_kind ? `(${sanctionsLinkKindLabel(identification.sanctions_link_kind)})` : "",
    ], " ");
    const text = joined([link, identification.sanctions_link_since_extent], " – ") || clean(identification.sanctions_links_details);
    sanctionsLines.push(`Angabe der Patientin/des Patienten: ${text || "Verbindung angegeben, keine Einzelheiten"}`);
  }
  if (payer?.answers.sanctions_links === true) {
    const name = payerName(payer);
    const text = clean(payer.answers.sanctions_links_details);
    sanctionsLines.push(`Angabe der zahlenden Person${name ? ` (${name})` : ""}: ${text || "Verbindung angegeben, keine Einzelheiten"}`);
  }

  return {
    evidence,
    contractPartnerInfo,
    pepSelf,
    pepOfficeFunction,
    pepAssetOrigin,
    sanctionsLinks: sanctionsLines.join("\n"),
  };
}

export function applyAmlLeadPrefill<T extends AmlPrefillTarget>(form: T, prefill: AmlLeadPrefill): T {
  const fill = (current: string, value: string) => (current.trim() ? current : value || current);
  return {
    ...form,
    assetOriginEvidence: form.assetOriginEvidence.length > 0 ? form.assetOriginEvidence : prefill.evidence,
    additionalContractPartnerInfo: fill(form.additionalContractPartnerInfo, prefill.contractPartnerInfo),
    pepOfficeFunction: fill(form.pepOfficeFunction, prefill.pepOfficeFunction),
    pepAssetOrigin: fill(form.pepAssetOrigin, prefill.pepAssetOrigin),
    sanctionsLinks: fill(form.sanctionsLinks, prefill.sanctionsLinks),
  };
}
