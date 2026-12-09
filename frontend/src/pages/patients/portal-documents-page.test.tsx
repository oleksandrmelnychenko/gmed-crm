import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({
  lang: "ru" as "ru" | "de",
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
    user: { id: "u-patient", role: "patient", preferred_language: "ru" },
  }),
  useOptionalAuthUser: () => ({ id: "u-patient", role: "patient", preferred_language: "ru" }),
}));

vi.mock("@/lib/realtime", () => ({
  useRealtimeSubscription: () => {},
}));

import { PatientDocumentsPage } from "./portal-documents-page";

const sampleWorkspace = {
  releasedDocuments: [
    {
      id: "doc-1",
      patient_id: "pat-1",
      order_id: "ord-1",
      appointment_id: null,
      auto_name: "Arztbrief Kardiologie",
      original_filename: "arztbrief.pdf",
      art: "medical_report",
      category: "medical",
      status: "active",
      visibility: "patient_visible",
      is_medical: true,
      mime_type: "application/pdf",
      file_size: 204800,
      klinik: "Charité",
      ursprung: "portal_release",
      share_id: "share-1",
      channel: "patient_portal",
      requires_confirmation: true,
      confirmed: false,
      confirmed_at: null,
      shared_at: "2026-12-01T10:00:00Z",
      created_at: "2026-12-01T09:00:00Z",
      updated_at: "2026-12-01T10:00:00Z",
      outdated: false,
    },
  ],
  uploadedDocuments: [
    {
      id: "up-1",
      patient_id: "pat-1",
      order_id: null,
      appointment_id: null,
      order_number: null,
      appointment_title: null,
      auto_name: "Passkopie",
      original_filename: "passport.jpg",
      art: "passport_scan",
      category: "identity",
      status: "active",
      visibility: "internal",
      is_medical: false,
      mime_type: "image/jpeg",
      file_size: 102400,
      klinik: null,
      ursprung: "patient_portal",
      created_at: "2026-12-02T12:00:00Z",
      updated_at: "2026-12-02T12:00:00Z",
    },
  ],
  documentAlerts: null,
  translationRequests: [],
};

describe("PatientDocumentsPage clickable preview triggers", () => {
  beforeEach(() => {
    state.lang = "ru";
  });

  it("renders clickable preview triggers and explicit preview buttons for both released docs and uploads (RU and DE)", () => {
    const ruHtml = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={sampleWorkspace} />,
    );
    expect(ruHtml).toContain('data-testid="portal-document-preview-trigger"');
    expect(ruHtml).toContain('data-testid="portal-document-preview-button"');
    expect(ruHtml).toContain('data-testid="portal-upload-preview-trigger"');
    expect(ruHtml).toContain('data-testid="portal-upload-preview-button"');
    expect(ruHtml).toContain("Arztbrief Kardiologie");
    expect(ruHtml).toContain("Passkopie");
    expect(ruHtml).toContain("Предпросмотр");
    expect(ruHtml).toContain("Скачать");
    expect(ruHtml).toContain("Подтвердить получение");
    expect(ruHtml).toContain("Запросить перевод");

    state.lang = "de";
    const deHtml = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={sampleWorkspace} />,
    );
    expect(deHtml).toContain('data-testid="portal-document-preview-trigger"');
    expect(deHtml).toContain('data-testid="portal-upload-preview-trigger"');
    expect(deHtml).toContain("Vorschau");
    expect(deHtml).toContain("Herunterladen");
  });
});
