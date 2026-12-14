import { ChevronDown, Wallet } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Banner,
  CountBadge,
  inputClass,
  StatusBadge,
  tokens,
} from "@/components/ui-shell";
import { usePortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  portalStatementOpenAmount,
  portalStatementSettled,
  portalStatementSplit,
  portalThirdPartyPayerLabel,
  usePortalLabels,
  type PortalAccountStatement,
} from "@/pages/patients/model/portal-shared";

import {
  portalAccountStateLabel,
  type PortalInvoicesCopy,
} from "../../model/portal-invoices-model";
import {
  PortalDateChip,
  PortalInfoRow as InfoRow,
  PortalListItem as ListItem,
  PortalSection as Section,
} from "../portal-page-layout";

export function PortalInvoiceAccountStatementSection({
  accountStatement,
  statementSplit,
  copy,
  onSelectCurrency,
}: {
  accountStatement: PortalAccountStatement;
  statementSplit: ReturnType<typeof portalStatementSplit>;
  copy: PortalInvoicesCopy;
  onSelectCurrency: (currency: string) => void;
}) {
  const { portalLang, ptx } = usePortalLang();
  const { formatPortalCurrency } = usePortalLabels(portalLang);

  const overpaymentText = (amount: number) => {
    const formatted = formatPortalCurrency(amount, accountStatement.currency);
    return ptx({
      de: `Überzahlung ${formatted} als Guthaben`,
      ru: `Переплата ${formatted} – на балансе`,
      en: `Overpayment ${formatted} kept as credit`,
      es: `Sobrepago de ${formatted} guardado como saldo a favor`,
    });
  };

  const summaryEntries = [
    {
      label: ptx({
        de: "Rechnungen gesamt",
        ru: "Всего по счетам",
        en: "Total invoiced",
        es: "Total facturado",
      }),
      value: accountStatement.summary.invoiced_gross,
      hideWhenZero: false,
    },
    {
      label: ptx({ de: "Bezahlt", ru: "Оплачено", en: "Paid", es: "Pagado" }),
      value: accountStatement.summary.cash_paid,
      hideWhenZero: false,
    },
    {
      label: ptx({
        de: "Vorauszahlung verrechnet",
        ru: "Зачтено предоплат",
        en: "Advance applied",
        es: "Anticipo aplicado",
      }),
      value: accountStatement.summary.prepayment_applied,
      hideWhenZero: true,
    },
    {
      label: ptx({
        de: "Offen laut Rechnungen",
        ru: "Открыто по счетам",
        en: "Open on invoices",
        es: "Pendiente en facturas",
      }),
      value: accountStatement.summary.invoice_due,
      hideWhenZero: false,
    },
    {
      label: ptx({
        de: "Vorauszahlung verfügbar (noch nicht verrechnet)",
        ru: "Доступно предоплаты (ещё не зачтено)",
        en: "Available advance (not yet applied)",
        es: "Anticipo disponible (aún no aplicado)",
      }),
      value: accountStatement.summary.available_prepayment,
      hideWhenZero: true,
    },
    {
      label: ptx({
        de: "Guthaben verfügbar (noch nicht verrechnet)",
        ru: "Переплата на балансе (ещё не зачтена)",
        en: "Available credit (not yet applied)",
        es: "Saldo a favor disponible (aún no aplicado)",
      }),
      value: accountStatement.summary.credit_balance ?? "0",
      hideWhenZero: true,
    },
  ].filter((entry) => !entry.hideWhenZero || (entry.value != null && Number(entry.value) > 0.004));

  const formatEntry = (value: string | number | null | undefined) =>
    value == null || accountStatement.redaction.hidden_invoice_amount_count > 0 ? (
      copy.partlyHidden
    ) : (
      <span className="money">{formatPortalCurrency(value, accountStatement.currency)}</span>
    );

  const balanceAdjustments = accountStatement.movements.filter(
    (movement) =>
      movement.kind === "balance_adjustment" || movement.kind === "balance_adjustment_reversal",
  );

  const statementKindLabel = (kind: string) => {
    if (kind === "credit_note") {
      return ptx({
        de: "Gutschrift",
        ru: "Кредит-нота",
        en: "Credit note",
        es: "Nota de abono",
      });
    }
    if (kind === "credit_note_reversal") {
      return ptx({
        de: "Gutschrift storniert",
        ru: "Отмена кредит-ноты",
        en: "Credit note reversed",
        es: "Nota de abono anulada",
      });
    }
    if (kind === "prepayment") {
      return ptx({
        de: "Vorauszahlung",
        ru: "Предоплата",
        en: "Advance payment",
        es: "Anticipo",
      });
    }
    return ptx({ de: "Rechnung", ru: "Счёт", en: "Invoice", es: "Factura" });
  };

  return (
    <Section
      icon={Wallet}
      title={ptx({
        de: "Meine Zahlungen und offenen Beträge",
        ru: "Мои оплаты и суммы к доплате",
        en: "My payments and open amounts",
        es: "Mis pagos e importes pendientes",
      })}
      accessory={
        <div className="flex items-center gap-2">
          {accountStatement.available_currencies.length > 1 ? (
            <NativeComboboxSelect
              aria-label={ptx({ de: "Währung", ru: "Валюта", en: "Currency", es: "Moneda" })}
              className={cn(
                inputClass,
                "h-11 w-[88px] py-1 text-base md:h-8 md:text-xs pointer-coarse:h-11 pointer-coarse:text-base",
              )}
              value={accountStatement.currency}
              onChange={(event) => onSelectCurrency(event.target.value)}
            >
              {accountStatement.available_currencies.map((currency) => (
                <option key={currency} value={currency}>
                  {currency}
                </option>
              ))}
            </NativeComboboxSelect>
          ) : null}
          <CountBadge>{statementSplit.own.length}</CountBadge>
        </div>
      }
    >
      {accountStatement.summary.closing_balance == null &&
      accountStatement.summary.reconciliation_required ? (
        <div className="mb-3">
          <Banner tone="warning">
            {ptx({
              de: "Abstimmung erforderlich",
              ru: "Требуется сверка",
              en: "Reconciliation required",
              es: "Se requiere conciliación",
            })}
          </Banner>
        </div>
      ) : null}

      <dl className="divide-y divide-border/50 rounded-xl border border-border/60 bg-muted/20 px-3 sm:hidden">
        {summaryEntries.map(({ label, value }) => (
          <div key={label} className="flex items-baseline justify-between gap-3 py-2 text-xs">
            <dt className="min-w-0 text-muted-foreground">{label}</dt>
            <dd className="shrink-0 font-mono font-semibold tabular-nums text-foreground">
              {formatEntry(value)}
            </dd>
          </div>
        ))}
      </dl>
      <div className="hidden gap-3 sm:grid sm:grid-cols-2 xl:grid-cols-3">
        {summaryEntries.map(({ label, value }) => (
          <InfoRow
            key={label}
            className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)}
            label={label}
            value={formatEntry(value)}
          />
        ))}
      </div>

      {!accountStatement.amounts_complete ? (
        <div className="mt-4">
          <Banner tone="warning">
            {ptx({
              de: "Die Summe ist nicht vollständig: ausgeblendete Rechnungsbeträge und interne Anbieterbelege werden hier nicht offengelegt. Verbindlich sind die für Sie freigegebenen Rechnungen.",
              ru: "Итог может быть неполным: скрытые суммы счетов и внутренние документы поставщиков здесь не раскрываются. Обязательными являются доступные вам счета.",
              en: "This total may be incomplete: hidden invoice amounts and internal provider documents are not disclosed here. Only the invoices released to you are binding.",
              es: "El total puede estar incompleto: los importes ocultos y los documentos internos de proveedores no se muestran aquí. Solo son vinculantes las facturas publicadas para usted.",
            })}
          </Banner>
        </div>
      ) : null}

      {balanceAdjustments.length > 0 ? (
        <div className="mt-4 space-y-2">
          <div className={tokens.text.eyebrow}>
            {ptx({
              de: "Weitere Kontokorrekturen",
              ru: "Дополнительные корректировки",
              en: "Additional account adjustments",
              es: "Ajustes adicionales de cuenta",
            })}
          </div>
          {balanceAdjustments.map((movement) => (
            <ListItem key={movement.id} className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <div className="text-sm font-semibold text-foreground">
                  {movement.kind === "balance_adjustment_reversal"
                    ? ptx({
                        de: "Korrektur storniert",
                        ru: "Сторно корректировки",
                        en: "Adjustment reversed",
                        es: "Ajuste anulado",
                      })
                    : ptx({
                        de: "Kontokorrektur",
                        ru: "Корректировка счёта",
                        en: "Account adjustment",
                        es: "Ajuste de cuenta",
                      })}
                </div>
                <div className="mt-1 text-xs text-muted-foreground">
                  <PortalDateChip timestamp={movement.entry_date} /> · {movement.description}
                </div>
              </div>
              <div className="font-mono text-sm font-semibold tabular-nums text-foreground">
                {movement.direction === "debit" ? "+" : "−"}
                {formatPortalCurrency(
                  movement.direction === "debit" ? movement.debit : movement.credit,
                  movement.currency,
                )}
              </div>
            </ListItem>
          ))}
        </div>
      ) : null}

      {statementSplit.own.length > 0 || statementSplit.thirdParty.length > 0 ? (
        <details className="group mt-3 rounded-xl border border-border/70 bg-card">
          <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2 px-3 py-2.5 text-sm font-medium text-foreground select-none hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
            <span className="flex items-center gap-2">
              <ChevronDown
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
              />
              {ptx({
                de: "Einzelposten der Kontoübersicht",
                ru: "Детализация по счёту",
                en: "Account statement breakdown",
                es: "Desglose del estado de cuenta",
              })}
            </span>
            <CountBadge>
              {statementSplit.own.length +
                statementSplit.thirdParty.reduce((sum, group) => sum + group.items.length, 0)}
            </CountBadge>
          </summary>
          <div className="@container border-t border-border/60 p-3">
            <div className="hidden overflow-x-auto rounded-xl border border-border/70 @[56rem]:block">
              <table className="w-full min-w-[860px] border-collapse text-left text-sm">
                <thead className="bg-muted/45 text-[11px] font-semibold text-muted-foreground">
                  <tr>
                    <th className="px-4 py-3">
                      {ptx({ de: "Dokument", ru: "Документ", en: "Document", es: "Documento" })}
                    </th>
                    <th className="px-4 py-3">
                      {ptx({ de: "Datum", ru: "Дата", en: "Date", es: "Fecha" })}
                    </th>
                    <th className="px-4 py-3">{copy.status}</th>
                    <th className="px-4 py-3 text-right">{copy.total}</th>
                    <th className="px-4 py-3 text-right">
                      {ptx({
                        de: "Bezahlt / verrechnet",
                        ru: "Оплачено / зачтено",
                        en: "Paid / applied",
                        es: "Pagado / aplicado",
                      })}
                    </th>
                    <th className="px-4 py-3 text-right">
                      {ptx({
                        de: "Offen / verfügbar",
                        ru: "Открыто / доступно",
                        en: "Open / available",
                        es: "Pendiente / disponible",
                      })}
                    </th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border/60">
                  {statementSplit.own.map((item) => {
                    const isCreditAdjustment =
                      item.kind === "credit_note" || item.kind === "credit_note_reversal";
                    const kindLabel = statementKindLabel(item.kind);
                    const openAmount = portalStatementOpenAmount(item);
                    const settled = portalStatementSettled(item);
                    return (
                      <tr
                        key={`table:${item.kind}:${item.id}`}
                        className="bg-card transition-colors hover:bg-muted/25"
                      >
                        <td className="px-4 py-3">
                          <div className="font-semibold text-foreground">
                            {item.document_number || kindLabel}
                          </div>
                          <div className="mt-0.5 max-w-[260px] truncate text-xs text-muted-foreground">
                            {item.order_number ?? item.description}
                          </div>
                        </td>
                        <td className="whitespace-nowrap px-4 py-3 text-muted-foreground">
                          <PortalDateChip timestamp={item.entry_date} />
                        </td>
                        <td className="px-4 py-3">
                          <StatusBadge
                            tone={
                              item.payment_state === "paid"
                                ? "success"
                                : item.payment_state === "partially_paid"
                                  ? "warning"
                                  : "neutral"
                            }
                          >
                            {portalAccountStateLabel(item.payment_state, portalLang)}
                          </StatusBadge>
                        </td>
                        <td className="whitespace-nowrap px-4 py-3 text-right font-mono tabular-nums">
                          {item.amounts_visible && item.amount_gross != null
                            ? formatPortalCurrency(item.amount_gross, accountStatement.currency)
                            : copy.hidden}
                        </td>
                        <td className="whitespace-nowrap px-4 py-3 text-right font-mono tabular-nums">
                          {isCreditAdjustment
                            ? "—"
                            : item.amounts_visible
                              ? formatPortalCurrency(settled.settled, accountStatement.currency)
                              : copy.hidden}
                          {!isCreditAdjustment && item.amounts_visible && settled.overpayment > 0 ? (
                            <div
                              className="mt-0.5 whitespace-normal font-sans text-[11px] font-normal leading-4 text-muted-foreground"
                              data-testid="portal-statement-overpayment"
                            >
                              {overpaymentText(settled.overpayment)}
                            </div>
                          ) : null}
                        </td>
                        <td className="whitespace-nowrap px-4 py-3 text-right font-mono font-semibold tabular-nums text-foreground">
                          {isCreditAdjustment
                            ? "—"
                            : item.amounts_visible
                              ? formatPortalCurrency(openAmount.amount, accountStatement.currency)
                              : copy.hidden}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>

            <div className="space-y-2 @[56rem]:hidden">
              {statementSplit.own.map((item) => {
                const isCreditAdjustment =
                  item.kind === "credit_note" || item.kind === "credit_note_reversal";
                const openAmount = portalStatementOpenAmount(item);
                const settled = portalStatementSettled(item);
                return (
                  <ListItem key={`${item.kind}:${item.id}`} className="space-y-2.5">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0 flex-1">
                        <div className={tokens.text.eyebrow}>
                          {statementKindLabel(item.kind)}
                          {item.document_number ? ` · ${item.document_number}` : ""}
                        </div>
                        <div className="mt-1 text-sm font-semibold text-foreground">
                          {item.order_number ?? item.description}
                        </div>
                        <div className="mt-1 text-xs text-muted-foreground">
                          <PortalDateChip timestamp={item.entry_date} />
                        </div>
                      </div>
                      <StatusBadge
                        tone={
                          item.payment_state === "paid"
                            ? "success"
                            : item.payment_state === "partially_paid"
                              ? "warning"
                              : "neutral"
                        }
                      >
                        {portalAccountStateLabel(item.payment_state, portalLang)}
                      </StatusBadge>
                    </div>
                    <div
                      className={cn(
                        "grid gap-2",
                        !isCreditAdjustment ? "grid-cols-2 sm:grid-cols-3" : "grid-cols-1",
                      )}
                    >
                      <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
                        <div className="text-[11px] text-muted-foreground">{copy.total}</div>
                        <div className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                          {item.amounts_visible && item.amount_gross != null
                            ? formatPortalCurrency(item.amount_gross, accountStatement.currency)
                            : copy.hidden}
                        </div>
                      </div>
                      {!isCreditAdjustment ? (
                        <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
                          <div className="text-[11px] text-muted-foreground">
                            {ptx({
                              de: "Bezahlt / verrechnet",
                              ru: "Оплачено / зачтено",
                              en: "Paid / applied",
                              es: "Pagado / aplicado",
                            })}
                          </div>
                          <div className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                            {item.amounts_visible
                              ? formatPortalCurrency(settled.settled, accountStatement.currency)
                              : copy.hidden}
                          </div>
                        </div>
                      ) : null}
                      {!isCreditAdjustment ? (
                        <div
                          className={cn(
                            "col-span-2 flex items-baseline justify-between gap-2 rounded-lg px-2.5 py-2 sm:col-span-1 sm:block",
                            tokens.surface.mutedCard,
                          )}
                        >
                          <div className="text-[11px] text-muted-foreground">
                            {openAmount.kind === "available"
                              ? ptx({
                                  de: "Noch verfügbar",
                                  ru: "Ещё доступно",
                                  en: "Still available",
                                  es: "Aún disponible",
                                })
                              : copy.open}
                          </div>
                          <div className="font-mono text-sm font-semibold tabular-nums text-foreground sm:mt-0.5">
                            {item.amounts_visible
                              ? formatPortalCurrency(openAmount.amount, accountStatement.currency)
                              : copy.hidden}
                          </div>
                        </div>
                      ) : null}
                    </div>
                    {!isCreditAdjustment && item.amounts_visible && settled.overpayment > 0 ? (
                      <div className="text-xs text-muted-foreground">
                        {overpaymentText(settled.overpayment)}
                      </div>
                    ) : null}
                  </ListItem>
                );
              })}
            </div>

            {[false, true].map((representative) => {
              const payerGroups = statementSplit.thirdParty.filter(
                (group) => group.representative === representative,
              );
              if (payerGroups.length === 0) return null;
              return (
                <div
                  key={representative ? "representative" : "third-party"}
                  className="mt-4 space-y-2"
                  data-testid={
                    representative
                      ? "portal-statement-representative"
                      : "portal-statement-third-party"
                  }
                >
                  <div className={tokens.text.eyebrow}>
                    {representative
                      ? ptx({
                          de: "Rechnungen, die die andere gesetzliche Vertretung zahlt (nicht in Ihrem Saldo)",
                          ru: "Счета, которые оплачивает другой законный представитель (не входят в ваш баланс)",
                          en: "Invoices paid by the other legal representative (not in your balance)",
                          es: "Facturas pagadas por el otro representante legal (no incluidas en su saldo)",
                        })
                      : ptx({
                          de: "Rechnungen, die Dritte zahlen (nicht in Ihrem Saldo)",
                          ru: "Счета, которые оплачивает третье лицо (не входят в ваш баланс)",
                          en: "Invoices paid by third parties (not in your balance)",
                          es: "Facturas pagadas por terceros (no incluidas en su saldo)",
                        })}
                  </div>
                  {payerGroups.map((group) => (
                    <ListItem
                      key={`third-party:${representative ? "representative" : "payer"}:${group.payer}`}
                      className="space-y-2"
                    >
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="text-sm font-semibold text-foreground">
                          {portalThirdPartyPayerLabel(group.payer, group.due <= 0.004, portalLang)}
                        </div>
                        {representative ? null : (
                          <div className="text-right text-xs text-muted-foreground">
                            {ptx({
                              de: "Offen beim Zahler",
                              ru: "Открыто у плательщика",
                              en: "Open with payer",
                              es: "Pendiente con el pagador",
                            })}{" "}
                            <span className="font-mono font-semibold tabular-nums text-foreground">
                              {formatPortalCurrency(group.due, accountStatement.currency)}
                            </span>
                          </div>
                        )}
                      </div>
                      <div className="space-y-1">
                        {group.items.map((item) => {
                          const isCreditAdjustment =
                            item.kind === "credit_note" || item.kind === "credit_note_reversal";
                          return (
                            <div
                              key={`third-party:${item.kind}:${item.id}`}
                              className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground"
                            >
                              <span>
                                {item.document_number || item.description}
                                {item.order_number ? ` · ${item.order_number}` : ""}
                                {" · "}
                                <PortalDateChip timestamp={item.entry_date} />
                              </span>
                              <span className="font-mono tabular-nums">
                                {item.amounts_visible && item.amount_gross != null
                                  ? formatPortalCurrency(
                                      item.amount_gross,
                                      accountStatement.currency,
                                    )
                                  : copy.hidden}
                                {!isCreditAdjustment && item.amounts_visible && !representative
                                  ? ` · ${ptx({ de: "offen", ru: "открыто", en: "open", es: "pendiente" })} ${formatPortalCurrency(portalStatementOpenAmount(item).amount, accountStatement.currency)}`
                                  : ""}
                              </span>
                            </div>
                          );
                        })}
                      </div>
                    </ListItem>
                  ))}
                </div>
              );
            })}
          </div>
        </details>
      ) : null}
    </Section>
  );
}
