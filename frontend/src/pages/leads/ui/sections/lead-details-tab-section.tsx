import { CustomFieldsSection } from "@/components/custom-fields/custom-fields-section";
import type { LeadDetail } from "@/lib/api/types";
import type { Lang, Translations } from "@/lib/i18n";
import { isAnonymizedLead } from "../../model/lead-display-name";
import { useLeadLabels } from "../../model/leads-model";
import {
  leadConsentGiven,
  type LeadAttachmentItem,
  type LeadTranslator,
} from "../../model/leads-page-helpers";
import type { LeadPermissions } from "../../model/types";
import { LeadIdentityDocumentsBlock } from "../lead-identity-documents-block";
import {
  LeadAttachmentsList,
  LeadDetailCard,
  LeadSectionTitle,
  leadDetailCardClass,
} from "./lead-detail-primitives";

export function LeadDetailsTabSection({
  detail,
  detailMedicalHidden,
  detailOutOfWork,
  detailIsConverted,
  permissions,
  lang,
  t,
  tx,
  onDownloadAttachment,
}: {
  detail: LeadDetail;
  detailMedicalHidden: boolean;
  detailOutOfWork: boolean;
  detailIsConverted: boolean;
  permissions: LeadPermissions;
  lang: Lang;
  t: Translations;
  tx: LeadTranslator;
  onDownloadAttachment: (file: LeadAttachmentItem) => void;
}) {
  const {
    leadInsuranceCoverageLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadMedicalRecordsLabel,
    leadPreferredLocationLabel,
    leadProgramServiceLabel,
    leadVisitTimingLabel,
    yesNo,
  } = useLeadLabels();

  return (
    <>
      {detail.location ||
      detail.location_detailed ||
      detail.wants_membership !== null ||
      detail.can_travel !== null ||
      detail.has_medical_records ||
      detail.has_travel_documents !== null ? (
        <section className={leadDetailCardClass("p-4")}>
          <LeadSectionTitle>{t.lead_section_eligibility_path}</LeadSectionTitle>
          <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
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
          </div>
        </section>
      ) : null}

      {!detailMedicalHidden &&
      (detail.currently_in_treatment !== null ||
        detail.has_health_risk_for_travel !== null ||
        detail.primary_concern_text ||
        detail.additional_concerns) ? (
        <section className={leadDetailCardClass("p-4")}>
          <LeadSectionTitle>{t.lead_section_health_concern}</LeadSectionTitle>
          <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
            <LeadDetailCard
              label={t.lead_currently_in_treatment}
              value={yesNo(detail.currently_in_treatment, t)}
            />
            <LeadDetailCard
              label={t.lead_health_risk_for_travel}
              value={yesNo(detail.has_health_risk_for_travel, t)}
            />
          </div>
          {detail.primary_concern_text ? (
            <div className="mt-4 whitespace-pre-wrap rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
              {detail.primary_concern_text}
            </div>
          ) : null}
          {detail.additional_concerns ? (
            <div className="mt-3 whitespace-pre-wrap rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
              {detail.additional_concerns}
            </div>
          ) : null}
        </section>
      ) : null}

      {detail.services?.length ||
      detail.has_insurance !== null ||
      detail.insurance_covers_germany ? (
        <section className={leadDetailCardClass("p-4")}>
          <LeadSectionTitle>{t.lead_section_services_insurance}</LeadSectionTitle>
          <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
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
          </div>
        </section>
      ) : null}

      {detail.preferred_location || detail.visit_timing || detail.message ? (
        <section className={leadDetailCardClass("p-4")}>
          <LeadSectionTitle>{t.lead_section_wrap_up}</LeadSectionTitle>
          <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
            <LeadDetailCard
              label={t.lead_preferred_location}
              value={leadPreferredLocationLabel(detail.preferred_location, t)}
            />
            <LeadDetailCard
              label={t.lead_visit_timing}
              value={leadVisitTimingLabel(detail.visit_timing, t)}
            />
          </div>
          {detail.message ? (
            <div className="mt-4 whitespace-pre-wrap rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground">
              {detail.message}
            </div>
          ) : null}
        </section>
      ) : null}

      {detail.intake_source === "visitor_facade" ? (
        <section className={leadDetailCardClass("p-4")}>
          <LeadSectionTitle>{t.lead_section_consents}</LeadSectionTitle>
          <div className="mt-4 grid gap-x-8 gap-y-1 md:grid-cols-2">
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
            <LeadDetailCard label={t.lead_email_consent} value={yesNo(detail.email_consent, t)} />
            <LeadDetailCard label={t.lead_whatsapp_consent} value={yesNo(detail.whatsapp_consent, t)} />
          </div>
        </section>
      ) : null}

      {isAnonymizedLead(detail) ? null : (
        <section className={leadDetailCardClass("p-4")} data-testid="lead-detail-identity-documents">
          <LeadIdentityDocumentsBlock
            key={detail.id}
            leadId={detail.id}
            showDataForm={
              permissions.canEdit &&
              !permissions.canConvert &&
              !detailOutOfWork &&
              !detailIsConverted
            }
            tx={tx}
            lang={lang}
            title={(count) => <LeadSectionTitle>{`${t.lead_identity_documents} (${count})`}</LeadSectionTitle>}
          />
        </section>
      )}

      {isAnonymizedLead(detail) ? null : (
        <CustomFieldsSection
          key={`custom-fields-${detail.id}`}
          entityId={detail.id}
          locked={detailOutOfWork || detailIsConverted}
          className={leadDetailCardClass("p-4")}
          renderTitle={(title) => <LeadSectionTitle>{title}</LeadSectionTitle>}
        />
      )}

      <section className={leadDetailCardClass("p-4")}>
        <LeadSectionTitle>
          {`${t.lead_attachments} (${detailMedicalHidden ? detail.attachment_count ?? 0 : detail.attachments?.length ?? 0})`}
        </LeadSectionTitle>
        {detailMedicalHidden ? (
          <p className="mt-3 text-sm text-muted-foreground">{t.lead_attachments_medical_only}</p>
        ) : detail.attachments && detail.attachments.length > 0 ? (
          <LeadAttachmentsList
            attachments={detail.attachments}
            lang={lang}
            t={t}
            tx={tx}
            onDownloadAttachment={onDownloadAttachment}
          />
        ) : (
          <p className="mt-3 text-sm text-muted-foreground">{t.lead_no_files_uploaded}</p>
        )}
        {detail.notes ? (
          <div className="mt-4 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground" data-testid="lead-detail-client-wishes">
            <div className="mb-1 text-xs text-muted-foreground">
              {tx(
                "Индивидуальные пожелания клиента (видно клиенту в кабинете)",
                "Individuelle Wünsche des Kunden (für den Kunden im Portal sichtbar)",
              )}
            </div>
            <span className="whitespace-pre-wrap">{detail.notes}</span>
          </div>
        ) : null}
        {detail.services_internal_note ? (
          <div className="mt-4 rounded-2xl bg-muted px-4 py-3 text-sm leading-6 text-foreground" data-testid="lead-detail-internal-note">
            <div className="mb-1 text-xs text-muted-foreground">
              {tx("Внутренний комментарий (клиент не видит)", "Interner Kommentar (für den Kunden nicht sichtbar)")}
            </div>
            <span className="whitespace-pre-wrap">{detail.services_internal_note}</span>
          </div>
        ) : null}
      </section>
    </>
  );
}
