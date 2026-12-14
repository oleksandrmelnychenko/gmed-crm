import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resetPortalLang, setPortalLang } from "@/lib/portal-i18n";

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

import {
  findPortalOriginalDocument,
  isPortalTranslatedDocument,
  PatientDocumentsPage,
  PortalDocumentTranslationNotice,
  stripTranslatedDocumentPrefix,
} from "./portal-documents-page";
import type { PortalDocumentItem, PortalTranslationRequestItem } from "./model/portal-shared";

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
    resetPortalLang();
  });

  afterEach(() => {
    resetPortalLang();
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

  it("identifies translated portal documents and matches them to their German originals", () => {
    const originalDoc: PortalDocumentItem = sampleWorkspace.releasedDocuments[0];
    const translatedDoc: PortalDocumentItem = {
      ...originalDoc,
      id: "doc-tr-1",
      auto_name: "Перевод RU - Arztbrief Kardiologie",
      original_filename: "Перевод_RU_Arztbrief_Kardiologie.pdf",
      art: "translated_document",
      category: "translation",
    };
    const otherOriginalDoc: PortalDocumentItem = {
      ...originalDoc,
      id: "doc-other",
      order_id: "ord-2",
      auto_name: "Arztbrief Kardiologie",
    };
    const translationRequests: PortalTranslationRequestItem[] = [
      {
        id: "req-1",
        document_id: originalDoc.id,
        patient_id: "pat-1",
        requested_language: "ru",
        status: "completed",
        source_language: "de",
        request_source: "patient_portal",
        requested_by: "u-patient",
        requested_by_name: "Patient",
        requested_at: "2026-12-01T11:00:00Z",
        completed_at: "2026-12-01T12:00:00Z",
        translated_at: "2026-12-01T12:00:00Z",
        updated_at: "2026-12-01T12:00:00Z",
        document_name: originalDoc.auto_name,
        original_filename: originalDoc.original_filename,
        document_art: originalDoc.art,
        document_category: originalDoc.category,
      },
    ];

    expect(isPortalTranslatedDocument(originalDoc)).toBe(false);
    expect(isPortalTranslatedDocument(translatedDoc)).toBe(true);
    expect(stripTranslatedDocumentPrefix("Перевод RU - Arztbrief Kardiologie")).toBe(
      "Arztbrief Kardiologie",
    );
    expect(stripTranslatedDocumentPrefix("Übersetzung DE - Befund")).toBe("Befund");
    expect(stripTranslatedDocumentPrefix("Arztbrief Kardiologie")).toBeNull();

    expect(
      findPortalOriginalDocument(
        translatedDoc,
        [otherOriginalDoc, originalDoc, translatedDoc],
        translationRequests,
      )?.id,
    ).toBe(originalDoc.id);

    expect(findPortalOriginalDocument(translatedDoc, [translatedDoc], [])).toBeNull();
  });

  it("renders legal auto-translation disclaimer and open-original toggle on translated document cards and preview notice (RU and DE)", () => {
    const originalDoc: PortalDocumentItem = sampleWorkspace.releasedDocuments[0];
    const translatedDoc: PortalDocumentItem = {
      ...originalDoc,
      id: "doc-tr-1",
      auto_name: "Перевод RU - Arztbrief Kardiologie",
      original_filename: "Перевод_RU_Arztbrief_Kardiologie.pdf",
      art: "translated_document",
      category: "translation",
    };
    const workspaceWithTranslation = {
      ...sampleWorkspace,
      releasedDocuments: [translatedDoc, originalDoc],
    };

    const ruCardHtml = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={workspaceWithTranslation} />,
    );
    expect(ruCardHtml).toContain('data-testid="portal-document-translation-badge"');
    expect(ruCardHtml).toContain('data-testid="portal-document-translation-disclaimer"');
    expect(ruCardHtml).toContain(
      "Автоматический перевод носит исключительно информационный характер. Юридически и медицински определяющим является оригинал на немецком языке.",
    );
    expect(ruCardHtml).toContain('data-testid="portal-document-card-open-original"');
    expect(ruCardHtml).toContain("Открыть оригинал (DE)");

    const ruPreviewNoticeHtml = renderToStaticMarkup(
      <PortalDocumentTranslationNotice
        isTranslated
        originalDocument={originalDoc}
        returnToTranslation={null}
        lang="ru"
        onOpenOriginal={() => {}}
        onReturnToTranslation={() => {}}
      />,
    );
    expect(ruPreviewNoticeHtml).toContain('data-testid="portal-document-preview-translation-disclaimer"');
    expect(ruPreviewNoticeHtml).toContain('data-testid="portal-document-preview-open-original"');
    expect(ruPreviewNoticeHtml).toContain("Открыть оригинал (DE)");

    const ruOriginalBarHtml = renderToStaticMarkup(
      <PortalDocumentTranslationNotice
        isTranslated={false}
        originalDocument={null}
        returnToTranslation={translatedDoc}
        lang="ru"
        onOpenOriginal={() => {}}
        onReturnToTranslation={() => {}}
      />,
    );
    expect(ruOriginalBarHtml).toContain('data-testid="portal-document-preview-original-bar"');
    expect(ruOriginalBarHtml).toContain("Оригинал документа (DE)");
    expect(ruOriginalBarHtml).toContain('data-testid="portal-document-preview-back-to-translation"');
    expect(ruOriginalBarHtml).toContain("Вернуться к переводу");

    state.lang = "de";
    const deCardHtml = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={workspaceWithTranslation} />,
    );
    expect(deCardHtml).toContain(
      "Die automatische Übersetzung dient ausschließlich der Orientierung. Rechtlich und medizinisch maßgeblich ist ausschließlich das deutsche Original.",
    );
    expect(deCardHtml).toContain("Original öffnen (DE)");

    const deOriginalBarHtml = renderToStaticMarkup(
      <PortalDocumentTranslationNotice
        isTranslated={false}
        originalDocument={null}
        returnToTranslation={translatedDoc}
        lang="de"
        onOpenOriginal={() => {}}
        onReturnToTranslation={() => {}}
      />,
    );
    expect(deOriginalBarHtml).toContain("Originaldokument (DE)");
    expect(deOriginalBarHtml).toContain("Zur Übersetzung");
  });

  it("renders native English and Spanish UI copy including translated document disclaimer and open-original controls", () => {
    const originalDoc: PortalDocumentItem = sampleWorkspace.releasedDocuments[0];
    const translatedDoc: PortalDocumentItem = {
      ...originalDoc,
      id: "doc-tr-en",
      auto_name: "Translation EN - Arztbrief Kardiologie",
      original_filename: "Translation_EN_Arztbrief_Kardiologie.pdf",
      art: "translated_document",
      category: "translation",
    };
    const workspaceWithTranslation = {
      ...sampleWorkspace,
      releasedDocuments: [translatedDoc, originalDoc],
    };

    setPortalLang("en");
    const enHtml = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={workspaceWithTranslation} />,
    );
    expect(enHtml).toContain("My documents");
    expect(enHtml).toContain("Upload documents");
    expect(enHtml).toContain("Shared with me");
    expect(enHtml).toContain("Preview");
    expect(enHtml).toContain("Download");
    expect(enHtml).toContain("Request translation");
    expect(enHtml).toContain("Open original (DE)");
    expect(enHtml).toContain(
      "Automatic translation is provided for orientation purposes only. Only the German original is legally and medically binding.",
    );

    const enOriginalBarHtml = renderToStaticMarkup(
      <PortalDocumentTranslationNotice
        isTranslated={false}
        originalDocument={null}
        returnToTranslation={translatedDoc}
        lang="en"
        onOpenOriginal={() => {}}
        onReturnToTranslation={() => {}}
      />,
    );
    expect(enOriginalBarHtml).toContain("Original document (DE)");
    expect(enOriginalBarHtml).toContain("Back to translation");

    setPortalLang("es");
    const esHtml = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={workspaceWithTranslation} />,
    );
    expect(esHtml).toContain("Mis documentos");
    expect(esHtml).toContain("Subir documentos");
    expect(esHtml).toContain("Documentos compartidos conmigo");
    expect(esHtml).toContain("Vista previa");
    expect(esHtml).toContain("Descargar");
    expect(esHtml).toContain("Solicitar traducción");
    expect(esHtml).toContain("Abrir original (DE)");
    expect(esHtml).toContain(
      "La traducción automática tiene carácter meramente orientativo. Únicamente el original en alemán es vinculante a efectos legales y médicos.",
    );

    const esOriginalBarHtml = renderToStaticMarkup(
      <PortalDocumentTranslationNotice
        isTranslated={false}
        originalDocument={null}
        returnToTranslation={translatedDoc}
        lang="es"
        onOpenOriginal={() => {}}
        onReturnToTranslation={() => {}}
      />,
    );
    expect(esOriginalBarHtml).toContain("Documento original (DE)");
    expect(esOriginalBarHtml).toContain("Volver a la traducción");
  });

  it("does not mount closed upload, translation, or preview dialogs on initial render", () => {
    const html = renderToStaticMarkup(
      <PatientDocumentsPage initialWorkspace={sampleWorkspace} />,
    );
    expect(html).not.toContain('data-testid="portal-document-preview-dialog"');
    expect(html).not.toContain('id="portal-document-upload-file"');
    expect(html).not.toContain('id="portal-translation-language"');
  });
});
