import { memo, type ReactNode } from "react";
import { ChevronRight, CreditCard, LoaderCircle, ReceiptText } from "lucide-react";

import { MollieMark } from "@/components/mollie-mark";
import { Button } from "@/components/ui/button";
import { CountBadge, EmptyCell, StatusBadge, tokens } from "@/components/ui-shell";
import { usePortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  portalInvoiceIsThirdParty,
  portalInvoiceNeedsNoPaymentProof,
  portalInvoicePaidByRepresentative,
  portalInvoiceShownStatus,
  portalThirdPartyPayerLabel,
  usePortalLabels,
  type PortalInvoiceItem,
} from "@/pages/patients/model/portal-shared";

import {
  invoiceAmountsVisible,
  invoiceTypeBadgeTone,
  isSettledInvoiceStatus,
  portalInvoiceCreditLine,
  portalInvoiceNetTotal,
  type PortalInvoicesCopy,
} from "../../model/portal-invoices-model";
import { PortalDateChip, PortalSection as Section } from "../portal-page-layout";

export function PortalInvoicePayOnlineButton(props: {
  invoice: PortalInvoiceItem;
  payBusyId: string;
  label: string;
  compact?: boolean;
  className?: string;
  onPayOnline: (invoiceId: string) => void;
}) {
  const { invoice, payBusyId, label, className, onPayOnline } = props;
  const compact = props.compact ?? false;
  if (!invoice.online_payment_available) return null;
  return (
    <Button
      type="button"
      size="sm"
      className={cn(
        compact
          ? "h-7 gap-1.5 rounded-md px-2 text-xs pointer-coarse:h-auto pointer-coarse:min-h-10 pointer-coarse:py-1.5"
          : cn(
              tokens.control.primaryButton,
              "min-h-11 w-full justify-center sm:min-h-9 sm:w-auto pointer-coarse:min-h-11",
            ),
        className,
      )}
      disabled={Boolean(payBusyId)}
      data-testid="portal-invoice-pay-online"
      onClick={(event) => {
        event.stopPropagation();
        onPayOnline(invoice.id);
      }}
    >
      {payBusyId === invoice.id ? (
        <LoaderCircle className="size-3.5 animate-spin" />
      ) : (
        <CreditCard className="size-3.5" />
      )}
      {label}
      <MollieMark className="h-4 bg-white px-1 text-[10px] text-black dark:bg-black dark:text-white" />
    </Button>
  );
}

type PortalInvoiceRowProps = {
  invoice: PortalInvoiceItem;
  isSelected: boolean;
  isPayBusy: boolean;
  amountsVisible: boolean;
  creditLine: string;
  thirdPartyPaidByText: string | null;
  statusLabel: string;
  typeLabel: string;
  formattedTotal: string;
  openAmount: string;
  paymentProof: ReactNode;
  copy: PortalInvoicesCopy;
  onSelectInvoice: (invoiceId: string) => void;
  onPayOnline: (invoiceId: string) => void;
};

const PortalInvoiceTableRow = memo(function PortalInvoiceTableRow({
  invoice,
  isSelected,
  isPayBusy,
  creditLine,
  thirdPartyPaidByText,
  statusLabel,
  typeLabel,
  formattedTotal,
  openAmount,
  paymentProof,
  copy,
  onSelectInvoice,
  onPayOnline,
}: PortalInvoiceRowProps) {
  const openInvoice = () => onSelectInvoice(invoice.id);
  return (
    <tr
      tabIndex={0}
      onClick={openInvoice}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          openInvoice();
        }
      }}
      className={cn(
        "cursor-pointer bg-card outline-none transition-colors hover:bg-muted/25 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary/40",
        isSelected && "bg-primary/5",
      )}
    >
      <td className="px-4 py-3">
        <button
          type="button"
          className="font-semibold text-foreground hover:underline"
          onClick={openInvoice}
        >
          {invoice.invoice_number}
        </button>
        <div className="mt-0.5 text-xs text-muted-foreground">
          {invoice.order_number}
        </div>
        {thirdPartyPaidByText ? (
          <div
            className="mt-0.5 text-xs text-muted-foreground"
            data-testid="portal-invoice-third-party"
          >
            {thirdPartyPaidByText}
          </div>
        ) : null}
      </td>
      <td className="whitespace-nowrap px-4 py-3 text-muted-foreground">
        <PortalDateChip timestamp={invoice.issued_at} />
      </td>
      <td className="px-4 py-3">
        <StatusBadge status={portalInvoiceShownStatus(invoice)}>
          {statusLabel}
        </StatusBadge>
      </td>
      <td className="px-4 py-3">
        <StatusBadge tone={invoiceTypeBadgeTone(invoice.invoice_type)}>
          {typeLabel}
        </StatusBadge>
      </td>
      <td className="whitespace-nowrap px-4 py-3 text-right font-mono tabular-nums">
        {formattedTotal}
        {creditLine ? (
          <div className="mt-0.5 font-sans text-xs text-muted-foreground">
            {creditLine}
          </div>
        ) : null}
      </td>
      <td className="px-4 py-3 text-right">
        <div className="flex flex-col items-end gap-1.5">
          <span className="whitespace-nowrap font-mono font-semibold tabular-nums text-foreground">
            {openAmount}
          </span>
          <PortalInvoicePayOnlineButton
            invoice={invoice}
            payBusyId={isPayBusy ? invoice.id : ""}
            label={copy.payOnline}
            compact
            onPayOnline={onPayOnline}
          />
        </div>
      </td>
      <td className="px-4 py-3 text-xs text-muted-foreground">
        {paymentProof}
      </td>
    </tr>
  );
});

const PortalInvoiceCardItem = memo(function PortalInvoiceCardItem({
  invoice,
  isSelected,
  isPayBusy,
  creditLine,
  thirdPartyPaidByText,
  statusLabel,
  typeLabel,
  formattedTotal,
  openAmount,
  paymentProof,
  copy,
  onSelectInvoice,
  onPayOnline,
}: PortalInvoiceRowProps) {
  const openInvoice = () => onSelectInvoice(invoice.id);
  return (
    <article
      className={cn(
        "portal-list-item min-w-0 space-y-3 rounded-xl border border-border/60 bg-card p-3 shadow-none transition-colors hover:border-border hover:bg-muted/30 [overflow-wrap:anywhere] [content-visibility:auto] [contain-intrinsic-size:auto_180px]",
        isSelected &&
          "border-primary/60 bg-primary/5 ring-2 ring-primary/15",
      )}
    >
      <button
        type="button"
        onClick={openInvoice}
        className="block w-full cursor-pointer space-y-3 rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-primary/40"
      >
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0 flex-1">
            <div className={tokens.text.eyebrow}>{invoice.invoice_number}</div>
            <h2 className="mt-1 text-base font-semibold text-foreground">
              {invoice.order_number}
            </h2>
            <p className="mt-0.5 text-xs text-muted-foreground">
              {copy.issued} <PortalDateChip timestamp={invoice.issued_at} />
            </p>
            {thirdPartyPaidByText ? (
              <p className="mt-1 text-xs text-muted-foreground">
                {thirdPartyPaidByText}
              </p>
            ) : null}
            <div className="mt-2 flex flex-wrap gap-1.5">
              <StatusBadge status={portalInvoiceShownStatus(invoice)}>
                {statusLabel}
              </StatusBadge>
              <StatusBadge tone={invoiceTypeBadgeTone(invoice.invoice_type)}>
                {typeLabel}
              </StatusBadge>
            </div>
          </div>
          <ChevronRight
            aria-hidden="true"
            className="mt-0.5 size-4 shrink-0 text-muted-foreground/70"
          />
        </div>
        <div className="space-y-2">
          <div className="grid grid-cols-2 gap-2">
            <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
              <div className="text-[11px] text-muted-foreground">{copy.total}</div>
              <div className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                {formattedTotal}
              </div>
              {creditLine ? (
                <div className="mt-0.5 text-[11px] leading-tight text-muted-foreground">
                  {creditLine}
                </div>
              ) : null}
            </div>
            <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
              <div className="text-[11px] text-muted-foreground">{copy.open}</div>
              <div className="mt-0.5 font-mono text-sm font-semibold tabular-nums text-foreground">
                {openAmount}
              </div>
            </div>
          </div>
          <div
            className={cn(
              "flex flex-wrap items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-xs",
              tokens.surface.mutedCard,
            )}
          >
            <span className="text-muted-foreground">{copy.paymentProof}</span>
            <span className="font-medium text-foreground">
              {paymentProof}
            </span>
          </div>
        </div>
      </button>
      <PortalInvoicePayOnlineButton
        invoice={invoice}
        payBusyId={isPayBusy ? invoice.id : ""}
        label={copy.payOnline}
        onPayOnline={onPayOnline}
      />
    </article>
  );
});

export function PortalInvoiceListSection({
  invoices,
  selectedInvoiceId,
  payBusyId,
  copy,
  onSelectInvoice,
  onPayOnline,
}: {
  invoices: PortalInvoiceItem[];
  selectedInvoiceId: string;
  payBusyId: string;
  copy: PortalInvoicesCopy;
  onSelectInvoice: (invoiceId: string) => void;
  onPayOnline: (invoiceId: string) => void;
}) {
  const { portalLang, ptx } = usePortalLang();
  const { formatPortalCurrency, invoiceTypeLabel, portalStatusLabel } =
    usePortalLabels(portalLang);

  const thirdPartyPaidByText = (invoice: PortalInvoiceItem) => {
    const payer = portalThirdPartyPayerLabel(
      invoice.third_party_payer_name,
      invoice.status === "paid",
      portalLang,
    );
    return ptx({
      de: `${payer} – nicht in Ihrem offenen Saldo`,
      ru: `${payer} – не входит в ваш открытый баланс`,
      en: `${payer} – not included in your open balance`,
      es: `${payer} – no incluido en su saldo pendiente`,
    });
  };

  const representativeProofText = (payer: string | null | undefined) => {
    const name = payer?.trim();
    return ptx({
      de: `Nicht nötig – ${name || "die andere gesetzliche Vertretung"} zahlt`,
      ru: `Не нужно – оплачивает ${name || "другой законный представитель"}`,
      en: `Not required – paid by ${name || "the other legal representative"}`,
      es: `No necesario – paga ${name || "el otro representante legal"}`,
    });
  };

  const paymentProofText = (invoice: PortalInvoiceItem) =>
    invoice.last_payment_proof_at ? (
      <PortalDateChip title={copy.uploaded} timestamp={invoice.last_payment_proof_at} />
    ) : !isSettledInvoiceStatus(invoice) && portalInvoicePaidByRepresentative(invoice) ? (
      representativeProofText(invoice.third_party_payer_name)
    ) : !isSettledInvoiceStatus(invoice) && portalInvoiceIsThirdParty(invoice) ? (
      ptx({
        de: "Nicht nötig – der Zahler zahlt",
        ru: "Не нужно – оплачивает плательщик",
        en: "Not required – paid by the payer",
        es: "No necesario – paga el pagador",
      })
    ) : portalInvoiceNeedsNoPaymentProof(invoice) ? (
      "—"
    ) : (
      copy.notUploaded
    );

  const openAmountText = (invoice: PortalInvoiceItem) =>
    portalInvoicePaidByRepresentative(invoice)
      ? "—"
      : invoiceAmountsVisible(invoice)
        ? formatPortalCurrency(
            Number(invoice.amount_to_pay ?? invoice.balance_due ?? 0),
            invoice.currency,
          )
        : copy.hidden;

  return (
    <Section
      icon={ReceiptText}
      title={copy.myInvoices}
      accessory={<CountBadge>{invoices.length}</CountBadge>}
    >
      {invoices.length === 0 ? (
        <EmptyCell>
          <p className="text-base font-semibold text-foreground">{copy.noInvoicesReleasedYet}</p>
          <p className="mt-2 text-sm text-muted-foreground">{copy.billingSnapshotsHint}</p>
        </EmptyCell>
      ) : (
        <div className="@container">
          <div className="hidden overflow-x-auto rounded-xl border border-border/70 @[63rem]:block">
            <table className="w-full min-w-[980px] border-collapse text-left text-sm">
              <thead className="bg-muted/45 text-[11px] font-semibold text-muted-foreground">
                <tr>
                  <th className="px-4 py-3">{copy.invoiceOrderCol}</th>
                  <th className="px-4 py-3">{copy.issued}</th>
                  <th className="px-4 py-3">{copy.status}</th>
                  <th className="px-4 py-3">{copy.type}</th>
                  <th className="px-4 py-3 text-right">{copy.total}</th>
                  <th className="px-4 py-3 text-right">{copy.open}</th>
                  <th className="px-4 py-3">{copy.paymentProof}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/60">
                {invoices.map((invoice) => {
                  const amountsVisible = invoiceAmountsVisible(invoice);
                  const creditLine = amountsVisible
                    ? portalInvoiceCreditLine(invoice, portalLang, formatPortalCurrency)
                    : "";
                  const formattedTotal = amountsVisible
                    ? formatPortalCurrency(portalInvoiceNetTotal(invoice), invoice.currency)
                    : copy.hidden;
                  return (
                    <PortalInvoiceTableRow
                      key={`table:${invoice.id}`}
                      invoice={invoice}
                      isSelected={selectedInvoiceId === invoice.id}
                      isPayBusy={payBusyId === invoice.id}
                      amountsVisible={amountsVisible}
                      creditLine={creditLine}
                      thirdPartyPaidByText={
                        portalInvoiceIsThirdParty(invoice) ? thirdPartyPaidByText(invoice) : null
                      }
                      statusLabel={portalStatusLabel(portalInvoiceShownStatus(invoice))}
                      typeLabel={invoiceTypeLabel(invoice.invoice_type)}
                      formattedTotal={formattedTotal}
                      openAmount={openAmountText(invoice)}
                      paymentProof={paymentProofText(invoice)}
                      copy={copy}
                      onSelectInvoice={onSelectInvoice}
                      onPayOnline={onPayOnline}
                    />
                  );
                })}
              </tbody>
            </table>
          </div>

          <div className="grid gap-3 @[63rem]:hidden">
            {invoices.map((invoice) => {
              const amountsVisible = invoiceAmountsVisible(invoice);
              const creditLine = amountsVisible
                ? portalInvoiceCreditLine(invoice, portalLang, formatPortalCurrency)
                : "";
              const formattedTotal = amountsVisible
                ? formatPortalCurrency(portalInvoiceNetTotal(invoice), invoice.currency)
                : copy.hidden;

              return (
                <PortalInvoiceCardItem
                  key={invoice.id}
                  invoice={invoice}
                  isSelected={selectedInvoiceId === invoice.id}
                  isPayBusy={payBusyId === invoice.id}
                  amountsVisible={amountsVisible}
                  creditLine={creditLine}
                  thirdPartyPaidByText={
                    portalInvoiceIsThirdParty(invoice) ? thirdPartyPaidByText(invoice) : null
                  }
                  statusLabel={portalStatusLabel(portalInvoiceShownStatus(invoice))}
                  typeLabel={invoiceTypeLabel(invoice.invoice_type)}
                  formattedTotal={formattedTotal}
                  openAmount={openAmountText(invoice)}
                  paymentProof={paymentProofText(invoice)}
                  copy={copy}
                  onSelectInvoice={onSelectInvoice}
                  onPayOnline={onPayOnline}
                />
              );
            })}
          </div>
        </div>
      )}
    </Section>
  );
}
