import { ArrowRight, LoaderCircle } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { StatusBadge } from "@/components/ui-shell";
import type { LeadDetail } from "@/lib/api/types";
import type { Lang, Translations } from "@/lib/i18n";
import {
  daysInStatus,
  daysInStatusLabel,
  daysUntilRetentionDeadline,
  leadStatusTone,
  retentionCountdownHint,
  retentionDeadlineNotice,
} from "../../appearance/status-appearance";
import { deletedLeadLabel, isAnonymizedLead, leadDisplayName } from "../../model/lead-display-name";
import { useLeadLabels } from "../../model/leads-model";
import {
  joinLeadFullNameParts,
  leadConsentGiven,
  leadDetailDateOfBirth,
  leadTypeTone,
  omitZeroPlaceholder,
  type LeadAttachmentItem,
  type LeadTranslator,
} from "../../model/leads-page-helpers";
import type { LeadPermissions } from "../../model/types";
import {
  LeadAttachmentsList,
  LeadDetailCard,
  LeadSectionTitle,
  leadDetailCardClass,
} from "./lead-detail-primitives";

export function LeadIntakeDetailSection({
  detail,
  detailLeadType,
  detailMedicalHidden,
  permissions,
  actionBusy,
  lang,
  locale,
  t,
  tx,
  onPromoteToConsole,
  onDownloadAttachment,
}: {
  detail: LeadDetail;
  detailLeadType: string;
  detailMedicalHidden: boolean;
  permissions: LeadPermissions;
  actionBusy: string | null;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onPromoteToConsole: (leadId: string) => void;
  onDownloadAttachment: (file: LeadAttachmentItem) => void;
}) {
  const {
    dashOrValue,
    formatDate,
    leadInsuranceCoverageLabel,
    leadLanguageLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadMedicalRecordsLabel,
    leadPreferredLocationLabel,
    leadProgramServiceLabel,
    leadSourceLabel,
    leadTypeLabel,
    leadVisitTimingLabel,
    legalSexLabel,
    statusLabel,
    yesNo,
  } = useLeadLabels();

  const statusDays = daysInStatus(detail.status_changed_at);
  const retentionDays = daysUntilRetentionDeadline(detail.retention_deadline_at);

  return (
    <div className="space-y-4">
      <section className={leadDetailCardClass("p-4")}>
        <div className="flex flex-wrap items-center gap-2">
          <StatusBadge tone={leadTypeTone(detailLeadType)}>
            {leadTypeLabel(detail, t)}
          </StatusBadge>
          <StatusBadge tone={leadStatusTone(detail.qualification_status)}>
            {statusLabel(detail.qualification_status, t)}
          </StatusBadge>
          {statusDays != null ? (
            <span className="text-[11px] tabular-nums text-muted-foreground">
              · {daysInStatusLabel(statusDays, lang)}
            </span>
          ) : null}
          {detail.retention_deadline_at && retentionDays != null ? (
            <StatusBadge tone={retentionDays <= 3 ? "error" : "warning"}>
              <span data-lead-retention-countdown title={retentionCountdownHint(lang)}>
                {retentionDeadlineNotice(detail.retention_deadline_at, retentionDays, lang)}
              </span>
            </StatusBadge>
          ) : null}
          {detail.submitted_at ? (
            <Badge variant="outline" className="rounded-full">
              {t.lead_submitted_at} {formatDate(detail.submitted_at, locale, t.common_not_set)}
            </Badge>
          ) : null}
        </div>
        <h2 className="mt-4 text-2xl font-semibold text-foreground">
          {leadDisplayName(detail, tx)}
        </h2>
      </section>

      <section className={leadDetailCardClass("p-4")}>
        <LeadSectionTitle>{t.lead_intake_sheet_title}</LeadSectionTitle>
        <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
          <LeadDetailCard
            label={t.lead_full_name}
            value={
              isAnonymizedLead(detail)
                ? deletedLeadLabel(tx)
                : dashOrValue(joinLeadFullNameParts(detail), t)
            }
          />
          <LeadDetailCard label={t.patients_email} value={detail.email || t.common_not_set} />
          <LeadDetailCard label={t.field_phone} value={detail.phone || t.common_not_set} />
          <LeadDetailCard label={t.leads_source} value={leadSourceLabel(detail.source, t)} />
          {detailLeadType === "questionnaire" && detail.whatsapp_number ? (
            <LeadDetailCard label="WhatsApp" value={dashOrValue(detail.whatsapp_number, t)} />
          ) : null}
          {detailLeadType === "questionnaire" ? (
            <LeadDetailCard
              label={t.providers_country}
              value={dashOrValue(countryNameForDisplay(detail.country, lang), t)}
            />
          ) : null}
          {detailLeadType === "questionnaire" ? (
            <LeadDetailCard
              label={t.field_birth_date}
              value={formatDate(leadDetailDateOfBirth(detail), locale, t.common_not_set)}
            />
          ) : null}
          {detailLeadType === "questionnaire" ? (
            <LeadDetailCard label={t.lead_legal_sex} value={legalSexLabel(detail.legal_sex, t)} />
          ) : null}
          {detailLeadType === "questionnaire" && detail.locale ? (
            <LeadDetailCard label={t.lead_locale} value={detail.locale} />
          ) : null}
          {detailLeadType === "questionnaire" && detail.flow ? (
            <LeadDetailCard label={t.lead_flow} value={detail.flow} />
          ) : null}
        </div>
        {permissions.canEdit ? (
          <div className="mt-4 flex justify-end">
            <Button
              type="button"
              disabled={Boolean(actionBusy)}
              onClick={() => onPromoteToConsole(detail.id)}
            >
              {actionBusy === `promote-console:${detail.id}` ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <ArrowRight className="size-4" />
              )}
              {actionBusy === `promote-console:${detail.id}`
                ? t.lead_promoting_to_console
                : t.lead_promote_to_console}
            </Button>
          </div>
        ) : null}
      </section>

      {detailLeadType === "form" && !detailMedicalHidden ? (
        <section className={leadDetailCardClass("p-4")}>
          {detail.message ? (
            <div className="whitespace-pre-wrap rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
              {detail.message}
            </div>
          ) : (
            <p className="mt-3 text-sm text-muted-foreground">{t.common_not_set}</p>
          )}
        </section>
      ) : null}

      {detailLeadType === "questionnaire" ? (
        <>
          {detail.address_supplement ||
          detail.street_address ||
          detail.city ||
          omitZeroPlaceholder(detail.state) ||
          omitZeroPlaceholder(detail.zip_code) ? (
            <section className={leadDetailCardClass("p-4")}>
              <LeadSectionTitle>{t.lead_section_address}</LeadSectionTitle>
              <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
                {detail.address_supplement?.trim() ? (
                  <LeadDetailCard
                    label={t.providers_address_supplement}
                    value={detail.address_supplement}
                  />
                ) : null}
                <LeadDetailCard label={t.providers_street} value={dashOrValue(detail.street_address, t)} />
                <LeadDetailCard label={t.providers_city} value={dashOrValue(detail.city, t)} />
                <LeadDetailCard
                  label={t.lead_state_region}
                  value={dashOrValue(omitZeroPlaceholder(detail.state), t)}
                />
                <LeadDetailCard
                  label={t.lead_zip_code}
                  value={dashOrValue(omitZeroPlaceholder(detail.zip_code), t)}
                />
              </div>
            </section>
          ) : null}

          <section className={leadDetailCardClass("p-4")}>
            <LeadSectionTitle>{t.lead_questionnaire_snapshot}</LeadSectionTitle>
            <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
              <LeadDetailCard
                label={t.lead_primary_language}
                value={leadLanguageLabel(detail.primary_language, t)}
              />
              <LeadDetailCard
                label={t.lead_needs_interpreter}
                value={yesNo(detail.needs_interpreter, t)}
              />
              <LeadDetailCard label={t.lead_location} value={leadLocationLabel(detail.location, t)} />
              <LeadDetailCard
                label={t.lead_location_detailed}
                value={leadLocationDetailedLabel(detail.location_detailed, t)}
              />
              <LeadDetailCard
                label={t.lead_wants_membership}
                value={yesNo(detail.wants_membership, t)}
              />
              {detailMedicalHidden ? null : (
                <LeadDetailCard
                  label={t.lead_selected_program}
                  value={leadProgramServiceLabel(detail.selected_program, t)}
                />
              )}
              <LeadDetailCard label={t.lead_can_travel} value={yesNo(detail.can_travel, t)} />
              {detailMedicalHidden ? null : (
                <>
                  <LeadDetailCard
                    label={t.lead_has_medical_records}
                    value={leadMedicalRecordsLabel(detail.has_medical_records, t)}
                  />
                  <LeadDetailCard
                    label={t.lead_records_in_accepted_language}
                    value={yesNo(detail.records_in_accepted_language, t)}
                  />
                </>
              )}
              <LeadDetailCard
                label={t.lead_has_travel_documents}
                value={yesNo(detail.has_travel_documents, t)}
              />
              {detailMedicalHidden ? null : (
                <>
                  <LeadDetailCard
                    label={t.lead_currently_in_treatment}
                    value={yesNo(detail.currently_in_treatment, t)}
                  />
                  <LeadDetailCard
                    label={t.lead_health_risk_for_travel}
                    value={yesNo(detail.has_health_risk_for_travel, t)}
                  />
                </>
              )}
              <LeadDetailCard
                label={t.lead_services}
                value={
                  detail.services && detail.services.length > 0
                    ? detail.services.map((service) => leadProgramServiceLabel(service, t)).join(", ")
                    : t.common_not_set
                }
              />
              {detailMedicalHidden ? null : (
                <>
                  <LeadDetailCard label={t.lead_has_insurance} value={yesNo(detail.has_insurance, t)} />
                  <LeadDetailCard
                    label={t.lead_insurance_covers_germany}
                    value={leadInsuranceCoverageLabel(detail.insurance_covers_germany, t)}
                  />
                </>
              )}
              <LeadDetailCard
                label={t.lead_preferred_location}
                value={leadPreferredLocationLabel(detail.preferred_location, t)}
              />
              <LeadDetailCard
                label={t.lead_visit_timing}
                value={leadVisitTimingLabel(detail.visit_timing, t)}
              />
              <LeadDetailCard label={t.lead_email_consent} value={yesNo(detail.email_consent, t)} />
              <LeadDetailCard label={t.lead_whatsapp_consent} value={yesNo(detail.whatsapp_consent, t)} />
              <LeadDetailCard
                label={t.lead_consent_automated_contact}
                value={yesNo(detail.consent_automated_contact, t)}
              />
              <LeadDetailCard
                label={t.lead_consent_healthcare}
                value={yesNo(detail.consent_healthcare || leadConsentGiven(detail, "healthcare_consent"), t)}
              />
              <LeadDetailCard label={t.lead_consent_opt_out} value={yesNo(detail.consent_opt_out, t)} />
              <LeadDetailCard
                label={t.lead_consent_privacy_practices}
                value={yesNo(detail.consent_privacy_practices || leadConsentGiven(detail, "privacy_consent"), t)}
              />
            </div>
          </section>

          {detail.primary_concern_text || detail.additional_concerns || detail.message ? (
            <section className={leadDetailCardClass("p-4")}>
              <LeadSectionTitle>{t.lead_section_health_concern}</LeadSectionTitle>
              {detail.primary_concern_text ? (
                <div className="mt-4 whitespace-pre-wrap rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
                  {detail.primary_concern_text}
                </div>
              ) : null}
              {detail.additional_concerns ? (
                <div className="mt-3 whitespace-pre-wrap rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
                  {detail.additional_concerns}
                </div>
              ) : null}
              {detail.message ? (
                <div className="mt-3 whitespace-pre-wrap rounded-xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
                  {detail.message}
                </div>
              ) : null}
            </section>
          ) : null}
        </>
      ) : null}

      {detail.attachments && detail.attachments.length > 0 ? (
        <section className={leadDetailCardClass("p-4")}>
          <LeadSectionTitle>
            {`${t.lead_attachments} (${detail.attachments.length})`}
          </LeadSectionTitle>
          <LeadAttachmentsList
            attachments={detail.attachments}
            lang={lang}
            t={t}
            tx={tx}
            onDownloadAttachment={onDownloadAttachment}
          />
        </section>
      ) : null}
    </div>
  );
}
