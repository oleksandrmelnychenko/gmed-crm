import { Layers2, Link2, NotebookPen, Tags } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { formatDocumentSourceLabel } from "@/lib/document-source-labels";
import type { Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import {
  invoicePayerColumnLabel,
  invoicePayerLabel,
} from "../../../model/document-invoice-payer";
import {
  DOCUMENT_ACCESS_CATEGORY_OPTIONS,
  DOCUMENT_DIRECTION_OPTIONS,
  DOCUMENT_FINANCIAL_STATUS_OPTIONS,
  DOCUMENT_PAYMENT_METHOD_OPTIONS,
  DOCUMENT_VARIANT_OPTIONS,
  documentCategoryValueLabel,
  formatLanguageLabel,
  labelFromOptions,
  useDocumentPageLanguageHelpers,
  type DocumentsLocalizer,
  type DocumentsPageMetaText,
  type DocumentsPageText,
  type DocumentsPageTranslations,
} from "../../../model/document-page-helpers";
import type { CategoryOption, DocumentItem } from "../../../model/types";
import {
  DetailField,
  DocumentMetaFact,
  DocumentMetaHighlight,
  DocumentMetaPanel,
} from "../../shared/document-page-primitives";

export type DocumentDetailMetadataSectionProps = {
  detail: DocumentItem;
  categories: CategoryOption[];
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
  text: DocumentsPageText;
  metaText: DocumentsPageMetaText;
};

export function DocumentDetailMetadataSection({
  detail,
  categories,
  lang,
  t,
  l,
  text,
  metaText,
}: DocumentDetailMetadataSectionProps) {
  const { formatDate, formatDateTime } = useDocumentPageLanguageHelpers();

  return (
    <section className="overflow-hidden rounded-xl bg-card">
      <div className="grid xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_310px]">
        <DocumentMetaPanel
          className="border-b border-border/70 xl:border-b-0 xl:border-r"
          icon={Link2}
          title={l("documents_links")}
        >
          <DocumentMetaHighlight
            label={t.orders_patient}
            value={detail.patient_name || t.common_not_set}
            accessory={
              detail.patient_name ? (
                <span className="rounded-full bg-card px-2 py-1 font-mono text-[11px] font-medium text-muted-foreground ring-1 ring-border/80">
                  {detail.patient_pid ?? text.pidFallback}
                </span>
              ) : null
            }
          >
            <div className="mt-2 space-y-1.5">
              <DocumentMetaFact
                label={t.orders_title}
                value={detail.order_number || t.common_not_set}
              />
              <DocumentMetaFact
                label={t.appointments_title}
                value={detail.appointment_title || t.common_not_set}
              />
            </div>
          </DocumentMetaHighlight>
        </DocumentMetaPanel>

        <DocumentMetaPanel
          className="border-b border-border/70 xl:border-b-0 xl:border-r"
          icon={Tags}
          title={l("documents_classification")}
        >
          <DocumentMetaHighlight
            label={l("documents_document_type")}
            value={detail.art ? localizeDocumentCode(detail.art, l) : t.common_not_set}
          >
            <div className="mt-2 space-y-1.5">
              <DocumentMetaFact
                label={t.documents_category}
                value={documentCategoryValueLabel(detail.category, categories, lang, l)}
              />
              <DocumentMetaFact
                label={t.common_provider}
                value={detail.klinik || t.common_not_set}
              />
              <DocumentMetaFact
                label={t.documents_source}
                value={formatDocumentSourceLabel(detail.ursprung, t)}
              />
              <DocumentMetaFact
                label={metaText.direction}
                value={labelFromOptions(
                  detail.document_direction,
                  DOCUMENT_DIRECTION_OPTIONS,
                  lang,
                )}
              />
              <DocumentMetaFact
                label={metaText.variant}
                value={labelFromOptions(
                  detail.document_variant,
                  DOCUMENT_VARIANT_OPTIONS,
                  lang,
                )}
              />
              <DocumentMetaFact
                label={metaText.documentLanguage}
                value={formatLanguageLabel(detail.document_language, lang)}
              />
              <DocumentMetaFact
                label={metaText.accessCategory}
                value={labelFromOptions(
                  detail.access_category,
                  DOCUMENT_ACCESS_CATEGORY_OPTIONS,
                  lang,
                )}
              />
              <DocumentMetaFact
                label={metaText.documentDate}
                value={formatDate(detail.document_date)}
              />
              <DocumentMetaFact
                label={metaText.validUntil}
                value={detail.valid_until ? formatDate(detail.valid_until) : t.common_not_set}
              />
              <DocumentMetaFact
                label={metaText.sourcePerson}
                value={
                  ["manual_intake", "clinical_document_import"].includes(
                    detail.source_person?.trim().toLowerCase() ?? "",
                  )
                    ? t.common_not_set
                    : detail.source_person || t.common_not_set
                }
              />
              <DocumentMetaFact
                label={metaText.sourceInstitution}
                value={
                  detail.source_provider_name ||
                  detail.source_institution ||
                  t.common_not_set
                }
              />
              <DocumentMetaFact
                label={metaText.addresseePerson}
                value={detail.addressee_person || t.common_not_set}
              />
              <DocumentMetaFact
                label={metaText.addresseeInstitution}
                value={detail.addressee_institution || t.common_not_set}
              />
              <DocumentMetaFact
                label={metaText.financialStatus}
                value={
                  detail.financial_status
                    ? labelFromOptions(
                        detail.financial_status,
                        DOCUMENT_FINANCIAL_STATUS_OPTIONS,
                        lang,
                      )
                    : metaText.notFinancial
                }
              />
              {detail.invoice_paid_by ? (
                <DocumentMetaFact
                  label={invoicePayerColumnLabel(lang)}
                  value={invoicePayerLabel(detail.invoice_paid_by, lang)}
                />
              ) : null}
              <DocumentMetaFact
                label={metaText.paymentDueDate}
                value={formatDate(detail.payment_due_date)}
              />
              <DocumentMetaFact
                label={metaText.paymentDate}
                value={formatDate(detail.payment_date)}
              />
              <DocumentMetaFact
                label={metaText.paymentMethod}
                value={labelFromOptions(
                  detail.payment_method,
                  DOCUMENT_PAYMENT_METHOD_OPTIONS,
                  lang,
                )}
              />
            </div>
          </DocumentMetaHighlight>
        </DocumentMetaPanel>

        <aside className="p-3">
          <div className="mb-3">
            <h3>
              <SectionHeading icon={Layers2}>
                {t.documents_version_chain}
              </SectionHeading>
            </h3>
            <p className="mt-1.5 flex min-w-0 items-baseline gap-1.5">
              <span className="text-lg font-semibold leading-6 tracking-tight text-foreground">
                {l("common_version_prefix")}{detail.version_number}
              </span>
              <span className="text-xs font-medium text-muted-foreground">
                {l("documents_of")} {detail.version_count}
              </span>
            </p>
          </div>
          <div className="space-y-1.5">
            <DetailField
              label={t.documents_uploaded_by}
              value={detail.uploaded_by_name || t.documents_unknown_uploader}
            />
            <DetailField
              label={t.users_created}
              value={formatDateTime(detail.created_at)}
            />
            <DetailField
              label={t.documents_updated}
              value={formatDateTime(detail.updated_at)}
            />
          </div>
        </aside>
      </div>

      {detail.notes ? (
        <div className="border-t border-border/70 p-3">
          <div className="flex w-full flex-col gap-2">
            <div className="w-full">
              <div className="mb-2 flex items-center gap-2.5">
                <SectionHeading icon={NotebookPen}>
                  {t.patients_notes}
                </SectionHeading>
              </div>
              <p className="w-full whitespace-pre-wrap text-[13.5px] font-normal leading-6 text-muted-foreground">
                {detail.notes}
              </p>
            </div>
          </div>
        </div>
      ) : null}
    </section>
  );
}
