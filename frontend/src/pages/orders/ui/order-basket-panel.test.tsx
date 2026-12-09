import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { BasketItem, OrderBasket } from "../model/order-basket";
import {
  BasketConciergeRows,
  BasketInvoiceColumns,
  BasketItemDialog,
  BasketTable,
  IssueBasketInvoiceDialog,
  OUTLAY_RECEIPT_ACCEPT,
  OUTLAY_RECEIPT_MAX_BYTES,
  RemoveBasketItemDialog,
  basketItemFormProblems,
} from "./order-basket-panel";

const state = vi.hoisted(() => ({
  removeItem: vi.fn(),
  updateItem: vi.fn(),
  addItem: vi.fn(),
  toastSuccess: vi.fn(),
  buttons: new Map<string, () => void>(),
  inputOnChange: null as ((value: string) => void) | null,
}));

vi.mock("../data/order-basket-api", () => ({
  addOrderBasketItem: state.addItem,
  createBasketInvoice: vi.fn(),
  createOrderEstimate: vi.fn(),
  fetchOrderBasket: vi.fn(),
  fetchOrderQuotes: vi.fn(),
  removeOrderBasketItem: state.removeItem,
  splitOrderBasketItem: vi.fn(),
  updateOrderBasketItem: state.updateItem,
  uploadOutlayDocument: vi.fn(),
}));

vi.mock("@/components/ui/toast", () => ({
  toast: {
    success: state.toastSuccess,
    error: vi.fn(),
  },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children, ...props }: ComponentProps<"div">) => <div {...props}>{children}</div>,
  DialogDescription: ({ children }: { children?: ReactNode }) => <p>{children}</p>,
  DialogHeader: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  DialogTitle: ({ children }: { children?: ReactNode }) => <h2>{children}</h2>,
  DialogFooter: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
}));

vi.mock("@/components/ui/button", () => ({
  buttonVariants: () => "",
  Button: ({ children, onClick, ...props }: ComponentProps<"button"> & { "data-testid"?: string }) => {
    const key = props["data-testid"];
    if (key && onClick) {
      state.buttons.set(key, () => onClick({} as never));
    }
    return <button {...props}>{children}</button>;
  },
}));

vi.mock("@/components/ui/input", () => ({
  Input: ({ onChange, ...props }: ComponentProps<"input">) => {
    if (onChange) {
      state.inputOnChange = (value: string) => onChange({ target: { value } } as never);
    }
    return <input onChange={onChange} {...props} />;
  },
}));

vi.mock("@/components/staff-link", () => ({
  StaffLink: ({ children, to }: { children?: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

vi.mock("@/components/data-table/data-table-surface", () => ({
  DataTableSurface: ({
    rows,
    columns,
    rowActions,
  }: {
    rows: BasketItem[];
    columns?: Array<{ id: string; render?: (row: BasketItem) => ReactNode }>;
    rowActions?: (row: BasketItem) => ReactNode;
  }) => (
    <div data-testid="mock-data-table">
      {rows.map((row) => (
        <div key={row.id} data-row-id={row.id}>
          <span>{row.description}</span>
          {columns?.filter((column) => column.id === "status").map((column) => (
            <span key={column.id} data-column={column.id}>{column.render?.(row)}</span>
          ))}
          {rowActions?.(row)}
        </div>
      ))}
    </div>
  ),
}));

const tx = (ru: string, de: string) => ru || de;
const money = (value: unknown) => `${Number(value ?? 0).toFixed(2)} €`;

function makeItem(overrides: Partial<BasketItem> = {}): BasketItem {
  return {
    id: "item-1",
    kind: "service",
    source: "basket",
    status: "delivered",
    description: "Beratungsleistungen",
    agency_service_id: "svc-1",
    service_name: "Beratungsleistungen",
    unit_label: "unit",
    service_date: "2026-11-27",
    service_date_to: null,
    quantity: "1.00",
    unit_price: "360.00",
    discount_percent: "0.00",
    vat_rate: "19.00",
    vat_category: "standard",
    net: "360.00",
    vat: "68.40",
    gross: "428.40",
    is_cost_passthrough: false,
    outlay_kind: null,
    invoice_note: null,
    patient_billable: true,
    not_billable_reason: null,
    document_id: null,
    document_name: null,
    external_invoice_id: null,
    added_by: null,
    added_by_name: null,
    performed_by: null,
    performed_by_name: null,
    added_at: null,
    on_invoice: false,
    billed_quantity: "0.00",
    quoted: false,
    editable: true,
    basket_item: true,
    ...overrides,
  };
}

function makeBasket(items: BasketItem[]): OrderBasket {
  const zero = { net: "0.00", vat: "0.00", gross: "0.00" };
  return {
    order_id: "order-1",
    currency: "EUR",
    items,
    staff: [],
    sums: {
      services: zero,
      kostenuebernahme: zero,
      kostenuebernahme_patient_invoice: zero,
      kostenuebernahme_subcontractor: zero,
      internal: zero,
      total_gross: "0.00",
    },
  };
}

describe("OrderBasketPanel removal actions", () => {
  beforeEach(() => {
    state.removeItem.mockReset().mockResolvedValue({ id: "item-1" });
    state.toastSuccess.mockReset();
    state.buttons.clear();
    state.inputOnChange = null;
  });

  it("shows remove button in card view («В счёт») for unbilled basket items (open & non-billable) and hides it for non-basket/invoiced items", () => {
    const removableOpen = makeItem({ id: "open-manual", description: "Manual duplicate" });
    const removableProcessed = makeItem({
      id: "processed-manual",
      description: "Non-billable manual",
      patient_billable: false,
    });
    const plannedOrderLine = makeItem({
      id: "planned-delivered",
      description: "From order plan",
      source: "order",
      basket_item: false,
    });
    const partlyInvoiced = makeItem({
      id: "partly-billed",
      description: "Partly billed",
      on_invoice: true,
      editable: false,
      billed_quantity: "1.00",
      open_quantity: "1.00",
      quantity: "2.00",
    });

    const onRemove = vi.fn();
    const html = renderToStaticMarkup(
      <BasketInvoiceColumns
        basket={makeBasket([removableOpen, removableProcessed, plannedOrderLine, partlyInvoiced])}
        orderId="order-1"
        patientId="patient-1"
        canEdit
        canBill
        lang="ru"
        tx={tx}
        de={false}
        money={money}
        onEdit={() => undefined}
        onRemove={onRemove}
        onChanged={() => undefined}
      />,
    );

    expect(html).toContain('data-testid="basket-remove-item-open-manual"');
    expect(html).toContain('data-testid="basket-remove-item-processed-manual"');
    expect(html).not.toContain('data-testid="basket-remove-item-planned-delivered"');
    expect(html).not.toContain('data-testid="basket-remove-item-partly-billed"');

    state.buttons.get("basket-remove-item-open-manual")?.();
    expect(onRemove).toHaveBeenCalledWith(removableOpen);
  });

  it("names the linked provider of an outlay on its card, not only in the old description (QA T3-05)", () => {
    const outlay = makeItem({
      id: "outlay-provider",
      kind: "kostenuebernahme",
      description: "Kostenübernahme: Apotheke am Markt, Rezept 7",
      is_cost_passthrough: true,
      outlay_kind: "subcontractor",
      provider_id: "prov-2",
      provider_name: "Stadt-Apotheke Nord",
    });
    const unlinked = makeItem({ id: "outlay-free", provider_id: null, provider_name: "Freitext Lieferant" });
    const html = renderToStaticMarkup(
      <BasketInvoiceColumns
        basket={makeBasket([outlay, unlinked])}
        orderId="order-1"
        patientId="patient-1"
        canEdit
        canBill
        lang="ru"
        tx={tx}
        de={false}
        money={money}
        onEdit={() => undefined}
        onRemove={() => undefined}
        onChanged={() => undefined}
      />,
    );

    expect(html).toContain('href="/providers/prov-2"');
    expect(html).toContain("Stadt-Apotheke Nord");
    expect(html).not.toContain("Freitext Lieferant");
  });

  it("reads the reason an item is not billed in the table row, not only on hover (QA T3-14)", () => {
    const kulanz = makeItem({ id: "kulanz", patient_billable: false, not_billable_reason: "Kulanz nach Beschwerde" });
    const html = renderToStaticMarkup(
      <BasketTable items={[kulanz]} tx={tx} de={false} money={money} canEdit onEdit={() => undefined} onRemove={() => undefined} />,
    );

    expect(html).toContain("Не выставляется");
    expect(html).toMatch(/<div[^>]*>Kulanz nach Beschwerde<\/div>/);
  });

  it("shows remove button in table view («Таблица») only for removable unbilled basket items", () => {
    const removable = makeItem({ id: "tbl-manual", description: "Manual service" });
    const nonBasket = makeItem({ id: "tbl-order", source: "order", basket_item: false });
    const onRemove = vi.fn();

    const html = renderToStaticMarkup(
      <BasketTable
        items={[removable, nonBasket]}
        tx={tx}
        de={false}
        money={money}
        canEdit
        onEdit={() => undefined}
        onRemove={onRemove}
      />,
    );

    expect(html).toContain('data-testid="basket-table-remove-item-tbl-manual"');
    expect(html).not.toContain('data-testid="basket-table-remove-item-tbl-order"');

    state.buttons.get("basket-table-remove-item-tbl-manual")?.();
    expect(onRemove).toHaveBeenCalledWith(removable);
  });

  it("renders confirmation dialog details and keeps confirm disabled until a reason is entered", () => {
    const item = makeItem({ id: "dup-1", description: "Organisation der Behandlung", gross: "238.00" });
    const html = renderToStaticMarkup(
      <RemoveBasketItemDialog
        item={item}
        orderId="order-1"
        tx={tx}
        money={money}
        onClose={() => undefined}
        onRemoved={() => undefined}
      />,
    );

    expect(html).toContain('data-testid="remove-basket-item-dialog"');
    expect(html).toContain("Organisation der Behandlung");
    expect(html).toContain("238.00 €");
    expect(html).toContain('data-testid="remove-basket-item-confirm"');
    expect(html).toContain("disabled");
  });

  it("does not send an item while the unit price is negative, and names it (QA T3-01, T3-12)", async () => {
    state.updateItem.mockReset().mockResolvedValue({});
    const render = (unitPrice: string) =>
      renderToStaticMarkup(
        <BasketItemDialog
          mode="service"
          item={makeItem({ unit_price: unitPrice, service_date: "2026-01-05" })}
          basket={makeBasket([])}
          orderId="order-1"
          patientId="patient-1"
          currentUserId="user-1"
          tx={tx}
          de={false}
          onClose={() => undefined}
          onSaved={() => undefined}
        />,
      );
    const saveButton = (html: string) =>
      html.match(/<button[^>]*data-testid="basket-item-save"[^>]*>/)?.[0] ?? "";

    // The button stays enabled: a press names what is wrong instead of a grey button saying nothing.
    const negative = render("-25.00");
    expect(negative).toContain('data-testid="money-input-error"');
    expect(saveButton(negative)).not.toContain("disabled");
    state.buttons.get("basket-item-save")?.();
    await Promise.resolve();
    expect(state.updateItem).not.toHaveBeenCalled();

    // «45,1» read as «45,10» (T3-12).
    expect(render("45.1")).toContain('value="45,10"');
    render("95.00");
    state.buttons.get("basket-item-save")?.();
    await vi.waitFor(() => expect(state.updateItem).toHaveBeenCalledTimes(1));
    expect(state.updateItem.mock.calls[0][2]).toMatchObject({ unit_price: 95 });
  });

  it("shows Concierge receipts and unpriced concierge services read-only (QA T7-19, T7-21)", () => {
    const basket: OrderBasket = {
      ...makeBasket([]),
      concierge_receipts: [
        {
          id: "receipt-1",
          external_invoice_number: "CON-1",
          date: "2026-12-01",
          description: "Apothekengang",
          vendor_name: "Apotheke am Markt",
          amount_gross: "50.00",
          currency: "EUR",
          concierge_service_id: null,
          state: "on_patient_invoice",
          invoice_id: "invoice-1",
          invoice_number: "RE-2026-0042",
          invoice_status: "sent",
        },
      ],
      concierge_awaiting_price: [
        {
          id: "service-1",
          description: "Transfer Hotel",
          service_date: "2026-12-02",
          quantity: "1",
          currency: "EUR",
          performed_by_name: null,
          state: "awaiting_price",
        },
      ],
    };
    const html = renderToStaticMarkup(<BasketConciergeRows basket={basket} tx={tx} de={false} />);

    expect(html).toContain("Apothekengang");
    expect(html).toContain("Apotheke am Markt");
    expect(html).toContain("В счёте пациенту RE-2026-0042");
    expect(html).toContain("Transfer Hotel");
    expect(html).toContain("Ожидает цену от менеджера");
    expect(html).toContain('href="/services?service=service-1"');
    expect(renderToStaticMarkup(<BasketConciergeRows basket={makeBasket([])} tx={tx} de={false} />)).toBe("");
  });

  it("asks before an invoice of the basket is issued, as «Счета пациенту» does (QA T3-04)", () => {
    const onConfirm = vi.fn();
    const html = renderToStaticMarkup(
      <IssueBasketInvoiceDialog gross="428.40" tx={tx} money={money} onClose={() => undefined} onConfirm={onConfirm} />,
    );

    expect(html).toContain('data-testid="basket-issue-invoice-dialog"');
    expect(html).toContain("Выставить счёт");
    expect(html).toContain("Счёту будет присвоен официальный номер");
    expect(html).toContain("428.40 €");
    expect(onConfirm).not.toHaveBeenCalled();
    state.buttons.get("basket-issue-invoice-confirm")?.();
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("outlay dialog accepts PDF, JPG, and PNG receipts and offers optional system provider picker", () => {
    const emptyBasket: OrderBasket = {
      order_id: "order-1",
      currency: "EUR",
      items: [],
      staff: [],
      sums: {
        services: { net: "0.00", vat: "0.00", gross: "0.00" },
        kostenuebernahme: { net: "0.00", vat: "0.00", gross: "0.00" },
        kostenuebernahme_patient_invoice: { net: "0.00", vat: "0.00", gross: "0.00" },
        kostenuebernahme_subcontractor: { net: "0.00", vat: "0.00", gross: "0.00" },
        internal: { net: "0.00", vat: "0.00", gross: "0.00" },
        total_gross: "0.00",
      },
    };
    const html = renderToStaticMarkup(
      <BasketItemDialog
        mode="outlay"
        item={null}
        draft={{
          key: 1,
          description: "Wittelsbacher-Apotheke, Rezept 123",
          amount: "48,50",
          providerId: "prov-pharm-1",
          providerName: "Wittelsbacher-Apotheke",
        }}
        basket={emptyBasket}
        orderId="order-1"
        patientId="patient-1"
        currentUserId="user-1"
        tx={tx}
        de={false}
        onClose={() => undefined}
        onSaved={() => undefined}
      />,
    );

    expect(OUTLAY_RECEIPT_ACCEPT).toContain("application/pdf");
    expect(OUTLAY_RECEIPT_ACCEPT).toContain("image/jpeg");
    expect(OUTLAY_RECEIPT_ACCEPT).toContain("image/png");
    expect(html).toContain("Счёт / чек (PDF, JPG, PNG)");
    expect(html).toContain(`accept="${OUTLAY_RECEIPT_ACCEPT}"`);
    expect(html).toContain('data-testid="basket-outlay-provider"');
    expect(html).toContain("Wittelsbacher-Apotheke");
  });

  it("warns about a day long before the order and still lets it be saved (QA T3-11)", () => {
    const old = makeItem({ service_date: "2019-01-01" });
    const render = (orderCreatedOn: string) =>
      renderToStaticMarkup(
        <BasketItemDialog
          mode="service"
          item={old}
          basket={{ ...makeBasket([old]), order_created_on: orderCreatedOn }}
          orderId="order-1"
          patientId="patient-1"
          currentUserId="user-1"
          tx={tx}
          de={false}
          onClose={() => undefined}
          onSaved={() => undefined}
        />,
      );

    const html = render("2026-12-08");
    expect(html).toContain('data-testid="basket-item-day-before-order"');
    expect(html).toContain("08.12.2026");
    expect(html.match(/<button[^>]*data-testid="basket-item-save"[^>]*>/)?.[0] ?? "").not.toContain("disabled");
    expect(render("2019-01-15")).not.toContain('data-testid="basket-item-day-before-order"');
  });

  it("offers the receipt of a basket outlay while editing, naming the one it has (QA T3-09)", () => {
    const outlay = makeItem({
      id: "outlay-1",
      kind: "kostenuebernahme",
      description: "Kostenübernahme: Apotheke am Markt",
      is_cost_passthrough: true,
      outlay_kind: "subcontractor",
      unit_price: "45.10",
      document_id: "doc-1",
      document_name: "Kassenbon Apotheke",
      document_mime_type: "image/jpeg",
    });
    const html = renderToStaticMarkup(
      <BasketItemDialog
        mode="outlay"
        item={outlay}
        basket={makeBasket([outlay])}
        orderId="order-1"
        patientId="patient-1"
        currentUserId="user-1"
        tx={tx}
        de={false}
        onClose={() => undefined}
        onSaved={() => undefined}
      />,
    );

    expect(html).toContain("Счёт / чек (PDF, JPG, PNG)");
    expect(html).toContain(`accept="${OUTLAY_RECEIPT_ACCEPT}"`);
    expect(html).toContain("Kassenbon Apotheke");
    expect(OUTLAY_RECEIPT_MAX_BYTES).toBe(25 * 1024 * 1024);
  });

  it("blocks fractional quantity on whole-number units with numeric step=1 and RU/DE FieldProblem while keeping Save enabled (QA T3-12, T2-36)", async () => {
    state.updateItem.mockReset().mockResolvedValue({});
    const quantityInput = (html: string) =>
      html.match(/<input[^>]*data-testid="basket-item-quantity"[^>]*>/)?.[0] ?? "";
    const saveButton = (html: string) =>
      html.match(/<button[^>]*data-testid="basket-item-save"[^>]*>/)?.[0] ?? "";

    const renderEdit = (overrides: Partial<BasketItem>, de = false) =>
      renderToStaticMarkup(
        <BasketItemDialog
          mode="service"
          item={makeItem({ service_date: "2026-01-05", ...overrides })}
          basket={makeBasket([])}
          orderId="order-1"
          patientId="patient-1"
          currentUserId="user-1"
          tx={(ru, german) => (de ? german : ru)}
          de={de}
          onClose={() => undefined}
          onSaved={() => undefined}
        />,
      );

    // Whole-number unit ("item" / "Stück") with valid whole quantity.
    const validPiece = renderEdit({ unit_label: "item", quantity: "2.00" }, false);
    expect(quantityInput(validPiece)).toContain('inputMode="numeric"');
    expect(quantityInput(validPiece)).toContain('step="1"');
    expect(quantityInput(validPiece)).toContain('value="2"');
    expect(validPiece).not.toContain('data-testid="basket-item-problem-quantity"');

    // Whole-number unit with fractional quantity keeps Save enabled (T3-12), shows FieldProblem, and refuses submission.
    const fractionalPieceRu = renderEdit({ unit_label: "item", quantity: "1.50" }, false);
    expect(saveButton(fractionalPieceRu)).not.toContain("disabled");
    expect(fractionalPieceRu).toContain('data-testid="basket-item-problem-quantity"');
    expect(fractionalPieceRu).toContain("Для этой единицы измерения укажите целое число.");
    state.buttons.get("basket-item-save")?.();
    await Promise.resolve();
    expect(state.updateItem).not.toHaveBeenCalled();

    const fractionalPieceDe = renderEdit({ unit_label: "Stück", quantity: "1.50" }, true);
    expect(fractionalPieceDe).toContain('data-testid="basket-item-problem-quantity"');
    expect(fractionalPieceDe).toContain("Für diese Einheit bitte eine ganze Zahl angeben.");

    // Hourly and package/unit rows allow fractional quantities with decimal inputMode and step="any".
    const fractionalHour = renderEdit({ unit_label: "hour", quantity: "1.50" }, false);
    expect(quantityInput(fractionalHour)).toContain('inputMode="decimal"');
    expect(quantityInput(fractionalHour)).toContain('step="any"');
    expect(fractionalHour).not.toContain('data-testid="basket-item-problem-quantity"');

    const fractionalPackage = renderEdit({ unit_label: "Paket", quantity: "0.50" }, true);
    expect(quantityInput(fractionalPackage)).toContain('inputMode="decimal"');
    expect(fractionalPackage).not.toContain('data-testid="basket-item-problem-quantity"');

    // Non-basket item whose quantity is read-only (factsEditable=false) can still save note/discount.
    const nonBasketReadOnly = renderEdit({ basket_item: false, unit_label: "Stück", quantity: "1.50" }, false);
    expect(nonBasketReadOnly).not.toContain('data-testid="basket-item-problem-quantity"');
  });

  it("blocks outlay submission when an over-25 MB receipt alert is active (QA T3-09)", () => {
    const base = {
      outlay: true,
      editing: false,
      factsEditable: true,
      serviceId: "",
      quantityProblem: null,
      description: "Apotheke am Markt",
      amountValue: 48.5,
      outlayKind: "patient_invoice" as const,
      reasonRequired: true,
      billable: true,
      reason: "",
    };

    expect(basketItemFormProblems({ ...base, fileTooLarge: true }).receiptTooLarge).toBe(true);
    expect(Object.values(basketItemFormProblems({ ...base, fileTooLarge: true })).some(Boolean)).toBe(true);
    expect(Object.values(basketItemFormProblems({ ...base, fileTooLarge: false })).some(Boolean)).toBe(false);
    // Read-only non-basket outlays cannot upload receipts, so fileTooLarge cannot block note edits.
    expect(basketItemFormProblems({ ...base, factsEditable: false, fileTooLarge: true }).receiptTooLarge).toBe(false);
  });
});
