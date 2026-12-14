import fs from "node:fs";
import path from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { runAsyncAction } from "./async-action";
import { ProviderSettlementDialog } from "./provider-settlement-dialog";
import { ProviderStatementDialog } from "./provider-statement-dialog";
import { filterProviderDocuments, filterProviderPositions } from "./table-model";
import type { CompanyProviderLiability, CompanyProviderPosition } from "./types";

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

const SAMPLE_LIABILITY: CompanyProviderLiability = {
  id: "liab-1",
  external_invoice_number: "EXT-2026-01",
  source_document_id: null,
  source_document_name: null,
  invoice_date: "2026-03-01",
  due_date: "2026-03-31",
  status: "open",
  paid_by: "agency",
  liability_kind: "payable",
  amount_gross: "119.00",
  company_paid_gross: "0.00",
  remaining_gross: "119.00",
  settlement_status: "unpaid",
  latest_payment_on: null,
  payment_count: 0,
  order_id: null,
  order_number: "ORD-101",
  patient_id: null,
  patient_pid: "P-100",
  patient_name: "Max Mustermann",
  provider_id: "prov-1",
  provider_name: "Charite Klinik",
};

const SAMPLE_PROVIDER_POSITION: CompanyProviderPosition = {
  provider_id: "prov-1",
  provider_name: "Charite Klinik",
  invoice_total_gross: "119.00",
  company_paid_gross: "0.00",
  payable_remaining_gross: "119.00",
  expected_remaining_gross: "0.00",
  in_review_remaining_gross: "0.00",
  invoice_count: 1,
  open_invoice_count: 1,
  in_review_invoice_count: 0,
  partial_invoice_count: 0,
  settled_invoice_count: 0,
  latest_payment_on: null,
};

describe("company-finance perf and dialog isolation", () => {
  it("runAsyncAction invokes onError and always invokes onFinally", async () => {
    const events: string[] = [];
    const result = await runAsyncAction(
      async () => {
        events.push("start");
        throw new Error("network");
      },
      (err) => {
        events.push(err instanceof Error ? err.message : "unknown");
      },
      () => {
        events.push("done");
      },
    );
    expect(result).toBeUndefined();
    expect(events).toEqual(["start", "network", "done"]);
  });

  it("mounts zero DOM when ProviderSettlementDialog and ProviderStatementDialog are closed", () => {
    const settlementMarkup = renderToStaticMarkup(
      <ProviderSettlementDialog
        liability={null}
        accounts={[]}
        locale="de-DE"
        onClose={() => undefined}
        onChanged={() => undefined}
      />,
    );
    expect(settlementMarkup).toBe("");

    const statementMarkup = renderToStaticMarkup(
      <ProviderStatementDialog
        provider={null}
        filters={{ currency: "EUR", from: "2026-01-01", to: "2026-12-31" }}
        locale="de-DE"
        onClose={() => undefined}
        onOpenInvoice={() => undefined}
      />,
    );
    expect(statementMarkup).toBe("");
  });

  it("filters provider documents and positions with pre-normalized search queries", () => {
    expect(filterProviderDocuments([SAMPLE_LIABILITY], "open", null, "  ext-2026-01  ")).toHaveLength(1);
    expect(filterProviderDocuments([SAMPLE_LIABILITY], "open", null, "nonexistent")).toHaveLength(0);
    expect(
      filterProviderPositions([SAMPLE_PROVIDER_POSITION], [SAMPLE_LIABILITY], "open", null, "  ORD-101  "),
    ).toHaveLength(1);
    expect(
      filterProviderPositions([SAMPLE_PROVIDER_POSITION], [SAMPLE_LIABILITY], "open", null, "missing"),
    ).toHaveLength(0);
  });

  it("lazy-loads secondary workspace tabs and provider dialogs without static imports", () => {
    const pageSource = fs.readFileSync(path.resolve(__dirname, "page.tsx"), "utf8");
    expect(pageSource).toContain('import("./accounts-workspace")');
    expect(pageSource).toContain('import("./concierge-expense-review-panel")');
    expect(pageSource).toContain('import("./provider-settlement-dialog")');
    expect(pageSource).toContain('import("./provider-statement-dialog")');
    expect(pageSource).not.toMatch(
      /^import\s+\{[^}]*(CompanyAccountsWorkspace|ConciergeExpenseReviewPanel|ProviderSettlementDialog|ProviderStatementDialog)/m,
    );
  });

  it("keeps replaceReviewedItem free of cross-component setState calls inside setQueue updater", () => {
    const panelSource = fs.readFileSync(
      path.resolve(__dirname, "concierge-expense-review-panel.tsx"),
      "utf8",
    );
    const fnMatch = panelSource.match(/function replaceReviewedItem[\s\S]*?\n {2}\}/);
    expect(fnMatch).not.toBeNull();
    expect(fnMatch?.[0]).not.toContain("setQueue((");
    expect(fnMatch?.[0]).toContain("queueRef.current");
  });
});
