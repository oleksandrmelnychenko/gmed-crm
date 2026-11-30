import { describe, expect, it } from "vitest";

import type { DocumentItem } from "@/pages/documents/model/types";

import { withConvertedOrderDocuments } from "./lead-wizard";

const document = (id: string, fields: Partial<DocumentItem>) =>
  ({ id, created_at: "2026-11-30T10:00:00Z", is_latest_version: true, status: "active", ...fields }) as DocumentItem;

describe("withConvertedOrderDocuments", () => {
  it("lists the set a converted lead produced from its order (release QA 2026-11-30)", () => {
    const kv = document("kv", { generated_template_id: "order_cost_estimate", signed_at: "2026-11-30T11:00:00Z" });
    const vks = document("vks", { generated_template_id: "cost_estimate" });
    const gwg = document("gwg", { generated_template_id: "gwg_identification" });
    const clinicReport = document("report", { generated_template_id: null, art: "arztbrief" });
    const invoice = document("invoice", { generated_template_id: "invoice" });
    const merged = withConvertedOrderDocuments([], [kv, vks, gwg, clinicReport, invoice]);
    expect(merged.map((item) => item.id)).toEqual(["kv", "vks", "gwg"]);
  });

  it("keeps the lead's own list and adds no document twice", () => {
    const own = [document("ew", { generated_template_id: "single_order" })];
    expect(withConvertedOrderDocuments(own, [])).toBe(own);
    expect(withConvertedOrderDocuments(own, [own[0], own[0]]).map((item) => item.id)).toEqual(["ew"]);
  });
});
