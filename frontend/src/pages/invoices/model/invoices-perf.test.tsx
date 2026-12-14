import fs from "node:fs";
import path from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { runAsyncAction, runSequentially } from "./async-action";
import { formatMoneyInput } from "./document-terms";
import { formatQuantity } from "./final-invoice";
import { blankCreateForm } from "./invoice-model";
import { CreateCounterpartyInvoiceDialog } from "../ui/create-counterparty-invoice-dialog";
import { CreateInvoiceDialog } from "../ui/create-invoice-dialog";
import { DraftInvoiceEditorDialog } from "../ui/draft-invoice-editor";

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "de",
    useLang: () => ({
      lang: "de" as const,
      t: actual.t("de"),
      setLang: () => undefined,
    }),
  };
});

describe("invoices perf, async invariants, and lazy boundaries", () => {
  it("runAsyncAction awaits async onError before invoking onFinally", async () => {
    const timeline: string[] = [];
    await runAsyncAction(
      async () => {
        timeline.push("work");
        throw new Error("confirm_failed");
      },
      async () => {
        timeline.push("cleanup-start");
        await Promise.resolve();
        timeline.push("cleanup-end");
      },
      () => {
        timeline.push("finally");
      },
    );
    expect(timeline).toEqual(["work", "cleanup-start", "cleanup-end", "finally"]);
  });

  it("runSequentially executes items in order and stops early when a step returns false", async () => {
    const visited: string[] = [];
    await runSequentially(["a", "b", "c"], async (item) => {
      await Promise.resolve();
      visited.push(item);
      return item !== "b";
    });
    expect(visited).toEqual(["a", "b"]);
  });

  it("renders zero markup when heavy invoice dialogs are closed", () => {
    const createMarkup = renderToStaticMarkup(
      <CreateInvoiceDialog
        open={false}
        busy={false}
        dirty={false}
        optionsBusy={false}
        error={null}
        optionsError={null}
        form={blankCreateForm()}
        quotes={[]}
        selectedQuote={null}
        onOpenChange={() => undefined}
        onFormChange={() => undefined}
        onSubmit={() => undefined}
        onRetry={() => undefined}
      />,
    );
    expect(createMarkup).toBe("");

    const counterpartyMarkup = renderToStaticMarkup(
      <CreateCounterpartyInvoiceDialog
        open={false}
        onOpenChange={() => undefined}
        lang="de"
        onCreated={() => undefined}
      />,
    );
    expect(counterpartyMarkup).toBe("");

    const draftMarkup = renderToStaticMarkup(
      <DraftInvoiceEditorDialog
        open={false}
        onOpenChange={() => undefined}
        invoiceId="inv-1"
        currency="EUR"
        lang="de"
        canEditRecipient={false}
        onEditRecipient={() => undefined}
        onSaved={() => undefined}
      />,
    );
    expect(draftMarkup).toBe("");
  });

  it("preserves German currency and quantity formatting via cachedNumberFormat", () => {
    expect(formatMoneyInput(1234.5)).toBe("1.234,50");
    expect(formatMoneyInput(0)).toBe("0,00");
    expect(formatQuantity(2.5)).toBe("2,5");
    expect(formatQuantity(10)).toBe("10");
  });

  it("enforces lazy code-splitting boundaries and synchronous search typing", () => {
    const pageSource = fs.readFileSync(path.resolve(__dirname, "../page.tsx"), "utf8");
    expect(pageSource).toContain('import("./basket-billing/queue")');
    expect(pageSource).toContain('from "./basket-billing/api"');
    expect(pageSource).not.toContain('from "./basket-billing/queue"');

    const createDialogSource = fs.readFileSync(
      path.resolve(__dirname, "../ui/create-invoice-dialog.tsx"),
      "utf8",
    );
    expect(createDialogSource).toContain('import("./create-counterparty-invoice-dialog")');
    expect(createDialogSource).not.toMatch(/^import\s+.*create-counterparty-invoice-dialog/m);

    const incomingSource = fs.readFileSync(
      path.resolve(__dirname, "../ui/incoming-invoices.tsx"),
      "utf8",
    );
    expect(incomingSource).toContain('import("@/pages/company-finance/provider-settlement-dialog")');
    expect(incomingSource).not.toMatch(/^import\s+.*provider-settlement-dialog/m);

    const datevWorkspaceSource = fs.readFileSync(
      path.resolve(__dirname, "../datev/workspace.tsx"),
      "utf8",
    );
    expect(datevWorkspaceSource).toContain('import("./invoice-dialog")');
    expect(datevWorkspaceSource).not.toMatch(/^import\s+.*invoice-dialog/m);

    const listSectionSource = fs.readFileSync(
      path.resolve(__dirname, "../ui/sections/invoices-list-section.tsx"),
      "utf8",
    );
    expect(listSectionSource).not.toContain("startTransition");

    const dialogActionsSource = fs.readFileSync(
      path.resolve(__dirname, "use-invoice-dialog-actions.ts"),
      "utf8",
    );
    expect(dialogActionsSource).toContain("runSequentially");
    expect(dialogActionsSource).toContain("splitOrderBasketItem");
    expect(dialogActionsSource).not.toContain("splitOrderBasketItemsSequentially");
  });
});
