import { ReceiptText } from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Banner as ShellBanner } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { invoiceSubjectName } from "../../model/invoice-model";
import type { InvoicesPageText } from "../../model/invoices-page-helpers";
import type { InvoiceItem } from "../../model/types";
import {
  InvoiceDetailContextSections,
  type InvoiceDetailContextSectionsProps,
} from "../sections/invoice-detail-context-sections";
import {
  InvoiceDetailCreditRefundSection,
  type InvoiceDetailCreditRefundSectionProps,
} from "../sections/invoice-detail-credit-refund-section";
import {
  InvoiceDetailHeaderOverview,
  type InvoiceDetailHeaderOverviewProps,
} from "../sections/invoice-detail-header-overview";
import {
  InvoiceDetailPaymentsSection,
  type InvoiceDetailPaymentsSectionProps,
} from "../sections/invoice-detail-payments-section";
import {
  InvoiceDetailTablesSection,
  type InvoiceDetailTablesSectionProps,
} from "../sections/invoice-detail-tables-section";
import { EmptyState, LoadingState } from "../shared/invoices-primitives";

export type InvoiceDetailSheetProps = {
  open: boolean;
  dirty: boolean;
  detailBusy: boolean;
  detailError: string | null;
  detail: InvoiceItem | null;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onClose: () => void;
  headerProps: Omit<
    InvoiceDetailHeaderOverviewProps,
    "detail" | "text" | "locale" | "formatMoney"
  >;
  paymentsProps: Omit<
    InvoiceDetailPaymentsSectionProps,
    "detail" | "text" | "locale" | "formatMoney"
  >;
  creditRefundProps: Omit<
    InvoiceDetailCreditRefundSectionProps,
    "detail" | "text" | "locale" | "formatMoney"
  >;
  contextProps: Omit<InvoiceDetailContextSectionsProps, "detail" | "text" | "formatMoney">;
  tablesProps: Omit<
    InvoiceDetailTablesSectionProps,
    "detail" | "text" | "locale" | "formatMoney"
  >;
};

export function InvoiceDetailSheet({
  open,
  dirty,
  detailBusy,
  detailError,
  detail,
  text,
  locale,
  formatMoney,
  onClose,
  headerProps,
  paymentsProps,
  creditRefundProps,
  contextProps,
  tablesProps,
}: InvoiceDetailSheetProps) {
  const { t, lang } = useLang();

  return (
    <Sheet
      dirty={dirty}
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(960px,70vw)]"
      >
        <AdminSheetScaffold
          icon={ReceiptText}
          title={
            detail
              ? `${detail.invoice_number?.trim() || (lang === "de" ? "Rechnung" : "Счёт")} / ${invoiceSubjectName(detail)}`
              : t.invoices_title
          }
          description={text.detailSheetDescription}
        >
          {detailBusy ? (
            <LoadingState label={t.common_loading} />
          ) : detailError ? (
            <ShellBanner tone="error">{detailError}</ShellBanner>
          ) : !detail ? (
            <EmptyState
              title={text.noInvoiceSelected}
              description={text.noInvoiceSelectedDescription}
            />
          ) : (
            <div className="space-y-4 rounded-xl">
              <InvoiceDetailHeaderOverview
                detail={detail}
                text={text}
                locale={locale}
                formatMoney={formatMoney}
                {...headerProps}
              />
              <InvoiceDetailPaymentsSection
                detail={detail}
                text={text}
                locale={locale}
                formatMoney={formatMoney}
                {...paymentsProps}
              />
              <InvoiceDetailCreditRefundSection
                detail={detail}
                text={text}
                locale={locale}
                formatMoney={formatMoney}
                {...creditRefundProps}
              />
              <InvoiceDetailContextSections
                detail={detail}
                text={text}
                formatMoney={formatMoney}
                {...contextProps}
              />
              <InvoiceDetailTablesSection
                detail={detail}
                text={text}
                locale={locale}
                formatMoney={formatMoney}
                {...tablesProps}
              />
            </div>
          )}
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
