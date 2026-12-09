import { Activity, ClipboardList, Info, LoaderCircle, Wallet } from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";

import { Banner } from "@/components/ui-shell";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";

import { counterpartyIncomeNet } from "../model/order-counterparty-income";
import { billedOutsideOrderTotalGross, orderNotYetBilledGross } from "../model/order-prepayment";
import type { OrderDetail, OrderEconomics } from "../model/types";
import { OrderConciergeSales } from "./order-concierge-sales";
import { OrderCounterpartyIncome } from "./order-counterparty-income";
import { OrderEconomicsTable } from "./order-economics-table";

function MetricTile({
  label,
  value,
  emphasis = false,
}: {
  label: string;
  value: string;
  emphasis?: boolean;
}) {
  return (
    <div className="min-w-0 rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
      <dt className="truncate text-[11px] font-medium text-muted-foreground">{label}</dt>
      <dd
        className={
          emphasis
            ? "mt-0.5 font-mono text-sm font-semibold tabular-nums text-foreground"
            : "mt-0.5 font-mono text-xs font-semibold tabular-nums text-foreground"
        }
      >
        {value}
      </dd>
    </div>
  );
}

export function OrderFullEconomicsCard({
  orderDetail,
  orderEconomics,
  orderEconomicsLoading,
  orderEconomicsError,
  lang,
  locale,
  loadingLabel,
  openInvoicesLabel,
  advanceAvailableLabel,
  patientCreditLabel,
  formatMoney,
  formatOptionalMoney,
  formatNumber,
}: {
  orderDetail: OrderDetail;
  orderEconomics: OrderEconomics | null;
  orderEconomicsLoading: boolean;
  orderEconomicsError: string | null;
  lang: Lang;
  locale: string;
  loadingLabel: string;
  openInvoicesLabel: string;
  advanceAvailableLabel: string;
  patientCreditLabel: string;
  formatMoney: (value: unknown, currency?: string) => string;
  formatOptionalMoney: (value: unknown, currency?: string) => string;
  formatNumber: (value: unknown, locale: string) => string;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  return (
    <section
      data-testid="order-full-economics"
      className="rounded-xl border border-border/70 bg-card p-4"
    >
      <h3 className="text-sm font-semibold text-foreground">
        <SectionHeading icon={Wallet}>
          {tx("Экономика и маржа заказа", "Wirtschaftlichkeit & Marge")}
        </SectionHeading>
      </h3>

      <div className="mt-3">
        {orderEconomicsLoading && !orderEconomics ? (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <LoaderCircle className="size-4 animate-spin" />
            {loadingLabel}
          </div>
        ) : orderEconomicsError ? (
          <Banner tone="error" withIcon>
            {orderEconomicsError}
          </Banner>
        ) : orderEconomics ? (
          <div className="space-y-4">
            <dl className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
              <MetricTile
                label={tx("Сумма заказа", "Auftragssumme")}
                value={formatMoney(
                  orderDetail.total_estimated ?? orderEconomics.planned.revenue_gross,
                  orderEconomics.currency,
                )}
                emphasis
              />
              <MetricTile
                label={tx("Выставлено пациенту", "Dem Patienten berechnet")}
                value={formatMoney(
                  orderEconomics.actual.billed_to_patient_gross ??
                    orderEconomics.actual.recognized_revenue_gross,
                  orderEconomics.currency,
                )}
              />
              <MetricTile
                label={tx("Получено от пациента", "Vom Patienten erhalten")}
                value={formatMoney(
                  orderEconomics.actual.patient_cash_collected_gross,
                  orderEconomics.currency,
                )}
              />
              <MetricTile
                label={tx("Осталось получить", "Noch vom Patienten zu erhalten")}
                value={formatMoney(
                  orderEconomics.actual.patient_open_gross ??
                    orderEconomics.actual.invoice_outstanding_gross,
                  orderEconomics.currency,
                )}
              />
            </dl>

            {(() => {
              // Billed basket items beside planned services are not in the
              // order total (QA 2026-12-08, T1-27).
              const notYetBilled = orderNotYetBilledGross(
                orderDetail.total_estimated,
                orderEconomics.actual.billed_to_patient_gross,
                orderEconomics.actual.final_invoice_issued,
                billedOutsideOrderTotalGross(orderEconomics.services),
              );
              return notYetBilled > 0 ? (
                <StatusChip tone="warning" className="w-fit whitespace-normal" data-testid="order-not-yet-billed">
                  <Info aria-hidden="true" className="size-3.5 shrink-0" />
                  <span>
                    {de ? "Noch nicht in Rechnung gestellt:" : "Ещё не выставлено счётом:"}{" "}
                    <span className="money">{formatMoney(notYetBilled, orderEconomics.currency)}</span>
                  </span>
                </StatusChip>
              ) : null;
            })()}

            <OrderConciergeSales
              economics={orderEconomics}
              lang={lang}
              formatMoney={formatOptionalMoney}
            />

            {orderEconomics.warnings.length > 0 ? (
              <Banner tone="warning" withIcon>
                <div className="space-y-1">
                  {orderEconomics.warnings.map((warning) => (
                    <div key={warning}>
                      {warning === "external_invoice_currency_mismatch"
                        ? tx(
                            "Хотя бы один счёт партнёра имеет другую валюту. Поэтому маржа не рассчитывается.",
                            "Mindestens eine Partnerrechnung hat eine andere Währung. Die Marge wird deshalb nicht berechnet.",
                          )
                        : warning === "order_service_currency_mismatch"
                          ? tx(
                              "Хотя бы одна услуга имеет другую валюту, чем заказ. Плановые суммы и маржа не рассчитываются.",
                              "Mindestens eine Leistung hat eine andere Währung als der Auftrag. Planwerte und Marge werden nicht berechnet.",
                            )
                          : warning === "order_service_amount_mismatch"
                            ? tx(
                                "Хотя бы одна услуга содержит неподдерживаемую сумму. Плановые значения и маржа не рассчитываются.",
                                "Mindestens eine Leistung enthält einen nicht unterstützten Betrag. Planwerte und Marge werden nicht berechnet.",
                              )
                            : warning === "external_invoice_amount_mismatch"
                              ? tx(
                                  "Хотя бы в одном счёте партнёра сумма без налога, налог и сумма с налогом не совпадают.",
                                  "Bei mindestens einer Partnerrechnung stimmen Nettobetrag, Mehrwertsteuer und Bruttobetrag nicht überein.",
                                )
                              : warning === "unassigned_external_costs"
                                ? <>{tx("Затраты на партнёров без привязки к услуге: ", "Partnerkosten ohne Leistungszuordnung: ")}<span className="money">{formatOptionalMoney(orderEconomics.unassigned_external_cost_gross, orderEconomics.currency)}</span>. {tx("Привяжите счёт партнёра к позиции заказа во вкладке «Счета клиник и партнёров».", "Ordnen Sie die Partnerrechnung unter «Klinik- & Partnerrechnungen» einer Auftragsleistung zu.")}</>
                                : warning === "unbilled_patient_receivable"
                                  ? tx(
                                      "Часть затрат, подлежащих возмещению пациентом, ещё не связана со счётом пациента.",
                                      "Ein Teil der vom Patienten zu erstattenden Partnerkosten ist noch keiner Patientenrechnung zugeordnet.",
                                    )
                                  : warning === "counterparty_invoice_currency_mismatch"
                                    ? tx(
                                        "Хотя бы один счёт контрагенту по этому заказу выставлен в другой валюте. В марже он не учитывается.",
                                        "Mindestens eine Rechnung an einen Geschäftspartner zu diesem Auftrag lautet auf eine andere Währung. Sie zählt nicht zur Marge.",
                                      )
                                  : tx(
                                      "Часть выставленного дохода не относится ни к услуге заказа, ни к услуге Concierge, ни к перевыставленному чеку — обычно это свободная строка счёта.",
                                      "Ein Teil des abgerechneten Erlöses gehört weder zu einer Auftragsleistung noch zu einer Concierge-Leistung oder einem weiterberechneten Beleg.",
                                    )}
                    </div>
                  ))}
                </div>
              </Banner>
            ) : null}

            <div className="grid min-w-0 gap-4 lg:grid-cols-2">
              <div className="min-w-0">
                <h4 className="text-xs font-semibold text-foreground">
                  <SectionHeading icon={ClipboardList}>{tx("План", "Plan")}</SectionHeading>
                </h4>
                <dl className="mt-2 grid gap-2 sm:grid-cols-2">
                  <MetricTile
                    label={tx("Доход без налога", "Erlös ohne MwSt.")}
                    value={formatMoney(
                      orderEconomics.planned.revenue_net,
                      orderEconomics.currency,
                    )}
                  />
                  <MetricTile
                    label={tx("Доход с налогом", "Erlös mit MwSt.")}
                    value={formatMoney(
                      orderEconomics.planned.revenue_gross,
                      orderEconomics.currency,
                    )}
                  />
                  {orderEconomics.margin_visible ? (
                    <>
                      <MetricTile
                        label={tx("Затраты на партнёров", "Partnerkosten ohne MwSt.")}
                        value={formatOptionalMoney(
                          orderEconomics.planned.partner_cost_net,
                          orderEconomics.currency,
                        )}
                      />
                      <MetricTile
                        label={tx("Плановая маржа", "Marge ohne MwSt.")}
                        value={formatOptionalMoney(
                          orderEconomics.planned.margin_net,
                          orderEconomics.currency,
                        )}
                      />
                    </>
                  ) : null}
                  {Number(orderEconomics.planned.passthrough_revenue_net ?? 0) > 0 ? (
                    <MetricTile
                      label={tx(
                        "В т. ч. транзитные позиции (вне маржи)",
                        "Davon Durchlaufposten (ohne Marge)",
                      )}
                      value={formatMoney(
                        orderEconomics.planned.passthrough_revenue_net,
                        orderEconomics.currency,
                      )}
                    />
                  ) : null}
                </dl>
              </div>

              <div className="min-w-0">
                <h4 className="text-xs font-semibold text-foreground">
                  <SectionHeading icon={Activity}>
                    {tx("Фактическое состояние", "Aktueller Stand")}
                  </SectionHeading>
                </h4>
                <dl className="mt-2 grid gap-2 sm:grid-cols-2">
                  <MetricTile
                    label={tx("Выставленный доход", "Berechneter Erlös ohne MwSt.")}
                    value={formatMoney(
                      orderEconomics.actual.recognized_revenue_net,
                      orderEconomics.currency,
                    )}
                  />
                  <MetricTile
                    label={openInvoicesLabel}
                    value={formatMoney(
                      orderEconomics.actual.invoice_outstanding_gross,
                      orderEconomics.currency,
                    )}
                  />
                  <MetricTile
                    label={advanceAvailableLabel}
                    value={formatMoney(
                      orderEconomics.actual.advance_available_gross ?? 0,
                      orderEconomics.currency,
                    )}
                  />
                  <MetricTile
                    label={patientCreditLabel}
                    value={formatMoney(
                      orderEconomics.actual.patient_credit_gross ?? 0,
                      orderEconomics.currency,
                    )}
                  />
                  <MetricTile
                    label={tx("Пациент оплатил партнёру", "Direkt an Partner bezahlt")}
                    value={formatMoney(
                      orderEconomics.actual.paid_directly_by_patient_gross,
                      orderEconomics.currency,
                    )}
                  />
                  {orderEconomics.margin_visible ? (
                    <>
                      <MetricTile
                        label={tx("Фактические затраты", "Tatsächliche Partnerkosten")}
                        value={formatOptionalMoney(
                          orderEconomics.actual.partner_cost_net,
                          orderEconomics.currency,
                        )}
                      />
                      <MetricTile
                        label={tx("Оплачено партнёрам", "An Partner bezahlt")}
                        value={formatOptionalMoney(
                          orderEconomics.actual.paid_to_partner_gross,
                          orderEconomics.currency,
                        )}
                      />
                      <MetricTile
                        label={tx("Осталось выплатить партнёрам", "Noch an Partner zu zahlen")}
                        value={formatOptionalMoney(
                          orderEconomics.actual.unpaid_to_partner_gross,
                          orderEconomics.currency,
                        )}
                      />
                      <MetricTile
                        label={tx("Фактическая маржа", "Tatsächliche Marge")}
                        value={
                          !Number(orderEconomics.actual.partner_cost_net ?? 0) &&
                          !Number(orderEconomics.actual.paid_to_partner_gross ?? 0) &&
                          !counterpartyIncomeNet(orderEconomics.counterparty_income)
                            ? "—"
                            : orderEconomics.economics_valid
                              ? `${formatMoney(orderEconomics.actual.margin_net, orderEconomics.currency)} (${formatNumber(orderEconomics.actual.margin_percent, locale)}%)`
                              : tx("Нельзя рассчитать", "Nicht berechenbar")
                        }
                      />
                    </>
                  ) : null}
                </dl>
              </div>
            </div>

            <OrderCounterpartyIncome
              economics={orderEconomics}
              lang={lang}
              formatMoney={formatOptionalMoney}
            />

            <OrderEconomicsTable
              economics={orderEconomics}
              lang={lang}
              formatMoney={formatOptionalMoney}
            />
          </div>
        ) : null}
      </div>
    </section>
  );
}
