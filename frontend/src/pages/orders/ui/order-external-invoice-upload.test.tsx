import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { InvoiceImportPreview } from "@/pages/invoices/model/import-model";

import { blankExternalInvoiceForm } from "../model/order-model";
import {
  OrderExternalInvoiceUpload,
  applyRecognizedInvoiceToOrderForm,
  buildOrderExternalInvoiceUploadFields,
  formatOrderInvoiceFileSize,
  matchProviderBySupplierName,
  resolveExternalInvoiceSupplierName,
  validateOrderInvoiceFile,
} from "./order-external-invoice-upload";

const PROVIDERS = [
  { id: "prov-isar", name: "ISAR Klinikum München" },
  { id: "prov-charite", name: "Charité Universitätsmedizin Berlin" },
  { id: "prov-radio-1", name: "Radiologie München Nord" },
  { id: "prov-radio-2", name: "Radiologie München Süd" },
];

function makePreview(
  overrides: Partial<InvoiceImportPreview> = {},
): InvoiceImportPreview {
  return {
    schema_version: "1",
    requires_review: true,
    fields: {},
    warnings: [],
    text: "",
    extraction_complete: true,
    ...overrides,
  };
}

describe("validateOrderInvoiceFile", () => {
  it("accepts PDF/PNG/JPG up to 25 MB and normalizes .xml files up to 5 MB", () => {
    const pdf = new File(["%PDF-1.4"], "clinic-invoice.pdf", { type: "application/pdf" });
    const pdfResult = validateOrderInvoiceFile(pdf);
    expect(pdfResult.ok).toBe(true);

    const xml = new File(["<Invoice />"], "xrechnung.XML", { type: "" });
    const xmlResult = validateOrderInvoiceFile(xml);
    expect(xmlResult.ok).toBe(true);
    if (xmlResult.ok) {
      expect(xmlResult.file.type).toBe("application/xml");
    }
  });

  it("rejects unsupported file types, empty files, and oversized XML", () => {
    const docx = new File(["abc"], "invoice.docx", {
      type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    });
    expect(validateOrderInvoiceFile(docx)).toEqual({
      ok: false,
      reason: "type",
      maxMb: 25,
    });

    const emptyPdf = new File([], "empty.pdf", { type: "application/pdf" });
    expect(validateOrderInvoiceFile(emptyPdf)).toEqual({
      ok: false,
      reason: "size",
      maxMb: 25,
    });

    const hugeXml = new File([new Uint8Array(5 * 1024 * 1024 + 1)], "huge.xml", {
      type: "application/xml",
    });
    expect(validateOrderInvoiceFile(hugeXml)).toEqual({
      ok: false,
      reason: "size",
      maxMb: 5,
    });
  });
});

describe("matchProviderBySupplierName", () => {
  it("matches case-insensitively with collapsed whitespace and unambiguous substrings", () => {
    expect(
      matchProviderBySupplierName(PROVIDERS, "  isar   klinikum münchen "),
    )?.toEqual(PROVIDERS[0]);

    expect(matchProviderBySupplierName(PROVIDERS, "ISAR Klinikum")).toEqual(
      PROVIDERS[0],
    );
  });

  it("refuses ambiguous partial matches and short/empty strings", () => {
    expect(matchProviderBySupplierName(PROVIDERS, "Radiologie München")).toBeNull();
    expect(matchProviderBySupplierName(PROVIDERS, "Med")).toBeNull();
    expect(matchProviderBySupplierName(PROVIDERS, "")).toBeNull();
  });
});

describe("applyRecognizedInvoiceToOrderForm", () => {
  it("maps recognized fields into the order form, matches provider, and preserves classification fields", () => {
    const initial = {
      ...blankExternalInvoiceForm(),
      orderLeistungId: "leistung-42",
      status: "approved" as const,
      paidBy: "unpaid" as const,
      serviceDelivered: true,
      notes: "Уже согласовано врачом",
    };

    const preview = makePreview({
      fields: {
        supplier_name: "ISAR Klinikum München",
        external_invoice_number: "RE-2026-8841",
        invoice_date: "2026-12-01",
        due_date: "2026-12-15",
        amount_net: "1000.00",
        amount_vat: "190.00",
        amount_gross: "1190.00",
        currency: "eur",
      },
    });

    const applied = applyRecognizedInvoiceToOrderForm(initial, preview, PROVIDERS);
    expect(applied.matchedProvider?.id).toBe("prov-isar");
    expect(applied.supplierName).toBe("ISAR Klinikum München");
    expect(applied.recognizedCount).toBe(8);
    expect(applied.form).toEqual({
      providerId: "prov-isar",
      orderLeistungId: "leistung-42",
      externalInvoiceNumber: "RE-2026-8841",
      invoiceDate: "2026-12-01",
      dueDate: "2026-12-15",
      amountNet: "1000,00",
      amountVat: "190,00",
      amountGross: "1190,00",
      currency: "EUR",
      status: "approved",
      paidBy: "unpaid",
      serviceDelivered: true,
      notes: "Уже согласовано врачом",
    });
  });

  it("keeps supplierName and pre-filled visit providerId when OCR supplier is not in providers", () => {
    const initial = {
      ...blankExternalInvoiceForm(),
      providerId: "prov-charite",
      currency: "EUR",
      serviceDelivered: true,
    };

    const preview = makePreview({
      fields: {
        supplier_name: "Privatpraxis Dr. Weber GmbH",
        external_invoice_number: "INV-99",
        amount_gross: "450.50",
      },
    });

    const applied = applyRecognizedInvoiceToOrderForm(initial, preview, PROVIDERS);
    expect(applied.matchedProvider).toBeNull();
    expect(applied.supplierName).toBe("Privatpraxis Dr. Weber GmbH");
    expect(applied.recognizedCount).toBe(3);
    expect(applied.form.providerId).toBe("prov-charite");
    expect(applied.form.externalInvoiceNumber).toBe("INV-99");
    expect(applied.form.amountGross).toBe("450,50");
    expect(applied.form.currency).toBe("EUR");
  });
});

describe("supplier name and upload payload helpers", () => {
  it("passes supplier_name only when no provider_id is selected", () => {
    expect(
      resolveExternalInvoiceSupplierName({ providerId: "prov-isar" }, "Some Clinic"),
    ).toBeNull();
    expect(
      resolveExternalInvoiceSupplierName({ providerId: "" }, "  Privatpraxis Weber  "),
    ).toBe("Privatpraxis Weber");
    expect(resolveExternalInvoiceSupplierName({ providerId: "" }, "   ")).toBeNull();
  });

  it("builds upload metadata fields from selected provider or recognized supplier", () => {
    const withProvider = buildOrderExternalInvoiceUploadFields(
      {
        ...blankExternalInvoiceForm(),
        providerId: "prov-isar",
        externalInvoiceNumber: "RE-101",
        invoiceDate: "2026-12-01",
        dueDate: "2026-12-20",
        amountNet: "100,00",
        amountVat: "0,00",
        amountGross: "100,00",
        currency: "chf",
      },
      PROVIDERS,
      "Fallback Clinic",
    );
    expect(withProvider.supplier_name).toBe("ISAR Klinikum München");
    expect(withProvider.currency).toBe("CHF");

    const withoutProvider = buildOrderExternalInvoiceUploadFields(
      { ...blankExternalInvoiceForm(), externalInvoiceNumber: "RE-102", currency: "" },
      PROVIDERS,
      "  Privatpraxis Weber ",
    );
    expect(withoutProvider.supplier_name).toBe("Privatpraxis Weber");
    expect(withoutProvider.currency).toBe("EUR");
  });

  it("formats file sizes in RU and DE", () => {
    expect(formatOrderInvoiceFileSize(5120, "ru")).toBe("5 КБ");
    expect(formatOrderInvoiceFileSize(5120, "de")).toBe("5 KB");
    expect(formatOrderInvoiceFileSize(2 * 1024 * 1024, "de")).toBe("2,0 MB");
  });
});

describe("OrderExternalInvoiceUpload rendering", () => {
  const samplePdf = new File(["%PDF-1.4 sample"], "isar-rechnung.pdf", {
    type: "application/pdf",
  });

  it("renders dropzone in RU and DE when no file is selected", () => {
    const ru = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="ru"
        file={null}
        parsing={false}
        preview={null}
        parseError={null}
        fileError={null}
        recognizedCount={0}
        recognizedSupplierName=""
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(ru).toContain("Файл счёта и авто-распознавание");
    expect(ru).toContain("Перетащите счёт сюда или выберите файл");

    const de = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="de"
        file={null}
        parsing={false}
        preview={null}
        parseError={null}
        fileError={null}
        recognizedCount={0}
        recognizedSupplierName=""
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(de).toContain("Rechnungsdatei &amp; automatische Erkennung");
    expect(de).toContain("Rechnung hier ablegen oder Datei wählen");
  });

  it("renders parsing indicator in RU and DE", () => {
    const ru = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="ru"
        file={samplePdf}
        parsing
        preview={null}
        parseError={null}
        fileError={null}
        recognizedCount={0}
        recognizedSupplierName=""
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(ru).toContain("Распознаём счёт…");
    expect(ru).toContain("isar-rechnung.pdf");

    const de = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="de"
        file={samplePdf}
        parsing
        preview={null}
        parseError={null}
        fileError={null}
        recognizedCount={0}
        recognizedSupplierName=""
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(de).toContain("Rechnung wird erkannt…");
  });

  it("renders recognized summary with matched clinic or unrecognized supplier, and non-blocking OCR fallback", () => {
    const recognized = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="ru"
        file={samplePdf}
        parsing={false}
        preview={makePreview({ document_kind: "cost_estimate" })}
        parseError={null}
        fileError={null}
        recognizedCount={6}
        recognizedSupplierName="ISAR Klinikum München"
        matchedProviderName="ISAR Klinikum München"
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(recognized).toContain("Распознано полей: 6 — проверьте данные");
    expect(recognized).toContain("Клиника: ISAR Klinikum München");
    expect(recognized).toContain("Распознана предварительная смета");

    const unrecognizedSupplier = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="de"
        file={samplePdf}
        parsing={false}
        preview={makePreview()}
        parseError={null}
        fileError={null}
        recognizedCount={4}
        recognizedSupplierName="Privatpraxis Dr. Weber"
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(unrecognizedSupplier).toContain("4 Felder erkannt – Angaben prüfen");
    expect(unrecognizedSupplier).toContain("Lieferant aus Datei: Privatpraxis Dr. Weber");

    const fallback = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="ru"
        file={samplePdf}
        parsing={false}
        preview={null}
        parseError="Не удалось автоматически распознать счёт. Файл останется прикреплённым — заполните поля вручную."
        fileError={null}
        recognizedCount={0}
        recognizedSupplierName=""
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(fallback).toContain("Файл останется прикреплённым");
    expect(fallback).toContain("Повторить");
  });

  it("renders blocking error for invalid XML preview", () => {
    const xmlFile = new File(["<bad/>"], "broken.xml", { type: "application/xml" });
    const html = renderToStaticMarkup(
      <OrderExternalInvoiceUpload
        lang="de"
        file={xmlFile}
        parsing={false}
        preview={makePreview({
          source_format: "xml",
          structured: {
            syntax: "ubl",
            profile: null,
            document_type: null,
            validation: "basic_checks",
            import_allowed: false,
          },
        })}
        parseError={null}
        fileError={null}
        recognizedCount={0}
        recognizedSupplierName=""
        matchedProviderName={null}
        onSelectFile={() => {}}
        onRetryParse={() => {}}
        onClearFile={() => {}}
      />,
    );
    expect(html).toContain("Diese XML-Datei hat die Prüfung nicht bestanden");
  });
});
