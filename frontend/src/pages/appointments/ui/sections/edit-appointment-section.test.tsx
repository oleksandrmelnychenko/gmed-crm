import { AdapterDayjs } from "@mui/x-date-pickers/AdapterDayjs";
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AppointmentDetail } from "@/pages/appointments/model/types";

import { MemoizedEditAppointmentSection } from "./edit-appointment-section";

const state = vi.hoisted(() => ({
  lang: "ru" as "ru" | "de",
  patientOrders: [] as Array<{
    id: string;
    order_number: string;
    phase: string;
    status: string;
    date_from?: string | null;
    date_to?: string | null;
  }>,
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => state.lang,
    useLang: () => ({
      lang: state.lang,
      t: actual.t(state.lang),
      setLang: () => {},
    }),
  };
});

vi.mock("@/pages/appointments/data/use-patient-order-options", () => ({
  usePatientOrderOptions: () => state.patientOrders,
}));

vi.mock("@/pages/appointments/ui/shared/workspace-primitives", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/pages/appointments/ui/shared/workspace-primitives")>();
  return {
    ...actual,
    AppointmentEditorSheet: ({
      open,
      children,
      footer,
    }: {
      open: boolean;
      children: ReactNode;
      footer: ReactNode;
    }) => (open ? <form data-testid="mock-edit-sheet">{children}{footer}</form> : null),
  };
});

function makeDetail(overrides: Partial<AppointmentDetail> = {}): AppointmentDetail {
  return {
    id: "apt-1",
    patient_id: "pat-1",
    patient_name: "Max Muster",
    patient_pid: "P-100",
    order_id: "ord-1",
    order_number: "ORD-1",
    provider_id: "prov-1",
    provider_name: "Charité",
    doctor_id: "doc-1",
    doctor_name: "Dr. Weber",
    additional_doctors: [],
    owner_user_id: "u-1",
    owner_name: "PM Muster",
    owner_role: "patient_manager",
    interpreter_id: null,
    interpreter_name: null,
    interpreter_response: null,
    interpreter_needed: false,
    type: "medical",
    care_path_kind: "regular",
    status: "planned",
    checklist_phase: "preparation",
    title: "Kardiologie",
    date: "2020-05-10",
    end_date: null,
    time_start: "09:00:00",
    time_end: "10:00:00",
    location: "Charité",
    category: null,
    notes: null,
    patient_plan_text: null,
    patient_preparation_note: null,
    recurrence_frequency: null,
    recurrence_interval: null,
    recurrence_count: null,
    recurrence_until: null,
    recurrence_end_mode: null,
    recurrence_series_size: 0,
    is_blocked: false,
    ...overrides,
  } as unknown as AppointmentDetail;
}

function renderEdit(
  detailOverrides: Partial<AppointmentDetail> = {},
  orderPeriod?: { dateFrom?: string | null; dateTo?: string | null } | null,
) {
  return renderToStaticMarkup(
    <LocalizationProvider dateAdapter={AdapterDayjs}>
      <MemoizedEditAppointmentSection
        detail={makeDetail(detailOverrides)}
        appointments={[]}
        providers={[{ id: "prov-1", name: "Charité", provider_type: "medical" } as never]}
        taxonomyNodes={[]}
        staff={[]}
        interpreters={[]}
        permissions={{ canEditSchedule: true, canManageStatus: true, canManageChecklist: true }}
        orderPeriod={orderPeriod}
        showSummary={false}
        open
        onSaved={() => {}}
      />
    </LocalizationProvider>,
  );
}

describe("EditAppointmentSection date warnings (QA T2-12)", () => {
  beforeEach(() => {
    state.lang = "ru";
    state.patientOrders = [];
  });

  it("shows non-blocking RU and DE warnings for past dates and outside-order-period dates", () => {
    state.patientOrders = [
      {
        id: "ord-1",
        order_number: "ORD-1",
        phase: "planning",
        status: "active",
        date_from: "2030-05-15",
        date_to: "2030-05-25",
      },
    ];

    const ruHtml = renderEdit({ date: "2020-05-10", status: "planned" });
    expect(ruHtml).toContain('data-testid="edit-appointment-date-warnings"');
    expect(ruHtml).toContain('data-testid="edit-appointment-date-warning-past_date"');
    expect(ruHtml).toContain("Дата приёма в прошлом (10.05.2020).");
    expect(ruHtml).toContain('data-testid="edit-appointment-date-warning-outside_order_period"');
    expect(ruHtml).toContain("Дата приёма вне периода заказа (15.05.2030 – 25.05.2030).");

    state.lang = "de";
    const deHtml = renderEdit({ date: "2020-05-10", status: "confirmed" });
    expect(deHtml).toContain("Das Termindatum liegt in der Vergangenheit (10.05.2020).");
    expect(deHtml).toContain(
      "Das Termindatum liegt außerhalb des Auftragszeitraums (15.05.2030 – 25.05.2030).",
    );
  });

  it("falls back to the orderPeriod prop before patientOrders load and hides warnings when in range", () => {
    const outOfRange = renderEdit(
      { date: "2099-05-10", status: "planned" },
      { dateFrom: "2099-05-15", dateTo: "2099-05-25" },
    );
    expect(outOfRange).not.toContain('data-testid="edit-appointment-date-warning-past_date"');
    expect(outOfRange).toContain('data-testid="edit-appointment-date-warning-outside_order_period"');

    const inRange = renderEdit(
      { date: "2099-05-20", status: "planned" },
      { dateFrom: "2099-05-15", dateTo: "2099-05-25" },
    );
    expect(inRange).not.toContain('data-testid="edit-appointment-date-warnings"');
  });
});
