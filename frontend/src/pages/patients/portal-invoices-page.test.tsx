import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

const overlayImports = vi.hoisted(() => ({
  detailSheetLoaded: 0,
  paymentProofLoaded: 0,
  rechartsLoaded: 0,
}));

vi.mock("recharts", () => {
  overlayImports.rechartsLoaded += 1;
  return {};
});

vi.mock("./ui/sections/portal-invoice-detail-sheet", () => {
  overlayImports.detailSheetLoaded += 1;
  return {
    PortalInvoiceDetailSheet: () => <div data-testid="mock-detail-sheet" />,
  };
});

vi.mock("./ui/sections/portal-invoice-payment-proof-dialog", () => {
  overlayImports.paymentProofLoaded += 1;
  return {
    PortalInvoicePaymentProofDialog: () => <div data-testid="mock-proof-dialog" />,
  };
});

vi.mock("@/lib/realtime", () => ({
  useRealtimeSubscription: () => {},
}));

vi.mock("@/components/staff-link", () => ({
  StaffLink: ({ to, children, className }: { to: string; children?: React.ReactNode; className?: string }) => (
    <a href={to} className={className}>{children}</a>
  ),
}));

import {
  fetchPortalInvoiceDetailBundle,
  runWithFinally,
} from "./data/portal-api";
import { portalInvoicesText } from "./model/portal-invoices-model";
import type { PortalInvoiceItem } from "./model/portal-shared";
import { PatientInvoicesPage } from "./portal-invoices-page";
import { PortalVitalsTrends } from "./ui/portal-vitals-trends";
import { PortalInvoiceListSection } from "./ui/sections/portal-invoice-list-section";

function makeInvoice(overrides: Partial<PortalInvoiceItem> = {}): PortalInvoiceItem {
  return {
    id: "inv-1",
    currency: "EUR",
    quote_id: null,
    quote_number: null,
    order_id: "ord-1",
    order_number: "ORD-2026-001",
    patient_id: "pat-1",
    invoice_number: "RE-2026-001",
    invoice_type: "final",
    status: "sent",
    issued_at: "2026-12-01T10:00:00Z",
    due_date: "2026-12-15",
    total_net: "100.00",
    total_vat: "19.00",
    total_gross: "119.00",
    paid_amount: "0.00",
    balance_due: "119.00",
    amount_to_pay: "119.00",
    paid_at: null,
    notes: null,
    created_at: "2026-12-01T10:00:00Z",
    updated_at: "2026-12-01T10:00:00Z",
    online_payment_available: true,
    portal_visibility: {
      visible_to_patient: true,
      amounts_visible_to_patient: true,
      line_items_visible_to_patient: true,
      pdf_visible_to_patient: true,
      redaction_reason: null,
    },
    ...overrides,
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("PatientInvoicesPage optimizations", () => {
  beforeEach(() => {
    overlayImports.detailSheetLoaded = 0;
    overlayImports.paymentProofLoaded = 0;
    overlayImports.rechartsLoaded = 0;
  });

  it("does not eagerly load closed detail sheet or payment proof dialog on initial render", () => {
    const html = renderToStaticMarkup(<PatientInvoicesPage />);
    expect(html).not.toContain("mock-detail-sheet");
    expect(html).not.toContain("mock-proof-dialog");
    expect(overlayImports.detailSheetLoaded).toBe(0);
    expect(overlayImports.paymentProofLoaded).toBe(0);
  });

  it("renders mobile invoice cards with a semantic button inside article instead of role=button on article", () => {
    const invoice = makeInvoice();
    const html = renderToStaticMarkup(
      <PortalInvoiceListSection
        invoices={[invoice]}
        selectedInvoiceId=""
        payBusyId=""
        copy={portalInvoicesText("de")}
        onSelectInvoice={() => {}}
        onPayOnline={() => {}}
      />,
    );

    expect(html).toContain("<article");
    expect(html).not.toContain('role="button"');
    expect(html).toContain('data-testid="portal-invoice-pay-online"');
  });

  it("starts detail, credit notes, payments, refunds, and dunning requests in parallel when list visibility is known", async () => {
    const detailGate = deferred<PortalInvoiceItem>();
    const invoice = makeInvoice();
    const controller = new AbortController();

    const fetchDetail = vi.fn(() => detailGate.promise);
    const fetchCreditNotes = vi.fn(async () => ({ items: [] }));
    const fetchPayments = vi.fn(async () => ({ items: [] }));
    const fetchRefunds = vi.fn(async () => ({ items: [] }));
    const fetchDunningLetters = vi.fn(async () => ({ items: [] }));

    const pending = fetchPortalInvoiceDetailBundle(invoice.id, {
      knownInvoice: invoice,
      signal: controller.signal,
      loaders: {
        fetchDetail,
        fetchCreditNotes,
        fetchPayments,
        fetchRefunds,
        fetchDunningLetters,
      },
    });

    // All 5 requests fire immediately before detail resolves (no 2-RTT waterfall).
    expect(fetchDetail).toHaveBeenCalledTimes(1);
    expect(fetchCreditNotes).toHaveBeenCalledTimes(1);
    expect(fetchPayments).toHaveBeenCalledTimes(1);
    expect(fetchRefunds).toHaveBeenCalledTimes(1);
    expect(fetchDunningLetters).toHaveBeenCalledTimes(1);
    expect(fetchDetail).toHaveBeenCalledWith(invoice.id, { signal: controller.signal });
    expect(fetchCreditNotes).toHaveBeenCalledWith(invoice.id, { signal: controller.signal });

    detailGate.resolve(invoice);
    const bundle = await pending;
    expect(bundle.invoice.id).toBe(invoice.id);
    expect(bundle.payments).toEqual([]);
    expect(bundle.creditNotes).toEqual([]);
    expect(bundle.refunds).toEqual([]);
    expect(bundle.dunningLetters).toEqual([]);
  });

  it("still fetches credit notes in parallel when knownInvoice is absent and skips hidden resources", async () => {
    const detailGate = deferred<PortalInvoiceItem>();
    const hiddenInvoice = makeInvoice({
      portal_visibility: {
        visible_to_patient: true,
        amounts_visible_to_patient: false,
        line_items_visible_to_patient: false,
        pdf_visible_to_patient: false,
        redaction_reason: "third_party",
      },
    });

    const fetchDetail = vi.fn(() => detailGate.promise);
    const fetchCreditNotes = vi.fn(async () => ({ items: [] }));
    const fetchPayments = vi.fn(async () => ({ items: [] }));
    const fetchRefunds = vi.fn(async () => ({ items: [] }));
    const fetchDunningLetters = vi.fn(async () => ({ items: [] }));

    const pending = fetchPortalInvoiceDetailBundle(hiddenInvoice.id, {
      knownInvoice: null,
      loaders: {
        fetchDetail,
        fetchCreditNotes,
        fetchPayments,
        fetchRefunds,
        fetchDunningLetters,
      },
    });

    expect(fetchDetail).toHaveBeenCalledTimes(1);
    expect(fetchCreditNotes).toHaveBeenCalledTimes(1);
    expect(fetchPayments).not.toHaveBeenCalled();
    expect(fetchRefunds).not.toHaveBeenCalled();
    expect(fetchDunningLetters).not.toHaveBeenCalled();

    detailGate.resolve(hiddenInvoice);
    const bundle = await pending;
    expect(bundle.invoice.id).toBe(hiddenInvoice.id);
    expect(fetchPayments).not.toHaveBeenCalled();
    expect(fetchRefunds).not.toHaveBeenCalled();
    expect(fetchDunningLetters).not.toHaveBeenCalled();
  });

  it("safely discards rejected speculative requests if detail visibility turns out hidden", async () => {
    const knownInvoice = makeInvoice();
    const detailInvoice = makeInvoice({
      portal_visibility: {
        visible_to_patient: true,
        amounts_visible_to_patient: false,
        line_items_visible_to_patient: true,
        pdf_visible_to_patient: false,
        redaction_reason: "restricted",
      },
    });

    const bundle = await fetchPortalInvoiceDetailBundle(knownInvoice.id, {
      knownInvoice,
      loaders: {
        fetchDetail: async () => detailInvoice,
        fetchCreditNotes: async () => ({ items: [] }),
        fetchPayments: async () => {
          throw new Error("403 forbidden");
        },
        fetchRefunds: async () => {
          throw new Error("403 forbidden");
        },
        fetchDunningLetters: async () => {
          throw new Error("403 forbidden");
        },
      },
    });

    expect(bundle.invoice).toBe(detailInvoice);
    expect(bundle.payments).toEqual([]);
    expect(bundle.refunds).toEqual([]);
    expect(bundle.dunningLetters).toEqual([]);
  });
});

describe("runWithFinally helper", () => {
  it("runs cleanup on both success and failure while preserving outcomes", async () => {
    const events: string[] = [];
    const value = await runWithFinally(
      async () => {
        events.push("task");
        return 42;
      },
      () => {
        events.push("finally");
      },
    );
    expect(value).toBe(42);
    expect(events).toEqual(["task", "finally"]);

    const failureEvents: string[] = [];
    await expect(
      runWithFinally(
        async () => {
          failureEvents.push("task");
          throw new Error("boom");
        },
        () => {
          failureEvents.push("finally");
        },
      ),
    ).rejects.toThrow("boom");
    expect(failureEvents).toEqual(["task", "finally"]);
  });
});

describe("PortalVitalsTrends dynamic Recharts loading", () => {
  beforeEach(() => {
    overlayImports.rechartsLoaded = 0;
  });

  it("returns empty markup for empty vitals and does not eagerly import recharts", () => {
    const emptyHtml = renderToStaticMarkup(<PortalVitalsTrends points={[]} />);
    expect(emptyHtml).toBe("");
    expect(overlayImports.rechartsLoaded).toBe(0);

    const singlePointHtml = renderToStaticMarkup(
      <PortalVitalsTrends
        points={[
          {
            measured_at: "2026-12-01T09:00:00Z",
            weight_kg: 72.5,
            bmi: null,
            bp_systolic: null,
            bp_diastolic: null,
            heart_rate: null,
            temperature_c: null,
            oxygen_saturation: null,
          },
        ]}
      />,
    );
    expect(singlePointHtml).toContain("72");
    expect(overlayImports.rechartsLoaded).toBe(0);
  });
});
