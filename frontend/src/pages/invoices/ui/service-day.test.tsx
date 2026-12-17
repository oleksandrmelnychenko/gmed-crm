import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { ServiceDay } from "./service-day";

describe("invoice service day", () => {
  it("shows the entire period, including across the Berlin clock change", () => {
    const html = renderToStaticMarkup(<ServiceDay date="2026-03-28" until="2026-03-30" />);
    expect(html).toContain("28.03.2026–30.03.2026");
  });

  it("shows a single day once and omits an absent day", () => {
    const single = renderToStaticMarkup(<ServiceDay date="2026-12-17" />);
    expect(single).toContain("17.12.2026");
    for (const until of ["2026-12-17", "2026-12-15"]) {
      expect(renderToStaticMarkup(<ServiceDay date="2026-12-17" until={until} />)).toBe(single);
    }
    expect(renderToStaticMarkup(<ServiceDay until="2026-12-18" />)).toBe("");
  });
});
