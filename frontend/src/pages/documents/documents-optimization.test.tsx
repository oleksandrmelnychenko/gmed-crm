import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "de" as const,
    useLang: () => ({ lang: "de" as const, t: actual.t("de"), setLang: () => {} }),
  };
});

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: { id: "u-1", role: "ceo" } }),
  useOptionalAuthUser: () => ({ id: "u-1", role: "ceo" }),
}));

import { runWithErrorHandling, runWithFinally } from "./model/async-runner";
import { BulkClassifyDialog } from "./ui/bulk-classify-dialog";
import { DocumentSignatureAction } from "./ui/document-signature-action";
import { DocumentTranslationDialog } from "./ui/document-translation-dialog";
import { DocumentValidityAction } from "./ui/document-validity";
import { DetachedDocumentHost } from "./ui/floating-viewer/detached-document-host";
import { FloatingDocumentViewerPanel } from "./ui/floating-viewer/floating-document-viewer";
import { PaperSignatureConfirmButton } from "./ui/paper-signature-confirm";
import { QuickGlossaryEntryDialog } from "./ui/quick-glossary-entry-dialog";
import { SignatureConnectionDialog } from "./ui/signature-connection-dialog";
import { TemplateImportDialog } from "./ui/template-import-dialog";

describe("documents optimization & closed-overlay isolation", () => {
  it("keeps heavy signature and floating PDF modules behind React.lazy boundaries", () => {
    const actionSource = readFileSync(
      resolve(__dirname, "ui/document-signature-action.tsx"),
      "utf8",
    );
    expect(actionSource).toContain('import("./document-signature-dialog")');
    expect(actionSource).not.toContain("signature-document-preview");
    expect(actionSource).not.toContain("document-signature-panel");

    const hostSource = readFileSync(
      resolve(__dirname, "ui/floating-viewer/detached-document-host.tsx"),
      "utf8",
    );
    expect(hostSource).toContain('import("./detached-document-viewer")');
    expect(hostSource).not.toContain("signature-document-preview");
    expect(hostSource).not.toContain("floating-document-viewer");
  });

  it("mounts zero dialog or PDF viewer DOM when overlays are closed", () => {
    expect(renderToStaticMarkup(<DetachedDocumentHost />)).toBe("");

    const signatureButtonMarkup = renderToStaticMarkup(
      <DocumentSignatureAction documentId="doc-1" title="Vertrag.pdf" />,
    );
    expect(signatureButtonMarkup).toContain("<button");
    expect(signatureButtonMarkup).not.toContain("<dialog");
    expect(signatureButtonMarkup).not.toContain("Skribble");

    expect(
      renderToStaticMarkup(
        <BulkClassifyDialog
          open={false}
          onOpenChange={vi.fn()}
          documentIds={["doc-1"]}
          categories={[]}
          arts={[]}
          onCompleted={vi.fn()}
        />,
      ),
    ).toBe("");

    expect(
      renderToStaticMarkup(
        <DocumentTranslationDialog
          documentId="doc-1"
          title="Befund.pdf"
          open={false}
          onOpenChange={vi.fn()}
        />,
      ),
    ).toBe("");

    expect(
      renderToStaticMarkup(
        <TemplateImportDialog
          open={false}
          onOpenChange={vi.fn()}
          onCatalogChanged={vi.fn()}
        />,
      ),
    ).toBe("");

    expect(
      renderToStaticMarkup(
        <QuickGlossaryEntryDialog
          open={false}
          onOpenChange={vi.fn()}
          lang="de"
        />,
      ),
    ).toBe("");

    const connectionMarkup = renderToStaticMarkup(
      <SignatureConnectionDialog canConfigure onChanged={vi.fn()} />,
    );
    expect(connectionMarkup).toContain("<button");
    expect(connectionMarkup).not.toContain("<form");

    const paperConfirmMarkup = renderToStaticMarkup(
      <PaperSignatureConfirmButton
        documentId="doc-1"
        title="Vertrag.pdf"
        lang="de"
      />,
    );
    expect(paperConfirmMarkup).toContain("data-paper-signature-confirm");
    expect(paperConfirmMarkup).not.toContain("<form");

    const validityMarkup = renderToStaticMarkup(
      <DocumentValidityAction
        document={{
          id: "doc-1",
          order_id: "ord-1",
          generated_template_id: "order_cost_estimate",
          valid_until: "2026-01-01",
          validity_status: "expired",
          is_latest_version: true,
        }}
        busyId={null}
        onExtend={vi.fn()}
        title="Kostenvoranschlag"
      />,
    );
    expect(validityMarkup).toContain('data-testid="extend-document-validity-doc-1"');
    expect(validityMarkup).not.toContain("<form");
  });

  it("renders FloatingDocumentViewerPanel with semantic open dialog and UA resets", () => {
    const markup = renderToStaticMarkup(
      <FloatingDocumentViewerPanel
        title="Befund.pdf"
        page={null}
        busy={false}
        onPage={vi.fn()}
        onClose={vi.fn()}
        tx={(_ru, de) => de}
      >
        <div>Body</div>
      </FloatingDocumentViewerPanel>,
    );
    expect(markup).toMatch(/^<dialog open=""/);
    expect(markup).toContain("inset-auto");
    expect(markup).toContain("m-0");
    expect(markup).toContain("p-0");
    expect(markup).toContain("bg-card");
    expect(markup).toContain("text-foreground");
  });

  it("associates extracted text textarea with its label and applies content-visibility to versions", () => {
    const workspaceSource = readFileSync(
      resolve(__dirname, "ui/sections/document-detail-workspace.tsx"),
      "utf8",
    );
    expect(workspaceSource).toContain('htmlFor="document-extracted-text"');
    expect(workspaceSource).toContain('id="document-extracted-text"');
    expect(workspaceSource).toContain("[content-visibility:auto]");
  });

  it("runs finally callbacks reliably in documents async-runner", async () => {
    let finallyCalls = 0;
    const value = await runWithFinally(
      async () => 42,
      () => {
        finallyCalls += 1;
      },
    );
    expect(value).toBe(42);
    expect(finallyCalls).toBe(1);

    let captured = "";
    await runWithErrorHandling(
      async () => {
        throw new Error("failure");
      },
      (err) => {
        captured = err instanceof Error ? err.message : String(err);
      },
      () => {
        finallyCalls += 1;
      },
    );
    expect(captured).toBe("failure");
    expect(finallyCalls).toBe(2);
  });
});
