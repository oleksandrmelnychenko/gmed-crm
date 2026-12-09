import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { ExternalInvoice, Leistung } from "../model/types";
import {
  OrderSupplierInvoicesPanel,
  activeSupplierInvoiceTotals,
  distinctLinkedServiceLabel,
  supplierInvoicePayerChip,
  supplierInvoiceSubAmount,
} from "./order-supplier-invoices-panel";

describe("activeSupplierInvoiceTotals", () => {
  it("leaves cancelled invoices out of the tab's totals (QA T3-16)", () => {
    expect(
      activeSupplierInvoiceTotals([
        { status: "paid", amount_gross: "100.00" },
        { status: "cancelled", amount_gross: "80.00" },
        { status: "received", amount_gross: "20.50" },
      ]),
    ).toEqual({ total: 2, paid: 1, gross: 120.5 });
    expect(activeSupplierInvoiceTotals([{ status: "cancelled", amount_gross: "80.00" }])).toEqual({ total: 0, paid: 0, gross: 0 });
  });
});

describe("distinctLinkedServiceLabel", () => {
  it("hides Kostenübernahme labels that only repeat the provider name", () => {
    expect(
      distinctLinkedServiceLabel(
        "Kostenübernahme: Radiologie Zentrum Test, Nr. RZ-77",
        "Radiologie Zentrum Test, Nr. RZ-77",
      ),
    ).toBeNull();
    expect(
      distinctLinkedServiceLabel(
        "Возмещение расходов: ISAR Klinikum, Nr. R-2026-1203",
        "ISAR Klinikum, Nr. R-2026-1203",
      ),
    ).toBeNull();
  });

  it("keeps linked service names that add distinct context", () => {
    expect(
      distinctLinkedServiceLabel("МРТ коленного сустава", "ISAR Klinikum"),
    ).toBe("МРТ коленного сустава");
    expect(distinctLinkedServiceLabel("Dolmetscher", null)).toBe("Dolmetscher");
    expect(distinctLinkedServiceLabel(null, "ISAR Klinikum")).toBeNull();
  });
});

describe("supplierInvoicePayerChip", () => {
  it("omits redundant unpaid chip on un-settled invoices", () => {
    expect(
      supplierInvoicePayerChip({ paid_by: "unpaid", provider_settlement_status: "unpaid" }, "ru"),
    ).toBeNull();
  });

  it("shows payer info for agency, patient, and partial settlements", () => {
    expect(
      supplierInvoicePayerChip({ paid_by: "agency", provider_settlement_status: "paid" }, "ru"),
    ).toEqual({ label: "Плательщик: GMED", tone: "neutral" });
    expect(
      supplierInvoicePayerChip({ paid_by: "patient", provider_settlement_status: "paid_by_patient" }, "de"),
    ).toEqual({ label: "Bezahlt: Patient", tone: "neutral" });
    expect(
      supplierInvoicePayerChip({ paid_by: "unpaid", provider_settlement_status: "partial" }, "ru"),
    ).toEqual({ label: "Частично оплачено GMED", tone: "info" });
  });
});

describe("supplierInvoiceSubAmount", () => {
  const money = (value: unknown) => `${Number(value ?? 0).toFixed(2)} €`;
  const day = (value: string | null | undefined) => (value ? value.slice(0, 10) : "");

  it("prioritizes open receivable, then partner liability, then paid date, then non-zero VAT", () => {
    expect(
      supplierInvoiceSubAmount(
        {
          status: "approved",
          currency: "EUR",
          amount_vat: 19,
          remaining_receivable_gross: 100,
          provider_liability_gross: 119,
          paid_at: null,
        },
        "ru",
        money,
        day,
      ),
    ).toEqual({ text: "К распределению: 100.00 €", tone: "warning" });

    expect(
      supplierInvoiceSubAmount(
        {
          status: "received",
          currency: "EUR",
          amount_vat: 0,
          remaining_receivable_gross: 0,
          provider_liability_gross: 180,
          paid_at: null,
        },
        "ru",
        money,
        day,
      ),
    ).toEqual({ text: "К выплате: 180.00 €", tone: "warning" });

    expect(
      supplierInvoiceSubAmount(
        {
          status: "paid",
          currency: "EUR",
          amount_vat: 0,
          remaining_receivable_gross: 0,
          provider_liability_gross: 0,
          paid_at: "2026-12-03T12:00:00Z",
        },
        "ru",
        money,
        day,
      ),
    ).toEqual({ text: "Оплачен 2026-12-03", tone: "muted" });

    expect(
      supplierInvoiceSubAmount(
        {
          status: "cancelled",
          currency: "EUR",
          amount_vat: 0,
          remaining_receivable_gross: 50,
          provider_liability_gross: 50,
          paid_at: null,
        },
        "ru",
        money,
        day,
      ),
    ).toBeNull();
  });
});

describe("OrderSupplierInvoicesPanel rendering", () => {
  const noop = () => undefined;
  const leistungen: Leistung[] = [
    {
      id: "line-1",
      description: "Kostenübernahme: Radiologie Zentrum Test, Nr. RZ-77",
      quantity: 1,
      unit_price: 95.4,
      currency: "EUR",
      vat_rate: 0,
      status: "delivered",
      is_cost_passthrough: true,
    } as unknown as Leistung,
  ];
  const invoices: ExternalInvoice[] = [
    {
      id: "inv-1",
      provider_id: null,
      order_leistung_id: "line-1",
      provider_name: "Radiologie Zentrum Test, Nr. RZ-77",
      external_invoice_number: "KU-c7f0029186e4",
      invoice_date: "2026-12-03",
      due_date: null,
      amount_net: 95.4,
      amount_vat: 0,
      amount_gross: 95.4,
      currency: "EUR",
      status: "paid",
      paid_by: "agency",
      service_delivered: true,
      patient_receivable_gross: 0,
      allocated_receivable_gross: 0,
      remaining_receivable_gross: 0,
      provider_liability_gross: 0,
      provider_settlement_status: "paid",
      received_at: "2026-12-03T13:14:00Z",
      paid_at: "2026-12-03T12:00:00Z",
      notes: "Kostenübernahme (Rechnung des Patienten, von GMED bezahlt): Radiologie Zentrum Test, Nr. RZ-77",
      created_at: "2026-12-03T13:14:00Z",
      updated_at: "2026-12-03T13:14:00Z",
    },
    {
      id: "inv-2",
      provider_id: null,
      order_leistung_id: null,
      provider_name: "ISAR Klinikum, Nr. R-2026-1203",
      external_invoice_number: "KU-ca16dc841a40",
      invoice_date: "2026-12-03",
      due_date: null,
      amount_net: 180,
      amount_vat: 0,
      amount_gross: 180,
      currency: "EUR",
      status: "received",
      paid_by: "unpaid",
      service_delivered: true,
      patient_receivable_gross: 0,
      allocated_receivable_gross: 0,
      remaining_receivable_gross: 0,
      provider_liability_gross: 180,
      provider_settlement_status: "unpaid",
      received_at: "2026-12-03T12:42:00Z",
      paid_at: null,
      notes: null,
      created_at: "2026-12-03T12:42:00Z",
      updated_at: "2026-12-03T12:42:00Z",
    },
  ];

  it("omits unpaid/no-due-date clutter while keeping approve action and unlinked service selector", () => {
    const html = renderToStaticMarkup(
      <OrderSupplierInvoicesPanel
        orderId="order-1"
        currency="EUR"
        invoices={invoices}
        leistungen={leistungen}
        metrics={{
          total: 2,
          overdue: 0,
          paid: 1,
          gross: 275.4,
          receivable: 0,
          allocated: 0,
          liability: 180,
        }}
        lang="ru"
        canManage
        canDecidePayment
        detailRequiresPatient={false}
        updatingId={null}
        labels={{
          sectionTitle: "Внешние счета",
          createTitle: "Зарегистрировать внешний счёт",
          emptyTitle: "Нет счетов",
          emptyDescription: "",
          openLinkedDocument: "Документ",
          providerFallback: "Партнёр",
          net: "Нетто",
          vat: "НДС",
          invoiceDate: "Дата счёта",
          dueDate: "Срок оплаты",
          received: "Получен",
          paid: "Оплачен",
          markApproved: "Подтвердить счёт",
          cancel: "Отменить",
        }}
        externalInvoiceStatusLabel={(status) => (status === "paid" ? "Оплачен" : "На проверке")}
        normalizeLeistungDescription={(d) => d}
        formatMoney={(v) => `${Number(v ?? 0).toFixed(2)} €`}
        formatDateLabel={(v) => v || "Не указано"}
        formatDateTimeLabel={(v) => v || ""}
        formatDateOnlyLabel={(v) => (v ? v.slice(0, 10) : "")}
        onCreateClick={noop}
        onOpenDocument={noop}
        onServiceChange={noop}
        onOpenAllocation={noop}
        onMarkDelivered={noop}
        onUpdateStatus={noop}
        onPayViaCompanyBalance={noop}
      />,
    );

    expect(html).toContain("Внешние счета");
    expect(html).toContain("Зарегистрировать внешний счёт");
    expect(html).toContain("Подтвердить счёт");
    expect(html).toContain("К выплате партнёру");
    // Unpaid chip and "Срок оплаты: Не указано" are suppressed
    expect(html).not.toContain("Не оплачено");
    expect(html).not.toContain("Срок оплаты: Не указано");
    // Zero-value summary tiles are suppressed
    expect(html).not.toContain("Просрочено:");
    expect(html).not.toContain("Не распределено");
  });

  it("offers no cancel for the supplier invoice of a basket Kostenübernahme", () => {
    const basketOutlay = {
      ...leistungen[0],
      id: "line-basket",
      status: "delivered",
      basket_item: true,
    } as Leistung;
    const linked: ExternalInvoice = {
      ...invoices[1],
      id: "inv-basket",
      order_leistung_id: "line-basket",
      external_invoice_number: "KU-basket",
    };
    const html = renderToStaticMarkup(
      <OrderSupplierInvoicesPanel
        orderId="order-1"
        currency="EUR"
        invoices={[invoices[1], linked]}
        leistungen={[basketOutlay]}
        metrics={{ total: 2, overdue: 0, paid: 0, gross: 360, receivable: 0, allocated: 0, liability: 360 }}
        lang="ru"
        canManage
        canDecidePayment
        detailRequiresPatient={false}
        updatingId={null}
        labels={{
          sectionTitle: "Внешние счета",
          createTitle: "Зарегистрировать внешний счёт",
          emptyTitle: "Нет счетов",
          emptyDescription: "",
          openLinkedDocument: "Документ",
          providerFallback: "Партнёр",
          net: "Нетто",
          vat: "НДС",
          invoiceDate: "Дата счёта",
          dueDate: "Срок оплаты",
          received: "Получен",
          paid: "Оплачен",
          markApproved: "Подтвердить счёт",
          cancel: "Отменить",
        }}
        externalInvoiceStatusLabel={() => "На проверке"}
        normalizeLeistungDescription={(d) => d}
        formatMoney={(v) => `${Number(v ?? 0).toFixed(2)} €`}
        formatDateLabel={(v) => v || ""}
        formatDateTimeLabel={(v) => v || ""}
        formatDateOnlyLabel={(v) => (v ? v.slice(0, 10) : "")}
        onCreateClick={noop}
        onOpenDocument={noop}
        onServiceChange={noop}
        onOpenAllocation={noop}
        onMarkDelivered={noop}
        onUpdateStatus={noop}
        onPayViaCompanyBalance={noop}
      />,
    );

    // Only the unlinked invoice keeps its cancel button.
    expect(html.match(/data-testid="external-invoice-cancel"/g)).toHaveLength(1);
  });
});
