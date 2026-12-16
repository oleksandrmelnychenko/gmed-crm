import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import type { BasketDocument } from "../../data/order-basket-api";
import { OutlayReceiptField, basketDocumentMatches } from "./outlay-receipt-field";

const invoice: BasketDocument = {
  id: "doc-1",
  name: "Rechnung Radiologie",
  file_name: "scan-20261203.pdf",
  mime_type: "application/pdf",
  document_date: "2026-12-03",
  created_at: "2026-12-04T09:00:00Z",
  on_order: false,
  in_use: false,
  in_use_invoice_number: null,
};

function render(props: Partial<Parameters<typeof OutlayReceiptField>[0]> = {}, de = false) {
  return renderToStaticMarkup(
    <OutlayReceiptField
      id="receipt"
      orderId="order-1"
      lang={de ? "de" : "ru"}
      tx={(ru, german) => (de ? german : ru)}
      disabled={false}
      file={null}
      document={null}
      existing={null}
      fileTooLarge={false}
      filePickerKey={0}
      onChooseFile={vi.fn()}
      onChooseDocument={vi.fn()}
      onRemove={vi.fn()}
      onScanningChange={vi.fn()}
      {...props}
    />,
  );
}

describe("invoice of an outlay", () => {
  it("offers a file, a stored document and the scanner", () => {
    const ru = render();
    expect(ru).toContain('type="file"');
    expect(ru).toContain("Выбрать из документов");
    expect(ru).toContain("Сканировать");
    expect(ru).not.toContain("basket-outlay-receipt-open");
    const de = render({}, true);
    expect(de).toContain("Aus Dokumenten wählen");
    expect(de).toContain("Scannen");
  });

  it("opens the attached invoice by its name and lets a new choice be taken back", () => {
    const picked = render({ document: { id: "doc-1", name: "Rechnung Radiologie" } });
    expect(picked).toContain("Открыть в плавающем окне: Rechnung Radiologie");
    expect(picked).toContain("basket-outlay-receipt-remove");
    const file = render({ file: new File(["x"], "beleg.png", { type: "image/png" }) });
    expect(file).toContain("Открыть в плавающем окне: beleg.png");
    const saved = render({ existing: { id: "doc-2", name: "Kassenbon" } });
    expect(saved).toContain("Открыть в плавающем окне: Kassenbon");
    expect(saved).not.toContain("basket-outlay-receipt-remove");
  });

  it("finds a document by name, file name or date", () => {
    expect(basketDocumentMatches(invoice, "")).toBe(true);
    expect(basketDocumentMatches(invoice, "radiologie 03.12.2026")).toBe(true);
    expect(basketDocumentMatches(invoice, "SCAN-2026")).toBe(true);
    expect(basketDocumentMatches(invoice, "apotheke")).toBe(false);
  });

});
