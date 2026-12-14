import { knownRoleLabel } from "@/lib/role-labels";
import { taxProfileLabel } from "@/lib/tax-profile-label";
import { agencyServiceStoredName } from "@/lib/agency-service-labels";
import {
  formatEnumLabel,
  formatEnumLabelFromKeys,
  formatUnknownValue,
  formatUiText,
  type Lang,
  type TranslationKey,
  type Translations,
  type UiTextValues,
} from "@/lib/i18n";
import type { OrderServiceGroup } from "@/lib/api/clinical";
import type { CompanyProviderLiability } from "@/pages/company-finance/types";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import {
  listAgencyServicePriceChoices,
  resolveAgencyServicePrice,
} from "@/pages/contracts/model/contracts-model";
import {
  DEFAULT_ORDER_SECTION,
  type OrderPlanningStep,
  type OrderSectionKey,
} from "../sections";
import { resolveOrderBlockingReason } from "./blocking-reasons";
import { parseOrderStatusBlocker } from "./order-next-step";
import {
  blankLeistungForm,
  formatCurrency,
  formatDate,
  formatDateOnly,
  formatDateTime,
  formatOptionalCurrency,
  numberFromUnknown,
  orderServiceTariff,
  type PositionTaxProfile,
} from "./order-model";
import type {
  DoctorOption,
  ExternalInvoice,
  Leistung,
  LeistungBillingStatus,
  LeistungFormState,
  OrderDebtQueueItem,
  OrderDetail,
  OrderExecutionFormState,
  OrderFollowupFormState,
  OrderPlanningFormState,
  OrderProcessGateFormState,
  OrdersFilters,
  OrderSummary,
  PatientAssignmentOption,
  PatientOption,
  ProviderOption,
  SupportingDocumentOption,
  WorkflowChecklistItem,
  WorkflowChecklistResponse,
} from "./types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import type { OrderServiceGroupLinePreview } from "@/lib/api/clinical";

export const ORDER_REALTIME_EVENTS = [
  "realtime.connected",
  "realtime.resync_required",
  "order.created",
  "order.updated",
  "order.phase_changed",
  "order.status_changed",
  "order.process_gates_updated",
  "order.payment_status_changed",
  "order.debt_management_updated",
  "order.planning_preparation_updated",
  "order.execution_flow_updated",
  "order.followup_flow_updated",
  "order.external_invoice_created",
  "order.external_invoice_updated",
  "order.external_invoice_overdue",
  "order.external_invoice_allocation_created",
  "order.external_invoice_allocation_reversed",
  "order.leistung_added",
  "order.leistung_delivered",
  "order.leistung_planned_cost_updated",
  "order.leistung_approved",
  "order.leistung_cancelled",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment.deleted",
  "appointment.portal_released",
  "document.created",
  "document.updated",
  "document.signed",
  "quote.created",
  "quote.updated",
  "quote.status_changed",
  "concierge_service.created",
  "concierge_service.updated",
  "service_package.updated",
  "reminder.created",
  "reminder.completed",
  "invoice.created",
  "invoice.status_changed",
  "invoice.prepayment_applied",
  "invoice.prepayment_released",
  "task.created",
  "task.status_changed",
  "concierge_operational_item.created",
  "concierge_operational_item.updated",
  "concierge_operational_item.deleted",
  "concierge_operational_item.archived",
  "concierge_operational_item.restored",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
  "workflow_checklist_item.updated",
] as const;

export const ORDER_DEFAULT_FROZEN_COLUMNS = ["order_number", "patient"];
export const ORDER_MAX_FROZEN_COLUMNS = 3;
export const ORDER_PAGE_SIZE = 50;

export const ORDER_TASK_STATUS_LABEL_KEYS = {
  open: "orders_task_status_open",
  in_progress: "orders_task_status_in_progress",
  on_hold: "orders_task_status_on_hold",
  review: "orders_task_status_review",
  completed: "orders_task_status_completed",
  done: "orders_task_status_completed",
  cancelled: "orders_task_status_cancelled",
} satisfies Partial<Record<string, TranslationKey>>;

export function taxProfileOptionLabel(profile: PositionTaxProfile, lang: string) {
  const label = taxProfileLabel(profile, lang);
  return label === profile.name
    ? `${profile.name} · ${String(Number(profile.vat_rate))} %`
    : label;
}

export function providerTaxonomyLabel(
  item: {
    provider_taxonomy_node_code?: string | null;
    provider_taxonomy_node_name_de?: string | null;
    provider_taxonomy_node_name_ru?: string | null;
  },
  lang: string,
) {
  if (lang === "ru") {
    return (
      item.provider_taxonomy_node_name_ru ||
      item.provider_taxonomy_node_name_de ||
      item.provider_taxonomy_node_code ||
      ""
    );
  }
  return (
    item.provider_taxonomy_node_name_de ||
    item.provider_taxonomy_node_name_ru ||
    item.provider_taxonomy_node_code ||
    ""
  );
}

export type StateUpdater<T> = T | ((current: T) => T);

export type OrdersPageState = {
  filters: OrdersFilters;
  orders: OrderSummary[];
  loading: boolean;
  listError: string | null;
  reloadNonce: number;
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  orderDocuments: SupportingDocumentOption[];
  selectedOrderId: string | null;
  orderDetail: OrderDetail | null;
  orderServiceGroups: OrderServiceGroup[];
  serviceGroupPreviews: Record<string, OrderServiceGroupLinePreview>;
  serviceGroupsLoading: boolean;
  serviceGroupsError: string | null;
  generatingServiceGroupId: string | null;
  workflowChecklist: WorkflowChecklistResponse | null;
  workflowAssignments: PatientAssignmentOption[];
  detailLoading: boolean;
  detailError: string | null;
  phaseSaving: boolean;
  phaseError: string | null;
  approvingLeistungId: string | null;
  workflowBusy: boolean;
  processGateBusy: boolean;
  processGateError: string | null;
  processGateForm: OrderProcessGateFormState;
  debtQueue: OrderDebtQueueItem[];
  debtQueueLoading: boolean;
  debtQueueError: string | null;
  planningBusy: boolean;
  planningError: string | null;
  planningForm: OrderPlanningFormState;
  executionBusy: boolean;
  executionError: string | null;
  executionForm: OrderExecutionFormState;
  followupBusy: boolean;
  followupError: string | null;
  followupForm: OrderFollowupFormState;
  externalInvoiceUpdatingId: string | null;
};

export type OrdersPagePatch =
  | Partial<OrdersPageState>
  | ((current: OrdersPageState) => Partial<OrdersPageState>);

export function ordersPageReducer(
  current: OrdersPageState,
  patch: OrdersPagePatch,
): OrdersPageState {
  const nextPatch = typeof patch === "function" ? patch(current) : patch;
  let changed = false;
  for (const key of Object.keys(nextPatch) as Array<keyof OrdersPageState>) {
    if (!Object.is(current[key], nextPatch[key])) {
      changed = true;
      break;
    }
  }
  return changed ? { ...current, ...nextPatch } : current;
}

export function resolveOrdersPageStateAction<T>(
  action: StateUpdater<T>,
  current: T,
): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

export function createOrdersPageFieldPatch<K extends keyof OrdersPageState>(
  field: K,
  nextValue: StateUpdater<OrdersPageState[K]>,
): OrdersPagePatch {
  return (current) =>
    ({
      [field]: resolveOrdersPageStateAction(nextValue, current[field]),
    }) as Partial<OrdersPageState>;
}

const PLURAL_RULES_CACHE = new Map<Lang, Intl.PluralRules>();

function pluralRulesFor(lang: Lang): Intl.PluralRules {
  let rules = PLURAL_RULES_CACHE.get(lang);
  if (!rules) {
    rules = new Intl.PluralRules(lang);
    PLURAL_RULES_CACHE.set(lang, rules);
  }
  return rules;
}

const COMPLETION_BLOCKING_LABELS: Record<string, readonly [string, string]> = {
  "Order must reach the follow-up phase before completion": [
    "Der Auftrag muss vor dem Abschluss die Nachsorgephase erreichen.",
    "Перед завершением заказ должен перейти в этап наблюдения.",
  ],
  "Follow-up state has not been prepared": [
    "Die Nachsorge wurde noch nicht vorbereitet.",
    "Этап наблюдения ещё не подготовлен.",
  ],
  "Doctor follow-up must be completed or marked not required": [
    "Die ärztliche Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
    "Врачебное наблюдение нужно завершить или отметить как необязательное.",
  ],
  "1-week follow-up must be completed or marked not required": [
    "Die 1-Wochen-Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
    "Наблюдение через неделю нужно завершить или отметить как необязательное.",
  ],
  "1-month follow-up must be completed or marked not required": [
    "Die 1-Monats-Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
    "Наблюдение через месяц нужно завершить или отметить как необязательное.",
  ],
  "6-month follow-up must be completed or marked not required": [
    "Die 6-Monats-Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
    "Наблюдение через шесть месяцев нужно завершить или отметить как необязательное.",
  ],
  "Package-end follow-up must be completed or marked not required": [
    "Die Nachsorge zum Paketende muss abgeschlossen oder als nicht erforderlich markiert sein.",
    "Наблюдение по окончании пакета нужно завершить или отметить как необязательное.",
  ],
  "Results handoff must be completed or marked not required": [
    "Die Ergebnisübergabe muss abgeschlossen oder als nicht erforderlich markiert sein.",
    "Передачу результатов нужно завершить или отметить как необязательную.",
  ],
};

const OPEN_WORKFLOW_ITEMS_RE = /^(\d+) workflow checklist item\(s\) are still open$/;
const UNSETTLED_SERVICES_RE = /^(\d+) service item\(s\) are not approved or invoiced$/;

export function createOrderUiTextFormatter(lang: Lang, t: Translations) {
  const pluralRules = pluralRulesFor(lang);
  return (key: string, values?: UiTextValues) => {
    const count = values?.count;
    if (typeof count === "number") {
      const plural = t.uiText[`${key}_${pluralRules.select(count)}`];
      if (plural) return formatUiText(plural, values);
    }
    return formatUiText(t.uiText[key] ?? key, values);
  };
}

export function createOrderPageLabels(lang: Lang, t: Translations) {
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const l = createOrderUiTextFormatter(lang, t);
  const lWorkflow = (key: string) => t.uiText[key] ?? key;
  const orderColumnGroupLabels = {
    identity: t.operations_column_group_identity,
    workflow: t.operations_column_group_workflow,
    finance: t.operations_column_group_finance,
    audit: t.operations_column_group_audit,
  };
  const workflowTaskStatusLabel = (status: string | null | undefined) =>
    formatEnumLabelFromKeys(status, ORDER_TASK_STATUS_LABEL_KEYS, t);
  const normalizeLeistungDescription = (value: string) =>
    value === "Discovery and provider shortlist"
      ? l("orders_bedarfsklarung")
      : value;
  const phaseLabels = {
    discovery: l("orders_bedarfsklarung"),
    intake: l("orders_aufnahme"),
    execution: l("orders_durchfuhrung"),
    closure: l("orders_abschluss"),
    followup: l("orders_nachsorge"),
  };
  const workflowGroupLabels = {
    ...phaseLabels,
    custom: l("orders_individuell"),
  };
  const orderStatusLabels = {
    active: l("orders_aktiv"),
    paused: l("orders_pausiert"),
    completed: l("orders_abgeschlossen"),
    cancelled: l("orders_storniert"),
  };
  const frameworkContractStatusLabels = {
    draft: l("orders_entwurf"),
    sent: l("orders_versendet"),
    signed: l("orders_unterzeichnet"),
    expired: l("orders_abgelaufen"),
    terminated: l("orders_beendet"),
  };
  const debtStatusLabels = {
    review_required: l("orders_review_erforderlich"),
    payment_plan: l("orders_zahlungsplan"),
    awaiting_payment: l("orders_zahlung_ausstehend"),
    escalated: l("orders_eskaliert"),
    cleared: l("orders_geklart"),
    not_required: l("orders_nicht_erforderlich"),
  };
  const packageCoverageLabels = {
    unknown: l("orders_unbekannt"),
    covered: l("orders_abgedeckt"),
    not_covered: l("orders_nicht_abgedeckt"),
  };
  const roleLabels = {
    admin: l("orders_admin"),
    debt_owner: l("orders_debt_owner"),
  };
  const labelFor = (
    value: string | null | undefined,
    labels: Partial<Record<string, string>>,
  ) => formatEnumLabel(value, labels, t);
  const formatMoney = (value: unknown, currency = "EUR") =>
    formatCurrency(value, currency, locale);
  const formatOptionalMoney = (value: unknown, currency = "EUR") =>
    formatOptionalCurrency(
      value,
      currency,
      locale,
      lang === "de" ? "Nicht berechenbar" : "Нельзя рассчитать",
    );
  const formatDateLabel = (value: string | null | undefined) =>
    formatDate(value, locale, l("orders_nicht_festgelegt"));
  const formatDateTimeLabel = (value: string | null | undefined) =>
    formatDateTime(value, locale, l("orders_nicht_festgelegt"));
  const formatDateOnlyLabel = (value: string | null | undefined) =>
    formatDateOnly(value, locale, l("orders_nicht_festgelegt"));
  const phaseLabel = (value: string) => labelFor(value, phaseLabels);
  const orderStatusLabel = (value: string) => labelFor(value, orderStatusLabels);
  const frameworkContractStatusLabel = (value: string) =>
    labelFor(value, frameworkContractStatusLabels);
  const debtStatusLabel = (value: string) => labelFor(value, debtStatusLabels);
  const packageCoverageLabel = (value: string) =>
    labelFor(value, packageCoverageLabels);
  const leistungStatusLabel = (value: string) =>
    labelFor(value, {
      planned: l("orders_geplant"),
      delivered: l("orders_erbracht"),
      approved: l("orders_freigegeben_2"),
      invoiced: lang === "de" ? "Abgerechnet" : "Выставлен счёт",
      cancelled: lang === "de" ? "Storniert" : "Отменено",
    });
  const leistungBillingStatusLabel = (value: LeistungBillingStatus) =>
    labelFor(value, {
      not_invoiced:
        lang === "de" ? "Noch nicht abgerechnet" : "Счёт не выставлен",
      not_billable:
        lang === "de" ? "Erfasst, nicht berechnet" : "Учтено, не выставляется",
      partially_invoiced:
        lang === "de" ? "Teilweise abgerechnet" : "Частично выставлено",
      awaiting_payment:
        lang === "de" ? "Zahlung ausstehend" : "Ожидает оплаты",
      partially_paid:
        lang === "de" ? "Teilweise bezahlt" : "Частично оплачено",
      paid: lang === "de" ? "Vollständig bezahlt" : "Полностью оплачено",
      credited:
        lang === "de"
          ? "Per Gutschrift korrigiert – nicht abgerechnet"
          : "Скорректировано кредит-нотой — не выставлено",
    });
  const externalInvoiceStatusLabel = (value: string) =>
    labelFor(value, {
      expected: l("orders_erwartet"),
      received: l("orders_eingegangen"),
      approved: l("orders_freigegeben_3"),
      paid: l("orders_bezahlt"),
      overdue: l("orders_uberfallig"),
      cancelled: l("orders_storniert"),
    });
  const treatmentPlanStatusLabel = (value: string) =>
    labelFor(value, {
      draft: l("orders_entwurf"),
      sent: l("orders_plan_an_patienten_gesendet"),
      agreed: l("orders_abgestimmt"),
      correction_requested: l("orders_korrektur_angefragt"),
      finalized: l("orders_finalisiert"),
    });
  const preparationDocumentStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_dokumente_ausstehend"),
      sent: l("orders_dokumente_versendet"),
      not_required: l("orders_dokumente_nicht_erforderlich"),
    });
  const interpreterBriefingStatusLabel = (value: string) =>
    labelFor(value, {
      not_needed: l("orders_nicht_erforderlich"),
      pending: l("orders_briefing_ausstehend"),
      completed: l("orders_briefing_abgeschlossen"),
    });
  const arrivalStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ankunft_ausstehend"),
      arrived: l("orders_angekommen"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const executionStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ausstehend"),
      in_progress: l("orders_in_bearbeitung"),
      completed: l("orders_abgeschlossen_2"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const issueStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_offene_punkte"),
      monitoring: l("orders_unter_beobachtung"),
      resolved: l("orders_geklart_2"),
      not_required: l("orders_keine_punkte"),
    });
  const followupStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ausstehend"),
      scheduled: l("orders_geplant"),
      completed: l("orders_abgeschlossen_2"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const resultsHandoffStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ausstehend"),
      completed: l("orders_abgeschlossen_2"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const priorityLabel = (value: string) =>
    labelFor(value, {
      low: l("orders_niedrig"),
      normal: l("orders_normal"),
      high: l("orders_hoch"),
      urgent: l("orders_dringend"),
    });
  const transitionKindLabel = (value: string) =>
    labelFor(value, {
      created: l("orders_erstellt"),
      phase_change: l("orders_phasenwechsel"),
    });
  const roleLabel = (value: string) =>
    knownRoleLabel(value, t) ?? labelFor(value, roleLabels);
  const debtBlockingReasonLabel = (status: string, overdueInvoiceCount: number) => {
    if (overdueInvoiceCount > 0) {
      const key =
        status === "payment_plan"
          ? "orders_debt_reason_payment_plan_overdue"
          : status === "awaiting_payment"
            ? "orders_debt_reason_awaiting_payment_overdue"
            : status === "escalated"
              ? "orders_debt_reason_escalated_overdue"
              : "orders_debt_reason_review_overdue";
      return l(key, { count: overdueInvoiceCount });
    }

    const key =
      status === "payment_plan"
        ? "orders_debt_reason_payment_plan_open"
        : status === "awaiting_payment"
          ? "orders_debt_reason_awaiting_payment_open"
          : status === "escalated"
            ? "orders_debt_reason_escalated_open"
            : "orders_debt_reason_review_open";
    return l(key);
  };
  const localizedBlockingReason = (reason: string) => {
    const completionLabel = COMPLETION_BLOCKING_LABELS[reason];
    if (completionLabel) return lang === "de" ? completionLabel[0] : completionLabel[1];
    const openWorkflowItems = OPEN_WORKFLOW_ITEMS_RE.exec(reason);
    if (openWorkflowItems) {
      return lang === "de"
        ? `${openWorkflowItems[1]} Workflow-Punkt(e) sind noch offen.`
        : `В чеклисте ещё открыто пунктов: ${openWorkflowItems[1]}.`;
    }
    const unsettledServices = UNSETTLED_SERVICES_RE.exec(reason);
    if (unsettledServices) {
      return lang === "de"
        ? `Noch nicht freigegebene oder abgerechnete Leistungen: ${unsettledServices[1]}.`
        : `Не согласовано или не выставлено в счёт услуг: ${unsettledServices[1]}.`;
    }
    const blockingStatus = parseOrderStatusBlocker(reason);
    if (blockingStatus) {
      const statusLabel =
        orderStatusLabels[blockingStatus as keyof typeof orderStatusLabels] ??
        blockingStatus;
      return lang === "de"
        ? `Der Auftrag muss aktiv sein (aktuell: ${statusLabel}). Den Status ändern Sie unter „Mehr“ in der Kopfzeile.`
        : `Заказ должен быть активным (сейчас: ${statusLabel}). Статус меняется в меню «Ещё» в шапке заказа.`;
    }
    const translation = resolveOrderBlockingReason(reason);
    if (translation) return l(translation.key, translation.values);
    return formatUnknownValue(reason, t);
  };

  return {
    locale,
    l,
    lWorkflow,
    orderColumnGroupLabels,
    workflowTaskStatusLabel,
    normalizeLeistungDescription,
    phaseLabels,
    workflowGroupLabels,
    orderStatusLabels,
    frameworkContractStatusLabels,
    debtStatusLabels,
    packageCoverageLabels,
    roleLabels,
    formatMoney,
    formatOptionalMoney,
    formatDateLabel,
    formatDateTimeLabel,
    formatDateOnlyLabel,
    phaseLabel,
    orderStatusLabel,
    frameworkContractStatusLabel,
    debtStatusLabel,
    packageCoverageLabel,
    leistungStatusLabel,
    leistungBillingStatusLabel,
    externalInvoiceStatusLabel,
    treatmentPlanStatusLabel,
    preparationDocumentStatusLabel,
    interpreterBriefingStatusLabel,
    arrivalStatusLabel,
    executionStatusLabel,
    issueStatusLabel,
    followupStatusLabel,
    resultsHandoffStatusLabel,
    priorityLabel,
    transitionKindLabel,
    roleLabel,
    debtBlockingReasonLabel,
    localizedBlockingReason,
  };
}

export type OrderPageLabels = ReturnType<typeof createOrderPageLabels>;

export function resolveCompatibleAgencyServicePrice(
  service: AgencyServiceItem | undefined,
  orderDate?: string | null,
  orderCurrency?: string | null,
) {
  if (!service) return null;
  const effectivePrice = resolveAgencyServicePrice(service, orderDate || undefined);
  if (
    effectivePrice &&
    (!orderCurrency ||
      effectivePrice.currency.toUpperCase() === orderCurrency.toUpperCase())
  ) {
    return effectivePrice;
  }
  return (
    listAgencyServicePriceChoices(service, orderDate || undefined).find(
      (price) =>
        (price.id || price.is_effective) &&
        (!orderCurrency ||
          price.currency.toUpperCase() === orderCurrency.toUpperCase()),
    ) ?? null
  );
}

export function applyAgencyServiceToLeistungForm(
  current: LeistungFormState,
  agencyServiceId: string,
  agencyServices: AgencyServiceItem[],
  estimateLeistungen: Leistung[],
  orderDetail: Pick<OrderDetail, "date_from" | "currency"> | null,
  t: Translations,
  extra: Partial<LeistungFormState> = {},
): LeistungFormState {
  const service = agencyServices.find((item) => item.id === agencyServiceId);
  const selectedPrice = resolveCompatibleAgencyServicePrice(
    service,
    orderDetail?.date_from,
    orderDetail?.currency,
  );
  const tariff = service ? orderServiceTariff(estimateLeistungen, service.id) : null;
  if (tariff) {
    return {
      ...current,
      ...extra,
      agencyServiceId,
      agencyServicePriceVersionId: tariff.priceVersionId,
      description: service
        ? agencyServiceStoredName(service.service_key, service.service_name, t)
        : current.description,
      unitPrice: tariff.unitPrice,
      currency: orderDetail?.currency || current.currency,
      vatRate: tariff.vatRate,
      discountPercent: tariff.discountPercent,
      taxProfileId: tariff.taxProfileId,
    };
  }
  return {
    ...current,
    ...extra,
    agencyServiceId,
    agencyServicePriceVersionId: selectedPrice?.id ?? "",
    description: service
      ? agencyServiceStoredName(service.service_key, service.service_name, t)
      : current.description,
    unitPrice: selectedPrice ? String(selectedPrice.unit_price ?? "") : current.unitPrice,
    currency: selectedPrice?.currency || orderDetail?.currency || current.currency,
    vatRate: selectedPrice ? String(selectedPrice.vat_rate ?? "0") : current.vatRate,
    discountPercent: extra.discountPercent ?? "",
    taxProfileId: extra.taxProfileId ?? "",
  };
}

export function createBlankLeistungFormForOrder(
  orderCurrency?: string | null,
): LeistungFormState {
  return {
    ...blankLeistungForm(),
    currency: orderCurrency || "EUR",
  };
}

export function summarizeServiceGroupMetrics(groups: OrderServiceGroup[]) {
  let participants = 0;
  let generated = 0;
  for (const group of groups) {
    participants += group.participants?.length ?? 0;
    generated += group.generated_line_count ?? 0;
  }
  return {
    total: groups.length,
    participants,
    generated,
  };
}

export function summarizeExternalInvoiceMetrics(
  invoices: ExternalInvoice[] | undefined,
) {
  let total = 0;
  let overdue = 0;
  let paid = 0;
  let gross = 0;
  let receivable = 0;
  let allocated = 0;
  let liability = 0;
  if (invoices) {
    for (const item of invoices) {
      if (item.status === "cancelled") continue;
      total += 1;
      if (item.status === "overdue") overdue += 1;
      else if (item.status === "paid") paid += 1;
      gross += numberFromUnknown(item.amount_gross) ?? 0;
      receivable += numberFromUnknown(item.remaining_receivable_gross) ?? 0;
      allocated += numberFromUnknown(item.allocated_receivable_gross) ?? 0;
      liability += numberFromUnknown(item.provider_liability_gross) ?? 0;
    }
  }
  return {
    total,
    overdue,
    paid,
    gross,
    receivable,
    allocated,
    liability,
  };
}

export type ExternalInvoiceMetrics = ReturnType<typeof summarizeExternalInvoiceMetrics>;

export type WorkflowChecklistGroup = {
  key: string;
  label: string;
  items: WorkflowChecklistItem[];
};

export function buildWorkflowChecklistGroups(
  items: WorkflowChecklistItem[],
  workflowGroupLabels: Record<string, string>,
  workflowChecklistLabel: (
    key: string,
    labels: Partial<Record<string, string>>,
    t: Translations,
  ) => string,
  t: Translations,
): WorkflowChecklistGroup[] {
  const grouped = new Map<string, WorkflowChecklistItem[]>();
  for (const item of items) {
    const current = grouped.get(item.checklist_key) ?? [];
    current.push(item);
    grouped.set(item.checklist_key, current);
  }
  return Array.from(grouped.entries()).map(([key, groupItems]) => ({
    key,
    label: workflowChecklistLabel(key, workflowGroupLabels, t),
    items: groupItems,
  }));
}

export function summarizeWorkflowMetrics(
  items: WorkflowChecklistItem[],
  nowMs: number,
) {
  const ownerKeys = new Set<string>();
  let overdue = 0;

  for (const item of items) {
    if (item.is_completed) continue;
    ownerKeys.add(item.owner_user_id ?? item.owner_role);

    if (!item.due_date) continue;
    const dueTime = Date.parse(item.due_date);
    if (Number.isFinite(dueTime) && dueTime < nowMs) {
      overdue += 1;
    }
  }

  return {
    total: items.length,
    owners: ownerKeys.size,
    overdue,
  };
}

export function buildCompleteOrderBillingWarnings(
  billingClosureReasons: string[] | null | undefined,
  awaitingApproval: number,
  lang: Lang,
  localizedBlockingReason: (reason: string) => string,
): string[] {
  return [
    ...(billingClosureReasons ?? []).map(localizedBlockingReason),
    ...(awaitingApproval > 0
      ? [
          lang === "de"
            ? `Erbracht, aber noch nicht freigegeben: ${awaitingApproval}.`
            : `Оказано, но ещё не утверждено: ${awaitingApproval}.`,
        ]
      : []),
  ];
}

export function buildOrderWorkspaceHref(
  orderId: string,
  context: {
    filters: Pick<
      OrdersFilters,
      "patientId" | "providerId" | "doctorId" | "providerTaxonomyNodeId"
    >;
    patientContextId: string;
    searchParams: URLSearchParams;
  },
  section: OrderSectionKey = DEFAULT_ORDER_SECTION,
  patientIdOverride = "",
  agencyServiceId = "",
  options?: { sub?: string | null; step?: OrderPlanningStep | null },
) {
  const params = new URLSearchParams();
  const patientId =
    patientIdOverride || context.filters.patientId || context.patientContextId;
  const providerId =
    context.filters.providerId || context.searchParams.get("provider") || "";
  const doctorId =
    context.filters.doctorId || context.searchParams.get("doctor") || "";
  const taxonomyNodeId =
    context.filters.providerTaxonomyNodeId ||
    context.searchParams.get("taxonomy") ||
    "";

  if (patientId) params.set("patient", patientId);
  if (taxonomyNodeId) params.set("taxonomy", taxonomyNodeId);
  if (providerId) params.set("provider", providerId);
  if (doctorId) params.set("doctor", doctorId);
  if (agencyServiceId) params.set("add_service", agencyServiceId);
  if (section !== DEFAULT_ORDER_SECTION) params.set("section", section);
  if (options?.sub) params.set("sub", options.sub);
  if (section === "planning" && options?.step && options.step !== "appointments") {
    params.set("step", options.step);
  }

  const query = params.toString();
  return query ? `/orders/${orderId}?${query}` : `/orders/${orderId}`;
}

export function buildProviderLiabilityFromExternalInvoice(
  orderDetail: OrderDetail,
  invoice: ExternalInvoice,
): CompanyProviderLiability {
  return {
    id: invoice.id,
    external_invoice_number: invoice.external_invoice_number,
    source_document_id: invoice.source_document_id ?? null,
    source_document_name: null,
    invoice_date: invoice.invoice_date,
    due_date: invoice.due_date,
    status: invoice.status,
    paid_by: invoice.paid_by,
    liability_kind:
      invoice.status === "expected"
        ? "expected"
        : invoice.status === "paid"
          ? "settled"
          : "payable",
    amount_gross: String(invoice.amount_gross ?? "0"),
    company_paid_gross: String(invoice.company_paid_gross ?? "0"),
    remaining_gross: String(
      invoice.provider_liability_gross ?? invoice.amount_gross ?? "0",
    ),
    settlement_status: invoice.provider_settlement_status ?? "unpaid",
    latest_payment_on: invoice.paid_at ? String(invoice.paid_at).slice(0, 10) : null,
    payment_count: 0,
    order_id: orderDetail.id,
    order_number: orderDetail.order_number,
    patient_id: orderDetail.patient_id,
    patient_pid: orderDetail.patient_pid ?? null,
    patient_name: orderDetail.patient_name || "",
    provider_id: invoice.provider_id,
    provider_name: invoice.provider_name,
    updated_at: invoice.updated_at,
  };
}
