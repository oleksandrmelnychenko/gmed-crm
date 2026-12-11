import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { describe, expect, it } from "vitest";

const source = readFileSync(resolve(__dirname, "lead-identity-documents-block.tsx"), "utf8");

describe("lead identity scans open in the app (F-116)", () => {
  it("opens no tab of its own for an identity scan", () => {
    expect(source).not.toMatch(/window\.open\(/);
    expect(source).not.toMatch(/openDocumentPreview/);
  });

  it("shows the scan in an in-app dialog whose blob URL is revoked on close and unmount", () => {
    expect(source).toMatch(/createDocumentPreviewObjectUrl\(file\.id\)/);
    expect(source).toMatch(/revokeDocumentPreviewObjectUrl\(previewUrlRef\.current\)/);
    expect(source).toMatch(/useEffect\(\(\) => closePreview, \[closePreview\]\)/);
    expect(source).toMatch(/<DocumentPreviewSurface/);
  });
});
