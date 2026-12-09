import { describe, expect, it } from "vitest";

import {
  blankContractForm,
  canDeleteContractStatus,
  contractActionErrorMessage,
  contractConditionsText,
  contractToStatusForm,
  contractsPermissions,
  deleteContractErrorMessage,
  parseContractConditionsText,
  formatCurrency,
  formatDate,
  formatDateTime,
  formatQuantity,
  orderOptionLabel,
  listAgencyServicePriceChoices,
  resolveAgencyServicePrice,
  validateCreateContractForm,
  validateContractStatusForm,
  canTerminateContractStatus,
  CONTRACT_MANUAL_STATUSES,
  CONTRACT_STATUSES,
  quoteValidityPassed,
  selectableQuoteStatuses,
  isQuoteSuperseded,
  isValidTerminationReason,
  QUOTE_FILTER_STATUSES,
  QUOTE_STATUSES,
  type ContractFormValidationMessages,
} from "./contracts-model";
import type { AgencyServiceItem, ContractItem } from "./types";
import { appDateKey } from "@/lib/app-time-zone";

describe("orderOptionLabel (QA C2-05)", () => {
  const order = { id: "o1", order_number: "A-20261012-0007", patient_id: "", patient_name: "Mia Muster", patient_pid: "", phase: "intake", status: "active" };
  it("leaves out the patient number a lead's order does not have", () => {
    expect(orderOptionLabel(order)).toBe("A-20261012-0007 · Mia Muster");
    expect(orderOptionLabel({ ...order, patient_pid: "P-20261012-0005" })).toBe("A-20261012-0007 · P-20261012-0005 · Mia Muster");
  });
});

describe("formatQuantity", () => {
  it("writes quote quantities German style like the order card", () => {
    expect(formatQuantity("2.5")).toBe("2,5");
    expect(formatQuantity(3)).toBe("3");
    expect(formatQuantity("1.2500")).toBe("1,25");
  });
});

describe("formatCurrency", () => {
  it("formats amounts in the provided currency and falls back to EUR", () => {
    expect(formatCurrency(1250)).toContain("€");
    expect(formatCurrency(1250, null)).toContain("€");
    expect(formatCurrency(1250, "")).toContain("€");
    expect(formatCurrency(1250, "USD")).toContain("$");
    expect(formatCurrency(1250, "USD")).not.toContain("€");
    expect(formatCurrency(1250, "chf")).toContain("CHF");
    expect(formatCurrency(1250, "chf")).not.toContain("€");
  });
});

const messages: ContractFormValidationMessages = {
  invalidConditionsJson: "Conditions must be valid JSON.",
  invalidDate: "Please check the date fields.",
  invalidDateTime: "Please check the signed-at field.",
  invalidPatient: "Please choose a valid patient.",
  invalidStatus: "Please choose a valid status.",
  patientRequired: "Patient is required.",
  requiredFields: "Please fill in the required contract fields.",
  sessionExpired: "Session expired.",
};

const datedService: AgencyServiceItem = {
  id: "service-1",
  service_key: "concierge_day",
  service_name: "Concierge day",
  description: null,
  unit_label: "day",
  unit_price: "100",
  currency: "EUR",
  vat_rate: "19",
  is_active: true,
  valid_from: "2026-01-01",
  valid_to: null,
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
  price_versions: [
    {
      id: "price-1",
      name: "2026 H1",
      unit_price: "100",
      currency: "EUR",
      vat_rate: "19",
      valid_from: "2026-01-01",
      valid_to: "2026-06-30",
      created_at: "2026-01-01T00:00:00Z",
    },
    {
      id: "price-2",
      name: "2026 H2",
      unit_price: "125",
      currency: "EUR",
      vat_rate: "19",
      valid_from: "2026-07-01",
      valid_to: null,
      created_at: "2026-06-01T00:00:00Z",
    },
  ],
};

describe("resolveAgencyServicePrice", () => {
  it("selects the price version active on the business date", () => {
    expect(resolveAgencyServicePrice(datedService, "2026-06-30")?.id).toBe("price-1");
    expect(resolveAgencyServicePrice(datedService, "2026-07-01")?.id).toBe("price-2");
    expect(resolveAgencyServicePrice(datedService, "2026-08-15")?.unit_price).toBe("125");
  });

  it("returns no price when neither history nor the catalog row covers the date", () => {
    expect(resolveAgencyServicePrice(datedService, "2025-12-31")).toBeNull();
  });
});

describe("listAgencyServicePriceChoices", () => {
  it("returns every version and marks the automatic price for the commercial date", () => {
    const choices = listAgencyServicePriceChoices(datedService, "2026-07-01");

    expect(choices.map((choice) => choice.id)).toEqual(["price-2", "price-1"]);
    expect(choices.find((choice) => choice.is_effective)?.id).toBe("price-2");
    expect(choices.every((choice) => !choice.is_catalog_fallback)).toBe(true);
  });

  it("keeps a legacy catalog price selectable when it has no version rows", () => {
    const choices = listAgencyServicePriceChoices({
      ...datedService,
      price_versions: [],
      unit_price: "95",
      valid_from: "2026-01-01",
      valid_to: null,
    }, "2026-08-01");

    expect(choices).toHaveLength(1);
    expect(choices[0]).toMatchObject({
      id: "",
      unit_price: "95",
      is_catalog_fallback: true,
      is_effective: true,
    });
  });

  it("includes the catalog fallback when dated versions leave a gap", () => {
    const choices = listAgencyServicePriceChoices({
      ...datedService,
      unit_price: "110",
      valid_from: "2026-01-01",
      valid_to: null,
      price_versions: datedService.price_versions?.map((version) => (
        version.id === "price-2"
          ? { ...version, valid_from: "2026-08-01" }
          : version
      )),
    }, "2026-07-15");

    expect(choices.map((choice) => choice.id)).toEqual(["price-2", "price-1", ""]);
    expect(choices.find((choice) => choice.is_effective)).toMatchObject({
      id: "",
      unit_price: "110",
      is_catalog_fallback: true,
    });
  });

  it("does not expose an inactive legacy fallback as a selectable price", () => {
    expect(listAgencyServicePriceChoices({
      ...datedService,
      price_versions: [],
      valid_from: "2026-02-01",
    }, "2026-01-15")).toEqual([]);
  });
});

describe("validateCreateContractForm", () => {
  it("returns user-facing required field errors before the API can return 422", () => {
    expect(validateCreateContractForm(blankContractForm(), messages)).toBe(
      "Patient is required.",
    );
  });

  it("accepts plain-text notes (screens QA 2026-11-12, E F15)", () => {
    expect(
      validateCreateContractForm(
        { ...blankContractForm("patient-1"), conditionsText: "Patient wünscht Termine vormittags" },
        messages,
      ),
    ).toBe("");
  });

  it("defaults the start to today while keeping the contract open-ended", () => {
    expect(validateCreateContractForm(blankContractForm("patient-1"), messages)).toBe("");
    expect(blankContractForm("patient-1").validFrom).toBe(appDateKey());
    expect(blankContractForm("patient-1")).not.toHaveProperty("validTo");
  });

  it("requires a real start date and accepts a future date independently of signing", () => {
    const form = blankContractForm("patient-1");
    for (const validFrom of ["", "2026-02-30", "not-a-date"]) {
      expect(validateCreateContractForm({ ...form, validFrom }, messages)).toBe(messages.invalidDate);
    }
    expect(validateCreateContractForm({ ...form, validFrom: "2030-01-15", signedAt: "" }, messages)).toBe("");
  });
});

describe("validateContractStatusForm", () => {
  it("never refuses the notes text", () => {
    expect(validateContractStatusForm({ conditionsText: "{not json" }, messages)).toBe("");
    expect(validateContractStatusForm({ conditionsText: "" }, messages)).toBe("");
  });

  it("stores plain text as a note and keeps a JSON object as typed", () => {
    expect(parseContractConditionsText("  Termine vormittags ")).toEqual({ notes: "Termine vormittags" });
    expect(parseContractConditionsText("{not json")).toEqual({ notes: "{not json" });
    expect(parseContractConditionsText('{"discount": 5}')).toEqual({ discount: 5 });
    expect(parseContractConditionsText("   ")).toBeUndefined();
    expect(contractConditionsText({ notes: "Termine vormittags" })).toBe("Termine vormittags");
    expect(contractConditionsText({ portal_enabled: true })).toBe('{\n  "portal_enabled": true\n}');
    expect(contractConditionsText(null)).toBe("");
    // The form text of stored conditions gives the same conditions back.
    for (const stored of [{ notes: "x" }, { discount: 5, notes: "y" }]) {
      expect(parseContractConditionsText(contractConditionsText(stored))).toEqual(stored);
    }
  });
});

describe("framework contract termination", () => {
  it("never offers terminated or expired as a manual status", () => {
    expect(CONTRACT_MANUAL_STATUSES).toEqual(["draft", "sent", "signed"]);
  });

  it("allows termination only for signed or sent contracts", () => {
    expect(canTerminateContractStatus("signed")).toBe(true);
    expect(canTerminateContractStatus("sent")).toBe(true);
    for (const status of ["draft", "terminated", "expired"]) {
      expect(canTerminateContractStatus(status)).toBe(false);
    }
  });

  it("requires a trimmed reason of 3 to 1000 characters", () => {
    expect(isValidTerminationReason("  ab ")).toBe(false);
    expect(isValidTerminationReason(" abc ")).toBe(true);
    expect(isValidTerminationReason("x".repeat(1000))).toBe(true);
    expect(isValidTerminationReason("x".repeat(1001))).toBe(false);
  });
});

describe("unsigned draft framework contract deletion (T6-05)", () => {
  it("allows deleting only unsigned draft contracts", () => {
    expect(canDeleteContractStatus({ status: "draft", signed_at: null })).toBe(true);
    expect(canDeleteContractStatus({ status: "draft", signed_at: "2026-12-01T10:00:00Z" })).toBe(false);
    for (const status of ["sent", "signed", "terminated", "expired"]) {
      expect(canDeleteContractStatus({ status, signed_at: null })).toBe(false);
    }
    expect(canDeleteContractStatus(null)).toBe(false);
  });

  it("restricts framework contract deletion permission to CEO and Patient Manager", () => {
    expect(contractsPermissions("ceo").canDeleteContract).toBe(true);
    expect(contractsPermissions("patient_manager").canDeleteContract).toBe(true);
    expect(contractsPermissions("billing").canDeleteContract).toBe(false);
    expect(contractsPermissions("ceo_assistant").canDeleteContract).toBe(false);
    expect(contractsPermissions("sales").canDeleteContract).toBe(false);
  });

  it("maps backend refusal codes and messages into RU and DE copy", () => {
    const statusErr = { code: "framework_contract_delete_status_blocked", body: {} };
    expect(deleteContractErrorMessage(statusErr, "ru", "Ошибка")).toContain("неподписанный черновик");
    expect(deleteContractErrorMessage(statusErr, "de", "Fehler")).toContain("nicht unterschriebene Entwürfe");

    const ordersErr = { code: "framework_contract_has_linked_orders", body: {} };
    expect(deleteContractErrorMessage(ordersErr, "ru", "Ошибка")).toContain("связаны заказы");
    expect(deleteContractErrorMessage(ordersErr, "de", "Fehler")).toContain("Aufträge");

    const docErr = { code: "framework_contract_has_signed_document", body: {} };
    expect(deleteContractErrorMessage(docErr, "ru", "Ошибка")).toContain("подписанный документ");
    expect(deleteContractErrorMessage(docErr, "de", "Fehler")).toContain("Signaturanfrage");

    const forbiddenErr = Object.assign(new Error("Insufficient permissions"), { status: 403 });
    expect(deleteContractErrorMessage(forbiddenErr, "ru", "Ошибка")).toContain("Недостаточно прав");
    expect(deleteContractErrorMessage(forbiddenErr, "de", "Fehler")).toContain("Keine Berechtigung");

    const notFoundErr = Object.assign(new Error("Framework contract not found"), { status: 404 });
    expect(deleteContractErrorMessage(notFoundErr, "ru", "Ошибка")).toBe("Рамочный договор не найден.");
    expect(deleteContractErrorMessage(notFoundErr, "de", "Fehler")).toBe("Der Rahmenvertrag wurde nicht gefunden.");

    const rawServerErr = Object.assign(new Error("Failed to delete framework contract"), { status: 500 });
    expect(deleteContractErrorMessage(rawServerErr, "ru", "Ошибка удаления")).toBe("Ошибка удаления");
    expect(deleteContractErrorMessage(rawServerErr, "de", "Fehler beim Löschen")).toBe("Fehler beim Löschen");
  });
});

describe("status audit decisions 2026-09-28", () => {
  it("has no expired framework contract status", () => {
    expect(CONTRACT_STATUSES).toEqual(["draft", "sent", "signed", "terminated"]);
  });

  it("treats a quote as valid through its valid-until day", () => {
    expect(quoteValidityPassed(null, "2026-09-28")).toBe(false);
    expect(quoteValidityPassed("2026-09-28", "2026-09-28")).toBe(false);
    expect(quoteValidityPassed("2026-09-27", "2026-09-28")).toBe(true);
  });

  it("does not offer accepting an expired quote", () => {
    expect(selectableQuoteStatuses("expired", null, "2026-09-28")).toEqual(["rejected", "expired"]);
    expect(selectableQuoteStatuses("sent", "2026-09-27", "2026-09-28")).toEqual([
      "sent",
      "rejected",
      "expired",
    ]);
    expect(selectableQuoteStatuses("sent", "2026-09-28", "2026-09-28")).toContain("rejected");
  });

  it("never offers «accepted» by hand: the signed estimate sets it", () => {
    expect(selectableQuoteStatuses("draft", null, "2026-09-28")).not.toContain("accepted");
    expect(selectableQuoteStatuses("sent", "2026-09-28", "2026-09-28")).not.toContain("accepted");
    expect(selectableQuoteStatuses("rejected", null, "2026-09-28")).not.toContain("accepted");
    // An accepted quote still shows its own status.
    expect(selectableQuoteStatuses("accepted", null, "2026-09-28")).toContain("accepted");
  });
});

describe("superseded quotes", () => {
  it("can be filtered by but never chosen as a manual status", () => {
    expect(QUOTE_STATUSES).not.toContain("superseded");
    expect(QUOTE_FILTER_STATUSES).toContain("superseded");
    expect(isQuoteSuperseded("superseded")).toBe(true);
    expect(isQuoteSuperseded("rejected")).toBe(false);
    expect(isQuoteSuperseded(undefined)).toBe(false);
  });
});

describe("contractActionErrorMessage", () => {
  it("maps contract 422 API errors to user-facing field messages", () => {
    expect(
      contractActionErrorMessage(
        Object.assign(new Error("missing field `patient_id`"), { status: 422 }),
        messages,
        "Fallback",
      ),
    ).toBe("Patient is required.");
    expect(
      contractActionErrorMessage(
        Object.assign(new Error("Invalid datetime (RFC3339)"), { status: 422 }),
        messages,
        "Fallback",
      ),
    ).toBe("Please check the signed-at field.");
    expect(
      contractActionErrorMessage(
        Object.assign(new Error("unknown backend validation text"), {
          status: 422,
        }),
        messages,
        "Fallback",
      ),
    ).toBe("Please fill in the required contract fields.");
  });

  it("never surfaces a bare HTTP status code to the user", () => {
    expect(contractActionErrorMessage(new Error("422"), messages, "Fallback")).toBe(
      "Fallback",
    );
    expect(
      contractActionErrorMessage(
        Object.assign(new Error("500"), { status: 500 }),
        messages,
        "Fallback",
      ),
    ).toBe("Please fill in the required contract fields.");
    expect(
      contractActionErrorMessage(
        Object.assign(new Error("Contract already exists"), { status: 409 }),
        messages,
        "Fallback",
      ),
    ).toBe("Contract already exists");
  });
});

describe("contract dates in Berlin time", () => {
  it("formats calendar dates and timestamps on their Berlin day", () => {
    expect(formatDate("2026-09-27", "de-DE")).toBe(formatDate("2026-09-27T10:00:00Z", "de-DE"));
    // 23:30 in Berlin, already 28 Sep in Kyiv.
    expect(formatDate("2026-09-27T21:30:00Z", "de-DE")).toBe(formatDate("2026-09-27", "de-DE"));
    // 00:30 in Berlin, still 27 Sep in UTC.
    expect(formatDate("2026-09-27T22:30:00Z", "de-DE")).toBe(formatDate("2026-09-28", "de-DE"));
    expect(formatDateTime("2026-09-27T21:30:00Z", "de-DE")).toContain("23:30");
    expect(formatDate("2026-09-27", "ru-RU")).toBe("27.09.2026");
    expect(formatDateTime("2026-09-27T21:30:00Z", "ru-RU")).toBe("27.09.2026 23:30");
  });

  it("prefills the signing time as Berlin wall-clock time", () => {
    const form = contractToStatusForm({
      status: "signed",
      signed_at: "2026-09-27T22:30:00Z",
      conditions: null,
    } as unknown as ContractItem);
    expect(form.signedAt).toBe("2026-09-28T00:30");
  });
});
