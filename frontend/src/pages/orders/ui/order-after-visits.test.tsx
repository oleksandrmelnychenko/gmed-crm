import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import {
  VisitClinicInvoiceUploadButton,
  buildVisitClinicInvoiceTarget,
  portalBadgeMeta,
} from "./order-after-visits";

describe("buildVisitClinicInvoiceTarget", () => {
  it("extracts visit provider, date, and completion flag", () => {
    expect(
      buildVisitClinicInvoiceTarget({
        id: "appt-1",
        provider_id: "prov-1",
        provider_name: "ISAR Klinikum",
        date: "2026-12-08",
        status: "completed",
      }),
    ).toEqual({
      id: "appt-1",
      providerId: "prov-1",
      providerName: "ISAR Klinikum",
      date: "2026-12-08",
      completed: true,
    });

    expect(
      buildVisitClinicInvoiceTarget({
        id: "appt-2",
        provider_id: undefined,
        provider_name: null,
        date: "2026-12-12",
        status: "confirmed",
      }),
    ).toEqual({
      id: "appt-2",
      providerId: null,
      providerName: null,
      date: "2026-12-12",
      completed: false,
    });
  });
});

describe("VisitClinicInvoiceUploadButton", () => {
  const sampleVisit = {
    id: "appt-1",
    provider_id: "prov-1",
    provider_name: "ISAR Klinikum",
    date: "2026-12-08",
    status: "completed",
  };

  it("renders matching outline upload button in RU and DE", () => {
    const ru = renderToStaticMarkup(
      <VisitClinicInvoiceUploadButton
        visit={sampleVisit}
        lang="ru"
        onUploadClinicInvoice={() => {}}
      />,
    );
    expect(ru).toContain('data-testid="order-after-visit-upload-invoice"');
    expect(ru).toContain("Загрузить счёт");
    expect(ru).not.toContain('disabled=""');

    const de = renderToStaticMarkup(
      <VisitClinicInvoiceUploadButton
        visit={sampleVisit}
        lang="de"
        disabled
        onUploadClinicInvoice={() => {}}
      />,
    );
    expect(de).toContain('data-testid="order-after-visit-upload-invoice"');
    expect(de).toContain("Rechnung hochladen");
    expect(de).toContain('disabled=""');
  });
});

describe("portalBadgeMeta", () => {
  const baseDoc = {
    id: "doc-1",
    appointment_id: "appt-1",
    auto_name: "Befund",
    original_filename: "befund.pdf",
    is_medical: true,
    status: "active",
    created_at: "2026-12-08T10:00:00Z",
  };

  it("returns localized portal badges for released, draft, and internal documents", () => {
    expect(
      portalBadgeMeta({ ...baseDoc, has_active_portal_release: true }, false)?.label,
    ).toBe("В портале");
    expect(
      portalBadgeMeta({ ...baseDoc, has_active_portal_release: true }, true)?.label,
    ).toBe("Im Portal");

    expect(
      portalBadgeMeta({ ...baseDoc, visibility: "patient_visible", status: "draft" }, false)
        ?.label,
    ).toBe("Черновик портала");
    expect(
      portalBadgeMeta({ ...baseDoc, visibility: "patient_visible", status: "draft" }, true)
        ?.label,
    ).toBe("Portal-Entwurf");

    expect(
      portalBadgeMeta({ ...baseDoc, visibility: "internal" }, false)?.label,
    ).toBe("Только GMED");
    expect(
      portalBadgeMeta({ ...baseDoc, visibility: "internal" }, true)?.label,
    ).toBe("Nur intern");
  });

  it("returns null when portal metadata is absent", () => {
    expect(portalBadgeMeta(baseDoc, false)).toBeNull();
  });
});
