import { Suspense, lazy, useMemo, type Dispatch, type SetStateAction } from "react";
import {
  ChevronRight,
  ClipboardList,
  Info,
  LoaderCircle,
  ReceiptText,
  Wallet,
  WalletCards,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import {
  Banner,
  StatusBadge,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { isOutdatedCurrentVersion } from "@/pages/documents/model/outdated-document-version";
import {
  READINESS_GATES_ANCHOR_ID,
  SIGNATURE_RESET_REASON,
  isOverageDeclineBlockingReason,
  isPendingOverageBlockingReason,
  orderBlockingReasonAnchor,
  orderBlockingReasonPlanningStep,
  orderBlockingReasonSection,
  orderBlockingReasonSubTab,
} from "../../model/blocking-reasons";
import { clientSignatureNote } from "../../model/client-signature";
import { sumDeliveredLeistungGross } from "../../model/order-model";
import { localizeOrderNeedLabel, summarizeOrderNeeds } from "../../model/order-needs";
import type { OrderNextStep } from "../../model/order-next-step";
import {
  billedOutsideOrderTotalGross,
  orderNotYetBilledGross,
} from "../../model/order-prepayment";
import { createOrderPageLabels } from "../../model/orders-page-helpers";
import type {
  OrderDetail,
  OrderEconomics,
  OrderProcessGateFormState,
  SupportingDocumentOption,
} from "../../model/types";
import type { OrderPlanningStep, OrderSectionKey } from "../../sections";
import { OrderConciergeSales } from "../order-concierge-sales";
import { OrderKeyValueCard, OrderKeyValueRow } from "../order-key-value-card";
import { OrderNextStepsCard } from "../order-next-steps-card";
import { OrderPeriodCard } from "../order-period-card";
import { OrderPrepaymentCard } from "../order-prepayment-card";
import { OrderReadinessGatesCard } from "../order-readiness-gates-card";
import { OrderSubscriptionCard } from "../order-subscription-card";
import {
  OrderFinancialMetric,
  SectionCard,
} from "../shared/orders-primitives";

const LazyOrderResignAction = lazy(() =>
  import("../order-resign-action").then((module) => ({
    default: module.OrderResignAction,
  })),
);

function buildKeyedOccurrences<T>(
  items: readonly T[],
  keyOf: (item: T) => string,
): Array<{ key: string; item: T; position: number }> {
  const counts = new Map<string, number>();
  return items.map((item, position) => {
    const base = keyOf(item);
    const seen = (counts.get(base) ?? 0) + 1;
    counts.set(base, seen);
    return { key: `${base}\u0000${seen}`, item, position };
  });
}

export type OrderOverviewSectionProps = {
  orderDetail: OrderDetail;
  orderDocuments: SupportingDocumentOption[];
  orderEconomics: OrderEconomics | null;
  orderEconomicsLoading: boolean;
  orderEconomicsError: string | null;
  readsOnlyOrderPart: boolean;
  canManagePhase: boolean;
  canManageDebt: boolean;
  orderStepsLocked: boolean;
  detailPatientId: string | null;
  detailRequiresPatient: boolean;
  detailDocumentsHref: string;
  orderNextStep: OrderNextStep | null;
  orderNextStepReasons: string[];
  orderNextStepBlocked: boolean;
  leistungMetrics: {
    total: number;
    delivered: number;
    approved: number;
  };
  processGateReadinessApplicable: boolean;
  signatureResetPending: boolean;
  processGateForm: OrderProcessGateFormState;
  processGateBusy: boolean;
  packageCoverageDirty: boolean;
  processGateError: string | null;
  buildWorkspaceHref: (
    orderId: string,
    section: OrderSectionKey,
    options?: { sub?: string | null; step?: OrderPlanningStep | null },
  ) => string;
  onNavigate: (href: string) => void;
  onScrollToAnchor: (elementId: string) => void;
  onOpenDebtManagement: () => void;
  onProcessGateFormChange: Dispatch<SetStateAction<OrderProcessGateFormState>>;
  onSavePackageCoverage: () => void;
  onReload: () => void;
};

export function OrderOverviewSection({
  orderDetail,
  orderDocuments,
  orderEconomics,
  orderEconomicsLoading,
  orderEconomicsError,
  readsOnlyOrderPart,
  canManagePhase,
  canManageDebt,
  orderStepsLocked,
  detailPatientId,
  detailRequiresPatient,
  detailDocumentsHref,
  orderNextStep,
  orderNextStepReasons,
  orderNextStepBlocked,
  leistungMetrics,
  processGateReadinessApplicable,
  signatureResetPending,
  processGateForm,
  processGateBusy,
  packageCoverageDirty,
  processGateError,
  buildWorkspaceHref,
  onNavigate,
  onScrollToAnchor,
  onOpenDebtManagement,
  onProcessGateFormChange,
  onSavePackageCoverage,
  onReload,
}: OrderOverviewSectionProps) {
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const {
    l,
    phaseLabel,
    debtStatusLabel,
    packageCoverageLabel,
    localizedBlockingReason,
    formatMoney,
    formatOptionalMoney,
    formatDateLabel,
    formatDateTimeLabel,
  } = labels;

  const orderNeedSummary = useMemo(
    () => summarizeOrderNeeds(orderDetail.needs_description),
    [orderDetail.needs_description],
  );
  const keyedServices = useMemo(
    () =>
      buildKeyedOccurrences(
        orderNeedSummary.services,
        (service) => `${service.name}\u0000${service.note ?? ""}`,
      ),
    [orderNeedSummary.services],
  );
  const keyedAdditionalNotes = useMemo(
    () => buildKeyedOccurrences(orderNeedSummary.additionalNotes, (note) => note),
    [orderNeedSummary.additionalNotes],
  );
  const notYetBilledGross = useMemo(() => {
    if (!orderEconomics) return 0;
    return orderNotYetBilledGross(
      orderDetail.total_estimated,
      orderEconomics.actual.billed_to_patient_gross,
      orderEconomics.actual.final_invoice_issued,
      billedOutsideOrderTotalGross(orderEconomics.services),
    );
  }, [orderDetail.total_estimated, orderEconomics]);

  return (
    <>
      {!readsOnlyOrderPart ? (
        <OrderNextStepsCard
          orderDetail={orderDetail}
          lang={lang}
          orderNextStep={orderNextStep}
          orderNextStepReasons={orderNextStepReasons}
          orderNextStepBlocked={orderNextStepBlocked}
          phaseLabel={phaseLabel}
          localizedBlockingReason={localizedBlockingReason}
          onOpenSection={(section) =>
            onNavigate(buildWorkspaceHref(orderDetail.id, section))
          }
          onOpenBlocker={(reason) => {
            if (
              (isOverageDeclineBlockingReason(reason) ||
                isPendingOverageBlockingReason(reason)) &&
              detailPatientId
            ) {
              onNavigate(`/patients/${detailPatientId}?tab=invoices`);
              return;
            }
            const targetSection = orderBlockingReasonSection(reason);
            const targetSub = orderBlockingReasonSubTab(reason);
            const targetStep = orderBlockingReasonPlanningStep(reason);
            const targetAnchor =
              orderBlockingReasonAnchor(reason) ??
              (targetSection === "overview" && reason !== SIGNATURE_RESET_REASON
                ? READINESS_GATES_ANCHOR_ID
                : null);
            if (targetAnchor) {
              onScrollToAnchor(targetAnchor);
            }
            onNavigate(
              buildWorkspaceHref(orderDetail.id, targetSection, {
                sub: targetSub,
                step: targetStep,
              }),
            );
          }}
        />
      ) : null}

      <OrderKeyValueCard
        icon={ClipboardList}
        title={lang === "de" ? "Auftrag auf einen Blick" : "Главное о заказе"}
        testId="order-overview-card"
        action={
          orderNeedSummary.interpreterRequired ? (
            <StatusBadge tone="warning">
              {lang === "de" ? "Dolmetscher erforderlich" : "Нужен переводчик"}
            </StatusBadge>
          ) : null
        }
      >
        <OrderKeyValueRow
          label={lang === "de" ? "Hauptanliegen" : "Основная потребность"}
        >
          {orderNeedSummary.primaryNeed || tx.common_not_set}
        </OrderKeyValueRow>
        {keyedServices.map(({ key, item: service, position }) => (
          <OrderKeyValueRow
            key={key}
            label={
              position === 0
                ? lang === "de"
                  ? "Gewünschte Leistungen"
                  : "Запрошенные услуги"
                : ""
            }
          >
            <span className="grid grid-cols-[1.25rem_minmax(0,1fr)] gap-1">
              <span className="pt-px font-mono text-[11px] text-muted-foreground">
                {position + 1}
              </span>
              <span className="min-w-0">
                <span className="block">
                  {localizeOrderNeedLabel(service.name, lang)}
                </span>
                {service.note ? (
                  <span className="mt-0.5 block whitespace-pre-line text-xs font-normal leading-5 text-muted-foreground">
                    {service.note}
                  </span>
                ) : null}
              </span>
            </span>
          </OrderKeyValueRow>
        ))}
        {orderNeedSummary.facts.map((fact) => (
          <OrderKeyValueRow
            key={`${fact.label}-${fact.value}`}
            label={localizeOrderNeedLabel(fact.label, lang)}
          >
            {fact.value}
          </OrderKeyValueRow>
        ))}
        {keyedAdditionalNotes.map(({ key, item: note, position }) => (
          <OrderKeyValueRow
            key={key}
            label={
              position === 0 ? (lang === "de" ? "Hinweise" : "Примечания") : ""
            }
          >
            <span className="whitespace-pre-line font-normal">{note}</span>
          </OrderKeyValueRow>
        ))}
        <OrderKeyValueRow label={lang === "de" ? "Erstellt" : "Создан"}>
          {formatDateTimeLabel(orderDetail.created_at)}
        </OrderKeyValueRow>
        <OrderKeyValueRow
          label={lang === "de" ? "Leistungsfortschritt" : "Состояние услуг"}
        >
          {l("orders_leistung_metrics_summary", {
            count: leistungMetrics.total,
            total: leistungMetrics.total,
            delivered: leistungMetrics.delivered,
            approved: leistungMetrics.approved,
          })}
        </OrderKeyValueRow>
        {(() => {
          const note = clientSignatureNote(
            orderDetail.client_signature,
            Boolean(orderDetail.signed_patient),
            orderDetail.total_estimated,
            orderDetail.currency,
            sumDeliveredLeistungGross(orderDetail.leistungen),
          );
          const singleOrderCovered =
            Boolean(orderDetail.patient_id) &&
            orderDocuments.some(
              (document) =>
                document.order_id === orderDetail.id &&
                document.generated_template_id === "single_order" &&
                isOutdatedCurrentVersion(document),
            );
          if (note?.tone === "warning" && singleOrderCovered) return null;
          return note ? (
            <div className="space-y-2 px-3.5 py-2.5">
              <p
                data-testid="order-client-signed-version"
                className={
                  note.tone === "warning"
                    ? "rounded-lg border border-amber-200 bg-amber-50/70 px-3 py-2 text-xs leading-5 text-amber-900 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-200"
                    : "rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs leading-5 text-sky-900 dark:border-sky-800 dark:bg-sky-950/30 dark:text-sky-200"
                }
              >
                {note.text}
              </p>
              {note.tone === "warning" ? (
                <Suspense fallback={null}>
                  <LazyOrderResignAction
                    orderId={orderDetail.id}
                    patientId={orderDetail.patient_id}
                    leadId={orderDetail.source_lead_id}
                    lang={lang}
                  />
                </Suspense>
              ) : null}
            </div>
          ) : null;
        })()}
      </OrderKeyValueCard>

      {orderDetail.process_gates ? (
        <OrderReadinessGatesCard
          orderDetail={orderDetail}
          lang={lang}
          processGateReadinessApplicable={processGateReadinessApplicable}
          signatureResetPending={signatureResetPending}
          detailRequiresPatient={detailRequiresPatient}
          detailDocumentsHref={detailDocumentsHref}
          canManageDebt={canManageDebt}
          canManagePhase={canManagePhase && !orderStepsLocked}
          processGateForm={processGateForm}
          processGateBusy={processGateBusy}
          packageCoverageDirty={packageCoverageDirty}
          processGateError={processGateError}
          selectClassName={selectClassName}
          textareaClassName={textareaClassName}
          l={l}
          debtStatusLabel={debtStatusLabel}
          packageCoverageLabel={packageCoverageLabel}
          localizedBlockingReason={localizedBlockingReason}
          formatMoney={formatMoney}
          formatDateLabel={formatDateLabel}
          formatDateTimeLabel={formatDateTimeLabel}
          onOpenDebtManagement={onOpenDebtManagement}
          onOpenCommercialInvoices={() =>
            onNavigate(
              buildWorkspaceHref(orderDetail.id, "commercial", {
                sub: "invoices",
              }),
            )
          }
          onProcessGateFormChange={onProcessGateFormChange}
          onSavePackageCoverage={onSavePackageCoverage}
        />
      ) : null}

      {orderDetail.patient_id ? (
        <OrderSubscriptionCard
          key={orderDetail.id}
          orderId={orderDetail.id}
          orderStatus={orderDetail.status}
          lang={lang}
        />
      ) : null}

      <div className="grid gap-2 @min-[48rem]:grid-cols-2">
        <OrderPeriodCard
          order={orderDetail}
          canEdit={canManagePhase && !orderStepsLocked}
          lang={lang}
          onSaved={onReload}
        />

        <OrderPrepaymentCard
          order={orderDetail}
          canEdit={canManagePhase && !orderStepsLocked}
          lang={lang}
          onSaved={onReload}
          advanceInvoiceHref={
            detailPatientId
              ? buildWorkspaceHref(orderDetail.id, "commercial", {
                  sub: "invoices",
                })
              : null
          }
        />
      </div>

      <SectionCard
        icon={Wallet}
        title={lang === "de" ? "Finanzen des Auftrags" : "Деньги по заказу"}
        action={
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-md"
              onClick={() =>
                onNavigate(
                  buildWorkspaceHref(orderDetail.id, "commercial", {
                    sub: "services",
                  }),
                )
              }
            >
              <WalletCards className="size-3.5" />
              {lang === "de" ? "Leistungen & KV" : "Услуги и сметы"}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-md"
              onClick={() =>
                onNavigate(
                  buildWorkspaceHref(orderDetail.id, "commercial", {
                    sub: "invoices",
                  }),
                )
              }
            >
              <ReceiptText className="size-3.5" />
              {lang === "de" ? "Rechnungen" : "Счета по заказу"}
            </Button>
          </>
        }
      >
        {orderEconomicsLoading && !orderEconomics ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <LoaderCircle className="size-4 animate-spin" />
            {t.common_loading}
          </div>
        ) : orderEconomicsError ? (
          <Banner tone="error" withIcon>
            {orderEconomicsError}
          </Banner>
        ) : orderEconomics ? (
          <div className="space-y-4">
            <dl className="grid gap-2 @min-[30rem]:grid-cols-2 @min-[56rem]:grid-cols-4">
              <OrderFinancialMetric
                label={lang === "de" ? "Auftragssumme" : "Сумма заказа"}
                value={formatMoney(
                  orderDetail.total_estimated ??
                    orderEconomics.planned.revenue_gross,
                  orderEconomics.currency,
                )}
                emphasis
              />
              <OrderFinancialMetric
                label={
                  lang === "de" ? "Dem Patienten berechnet" : "Выставлено пациенту"
                }
                value={formatMoney(
                  orderEconomics.actual.billed_to_patient_gross ??
                    orderEconomics.actual.recognized_revenue_gross,
                  orderEconomics.currency,
                )}
              />
              <OrderFinancialMetric
                label={
                  lang === "de" ? "Vom Patienten erhalten" : "Получено от пациента"
                }
                value={formatMoney(
                  orderEconomics.actual.patient_cash_collected_gross,
                  orderEconomics.currency,
                )}
              />
              <OrderFinancialMetric
                label={
                  lang === "de"
                    ? "Noch vom Patienten zu erhalten"
                    : "Осталось получить"
                }
                value={formatMoney(
                  orderEconomics.actual.patient_open_gross ??
                    orderEconomics.actual.invoice_outstanding_gross,
                  orderEconomics.currency,
                )}
              />
            </dl>
            {notYetBilledGross > 0 ? (
              <StatusChip
                tone="warning"
                className="w-fit whitespace-normal"
                data-testid="order-not-yet-billed"
              >
                <Info aria-hidden="true" className="size-3.5 shrink-0" />
                <span>
                  {lang === "de"
                    ? "Noch nicht in Rechnung gestellt:"
                    : "Ещё не выставлено счётом:"}{" "}
                  <span className="money">
                    {formatMoney(notYetBilledGross, orderEconomics.currency)}
                  </span>
                </span>
              </StatusChip>
            ) : null}
            <OrderConciergeSales
              economics={orderEconomics}
              lang={lang}
              formatMoney={formatOptionalMoney}
            />

            {orderEconomics.warnings.length > 0 ? (
              <Banner tone="warning" withIcon>
                {lang === "de"
                  ? "Einige Beträge benötigen Aufmerksamkeit. Öffnen Sie den vollständigen Bericht für Details."
                  : "Некоторые суммы требуют внимания. Откройте полный расчёт для подробностей."}
              </Banner>
            ) : null}

            <div className="flex justify-end">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-md text-xs"
                onClick={() =>
                  onNavigate(
                    buildWorkspaceHref(orderDetail.id, "commercial", {
                      sub: "invoices",
                    }),
                  )
                }
              >
                {lang === "de"
                  ? "Vollständige Wirtschaftlichkeit & Rechnungen öffnen"
                  : "Открыть полную экономику и счета"}
                <ChevronRight className="size-3.5" />
              </Button>
            </div>
          </div>
        ) : null}
      </SectionCard>
    </>
  );
}
