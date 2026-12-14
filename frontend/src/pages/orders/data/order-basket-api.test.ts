import { beforeEach, describe, expect, it, vi } from "vitest";

import { apiFetch } from "@/lib/api";

import { splitOrderBasketItemsSequentially } from "./order-basket-api";

vi.mock("@/lib/api", () => ({
  apiFetch: vi.fn(),
}));

const apiFetchMock = vi.mocked(apiFetch);

describe("splitOrderBasketItemsSequentially", () => {
  beforeEach(() => {
    apiFetchMock.mockReset();
  });

  it("runs splits strictly in sequence and invokes onSplitApplied after each", async () => {
    const events: string[] = [];
    let releaseFirst!: () => void;
    apiFetchMock.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          events.push("start:1");
          releaseFirst = () => {
            events.push("end:1");
            resolve({ id: "l1", remainder_id: "r1" });
          };
        }),
    );
    apiFetchMock.mockImplementationOnce(async () => {
      events.push("start:2");
      return { id: "l2", remainder_id: null };
    });

    const applied: number[] = [];
    const pending = splitOrderBasketItemsSequentially(
      "order-1",
      [
        { orderLeistungId: "l1", quantity: "1", remainder: "open" },
        { orderLeistungId: "l2", quantity: "2", remainder: "not_billable" },
      ],
      () => applied.push(events.length),
    );

    await Promise.resolve();
    expect(events).toEqual(["start:1"]);
    releaseFirst();
    await pending;

    expect(events).toEqual(["start:1", "end:1", "start:2"]);
    expect(applied).toHaveLength(2);
  });

  it("stops immediately on error after recording already-applied splits", async () => {
    apiFetchMock
      .mockResolvedValueOnce({ id: "l1", remainder_id: "r1" })
      .mockRejectedValueOnce(new Error("conflict"));

    let appliedCount = 0;
    await expect(
      splitOrderBasketItemsSequentially(
        "order-1",
        [
          { orderLeistungId: "l1", quantity: "1", remainder: "open" },
          { orderLeistungId: "l2", quantity: "2", remainder: "open" },
          { orderLeistungId: "l3", quantity: "3", remainder: "open" },
        ],
        () => {
          appliedCount += 1;
        },
      ),
    ).rejects.toThrow("conflict");

    expect(appliedCount).toBe(1);
    expect(apiFetchMock).toHaveBeenCalledTimes(2);
  });
});
