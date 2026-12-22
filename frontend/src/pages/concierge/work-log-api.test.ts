import { beforeEach, describe, expect, it, vi } from "vitest";

const apiFetchMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api")>()),
  apiFetch: apiFetchMock,
}));

import { saveConciergeTaskWorkLog } from "./model";

describe("task work log API", () => {
  beforeEach(() => apiFetchMock.mockReset());

  it("sends the version the form was filled from, exactly as the server wrote it", async () => {
    const saved = { id: "task-1", updated_at: "2026-12-22T10:00:01.654321+00:00" };
    apiFetchMock.mockResolvedValue(saved);
    const input = { service_type: null, details: null, work_summary: "Einkauf", spent_minutes: 30, mileage_km: null };

    const result = await saveConciergeTaskWorkLog({ id: "task-1", updated_at: "2026-12-22T10:00:00.123456+00:00" }, input);

    const [path, init] = apiFetchMock.mock.calls[0];
    expect(path).toBe("/concierge-operational-items/task-1/work-log");
    expect(JSON.parse(init.body)).toEqual({ ...input, expected_updated_at: "2026-12-22T10:00:00.123456+00:00" });
    expect(result).toBe(saved);
  });
});
