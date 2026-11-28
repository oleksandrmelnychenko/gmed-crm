import { beforeEach, describe, expect, it, vi } from "vitest";

const apiFetchMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", () => ({
  apiFetch: apiFetchMock,
}));

import {
  deleteAppointment,
  updateAppointmentSchedule,
} from "./appointment-mutations";

describe("updateAppointmentSchedule", () => {
  beforeEach(() => {
    apiFetchMock.mockReset();
    apiFetchMock.mockResolvedValue({ ok: true });
  });

  it("preserves raw times and explicit opt-out for an unbound medical drag", async () => {
    await updateAppointmentSchedule({
      appointmentId: "appointment-1",
      appointmentType: "medical",
      providerId: null,
      doctorId: null,
      ownerUserId: "owner-1",
      interpreterId: null,
      title: "Consultation",
      date: "2026-07-18",
      timeStart: "09:00",
      timeEnd: null,
      location: null,
      skipMedicalProviderBinding: true,
    });

    const [, init] = apiFetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(String(init.body))).toEqual(
      expect.objectContaining({
        time_start: "09:00",
        time_end: null,
        skip_medical_provider_binding: true,
      }),
    );
  });

  it("sends the end date a drag or resize knows, and leaves it out otherwise", async () => {
    const base = {
      appointmentId: "appointment-1",
      appointmentType: "non_medical" as const,
      providerId: null,
      doctorId: null,
      ownerUserId: "owner-1",
      interpreterId: null,
      title: "OP",
      date: "2026-12-03",
      timeStart: "20:00",
      timeEnd: "10:00",
      location: null,
      skipMedicalProviderBinding: false,
    };
    const sentBody = (call: number) =>
      JSON.parse(String((apiFetchMock.mock.calls[call] as [string, RequestInit])[1].body));

    await updateAppointmentSchedule({ ...base, endDate: "2026-12-04" });
    expect(sentBody(0)).toMatchObject({ date: "2026-12-03", end_date: "2026-12-04" });

    // A visit resized back into its first day ends there: explicit null.
    await updateAppointmentSchedule({ ...base, timeEnd: "23:00", endDate: null });
    expect(sentBody(1)).toHaveProperty("end_date", null);

    // Without a value the key is left out and the server keeps the length.
    await updateAppointmentSchedule(base);
    expect(sentBody(2)).not.toHaveProperty("end_date");
  });

  it("deletes the selected appointment through the appointment endpoint", async () => {
    await deleteAppointment("appointment-1");

    expect(apiFetchMock).toHaveBeenCalledWith(
      "/appointments/appointment-1",
      { method: "DELETE" },
    );
  });
});
