import { describe, expect, it } from "vitest";

import { contractStartEditable } from "./lead-contract-start";

describe("framework contract start date in the wizard", () => {
  it("stays editable until the contract is signed (owner 2026-11-30)", () => {
    expect(contractStartEditable(null)).toBe(true);
    expect(contractStartEditable({ status: "draft" })).toBe(true);
    expect(contractStartEditable({ status: "sent" })).toBe(true);
    expect(contractStartEditable({ status: "signed" })).toBe(false);
    expect(contractStartEditable({ status: "terminated" })).toBe(false);
    expect(contractStartEditable({ status: "expired" })).toBe(false);
  });
});
