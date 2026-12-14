import { describe, expect, it } from "vitest";

import { t } from "@/lib/i18n";

import {
  DEFAULT_EXECUTION_FORM,
  DEFAULT_FILTERS,
  DEFAULT_FOLLOWUP_FORM,
  DEFAULT_PLANNING_FORM,
  DEFAULT_PROCESS_GATE_FORM,
} from "./order-model";
import {
  createOrderUiTextFormatter,
  ordersPageReducer,
  summarizeExternalInvoiceMetrics,
  summarizeServiceGroupMetrics,
  type OrdersPageState,
} from "./orders-page-helpers";

function makeOrdersPageState(): OrdersPageState {
  return {
    filters: DEFAULT_FILTERS,
    orders: [],
    loading: false,
    listError: null,
    reloadNonce: 0,
    patients: [],
    providers: [],
    taxonomyNodes: [],
    providerDoctors: {},
    orderDocuments: [],
    selectedOrderId: null,
    orderDetail: null,
    orderServiceGroups: [],
    serviceGroupPreviews: {},
    serviceGroupsLoading: false,
    serviceGroupsError: null,
    generatingServiceGroupId: null,
    workflowChecklist: null,
    workflowAssignments: [],
    detailLoading: false,
    detailError: null,
    phaseSaving: false,
    phaseError: null,
    approvingLeistungId: null,
    workflowBusy: false,
    processGateBusy: false,
    processGateError: null,
    processGateForm: DEFAULT_PROCESS_GATE_FORM,
    debtQueue: [],
    debtQueueLoading: false,
    debtQueueError: null,
    planningBusy: false,
    planningError: null,
    planningForm: DEFAULT_PLANNING_FORM,
    executionBusy: false,
    executionError: null,
    executionForm: DEFAULT_EXECUTION_FORM,
    followupBusy: false,
    followupError: null,
    followupForm: DEFAULT_FOLLOWUP_FORM,
    externalInvoiceUpdatingId: null,
  };
}

describe("ordersPageReducer", () => {
  it("preserves state reference when patch produces no changes", () => {
    const initial = makeOrdersPageState();

    const same = ordersPageReducer(initial, {
      selectedOrderId: initial.selectedOrderId,
      loading: initial.loading,
      reloadNonce: initial.reloadNonce,
    });
    expect(same).toBe(initial);

    const sameViaFn = ordersPageReducer(initial, () => ({
      listError: initial.listError,
    }));
    expect(sameViaFn).toBe(initial);
  });

  it("returns a new state object when at least one field changes", () => {
    const initial = makeOrdersPageState();

    const updated = ordersPageReducer(initial, { selectedOrderId: "order-42" });
    expect(updated).not.toBe(initial);
    expect(updated.selectedOrderId).toBe("order-42");
  });
});

describe("single-pass order metrics", () => {
  it("summarizes non-cancelled external invoice metrics accurately in a single pass", () => {
    const metrics = summarizeExternalInvoiceMetrics([
      {
        id: "1",
        status: "overdue",
        amount_gross: "100.00",
        remaining_receivable_gross: "40.00",
        allocated_receivable_gross: "60.00",
        provider_liability_gross: "100.00",
      },
      {
        id: "2",
        status: "paid",
        amount_gross: "250.50",
        remaining_receivable_gross: "0",
        allocated_receivable_gross: "250.50",
        provider_liability_gross: "0",
      },
      {
        id: "3",
        status: "cancelled",
        amount_gross: "500.00",
        remaining_receivable_gross: "500.00",
        allocated_receivable_gross: "0",
        provider_liability_gross: "500.00",
      },
    ] as Parameters<typeof summarizeExternalInvoiceMetrics>[0]);

    expect(metrics).toEqual({
      total: 2,
      overdue: 1,
      paid: 1,
      gross: 350.5,
      receivable: 40,
      allocated: 310.5,
      liability: 100,
    });
  });

  it("summarizes service group metrics accurately in a single pass", () => {
    const metrics = summarizeServiceGroupMetrics([
      { id: "g1", participants: [{ id: "p1" }, { id: "p2" }], generated_line_count: 3 },
      { id: "g2", participants: [{ id: "p3" }], generated_line_count: 1 },
    ] as Parameters<typeof summarizeServiceGroupMetrics>[0]);

    expect(metrics).toEqual({ total: 2, participants: 3, generated: 4 });
  });
});

describe("createOrderUiTextFormatter", () => {
  it("formats pluralized keys using cached Intl.PluralRules without throwing", () => {
    const formatDe = createOrderUiTextFormatter("de", t("de"));
    const formatRu = createOrderUiTextFormatter("ru", t("ru"));
    expect(typeof formatDe("orders_punkte", { count: 2 })).toBe("string");
    expect(typeof formatRu("orders_punkte", { count: 5 })).toBe("string");
  });
});
