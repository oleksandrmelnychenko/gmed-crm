import {
  ClipboardCheck,
  ClipboardList,
  Files,
  FileText,
  FlaskConical,
  IdCard,
  Languages,
  Mail,
  Receipt,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { portalFilterClass } from "@/components/ui/portal-tab-style";
import { HeadingMarker } from "@/components/ui/section-heading";
import { Banner, CountBadge, StatusBadge } from "@/components/ui-shell";
import { formatPluralCount, type Lang, type Translations } from "@/lib/i18n";
import type { PortalLang } from "@/lib/portal-i18n";
import { localizeRequiredDocumentLabel } from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import {
  PORTAL_DOCUMENT_CATEGORY_TABS,
  type PortalDocumentCategoryKey,
} from "@/pages/patients/model/portal-document-categories";
import type { PortalDocumentAlertsSummary } from "@/pages/patients/model/portal-shared";

import { isIdentityRuleKey } from "../../model/portal-documents-model";
import type { portalRequiredDocumentProgress } from "../../model/portal-required-documents";
import { PortalComplete, PortalSection as Section } from "../portal-page-layout";

export function PortalDocumentRequiredSection({
  documentAlerts,
  requiredProgress,
  lang,
  portalLang,
  t,
  l,
  onStartIdentityUpload,
}: {
  documentAlerts: PortalDocumentAlertsSummary;
  requiredProgress: ReturnType<typeof portalRequiredDocumentProgress>;
  lang: Lang;
  portalLang: PortalLang;
  t: Translations;
  l: (key: string) => string;
  onStartIdentityUpload: () => void;
}) {
  return (
    <Section
      icon={ClipboardCheck}
      title={t.portal_documents_required_documents}
      className="p-3 sm:p-3"
      accessory={
        requiredProgress.ownTotal > 0 ? (
          <CountBadge>
            {t.portal_documents_fulfilled}: {requiredProgress.ownFulfilled}/
            {requiredProgress.ownTotal}
          </CountBadge>
        ) : undefined
      }
    >
      {documentAlerts.document_pack_complete || documentAlerts.missing_documents.length === 0 ? (
        <PortalComplete>{t.portal_documents_your_minimum_document_pack_is_complete}</PortalComplete>
      ) : requiredProgress.ownMissing.length === 0 ? (
        <div className="space-y-2" data-testid="portal-documents-consents-pending">
          <PortalComplete>{l("portal_documents_own_complete_consents_pending")}</PortalComplete>
          <p className="text-sm text-muted-foreground" data-testid="portal-documents-consent-hint">
            {l("portal_documents_consent_sent_by_gmed")}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            {requiredProgress.consentsMissing.map((item) => (
              <StatusBadge key={item.key} tone="neutral">
                {localizeRequiredDocumentLabel(item.key, item.label, l)}
              </StatusBadge>
            ))}
          </div>
        </div>
      ) : (
        <Banner tone="warning" withIcon>
          <div className="space-y-3">
            <div>
              <p className="font-semibold">
                {portalLang === "en" || portalLang === "es"
                  ? (requiredProgress.ownMissing.length === 1
                      ? t.portal_documents_missing_required_document_one
                      : t.portal_documents_missing_required_document_many
                    ).replace("{count}", String(requiredProgress.ownMissing.length))
                  : formatPluralCount(lang, requiredProgress.ownMissing.length, {
                      one: t.portal_documents_missing_required_document_one,
                      few: t.portal_documents_missing_required_document_many,
                      many: t.portal_documents_missing_required_document_many,
                    })}
              </p>
              <p className="mt-1 text-sm">
                {t.portal_documents_use_the_upload_form_below_to_send_the_missing_items_to_your_care}
              </p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {requiredProgress.ownMissing.map((item) => (
                <StatusBadge key={item.key} tone="warning">
                  {localizeRequiredDocumentLabel(item.key, item.label, l)}
                </StatusBadge>
              ))}
              {requiredProgress.ownMissing.some((item) => isIdentityRuleKey(item.key)) ? (
                <Button
                  type="button"
                  variant="outline"
                  className="min-h-11 w-full rounded-lg sm:h-8 sm:min-h-0 sm:w-auto"
                  onClick={onStartIdentityUpload}
                >
                  <IdCard className="size-4" />
                  {t.portal_documents_upload_identity_document}
                </Button>
              ) : null}
            </div>
            {requiredProgress.consentsMissing.length > 0 ? (
              <div className="space-y-1.5">
                <p className="text-sm" data-testid="portal-documents-consent-hint">
                  {l("portal_documents_consent_sent_by_gmed")}
                </p>
                <div className="flex flex-wrap items-center gap-2">
                  {requiredProgress.consentsMissing.map((item) => (
                    <StatusBadge key={item.key} tone="neutral">
                      {localizeRequiredDocumentLabel(item.key, item.label, l)}
                    </StatusBadge>
                  ))}
                </div>
              </div>
            ) : null}
          </div>
        </Banner>
      )}
    </Section>
  );
}

export function PortalDocumentCategoryBar({
  activeCategory,
  categoryCounts,
  t,
  l,
  onSelectCategory,
}: {
  activeCategory: PortalDocumentCategoryKey;
  categoryCounts: Map<PortalDocumentCategoryKey, number>;
  t: Translations;
  l: (key: string) => string;
  onSelectCategory: (category: PortalDocumentCategoryKey) => void;
}) {
  return (
    <div className="rounded-xl border border-border/60 bg-card p-1.5">
      <div
        role="group"
        aria-label={t.portal_documents_category}
        className="flex snap-x flex-nowrap items-center gap-1.5 overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden sm:flex-wrap sm:justify-center sm:overflow-visible"
      >
        {PORTAL_DOCUMENT_CATEGORY_TABS.map((tab) => {
          const count = categoryCounts.get(tab.key) ?? 0;
          const label = l(tab.labelKey);
          const CategoryIcon = {
            all: Files,
            correspondence: Mail,
            consents: FileText,
            analyses: FlaskConical,
            conclusions: ClipboardList,
            invoices: Receipt,
            translations: Languages,
          }[tab.key];
          return (
            <button
              key={tab.key}
              type="button"
              aria-pressed={activeCategory === tab.key}
              onClick={() => onSelectCategory(tab.key)}
              className={cn(
                portalFilterClass(activeCategory === tab.key),
                "min-h-11 shrink-0 snap-start whitespace-nowrap px-3 sm:min-h-9 sm:px-2.5",
              )}
            >
              <CategoryIcon aria-hidden="true" className="size-4 shrink-0" />
              <span>{label}</span>
              {activeCategory === tab.key && <HeadingMarker />}
              {count > 0 ? (
                <span
                  className={cn(
                    "rounded-full px-1.5 font-mono text-[11px] leading-5",
                    activeCategory === tab.key
                      ? "bg-foreground/8 text-foreground"
                      : "bg-muted text-muted-foreground",
                  )}
                >
                  {count}
                </span>
              ) : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
