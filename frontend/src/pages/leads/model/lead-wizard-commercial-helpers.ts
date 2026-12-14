import type { LeadDetail } from "@/lib/api/types";
import { isoToBerlinLocalInput } from "@/lib/app-time-zone";
import { moneyLineAmounts, roundCents, sameCents } from "@/lib/money";
import { serviceDescriptionItems, type ServiceDescriptionItem } from "@/lib/service-description";
import type { QuoteItem } from "@/pages/contracts/model/types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import { formatMoneyValue, money } from "@/pages/orders/model/order-service-presentation";
import type { Leistung } from "@/pages/orders/model/types";
import { serviceLineDiscount } from "@/pages/orders/ui/order-catalog-services-table";
import type { SpecializationItem } from "@/pages/providers/model/types";
import type { SpecializationWorkType } from "@/pages/specializations/data/specialization-work-types-api";

import { readinessReasonLabel } from "./lead-wizard-helpers";
import { isOrderOrSigningReason } from "./lead-wizard-steps";
import {
  COST_ESTIMATE_WORK_TYPES_REASON,
  ESTIMATED_OUTLAYS_DESCRIPTION,
  ESTIMATED_OUTLAYS_REFERENCE_SUFFIX,
  ORDER_DATE_FROM_ID,
  ORDER_DATE_TO_ID,
  SERVICE_SPECIALTIES_ID,
  asRecord,
  inputString,
  type CommercialSaveFeedback,
  type CostEstimateAdditionalLanguage,
  type CostEstimateDocumentLanguage,
  type Draft,
  type StoredCommercialDraft,
  type Tx,
  type ValidationIssue,
} from "./lead-wizard-types";
import { validMoneyInput } from "./lead-wizard.model";

export function storedCommercialDraftFromLead(lead: LeadDetail): StoredCommercialDraft | null {
  const stored = asRecord(lead.wizard_state?.["commercial_draft"]);
  if (!stored) return null;

  const lines = Array.isArray(stored.lines)
    ? stored.lines.flatMap((value, index) => {
        const line = asRecord(value);
        if (!line) return [];
        return [{
          id: inputString(line.id, `stored-line-${index + 1}`),
          agencyServiceId:
            typeof line.agency_service_id === "string" ? line.agency_service_id : null,
          agencyServicePriceVersionId:
            typeof line.agency_service_price_version_id === "string"
              ? line.agency_service_price_version_id
              : null,
          clientReference:
            typeof line.client_reference === "string" ? line.client_reference : null,
          managedByWizard: line.managed_by_wizard !== false,
          isCostPassthrough: line.is_cost_passthrough === true,
          description: inputString(line.description),
          catalogDescription: inputString(line.catalog_description),
          catalogDescriptionItems: serviceDescriptionItems(
            Array.isArray(line.catalog_description_items) ? line.catalog_description_items as ServiceDescriptionItem[] : undefined,
            inputString(line.catalog_description),
          ),
          catalogUnitLabel: inputString(line.catalog_unit_label),
          currency: inputString(line.currency, "EUR"),
          quantity: inputString(line.quantity, "1"),
          price: inputString(line.price),
          vat: inputString(line.vat, "19"),
          discount: inputString(line.discount),
        }];
      })
    : [];

  return {
    lines,
    savedAt: typeof stored.saved_at === "string" ? stored.saved_at : null,
    paidAmount: inputString(stored.paid_amount),
    prepayment: stored.prepayment === true,
    prepaymentAmount: inputString(stored.prepayment_amount),
  };
}

export function newLine(index = 1): ServiceLine {
  return {
    id: "line-" + Date.now().toString(36) + "-" + index,
    agencyServiceId: null,
    agencyServicePriceVersionId: null,
    clientReference: null,
    managedByWizard: true,
    isCostPassthrough: false,
    description: "",
    catalogDescription: "",
    catalogUnitLabel: "",
    currency: "EUR",
    quantity: "1",
    price: "",
    vat: "19",
  };
}

export function isEstimatedOutlaysLine(line: ServiceLine) {
  return line.isCostPassthrough === true && (
    line.description.trim() === ESTIMATED_OUTLAYS_DESCRIPTION
    || line.clientReference?.endsWith(ESTIMATED_OUTLAYS_REFERENCE_SUFFIX) === true
  );
}

export function withEstimatedOutlaysLast(serviceLines: ServiceLine[]) {
  return serviceLines.toSorted((left, right) => (
    Number(isEstimatedOutlaysLine(left)) - Number(isEstimatedOutlaysLine(right))
  ));
}

export function costEstimateDocumentLanguage(
  additionalLanguage: CostEstimateAdditionalLanguage,
): CostEstimateDocumentLanguage {
  return additionalLanguage === "ru" ? "de-ru" : "de";
}

export function costEstimateLanguageBlock(
  item: SpecializationWorkType,
  language: Exclude<CostEstimateAdditionalLanguage, ""> | "de",
) {
  const names = {
    de: item.name_de,
    ru: item.name_ru,
    en: item.name_en,
    es: item.name_es,
  };
  const name = names[language].trim() || item.name_de.trim() || item.code;
  const descriptions = item.descriptions
    .filter((description) => (
      description.is_active
      && description.language_code.split(/[-_]/)[0]?.toLowerCase() === language
      && description.body.trim()
    ))
    .toSorted((left, right) => left.sort_order - right.sort_order)
    .map((description) => description.body.trim());
  return descriptions.length > 0
    ? `${name}: ${descriptions.join(" ")}`
    : name;
}

export function costEstimateWorkTypeDescription(
  item: SpecializationWorkType,
  additionalLanguage: CostEstimateAdditionalLanguage,
) {
  const german = costEstimateLanguageBlock(item, "de");
  return additionalLanguage
    ? `${german} / ${costEstimateLanguageBlock(item, additionalLanguage)}`
    : german;
}

export function costEstimateWorkTypeRange(item: SpecializationWorkType) {
  return `${formatMoneyValue(item.min_price_eur, "de")} - ${formatMoneyValue(item.max_price_eur, "de")} €`;
}

export function costEstimateServiceLines(
  workTypes: SpecializationWorkType[],
  additionalLanguage: CostEstimateAdditionalLanguage,
) {
  return workTypes.map((item) => ({
    description: costEstimateWorkTypeDescription(item, additionalLanguage),
    quantity: `${Math.max(1, item.duration_hours)} Std.`,
    fee: costEstimateWorkTypeRange(item),
    line_total: costEstimateWorkTypeRange(item),
  }));
}

export function costEstimateTotalRange(
  workTypes: SpecializationWorkType[],
) {
  const total = workTypes.reduce(
    (result, item) => ({
      minimum: result.minimum + item.min_price_eur,
      maximum: result.maximum + item.max_price_eur,
    }),
    { minimum: 0, maximum: 0 },
  );
  return `${formatMoneyValue(total.minimum, "de")} - ${formatMoneyValue(total.maximum, "de")} €`;
}

export function validLine(line: ServiceLine): boolean {
  if (isEstimatedOutlaysLine(line) && money(line.price) <= 0) return false;
  return line.description.trim().length > 0 && money(line.quantity) > 0 && money(line.price) >= 0 && money(line.vat) >= 0 && money(line.vat) <= 100;
}

export function calculateServiceLineEstimate(serviceLines: ServiceLine[]) {
  let net = 0;
  let vat = 0;
  let gross = 0;
  serviceLines.filter((line) => validLine(line) && validMoneyInput(String(line.price ?? ""))).forEach((line) => {
    const amounts = moneyLineAmounts(
      money(line.quantity),
      money(line.price),
      line.isCostPassthrough ? 0 : money(line.vat),
      serviceLineDiscount(line),
    );
    net += amounts.net;
    vat += amounts.vat;
    gross += amounts.gross;
  });
  return {
    net: roundCents(net),
    vat: roundCents(vat),
    gross: roundCents(gross),
  };
}

export function specializationValue(item: SpecializationItem) {
  return item.code || item.name_en;
}

export function quoteLineSignature(
  description: string,
  quantity: unknown,
  unitPrice: unknown,
  vatRate: unknown,
  isCostPassthrough: unknown,
  discountPercent: unknown = 0,
) {
  return JSON.stringify([
    description.trim(),
    money(quantity).toFixed(4),
    money(unitPrice).toFixed(4),
    money(vatRate).toFixed(4),
    isCostPassthrough === true,
    money(discountPercent).toFixed(2),
  ]);
}

export function quoteMatchesServiceLines(quote: QuoteItem, lines: ServiceLine[]) {
  if (!Array.isArray(quote.line_items)) return false;
  const currentLines = lines
    .filter(validLine)
    .map((line) => quoteLineSignature(
      line.description,
      line.quantity,
      line.price,
      line.vat,
      line.isCostPassthrough,
      serviceLineDiscount(line),
    ))
    .sort();
  const quotedLines = quote.line_items
    .map((line) => quoteLineSignature(
      line.description,
      line.quantity,
      line.unit_price,
      line.vat_rate,
      line.is_cost_passthrough,
      (line as { discount_percent?: unknown }).discount_percent ?? 0,
    ))
    .sort();
  return currentLines.length === quotedLines.length
    && currentLines.every((line, index) => line === quotedLines[index]);
}

export function quoteMatchesCurrentServices(
  quote: QuoteItem,
  lines: ServiceLine[],
  totalGross: number,
) {
  return sameCents(money(quote.total_gross), totalGross)
    && quoteMatchesServiceLines(quote, lines);
}

export function mergeCommercialQuoteReadiness(
  clientReady: boolean,
  serverQuoteAccepted: boolean | undefined,
  _serverPrepaymentReady: boolean | undefined,
) {
  void _serverPrepaymentReady;
  return clientReady && serverQuoteAccepted !== false;
}

export function unreadableAmountText(value: string, tx: Tx) {
  return tx(
    `Сумма «${value}» указана неверно: введите её без разделителя тысяч, например 1234,56`,
    `Der Betrag „${value}“ ist ungültig: ohne Tausendertrennzeichen eingeben, z. B. 1234,56`,
  );
}

export function localDeadline(value: string | null | undefined) {
  return isoToBerlinLocalInput(value);
}

export function orderLinesDifferFromOrder(lines: ServiceLine[], orderLeistungen: Leistung[] | undefined) {
  if (orderLeistungen === undefined) return false;
  const signature = (line: ServiceLine) => quoteLineSignature(
    line.description,
    line.quantity,
    line.price,
    line.isCostPassthrough ? 0 : line.vat,
    line.isCostPassthrough,
    serviceLineDiscount(line),
  );
  const stored = orderLeistungen.map(lineFromOrderLeistung).filter(validLine).map(signature).sort();
  const current = lines.filter(validLine).map(signature).sort();
  return stored.length !== current.length || stored.some((line, index) => line !== current[index]);
}

export function lineFromOrderLeistung(item: Leistung): ServiceLine {
  return {
    id: item.id,
    agencyServiceId: item.agency_service_id ?? null,
    agencyServicePriceVersionId: item.agency_service_price_version_id ?? null,
    clientReference: item.client_reference ?? null,
    managedByWizard: item.client_reference?.startsWith("lead-wizard:") ?? false,
    isCostPassthrough: item.is_cost_passthrough === true,
    description: item.description,
    catalogDescriptionItems: serviceDescriptionItems(
      item.agency_service_description_items_snapshot,
      item.agency_service_description_snapshot ?? item.agency_service_description,
    ),
    catalogDescription:
      item.agency_service_description_snapshot
      ?? item.agency_service_description
      ?? "",
    catalogUnitLabel:
      item.agency_service_unit_label_snapshot
      ?? item.agency_service_unit_label
      ?? "",
    currency: item.currency_snapshot ?? item.currency ?? "EUR",
    quantity: String(item.quantity ?? "1"),
    price: String(item.unit_price_snapshot ?? item.unit_price ?? ""),
    discount: money(item.discount_percent) > 0 ? String(money(item.discount_percent)) : "",
    taxProfileId: item.tax_profile_id ?? null,
    taxProfileName: item.tax_profile_name ?? null,
    vat: String(
      item.is_cost_passthrough
        ? 0
        : item.vat_rate_snapshot ?? item.vat_rate ?? "19",
    ),
  };
}

export function preferPersistedCommercialLines(
  storedLines: ServiceLine[],
  orderLeistungen: Leistung[] | undefined,
  draftSavedAt: string | null = null,
  orderUpdatedAt: string | null = null,
) {
  const draftIsNewer = orderLeistungen !== undefined
    && orderLeistungen.length === 0
    && storedLines.length > 0
    && draftSavedAt !== null
    && orderUpdatedAt !== null
    && Date.parse(draftSavedAt) > Date.parse(orderUpdatedAt);
  return withEstimatedOutlaysLast(orderLeistungen !== undefined && !draftIsNewer
    ? orderLeistungen.map(lineFromOrderLeistung)
    : storedLines);
}

export function serviceStepHasContent(
  draft: Pick<Draft, "programDateFrom" | "programDateTo" | "serviceNeeds" | "serviceComments" | "serviceNotes">,
): boolean {
  return Boolean(
    draft.programDateFrom
    || draft.programDateTo
    || draft.serviceNeeds.length > 0
    || draft.serviceNotes.trim()
    || Object.values(draft.serviceComments).some((comment) => comment.trim()),
  );
}

export function commercialReadinessFeedback(
  readiness: Pick<LeadDetail["readiness"], "blocking_reasons" | "steps"> | null | undefined,
  tx: Tx,
): CommercialSaveFeedback {
  const commercialReady = readiness?.steps.some(
    (item) => item.key === "commercial" && item.ready,
  ) ?? false;
  if (commercialReady) {
    return {
      tone: "success",
      message: tx(
        "Договор и заказ сохранены и завершены",
        "Vertrag und Auftrag wurden gespeichert und abgeschlossen",
      ),
    };
  }
  const remaining = (readiness?.blocking_reasons ?? [])
    .filter((reason) => isOrderOrSigningReason(reason) || reason === COST_ESTIMATE_WORK_TYPES_REASON)
    .map((reason) => readinessReasonLabel(reason, tx));
  return {
    tone: "warning",
    message: remaining.length > 0
      ? tx("Данные сохранены. Для завершения: ", "Daten gespeichert. Zum Abschluss: ")
        + remaining.join("; ")
      : tx(
          "Данные сохранены. Этап ещё не завершён — проверьте документы, подписи и смету.",
          "Daten gespeichert. Der Schritt ist noch nicht abgeschlossen – prüfen Sie Dokumente, Unterschriften und Kostenvoranschlag.",
        ),
  };
}

export function orderValidationIssues(draft: Draft | null, tx: Tx): ValidationIssue[] {
  if (!draft) return [];
  const issues: ValidationIssue[] = [];
  if (draft.specialties.length === 0) {
    issues.push({
      key: "specialties",
      step: "request",
      message: tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
      fieldId: SERVICE_SPECIALTIES_ID,
    });
  }
  if (!draft.programDateFrom && draft.programDateTo) {
    issues.push({
      key: "program-date-from",
      step: "order_docs",
      subtab: "services",
      message: tx("Укажите дату начала программы", "Startdatum des Programms angeben"),
      fieldId: ORDER_DATE_FROM_ID,
    });
  }
  if (draft.programDateFrom && !draft.programDateTo) {
    issues.push({
      key: "program-date-to",
      step: "order_docs",
      subtab: "services",
      message: tx("Укажите дату окончания программы", "Enddatum des Programms angeben"),
      fieldId: ORDER_DATE_TO_ID,
    });
  } else if (
    draft.programDateFrom
    && draft.programDateTo
    && draft.programDateTo < draft.programDateFrom
  ) {
    issues.push({
      key: "program-date-range",
      step: "order_docs",
      subtab: "services",
      message: tx(
        "Дата окончания не может быть раньше даты начала",
        "Das Enddatum darf nicht vor dem Startdatum liegen",
      ),
      fieldId: ORDER_DATE_TO_ID,
    });
  }
  return issues;
}
