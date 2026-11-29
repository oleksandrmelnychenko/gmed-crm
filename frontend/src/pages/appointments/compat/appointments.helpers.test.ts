import { describe, expect, it } from "vitest";

import {
  buildInterpreterMobileAgendaSections,
  buildAppointmentTimelineEvents,
  buildAppointmentWorkflowSummary,
  canResubmitInterpreterReport,
  shouldUseInterpreterMobileAgenda,
} from "../model/selectors";
import { responseLabel } from "../model/labels";
import { getLang, t } from "@/lib/i18n";

describe("appointment enum labels", () => {
  it("renders the persisted discussion_requested response as a known label", () => {
    expect(responseLabel("discussion_requested")).toBe(
      t(getLang()).appointment_interpreter_response_discussion,
    );
  });
});

describe("canResubmitInterpreterReport", () => {
  it("allows the assigned interpreter to resubmit a rejected report", () => {
    expect(
      canResubmitInterpreterReport({
        approvalStatus: "rejected",
        currentUserId: "user-1",
        interpreterId: "user-1",
      })
    ).toBe(true);
  });

  it("blocks resubmission for other users or non-rejected reports", () => {
    expect(
      canResubmitInterpreterReport({
        approvalStatus: "approved",
        currentUserId: "user-1",
        interpreterId: "user-1",
      })
    ).toBe(false);

    expect(
      canResubmitInterpreterReport({
        approvalStatus: "rejected",
        currentUserId: "user-2",
        interpreterId: "user-1",
      })
    ).toBe(false);
  });
});

describe("buildAppointmentWorkflowSummary", () => {
  it("summarizes visible workflow surfaces and backlog counts", () => {
    expect(
      buildAppointmentWorkflowSummary({
        showCompletionSection: true,
        showStatusSection: true,
        showScheduleSection: true,
        showInterpreterSection: true,
        showChecklistSection: true,
        showReminderSection: true,
        showTaskSection: true,
        checklistTotalCount: 6,
        openChecklistCount: 2,
        openTaskCount: 3,
        pendingReminderCount: 1,
        interpreterRequired: true,
        interpreterReady: false,
      }),
    ).toEqual({
      visibleSurfaceCount: 7,
      transitionSurfaceCount: 2,
      logisticsSurfaceCount: 2,
      backlogSurfaceCount: 3,
      openIssueCount: 6,
      checklistCompletedCount: 4,
      followUpQueueCount: 4,
      interpreterGate: "pending",
    });
  });

  it("treats missing interpreters as no workflow gate", () => {
    expect(
      buildAppointmentWorkflowSummary({
        showCompletionSection: false,
        showStatusSection: false,
        showScheduleSection: true,
        showInterpreterSection: false,
        showChecklistSection: false,
        showReminderSection: true,
        showTaskSection: false,
        checklistTotalCount: 0,
        openChecklistCount: 0,
        openTaskCount: 0,
        pendingReminderCount: 2,
        interpreterRequired: false,
        interpreterReady: false,
      }).interpreterGate,
    ).toBe("not_required");
  });
});

describe("buildAppointmentTimelineEvents", () => {
  it("builds a descending timeline with workflow, clinical, follow-up and concierge entries", () => {
    const events = buildAppointmentTimelineEvents({
      detail: {
        id: "apt-1",
        title: "Follow-up consult",
        date: "2026-04-05",
        time_start: "09:30",
        time_end: "10:30",
        patient_pid: "PID-2048",
        patient_name: "Anna Schmidt",
        provider_name: "Klinik Mitte",
        doctor_name: "Dr. Weber",
        interpreter_name: "Iryna Kovalenko",
        interpreter_response: "accepted",
        created_at: "2026-04-01T08:00:00Z",
      },
      checklist: [
        {
          id: "check-1",
          phase: "follow_up",
          item_text: "[Incoming data] Review MRI result",
          is_completed: false,
          completed_at: null,
        },
      ],
      reminders: [
        {
          id: "rem-1",
          title: "Doctor-directed: confirm neurology revisit",
          description: "Call patient after the board review.",
          remind_at: "2026-04-12T08:00:00Z",
          is_completed: false,
          completed_at: null,
          user_name: "Marta PM",
        },
      ],
      tasks: [
        {
          id: "task-1",
          title: "Incoming data: triage pathology note",
          description: "Escalate if risk markers are mentioned.",
          assigned_to_name: "Nazar Teamlead",
          assigned_to_role: "teamlead_interpreter",
          due_date: "2026-04-13T09:00:00Z",
          status: "in_progress",
          priority: "high",
          completed_at: null,
          created_at: "2026-04-10T08:30:00Z",
        },
        {
          id: "task-2",
          title: "Billing handoff: patient invoice",
          description: "Invoice clinic visit and note the approved interpreter hours.",
          assigned_to_name: "Lena Billing",
          assigned_to_role: "billing",
          due_date: "2026-04-14T11:00:00Z",
          status: "open",
          priority: "normal",
          completed_at: null,
          created_at: "2026-04-12T09:00:00Z",
        },
      ],
      services: [
        {
          id: "svc-1",
          title: "VIP transfer",
          status: "scheduled",
          assigned_concierge_name: "Olha Concierge",
          starts_at: "2026-04-11T07:00:00Z",
          completed_at: null,
          created_at: "2026-04-09T10:00:00Z",
        },
      ],
      communications: [
        {
          id: "comm-1",
          target_type: "doctor",
          direction: "outbound",
          channel: "email",
          status: "answered",
          subject: "Request follow-up summary",
          message: "Please send the written findings after the board review.",
          contact_name: "Dr. Weber",
          due_at: "2026-04-11T15:00:00Z",
          responded_at: "2026-04-11T13:00:00Z",
          closed_at: null,
          created_at: "2026-04-10T12:00:00Z",
          updated_at: "2026-04-11T13:00:00Z",
          created_by_name: "Marta PM",
          provider_name: "Klinik Mitte",
          doctor_name: "Dr. Weber",
        },
      ],
      report: {
        id: "report-1",
        interpreter_name: "Iryna Kovalenko",
        hours: "2.50",
        report_text: "Interpreted consultation and follow-up questions.",
        approval_status: "approved",
        approved_by_name: "Nazar Teamlead",
        approved_at: "2026-04-14T10:00:00Z",
        created_at: "2026-04-13T14:00:00Z",
        notes: "Ready for payroll handoff.",
      },
    });

    expect(events.find((item) => item.id === "report:report-1:reviewed")).toMatchObject({
      id: "report:report-1:reviewed",
      kind: "interpreter",
      tone: "success",
    });

    expect(events.find((item) => item.id === "task:task-1")).toMatchObject({
      kind: "clinical",
      tone: "info",
    });
    expect(events.find((item) => item.id === "reminder:rem-1")).toMatchObject({
      kind: "followup",
      tone: "info",
    });
    expect(events.find((item) => item.id === "service:svc-1")).toMatchObject({
      kind: "concierge",
      tone: "info",
    });
    expect(events.find((item) => item.id === "communication:comm-1:answered")).toMatchObject({
      kind: "communication",
      tone: "success",
    });
    expect(events.find((item) => item.id === "task:task-2")).toMatchObject({
      kind: "workflow",
      tone: "info",
    });
    const instants = events.map((item) => new Date(item.occurredAt).getTime());
    expect(instants).toEqual(instants.toSorted((left, right) => right - left));
  });

  it("places the slot at its Berlin wall-clock time and names the interpreter response", () => {
    const events = buildAppointmentTimelineEvents({
      detail: {
        id: "apt-berlin",
        title: "Clinic follow-up",
        date: "2026-09-28",
        time_start: "09:00:00",
        time_end: "10:00:00",
        patient_pid: "PT-1",
        patient_name: "Anna Muster",
        provider_name: "Klinik Mitte",
        doctor_name: null,
        interpreter_name: "Iryna Kovalenko",
        interpreter_response: "accepted",
        // The interpreter answered the day before the visit.
        interpreter_state_at: "2026-09-27T14:44:00+00:00",
        // Created at 09:07 Berlin, after the 09:00 slot started.
        created_at: "2026-09-28T07:07:26.397183+00:00",
      },
      checklist: [],
      reminders: [],
      tasks: [],
      services: [],
      report: null,
      communications: [],
    });

    const slot = events.find((item) => item.id === "slot:apt-berlin");
    const interpreter = events.find((item) => item.id === "interpreter:apt-berlin");
    // 09:00 CEST is 07:00 UTC in any browser time zone (e.g. Europe/Kyiv).
    expect(slot?.occurredAt).toBe("2026-09-28T07:00:00.000Z");
    // The answer is dated when it was given, not with the visit (QA D-17).
    expect(interpreter?.occurredAt).toBe("2026-09-27T14:44:00+00:00");
    expect(interpreter?.detail).toBe(
      `Iryna Kovalenko · ${t(getLang()).appointment_interpreter_response_accepted}`,
    );
    expect(interpreter?.detail).not.toContain("accepted");
    // Newest first: the creation (07:07 UTC) comes before the 07:00 UTC slot.
    expect(events.map((item) => item.id)).toEqual([
      "created:apt-berlin",
      "slot:apt-berlin",
      "interpreter:apt-berlin",
    ]);
  });

  it("names the interpreter's question after the answer", () => {
    const events = buildAppointmentTimelineEvents({
      detail: {
        id: "apt-question",
        title: "Check-up",
        date: "2026-12-01",
        time_start: "09:00",
        time_end: "10:30",
        patient_pid: "PT-2",
        patient_name: "Anna Muster",
        provider_name: null,
        doctor_name: null,
        interpreter_name: "Iryna Kovalenko",
        interpreter_response: "discussion_requested",
        interpreter_response_comment: "Where do we meet?",
        created_at: "2026-11-28T19:43:00+00:00",
      },
      checklist: [],
      reminders: [],
      tasks: [],
      services: [],
      report: null,
      communications: [],
    });
    const interpreter = events.find((item) => item.id === "interpreter:apt-question");
    expect(interpreter?.tone).toBe("warning");
    expect(interpreter?.detail).toBe(
      `Iryna Kovalenko · ${t(getLang()).appointment_interpreter_response_discussion} · «Where do we meet?»`,
    );
  });

  it("marks rejected review events as danger and carries reviewer notes", () => {
    const events = buildAppointmentTimelineEvents({
      detail: {
        id: "apt-2",
        title: "Second opinion",
        date: "2026-03-28",
        time_start: "11:00",
        time_end: null,
        patient_pid: "PID-5001",
        patient_name: "Max Bauer",
        provider_name: "Clinic Nord",
        doctor_name: "Dr. Lange",
        interpreter_name: "Yulia Bondar",
        interpreter_response: "discussion_requested",
        created_at: "2026-03-20T09:00:00Z",
      },
      checklist: [],
      reminders: [],
      tasks: [],
      services: [],
      communications: [],
      report: {
        id: "report-2",
        interpreter_name: "Yulia Bondar",
        hours: "1.25",
        report_text: null,
        approval_status: "rejected",
        approved_by_name: "Marta PM",
        approved_at: "2026-03-29T13:30:00Z",
        created_at: "2026-03-28T13:00:00Z",
        notes: "Clarify the missing travel handoff.",
      },
    });

    expect(events.find((item) => item.id === "report:report-2:reviewed")).toMatchObject({
      kind: "interpreter",
      tone: "danger",
      detail: "Marta PM · Clarify the missing travel handoff.",
    });
  });

  it("localizes known concierge transfer summaries through timeline labels", () => {
    const events = buildAppointmentTimelineEvents({
      detail: {
        id: "apt-3",
        title: "Airport transfer",
        date: "2026-04-05",
        time_start: "09:30",
        time_end: "10:30",
        patient_pid: "PID-3048",
        patient_name: "Anna Schmidt",
        provider_name: "Klinik Mitte",
        doctor_name: "Dr. Weber",
        interpreter_name: null,
        interpreter_response: null,
        created_at: "2026-04-01T08:00:00Z",
      },
      checklist: [],
      reminders: [],
      tasks: [],
      services: [
        {
          id: "svc-2",
          title:
            "Completed airport arrival step. Driver waited at hotel lobby and escorted patient to admission desk. Completed concierge-linked transfer.",
          status: "completed",
          assigned_concierge_name: "Olha Concierge",
          starts_at: "2026-04-11T07:00:00Z",
          completed_at: "2026-04-11T09:00:00Z",
          created_at: "2026-04-09T10:00:00Z",
        },
      ],
      communications: [],
      report: null,
      labels: {
        appointments_timeline_appointment_created: "Appointment created",
        appointments_timeline_scheduled_slot: "Scheduled slot",
        appointments_timeline_interpreter_pending: "Interpreter pending",
        appointments_timeline_interpreter_assigned: "Interpreter assigned",
        appointments_timeline_interpreter_accepted: "Interpreter accepted",
        appointments_timeline_interpreter_declined: "Interpreter declined",
        appointments_timeline_interpreter_discussion: "Interpreter in discussion",
        appointments_timeline_checklist_completed: "Checklist completed",
        appointments_timeline_checklist_pending: "Checklist pending",
        appointments_timeline_external_response_logged: "External response logged",
        appointments_timeline_external_communication_cancelled:
          "External communication cancelled",
        appointments_timeline_external_communication_closed:
          "External communication closed",
        appointments_timeline_interpreter_report_submitted:
          "Interpreter report submitted",
        appointments_timeline_interpreter_report_approved:
          "Interpreter report approved",
        appointments_timeline_interpreter_report_rejected:
          "Interpreter report rejected",
        appointments_timeline_concierge_transfer_completed:
          "Localized concierge transfer summary",
      },
    });

    expect(events.find((item) => item.id === "service:svc-2")).toMatchObject({
      title: "Localized concierge transfer summary",
      kind: "concierge",
    });
  });
});

describe("shouldUseInterpreterMobileAgenda", () => {
  it("enables the compact mobile agenda only for interpreter roles on mobile", () => {
    expect(shouldUseInterpreterMobileAgenda("interpreter", true)).toBe(true);
    expect(shouldUseInterpreterMobileAgenda("teamlead_interpreter", true)).toBe(
      true,
    );
    expect(shouldUseInterpreterMobileAgenda("patient_manager", true)).toBe(
      false,
    );
    expect(shouldUseInterpreterMobileAgenda("interpreter", false)).toBe(false);
  });
});

describe("buildInterpreterMobileAgendaSections", () => {
  it("groups visible appointments by day in ascending slot order and skips cancelled rows", () => {
    const sections = buildInterpreterMobileAgendaSections(
      [
        {
          id: "apt-2",
          date: "2026-04-14",
          time_start: "12:00",
          status: "confirmed",
          interpreter_response: "accepted",
        },
        {
          id: "apt-1",
          date: "2026-04-14",
          time_start: "08:30",
          status: "planned",
          interpreter_response: "pending",
        },
        {
          id: "apt-3",
          date: "2026-04-15",
          time_start: null,
          status: "planned",
          interpreter_response: null,
        },
        {
          id: "apt-4",
          date: "2026-04-15",
          time_start: "07:00",
          status: "cancelled",
          interpreter_response: "pending",
        },
      ],
      "2026-04-14",
    );

    expect(sections).toHaveLength(2);
    expect(sections[0]).toMatchObject({
      date: "2026-04-14",
      label: "Пациенты сегодня",
      itemCount: 2,
      pendingResponseCount: 1,
    });
    expect(sections[0].items.map((item) => item.id)).toEqual([
      "apt-1",
      "apt-2",
    ]);
    expect(sections[1]).toMatchObject({
      date: "2026-04-15",
      itemCount: 1,
      pendingResponseCount: 0,
    });
    expect(sections[1].items.map((item) => item.id)).toEqual(["apt-3"]);
  });
});

describe("buildInterpreterMobileAgendaSections for a visit over several days", () => {
  const items = [
    {
      id: "overnight",
      date: "2026-12-01",
      end_date: "2026-12-02",
      time_start: "20:00",
      time_end: "10:00",
      status: "confirmed",
      interpreter_response: "accepted",
    },
    {
      id: "morning",
      date: "2026-12-02",
      time_start: "08:00",
      status: "planned",
      interpreter_response: "pending",
    },
    {
      id: "stay",
      date: "2026-12-02",
      end_date: "2026-12-04",
      time_start: null,
      status: "planned",
      interpreter_response: null,
    },
  ];

  it("lists the visit under each of its days, a running one first", () => {
    const sections = buildInterpreterMobileAgendaSections(items, "2026-11-30");
    expect(sections.map((section) => [section.date, section.items.map((item) => item.id)])).toEqual([
      ["2026-12-01", ["overnight"]],
      ["2026-12-02", ["overnight", "morning", "stay"]],
      ["2026-12-03", ["stay"]],
      ["2026-12-04", ["stay"]],
    ]);
    expect(sections[1].itemCount).toBe(3);
  });

  it("stays inside the loaded period", () => {
    const sections = buildInterpreterMobileAgendaSections(items, "2026-11-30", undefined, {
      dateFrom: "2026-12-02",
      dateTo: "2026-12-03",
    });
    expect(sections.map((section) => section.date)).toEqual(["2026-12-02", "2026-12-03"]);
    expect(sections[0].items.map((item) => item.id)).toEqual(["overnight", "morning", "stay"]);
  });
});
