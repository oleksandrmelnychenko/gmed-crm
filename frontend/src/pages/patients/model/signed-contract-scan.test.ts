import { describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  canImportSignedContractScan,
  createSignedContractScanSaver,
  isAcceptedSignedContractScan,
  isSignedAtInFuture,
  notLaterThanNow,
  SignedContractScanUploadError,
  signedContractScanContentMatches,
  signedContractScanRefusalText,
} from "./signed-contract-scan";

function scan(name = "vertrag.pdf") {
  return new File(["synthetic"], name, { type: "application/pdf" });
}

describe("createSignedContractScanSaver", () => {
  it("does not upload the scan again when confirming the signature failed", async () => {
    const upload = vi.fn(async () => ({ id: "document-1" }));
    const markSigned = vi
      .fn<(documentId: string, signedAtIso: string | null) => Promise<unknown>>()
      .mockRejectedValueOnce(new Error("framework_document_outdated"))
      .mockResolvedValue({ ok: true });
    const save = createSignedContractScanSaver({ upload, markSigned });
    const file = scan();

    await expect(save("patient-1", file, "2026-12-01T11:00:00.000Z")).rejects.toThrow(
      "framework_document_outdated",
    );
    await expect(save("patient-1", file, "2026-12-01T11:00:00.000Z")).resolves.toBe("document-1");

    expect(upload).toHaveBeenCalledTimes(1);
    expect(markSigned).toHaveBeenCalledTimes(2);
    expect(markSigned).toHaveBeenLastCalledWith("document-1", "2026-12-01T11:00:00.000Z");
  });

  it("repeats nothing once the scan is uploaded and its signature confirmed", async () => {
    const upload = vi.fn(async () => ({ id: "document-1" }));
    const markSigned = vi.fn(async () => ({ ok: true }));
    const save = createSignedContractScanSaver({ upload, markSigned });
    const file = scan();

    await save("patient-1", file, null);
    // The contract's own status update failed afterwards: the retry reaches it directly.
    await save("patient-1", file, null);

    expect(upload).toHaveBeenCalledTimes(1);
    expect(markSigned).toHaveBeenCalledTimes(1);
  });

  it("uploads another picked file as its own document", async () => {
    let next = 0;
    const upload = vi.fn(async () => ({ id: `document-${++next}` }));
    const markSigned = vi.fn(async () => ({ ok: true }));
    const save = createSignedContractScanSaver({ upload, markSigned });

    await expect(save("patient-1", scan("a.pdf"), null)).resolves.toBe("document-1");
    await expect(save("patient-1", scan("b.pdf"), null)).resolves.toBe("document-2");
    expect(upload).toHaveBeenCalledTimes(2);
  });

  it("uploads again when the upload itself failed", async () => {
    const upload = vi
      .fn<(patientId: string, file: File) => Promise<{ id: string }>>()
      .mockRejectedValueOnce(new Error("network"))
      .mockResolvedValue({ id: "document-1" });
    const markSigned = vi.fn(async () => ({ ok: true }));
    const save = createSignedContractScanSaver({ upload, markSigned });
    const file = scan();

    await expect(save("patient-1", file, null)).rejects.toBeInstanceOf(
      SignedContractScanUploadError,
    );
    await expect(save("patient-1", file, null)).resolves.toBe("document-1");
    expect(upload).toHaveBeenCalledTimes(2);
    expect(markSigned).toHaveBeenCalledTimes(1);
  });
});

describe("notLaterThanNow", () => {
  const now = new Date("2026-12-07T08:00:00.000Z");

  it("keeps a past instant and replaces a future one with now", () => {
    expect(notLaterThanNow("2026-12-01T11:00:00.000Z", now)).toBe("2026-12-01T11:00:00.000Z");
    // Valid from today at noon, imported at nine: not signed three hours ahead.
    expect(notLaterThanNow("2026-12-07T11:00:00.000Z", now)).toBe("2026-12-07T08:00:00.000Z");
    expect(notLaterThanNow("2027-01-01T11:00:00.000Z", now)).toBe("2026-12-07T08:00:00.000Z");
  });

  it("leaves a missing date alone", () => {
    expect(notLaterThanNow(null, now)).toBeNull();
  });
});

describe("canImportSignedContractScan", () => {
  it("is the CEO's and the patient manager's", () => {
    expect(canImportSignedContractScan("ceo")).toBe(true);
    expect(canImportSignedContractScan("patient_manager")).toBe(true);
    // Billing edits contracts but cannot confirm a signature.
    expect(canImportSignedContractScan("billing")).toBe(false);
    expect(canImportSignedContractScan(undefined)).toBe(false);
  });
});

describe("isSignedAtInFuture", () => {
  const now = new Date("2026-12-08T10:00:00Z");

  it("refuses a signature dated ahead (QA T6-04)", () => {
    expect(isSignedAtInFuture("2026-12-09T10:00:00Z", now)).toBe(true);
  });

  it("accepts now, the past, a clock a few minutes ahead and no date", () => {
    expect(isSignedAtInFuture("2026-12-08T10:00:00Z", now)).toBe(false);
    expect(isSignedAtInFuture("2026-12-01T09:00:00Z", now)).toBe(false);
    expect(isSignedAtInFuture("2026-12-08T10:04:00Z", now)).toBe(false);
    expect(isSignedAtInFuture(null, now)).toBe(false);
  });
});

describe("isAcceptedSignedContractScan", () => {
  it("takes the types the scan field offers (QA T6-05)", () => {
    expect(isAcceptedSignedContractScan({ name: "vertrag.pdf", type: "application/pdf" })).toBe(true);
    expect(isAcceptedSignedContractScan({ name: "seite.JPG", type: "image/jpeg" })).toBe(true);
    expect(isAcceptedSignedContractScan({ name: "seite.webp", type: "" })).toBe(true);
  });

  it("refuses any other file before anything is created", () => {
    expect(
      isAcceptedSignedContractScan({
        name: "vertrag.docx",
        type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
      }),
    ).toBe(false);
    expect(isAcceptedSignedContractScan({ name: "notiz.txt", type: "text/plain" })).toBe(false);
    expect(isAcceptedSignedContractScan({ name: "ohne-endung", type: "" })).toBe(false);
  });
});

describe("signedContractScanRefusalText", () => {
  it("names a refused file in the scan's own words, not as missing contract fields", () => {
    const refused = new ApiRequestError(
      "Uploaded file content does not match the declared MIME type or filename extension",
      { status: 422, code: "Unprocessable Entity", body: { error: "Unprocessable Entity" } },
    );
    expect(signedContractScanRefusalText(refused, "scan refused")).toBe("scan refused");
  });

  it("leaves other failures to the caller", () => {
    expect(signedContractScanRefusalText(new Error("network"), "scan refused")).toBeNull();
    expect(
      signedContractScanRefusalText(new ApiRequestError("boom", { status: 500 }), "scan refused"),
    ).toBeNull();
  });
});

describe("signedContractScanContentMatches", () => {
  const file = (content: number[] | string, name: string, type: string) =>
    new File([typeof content === "string" ? content : new Uint8Array(content)], name, { type });

  it("takes a scan whose content is what its name and type say", async () => {
    await expect(
      signedContractScanContentMatches(file("%PDF-1.7\nsynthetic", "vertrag.pdf", "application/pdf")),
    ).resolves.toBe(true);
    await expect(
      signedContractScanContentMatches(
        file([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0], "seite.png", "image/png"),
      ),
    ).resolves.toBe(true);
    await expect(
      signedContractScanContentMatches(file([0xff, 0xd8, 0xff, 0xe0, 0], "seite.JPG", "")),
    ).resolves.toBe(true);
    await expect(
      signedContractScanContentMatches(file("RIFF\u0000\u0000\u0000\u0000WEBPVP8 ", "seite.webp", "image/webp")),
    ).resolves.toBe(true);
  });

  it("refuses a renamed file before any draft contract is created (QA T6-05)", async () => {
    // A text renamed to .pdf: the server answers "content does not match".
    await expect(
      signedContractScanContentMatches(file("synthetic notes", "vertrag.pdf", "application/pdf")),
    ).resolves.toBe(false);
    // A JPEG named .pdf.
    await expect(
      signedContractScanContentMatches(file([0xff, 0xd8, 0xff, 0xe0], "vertrag.pdf", "application/pdf")),
    ).resolves.toBe(false);
    // A program renamed to .png.
    await expect(
      signedContractScanContentMatches(file("MZ\u0090\u0000\u0003", "seite.png", "image/png")),
    ).resolves.toBe(false);
    await expect(signedContractScanContentMatches(file("%PDF-1.7", "vertrag.docx", ""))).resolves.toBe(
      false,
    );
  });
});
