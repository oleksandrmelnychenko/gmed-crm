import { Suspense, lazy, useMemo, useState } from "react";
import {
  Ban,
  BriefcaseMedical,
  CheckCircle2,
  ChevronDown,
  LoaderCircle,
  Pencil,
  Plus,
  Split,
  UsersRound,
} from "lucide-react";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { Banner, tokens } from "@/components/ui-shell";
import {
  agencyServiceLineDescription,
  agencyServiceLineDisplayName,
  agencyServiceNameLabel,
} from "@/lib/agency-service-labels";
import type { ApiRequestError } from "@/lib/api";
import type {
  OrderServiceGroup,
  OrderServiceGroupLinePreview,
} from "@/lib/api/clinical";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { moneyLineDiscount } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import {
  LEISTUNG_PRIMARY_ACTION_CLASS,
  leistungBillingStatusClass,
} from "../../appearance/orders-page-appearance";
import { statusClassName } from "../../appearance/status-appearance";
import { updateOrderLeistungTerms } from "../../data/order-api";
import { usePositionTaxProfiles } from "../../data/use-position-tax-profiles";
import { billingSourceLabel } from "../../model/billing-source";
import { withSignedTermsConfirmation } from "../../model/client-signature";
import {
  canCancelLeistung,
  leistungCancellationNote,
} from "../../model/leistung-cancellation";
import {
  formatNumber,
  leistungLineAmounts,
  leistungVatLabel,
  numberFromUnknown,
} from "../../model/order-model";
import { orderServiceDescriptionText } from "../../model/order-service-presentation";
import {
  createOrderPageLabels,
  providerTaxonomyLabel,
  summarizeServiceGroupMetrics,
} from "../../model/orders-page-helpers";
import { partnerCostAmountsFrom } from "../../model/partner-cost-amounts";
import { readableServiceLineNotes } from "../../model/service-line-notes";
import type { Leistung, OrderDetail } from "../../model/types";
import type { CancelLeistungTarget } from "../cancel-leistung-dialog";
import type { DeliverLeistungTarget } from "../deliver-leistung-dialog";
import { OrderAmendmentsSection } from "../order-amendments-panel";
import { OrderQuotesEmbeddedPanel } from "../order-commercial-panels";
import { OrderLineTermsEditor } from "../order-line-terms-editor";
import { OrderServiceGroupPanel } from "../order-service-group-card";
import {
  EmptyState,
  LineFact,
  OrderSectionLoadingFallback,
} from "../shared/orders-primitives";
import type { PlannedCostEditorTarget } from "../sheets/order-planned-cost-sheet";

const LazyOrderGroupPanel = lazy(async () => {
  const mod = await import("../order-group-panel");
  return { default: mod.OrderGroupPanel };
});

export type OrderCommercialServicesSectionProps = {
  orderDetail: OrderDetail;
  estimateLeistungen: Leistung[];
  leistungMetrics: {
    total: number;
    gross: number;
    net: number;
    awaitingApproval: number;
    approved: number;
  };
  agencyServices: AgencyServiceItem[];
  orderServiceGroups: OrderServiceGroup[];
  serviceGroupPreviews: Record<string, OrderServiceGroupLinePreview>;
  serviceGroupsLoading: boolean;
  serviceGroupsError: string | null;
  generatingServiceGroupId: string | null;
  approvingLeistungId: string | null;
  reloadNonce: number;
  currentUserId: string | null;
  canCreateQuote: boolean;
  canAddLeistung: boolean;
  canApproveLeistung: boolean;
  canManagePartnerCosts: boolean;
  canCancelLeistungPermission: boolean;
  canManageOrderGroupAndAmendments: boolean;
  readsOnlyOrderPart: boolean;
  orderStepsLocked: boolean;
  orderPaused: boolean;
  orderPausedTitle: string;
  detailDocumentsHref: string;
  askSignedTermsChange: (refusal: ApiRequestError) => Promise<boolean>;
  onNavigate: (href: string) => void;
  onReload: () => void;
  onBumpReloadNonce: () => void;
  onOpenAddLeistung: () => void;
  onOpenServiceGroupWizard: () => void;
  onDeliverLeistung: (leistungId: string) => void;
  onEditServiceDate: (target: DeliverLeistungTarget) => void;
  onApproveLeistung: (leistungId: string) => void;
  onOpenPlannedCostEditor: (target: PlannedCostEditorTarget) => void;
  onOpenCancelLeistung: (target: CancelLeistungTarget) => void;
  onGenerateServiceGroupLines: (
    serviceGroupId: string,
    overrideDuplicates?: boolean,
  ) => void;
};

export function OrderCommercialServicesSection({
  orderDetail,
  estimateLeistungen,
  leistungMetrics,
  agencyServices,
  orderServiceGroups,
  serviceGroupPreviews,
  serviceGroupsLoading,
  serviceGroupsError,
  generatingServiceGroupId,
  approvingLeistungId,
  reloadNonce,
  currentUserId,
  canCreateQuote,
  canAddLeistung,
  canApproveLeistung,
  canManagePartnerCosts,
  canCancelLeistungPermission,
  canManageOrderGroupAndAmendments,
  readsOnlyOrderPart,
  orderStepsLocked,
  orderPaused,
  orderPausedTitle,
  detailDocumentsHref,
  askSignedTermsChange,
  onNavigate,
  onReload,
  onBumpReloadNonce,
  onOpenAddLeistung,
  onOpenServiceGroupWizard,
  onDeliverLeistung,
  onEditServiceDate,
  onApproveLeistung,
  onOpenPlannedCostEditor,
  onOpenCancelLeistung,
  onGenerateServiceGroupLines,
}: OrderCommercialServicesSectionProps) {
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const {
    locale,
    l,
    normalizeLeistungDescription,
    leistungStatusLabel,
    leistungBillingStatusLabel,
    formatMoney,
    formatDateTimeLabel,
  } = labels;

  const [expandedLeistungIds, setExpandedLeistungIds] = useState<
    Record<string, boolean>
  >({});
  const [groupSectionOpen, setGroupSectionOpen] = useState(false);
  const hasExpandedLeistung = Object.values(expandedLeistungIds).some(Boolean);
  const workspaceTaxProfiles = usePositionTaxProfiles(
    canAddLeistung && hasExpandedLeistung,
  );

  const agencyServiceById = useMemo(
    () => new Map(agencyServices.map((service) => [service.id, service])),
    [agencyServices],
  );

  const serviceGroupMetrics = useMemo(
    () => summarizeServiceGroupMetrics(orderServiceGroups),
    [orderServiceGroups],
  );

  return (
    <>
      <OrderQuotesEmbeddedPanel
        orderId={orderDetail.id}
        currency={orderDetail.currency || "EUR"}
        lang={lang}
        reloadNonce={reloadNonce}
        canCreateQuote={canCreateQuote}
        openEstimateOutdated={
          orderDetail.process_gates?.open_estimate_outdated ?? null
        }
        onChanged={onReload}
      />

      <section className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className={tokens.text.sectionTitle}>
              <SectionHeading icon={BriefcaseMedical}>
                {tx.providers_services}
              </SectionHeading>
            </h2>
            {leistungMetrics.total > 0 ? (
              <StatusChip
                tone="neutral"
                className="py-0 text-[11px] leading-5 tabular-nums"
              >
                {leistungMetrics.total}
              </StatusChip>
            ) : null}
          </div>
          {canAddLeistung && !orderStepsLocked ? (
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                size="sm"
                className="h-8 rounded-lg px-3"
                disabled={orderPaused}
                title={orderPaused ? orderPausedTitle : undefined}
                onClick={onOpenAddLeistung}
              >
                <Plus className="size-4" />
                {t.orders_add_service}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg px-3"
                disabled={orderPaused}
                title={orderPaused ? orderPausedTitle : undefined}
                onClick={onOpenServiceGroupWizard}
              >
                <Plus className="size-4" />
                {t.orders_service_group_wizard_create}
              </Button>
            </div>
          ) : null}
        </div>

        {estimateLeistungen.length > 0 || serviceGroupMetrics.total > 0 ? (
          <div className="flex flex-wrap items-center gap-x-6 gap-y-2 border-b border-border/60 bg-muted/20 px-4 py-2.5">
            <dl className="shrink-0">
              <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                {lang === "de"
                  ? "Auftragssumme (brutto)"
                  : "Сумма заказа (с НДС)"}
              </dt>
              <dd className="inline-flex flex-wrap items-baseline gap-x-1.5 font-mono text-sm font-semibold leading-snug tabular-nums text-foreground">
                <span>
                  {formatMoney(
                    estimateLeistungen.length > 0
                      ? (orderDetail.total_estimated ?? leistungMetrics.gross)
                      : leistungMetrics.gross,
                  )}
                </span>
                <span className="text-[11px] font-normal text-muted-foreground">
                  <span className="font-sans">
                    {lang === "de" ? "netto " : "нетто "}
                  </span>
                  {formatMoney(leistungMetrics.net)}
                </span>
              </dd>
            </dl>
            {leistungMetrics.awaitingApproval > 0 ? (
              <dl className="shrink-0">
                <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                  {t.orders_services_pending_approval_label}
                </dt>
                <dd className="font-mono text-sm font-semibold leading-snug tabular-nums text-amber-700 dark:text-amber-300">
                  {leistungMetrics.awaitingApproval}
                </dd>
              </dl>
            ) : null}
            {leistungMetrics.approved > 0 ? (
              <dl className="shrink-0">
                <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                  {t.orders_services_approved_label}
                </dt>
                <dd className="font-mono text-sm font-semibold leading-snug tabular-nums text-emerald-700 dark:text-emerald-300">
                  {leistungMetrics.approved}
                </dd>
              </dl>
            ) : null}
            {serviceGroupMetrics.total > 0 ? (
              <dl className="shrink-0">
                <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                  {t.orders_service_group_split_title}
                </dt>
                <dd className="font-mono text-sm font-semibold leading-snug tabular-nums text-foreground">
                  {serviceGroupMetrics.total}
                </dd>
              </dl>
            ) : null}
          </div>
        ) : null}

        <div className="space-y-2 p-3">
          {estimateLeistungen.length === 0 ? (
            <EmptyState
              title={
                lang === "de"
                  ? "Noch keine Leistungen hinzugefügt"
                  : "Услуги ещё не добавлены"
              }
            />
          ) : (
            estimateLeistungen.map((leistung, index) => {
              const lineAmounts = leistungLineAmounts(leistung);
              const taxonomyLabel = providerTaxonomyLabel(leistung, lang);
              const hasProvider = Boolean(
                leistung.provider_id || leistung.provider_name,
              );
              const hasDoctor = Boolean(
                (leistung.provider_id && leistung.doctor_id) ||
                  leistung.doctor_name,
              );
              const providerValue = leistung.provider_id ? (
                <StaffLink
                  to={`/providers/${leistung.provider_id}?return_to=/orders/${orderDetail.id}`}
                  className="min-w-0 max-w-full break-words text-left font-semibold text-sky-700 hover:text-sky-800"
                >
                  {leistung.provider_name || t.orders_open_provider}
                </StaffLink>
              ) : (
                leistung.provider_name || t.orders_unlinked
              );
              const doctorValue =
                leistung.provider_id && leistung.doctor_id ? (
                  <StaffLink
                    to={`/appointments?provider=${leistung.provider_id}&doctor=${leistung.doctor_id}`}
                    className="min-w-0 max-w-full break-words text-left font-semibold text-sky-700 hover:text-sky-800"
                  >
                    {leistung.doctor_name || t.orders_open_doctor_context}
                  </StaffLink>
                ) : (
                  leistung.doctor_name || t.orders_not_specified
                );
              const supportingDocumentValue = leistung.external_document_id ? (
                <div className="inline-flex flex-wrap items-center gap-1">
                  <button
                    type="button"
                    className="min-w-0 max-w-full break-words text-left font-semibold text-sky-700 hover:text-sky-800"
                    onClick={() => onNavigate(detailDocumentsHref)}
                  >
                    {leistung.external_document_auto_name ||
                      leistung.external_document_filename ||
                      t.orders_open_linked_document}
                  </button>
                  <DocumentSignatureAction
                    documentId={leistung.external_document_id}
                    title={
                      leistung.external_document_auto_name ||
                      leistung.external_document_filename ||
                      t.orders_open_linked_document
                    }
                    iconOnly
                  />
                </div>
              ) : leistung.is_cost_passthrough ? (
                t.orders_supporting_document_auto_link_hint
              ) : (
                t.orders_unlinked
              );
              const agencyServiceValue =
                leistung.agency_service_name || leistung.agency_service_key
                  ? agencyServiceNameLabel(
                      leistung.agency_service_key,
                      leistung.agency_service_name,
                      t,
                    )
                  : t.orders_not_catalog_linked;
              const catalogDescription = agencyServiceLineDescription(
                leistung.agency_service_key,
                orderServiceDescriptionText(
                  leistung.agency_service_description_snapshot ??
                    leistung.agency_service_description,
                  orderDetail,
                ),
                t,
              );
              const leistungTitle = agencyServiceLineDisplayName(
                normalizeLeistungDescription(leistung.description),
                leistung.agency_service_id
                  ? agencyServiceById.get(leistung.agency_service_id)
                  : undefined,
                t,
                lang,
              );
              const showDistinctAgencyBadge =
                Boolean(
                  leistung.agency_service_name || leistung.agency_service_key,
                ) &&
                agencyServiceValue.trim().toLowerCase() !==
                  leistungTitle.trim().toLowerCase();
              const billingStatus = leistung.billing_status ?? "not_invoiced";
              const invoiceReferences = leistung.invoice_references ?? [];
              const cancellation = leistungCancellationNote(leistung);
              const discountPercent = Number(leistung.discount_percent ?? 0);
              const plannedPartnerCostGross =
                numberFromUnknown(leistung.planned_partner_cost_gross) ?? 0;
              const hasDelivered = Boolean(
                leistung.service_date || leistung.delivered_at,
              );
              const canEditServiceDate =
                canApproveLeistung &&
                Boolean(leistung.delivered_at) &&
                (leistung.status === "delivered" ||
                  leistung.status === "approved") &&
                !leistung.source_interpreter_report_id &&
                !leistung.source_medical_appointment_id &&
                !leistung.source_service_group_id &&
                invoiceReferences.length === 0;
              const renderedDay =
                leistung.appointment_day || leistung.service_date;
              const deliveredDisplay = renderedDay
                ? formatAppDate(renderedDay) || renderedDay
                : formatDateTimeLabel(leistung.delivered_at);
              const detailsExpanded = Boolean(expandedLeistungIds[leistung.id]);
              const lineNotes = readableServiceLineNotes(leistung.notes, lang);

              return (
                <article
                  key={leistung.id}
                  className="overflow-hidden rounded-xl border border-border/80 bg-card [content-visibility:auto] [contain-intrinsic-size:auto_140px]"
                >
                  <div className="flex flex-col gap-2 px-3.5 py-2.5 sm:flex-row sm:items-start sm:justify-between">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-start gap-2.5">
                        <div className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full border border-border bg-muted/40 text-[11px] font-semibold text-muted-foreground tabular-nums">
                          {index + 1}
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <h3 className="min-w-0 max-w-full break-words text-[13.5px] font-semibold leading-snug text-foreground">
                              {leistungTitle}
                            </h3>
                            <Badge
                              variant="outline"
                              className={cn(
                                "rounded-full px-2 py-0 text-[11px] leading-5",
                                statusClassName(leistung.status),
                              )}
                            >
                              {leistungStatusLabel(leistung.status)}
                            </Badge>
                            <Badge
                              variant="outline"
                              className={cn(
                                "rounded-full px-2 py-0 text-[11px] leading-5",
                                leistungBillingStatusClass(billingStatus),
                              )}
                            >
                              {leistungBillingStatusLabel(billingStatus)}
                            </Badge>
                            <Badge
                              variant="outline"
                              data-testid="leistung-invoiced-quantity"
                              className="rounded-full px-2 py-0 text-[11px] leading-5 tabular-nums text-muted-foreground"
                            >
                              {lang === "de" ? "Abgerechnet" : "Выставлено"}:{" "}
                              <span className="ml-1 font-medium text-foreground">
                                {formatNumber(
                                  leistung.invoiced_quantity ?? 0,
                                  locale,
                                )}{" "}
                                / {formatNumber(leistung.quantity, locale)}
                              </span>
                            </Badge>
                            {leistung.is_cost_passthrough ? (
                              <Badge
                                variant="outline"
                                className="rounded-full border-violet-200 bg-violet-100 px-2 py-0 text-[11px] leading-5 text-violet-700"
                              >
                                {t.orders_cost_pass_through_badge}
                              </Badge>
                            ) : null}
                            {leistung.source_interpreter_report_id ? (
                              <Badge
                                variant="outline"
                                className="rounded-full border-emerald-200 bg-emerald-100 px-2 py-0 text-[11px] leading-5 text-emerald-700"
                              >
                                {t.orders_auto_billed_from_interpreter_report}
                              </Badge>
                            ) : null}
                            {leistung.source_medical_appointment_id ? (
                              <Badge
                                variant="outline"
                                className="rounded-full border-amber-200 bg-amber-100 px-2 py-0 text-[11px] leading-5 text-amber-700"
                              >
                                {t.orders_auto_billed_from_completed_appointment}
                              </Badge>
                            ) : null}
                            {leistung.source_order_amendment_id ? (
                              <Badge
                                variant="outline"
                                className="rounded-full border-orange-200 bg-orange-100 px-2 py-0 text-[11px] leading-5 text-orange-800"
                              >
                                {lang === "de"
                                  ? "Genehmigte Betragsänderung"
                                  : "Одобренное изменение суммы"}
                              </Badge>
                            ) : null}
                            {showDistinctAgencyBadge ? (
                              <Badge
                                variant="outline"
                                className="rounded-full border-sky-200 bg-sky-100 px-2 py-0 text-[11px] leading-5 text-sky-700"
                              >
                                {agencyServiceValue}
                              </Badge>
                            ) : null}
                            {taxonomyLabel ? (
                              <Badge
                                variant="outline"
                                className="h-auto max-w-full whitespace-normal break-words rounded-full px-2 py-0 text-left text-[11px] leading-5"
                              >
                                {taxonomyLabel}
                              </Badge>
                            ) : null}
                          </div>
                          {catalogDescription?.trim() && !detailsExpanded ? (
                            <p
                              title={catalogDescription.trim()}
                              className="mt-1 line-clamp-1 max-w-3xl text-[11.5px] leading-4 text-muted-foreground"
                            >
                              {catalogDescription.trim().replace(/\s+/g, " ")}
                            </p>
                          ) : null}
                          {cancellation ? (
                            <div
                              className="mt-1.5 max-w-3xl rounded-md border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs leading-snug text-rose-800"
                              data-testid="leistung-cancellation-note"
                            >
                              <span className="font-semibold">
                                {lang === "de" ? "Storniert" : "Отменено"}
                                {cancellation.cancelledAt
                                  ? ` · ${formatDateTimeLabel(cancellation.cancelledAt)}`
                                  : ""}
                              </span>
                              {cancellation.reason ? (
                                <span className="ml-1.5 whitespace-pre-wrap break-words">
                                  · {lang === "de" ? "Grund" : "Причина"}:{" "}
                                  {cancellation.reason}
                                </span>
                              ) : null}
                            </div>
                          ) : null}
                        </div>
                      </div>
                    </div>

                    <div className="shrink-0 sm:pl-4 sm:text-right">
                      {leistung.status === "cancelled" ? (
                        <div
                          className="text-xs leading-5 text-muted-foreground"
                          data-testid="leistung-cancelled-total"
                        >
                          {lang === "de"
                            ? "Storniert – zählt nicht zur Auftragssumme."
                            : "Отменена — не входит в сумму заказа."}
                        </div>
                      ) : (
                        <div className="money">
                          <div className="text-base font-semibold leading-tight text-foreground">
                            {formatMoney(lineAmounts.gross, leistung.currency)}
                          </div>
                          <div className="mt-0.5 text-[11px] leading-4 text-muted-foreground">
                            {formatNumber(leistung.quantity, locale)} ×{" "}
                            {formatMoney(leistung.unit_price, leistung.currency)}
                            {discountPercent > 0
                              ? ` · −${formatNumber(leistung.discount_percent, locale)}%`
                              : ""}
                            {" · "}
                            {leistungVatLabel(leistung, locale, lang)}
                            {" · "}
                            {lang === "de" ? "netto " : "нетто "}
                            {formatMoney(lineAmounts.net, leistung.currency)}
                          </div>
                        </div>
                      )}
                    </div>
                  </div>

                  <div
                    className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-border/60 bg-muted/15 px-3.5 py-1.5 text-xs empty:hidden"
                    data-testid="leistung-facts"
                  >
                    {invoiceReferences.length > 0 ? (
                      <span className="inline-flex flex-wrap items-center gap-1">
                        <span className="text-muted-foreground">
                          {lang === "de" ? "Rechnungen" : "Счета"}:
                        </span>
                        {invoiceReferences.map((invoice) => (
                          <button
                            key={invoice.invoice_id}
                            type="button"
                            className={cn(
                              "rounded-full border border-border bg-background px-2 py-0.5 text-[11px] font-semibold text-sky-700 hover:border-sky-300 hover:text-sky-800",
                              invoice.line_credited &&
                                "text-muted-foreground line-through",
                            )}
                            onClick={() =>
                              onNavigate(`/invoices?invoice=${invoice.invoice_id}`)
                            }
                            title={`${formatMoney(invoice.line_gross, leistung.currency)} · ${leistungBillingStatusLabel(invoice.line_credited ? "credited" : billingStatus)}`}
                          >
                            {invoice.invoice_number ||
                              (lang === "de" ? "Rechnung" : "Счёт")}
                          </button>
                        ))}
                      </span>
                    ) : null}
                    {hasProvider ? (
                      <span className="inline-flex items-center gap-1 text-muted-foreground">
                        <span>{t.common_provider}:</span>
                        <span className="text-foreground">{providerValue}</span>
                      </span>
                    ) : null}
                    {hasDoctor ? (
                      <span className="inline-flex items-center gap-1 text-muted-foreground">
                        <span>{t.common_doctor}:</span>
                        <span className="text-foreground">{doctorValue}</span>
                      </span>
                    ) : null}
                    {hasDelivered ? (
                      <span className="inline-flex items-center gap-1 text-muted-foreground">
                        <span>{l("orders_erbracht")}:</span>
                        <span className="font-medium text-foreground">
                          {deliveredDisplay}
                        </span>
                        {canEditServiceDate ? (
                          <button
                            type="button"
                            data-testid="leistung-service-date-edit"
                            aria-label={
                              lang === "de"
                                ? "Leistungsdatum ändern"
                                : "Изменить дату оказания"
                            }
                            title={
                              lang === "de"
                                ? "Leistungsdatum ändern"
                                : "Изменить дату оказания"
                            }
                            className="inline-flex size-5 items-center justify-center rounded text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                            onClick={() =>
                              onEditServiceDate({
                                id: leistung.id,
                                name: normalizeLeistungDescription(
                                  leistung.description,
                                ),
                                correctDate: leistung.service_date ?? "",
                              })
                            }
                          >
                            <Pencil aria-hidden="true" className="size-3" />
                          </button>
                        ) : null}
                      </span>
                    ) : null}
                    {leistung.approved_at ? (
                      <span className="inline-flex items-center gap-1 text-muted-foreground">
                        <span>{l("orders_freigegeben_2")}:</span>
                        <span className="font-medium text-foreground">
                          {formatDateTimeLabel(leistung.approved_at)}
                        </span>
                      </span>
                    ) : null}
                    {canManagePartnerCosts && plannedPartnerCostGross > 0 ? (
                      <span className="inline-flex items-center gap-1 tabular-nums text-muted-foreground">
                        <span>
                          {lang === "de"
                            ? "Partnerkosten"
                            : "Затраты на партнёра"}
                          :
                        </span>
                        <span className="money font-medium text-foreground">
                          {formatMoney(
                            leistung.planned_partner_cost_gross,
                            leistung.currency,
                          )}
                        </span>
                      </span>
                    ) : null}
                    {leistung.external_document_id ||
                    leistung.is_cost_passthrough ? (
                      <span className="inline-flex items-center gap-1 text-muted-foreground">
                        <span>{t.orders_supporting_document}:</span>
                        <span className="text-foreground">
                          {supportingDocumentValue}
                        </span>
                      </span>
                    ) : null}
                  </div>

                  <div
                    className="flex flex-wrap items-center gap-1.5 border-t border-border/50 px-3.5 py-1.5"
                    data-testid="leistung-actions"
                  >
                    {canApproveLeistung &&
                    !leistung.delivered_at &&
                    leistung.status !== "cancelled" &&
                    !(
                      leistung.status === "invoiced" &&
                      leistung.is_cost_passthrough &&
                      leistung.description.trim() === "Voraussichtliche Auslagen"
                    ) &&
                    !(
                      leistung.status === "invoiced" &&
                      !leistung.approved_at &&
                      !leistung.source_medical_appointment_id &&
                      (leistung.agency_service_key_snapshot ??
                        leistung.agency_service_key) === "interpreter_hours"
                    ) ? (
                      <Button
                        size="sm"
                        className={LEISTUNG_PRIMARY_ACTION_CLASS}
                        onClick={() => onDeliverLeistung(leistung.id)}
                        disabled={approvingLeistungId === leistung.id}
                      >
                        {approvingLeistungId === leistung.id ? (
                          <LoaderCircle className="size-3.5 animate-spin" />
                        ) : (
                          <CheckCircle2 className="size-3.5" />
                        )}
                        {lang === "de"
                          ? "Als erbracht markieren"
                          : "Отметить как оказанную"}
                      </Button>
                    ) : null}
                    {canApproveLeistung && leistung.status === "delivered" ? (
                      <Button
                        size="sm"
                        className={LEISTUNG_PRIMARY_ACTION_CLASS}
                        onClick={() => onApproveLeistung(leistung.id)}
                        disabled={approvingLeistungId === leistung.id}
                      >
                        {approvingLeistungId === leistung.id ? (
                          <LoaderCircle className="size-3.5 animate-spin" />
                        ) : (
                          <CheckCircle2 className="size-3.5" />
                        )}
                        {t.orders_approve}
                      </Button>
                    ) : null}
                    {canManagePartnerCosts && leistung.status !== "cancelled" ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-7 rounded-md px-2.5 text-xs"
                        onClick={() =>
                          onOpenPlannedCostEditor({
                            leistungId: leistung.id,
                            serviceName: leistungTitle,
                            amounts: partnerCostAmountsFrom(
                              leistung.planned_partner_cost_net,
                              leistung.planned_partner_cost_vat,
                              leistung.planned_partner_cost_gross,
                            ),
                            reason: "",
                            requestId: crypto.randomUUID(),
                          })
                        }
                      >
                        {lang === "de"
                          ? "Geplante Partnerkosten bearbeiten"
                          : "Изменить плановые затраты на партнёра"}
                      </Button>
                    ) : null}
                    <div className="ml-auto flex flex-wrap items-center gap-1">
                      {canCancelLeistung(
                        leistung,
                        canCancelLeistungPermission,
                      ) ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 rounded-md px-2 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive"
                          onClick={() =>
                            onOpenCancelLeistung({
                              id: leistung.id,
                              name: normalizeLeistungDescription(
                                leistung.description,
                              ),
                            })
                          }
                          disabled={approvingLeistungId === leistung.id}
                        >
                          <Ban className="size-3.5" />
                          {lang === "de"
                            ? "Leistung stornieren"
                            : "Отменить услугу"}
                        </Button>
                      ) : null}
                      <button
                        type="button"
                        aria-expanded={detailsExpanded}
                        onClick={() =>
                          setExpandedLeistungIds((current) => ({
                            ...current,
                            [leistung.id]: !current[leistung.id],
                          }))
                        }
                        className="inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs font-medium text-muted-foreground hover:bg-muted/60 hover:text-foreground"
                      >
                        <span>{lang === "de" ? "Details" : "Подробности"}</span>
                        <ChevronDown
                          aria-hidden="true"
                          className={cn(
                            "size-3.5 transition-transform",
                            detailsExpanded && "rotate-180",
                          )}
                        />
                      </button>
                    </div>
                  </div>

                  {detailsExpanded ? (
                    <div className="space-y-2.5 border-t border-border/60 bg-muted/10 px-3.5 py-2.5">
                      {catalogDescription?.trim() ? (
                        <p className="max-w-3xl whitespace-pre-wrap text-xs leading-relaxed text-muted-foreground">
                          {catalogDescription.trim()}
                        </p>
                      ) : null}
                      <div className="grid grid-cols-2 gap-x-5 gap-y-2 md:grid-cols-3 xl:grid-cols-4">
                        <LineFact label={t.common_provider} value={providerValue} />
                        <LineFact label={t.common_doctor} value={doctorValue} />
                        <LineFact
                          label={t.orders_agency_service}
                          value={agencyServiceValue}
                        />
                        <LineFact
                          label={t.orders_billing_source}
                          value={billingSourceLabel(leistung, lang)}
                        />
                        <LineFact
                          label={t.orders_supporting_document}
                          value={supportingDocumentValue}
                        />
                        {canManagePartnerCosts ? (
                          <LineFact
                            label={
                              lang === "de"
                                ? "Geplante Partnerkosten (brutto)"
                                : "Плановые затраты на партнёра"
                            }
                            value={
                              <span className="money">
                                {formatMoney(
                                  leistung.planned_partner_cost_gross,
                                  leistung.currency,
                                )}
                              </span>
                            }
                          />
                        ) : null}
                        {discountPercent > 0 ? (
                          <LineFact
                            label={lang === "de" ? "Rabatt" : "Скидка"}
                            value={
                              <>
                                {formatNumber(leistung.discount_percent, locale)}{" "}
                                % · −
                                <span className="money">
                                  {formatMoney(
                                    moneyLineDiscount(
                                      Number(leistung.quantity ?? 0),
                                      Number(
                                        leistung.unit_price_snapshot ??
                                          leistung.unit_price ??
                                          0,
                                      ),
                                      discountPercent,
                                    ),
                                    leistung.currency,
                                  )}
                                </span>
                              </>
                            }
                          />
                        ) : null}
                        <LineFact
                          label={l("orders_erbracht")}
                          value={deliveredDisplay}
                        />
                        <LineFact
                          label={l("orders_freigegeben_2")}
                          value={formatDateTimeLabel(leistung.approved_at)}
                        />
                      </div>
                    </div>
                  ) : null}

                  {detailsExpanded &&
                  canAddLeistung &&
                  !orderStepsLocked &&
                  leistung.status !== "cancelled" &&
                  leistung.status !== "invoiced" &&
                  invoiceReferences.length === 0 ? (
                    <OrderLineTermsEditor
                      key={`${leistung.id}:${String(leistung.discount_percent ?? "")}:${leistung.tax_profile_id ?? ""}`}
                      discountPercent={leistung.discount_percent}
                      taxProfileId={leistung.tax_profile_id}
                      isCostPassthrough={Boolean(leistung.is_cost_passthrough)}
                      profiles={workspaceTaxProfiles}
                      lang={lang === "de" ? "de" : "ru"}
                      onSave={async (payload) => {
                        await withSignedTermsConfirmation(
                          (confirmSignatureReset) =>
                            updateOrderLeistungTerms(orderDetail.id, leistung.id, {
                              ...payload,
                              confirm_signature_reset: confirmSignatureReset,
                            }),
                          askSignedTermsChange,
                        );
                        onReload();
                      }}
                    />
                  ) : null}
                  {lineNotes ? (
                    <div className="whitespace-pre-line border-t border-border/60 px-3.5 py-2 text-xs leading-snug text-muted-foreground">
                      {lineNotes}
                    </div>
                  ) : null}
                </article>
              );
            })
          )}
        </div>
      </section>

      {!readsOnlyOrderPart ? (
        <OrderAmendmentsSection
          key={orderDetail.id}
          orderId={orderDetail.id}
          refreshKey={reloadNonce}
          onChanged={onReload}
          currentUserId={currentUserId}
          canManage={
            canManageOrderGroupAndAmendments &&
            !orderStepsLocked &&
            Boolean(orderDetail.patient_id)
          }
        />
      ) : null}

      <details
        open={orderServiceGroups.length > 0}
        className="group overflow-hidden rounded-xl border border-border/70 bg-card"
      >
        <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
          <SectionHeading icon={Split}>
            {t.orders_service_group_split_title}
            {orderServiceGroups.length > 0
              ? ` (${orderServiceGroups.length})`
              : ""}
          </SectionHeading>
          <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
        </summary>
        <div className="space-y-3 border-t border-border/60 p-4">
          {serviceGroupsError ? (
            <Banner tone="error" withIcon>
              {serviceGroupsError}
            </Banner>
          ) : null}
          {serviceGroupsLoading ? (
            <div className="rounded-xl border border-border/50 bg-muted/25 px-4 py-5 text-sm text-muted-foreground">
              {t.orders_service_groups_loading}
            </div>
          ) : null}
          {orderServiceGroups.map((group) => (
            <OrderServiceGroupPanel
              key={group.id}
              group={{
                ...group,
                participants: group.participants ?? [],
              }}
              preview={serviceGroupPreviews[group.id] ?? null}
              generating={generatingServiceGroupId === group.id}
              onGenerate={
                canAddLeistung && !orderStepsLocked && !orderPaused
                  ? (overrideDuplicates) =>
                      onGenerateServiceGroupLines(group.id, overrideDuplicates)
                  : undefined
              }
            />
          ))}
          {!serviceGroupsLoading &&
          !serviceGroupsError &&
          orderServiceGroups.length === 0 ? (
            <EmptyState
              title={l("orders_keine_servicegruppen")}
              description={l(
                "orders_erstellen_sie_eine_gruppe_um_leistungen_aus_beteiligten",
              )}
            />
          ) : null}
        </div>
      </details>

      <details
        open={groupSectionOpen}
        onToggle={(event) => setGroupSectionOpen(event.currentTarget.open)}
        className="group overflow-hidden rounded-xl border border-border/70 bg-card"
      >
        <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
          <SectionHeading icon={UsersRound}>
            {lang === "de" ? "Auftragsgruppe" : "Групповой заказ"}
          </SectionHeading>
          <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
        </summary>
        {groupSectionOpen ? (
          <div className="border-t border-border/60 p-4">
            <Suspense fallback={<OrderSectionLoadingFallback label={t.common_loading} />}>
              <LazyOrderGroupPanel
                key={orderDetail.id}
                orderId={orderDetail.id}
                refreshKey={`${String(orderDetail.total_estimated ?? "")}|${orderDetail.leistungen?.length ?? 0}`}
                canManage={canManageOrderGroupAndAmendments}
                onPayerSaved={onBumpReloadNonce}
              />
            </Suspense>
          </div>
        ) : null}
      </details>
    </>
  );
}
