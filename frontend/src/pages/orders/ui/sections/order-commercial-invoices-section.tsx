import { useMemo } from "react";
import { useLang } from "@/lib/i18n";
import { orderInvoiceStripFigures } from "../../model/order-invoice-strip";
import { formatNumber } from "../../model/order-model";
import { createOrderPageLabels } from "../../model/orders-page-helpers";
import type { OrderDetail, OrderEconomics } from "../../model/types";
import { OrderPatientInvoicesPanel } from "../order-commercial-panels";
import { OrderFullEconomicsCard } from "../order-full-economics-card";

export type OrderCommercialInvoicesSectionProps = {
  orderDetail: OrderDetail;
  orderEconomics: OrderEconomics | null;
  orderEconomicsLoading: boolean;
  orderEconomicsError: string | null;
  detailPatientId: string | null;
  detailInvoicesHref: string;
  reloadNonce: number;
  canCreateInvoice: boolean;
  orderStepsLocked: boolean;
  onReload: () => void;
};

export function OrderCommercialInvoicesSection({
  orderDetail,
  orderEconomics,
  orderEconomicsLoading,
  orderEconomicsError,
  detailPatientId,
  detailInvoicesHref,
  reloadNonce,
  canCreateInvoice,
  orderStepsLocked,
  onReload,
}: OrderCommercialInvoicesSectionProps) {
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const { locale, formatMoney, formatOptionalMoney } = labels;

  return (
    <>
      <OrderPatientInvoicesPanel
        orderId={orderDetail.id}
        patientId={detailPatientId}
        currency={orderDetail.currency || "EUR"}
        lang={lang}
        reloadNonce={reloadNonce}
        invoicesHref={detailInvoicesHref}
        canCreateInvoice={canCreateInvoice}
        orderStepsLocked={orderStepsLocked}
        economicsFigures={orderInvoiceStripFigures(
          orderEconomics?.order_id === orderDetail.id
            ? orderEconomics.actual
            : null,
        )}
        onChanged={onReload}
      />

      <OrderFullEconomicsCard
        orderDetail={orderDetail}
        orderEconomics={orderEconomics}
        orderEconomicsLoading={orderEconomicsLoading}
        orderEconomicsError={orderEconomicsError}
        lang={lang}
        locale={locale}
        loadingLabel={t.common_loading}
        openInvoicesLabel={t.finance_order_open_invoices}
        advanceAvailableLabel={t.finance_order_advance_available}
        patientCreditLabel={t.finance_order_patient_credit}
        formatMoney={formatMoney}
        formatOptionalMoney={formatOptionalMoney}
        formatNumber={formatNumber}
      />
    </>
  );
}
