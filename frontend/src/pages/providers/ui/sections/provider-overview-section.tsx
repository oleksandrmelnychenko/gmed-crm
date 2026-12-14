import { ArrowUpRight, LoaderCircle, ReceiptText } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { CompanyProviderFinancialSummary } from "@/pages/company-finance/types";

import { providerDetailPanelClassName } from "../../appearance/providers-page-appearance";
import type { ProviderDetail } from "../../model/types";
import { providerCategoryIcon } from "../provider-category-icon";

export function ProviderOverviewSection({
  detail,
  financialSummary,
  financialSummaryBusy,
  financialSummaryError,
  onOpenFinancialStatement,
  onOpenPatients,
  onOpenAppointments,
}: {
  detail: ProviderDetail;
  financialSummary: CompanyProviderFinancialSummary | null;
  financialSummaryBusy: boolean;
  financialSummaryError: string;
  onOpenFinancialStatement?: () => void;
  onOpenPatients: () => void;
  onOpenAppointments: () => void;
}) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const financialText =
    lang === "de"
      ? {
          title: "Finanzübersicht mit Partner / Leistungserbringer",
          payable: "Noch an Partner / Leistungserbringer zu zahlen",
          paid: "Bereits vom Unternehmen bezahlt",
          expected: "Erwartete, noch nicht freigegebene Kosten",
          invoices: "Rechnungen des Partners / Leistungserbringers",
          open: "Zahlungen und offene Beträge anzeigen",
          loading: "Finanzübersicht wird berechnet…",
          unavailable: "Finanzdaten sind derzeit nicht verfügbar",
        }
      : {
          title: "Взаиморасчёты с партнёром / исполнителем",
          payable: "Осталось выплатить партнёру / исполнителю",
          paid: "Уже оплачено компанией",
          expected: "Ожидаемые расходы, ещё не подтверждённые",
          invoices: "Счета партнёра / исполнителя",
          open: "Показать выплаты и открытые суммы",
          loading: "Финансовые данные рассчитываются…",
          unavailable: "Финансовые данные сейчас недоступны",
        };

  const overviewRows = [
    {
      label:
        detail.provider_type === "non_medical"
          ? l("providers_contacts")
          : t.providers_doctors,
      value: detail.doctors.length,
    },
    {
      label: t.providers_services,
      value: detail.services.length,
    },
    {
      label: t.uiText.providers_staff ?? "providers_staff",
      value: detail.staff.length,
    },
    {
      label: t.uiText.providers_children ?? "providers_children",
      value: detail.children.length,
    },
    {
      label: t.providers_linked_patients,
      value: detail.linked_patients.length,
    },
    {
      label: l("providers_activity_items"),
      value: detail.interactions.length,
    },
  ];

  return (
    <section className={cn(providerDetailPanelClassName, "space-y-3 bg-card")}>
      <h3 className="text-[13px] font-semibold tracking-tight text-foreground">
        <SectionHeading icon={providerCategoryIcon(detail.provider_type, detail.taxonomy_node?.code)}>
          {l("providers_provider_overview")}
        </SectionHeading>
      </h3>
      <div className="grid items-start gap-3 lg:grid-cols-[minmax(0,0.8fr)_minmax(0,1.2fr)] lg:gap-4">
        <div className="space-y-2.5">
          {overviewRows.map((row) => (
            <div key={row.label} className="grid grid-cols-[auto_1fr_auto] items-center gap-3">
              <span className="text-sm text-muted-foreground">{row.label}</span>
              <span className="h-px bg-border/70" />
              <span className="text-sm font-semibold text-foreground">{row.value}</span>
            </div>
          ))}
        </div>
        <div className="grid gap-2 sm:grid-cols-2">
          {onOpenFinancialStatement ? (
            <div className="sm:col-span-2 rounded-xl border border-border/70 bg-muted/20 p-3">
              <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                <div className="min-w-0">
                  <h4>
                    <SectionHeading icon={ReceiptText}>{financialText.title}</SectionHeading>
                  </h4>
                  {financialSummaryBusy ? (
                    <p className="mt-2 flex items-center gap-2 text-xs text-muted-foreground">
                      <LoaderCircle className="size-3.5 animate-spin" />
                      {financialText.loading}
                    </p>
                  ) : financialSummary ? (
                    <button
                      type="button"
                      className="mt-2 block text-left text-2xl font-semibold tracking-tight tabular-nums text-foreground hover:text-orange-700"
                      onClick={onOpenFinancialStatement}
                    >
                      <span className="money">
                        {formatMoneyAmount(
                          financialSummary.payable_remaining_gross,
                          financialSummary.currency,
                        )}
                      </span>
                      <span className="mt-0.5 block text-xs font-normal text-muted-foreground">
                        {financialText.payable}
                      </span>
                    </button>
                  ) : (
                    <p className="mt-2 text-xs text-muted-foreground" title={financialSummaryError}>
                      {financialText.unavailable}
                    </p>
                  )}
                </div>
                {financialSummary ? (
                  <div className="grid min-w-0 flex-1 gap-3 text-xs sm:max-w-xl sm:grid-cols-3">
                    <div>
                      <p className="text-muted-foreground">{financialText.paid}</p>
                      <p className="money mt-1 font-semibold text-foreground">
                        {formatMoneyAmount(
                          financialSummary.company_paid_gross,
                          financialSummary.currency,
                        )}
                      </p>
                    </div>
                    <div>
                      <p className="text-muted-foreground">{financialText.expected}</p>
                      <p className="money mt-1 font-semibold text-foreground">
                        {formatMoneyAmount(
                          financialSummary.expected_remaining_gross,
                          financialSummary.currency,
                        )}
                      </p>
                    </div>
                    <div>
                      <p className="text-muted-foreground">{financialText.invoices}</p>
                      <p className="mt-1 font-semibold tabular-nums text-foreground">
                        {financialSummary.invoice_count}
                      </p>
                    </div>
                  </div>
                ) : null}
              </div>
              <button
                type="button"
                className="mt-4 inline-flex items-center gap-1.5 text-xs font-semibold text-orange-700 hover:text-orange-800 hover:underline"
                onClick={onOpenFinancialStatement}
              >
                {financialText.open}
                <ArrowUpRight className="size-3.5" />
              </button>
            </div>
          ) : null}
          <button
            type="button"
            className="group relative min-h-0 overflow-hidden rounded-xl border border-border/70 bg-card p-3 pr-10 text-left transition-colors hover:border-ring hover:bg-muted"
            onClick={onOpenPatients}
          >
            <span className="block text-sm font-semibold text-foreground">
              {l("providers_patient_links")}
            </span>
            <span className="absolute top-2 right-2 flex size-6 items-center justify-center text-foreground">
              <ArrowUpRight className="size-4 transition-transform duration-200 group-hover:-translate-y-0.5 group-hover:translate-x-0.5" />
            </span>
          </button>
          <button
            type="button"
            className="group relative min-h-0 overflow-hidden rounded-xl border border-border/70 bg-card p-3 pr-10 text-left transition-colors hover:border-ring hover:bg-muted"
            onClick={onOpenAppointments}
          >
            <span className="block text-sm font-semibold text-foreground">
              {l("providers_appointments")}
            </span>
            <span className="absolute top-2 right-2 flex size-6 items-center justify-center text-foreground">
              <ArrowUpRight className="size-4 transition-transform duration-200 group-hover:-translate-y-0.5 group-hover:translate-x-0.5" />
            </span>
          </button>
        </div>
      </div>
    </section>
  );
}
