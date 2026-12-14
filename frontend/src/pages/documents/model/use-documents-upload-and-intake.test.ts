import { beforeEach, describe, expect, it, vi } from "vitest";

import { fetchDocumentListPage } from "../data/document-api";
import { buildDocumentsPageMetaText } from "./document-page-helpers";
import type { DocumentItem } from "./types";
import { documentsLikeFile } from "./use-documents-upload-and-intake";

vi.mock("../data/document-api", () => ({
  fetchDocumentListPage: vi.fn(),
  fetchPatientDocumentContext: vi.fn(),
  updateDocument: vi.fn(),
  uploadDocument: vi.fn(),
}));

const mockedFetchDocumentListPage = vi.mocked(fetchDocumentListPage);

function makeDoc(overrides: Partial<DocumentItem> = {}): DocumentItem {
  return {
    id: "doc-1",
    document_number: "DOK-001",
    patient_name: "Max Mustermann",
    auto_name: "Befund.pdf",
    original_filename: "report.pdf",
    art: "arztbrief",
    ...overrides,
  } as DocumentItem;
}

describe("documentsLikeFile", () => {
  beforeEach(() => {
    mockedFetchDocumentListPage.mockReset();
  });

  it("checks content_sha256 first and reports sameContent duplicates regardless of filename", async () => {
    mockedFetchDocumentListPage.mockResolvedValueOnce({
      items: [makeDoc({ document_number: "DOK-101", patient_name: "Anna Beispiel", original_filename: "other.pdf" })],
      total: 1,
      hasMore: false,
      nextOffset: 1,
    });

    const file = new File(["same-bytes"], "renamed.pdf", { type: "application/pdf" });
    const result = await documentsLikeFile(file);

    expect(mockedFetchDocumentListPage).toHaveBeenCalledTimes(1);
    expect(mockedFetchDocumentListPage.mock.calls[0]?.[0]).toMatch(/^\/documents\?content_sha256=[0-9a-f]{64}$/);
    expect(result).toEqual({
      labels: ["DOK-101 · Anna Beispiel"],
      sameContent: true,
    });
  });

  it("falls back to filename search when content_sha256 has no matches", async () => {
    mockedFetchDocumentListPage
      .mockResolvedValueOnce({ items: [], total: 0, hasMore: false, nextOffset: 0 })
      .mockResolvedValueOnce({
        items: [
          makeDoc({ id: "1", document_number: "DOK-201", patient_name: "Erika Muster", original_filename: "Report.PDF" }),
          makeDoc({ id: "2", document_number: "DOK-202", patient_name: "Other", original_filename: "report-v2.pdf" }),
        ],
        total: 2,
        hasMore: false,
        nextOffset: 2,
      });

    const file = new File(["new-version-bytes"], "report.pdf", { type: "application/pdf" });
    const result = await documentsLikeFile(file);

    expect(mockedFetchDocumentListPage).toHaveBeenCalledTimes(2);
    expect(mockedFetchDocumentListPage.mock.calls[1]?.[0]).toBe("/documents?search=report.pdf");
    expect(result).toEqual({
      labels: ["DOK-201 · Erika Muster"],
      sameContent: false,
    });
  });
});

describe("buildDocumentsPageMetaText().intakeDuplicate", () => {
  it("distinguishes sameContent vs same filename in RU and DE", () => {
    const ru = buildDocumentsPageMetaText("ru");
    const de = buildDocumentsPageMetaText("de");

    expect(ru.intakeDuplicate({ labels: ["DOK-1"], sameContent: true })).toBe("Такой же файл уже есть: DOK-1");
    expect(ru.intakeDuplicate({ labels: ["DOK-1"], sameContent: false })).toBe("Файл с таким именем уже есть: DOK-1");
    expect(de.intakeDuplicate({ labels: ["DOK-1"], sameContent: true })).toBe("Dieselbe Datei liegt bereits vor: DOK-1");
    expect(de.intakeDuplicate({ labels: ["DOK-1"], sameContent: false })).toBe("Datei mit diesem Namen liegt bereits vor: DOK-1");
  });
});
