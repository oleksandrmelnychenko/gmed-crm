import {
  ChevronDown,
  Eye,
  ListCollapse,
  MessageCircleMore,
  MessageSquareText,
  NotepadText,
  Sigma,
  Timer,
} from "lucide-react";

import { CountBadge } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { agencyServiceLineDisplayName } from "@/lib/agency-service-labels";
import { useLang } from "@/lib/i18n";
import { formatMoneyLabel, moneyLineAmounts } from "@/lib/money";
import type { ServiceDescriptionItem } from "@/lib/service-description";
import { cn } from "@/lib/utils";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import {
  formatMoneyValue,
  germanDateLabel,
  money,
  serviceBillingUnitBadgeClass,
  serviceBillingUnitBadgeLabel,
  serviceBillingUnitLabel,
} from "@/pages/orders/model/order-service-presentation";
import { serviceLineDiscount } from "@/pages/orders/ui/order-catalog-services-table";
import { SelectedWorkTypesSummary } from "@/pages/orders/ui/order-work-types-summary";
import type { SpecializationWorkType } from "@/pages/specializations/data/specialization-work-types-api";

import { serviceNeedLabel } from "../../model/lead-wizard-helpers";
import {
  WIZARD_DOCUMENT_SECTION_CLASS,
  type Draft,
  type Tx,
} from "../../model/lead-wizard-types";
import { useLeadLabels } from "../../model/leads-model";
import { Section } from "./wizard-form-controls";

export type ServiceReportDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  draft: Draft;
  lines: ServiceLine[];
  orderPositionCount: number;
  selectedCostEstimateWorkTypes: SpecializationWorkType[];
  selectedSpecializationLabelById: Map<string, string>;
  reportWorkTypesExpanded: boolean;
  onToggleWorkTypesExpanded: () => void;
  agencyServiceById: Map<string, AgencyServiceItem>;
  estimate: { net: number; vat: number; gross: number };
  tx: Tx;
  specialtyLabel: (value: string) => string;
  resolvedServiceCatalogItems: (line: ServiceLine) => ServiceDescriptionItem[];
};

export function ServiceReportDialog({
  open,
  onOpenChange,
  draft,
  lines,
  orderPositionCount,
  selectedCostEstimateWorkTypes,
  selectedSpecializationLabelById,
  reportWorkTypesExpanded,
  onToggleWorkTypesExpanded,
  agencyServiceById,
  estimate,
  tx,
  specialtyLabel,
  resolvedServiceCatalogItems,
}: ServiceReportDialogProps) {
  const { lang, t } = useLang();
  const { knownLeadProgramServiceLabel } = useLeadLabels();

  return (
    <Dialog
      open={open}
      allowImplicitDismissal
      onOpenChange={onOpenChange}
    >
      <DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-w-5xl">
        <DialogHeader className="border-b border-border/70 px-4 py-3 pr-14">
          <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
            <div className="min-w-0 space-y-1">
              <DialogTitle className="flex items-center gap-2">
                <Eye aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                {tx("Отчёт по позициям заказа", "Übersicht der Auftragspositionen")}
              </DialogTitle>
            </div>
            <Badge variant="outline" className="border-border bg-muted/40 text-[10px] text-muted-foreground">
              {tx("Только просмотр", "Nur Ansicht")}
            </Badge>
          </div>
        </DialogHeader>

        <div className="min-h-0 flex-1 space-y-2 overflow-y-auto bg-muted/15 p-3 sm:p-4">
          <Section
            icon={NotepadText}
            className={WIZARD_DOCUMENT_SECTION_CLASS}
            title={tx("Данные заказа", "Auftragsdaten")}
          >
            <dl className="grid overflow-hidden rounded-lg border border-border/70 bg-card sm:grid-cols-2 lg:grid-cols-4">
              {[
                {
                  label: tx("Клиент", "Kunde"),
                  value: [draft.firstName, draft.lastName].filter(Boolean).join(" ") || "—",
                },
                {
                  label: tx("Период программы", "Programmzeitraum"),
                  value: draft.programDateFrom || draft.programDateTo
                    ? `${draft.programDateFrom ? germanDateLabel(draft.programDateFrom) : "—"} — ${draft.programDateTo ? germanDateLabel(draft.programDateTo) : "—"}`
                    : "—",
                },
                {
                  label: tx("Специализации", "Fachrichtungen"),
                  value: draft.specialties.map((value) => specialtyLabel(value)).join(", ") || "—",
                },
                {
                  label: tx("Позиций", "Positionen"),
                  value: String(orderPositionCount),
                },
              ].map((item) => (
                <div
                  key={item.label}
                  className="min-w-0 border-b border-border px-3 py-2 last:border-b-0 sm:border-r sm:[&:nth-child(2n)]:border-r-0 lg:border-b-0 lg:[&:nth-child(2n)]:border-r lg:last:border-r-0"
                >
                  <dt className="font-mono text-xs text-muted-foreground">
                    {item.label}
                  </dt>
                  <dd className="mt-1 break-words text-sm font-medium text-foreground">{item.value}</dd>
                </div>
              ))}
            </dl>
          </Section>

          {draft.serviceNeeds.length > 0 ? (
            <Section
              icon={MessageCircleMore}
              className={WIZARD_DOCUMENT_SECTION_CLASS}
              title={tx("Запрос клиента", "Kundenbedarf")}
            >
              <div className="flex items-start gap-2 text-sm text-foreground">
                <MessageSquareText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                <p className="min-w-0 whitespace-pre-wrap break-words">
                  {draft.serviceNeeds
                    .map((value) =>
                      knownLeadProgramServiceLabel(value, t)
                      ?? serviceNeedLabel(value, tx),
                    )
                    .join(", ")}
                </p>
              </div>
            </Section>
          ) : null}

          {selectedCostEstimateWorkTypes.length > 0 ? (
            <section
              className={cn("t-acc", WIZARD_DOCUMENT_SECTION_CLASS)}
              data-open={String(reportWorkTypesExpanded)}
            >
              <button
                type="button"
                className="t-acc-head flex w-full items-center justify-between gap-3 rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
                aria-expanded={reportWorkTypesExpanded}
                onClick={onToggleWorkTypesExpanded}
              >
                <SectionHeading icon={Timer}>{tx("Виды работ и часы", "Leistungsarten und Stunden")}</SectionHeading>
                <span className="flex shrink-0 items-center gap-2">
                  <CountBadge>{selectedCostEstimateWorkTypes.length}</CountBadge>
                  <span className="t-acc-chevron text-muted-foreground">
                    <ChevronDown aria-hidden="true" className="size-4" />
                  </span>
                </span>
              </button>
              <div className="t-acc-panel" aria-hidden={!reportWorkTypesExpanded}>
                <div className="t-acc-panel-inner">
                  <div className="pt-2.5">
                    <SelectedWorkTypesSummary
                      workTypes={selectedCostEstimateWorkTypes}
                      specializationLabels={selectedSpecializationLabelById}
                      lang={lang}
                      tx={tx}
                      compact
                    />
                  </div>
                </div>
              </div>
            </section>
          ) : null}

          <Section
            icon={ListCollapse}
            className={WIZARD_DOCUMENT_SECTION_CLASS}
            title={tx("Услуги и описания", "Leistungen und Beschreibungen")}
            accessory={<CountBadge>{lines.length}</CountBadge>}
          >
            <div className="space-y-2">
              {lines.map((line) => {
                const catalogService = line.agencyServiceId
                  ? agencyServiceById.get(line.agencyServiceId)
                  : undefined;
                const rawUnit = line.catalogUnitLabel || catalogService?.unit_label;
                const unit = serviceBillingUnitLabel(rawUnit, tx);
                const descriptionItems = resolvedServiceCatalogItems(line);
                const { net, gross: lineGross } = moneyLineAmounts(
                  money(line.quantity),
                  money(line.price),
                  line.isCostPassthrough ? 0 : money(line.vat),
                  serviceLineDiscount(line),
                );
                return (
                  <article
                    key={line.id}
                    className="overflow-hidden rounded-lg border border-border bg-card"
                  >
                    <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-2">
                      <div className="flex min-w-0 items-start gap-2.5">
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                          <h4 className="break-words text-sm font-semibold leading-5 text-foreground">{agencyServiceLineDisplayName(line.description, catalogService, t, lang)}</h4>
                          {rawUnit ? (
                            <Badge
                              variant="outline"
                              className={cn(
                                "w-fit text-xs font-medium",
                                serviceBillingUnitBadgeClass(rawUnit),
                              )}
                            >
                              {serviceBillingUnitBadgeLabel(rawUnit, tx)}
                            </Badge>
                          ) : null}
                        </div>
                      </div>
                      <Badge
                        variant="outline"
                        className={cn(
                          "shrink-0 font-mono text-xs font-medium",
                          serviceBillingUnitBadgeClass(rawUnit),
                        )}
                      >
                        {line.quantity || "0"} {unit}
                      </Badge>
                    </header>
                    <div className="space-y-2 px-3 py-2">
                      <div className="min-w-0">
                        <p className="font-mono text-xs text-muted-foreground">
                          {tx("Полное описание", "Vollständige Beschreibung")}
                        </p>
                        {descriptionItems.length > 0 ? (
                          <ol className="mt-1 list-decimal space-y-1 pl-5 text-sm leading-5 text-foreground">
                            {descriptionItems.map((item) => (
                              <li key={item.id} className="whitespace-pre-wrap break-words">{item.text}</li>
                            ))}
                          </ol>
                        ) : (
                          <p className="mt-1 text-sm text-muted-foreground">
                            {tx("Описание не указано", "Keine Beschreibung hinterlegt")}
                          </p>
                        )}
                      </div>
                      <dl className="grid grid-cols-2 gap-x-4 gap-y-2 border-t border-border pt-2 sm:grid-cols-3 lg:grid-cols-5">
                        {[
                          { label: tx("Объём", "Umfang"), value: `${line.quantity || "0"} ${unit}`, isTotal: false },
                          { label: tx("Ставка", "Satz"), value: `${formatMoneyLabel(money(line.price), line.currency)} / ${unit}`, isTotal: false },
                          { label: tx("НДС", "MwSt."), value: `${formatMoneyValue(money(line.vat), lang)}%`, isTotal: false },
                          { label: tx("Нетто", "Netto"), value: formatMoneyLabel(net, line.currency), isTotal: false },
                          { label: tx("Итого", "Gesamt"), value: formatMoneyLabel(lineGross, line.currency), isTotal: true },
                        ].map((item) => (
                          <div key={item.label} className="min-w-0">
                            <dt className="font-mono text-xs text-muted-foreground">{item.label}</dt>
                            <dd className="mt-0.5 break-words font-mono text-xs font-medium tabular-nums text-foreground">
                              {item.isTotal ? (
                                <Badge
                                  variant="outline"
                                  className="border-border bg-muted/40 font-mono text-xs font-semibold tabular-nums text-foreground"
                                >
                                  {item.value}
                                </Badge>
                              ) : item.value}
                            </dd>
                          </div>
                        ))}
                      </dl>
                    </div>
                  </article>
                );
              })}
            </div>
          </Section>

          <Section
            icon={Sigma}
            className={WIZARD_DOCUMENT_SECTION_CLASS}
            title={tx("Итоги заказа", "Auftragssummen")}
          >
            <dl className="grid overflow-hidden rounded-lg border border-border/70 bg-muted/20 sm:grid-cols-3">
              {[
                { label: tx("Нетто", "Netto"), value: estimate.net },
                { label: tx("НДС", "MwSt."), value: estimate.vat },
                { label: tx("Итого", "Gesamt"), value: estimate.gross, strong: true },
              ].map((item) => (
                <div key={item.label} className="border-b border-border px-3 py-2 text-right last:border-b-0 sm:border-b-0 sm:border-r sm:last:border-r-0">
                  <dt className={item.strong ? "text-xs font-semibold text-foreground" : "font-mono text-xs text-muted-foreground"}>{item.label}</dt>
                  <dd className={cn("mt-0.5 whitespace-nowrap font-mono text-sm tabular-nums text-foreground", item.strong && "text-[15px] font-semibold")}>
                    {item.strong ? (
                      <Badge
                        variant="outline"
                        className="border-border bg-card px-2 py-0.5 font-mono text-sm font-semibold tabular-nums text-foreground"
                      >
                        {formatMoneyLabel(item.value)}
                      </Badge>
                    ) : formatMoneyLabel(item.value)}
                  </dd>
                </div>
              ))}
            </dl>
          </Section>
        </div>

        <DialogFooter className="mx-0 mb-0 border-t border-border bg-card px-4 py-2 pb-[max(0.5rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
          <Button type="button" onClick={() => onOpenChange(false)}>
            {tx("Закрыть", "Schließen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
