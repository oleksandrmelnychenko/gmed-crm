import { beforeEach, describe, expect, it, vi } from "vitest";

import { apiFetch } from "@/lib/api";

import {
  deliverOrderLeistung,
  fetchOrderOpenConciergeServices,
  fetchOrderWorkflowChecklist,
  fetchOrderWorkspace,
  fetchPatientAssignments,
  normalizeOrderAmendment,
  orderGroupCandidates,
  normalizeOrderGroup,
  normalizePatientOrderRecheck,
} from "./order-api";

vi.mock("@/lib/api", () => ({
  apiFetch: vi.fn(),
}));

const apiFetchMock = vi.mocked(apiFetch);

describe("fetchOrderWorkspace", () => {
  beforeEach(() => {
    apiFetchMock.mockReset();
    apiFetchMock.mockImplementation(async (path: string) => {
      if (path === "/orders/order-1") return { id: "order-1", patient_id: "patient-1" };
      if (path.endsWith("/workflow-checklist")) return { items: [] };
      return [];
    });
  });

  it("loads the order checklist and its owner choice for full order readers", async () => {
    const workspace = await fetchOrderWorkspace("order-1");
    const paths = apiFetchMock.mock.calls.map(([path]) => path);
    expect(paths).toContain("/orders/order-1/workflow-checklist");
    expect(paths).toContain("/patients/patient-1/assignments");
    expect(workspace.workflow).toEqual({ items: [] });
  });

  it("does not request the order pipeline for order-part readers (concierge, team lead)", async () => {
    const workspace = await fetchOrderWorkspace("order-1", { readsOnlyOrderPart: true });
    const paths = apiFetchMock.mock.calls.map(([path]) => path);
    expect(paths).not.toContain("/orders/order-1/workflow-checklist");
    expect(paths).not.toContain("/patients/patient-1/assignments");
    expect(workspace.workflow).toBeNull();
    expect(workspace.assignments).toEqual([]);
    expect(workspace.detail.id).toBe("order-1");
  });

  it("defers workflow checklist and assignments when opted out for inactive sections", async () => {
    const workspace = await fetchOrderWorkspace("order-1", {
      includeWorkflow: false,
      includeAssignments: false,
    });
    const paths = apiFetchMock.mock.calls.map(([path]) => path);
    expect(paths).toContain("/orders/order-1");
    expect(paths).toContain("/documents?order_id=order-1");
    expect(paths).not.toContain("/orders/order-1/workflow-checklist");
    expect(paths).not.toContain("/patients/patient-1/assignments");
    expect(workspace.workflow).toBeNull();
    expect(workspace.assignments).toEqual([]);
  });

  it("starts assignments in parallel with detail when knownPatientId is provided", async () => {
    let resolveDetail!: (value: unknown) => void;
    const detailPromise = new Promise((resolve) => {
      resolveDetail = resolve;
    });
    apiFetchMock.mockImplementation((path: string) => {
      if (path === "/orders/order-1") return detailPromise;
      if (path.endsWith("/workflow-checklist")) return Promise.resolve({ items: [] });
      return Promise.resolve([]);
    });

    const workspacePromise = fetchOrderWorkspace("order-1", {
      knownPatientId: "patient-1",
    });

    // Assignments must already be requested before /orders/order-1 resolves (no waterfall).
    const requestedBeforeDetail = apiFetchMock.mock.calls.map(([path]) => path);
    expect(requestedBeforeDetail).toContain("/orders/order-1");
    expect(requestedBeforeDetail).toContain("/documents?order_id=order-1");
    expect(requestedBeforeDetail).toContain("/orders/order-1/workflow-checklist");
    expect(requestedBeforeDetail).toContain("/patients/patient-1/assignments");

    resolveDetail({ id: "order-1", patient_id: "patient-1" });
    const workspace = await workspacePromise;
    expect(workspace.detail.id).toBe("order-1");
    expect(
      apiFetchMock.mock.calls.filter(([path]) => path === "/patients/patient-1/assignments"),
    ).toHaveLength(1);
  });

  it("supports standalone workflow checklist and assignment fetches with AbortSignal", async () => {
    const controller = new AbortController();
    await fetchOrderWorkflowChecklist("order-1", controller.signal);
    await fetchPatientAssignments("patient-1", controller.signal);
    expect(apiFetchMock).toHaveBeenCalledWith("/orders/order-1/workflow-checklist", {
      signal: controller.signal,
    });
    expect(apiFetchMock).toHaveBeenCalledWith("/patients/patient-1/assignments", {
      signal: controller.signal,
    });
  });
});

describe("deliverOrderLeistung", () => {
  beforeEach(() => {
    apiFetchMock.mockReset().mockResolvedValue({ ok: true });
  });

  it("supports legacy service_date, empty body, and split deliveries payload", async () => {
    await deliverOrderLeistung("order-1", "line-1", "2026-12-01");
    expect(apiFetchMock).toHaveBeenLastCalledWith("/orders/order-1/leistungen/line-1/deliver", {
      method: "POST",
      body: JSON.stringify({ service_date: "2026-12-01" }),
    });

    await deliverOrderLeistung("order-1", "line-1", {
      deliveries: [
        { service_date: "2026-12-01", quantity: "4" },
        { service_date: "2026-12-04", quantity: "2" },
      ],
      close_remainder: false,
    });
    expect(apiFetchMock).toHaveBeenLastCalledWith("/orders/order-1/leistungen/line-1/deliver", {
      method: "POST",
      body: JSON.stringify({
        deliveries: [
          { service_date: "2026-12-01", quantity: "4" },
          { service_date: "2026-12-04", quantity: "2" },
        ],
        close_remainder: false,
      }),
    });

    await deliverOrderLeistung("order-1", "line-1");
    expect(apiFetchMock).toHaveBeenLastCalledWith("/orders/order-1/leistungen/line-1/deliver", {
      method: "POST",
    });
  });
});

describe("fetchOrderOpenConciergeServices (QA final-A F4)", () => {
  beforeEach(() => {
    apiFetchMock.mockReset();
  });

  it("names the open bookings of the order with their Berlin date", async () => {
    apiFetchMock.mockResolvedValue([
      { title: "Abendessen Restaurant", status: "confirmed", starts_at: "2026-12-02T18:30:00Z" },
      { title: "Transfer Flughafen", status: "completed", starts_at: "2026-11-13T06:00:00Z" },
      { title: "Theater", status: "cancelled", starts_at: null },
      { title: "Hotel", status: "planned", starts_at: null },
    ]);
    const open = await fetchOrderOpenConciergeServices("order 1");
    expect(apiFetchMock).toHaveBeenCalledWith("/concierge-services?order_id=order%201");
    expect(open).toEqual(["Abendessen Restaurant (02.12.2026)", "Hotel"]);
  });
});

describe("normalizePatientOrderRecheck", () => {
  it("defaults partial re-check payloads to render-safe arrays and objects", () => {
    const value = normalizePatientOrderRecheck({
      requires_recheck: true,
      can_create_order: false,
      confidentiality_release_ready: true,
      blocking_reasons: null,
      document_alerts: null,
    });

    expect(value.requires_recheck).toBe(true);
    expect(value.can_create_order).toBe(false);
    expect(value.confidentiality_release_ready).toBe(true);
    expect(value.checks).toEqual([]);
    expect(value.base_data_missing_fields).toEqual([]);
    expect(value.blocking_reasons).toEqual([]);
    expect(value.document_alerts).toEqual({
      missing_documents: [],
      missing_count: 0,
      out_of_sync: false,
      stored_document_pack_complete: undefined,
    });
    expect(value.latest_framework_contract).toBeNull();
  });

  it("normalizes nested debt workflow values without trusting API shape", () => {
    const value = normalizePatientOrderRecheck({
      requires_recheck: true,
      debt_management: {
        blocking: true,
        overdue_invoice_count: 2,
        outstanding_balance: "42.50",
        latest_workflow: {
          order_number: "ORD-1",
          blocking: true,
          overdue_invoice_count: 2,
        },
      },
      checks: [{ key: "identity", passed: true }],
    });

    expect(value.debt_management?.blocking).toBe(true);
    expect(value.debt_management?.latest_workflow?.order_number).toBe("ORD-1");
    expect(value.debt_management?.latest_workflow?.outstanding_balance).toBe("0");
    expect(value.checks[0]).toEqual({
      key: "identity",
      label: "",
      passed: true,
      blocking_for: "",
      status: "unknown",
      expiry: null,
      days_until_expiry: null,
    });
  });
});

describe("normalizeOrderGroup", () => {
  it("fills a render-safe head + subs from a full payload", () => {
    const group = normalizeOrderGroup({
      head: {
        id: "head-1",
        order_number: "A-1",
        patient_id: "father",
        order_role: "main",
        status: "active",
        total_estimated: "1000",
        currency: "EUR",
        payer_patient_relation_id: "rel-1",
        payer_contact_name: "Vater",
        payer_contact_email: "payer@example.test",
        payer_contact_phone: "+49 30 123",
        payer_contact_relationship: "father",
        payer_notes: "Pays for both children",
        payer_contact_is_organisation: false,
      },
      subs: [
        { id: "sub-1", order_number: "A-2", patient_id: "child", status: "active", total_estimated: "300" },
      ],
      covered_patient_ids: ["father", "child"],
      rollup_total_estimated: "1300",
    });

    expect(group.head.order_role).toBe("main");
    expect(group.head.payer_contact_name).toBe("Vater");
    expect(group.head.payer_contact_email).toBe("payer@example.test");
    expect(group.head.payer_contact_phone).toBe("+49 30 123");
    expect(group.head.payer_contact_relationship).toBe("father");
    expect(group.head.payer_notes).toBe("Pays for both children");
    expect(group.head.payer_contact_is_organisation).toBe(false);
    expect(group.subs).toHaveLength(1);
    expect(group.subs[0].order_number).toBe("A-2");
    expect(group.covered_patient_ids).toEqual(["father", "child"]);
    expect(group.rollup_total_estimated).toBe("1300");
  });

  it("defaults a partial/garbage payload without throwing", () => {
    const group = normalizeOrderGroup({ head: null, subs: null, covered_patient_ids: null, rollup_total_estimated: null });

    expect(group.head.order_role).toBe("standalone");
    expect(group.head.currency).toBe("EUR");
    expect(group.head.total_estimated).toBeNull();
    expect(group.head.payer_contact_name).toBeNull();
    expect(group.head.payer_contact_email).toBeNull();
    expect(group.head.payer_contact_phone).toBeNull();
    expect(group.head.payer_contact_relationship).toBeNull();
    expect(group.head.payer_notes).toBeNull();
    expect(group.head.payer_contact_is_organisation).toBeNull();
    expect(group.subs).toEqual([]);
    expect(group.covered_patient_ids).toEqual([]);
    expect(group.rollup_total_estimated).toBeNull();
  });
});

describe("normalizePatientOrderRecheck passport (#6)", () => {
  it("carries passport status + expiry through the payload and the check", () => {
    const value = normalizePatientOrderRecheck({
      requires_recheck: true,
      can_create_order: true,
      passport_status: "expiring",
      passport_expiring: true,
      passport_expired: false,
      passport_expiry: "2026-08-01",
      passport_days_until_expiry: 23,
      checks: [
        {
          key: "passport_valid",
          label: "Passport not expired",
          passed: true,
          blocking_for: "none",
          status: "expiring",
          expiry: "2026-08-01",
          days_until_expiry: 23,
        },
      ],
    });

    expect(value.passport_status).toBe("expiring");
    expect(value.passport_expiring).toBe(true);
    expect(value.passport_expiry).toBe("2026-08-01");
    expect(value.passport_days_until_expiry).toBe(23);
    const check = value.checks.find((entry) => entry.key === "passport_valid");
    expect(check?.status).toBe("expiring");
    expect(check?.expiry).toBe("2026-08-01");
    expect(check?.days_until_expiry).toBe(23);
    expect(check?.blocking_for).toBe("none");
  });

  it("defaults an unknown/absent passport safely", () => {
    const value = normalizePatientOrderRecheck({ requires_recheck: false, checks: [] });

    expect(value.passport_status).toBe("unknown");
    expect(value.passport_expiring).toBe(false);
    expect(value.passport_expired).toBe(false);
    expect(value.passport_expiry).toBeNull();
    expect(value.passport_days_until_expiry).toBeNull();
  });
});

describe("normalizeOrderAmendment (#10)", () => {
  it("fills a render-safe amendment from a full payload", () => {
    const amendment = normalizeOrderAmendment({
      id: "amd-1",
      order_id: "ord-1",
      delta_amount: "150",
      currency: "EUR",
      agreed_note: "3 extra hours agreed",
      status: "pending",
      requested_by: "user-1",
      decided_by: null,
      decided_at: null,
      decision_note: null,
      created_at: "2026-07-09T10:00:00Z",
    });

    expect(amendment.delta_amount).toBe("150");
    expect(amendment.status).toBe("pending");
    expect(amendment.decided_by).toBeNull();
    expect(amendment.agreed_note).toBe("3 extra hours agreed");
  });

  it("defaults a garbage payload", () => {
    const amendment = normalizeOrderAmendment(null);

    expect(amendment.delta_amount).toBe("0");
    expect(amendment.currency).toBe("EUR");
    expect(amendment.status).toBe("pending");
    expect(amendment.decided_at).toBeNull();
    expect(amendment.vat_treatment).toBeNull();
    expect(amendment.order_leistung_id).toBeNull();
    expect(amendment.billable).toBe(false);
  });

  it("keeps the VAT treatment and the billing line of an approved amendment", () => {
    const amendment = normalizeOrderAmendment({
      id: "amd-2",
      status: "approved",
      delta_amount: "150",
      vat_treatment: "standard_vat",
      vat_rate: "19",
      is_cost_passthrough: false,
      order_leistung_id: "line-1",
      order_leistung_status: "approved",
      billable: false,
    });

    expect(amendment.vat_treatment).toBe("standard_vat");
    expect(amendment.vat_rate).toBe("19");
    expect(amendment.order_leistung_id).toBe("line-1");
    expect(amendment.billable).toBe(false);
    expect(normalizeOrderAmendment({ vat_treatment: "bogus" }).vat_treatment).toBeNull();
  });
});

describe("orderGroupCandidates", () => {
  const order = (id: string) => ({
    id,
    order_number: id,
    patient_id: "p",
    patient_name: "P",
    patient_pid: "PID",
    phase: "discovery",
    status: "active",
    created_at: "2026-07-09",
  });

  it("excludes the head and its current subs, keeps the rest", () => {
    const candidates = orderGroupCandidates(
      [order("head"), order("sub-1"), order("free-1"), order("free-2")],
      "head",
      ["sub-1"],
    );
    expect(candidates.map((o) => o.id)).toEqual(["free-1", "free-2"]);
  });

  it("returns everything when nothing is excluded yet", () => {
    const candidates = orderGroupCandidates([order("a"), order("b")], "head", []);
    expect(candidates.map((o) => o.id)).toEqual(["a", "b"]);
  });
});
