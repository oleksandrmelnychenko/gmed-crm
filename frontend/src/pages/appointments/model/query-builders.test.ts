import { describe, expect, it } from "vitest";

import { buildAppointmentsQuery, buildConflictQuery } from "./query-builders";

describe("buildAppointmentsQuery", () => {
  it("passes order_id when filtering calendar by order", () => {
    const query = buildAppointmentsQuery({
      search: "",
      appointmentType: "",
      carePathKind: "",
      status: "",
      patientId: "patient-1",
      orderId: "order-42",
      providerId: "",
      providerTaxonomyNodeId: "",
      doctorId: "",
      ownerUserId: "",
      interpreterId: "",
      dateFrom: "",
      dateTo: "",
    });
    const url = new URL(query, "http://localhost");
    expect(url.pathname).toBe("/appointments");
    expect(url.searchParams.get("patient_id")).toBe("patient-1");
    expect(url.searchParams.get("order_id")).toBe("order-42");
  });

  it("omits order_id when empty", () => {
    const query = buildAppointmentsQuery({
      search: "",
      appointmentType: "",
      carePathKind: "",
      status: "",
      patientId: "",
      orderId: "",
      providerId: "",
      providerTaxonomyNodeId: "",
      doctorId: "",
      ownerUserId: "",
      interpreterId: "",
      dateFrom: "",
      dateTo: "",
    });
    expect(query).toBe("/appointments");
  });
});

describe("buildConflictQuery", () => {
  it("includes the doctor id in appointment conflict prechecks", () => {
    const url = new URL(
      buildConflictQuery(
        "patient-1",
        "appointment-1",
        "2026-06-18",
        "09:00",
        "10:00",
        "interpreter-1",
        "doctor-1",
      ),
      "http://localhost",
    );

    expect(url.pathname).toBe("/appointments/meta/conflicts");
    expect(url.searchParams.get("patient_id")).toBe("patient-1");
    expect(url.searchParams.get("appointment_id")).toBe("appointment-1");
    expect(url.searchParams.get("interpreter_id")).toBe("interpreter-1");
    expect(url.searchParams.get("doctor_id")).toBe("doctor-1");
  });

  it("omits both time parameters when only one time is provided", () => {
    const url = new URL(
      buildConflictQuery(
        "patient-1",
        "",
        "2026-06-18",
        "09:00",
        "",
        "",
      ),
      "http://localhost",
    );

    expect(url.searchParams.has("time_start")).toBe(false);
    expect(url.searchParams.has("time_end")).toBe(false);
  });
});

describe("buildConflictQuery with an end date", () => {
  const query = (endDate: string, timeStart = "20:00", timeEnd = "10:00") =>
    new URL(
      buildConflictQuery("patient-1", "", "2026-12-01", timeStart, timeEnd, "", "", endDate),
      "http://localhost",
    ).searchParams;

  it("sends the end date of a visit that ends on a later day", () => {
    const params = query("2026-12-02");
    expect(params.get("end_date")).toBe("2026-12-02");
    expect(params.get("time_start")).toBe("20:00");
    expect(params.get("time_end")).toBe("10:00");
    // A visit without times takes all its days.
    expect(query("2026-12-03", "", "").get("end_date")).toBe("2026-12-03");
  });

  it("leaves the parameter out for a visit of one day", () => {
    expect(query("").has("end_date")).toBe(false);
    expect(query("2026-12-01").has("end_date")).toBe(false);
    expect(query("2026-11-30").has("end_date")).toBe(false);
  });

  it("adds comma-separated doctor_ids when additional doctors are present", () => {
    const singleUrl = new URL(
      buildConflictQuery("patient-1", "", "2026-12-10", "09:00", "11:00", "", "doc-1", "", []),
      "http://localhost",
    );
    expect(singleUrl.searchParams.get("doctor_id")).toBe("doc-1");
    expect(singleUrl.searchParams.has("doctor_ids")).toBe(false);

    const multiUrl = new URL(
      buildConflictQuery("patient-1", "", "2026-12-10", "09:00", "11:00", "", "doc-1", "", [
        "doc-2",
        "doc-1",
        "doc-3",
      ]),
      "http://localhost",
    );
    expect(multiUrl.searchParams.get("doctor_id")).toBe("doc-1");
    expect(multiUrl.searchParams.get("doctor_ids")).toBe("doc-1,doc-2,doc-3");
  });
});
