import { describe, expect, it } from "vitest";

import {
  buildLocalScheduleWarnings,
  conflictItemTitle,
  formatScheduleConflictError,
} from "./schedule-warnings";
import type { AppointmentListItem } from "./types";

describe("conflictItemTitle", () => {
  it("names a redacted booking in the UI language instead of the English placeholder", () => {
    const hidden = conflictItemTitle({ id: null, title: "Resource unavailable", is_redacted: true });
    expect(["другой приём (нет доступа)", "anderer Termin (nicht einsehbar)"]).toContain(hidden);
    expect(conflictItemTitle({ id: "a-1", title: "Kardiologie" })).toBe("Kardiologie");
  });
});

describe("formatScheduleConflictError", () => {
  it("formats backend conflict payloads with the existing appointment details", () => {
    const error = new Error("Appointment conflict");
    Object.assign(error, {
      status: 409,
      body: {
        conflicts: {
          patient_conflict_count: 1,
          interpreter_conflict_count: 1,
          doctor_conflict_count: 0,
          has_conflicts: true,
          patient_conflicts: [
            {
              id: "appointment-1",
              title: "Existing overlap",
              date: "2026-04-29",
              time_start: "09:00",
              time_end: "10:00",
              type: "medical",
              status: "confirmed",
              patient_name: "Anna Muster",
              patient_pid: "PT-001",
              provider_name: "Clinic Cologne",
              doctor_name: "Doctor Cologne",
              interpreter_name: "Interpreter One",
              is_blocked: false,
            },
          ],
          interpreter_conflicts: [
            {
              id: "appointment-1",
              title: "Existing overlap",
              date: "2026-04-29",
              time_start: "09:00",
              time_end: "10:00",
              type: "medical",
              status: "confirmed",
              patient_name: "Anna Muster",
              patient_pid: "PT-001",
              provider_name: "Clinic Cologne",
              doctor_name: "Doctor Cologne",
              interpreter_name: "Interpreter One",
              is_blocked: false,
            },
          ],
          doctor_conflicts: [],
        },
      },
    });

    const message = formatScheduleConflictError(error, "Failed");

    expect(message).toContain("Existing overlap");
    expect(message).toContain("09:00 - 10:00");
    expect(message).toContain("PT-001");
    expect(message).not.toBe("Appointment conflict");
  });

  it("localizes retryable concurrency conflicts", () => {
    const error = new Error("Appointment schedule is being modified; retry");
    Object.assign(error, {
      status: 409,
      body: { retryable: true },
    });

    expect(formatScheduleConflictError(error, "Failed")).not.toBe(
      error.message,
    );
  });
});

describe("buildLocalScheduleWarnings", () => {
  const appointments = [
    {
      id: "timed",
      date: "2026-06-18",
      time_start: "09:00",
      time_end: "10:00",
      status: "planned",
      owner_user_id: "owner-1",
    },
    {
      id: "all-day",
      date: "2026-06-18",
      time_start: null,
      time_end: null,
      status: "planned",
      owner_user_id: "owner-1",
    },
  ] as AppointmentListItem[];

  it("does not invent a slot for a one-sided time pair", () => {
    expect(
      buildLocalScheduleWarnings(appointments, {
        date: "2026-06-18",
        timeStart: "09:30",
        timeEnd: "",
        ownerUserId: "owner-1",
      }),
    ).toEqual([]);
  });

  it("treats an all-day appointment as blocking timed slots on that date", () => {
    const warnings = buildLocalScheduleWarnings(appointments, {
      appointmentId: "timed",
      date: "2026-06-18",
      timeStart: "09:30",
      timeEnd: "10:30",
      ownerUserId: "owner-1",
    });

    expect(warnings).toHaveLength(1);
    expect(warnings[0].items.map((item) => item.id)).toEqual(["all-day"]);
  });
});

describe("buildLocalScheduleWarnings across days", () => {
  const overnight = [
    {
      id: "overnight",
      date: "2026-12-01",
      end_date: "2026-12-02",
      time_start: "20:00",
      time_end: "10:00",
      status: "planned",
      owner_user_id: "owner-1",
    },
  ] as AppointmentListItem[];
  const warned = (payload: Parameters<typeof buildLocalScheduleWarnings>[1]) =>
    buildLocalScheduleWarnings(overnight, { ownerUserId: "owner-1", ...payload }).flatMap(
      (warning) => warning.items.map((item) => item.id),
    );

  it("warns about a slot in the morning after an overnight visit began", () => {
    expect(warned({ date: "2026-12-02", timeStart: "09:00", timeEnd: "09:30" })).toEqual([
      "overnight",
    ]);
    expect(warned({ date: "2026-12-01", timeStart: "22:00", timeEnd: "23:00" })).toEqual([
      "overnight",
    ]);
  });

  it("does not warn once the overnight visit is over, or before it starts", () => {
    expect(warned({ date: "2026-12-02", timeStart: "10:00", timeEnd: "11:00" })).toEqual([]);
    expect(warned({ date: "2026-12-01", timeStart: "19:00", timeEnd: "20:00" })).toEqual([]);
  });

  it("checks a new visit with an end date over all its days", () => {
    const morning = [
      {
        id: "morning",
        date: "2026-12-02",
        time_start: "08:00",
        time_end: "09:00",
        status: "planned",
        owner_user_id: "owner-1",
      },
    ] as AppointmentListItem[];
    const payload = {
      date: "2026-12-01",
      timeStart: "20:00",
      timeEnd: "10:00",
      ownerUserId: "owner-1",
    };
    expect(
      buildLocalScheduleWarnings(morning, { ...payload, endDate: "2026-12-02" }),
    ).toHaveLength(1);
    expect(
      buildLocalScheduleWarnings(morning, {
        date: "2026-12-01",
        timeStart: "",
        timeEnd: "",
        endDate: "2026-12-03",
        ownerUserId: "owner-1",
      }),
    ).toHaveLength(1);
    expect(
      buildLocalScheduleWarnings(morning, {
        date: "2026-12-01",
        timeStart: "",
        timeEnd: "",
        ownerUserId: "owner-1",
      }),
    ).toEqual([]);
  });

  it("checks doctor overlaps across primary and additional doctors", () => {
    const existing = [
      {
        id: "joint-op",
        date: "2026-12-10",
        time_start: "09:00",
        time_end: "12:00",
        status: "planned",
        doctor_id: "doc-1",
        additional_doctors: [
          {
            provider_id: "prov-1",
            provider_name: "Klinik A",
            doctor_id: "doc-2",
            doctor_name: "Prof. B",
          },
        ],
      },
    ] as AppointmentListItem[];

    const primaryOverlapWithExistingAdditional = buildLocalScheduleWarnings(existing, {
      date: "2026-12-10",
      timeStart: "10:00",
      timeEnd: "11:00",
      doctorId: "doc-2",
    });
    expect(primaryOverlapWithExistingAdditional.map((w) => w.scope)).toEqual(["doctor"]);

    const additionalOverlapWithExistingPrimary = buildLocalScheduleWarnings(existing, {
      date: "2026-12-10",
      timeStart: "10:00",
      timeEnd: "11:00",
      doctorId: "doc-3",
      additionalDoctorIds: ["doc-1"],
    });
    expect(additionalOverlapWithExistingPrimary.map((w) => w.scope)).toEqual(["doctor"]);
  });

  it("collects owner, doctor, and clinic overlaps in deterministic order in a single pass", () => {
    const items = [
      {
        id: "self",
        date: "2026-12-11",
        time_start: "10:00",
        time_end: "11:00",
        status: "planned",
        owner_user_id: "owner-1",
        doctor_id: "doc-1",
        provider_id: "prov-1",
      },
      {
        id: "cancelled",
        date: "2026-12-11",
        time_start: "10:00",
        time_end: "11:00",
        status: "cancelled",
        owner_user_id: "owner-1",
        doctor_id: "doc-1",
        provider_id: "prov-1",
      },
      {
        id: "all-three",
        date: "2026-12-11",
        time_start: "10:15",
        time_end: "10:45",
        status: "confirmed",
        owner_user_id: "owner-1",
        doctor_id: "doc-2",
        additional_doctors: [
          {
            provider_id: "prov-2",
            provider_name: "Klinik B",
            doctor_id: "doc-extra",
            doctor_name: "Dr. Extra",
          },
        ],
        provider_id: "prov-1",
      },
      {
        id: "non-overlapping",
        date: "2026-12-11",
        time_start: "12:00",
        time_end: "13:00",
        status: "planned",
        owner_user_id: "owner-1",
        doctor_id: "doc-1",
        provider_id: "prov-1",
      },
    ] as AppointmentListItem[];

    const warnings = buildLocalScheduleWarnings(items, {
      appointmentId: "self",
      date: "2026-12-11",
      timeStart: "10:00",
      timeEnd: "11:00",
      ownerUserId: "owner-1",
      doctorId: "doc-1",
      additionalDoctorIds: ["doc-extra"],
      providerId: "prov-1",
    });

    expect(warnings.map((w) => w.scope)).toEqual(["owner", "doctor", "clinic"]);
    for (const warning of warnings) {
      expect(warning.items.map((item) => item.id)).toEqual(["all-three"]);
    }

    expect(
      buildLocalScheduleWarnings(items, {
        date: "2026-12-11",
        timeStart: "10:00",
        timeEnd: "11:00",
      }),
    ).toEqual([]);
  });
});
