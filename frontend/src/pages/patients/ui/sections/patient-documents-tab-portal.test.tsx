import { AdapterDayjs } from "@mui/x-date-pickers/AdapterDayjs";
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({
  lang: "ru" as "ru" | "de",
  role: "patient_manager",
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => state.lang,
    useLang: () => ({
      lang: state.lang,
      t: actual.t(state.lang),
      setLang: () => {},
    }),
  };
});

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({
    user: { id: "u-pm", role: state.role },
  }),
}));

vi.mock("@/lib/use-staff-navigate", () => ({
  useStaffNavigate: () => ({ staffGo: () => {} }),
}));

vi.mock("@/components/ui/tabs", () => ({
  TabsContent: ({ children }: { children: ReactNode }) => <div>{children}</div>,
}));

vi.mock("../shared/patient-sheet-scaffold", () => ({
  PatientSheetScaffold: ({
    open,
    children,
    footer,
  }: {
    open: boolean;
    children: ReactNode;
    footer: ReactNode;
  }) => (open ? <form data-testid="mock-upload-sheet">{children}{footer}</form> : null),
}));

import type { DocumentItem } from "../../model/detail-tab-types";
import { blankDocumentUploadForm } from "../../model/sheet-forms";
import { PatientDocumentsTab } from "./patient-documents-tab";
import { MemoizedPatientDocumentUploadDialog } from "../sheets/patient-document-upload-dialog";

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
    ...overrides,
  };
}

describe("Staff patient documents portal-release UX", () => {
  beforeEach(() => {
    state.lang = "ru";
    state.role = "patient_manager";
  });

  it("shows portal-release status badges and row-level release button in PatientDocumentsTab", () => {
    const docs: DocumentItem[] = [
      makeDoc({
        id: "doc-released",
        auto_name: "Released Lab",
        visibility: "patient_visible",
        status: "active",
        has_active_portal_release: true,
        has_active_patient_portal_user: true,
      }),
      makeDoc({
        id: "doc-ready",
        auto_name: "Ready Medical Report",
        visibility: "patient_visible",
        status: "active",
        has_active_portal_release: false,
        has_active_patient_portal_user: true,
      }),
      makeDoc({
        id: "doc-draft",
        auto_name: "Draft Scan",
        visibility: "patient_visible",
        status: "draft",
        has_active_portal_release: false,
        has_active_patient_portal_user: true,
      }),
    ];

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
        documentStatusOptions={["draft", "active"]}
        hasDocumentFilters={false}
        documentStatusFilter="all"
        documentCategoryFilter="all"
        onDocumentStatusFilterChange={() => {}}
        onDocumentCategoryFilterChange={() => {}}
        onDocumentGenerated={() => {}}
        onResetDocumentFilters={() => {}}
        canManageDocuments
        onOpenUpload={() => {}}
        statusColors={{}}
        statusLabel={(value) => value}
        formatDate={(value) => value ?? "—"}
      />,
    );

    expect(html).toContain('data-testid="patient-doc-portal-status-released"');
    expect(html).toContain("В портале");
    expect(html).toContain('data-testid="patient-doc-portal-status-ready_not_released"');
    expect(html).toContain("Не передан в портал");
    expect(html).toContain('data-testid="patient-doc-portal-status-draft_not_in_portal"');
    expect(html).toContain("Черновик — не в портале");
    // Only the active unreleased doc gets the row-level release button (not released or draft).
    expect(html.match(/data-testid="document-release-to-client-row"/g)).toHaveLength(1);
    // The released doc gets the row-level hide button (client list 2026-12-10).
    expect(html.match(/data-testid="document-hide-from-client-row"/g)).toHaveLength(1);
  });

  it("shows visibility hint and opt-in immediate portal release checkbox on upload only for active patient_visible docs", () => {
    const activeHtml = renderToStaticMarkup(
      <LocalizationProvider dateAdapter={AdapterDayjs}>
        <MemoizedPatientDocumentUploadDialog
          open
          patientId="pat-1"
          orders={[]}
          appointments={[]}
          dictionary={{ common_active: "OK", common_failed_create: "Err" }}
          l={(key) => key}
          lang="ru"
          textareaClassName=""
          statusLabel={(value) => value}
          formatDate={(value) => value ?? "—"}
          onOpenChange={() => {}}
          onSaved={() => {}}
          onError={() => {}}
          initialForm={{
            ...blankDocumentUploadForm(),
            status: "active",
            visibility: "patient_visible",
          }}
        />
      </LocalizationProvider>,
    );
    expect(activeHtml).toContain('data-testid="upload-portal-visibility-hint"');
    expect(activeHtml).toContain('data-testid="upload-release-to-portal-checkbox"');
    expect(activeHtml).toContain("Сразу выпустить в портал");

    const draftHtml = renderToStaticMarkup(
      <LocalizationProvider dateAdapter={AdapterDayjs}>
        <MemoizedPatientDocumentUploadDialog
          open
          patientId="pat-1"
          orders={[]}
          appointments={[]}
          dictionary={{ common_active: "OK", common_failed_create: "Err" }}
          l={(key) => key}
          lang="de"
          textareaClassName=""
          statusLabel={(value) => value}
          formatDate={(value) => value ?? "—"}
          onOpenChange={() => {}}
          onSaved={() => {}}
          onError={() => {}}
          initialForm={{
            ...blankDocumentUploadForm(),
            status: "draft",
            visibility: "patient_visible",
          }}
        />
      </LocalizationProvider>,
    );
    expect(draftHtml).toContain('data-testid="upload-portal-visibility-hint"');
    expect(draftHtml).toContain("Entwurf");
    expect(draftHtml).not.toContain('data-testid="upload-release-to-portal-checkbox"');
  });
});
