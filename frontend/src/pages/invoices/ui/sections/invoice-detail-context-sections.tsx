import {
  ArrowUpRight,
  Building2,
  ClipboardCheck,
  ContactRound,
  Pencil,
  UsersRound,
  Wallet,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusBadge, tokens } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { usePatientDetailLabels } from "@/pages/patients/model/detail-model";
import { invoiceReleaseWarningText } from "../../model/invoice-errors";
import {
  invoicePayerRelationshipLabel,
  invoiceRecipientAddressLines,
  isInvoiceReleased,
  knownPayerRole,
  payerRoleLabel,
} from "../../model/invoice-model";
import {
  getRedactionReasonLabel,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import type { InvoiceItem } from "../../model/types";
import { MiniMetric, SectionCard } from "../shared/invoices-primitives";

export type InvoiceDetailContextSectionsProps = {
  detail: InvoiceItem;
  counterpartyDetail: boolean;
  paidByOther: string | null;
  payerSectionTitle: string;
  canManage: boolean;
  canEditPayer: boolean;
  text: InvoicesPageText;
  formatMoney: (value: unknown, currency?: string) => string;
  onOpenVisibilityDialog: () => void;
  onOpenPayerDialog: () => void;
};

export function InvoiceDetailContextSections({
  detail,
  counterpartyDetail,
  paidByOther,
  payerSectionTitle,
  canManage,
  canEditPayer,
  text,
  formatMoney,
  onOpenVisibilityDialog,
  onOpenPayerDialog,
}: InvoiceDetailContextSectionsProps) {
  const { t, lang } = useLang();
  const { patientRelationTypeLabel } = usePatientDetailLabels();
  const redactionReasonLabel = (reason: string | null | undefined) =>
    getRedactionReasonLabel(reason, t);

  return (
    <>
      {detail.patient_id ? (
        <SectionCard icon={UsersRound} title={t.providers_linked_patients}>
          <div className="overflow-hidden rounded-lg border border-border/70 bg-card">
            {[
              {
                key: "patient",
                label: t.invoices_patient,
                href: `/patients?patient=${detail.patient_id}`,
              },
              ...(detail.order_id
                ? [
                    {
                      key: "order",
                      label: text.linkedOrder,
                      href: `/orders?order=${detail.order_id}&patient=${detail.patient_id}`,
                    },
                  ]
                : []),
              ...(detail.order_id && detail.quote_id
                ? [
                    {
                      key: "quotes",
                      label: text.quotes,
                      href: `/contracts?quote=${detail.quote_id}&order=${detail.order_id}&patient=${detail.patient_id}&tab=quotes`,
                    },
                  ]
                : []),
              {
                key: "documents",
                label: t.nav_documents,
                href: detail.order_id
                  ? `/documents?order=${detail.order_id}&patient=${detail.patient_id}`
                  : `/documents?patient=${detail.patient_id}`,
              },
            ].map((link) => (
              <button
                key={link.key}
                type="button"
                className="group flex w-full items-center gap-2.5 border-b border-border/50 px-3 py-2 text-left transition-colors last:border-b-0 hover:bg-muted/20"
                onClick={() => window.open(link.href, "_blank", "noopener,noreferrer")}
              >
                <span className="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
                  {link.label}
                </span>
                <ArrowUpRight className="size-3.5 shrink-0 text-muted-foreground group-hover:text-orange-700" />
              </button>
            ))}
          </div>
        </SectionCard>
      ) : detail.recipient_provider_id ? (
        <SectionCard
          icon={Building2}
          title={lang === "de" ? "Verknüpfte Klinik / Anbieter" : "Связанная клиника / провайдер"}
        >
          <div className="overflow-hidden rounded-lg border border-border/70 bg-card">
            <button
              type="button"
              className="group flex w-full items-center gap-2.5 px-3 py-2 text-left transition-colors hover:bg-muted/20"
              onClick={() =>
                window.open(
                  `/providers?provider=${detail.recipient_provider_id}`,
                  "_blank",
                  "noopener,noreferrer",
                )
              }
            >
              <span className="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
                {detail.recipient_provider_name ||
                  detail.recipient?.name ||
                  (lang === "de" ? "Klinik öffnen" : "Открыть клинику")}
              </span>
              <ArrowUpRight className="size-3.5 shrink-0 text-muted-foreground group-hover:text-orange-700" />
            </button>
          </div>
        </SectionCard>
      ) : null}

      <div className="space-y-4">
        {detail.patient_id ? (
          <section className="relative rounded-lg border border-border/70 bg-card p-6">
            <h2 className={tokens.text.sectionTitle}>
              <SectionHeading icon={ContactRound}>{t.revenue_invoices_patient_preview}</SectionHeading>
            </h2>
            <Button
              type="button"
              variant="outline"
              size="icon"
              className="absolute right-4 top-4 size-8 rounded-lg"
              onClick={onOpenVisibilityDialog}
              disabled={!canManage}
              aria-label={t.common_edit}
            >
              <Pencil className="size-3.5" />
            </Button>
            <div className="mt-5 grid gap-1.5 md:grid-cols-2">
              <MiniMetric
                label={t.revenue_invoices_preview_portal}
                value={
                  !isInvoiceReleased(detail)
                    ? text.draftHiddenFromPortal
                    : detail.portal_visibility?.visible_to_patient
                      ? t.revenue_invoices_visible
                      : t.revenue_invoices_hidden_from_patient
                }
              />
              <MiniMetric
                label={t.revenue_invoices_preview_amounts}
                value={
                  detail.portal_visibility?.amounts_visible_to_patient
                    ? formatMoney(detail.total_gross, detail?.currency)
                    : t.revenue_invoices_hidden_from_patient
                }
              />
              <MiniMetric
                label={t.revenue_invoices_preview_lines}
                value={
                  detail.portal_visibility?.line_items_visible_to_patient
                    ? t.revenue_invoices_line_count_visible.replace(
                        "{count}",
                        String(detail.line_items?.length ?? 0),
                      )
                    : t.revenue_invoices_hidden_from_patient
                }
              />
              <MiniMetric
                label={t.revenue_invoices_preview_pdf}
                value={
                  detail.portal_visibility?.pdf_visible_to_patient
                    ? t.revenue_invoices_pdf_available
                    : t.revenue_invoices_pdf_blocked
                }
              />
            </div>
            {detail.portal_visibility?.redaction_reason ? (
              <div className="mt-4">
                <StatusBadge tone="warning">
                  {redactionReasonLabel(detail.portal_visibility.redaction_reason)}
                </StatusBadge>
              </div>
            ) : null}
          </section>
        ) : null}

        <section className="relative rounded-lg border border-border/70 bg-card p-6">
          <h2 className={tokens.text.sectionTitle}>
            <SectionHeading icon={Wallet}>{payerSectionTitle}</SectionHeading>
          </h2>
          <Button
            type="button"
            variant="outline"
            size="icon"
            className="absolute right-4 top-4 size-8 rounded-lg"
            onClick={onOpenPayerDialog}
            disabled={!canEditPayer || isInvoiceReleased(detail)}
            aria-label={t.common_edit}
            title={
              isInvoiceReleased(detail)
                ? counterpartyDetail
                  ? text.recipientLockedAfterRelease
                  : text.payerLockedAfterRelease
                : undefined
            }
          >
            <Pencil className="size-3.5" />
          </Button>
          <div className="mt-5 grid gap-1.5 md:grid-cols-2">
            <MiniMetric
              label={t.revenue_invoices_contact_name}
              value={
                detail.payer?.contact_name ??
                detail.payer?.patient_name ??
                detail.payer?.relation_patient_name ??
                t.common_not_set
              }
            />
            {paidByOther || knownPayerRole(detail.payer?.role) || !detail.recipient ? (
              <MiniMetric
                label={text.payerRole}
                value={
                  paidByOther
                    ? text.payerRoleRecipientOnly.replace("{name}", paidByOther)
                    : payerRoleLabel(
                        detail.payer?.role,
                        {
                          contracting_party: text.payerRoleContractingParty,
                          cost_bearer: text.payerRoleCostBearer,
                          invoice_address: text.payerRoleInvoiceAddress,
                        },
                        t.common_not_set,
                      )
                }
              />
            ) : null}
            {counterpartyDetail ? null : (() => {
              const payer = detail.payer;
              const relationshipLabel = invoicePayerRelationshipLabel(
                payer?.contact_relationship,
                payer?.relation_type,
                patientRelationTypeLabel,
                lang === "de" ? "de" : "ru",
              );
              return (
                <MiniMetric
                  label={t.revenue_invoices_relationship}
                  value={relationshipLabel || t.common_not_set}
                />
              );
            })()}
            <MiniMetric
              label={t.revenue_invoices_email}
              value={detail.payer?.contact_email ?? t.common_not_set}
            />
            <MiniMetric
              label={t.revenue_invoices_phone}
              value={detail.payer?.contact_phone ?? t.common_not_set}
            />
          </div>
          {detail.recipient ? (
            <div
              className="mt-4 space-y-1 text-sm [overflow-wrap:anywhere]"
              data-testid="invoice-recipient"
            >
              <p className="text-xs text-muted-foreground">
                {paidByOther || detail.payer?.role === "invoice_address"
                  ? text.payerRole
                  : counterpartyDetail
                    ? text.recipientAddress
                    : detail.recipient.is_payer
                      ? t.revenue_invoices_recipient_payer
                      : t.revenue_invoices_recipient_patient}
              </p>
              <p className="font-medium">{detail.recipient.name}</p>
              {invoiceRecipientAddressLines(detail.recipient).map((line) => (
                <p key={line}>{line}</p>
              ))}
              {(
                [
                  [text.recipientEmail, detail.recipient.email],
                  [text.recipientVatId, detail.recipient.vat_id],
                  [text.recipientTaxNumber, detail.recipient.tax_number],
                  [
                    lang === "de" ? "Leitweg-ID / Bestellref." : "Leitweg-ID / референс",
                    detail.recipient.buyer_reference,
                  ],
                ] as const
              ).map(([label, value]) =>
                value ? (
                  <p key={label} className="text-xs text-muted-foreground">
                    {label}: <span className="text-foreground">{value}</span>
                  </p>
                ) : null,
              )}
              {detail.recipient.service_recipient_name ? (
                <p className="text-xs text-muted-foreground">
                  {text.serviceRecipient}: {detail.recipient.service_recipient_name}
                </p>
              ) : null}
              {!detail.recipient.has_postal_address ? (
                <StatusBadge tone="warning">
                  {t.revenue_invoices_recipient_address_missing}
                </StatusBadge>
              ) : null}
            </div>
          ) : null}
          {detail.release_checks?.warnings?.length ? (
            <div className="mt-4 space-y-1.5" data-testid="invoice-release-checks">
              <h3>
                <SectionHeading icon={ClipboardCheck}>{text.releaseChecks}</SectionHeading>
              </h3>
              {detail.release_checks.warnings.map((warning) => (
                <p
                  key={warning.code}
                  className="rounded-md bg-amber-50 px-2.5 py-1.5 text-xs leading-5 text-amber-900 dark:bg-amber-950/40 dark:text-amber-100"
                >
                  {invoiceReleaseWarningText(warning, lang, detail.currency, {
                    orderBound: Boolean(detail.order_id),
                  })}
                </p>
              ))}
            </div>
          ) : null}
        </section>
      </div>
    </>
  );
}
