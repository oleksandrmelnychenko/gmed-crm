import { beforeEach, describe, expect, it, vi } from "vitest";

const shown = vi.hoisted(() => ({ snapshot: null as (() => unknown) | null }));

vi.mock("react", async (original) => ({
  ...(await original<typeof import("react")>()),
  useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => {
    shown.snapshot = snapshot;
    return snapshot();
  },
}));

import {
  closeDetachedDocument,
  closeDetachedDocumentOf,
  openDetachedDocument,
  openDetachedFile,
  useDetachedDocument as readDetachedDocument,
} from "./detached-document-store";

describe("detached document window", () => {
  beforeEach(() => closeDetachedDocument());

  it("shows a file that is not stored yet and keeps the window on a second click", () => {
    const file = new File(["%PDF-1.7"], "Rechnung 4711.pdf", { type: "application/pdf" });
    const key = openDetachedFile(file);
    const first = readDetachedDocument();
    expect(first).toMatchObject({ documentId: key, title: "Rechnung 4711.pdf", file });
    expect(openDetachedFile(file)).toBe(key);
    expect(readDetachedDocument()).toBe(first);
  });

  it("closes only the document it was asked to close", () => {
    const key = openDetachedFile(new File(["x"], "a.pdf", { type: "application/pdf" }));
    openDetachedDocument({ documentId: "doc-1", title: "Befund" });
    closeDetachedDocumentOf(key);
    expect(readDetachedDocument()).toMatchObject({ documentId: "doc-1" });
    closeDetachedDocumentOf("doc-1");
    expect(readDetachedDocument()).toBeNull();
  });
});
