import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { DocumentItem } from "../model/types";
import { OrderPatientDocumentsPortalSummary } from "@/pages/orders/ui/order-existing-patient-documents";
import {
  DocumentPortalVisibilityBadge,
  DocumentSourceInstitutionField,
  documentPortalVisibilityPresentation,
  formatSourceProviderOptionLabel,
  resolveInitialSourceInstitutionMode,
  type SourceInstitutionProviderOption,
} from "./document-source-institution-field";

const PROVIDERS: SourceInstitutionProviderOption[] = [
  { id: "prov-charite", name: "Charité – Universitätsmedizin", address_city: "Berlin" },
  { id: "prov-vivantes", name: "Vivantes Klinikum", address_city: null },
];

describe("resolveInitialSourceInstitutionMode", () => {
  it("selects provider mode when source_provider_id is set", () => {
    expect(
      resolveInitialSourceInstitutionMode({
        sourceProviderId: "prov-charite",
        sourceInstitution: "",
        providers: PROVIDERS,
      }),
    ).toEqual({
      manual: false,
      sourceProviderId: "prov-charite",
      sourceInstitution: "Charité – Universitätsmedizin",
    });
  });

  it("keeps provider mode even when saved provider is not in active list", () => {
    expect(
      resolveInitialSourceInstitutionMode({
        sourceProviderId: "prov-archived",
        sourceInstitution: "Alte Klinik",
        providers: PROVIDERS,
      }),
    ).toEqual({
      manual: false,
      sourceProviderId: "prov-archived",
      sourceInstitution: "Alte Klinik",
    });
  });

  it("matches existing source_institution by provider name case-insensitively", () => {
    expect(
      resolveInitialSourceInstitutionMode({
        sourceProviderId: "",
        sourceInstitution: "  vivantes klinikum ",
        providers: PROVIDERS,
      }),
    ).toEqual({
      manual: false,
      sourceProviderId: "prov-vivantes",
      sourceInstitution: "Vivantes Klinikum",
    });
  });

  it("switches to manual mode when non-empty source_institution is not in provider catalog", () => {
    expect(
      resolveInitialSourceInstitutionMode({
        sourceProviderId: "",
        sourceInstitution: "Privatpraxis Dr. Müller",
        providers: PROVIDERS,
      }),
    ).toEqual({
      manual: true,
      sourceProviderId: "",
      sourceInstitution: "Privatpraxis Dr. Müller",
    });
  });

  it("defaults to provider mode when both fields are empty", () => {
    expect(
      resolveInitialSourceInstitutionMode({
        sourceProviderId: "",
        sourceInstitution: "",
        providers: PROVIDERS,
      }),
    ).toEqual({
      manual: false,
      sourceProviderId: "",
      sourceInstitution: "",
    });
  });
});

describe("DocumentSourceInstitutionField", () => {
  it("renders provider picker and RU manual checkbox by default", () => {
    const html = renderToStaticMarkup(
      <DocumentSourceInstitutionField
        id="src-ru"
        lang="ru"
        providers={PROVIDERS}
        sourceProviderId="prov-charite"
        sourceInstitution="Charité – Universitätsmedizin"
        onChange={() => undefined}
      />,
    );

    expect(html).toContain('data-document-source-institution-field="provider"');
    expect(html).toContain("Откуда документ");
    expect(html).toContain("Провайдера нет в базе (ввести вручную)");
    expect(html).toContain("Charité – Universitätsmedizin (Berlin)");
    expect(html).not.toContain('checked=""');
  });

  it("auto-selects manual checkbox in DE when source_institution is custom text", () => {
    const html = renderToStaticMarkup(
      <DocumentSourceInstitutionField
        id="src-de"
        lang="de"
        providers={PROVIDERS}
        sourceProviderId=""
        sourceInstitution="Praxis am Kurfürstendamm"
        onChange={() => undefined}
      />,
    );

    expect(html).toContain('data-document-source-institution-field="manual"');
    expect(html).toContain("Quelle / Einrichtung");
    expect(html).toContain("Anbieter nicht in der Datenbank (manuell eingeben)");
    expect(html).toContain('value="Praxis am Kurfürstendamm"');
    expect(html).toContain("checked");
  });

  it("formats provider option labels with optional city", () => {
    expect(formatSourceProviderOptionLabel(PROVIDERS[0])).toBe(
      "Charité – Universitätsmedizin (Berlin)",
    );
    expect(formatSourceProviderOptionLabel(PROVIDERS[1])).toBe("Vivantes Klinikum");
  });
});

describe("DocumentPortalVisibilityBadge & OrderPatientDocumentsPortalSummary", () => {
  it("maps all 4 portal visibility states cleanly in RU and DE", () => {
    expect(
      documentPortalVisibilityPresentation(
        { visibility: "patient_visible", status: "active", has_active_portal_release: true },
        "ru",
      ),
    ).toMatchObject({ kind: "released", tone: "success", label: "В портале" });

    expect(
      documentPortalVisibilityPresentation(
        { visibility: "patient_visible", status: "active", has_active_portal_release: false },
        "de",
      ),
    ).toMatchObject({ kind: "ready_not_released", tone: "warning", label: "Nicht im Portal" });

    expect(
      documentPortalVisibilityPresentation(
        { visibility: "patient_visible", status: "draft", has_active_portal_release: false },
        "ru",
      ),
    ).toMatchObject({ kind: "draft_not_in_portal", tone: "warning", label: "Черновик — не в портале" });

    expect(
      documentPortalVisibilityPresentation(
        { visibility: "internal", status: "active", has_active_portal_release: false },
        "de",
      ),
    ).toMatchObject({ kind: "internal_only", tone: "muted", label: "Nur intern" });
  });

  it("renders compact and full portal visibility badges", () => {
    const compactHtml = renderToStaticMarkup(
      <DocumentPortalVisibilityBadge
        document={{ visibility: "patient_visible", status: "active", has_active_portal_release: true }}
        lang="ru"
        compact
      />,
    );
    expect(compactHtml).toContain('data-portal-visibility-badge="released"');
    expect(compactHtml).toContain('aria-label="В портале"');

    const fullHtml = renderToStaticMarkup(
      <DocumentPortalVisibilityBadge
        document={{ visibility: "internal", status: "active", has_active_portal_release: false }}
        lang="ru"
      />,
    );
    expect(fullHtml).toContain('data-portal-visibility-badge="internal_only"');
    expect(fullHtml).toContain("Только GMED");
  });

  it("renders portal visibility summary in OrderPatientDocumentsPortalSummary", () => {
    const docs = [
      {
        id: "d-1",
        auto_name: "Befund.pdf",
        original_filename: "Befund.pdf",
        status: "active",
        visibility: "patient_visible",
        has_active_portal_release: true,
        is_latest_version: true,
      },
      {
        id: "d-2",
        auto_name: "Arztbrief.pdf",
        original_filename: null,
        status: "active",
        visibility: "patient_visible",
        has_active_portal_release: false,
        is_latest_version: true,
      },
      {
        id: "d-3",
        auto_name: "Interne_Notiz.pdf",
        original_filename: null,
        status: "active",
        visibility: "internal",
        has_active_portal_release: false,
        is_latest_version: true,
      },
      {
        id: "d-4",
        auto_name: "Archived.pdf",
        original_filename: null,
        status: "archived",
        visibility: "internal",
        has_active_portal_release: false,
        is_latest_version: true,
      },
    ] as unknown as DocumentItem[];

    const html = renderToStaticMarkup(
      <OrderPatientDocumentsPortalSummary documents={docs} lang="ru" />,
    );
    expect(html).toContain("Befund.pdf");
    expect(html).toContain("Arztbrief.pdf");
    expect(html).toContain("Interne_Notiz.pdf");
    expect(html).not.toContain("Archived.pdf");
    expect(html).toContain("В портале");
    expect(html).toContain("Не передан в портал");
    expect(html).toContain("Только GMED");
  });
});
