import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

const lazyImports = vi.hoisted(() => ({
  generateDialogLoaded: 0,
  editSheetLoaded: 0,
  translationDialogLoaded: 0,
  bulkClassifyDialogRendered: 0,
  consentHostRendered: 0,
  previewSurfaceRendered: 0,
  signatureActionRendered: 0,
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "ru",
    useLang: () => ({ lang: "ru", t: actual.t("ru"), setLang: () => {} }),
  };
});

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: { id: "u-ceo", role: "ceo" } }),
}));

vi.mock("@/lib/use-staff-navigate", () => ({
  useStaffNavigate: () => ({ staffGo: () => {} }),
}));

vi.mock("@/components/ui/tabs", () => ({
  TabsContent: ({ children }: { children: ReactNode }) => <div>{children}</div>,
}));

vi.mock("../sheets/patient-document-generate-dialog", () => {
  lazyImports.generateDialogLoaded += 1;
  return {
    PatientDocumentGenerateDialog: () => <div data-testid="mock-generate-dialog" />,
  };
});

vi.mock("../sheets/patient-document-edit-sheet", () => {
  lazyImports.editSheetLoaded += 1;
  return {
    PatientDocumentEditSheet: () => <div data-testid="mock-edit-sheet" />,
  };
});

vi.mock("@/pages/documents/ui/document-translation-dialog", () => {
  lazyImports.translationDialogLoaded += 1;
  return {
    DocumentTranslationDialog: () => <div data-testid="mock-translation-dialog" />,
  };
});

vi.mock("@/pages/documents/ui/bulk-classify-dialog", async (importOriginal) => {
  const actual = await importOriginal<
    typeof import("@/pages/documents/ui/bulk-classify-dialog")
  >();
  return {
    ...actual,
    BulkClassifyDialog: () => {
      lazyImports.bulkClassifyDialogRendered += 1;
      return <div data-testid="mock-bulk-classify-dialog" />;
    },
  };
});

vi.mock("./patient-consent-choices", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./patient-consent-choices")>();
  return {
    ...actual,
    PatientConsentChangeHost: () => {
      lazyImports.consentHostRendered += 1;
      return <div data-testid="mock-consent-host" />;
    },
  };
});

vi.mock("@/pages/documents/ui/document-preview-surface", () => ({
  DocumentPreviewSurface: () => {
    lazyImports.previewSurfaceRendered += 1;
    return <div data-testid="mock-preview-surface" />;
  },
}));

vi.mock("@/pages/documents/ui/document-signature-action", async (importOriginal) => {
  const actual = await importOriginal<
    typeof import("@/pages/documents/ui/document-signature-action")
  >();
  return {
    ...actual,
    DocumentSignatureAction: () => {
      lazyImports.signatureActionRendered += 1;
      return <div data-testid="mock-signature-action" />;
    },
  };
});

import type { DocumentItem } from "../../model/detail-tab-types";
import { ClinicalRecordSource } from "./clinical-record-source";
import { PatientDocumentsTab } from "./patient-documents-tab";

function makeDoc(overrides: Partial<DocumentItem> = {}): DocumentItem {
  return {
    id: "doc-1",
    filename: "befund.pdf",
    auto_name: "Befund Kardiologie",
    art: "medical_report",
    category: "medical",
    status: "active",
    is_medical: true,
    created_at: "2026-12-01T10:00:00Z",
    has_active_portal_release: false,
    has_active_patient_portal_user: true,
    ...overrides,
  };
}

describe("Staff lazy overlay mounting optimizations", () => {
  beforeEach(() => {
    lazyImports.generateDialogLoaded = 0;
    lazyImports.editSheetLoaded = 0;
    lazyImports.translationDialogLoaded = 0;
    lazyImports.bulkClassifyDialogRendered = 0;
    lazyImports.consentHostRendered = 0;
    lazyImports.previewSurfaceRendered = 0;
    lazyImports.signatureActionRendered = 0;
  });

  it("does not eagerly load or mount closed dialogs/sheets in PatientDocumentsTab", () => {
    const docs = [makeDoc()];
    const html = renderToStaticMarkup(
      <PatientDocumentsTab
        patientId="pat-1"
        l={(key) => key}
        commonNotSet="—"
        commonUnknown="?"
        documentsFilenameLabel="Документ"
        appointmentsTypeLabel="Тип"
        usersStatusLabel="Статус"
        patientsAssignedByLabel="Автор"
        usersCreatedLabel="Создан"
        tabLoading={false}
        documents={docs}
        filteredDocuments={docs}
        documentAlerts={null}
        documentCategoryOptions={["medical"]}
        documentStatusOptions={["active"]}
        hasDocumentFilters={false}
        documentCategoryFilter="all"
        onDocumentCategoryFilterChange={() => {}}
        documentStatusFilter="all"
        onDocumentStatusFilterChange={() => {}}
        onDocumentGenerated={() => {}}
        onResetDocumentFilters={() => {}}
        canManageDocuments
        onOpenUpload={() => {}}
        statusColors={{}}
        statusLabel={(v) => v}
        formatDate={(v) => v ?? "—"}
      />,
    );

    expect(html).toContain("Befund Kardiologie");
    expect(lazyImports.generateDialogLoaded).toBe(0);
    expect(lazyImports.editSheetLoaded).toBe(0);
    expect(lazyImports.translationDialogLoaded).toBe(0);
    expect(lazyImports.bulkClassifyDialogRendered).toBe(0);
    expect(lazyImports.consentHostRendered).toBe(0);
    expect(lazyImports.previewSurfaceRendered).toBe(0);
  });

  it("does not eagerly mount preview Dialog or DocumentSignatureAction in ClinicalRecordSource when closed", () => {
    const html = renderToStaticMarkup(
      <ClinicalRecordSource
        item={{
          source_document_id: "doc-99",
          source_document_name: "Arztbrief.pdf",
          source_page: 2,
        }}
        tx={(ru) => ru}
      />,
    );

    expect(html).toContain("Arztbrief.pdf");
    expect(lazyImports.previewSurfaceRendered).toBe(0);
    expect(lazyImports.signatureActionRendered).toBe(0);
  });
});
