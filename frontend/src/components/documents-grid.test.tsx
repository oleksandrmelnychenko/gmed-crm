import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { DocumentsGrid, type DocumentsGridItem } from "./documents-grid";

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    useLang: () => ({ lang: "de" as const, t: actual.t("de"), setLang: () => undefined }),
  };
});

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: { id: "u-1", role: "patient_manager" } }),
}));

function makeDoc(overrides: Partial<DocumentsGridItem> = {}): DocumentsGridItem {
  return {
    id: "doc-1",
    auto_name: "Befundbericht",
    original_filename: "befund.pdf",
    version_number: 2,
    is_latest_version: true,
    patient_name: "Erika Muster",
    patient_pid: "P-100",
    art: "medical_report",
    category: "medical",
    status: "active",
    visibility: "internal",
    data_sensitivity: "standard",
    file_size: 1024,
    uploaded_by_name: "PM",
    updated_at: "2026-12-10T10:00:00Z",
    needs_categorization: false,
    ...overrides,
  };
}

const LABELS = {
  selectBulkShare: "Select",
  filename: "Dateiname",
  patient: "Patient",
  category: "Typ",
  status: "Status",
  visibility: "Sichtbarkeit",
  uploadedBy: "Hochgeladen von",
  unclassified: "Ohne Typ",
  current: "aktuell",
  pidFallback: "—",
  notSet: "—",
  unknownUploader: "Unbekannt",
  needsCategorization: "Prüfen",
};

describe("DocumentsGrid context and tree expansion", () => {
  const previousVersion = makeDoc({
    id: "doc-1-v1",
    auto_name: "Befundbericht Alt",
    version_number: 1,
    is_latest_version: false,
    status: "archived",
  });
  const parentDoc = makeDoc({
    id: "doc-1",
    auto_name: "Befundbericht",
    version_number: 2,
    previous_versions: [previousVersion],
  });
  const translationDoc = makeDoc({
    id: "doc-1-tr",
    auto_name: "Befundbericht RU",
    translation_source_document_id: "doc-1",
    document_language: "ru",
    version_number: 1,
  });

  const baseProps = {
    documents: [parentDoc, translationDoc],
    selectedDocumentIds: [],
    selectedId: null,
    showSelection: false,
    labels: LABELS,
    localizeCode: (value: string) => value,
    onSelectionChange: () => undefined,
    onToggleSelection: () => undefined,
    onOpenDocument: () => undefined,
    statusBadge: () => "",
    visibilityBadge: () => "",
    sensitivityBadge: () => "",
    formatStatusLabel: (value: string) => value,
    formatVisibilityLabel: (value: string) => value,
    formatSensitivityLabel: (value: string) => value,
    formatDateTime: (value?: string | null) => value ?? "",
    rowActions: (item: DocumentsGridItem) => (
      <span data-testid={`row-action-${item.id}`}>act</span>
    ),
  };

  it("renders expanded previous versions and indented translations via DocumentsRowContext in non-paginated mode", () => {
    const html = renderToStaticMarkup(
      <DocumentsGrid {...baseProps} initialExpandedVersions={["doc-1"]} />,
    );

    expect(html).toContain('data-testid="document-versions-toggle-doc-1"');
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain("Befundbericht Alt");
    expect(html).toContain("Befundbericht RU");
    expect(html).toContain("padding-left:8px");
    // Row actions appear for root and translation, never for previous-version sub-rows.
    expect(html).toContain('data-testid="row-action-doc-1"');
    expect(html).toContain('data-testid="row-action-doc-1-tr"');
    expect(html).not.toContain('data-testid="row-action-doc-1-v1"');
  });

  it("keeps previous versions collapsed when not expanded and reuses translation tree in paginated mode", () => {
    const collapsedHtml = renderToStaticMarkup(<DocumentsGrid {...baseProps} />);
    expect(collapsedHtml).toContain('aria-expanded="false"');
    expect(collapsedHtml).not.toContain("Befundbericht Alt");
    expect(collapsedHtml).toContain("Befundbericht RU");

    const paginatedHtml = renderToStaticMarkup(
      <DocumentsGrid {...baseProps} paginated initialExpandedVersions={["doc-1"]} />,
    );
    expect(paginatedHtml).toContain('aria-expanded="true"');
    expect(paginatedHtml).toContain("Befundbericht Alt");
    expect(paginatedHtml).toContain("Befundbericht RU");
    expect(paginatedHtml).toContain("padding-left:8px");
    expect(paginatedHtml).not.toContain('data-testid="row-action-doc-1-v1"');
  });
});
