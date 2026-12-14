import type { ComponentProps, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { InvoiceItem } from "@/pages/invoices/model/types";
import {
  OrderInvoiceDeleteDraftDialog,
  OrderInvoicePaymentDialog,
  OrderInvoicePdfPreviewDialog,
  OrderInvoiceReleaseDialog,
} from "./order-patient-invoice-modals";

const state = vi.hoisted(() => ({
  dialogMountCount: 0,
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => {
    state.dialogMountCount += 1;
    return open ? <div data-dialog-open="true">{children}</div> : null;
  },
  DialogContent: ({ children, ...props }: ComponentProps<"div">) => <div {...props}>{children}</div>,
  DialogDescription: ({ children }: { children?: ReactNode }) => <p>{children}</p>,
  DialogFooter: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  DialogHeader: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  DialogTitle: ({ children }: { children?: ReactNode }) => <h2>{children}</h2>,
}));

vi.mock("@/components/pdf-pages-preview", () => ({
  PdfPreview: () => <div data-testid="mock-pdf-preview" />,
}));

vi.mock("@/pages/invoices/data/invoice-api", () => ({
  createInvoicePayment: vi.fn(),
  deleteInvoiceDraft: vi.fn(),
  fetchInvoicePdfBlob: vi.fn(),
  updateInvoiceStatus: vi.fn(),
}));

const sampleInvoice = {
  id: "inv-1",
  invoice_number: "RE-2026-0100",
  status: "draft",
  currency: "EUR",
  total_gross: "420.00",
  balance_due: "420.00",
  due_date: "2026-12-31",
} as unknown as InvoiceItem;

describe("order-patient-invoice-modals zero-mount wrappers", () => {
  beforeEach(() => {
    state.dialogMountCount = 0;
  });

  it("does not mount Dialog when closed across all 4 invoice modal wrappers", () => {
    expect(
      renderToStaticMarkup(
        <OrderInvoiceReleaseDialog
          invoice={null}
          currency="EUR"
          lang="ru"
          onClose={() => undefined}
          onReleased={() => undefined}
        />,
      ),
    ).toBe("");
    expect(
      renderToStaticMarkup(
        <OrderInvoicePaymentDialog
          invoice={null}
          currency="EUR"
          lang="ru"
          onClose={() => undefined}
          onPaid={() => undefined}
        />,
      ),
    ).toBe("");
    expect(
      renderToStaticMarkup(
        <OrderInvoiceDeleteDraftDialog
          invoice={null}
          currency="EUR"
          lang="ru"
          onClose={() => undefined}
          onDeleted={() => undefined}
        />,
      ),
    ).toBe("");
    expect(
      renderToStaticMarkup(
        <OrderInvoicePdfPreviewDialog
          preview={null}
          lang="ru"
          onClose={() => undefined}
        />,
      ),
    ).toBe("");
    expect(state.dialogMountCount).toBe(0);
  });

  it("mounts Dialog content when opened with an active invoice", () => {
    const html = renderToStaticMarkup(
      <OrderInvoiceReleaseDialog
        invoice={sampleInvoice}
        currency="EUR"
        lang="de"
        onClose={() => undefined}
        onReleased={() => undefined}
      />,
    );
    expect(state.dialogMountCount).toBe(1);
    expect(html).toContain('data-testid="order-invoice-release-submit"');
    expect(html).toContain("420,00");
  });
});
