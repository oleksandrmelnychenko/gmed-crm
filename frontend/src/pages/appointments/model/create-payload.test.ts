import { describe, expect, it } from "vitest";

import {
  buildCreateAppointmentPayload,
  validateCreateAppointmentForm,
  type CreateAppointmentValidationMessages,
} from "./create-payload";
import { blankAppointmentForm } from "./form-factories";

const messages = {
  patientRequired: "Patient: required",
  titleRequired: "Title: required",
  dateRequired: "Date: required",
  medicalProviderRequired: "Medical appointments require a provider",
  timePairError: "Provide both times or neither",
  timeRangeError: "End must be after start",
  endDateBeforeStartError: "End date before the date",
  endDateTooFarError: "End date too far",
  multiDayRepeatError: "A visit over several days cannot repeat",
  repeatIntervalError: "Repeat interval is invalid",
  repeatRequireEndError: "Repeat needs count or end",
} satisfies CreateAppointmentValidationMessages;

describe("validateCreateAppointmentForm", () => {
  it("returns user-facing required field errors in form order", () => {
    expect(validateCreateAppointmentForm(blankAppointmentForm(), messages).error).toBe(
      "Patient: required",
    );

    expect(
      validateCreateAppointmentForm(
        {
          ...blankAppointmentForm(),
          patientId: "patient-1",
        },
        messages,
      ).error,
    ).toBe("Title: required");

    expect(
      validateCreateAppointmentForm(
        {
          ...blankAppointmentForm(),
          patientId: "patient-1",
          title: "Consultation",
          date: "",
        },
        messages,
      ).error,
    ).toBe("Date: required");
  });

  it("allows explicit medical provider opt-out but validates recurrence endings", () => {
    const form = {
      ...blankAppointmentForm(),
      patientId: "patient-1",
      title: "Consultation",
      date: "2026-06-30",
      appointmentType: "medical",
      providerId: "",
      skipMedicalProviderBinding: true,
      repeatEnabled: true,
      repeatInterval: "1",
      repeatCount: "",
      repeatUntil: "",
    } as const;

    expect(validateCreateAppointmentForm(form, messages).error).toBe(
      "Repeat needs count or end",
    );
  });

  it("rejects one-sided and non-increasing appointment times", () => {
    const validBase = {
      ...blankAppointmentForm(),
      patientId: "patient-1",
      title: "Consultation",
      date: "2026-06-30",
      appointmentType: "non_medical",
    } as const;

    expect(
      validateCreateAppointmentForm(
        { ...validBase, timeStart: "09:00", timeEnd: "" },
        messages,
      ).error,
    ).toBe("Provide both times or neither");
    expect(
      validateCreateAppointmentForm(
        { ...validBase, timeStart: "10:00", timeEnd: "10:00" },
        messages,
      ).error,
    ).toBe("End must be after start");
    expect(
      validateCreateAppointmentForm(
        { ...validBase, timeStart: "10:00", timeEnd: "09:00" },
        messages,
      ).error,
    ).toBe("End must be after start");
  });
});

describe("buildCreateAppointmentPayload", () => {
  it("keeps time, category, notes and recurrence fields in create payloads", () => {
    const payload = buildCreateAppointmentPayload(
      {
        ...blankAppointmentForm(),
        patientId: "patient-1",
        providerId: "provider-1",
        doctorId: "doctor-1",
        ownerUserId: "owner-1",
        appointmentType: "medical",
        carePathKind: "control",
        title: " Follow-up ",
        date: "2026-06-30",
        timeStart: "18:20",
        timeEnd: "22:20",
        location: " Room 4 ",
        category: "second_opinion",
        notes: " Bring previous reports ",
        repeatEnabled: true,
        repeatFrequency: "weekly",
        repeatInterval: "2",
        repeatCount: "6",
        repeatUntil: "",
      },
      2,
      6,
    );

    expect(payload).toEqual(
      expect.objectContaining({
        care_path_kind: "control",
        category: "second_opinion",
        date: "2026-06-30",
        notes: "Bring previous reports",
        recurrence_count: 6,
        recurrence_frequency: "weekly",
        recurrence_interval: 2,
        recurrence_until: null,
        time_end: "22:20",
        time_start: "18:20",
        title: "Follow-up",
      }),
    );
  });

  it("uses only the explicitly selected count recurrence ending", () => {
    const payload = buildCreateAppointmentPayload(
      {
        ...blankAppointmentForm(),
        patientId: "patient-1",
        providerId: "provider-1",
        appointmentType: "medical",
        title: "Monthly follow-up",
        date: "2026-06-02",
        repeatEnabled: true,
        repeatFrequency: "monthly",
        repeatInterval: "1",
        repeatEndMode: "count",
        repeatCount: "2",
        repeatUntil: "2026-06-09",
      },
      1,
      2,
    );

    expect(payload).toEqual(
      expect.objectContaining({
        recurrence_count: 2,
        recurrence_frequency: "monthly",
        recurrence_interval: 1,
        recurrence_until: null,
      }),
    );
  });

  it("uses only the explicitly selected until recurrence ending", () => {
    const payload = buildCreateAppointmentPayload(
      {
        ...blankAppointmentForm(),
        patientId: "patient-1",
        providerId: "provider-1",
        appointmentType: "medical",
        title: "Weekly follow-up",
        date: "2026-06-02",
        repeatEnabled: true,
        repeatFrequency: "weekly",
        repeatInterval: "1",
        repeatEndMode: "until",
        repeatCount: "",
        repeatUntil: "2026-06-30",
      },
      1,
      null,
    );

    expect(payload).toEqual(
      expect.objectContaining({
        recurrence_count: null,
        recurrence_frequency: "weekly",
        recurrence_interval: 1,
        recurrence_until: "2026-06-30",
      }),
    );
  });

  it("sends the medical provider binding opt-out only for providerless medical appointments", () => {
    const payload = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      appointmentType: "medical",
      providerId: "",
      skipMedicalProviderBinding: true,
      title: "No provider case",
      date: "2026-06-30",
    });

    expect(payload.skip_medical_provider_binding).toBe(true);
    expect(payload.provider_id).toBeNull();
  });

  it("preserves a one-sided time so backend validation cannot be bypassed", () => {
    const payload = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      appointmentType: "non_medical",
      title: "All-day fallback",
      date: "2026-06-30",
      timeStart: "09:00",
      timeEnd: "",
    });

    expect(payload.time_start).toBe("09:00");
    expect(payload.time_end).toBeNull();
  });
});

describe("buildCreateAppointmentPayload order link", () => {
  it("links the appointment to the selected order and sends null otherwise", () => {
    const form = { ...blankAppointmentForm(), patientId: "p1", title: "Visit", date: "2026-10-02" };
    expect(buildCreateAppointmentPayload(form).order_id).toBeNull();
    expect(buildCreateAppointmentPayload({ ...form, orderId: "o1" }).order_id).toBe("o1");
  });
});

describe("a visit that ends on a later day", () => {
  const overnight = {
    ...blankAppointmentForm(),
    patientId: "patient-1",
    title: "OP",
    appointmentType: "non_medical",
    date: "2026-12-01",
    endDate: "2026-12-02",
    timeStart: "20:00",
    timeEnd: "10:00",
  } as const;

  it("accepts an end time before the start when the end date is later", () => {
    expect(validateCreateAppointmentForm(overnight, messages).error).toBe("");
    expect(
      validateCreateAppointmentForm({ ...overnight, endDate: "" }, messages).error,
    ).toBe("End must be after start");
    expect(
      validateCreateAppointmentForm(
        { ...overnight, endDate: "2026-12-03", timeStart: "", timeEnd: "" },
        messages,
      ).error,
    ).toBe("");
  });

  it("rejects an end date before the date and a span of more than 60 days", () => {
    expect(
      validateCreateAppointmentForm({ ...overnight, endDate: "2026-11-30" }, messages).error,
    ).toBe("End date before the date");
    expect(
      validateCreateAppointmentForm({ ...overnight, endDate: "2027-01-30" }, messages).error,
    ).toBe("");
    expect(
      validateCreateAppointmentForm({ ...overnight, endDate: "2027-01-31" }, messages).error,
    ).toBe("End date too far");
  });

  it("does not let a visit with an end date repeat", () => {
    expect(
      validateCreateAppointmentForm({ ...overnight, repeatEnabled: true }, messages).error,
    ).toBe("A visit over several days cannot repeat");
    expect(
      validateCreateAppointmentForm(
        { ...overnight, endDate: "2026-12-01", timeStart: "09:00", timeEnd: "10:00", repeatEnabled: true },
        messages,
      ).error,
    ).toBe("");
  });

  it("falls back to the time range text for callers without the new messages", () => {
    const legacy: CreateAppointmentValidationMessages = {
      ...messages,
      endDateBeforeStartError: undefined,
      endDateTooFarError: undefined,
      multiDayRepeatError: undefined,
    };
    expect(
      validateCreateAppointmentForm({ ...overnight, endDate: "2026-11-30" }, legacy).error,
    ).toBe("End must be after start");
  });

  it("sends the end date, and null for a visit of one day", () => {
    expect(buildCreateAppointmentPayload(overnight)).toMatchObject({
      date: "2026-12-01",
      end_date: "2026-12-02",
      time_start: "20:00",
      time_end: "10:00",
    });
    expect(buildCreateAppointmentPayload({ ...overnight, endDate: "" }).end_date).toBeNull();
    expect(
      buildCreateAppointmentPayload({ ...overnight, endDate: "2026-12-01" }).end_date,
    ).toBeNull();
    expect(buildCreateAppointmentPayload(blankAppointmentForm())).toHaveProperty("end_date", null);
  });
});

describe("buildCreateAppointmentPayload additional doctors", () => {
  it("deduplicates additional doctors, excludes the primary doctor, and strips them for non-medical visits", () => {
    const medicalPayload = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      providerId: "provider-1",
      doctorId: "doctor-1",
      appointmentType: "medical",
      title: "Joint operation",
      date: "2026-12-10",
      additionalDoctors: [
        { provider_id: "provider-1", provider_name: "Klinik A", doctor_id: "doctor-1", doctor_name: "Prof. A" },
        { provider_id: "provider-1", provider_name: "Klinik A", doctor_id: "doctor-2", doctor_name: "Prof. B" },
        { provider_id: "provider-2", provider_name: "Klinik B", doctor_id: "doctor-2", doctor_name: "Prof. B" },
        { provider_id: "provider-2", provider_name: "Klinik B", doctor_id: "doctor-3", doctor_name: "Prof. C" },
      ],
    });
    expect(medicalPayload.additional_doctors).toEqual([
      { provider_id: "provider-1", doctor_id: "doctor-2" },
      { provider_id: "provider-2", doctor_id: "doctor-3" },
    ]);

    const nonMedicalPayload = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      appointmentType: "non_medical",
      title: "Transfer",
      date: "2026-12-10",
      additionalDoctors: [
        { provider_id: "provider-1", provider_name: "Klinik A", doctor_id: "doctor-2", doctor_name: "Prof. B" },
      ],
    });
    expect(nonMedicalPayload).not.toHaveProperty("additional_doctors");
  });
});

describe("all-day appointments", () => {
  it("sends an all-day stay without times", () => {
    const payload = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      providerId: "provider-1",
      title: "Stationärer Aufenthalt",
      date: "2026-12-10",
      endDate: "2026-12-12",
      timeStart: "09:00",
      timeEnd: "10:00",
      allDay: true,
    });
    expect(payload).toMatchObject({
      provider_id: "provider-1",
      doctor_id: null,
      end_date: "2026-12-12",
      time_start: null,
      time_end: null,
      all_day: true,
    });
  });

  it("leaves the mark out of an ordinary visit", () => {
    const payload = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      title: "Visit",
      date: "2026-12-10",
      timeStart: "09:00",
      timeEnd: "10:00",
    });
    expect(payload).not.toHaveProperty("all_day");
  });
});

describe("online appointments payload", () => {
  it("sends is_online true only for timed medical/non_medical visits", () => {
    const online = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      providerId: "provider-1",
      appointmentType: "medical",
      title: "Online consultation",
      date: "2026-12-15",
      timeStart: "10:00",
      timeEnd: "10:30",
      isOnline: true,
    });
    expect(online.is_online).toBe(true);

    const internal = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      appointmentType: "internal",
      title: "Internal sync",
      date: "2026-12-15",
      timeStart: "10:00",
      timeEnd: "10:30",
      isOnline: true,
    });
    expect(internal.is_online).toBe(false);

    const allDay = buildCreateAppointmentPayload({
      ...blankAppointmentForm(),
      patientId: "patient-1",
      appointmentType: "non_medical",
      title: "All-day stay",
      date: "2026-12-15",
      timeStart: "10:00",
      timeEnd: "10:30",
      allDay: true,
      isOnline: true,
    });
    expect(allDay.is_online).toBe(false);
  });
});
