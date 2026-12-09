import {
  formatEnumLabelFromKeys,
  getLang,
  t as getTranslations,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";

export const LEAD_SOURCE_LABEL_KEYS = {
  manual: "lead_source_manual",
  existing_patient: "lead_source_existing_patient",
  agent: "lead_source_agent",
  website: "lead_source_website",
  apply: "lead_source_website_wizard",
  website_wizard: "lead_source_website_wizard",
  wizard: "lead_source_website_wizard",
  // The public questionnaire (website_questionnaire; older rows: questionnaire, oprosnik).
  website_questionnaire: "lead_source_website_questionnaire",
  questionnaire: "lead_source_website_questionnaire",
  oprosnik: "lead_source_website_questionnaire",
  website_contact: "lead_source_visitor_facade",
  website_contact_form: "lead_source_visitor_facade",
  website_form: "lead_source_visitor_facade",
  contact_form: "lead_source_visitor_facade",
  visitor_facade: "lead_source_visitor_facade",
  referral: "lead_source_referral",
  phone: "lead_source_phone",
  email: "lead_source_email",
  whatsapp: "lead_source_whatsapp",
  partner: "lead_source_partner",
  social_media: "lead_source_social_media",
  google_ads: "lead_source_google_ads",
  facebook: "lead_source_facebook",
  instagram: "lead_source_instagram",
  walk_in: "lead_source_walk_in",
  other: "lead_source_other",
} satisfies Partial<Record<string, TranslationKey>>;

export function normalizeLeadOrigin(value: string | null | undefined) {
  return value?.trim().toLowerCase().replace(/[-\s]+/g, "_") ?? "";
}

export function leadSourceLabel(
  source: string | null | undefined,
  translations?: Translations,
) {
  const active = translations ?? getTranslations(getLang());
  const normalizedSource = normalizeLeadOrigin(source);
  // An anonymised lead keeps the placeholder source "Deleted" (QA 2026-10-11 N-17): no source to name.
  if (normalizedSource === "deleted") return active.common_not_set;
  return formatEnumLabelFromKeys(normalizedSource, LEAD_SOURCE_LABEL_KEYS, active);
}
