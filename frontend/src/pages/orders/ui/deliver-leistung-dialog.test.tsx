import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { appDateKey } from "@/lib/app-time-zone";
import { DeliverLeistungDialog, type DeliverLeistungTarget } from "./deliver-leistung-dialog";

const state = vi.hoisted(() => ({
  deliver: vi.fn(),
  setDate: vi.fn(),
  clearCache: vi.fn(),
  notifyBudget: vi.fn(),
  buttons: new Map<string, () => void>(),
}));

vi.mock("@/lib/api", () => ({
  ApiRequestError: class ApiRequestError extends Error {
    code?: string;
    constructor(message: string, opts?: { code?: string }) {
      super(message);
      this.code = opts?.code;
    }
  },
  clearApiCache: state.clearCache,
}));

vi.mock("@/components/order-budget/order-budget", () => ({
  notifyOrderBudgetChanged: state.notifyBudget,
}));

vi.mock("../data/order-api", () => ({
  deliverOrderLeistung: state.deliver,
  setOrderLeistungServiceDate: state.setDate,
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children, ...props }: ComponentProps<"div">) => <div {...props}>{children}</div>,
  DialogHeader: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  DialogTitle: ({ children }: { children?: ReactNode }) => <h2>{children}</h2>,
  DialogFooter: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
}));

vi.mock("@/pages/invoices/ui/guarded-date-input", () => ({
  GuardedDateInput: ({ onRefusedChange: _ignored, ...props }: ComponentProps<"input"> & { onRefusedChange?: (r: boolean) => void }) => {
    void _ignored;
    return <input type="date" {...props} />;
  },
}));

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, onClick, ...props }: ComponentProps<"button"> & { "data-testid"?: string }) => {
    const key = props["data-testid"];
    if (key && onClick) {
      state.buttons.set(key, () => onClick({} as never));
    }
    return <button {...props}>{children}</button>;
  },
}));

function renderDialog(
  leistung: DeliverLeistungTarget | null,
  lang: "ru" | "de" = "ru",
  callbacks: { onClose?: () => void; onDelivered?: () => void } = {},
  unsignedOrder = false,
) {
  return renderToStaticMarkup(
    <DeliverLeistungDialog
      orderId="order-1"
      leistung={leistung}
      lang={lang}
      unsignedOrder={unsignedOrder}
      onClose={callbacks.onClose ?? (() => undefined)}
      onDelivered={callbacks.onDelivered ?? (() => undefined)}
    />,
  );
}

describe("DeliverLeistungDialog", () => {
  beforeEach(() => {
    state.deliver.mockReset().mockResolvedValue({ ok: true });
    state.setDate.mockReset().mockResolvedValue(undefined);
    state.clearCache.mockReset();
    state.notifyBudget.mockReset();
    state.buttons.clear();
  });

  it("warns when the order is not signed yet, never when only the date is corrected (QA T2-04)", () => {
    const target: DeliverLeistungTarget = { id: "line-1", name: "Transfer" };
    expect(renderDialog(target, "ru", {}, true)).toContain("Заказ ещё не подписан.");
    expect(renderDialog(target, "de", {}, true)).toContain(
      "Der Auftrag ist noch nicht unterschrieben.",
    );
    expect(renderDialog(target, "ru", {}, false)).not.toContain("deliver-leistung-unsigned-order");
    expect(
      renderDialog({ ...target, correctDate: "2026-12-01" }, "ru", {}, true),
    ).not.toContain("deliver-leistung-unsigned-order");
  });

  it("renders planned summary, pre-filled full delivery row, and add-date button in RU and DE, the unit in the form of its count (QA T3-21)", () => {
    const target: DeliverLeistungTarget = {
      id: "line-1",
      name: "Dolmetscher-/ Betreuungsleistungen",
      plannedQuantity: "9.00",
      unitLabel: "hour",
      unitPrice: "80.00",
      currency: "EUR",
      allowSplit: true,
    };

    const ruHtml = renderDialog(target, "ru");
    expect(ruHtml).toContain("Dolmetscher-/ Betreuungsleistungen");
    expect(ruHtml).toContain("Запланировано");
    expect(ruHtml).toContain("9 часов");
    expect(ruHtml).toContain("80,00");
    expect(ruHtml).toContain('value="9"');
    expect(ruHtml).toContain("Добавить дату");
    expect(ruHtml).toContain("По плану: 9 часов из 9");

    const deHtml = renderDialog(target, "de");
    expect(deHtml).toContain("Geplant");
    expect(deHtml).toContain("9 Stunden");
    expect(deHtml).toContain("Datum hinzufügen");
    expect(deHtml).toContain("Planmäßig: 9 Stunden von 9");
  });

  it("omits unit price when not provided (price-restricted roles such as concierge)", () => {
    const html = renderDialog(
      {
        id: "line-concierge",
        name: "Airport Transfer",
        plannedQuantity: "2",
        unitLabel: "ride",
        allowSplit: true,
      },
      "ru",
    );
    expect(html).toContain("2 поездки");
    expect(html).not.toContain("€");
  });

  it("submits 1-click full delivery with split payload and refreshes order & budget", async () => {
    const onClose = vi.fn();
    const onDelivered = vi.fn();
    renderDialog(
      {
        id: "line-1",
        name: "Beratungsleistungen",
        plannedQuantity: "9.00",
        unitPrice: "100.00",
        currency: "EUR",
        allowSplit: true,
      },
      "ru",
      { onClose, onDelivered },
    );

    const today = appDateKey(new Date());
    state.buttons.get("deliver-leistung-confirm")?.();
    await vi.waitFor(() => expect(state.deliver).toHaveBeenCalledOnce());

    expect(state.deliver).toHaveBeenCalledWith("order-1", "line-1", {
      deliveries: [{ service_date: today, quantity: "9" }],
      close_remainder: false,
    });
    expect(state.notifyBudget).toHaveBeenCalledWith("order-1");
    expect(state.clearCache).toHaveBeenCalledWith("/orders/order-1");
    expect(onDelivered).toHaveBeenCalledOnce();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("keeps single-date legacy mode for non-splittable lines (e.g. already invoiced or service group)", async () => {
    const html = renderDialog(
      {
        id: "line-invoiced",
        name: "Organisation der Behandlung",
        plannedQuantity: "3",
        allowSplit: false,
      },
      "ru",
    );
    expect(html).not.toContain("deliver-leistung-add-row");
    expect(html).toContain("Запланировано");

    const today = appDateKey(new Date());
    state.buttons.get("deliver-leistung-confirm")?.();
    await vi.waitFor(() => expect(state.deliver).toHaveBeenCalledOnce());
    expect(state.deliver).toHaveBeenCalledWith("order-1", "line-invoiced", today);
    expect(state.notifyBudget).toHaveBeenCalledWith("order-1");
  });

  it("preserves date-correction mode without split controls or budget notification", async () => {
    const html = renderDialog(
      {
        id: "line-delivered",
        name: "Сопровождение консьержа",
        correctDate: "2026-01-15",
      },
      "ru",
    );
    expect(html).toContain("Дата оказания");
    expect(html).toContain("Сохранить");
    expect(html).not.toContain("deliver-leistung-add-row");
    expect(html).not.toContain("deliver-leistung-plan-summary");

    state.buttons.get("deliver-leistung-confirm")?.();
    await vi.waitFor(() => expect(state.setDate).toHaveBeenCalledOnce());
    expect(state.setDate).toHaveBeenCalledWith("order-1", "line-delivered", "2026-01-15");
    expect(state.notifyBudget).not.toHaveBeenCalled();
  });

  it("returns null without mounting Dialog when closed (leistung=null)", () => {
    expect(renderDialog(null, "ru")).toBe("");
  });
});
