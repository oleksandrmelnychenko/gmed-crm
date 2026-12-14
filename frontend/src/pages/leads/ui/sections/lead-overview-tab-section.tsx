import { Badge } from "@/components/ui/badge";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { StatusBadge } from "@/components/ui-shell";
import type { LeadDetail } from "@/lib/api/types";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { LinkedTasksSection } from "@/pages/concierge/linked-tasks-section";
import {
  complianceTone,
  failedOutcomeTone,
  leadStatusTone,
} from "../../appearance/status-appearance";
import { deletedLeadLabel, isAnonymizedLead, leadDisplayName } from "../../model/lead-display-name";
import { trustedContactRelationLabel } from "../../model/lead-trusted-contacts";
import {
  complianceSignedWithoutDocument,
  sanctionsConfirmedReasonText,
  useLeadLabels,
} from "../../model/leads-model";
import {
  joinLeadFullNameParts,
  leadDetailDateOfBirth,
  omitZeroPlaceholder,
  type LeadTranslator,
} from "../../model/leads-page-helpers";
import type { LeadPermissions } from "../../model/types";
import { LeadUncountedParentsNotice } from "../lead-uncounted-parents-notice";
import {
  LeadBanner,
  LeadDetailCard,
  LeadSectionTitle,
  leadDetailCardClass,
} from "./lead-detail-primitives";

export function LeadOverviewTabSection({
  detail,
  detailIsMinor,
  detailIsConverted,
  detailSanctionsConfirmed,
  canOpenTaskManager,
  permissions,
  lang,
  locale,
  t,
  tx,
  onReload,
}: {
  detail: LeadDetail;
  detailIsMinor: boolean;
  detailIsConverted: boolean;
  detailSanctionsConfirmed: boolean;
  canOpenTaskManager: boolean;
  permissions: LeadPermissions;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onReload: () => void;
}) {
  const {
    complianceStatusLabel,
    dashOrValue,
    failedOutcomeLabel,
    formatDate,
    leadLanguageLabel,
    leadSourceLabel,
    leadTypeLabel,
    legalSexLabel,
    statusLabel,
    yesNo,
  } = useLeadLabels();

  return (
    <>
      <section className={leadDetailCardClass("p-4")}>
        <div className="flex flex-wrap items-center gap-2">
          <StatusBadge tone={leadStatusTone(detail.qualification_status)}>
            {statusLabel(detail.qualification_status, t)}
          </StatusBadge>
          <StatusBadge tone={complianceTone(detail.compliance_status)}>
            {`${t.lead_compliance_status}: ${complianceStatusLabel(detail.compliance_status, t)}`}
          </StatusBadge>
          {complianceSignedWithoutDocument(detail) ? (
            <StatusBadge tone="warning">
              {t.lead_compliance_signed_without_document}
            </StatusBadge>
          ) : null}
          {detailIsMinor ? (
            <StatusBadge tone="info">{tx("Несовершеннолетний", "Minderjährig")}</StatusBadge>
          ) : null}
          {detailSanctionsConfirmed ? (
            <StatusBadge tone="error">
              {tx("Санкции: подтверждённое совпадение", "Sanktionen: bestätigter Treffer")}
            </StatusBadge>
          ) : null}
          {detail.failed_outcome.status !== "none" ? (
            <StatusBadge tone={failedOutcomeTone(detail.failed_outcome.status)}>
              {failedOutcomeLabel(detail.failed_outcome.status, t)}
            </StatusBadge>
          ) : null}
          {detail.converted_patient_id && detail.qualification_status !== "converted" ? (
            <StatusBadge tone="success">{statusLabel("converted", t)}</StatusBadge>
          ) : null}
        </div>
        <h2 className="mt-4 text-2xl font-semibold text-foreground">
          {leadDisplayName(detail, tx)}
        </h2>
        <p className="mt-2 text-sm text-muted-foreground">
          {t.users_created} {formatDate(detail.created_at, locale, t.common_not_set)}
        </p>
        {detailSanctionsConfirmed ? (
          <div className="mt-3" data-testid="lead-detail-sanctions-confirmed">
            <LeadBanner tone="error">{sanctionsConfirmedReasonText(tx)}</LeadBanner>
          </div>
        ) : null}
      </section>

      <section className={leadDetailCardClass("p-4")}>
        <LeadSectionTitle>{t.lead_section_contact_origin}</LeadSectionTitle>
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard label={t.patients_email} value={detail.email || t.common_not_set} />
          <LeadDetailCard label={t.field_phone} value={detail.phone || t.common_not_set} />
          <LeadDetailCard label={t.lead_type} value={leadTypeLabel(detail, t)} />
          <LeadDetailCard label={t.leads_source} value={leadSourceLabel(detail.source, t)} />
          <LeadDetailCard
            label={t.providers_country}
            value={countryNameForDisplay(detail.country, lang) || t.common_not_set}
          />
          {detail.console_promoted_at ? (
            <LeadDetailCard
              label={t.lead_console_promoted_at}
              value={formatDate(detail.console_promoted_at, locale, t.common_not_set)}
            />
          ) : null}
        </div>
      </section>

      {canOpenTaskManager ? (
        <LinkedTasksSection
          leadId={detail.id}
          patientId={detail.converted_patient_id ?? undefined}
          readOnly={!permissions.canEdit}
          className="border border-border/70"
        />
      ) : null}

      {detail.intake_source === "visitor_facade" || detail.intake_source === "website_contact" ? (
        <section className={leadDetailCardClass("p-4")}>
          <div className="flex flex-wrap items-center gap-2">
            <Badge
              variant="outline"
              className={cn(
                "rounded-full",
                detail.intake_source === "website_contact"
                  ? "border-amber-200 bg-amber-50 text-amber-700"
                  : "border-sky-200 bg-sky-50 text-sky-700",
              )}
            >
              {detail.intake_source === "website_contact"
                ? t.lead_from_website_contact_form
                : t.lead_from_website_wizard}
            </Badge>
            {detail.flow ? (
              <Badge variant="outline" className="rounded-full">
                {t.lead_flow}: {detail.flow}
              </Badge>
            ) : null}
            {detail.locale ? (
              <Badge variant="outline" className="rounded-full">
                {t.lead_locale}: {detail.locale}
              </Badge>
            ) : null}
            {detail.submitted_at ? (
              <span className="text-xs text-muted-foreground">
                {t.lead_submitted_at} {formatDate(detail.submitted_at, locale, t.common_not_set)}
              </span>
            ) : null}
          </div>
        </section>
      ) : null}

      <section className={leadDetailCardClass("p-4")}>
        <LeadSectionTitle>{t.lead_section_identity}</LeadSectionTitle>
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard
            label={t.lead_full_name}
            value={
              isAnonymizedLead(detail)
                ? deletedLeadLabel(tx)
                : dashOrValue(joinLeadFullNameParts(detail))
            }
          />
          <LeadDetailCard
            label={t.field_birth_date}
            value={formatDate(leadDetailDateOfBirth(detail), locale, t.common_not_set)}
          />
          <LeadDetailCard label={t.lead_legal_sex} value={legalSexLabel(detail.legal_sex, t)} />
          <LeadDetailCard
            label={t.lead_primary_language}
            value={leadLanguageLabel(detail.primary_language, t)}
          />
          <LeadDetailCard
            label={t.lead_needs_interpreter}
            value={yesNo(detail.needs_interpreter, t)}
          />
        </div>
      </section>

      <section className={leadDetailCardClass("p-4")}>
        <LeadSectionTitle>{t.lead_section_address}</LeadSectionTitle>
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard
            label={t.providers_country}
            value={dashOrValue(countryNameForDisplay(detail.country, lang), t)}
          />
          <LeadDetailCard label={t.providers_city} value={dashOrValue(detail.city, t)} />
          <LeadDetailCard
            label={t.lead_state_region}
            value={dashOrValue(omitZeroPlaceholder(detail.state), t)}
          />
          <LeadDetailCard
            label={t.lead_zip_code}
            value={dashOrValue(omitZeroPlaceholder(detail.zip_code), t)}
          />
          {detail.address_supplement?.trim() ? (
            <LeadDetailCard
              label={t.providers_address_supplement}
              value={detail.address_supplement}
            />
          ) : null}
          <LeadDetailCard label={t.providers_street} value={dashOrValue(detail.street_address, t)} />
        </div>
      </section>

      {(detail.trusted_contacts ?? []).length > 0 || detailIsMinor ? (
        <section className={leadDetailCardClass("p-4")} data-testid="lead-detail-contacts">
          <LeadSectionTitle>
            {detailIsMinor
              ? tx("Родители и законные представители", "Eltern und gesetzliche Vertreter")
              : tx("Контакты и представители", "Kontakte und Vertretung")}
          </LeadSectionTitle>
          {(detail.trusted_contacts ?? []).length === 0 ? (
            <p className="mt-3 text-sm text-muted-foreground">
              {tx(
                "Представитель не указан — добавьте его в мастере лида",
                "Kein Vertreter angegeben – im Lead-Assistenten ergänzen",
              )}
            </p>
          ) : (
            <ul className="mt-3 divide-y divide-border/70">
              {(detail.trusted_contacts ?? []).map((contact) => (
                <li key={contact.id} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                  <span className="font-medium text-foreground">{contact.name}</span>
                  {contact.relation ? (
                    <span className="text-xs text-muted-foreground">
                      {trustedContactRelationLabel(contact.relation, tx)}
                    </span>
                  ) : null}
                  <span className="min-w-0 break-all text-xs text-muted-foreground">
                    {[contact.email, contact.phone].filter(Boolean).join(" · ")}
                  </span>
                </li>
              ))}
            </ul>
          )}
          {detailIsMinor && !detailIsConverted ? (
            <LeadUncountedParentsNotice leadId={detail.id} tx={tx} lang={lang} onAcknowledged={onReload} />
          ) : null}
        </section>
      ) : null}
    </>
  );
}
