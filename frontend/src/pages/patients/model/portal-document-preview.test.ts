import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  apiFetchFile: vi.fn(),
}));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    apiFetchFile: mocks.apiFetchFile,
  };
});

import {
  createPreviewObjectUrlFromFile,
  supportsInlineDocumentPreview,
} from "@/pages/documents/data/document-api";
import {
  createPortalDocumentPreview,
  createPortalUploadPreview,
} from "./portal-shared";

describe("portal & shared document preview helpers", () => {
  const createdBlobs: Blob[] = [];
  let createObjectURLSpy: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    mocks.apiFetchFile.mockReset();
    createdBlobs.length = 0;
    createObjectURLSpy = vi
      .spyOn(URL, "createObjectURL")
      .mockImplementation((obj: Blob | MediaSource) => {
        if (obj instanceof Blob) createdBlobs.push(obj);
        return `blob:mock-${createdBlobs.length}`;
      });
  });

  afterEach(() => {
    createObjectURLSpy.mockRestore();
  });

  it("validates PDF headers and extracts pdfData for inline pdf.js rendering", async () => {
    const pdfBytes = new TextEncoder().encode("%PDF-1.7\n1 0 obj\n<<>>\nendobj\n");
    const preview = await createPreviewObjectUrlFromFile({
      blob: new Blob([pdfBytes], { type: "application/pdf" }),
      contentType: "application/pdf",
      filename: "befund.pdf",
    });

    expect(preview.contentType).toBe("application/pdf");
    expect(preview.url).toBe("blob:mock-1");
    expect(preview.pdfData).toBeInstanceOf(ArrayBuffer);
    expect(preview.pdfData?.byteLength).toBe(pdfBytes.byteLength);
    expect(supportsInlineDocumentPreview(preview.contentType)).toBe(true);
  });

  it("downgrades spoofed PDFs and unsupported office formats to octet-stream (non-inline)", async () => {
    const fakePdf = await createPreviewObjectUrlFromFile({
      blob: new Blob(["<html><script>alert(1)</script></html>"], { type: "application/pdf" }),
      contentType: "application/pdf",
      filename: "spoof.pdf",
    });
    expect(fakePdf.contentType).toBe("application/octet-stream");
    expect(fakePdf.pdfData).toBeUndefined();
    expect(supportsInlineDocumentPreview(fakePdf.contentType)).toBe(false);

    const docx = await createPreviewObjectUrlFromFile({
      blob: new Blob(["PK..."], {
        type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
      }),
      contentType: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
      filename: "report.docx",
    });
    expect(docx.contentType).toBe("application/octet-stream");
    expect(supportsInlineDocumentPreview(docx.contentType)).toBe(false);
  });

  it("allows raster images and neutralizes HTML/SVG to safe non-executable types", async () => {
    const image = await createPreviewObjectUrlFromFile({
      blob: new Blob([new Uint8Array([137, 80, 78, 71])], { type: "image/png" }),
      contentType: "image/png",
      filename: "scan.png",
    });
    expect(image.contentType).toBe("image/png");
    expect(image.pdfData).toBeUndefined();
    expect(supportsInlineDocumentPreview(image.contentType)).toBe(true);

    const svg = await createPreviewObjectUrlFromFile({
      blob: new Blob(["<svg onload=alert(1)/>"], { type: "image/svg+xml" }),
      contentType: "image/svg+xml",
      filename: "icon.svg",
    });
    expect(svg.contentType).toBe("text/plain;charset=utf-8");
    expect(supportsInlineDocumentPreview(svg.contentType)).toBe(true);
  });

  it("fetches patient portal released documents and uploads with no-store for preview", async () => {
    mocks.apiFetchFile.mockResolvedValueOnce({
      blob: new Blob(["%PDF-1.4\n"], { type: "application/pdf" }),
      contentType: "application/pdf",
      filename: "arztbrief.pdf",
    });
    const docPreview = await createPortalDocumentPreview("doc-42");
    expect(mocks.apiFetchFile).toHaveBeenCalledWith("/me/documents/doc-42/download", {
      cache: "no-store",
    });
    expect(docPreview.contentType).toBe("application/pdf");
    expect(docPreview.pdfData).toBeInstanceOf(ArrayBuffer);

    mocks.apiFetchFile.mockResolvedValueOnce({
      blob: new Blob([new Uint8Array([0xff, 0xd8])], { type: "image/jpeg" }),
      contentType: "image/jpeg",
      filename: "passport.jpg",
    });
    const uploadPreview = await createPortalUploadPreview("up-7");
    expect(mocks.apiFetchFile).toHaveBeenCalledWith("/me/documents/uploads/up-7/download", {
      cache: "no-store",
    });
    expect(uploadPreview.contentType).toBe("image/jpeg");
  });
});
