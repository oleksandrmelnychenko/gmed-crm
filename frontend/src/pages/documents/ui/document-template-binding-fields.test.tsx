import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { DOCUMENT_BINDING_FIELDS } from "@/pages/documents/model/document-bindings";
import { DocumentTemplateBindingFields } from "@/pages/documents/ui/document-template-binding-fields";

describe("DocumentTemplateBindingFields", () => {
  it("offers staff no consent-option checkbox for the consent form, only recipients and signing place", () => {
    const markup = renderToStaticMarkup(
      <DocumentTemplateBindingFields
        fields={DOCUMENT_BINDING_FIELDS.privacy_consents}
        bindings={{}}
        lang="ru"
        templateId="privacy_consents"
        onChange={vi.fn()}
      />,
    );

    expect(markup).not.toContain('type="checkbox"');
    expect(markup).not.toContain("Сбор, обработка и передача медицинских данных");
    expect(markup).not.toContain("WhatsApp");
    expect(markup).toContain("Дополнительные получатели данных");
    expect(markup).toContain("Место подписания");
  });

  it("renders responsive mobile cards alongside the desktop table for service lines with 16px mobile inputs", () => {
    const markup = renderToStaticMarkup(
      <DocumentTemplateBindingFields
        fields={DOCUMENT_BINDING_FIELDS.cost_estimate}
        bindings={{
          service_lines_text: JSON.stringify([
            { description: "Beratung", line_total: "150,00 EUR" },
          ]),
        }}
        lang="de"
        templateId="cost_estimate"
        onChange={vi.fn()}
      />,
    );

    expect(markup).toContain('data-testid="service-lines-mobile-cards"');
    expect(markup).toContain("lg:hidden");
    expect(markup).toContain("hidden overflow-x-auto rounded-md border border-border lg:block");
    expect(markup).toContain("text-base");
    expect(markup).toContain("Beratung");
  });
});
