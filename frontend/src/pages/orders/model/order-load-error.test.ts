import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import { orderDraftTarget, orderLoadErrorKey } from "./order-load-error";

const forbidden = (body: Record<string, unknown> | null) =>
  new ApiRequestError("Insufficient permissions", {
    status: 403,
    code: typeof body?.error === "string" ? body.error : "http_error",
    body,
  });

describe("order that cannot be opened", () => {
  it("names a wizard draft and links the patient's orders", () => {
    const error = forbidden({ error: "order_draft", patient_id: "p-1", lead_id: null });
    expect(orderLoadErrorKey(error)).toBe("orders_error_draft");
    expect(orderDraftTarget(error)).toEqual({
      href: "/patients/p-1?tab=orders",
      labelKey: "orders_error_draft_open_patient",
    });
  });

  it("links the request wizard of a draft that has a lead", () => {
    const error = forbidden({ error: "order_draft", patient_id: "p-1", lead_id: "l-1" });
    expect(orderDraftTarget(error)).toEqual({
      href: "/leads?lead=l-1",
      labelKey: "orders_error_draft_open_lead",
    });
  });

  it("keeps the plain refusal for any other 403", () => {
    const error = forbidden({ error: "Insufficient permissions" });
    expect(orderLoadErrorKey(error)).toBe("orders_error_no_access");
    expect(orderDraftTarget(error)).toBeNull();
    expect(orderDraftTarget(new Error("boom"))).toBeNull();
  });
});
