import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import {
  autoTranslationLegalCopy,
  ScreenTranslateButton,
  ScreenTranslationDisclaimer,
  type ScreenTranslation,
} from "./screen-translation";

function mockTranslation(overrides: Partial<ScreenTranslation> = {}): ScreenTranslation {
  return {
    available: true,
    active: false,
    busy: false,
    failed: false,
    toggle: vi.fn(),
    tr: (value) => value,
    ...overrides,
  };
}

describe("ScreenTranslateButton and ScreenTranslationDisclaimer", () => {
  it("hides ScreenTranslationDisclaimer when translation is inactive", () => {
    const html = renderToStaticMarkup(
      <ScreenTranslationDisclaimer translation={mockTranslation({ active: false })} lang="ru" />,
    );
    expect(html).toBe("");
  });

  it("renders RU and DE legal disclaimer banner with one-click show-original button when active", () => {
    const ruHtml = renderToStaticMarkup(
      <ScreenTranslationDisclaimer translation={mockTranslation({ active: true })} lang="ru" />,
    );
    expect(ruHtml).toContain('data-testid="screen-translation-disclaimer"');
    expect(ruHtml).toContain(
      "Автоматический перевод носит исключительно информационный характер. Юридически и медицински определяющим является оригинал на немецком языке.",
    );
    expect(ruHtml).toContain('data-testid="screen-translation-show-original"');
    expect(ruHtml).toContain("Показать оригинал (DE)");

    const deHtml = renderToStaticMarkup(
      <ScreenTranslationDisclaimer translation={mockTranslation({ active: true })} lang="de" />,
    );
    expect(deHtml).toContain('data-testid="screen-translation-disclaimer"');
    expect(deHtml).toContain(
      "Die automatische Übersetzung dient ausschließlich der Orientierung. Rechtlich und medizinisch maßgeblich ist ausschließlich das deutsche Original.",
    );
    expect(deHtml).toContain("Original anzeigen (DE)");
  });

  it("renders explicit show-original label and legal tooltip on ScreenTranslateButton when active", () => {
    const inactiveRu = renderToStaticMarkup(
      <ScreenTranslateButton translation={mockTranslation({ active: false })} lang="ru" />,
    );
    expect(inactiveRu).toContain("Перевести");
    expect(inactiveRu).not.toContain('data-testid="screen-translation-mark"');

    const activeRu = renderToStaticMarkup(
      <ScreenTranslateButton translation={mockTranslation({ active: true })} lang="ru" />,
    );
    expect(activeRu).toContain('data-testid="screen-translation-mark"');
    expect(activeRu).toContain(`title="${autoTranslationLegalCopy("ru").shortTooltip}"`);
    expect(activeRu).toContain("Показать оригинал");

    const activeDe = renderToStaticMarkup(
      <ScreenTranslateButton translation={mockTranslation({ active: true })} lang="de" />,
    );
    expect(activeDe).toContain('data-testid="screen-translation-mark"');
    expect(activeDe).toContain(`title="${autoTranslationLegalCopy("de").shortTooltip}"`);
    expect(activeDe).toContain("Original anzeigen");
  });

  it("renders native EN and ES copy for ScreenTranslateButton and ScreenTranslationDisclaimer", () => {
    const enInactive = renderToStaticMarkup(
      <ScreenTranslateButton translation={mockTranslation({ active: false })} lang="en" />,
    );
    expect(enInactive).toContain("Translate");

    const enActive = renderToStaticMarkup(
      <>
        <ScreenTranslateButton translation={mockTranslation({ active: true })} lang="en" />
        <ScreenTranslationDisclaimer translation={mockTranslation({ active: true })} lang="en" />
      </>,
    );
    expect(enActive).toContain("Machine translation");
    expect(enActive).toContain("Show original");
    expect(enActive).toContain("Show original (DE)");
    expect(enActive).toContain("Only the German original is legally and medically binding.");

    const esInactive = renderToStaticMarkup(
      <ScreenTranslateButton translation={mockTranslation({ active: false })} lang="es" />,
    );
    expect(esInactive).toContain("Traducir");

    const esActive = renderToStaticMarkup(
      <>
        <ScreenTranslateButton translation={mockTranslation({ active: true })} lang="es" />
        <ScreenTranslationDisclaimer translation={mockTranslation({ active: true })} lang="es" />
      </>,
    );
    expect(esActive).toContain("Traducción automática");
    expect(esActive).toContain("Ver original");
    expect(esActive).toContain("Mostrar original (DE)");
    expect(esActive).toContain("Únicamente el original en alemán es vinculante a efectos legales y médicos.");
  });

  it("returns empty markup when translation is not available", () => {
    const html = renderToStaticMarkup(
      <ScreenTranslateButton translation={mockTranslation({ available: false })} lang="de" />,
    );
    expect(html).toBe("");
  });
});
