import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { LeadClientFormCloseBlockedBar } from "./lead-client-form-dialog";

const ru = (text: string) => text;
const de = (_ru: string, text: string) => text;

describe("LeadClientFormCloseBlockedBar", () => {
  it("renders a discard-and-close escape hatch in German when saving is blocked by validation", () => {
    const html = renderToStaticMarkup(
      <LeadClientFormCloseBlockedBar tx={de} onDiscardClose={() => undefined} />,
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain('data-testid="lead-client-form-close-blocked"');
    expect(html).toContain('data-testid="lead-client-form-discard-close"');
    expect(html).toContain("Ohne Speichern schließen");
  });

  it("renders the discard-and-close escape hatch in Russian", () => {
    const html = renderToStaticMarkup(
      <LeadClientFormCloseBlockedBar tx={ru} onDiscardClose={() => undefined} />,
    );
    expect(html).toContain("Закрыть без сохранения");
  });
});
