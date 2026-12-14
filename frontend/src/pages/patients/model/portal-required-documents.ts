const CONSENT_RULE_KEY = /(consent|einverst|einwillig|dsgvo|gdpr|privacy|schweigepflicht|confidentiality)/;

function normalizedRuleKey(key: string) {
  return key.trim().toLowerCase().replace(/[\s-]+/g, "_");
}

export function isConsentRuleKey(key: string): boolean {
  return CONSENT_RULE_KEY.test(normalizedRuleKey(key));
}

type RequiredDocumentRule = { key: string; fulfilled: boolean };
type MissingDocumentRule = { key: string; label: string };

/**
 * The required documents as the patient can act on them (global QA
 * 2026-11-10): the block counted a consent as missing ("fulfilled 1/2", "1
 * required document is missing") although no upload of the portal fulfils
 * it. `own*` count the rules the patient fulfils with an upload;
 * `consentsMissing` are the consents GMED sends for signing, named apart.
 */
export function portalRequiredDocumentProgress(alerts: {
  required_documents: readonly RequiredDocumentRule[];
  missing_documents: readonly MissingDocumentRule[];
}): {
  ownTotal: number;
  ownFulfilled: number;
  ownMissing: MissingDocumentRule[];
  consentsMissing: MissingDocumentRule[];
} {
  const own = alerts.required_documents.filter((rule) => !isConsentRuleKey(rule.key));
  return {
    ownTotal: own.length,
    ownFulfilled: own.filter((rule) => rule.fulfilled).length,
    ownMissing: alerts.missing_documents.filter((rule) => !isConsentRuleKey(rule.key)),
    consentsMissing: alerts.missing_documents.filter((rule) => isConsentRuleKey(rule.key)),
  };
}

export function missingDocumentHints(keys: readonly string[]): {
  upload: boolean;
  consent: boolean;
} {
  const consent = keys.some(isConsentRuleKey);
  const upload = keys.some((key) => !isConsentRuleKey(key));
  return { upload, consent };
}
