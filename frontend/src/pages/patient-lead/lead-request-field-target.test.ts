import { describe, expect, it } from "vitest";

import type { LeadRequest, LeadRequestBilling, LeadRequestRepresentative } from "./lead-request-api";
import { keyLockedForViewer, missingFieldKeys, missingListKeys, recipientIsPayer, recipientKeyOfPayerKey, representativeQuestionId } from "./lead-request-field-target";

describe("links of missing items to their fields", () => {
  it("parses block R's keys to the input id of the representative's answer", () => {
    expect(representativeQuestionId("representative:3f2a-77:relation_to_country")).toEqual({ id: "representative-3f2a-77-relation_to_country", person: "3f2a-77" });
    expect(representativeQuestionId("funds_source")).toBeNull();
    expect(representativeQuestionId("representative:x")).toBeNull();
    expect(representativeQuestionId("representative:a:b:c")).toBeNull();
    expect(representativeQuestionId('representative:a"]:b')).toBeNull();
  });

  it("maps a payer key to the recipient's field when the recipient is the payer", () => {
    expect(recipientKeyOfPayerKey("payer_email")).toBe("recipient_email");
    expect(recipientKeyOfPayerKey("payer_country")).toBe("recipient_country");
    expect(recipientKeyOfPayerKey("payer_phone")).toBe("recipient_phone");
    expect(recipientKeyOfPayerKey("payer_citizenships")).toBeNull();
    expect(recipientKeyOfPayerKey("payer_email_or_phone")).toBeNull();
    expect(recipientKeyOfPayerKey("first_name")).toBeNull();
    expect([...missingFieldKeys(["payer_email", "payer_citizenships"], true)]).toEqual(["payer_email", "recipient_email", "payer_citizenships"]);
    expect([...missingFieldKeys(["payer_email"], false)]).toEqual(["payer_email"]);
  });

  it("lists a payer key of the paying recipient as the recipient's field, once (QA 2026-10-24, C-1)", () => {
    const keys = ["recipient_country", "recipient_email", "payer_country", "payer_email", "payer_citizenships"];
    expect(missingListKeys(keys, true)).toEqual(["recipient_country", "recipient_email", "payer_citizenships"]);
    expect(missingListKeys(["payer_country"], true)).toEqual(["recipient_country"]);
    expect(missingListKeys(keys, false)).toEqual(keys);
  });

  it("knows a paying third-party recipient from the request", () => {
    const billing = (invoice_recipient: string, is_payer: boolean | null) =>
      ({ billing: { invoice_recipient, invoice_recipient_is_payer: is_payer, recipient: null } as unknown as LeadRequestBilling });
    expect(recipientIsPayer(billing("third_party", true))).toBe(true);
    expect(recipientIsPayer(billing("third_party", false))).toBe(false);
    expect(recipientIsPayer(billing("self", true))).toBe(false);
    expect(recipientIsPayer({ billing: null })).toBe(false);
  });

  it("lets the other parent's own locked answers hold no Next of this parent (QA 2026-12-08, T9-01)", () => {
    const person = (id: string, slot: "rep1" | "rep2", mine: boolean, lockedBy: "login" | "staff" | null) =>
      ({ id, slot, mine, email_locked_reason: lockedBy }) as unknown as LeadRequestRepresentative;
    const request = (accessKind: "self" | "guardian" | "staff", other: "login" | "staff" | null = "login") =>
      ({
        access_kind: accessKind,
        representation: { representatives: [person("paula", "rep1", true, "login"), person("adam", "rep2", false, other)] },
      }) as unknown as Pick<LeadRequest, "access_kind" | "representation">;
    for (const key of ["rep2_pep_self", "rep2_pep_related", "rep2_sanctions_links", "rep2_pep_office"]) {
      expect(keyLockedForViewer(request("guardian"), key)).toBe(true);
    }
    expect(keyLockedForViewer(request("guardian"), "representative:adam:birth_place")).toBe(true);
    expect(keyLockedForViewer(request("guardian"), "R:representative:adam:pep_self")).toBe(true);
    expect(keyLockedForViewer(request("guardian"), "rep1_pep_self")).toBe(false);
    expect(keyLockedForViewer(request("guardian"), "representative:paula:pep_self")).toBe(false);
    expect(keyLockedForViewer(request("guardian"), "rep2_id_upload")).toBe(false);
    expect(keyLockedForViewer(request("guardian"), "rep2_first_name")).toBe(false);
    expect(keyLockedForViewer(request("guardian"), "first_name")).toBe(false);
    expect(keyLockedForViewer(request("guardian"), "A:funds_source")).toBe(false);
    expect(keyLockedForViewer(request("guardian", "staff"), "rep2_pep_self")).toBe(false);
    expect(keyLockedForViewer(request("staff"), "rep2_pep_self")).toBe(false);
    expect(keyLockedForViewer(request("self"), "representative:adam:pep_self")).toBe(false);
    expect(keyLockedForViewer({ access_kind: "guardian" }, "rep2_pep_self")).toBe(false);
  });
});
