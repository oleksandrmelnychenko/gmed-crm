import { describe, expect, it } from "vitest";

import {
  canOfferImmediatePortalRelease,
  documentPortalStatusBadge,
  formatPortalReleaseWarning,
  immediatePortalReleaseLabel,
  portalVisibilityHint,
  resolveDocumentPortalStatus,
} from "./patient-document-portal-status";

describe("patient document portal-release status helpers", () => {
  it("classifies released, ready-but-unreleased, draft-not-in-portal, and internal documents", () => {
    expect(
      resolveDocumentPortalStatus({
        visibility: "patient_visible",
        status: "active",
        has_active_portal_release: true,
      }),
    ).toBe("released");

    expect(
      resolveDocumentPortalStatus({
        visibility: "patient_visible",
        status: "active",
        has_active_portal_release: false,
      }),
    ).toBe("ready_not_released");

    expect(
      resolveDocumentPortalStatus({
        visibility: "patient_visible",
        status: "draft",
        has_active_portal_release: false,
      }),
    ).toBe("draft_not_in_portal");

    expect(
      resolveDocumentPortalStatus({
        visibility: "internal",
        status: "active",
        has_active_portal_release: false,
      }),
    ).toBe("internal_only");

    expect(
      resolveDocumentPortalStatus({
        visibility: "patient_visible",
        status: "archived",
        has_active_portal_release: true,
      }),
    ).toBe("internal_only");
  });

  it("renders localized RU and DE status badges and draft tooltips", () => {
    expect(
      documentPortalStatusBadge(
        { visibility: "patient_visible", status: "active", has_active_portal_release: true },
        "ru",
      ),
    ).toMatchObject({ kind: "released", tone: "success", label: "В портале" });

    expect(
      documentPortalStatusBadge(
        { visibility: "patient_visible", status: "active", has_active_portal_release: true },
        "de",
      ),
    ).toMatchObject({ kind: "released", tone: "success", label: "Im Portal" });

    expect(
      documentPortalStatusBadge(
        { visibility: "patient_visible", status: "active", has_active_portal_release: false },
        "ru",
      ),
    ).toMatchObject({ kind: "ready_not_released", tone: "warning", label: "Не передан в портал" });

    const draftDe = documentPortalStatusBadge(
      { visibility: "patient_visible", status: "draft", has_active_portal_release: false },
      "de",
    );
    expect(draftDe).toMatchObject({
      kind: "draft_not_in_portal",
      tone: "warning",
      label: "Entwurf – nicht im Portal",
    });
    expect(draftDe?.tooltip).toContain("Aktiv");

    expect(
      documentPortalStatusBadge(
        { visibility: "internal", status: "active", has_active_portal_release: false },
        "ru",
      ),
    ).toBeNull();
  });

  it("controls immediate release eligibility and RU/DE visibility hints", () => {
    expect(
      canOfferImmediatePortalRelease({
        visibility: "patient_visible",
        status: "active",
        has_active_portal_release: false,
        has_active_patient_portal_user: true,
      }),
    ).toBe(true);
    expect(
      canOfferImmediatePortalRelease({
        visibility: "patient_visible",
        status: "draft",
        has_active_portal_release: false,
      }),
    ).toBe(false);
    expect(
      canOfferImmediatePortalRelease({
        visibility: "patient_visible",
        status: "active",
        has_active_portal_release: true,
      }),
    ).toBe(false);
    expect(
      canOfferImmediatePortalRelease({
        visibility: "patient_visible",
        status: "active",
        has_active_patient_portal_user: false,
      }),
    ).toBe(false);
    expect(
      canOfferImmediatePortalRelease({
        visibility: "internal",
        status: "active",
      }),
    ).toBe(false);

    expect(portalVisibilityHint({ visibility: "internal", status: "active" }, "ru")).toBeNull();
    expect(
      portalVisibilityHint({ visibility: "patient_visible", status: "draft" }, "ru"),
    ).toMatchObject({ tone: "warning" });
    expect(
      portalVisibilityHint({ visibility: "patient_visible", status: "active" }, "de"),
    ).toMatchObject({ tone: "info" });
    const nonReleaserRu = portalVisibilityHint(
      { visibility: "patient_visible", status: "active" },
      "ru",
      { canRelease: false },
    );
    expect(nonReleaserRu).toMatchObject({ tone: "info" });
    expect(nonReleaserRu?.text).not.toContain("галочку ниже");
    const nonReleaserDe = portalVisibilityHint(
      { visibility: "patient_visible", status: "active" },
      "de",
      { canRelease: false },
    );
    expect(nonReleaserDe).toMatchObject({ tone: "info" });
    expect(nonReleaserDe?.text).not.toContain("Option unten");
    expect(
      portalVisibilityHint(
        { visibility: "patient_visible", status: "active", has_active_portal_release: true },
        "ru",
      ),
    ).toMatchObject({ tone: "success" });
    expect(immediatePortalReleaseLabel("ru")).toBe("Сразу выпустить в портал");
    expect(immediatePortalReleaseLabel("de")).toBe("Sofort im Portal freigeben");
  });

  it("formats portal-release refusals as non-fatal RU/DE warnings without leaking raw English", () => {
    expect(
      formatPortalReleaseWarning(
        new Error("No active patient portal user is linked to this patient"),
        "ru",
      ),
    ).toBe("Документ сохранён, но не выпущен в портал: у пациента нет активного доступа в портал.");

    expect(
      formatPortalReleaseWarning(
        new Error("Draft documents cannot be released to the patient portal"),
        "de",
      ),
    ).toContain("Dokument gespeichert, aber nicht im Portal freigegeben");

    const unknownRu = formatPortalReleaseWarning(new Error("Unexpected upstream 502"), "ru");
    expect(unknownRu).not.toContain("Unexpected upstream");
    expect(unknownRu).toContain("Документ сохранён, но не выпущен в портал");
  });
});
