import { describe, expect, it } from "vitest";

import { RELATED_ORDER_OPTION_LIMIT, relatedOrderLabel, relatedOrderOptions } from "./related-order";
import type { OrderOption } from "./types";

const order = (index: number): OrderOption => ({
  id: `order-${index}`,
  order_number: `ORD-${index}`,
  patient_id: `patient-${index}`,
  patient_name: `Synth Patient ${index}`,
  patient_pid: `P-${index}`,
});

const unlinked = {
  related_order_id: null,
  related_order_number: null,
  related_order_patient_id: null,
  related_order_patient_pid: null,
};

const linked = {
  related_order_id: "order-7",
  related_order_number: "ORD-7",
  related_order_patient_id: "patient-7",
  related_order_patient_pid: "P-7",
};

describe("relatedOrderLabel", () => {
  it("names the order and its patient number", () => {
    expect(relatedOrderLabel(linked)).toBe("ORD-7 · P-7");
    expect(relatedOrderLabel({ ...linked, related_order_patient_pid: null })).toBe("ORD-7");
    expect(relatedOrderLabel(unlinked)).toBe("");
  });
});

describe("relatedOrderOptions", () => {
  it("offers the search results as they are without a link", () => {
    expect(relatedOrderOptions(unlinked, [order(1), order(2)])).toEqual([order(1), order(2)]);
  });

  it("does not offer a request's order that has no patient yet", () => {
    const intake = { ...order(3), order_number: "A-3", patient_id: null as unknown as string, patient_pid: "" };
    expect(relatedOrderOptions(unlinked, [order(1), intake, order(2)]).map((option) => option.id)).toEqual([
      "order-1",
      "order-2",
    ]);
  });

  it("keeps the linked order on top when the results do not contain it", () => {
    const options = relatedOrderOptions(linked, [order(1)]);
    expect(options.map((option) => option.id)).toEqual(["order-7", "order-1"]);
    expect(options[0]).toMatchObject({ order_number: "ORD-7", patient_id: "patient-7", patient_pid: "P-7" });
  });

  it("does not repeat a linked order the results already contain", () => {
    const options = relatedOrderOptions(linked, [order(1), order(7)]);
    expect(options.map((option) => option.id)).toEqual(["order-1", "order-7"]);
  });

  it("caps the list and still shows a linked order from beyond the cap", () => {
    const many = Array.from({ length: RELATED_ORDER_OPTION_LIMIT + 20 }, (_, index) => order(index + 100));
    const beyond = { ...linked, related_order_id: many[many.length - 1].id };
    const options = relatedOrderOptions(beyond, many);
    expect(options).toHaveLength(RELATED_ORDER_OPTION_LIMIT + 1);
    expect(options[0]).toEqual(many[many.length - 1]);
  });
});
