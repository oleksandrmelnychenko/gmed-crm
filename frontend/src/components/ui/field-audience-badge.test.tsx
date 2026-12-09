import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import {
  FieldAudienceBadge,
  fieldAudienceInputClass,
  FieldLabelWithAudience,
  fieldAudienceMeta,
} from "./field-audience-badge";

describe("FieldAudienceBadge", () => {
  it("renders internal badge copy and tooltips in RU and DE", () => {
    expect(fieldAudienceMeta("internal", "ru")).toEqual({
      label: "Только GMED",
      tooltip: "Пациент не видит это поле в портале и клиентских документах",
    });
    expect(fieldAudienceMeta("internal", "de")).toEqual({
      label: "Nur intern",
      tooltip: "Für den Patienten im Portal und in Kundendokumenten nicht sichtbar",
    });

    const ruHtml = renderToStaticMarkup(<FieldAudienceBadge audience="internal" lang="ru" />);
    expect(ruHtml).toContain('data-testid="field-audience-badge-internal"');
    expect(ruHtml).toContain('data-audience="internal"');
    expect(ruHtml).toContain("Только GMED");
    expect(ruHtml).toContain('title="Пациент не видит это поле в портале и клиентских документах"');
    expect(ruHtml).toContain(
      'aria-label="Только GMED: Пациент не видит это поле в портале и клиентских документах"',
    );

    const deHtml = renderToStaticMarkup(<FieldAudienceBadge audience="internal" lang="de" />);
    expect(deHtml).toContain("Nur intern");
    expect(deHtml).toContain(
      'title="Für den Patienten im Portal und in Kundendokumenten nicht sichtbar"',
    );
  });

  it("renders patient-visible badge copy and tooltips in RU and DE", () => {
    expect(fieldAudienceMeta("patient", "ru")).toEqual({
      label: "Видно пациенту",
      tooltip: "Отображается пациенту в портале или печатных документах для клиента",
    });
    expect(fieldAudienceMeta("patient", "de")).toEqual({
      label: "Für Patient sichtbar",
      tooltip: "Für den Patienten im Portal oder in Kundendokumenten sichtbar",
    });

    const ruHtml = renderToStaticMarkup(<FieldAudienceBadge audience="patient" lang="ru" />);
    expect(ruHtml).toContain('data-testid="field-audience-badge-patient"');
    expect(ruHtml).toContain('data-audience="patient"');
    expect(ruHtml).toContain("Видно пациенту");
    expect(ruHtml).toContain(
      'title="Отображается пациенту в портале или печатных документах для клиента"',
    );

    const deHtml = renderToStaticMarkup(<FieldAudienceBadge audience="patient" lang="de" />);
    expect(deHtml).toContain("Für Patient sichtbar");
    expect(deHtml).toContain(
      'title="Für den Patienten im Portal oder in Kundendokumenten sichtbar"',
    );
  });

  it("pairs a field label with its audience badge via FieldLabelWithAudience", () => {
    const html = renderToStaticMarkup(
      <FieldLabelWithAudience audience="patient" lang="ru">
        Примечание в счёте
      </FieldLabelWithAudience>,
    );
    expect(html).toContain("Примечание в счёте");
    expect(html).toContain('data-testid="field-audience-badge-patient"');
    expect(html).toContain("Видно пациенту");
  });

  it("returns distinct calm input tint classes for patient vs internal fields", () => {
    const patientClass = fieldAudienceInputClass("patient");
    expect(patientClass).toContain("bg-sky-50/55");
    expect(patientClass).toContain("border-sky-200/80");
    expect(patientClass).toContain("focus-visible:border-sky-400/80");
    expect(patientClass).toContain("dark:bg-sky-950/25");

    const internalClass = fieldAudienceInputClass("internal");
    expect(internalClass).toContain("bg-muted/45");
    expect(internalClass).toContain("border-border/80");
    expect(internalClass).toContain("dark:bg-muted/25");
    expect(internalClass).not.toContain("sky");
  });
});
