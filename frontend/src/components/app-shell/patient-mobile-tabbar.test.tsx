import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

const mockAuth = {
  user: null as null | {
    id: string;
    role: string;
    portal_mode?: "lead" | "patient" | null;
    patients?: Array<{
      id: string;
      name: string;
      has_active_subscription?: boolean;
      subscription_paused?: boolean;
    }>;
  },
};

vi.mock("@/lib/auth", () => ({
  useAuth: () => mockAuth,
}));

vi.mock("@/lib/nav-state", () => ({
  useNavState: () => ({ collapsed: true, compactViewport: true, toggle: vi.fn(), close: vi.fn() }),
}));

vi.mock("@/lib/use-nav-counters", () => ({
  useNavCounters: () => ({ chatUnread: 3, newLeads: 0 }),
}));

vi.mock("@/lib/portal-patient-context", () => ({
  usePortalPatientId: () => "patient-1",
}));

import { PatientMobileTabbar } from "./patient-mobile-tabbar";

function renderTabbar(props: { hidden?: boolean; initialPath?: string } = {}) {
  return renderToStaticMarkup(
    <MemoryRouter initialEntries={[props.initialPath ?? "/"]}>
      <PatientMobileTabbar hidden={props.hidden} />
    </MemoryRouter>,
  );
}

describe("PatientMobileTabbar", () => {
  it("renders a role=toolbar (never a <nav> landmark) for full patients with subscribed chat", () => {
    mockAuth.user = {
      id: "user-1",
      role: "patient",
      portal_mode: "patient",
      patients: [{ id: "patient-1", name: "Anna", has_active_subscription: true }],
    };

    const html = renderTabbar();

    expect(html).toContain('role="toolbar"');
    expect(html).toContain('data-testid="patient-mobile-tabbar"');
    expect(html).not.toContain("<nav");
    expect(html).toContain('href="/appointments"');
    expect(html).toContain('href="/documents"');
    expect(html).toContain('href="/chat"');
    expect(html).toContain(">3<");
    expect(html).toContain('data-testid="patient-tabbar-menu"');
  });

  it("renders a dialog-triggering lock button for chat when the patient has no active tariff", () => {
    mockAuth.user = {
      id: "user-2",
      role: "patient",
      portal_mode: "patient",
      patients: [{ id: "patient-1", name: "Anna", has_active_subscription: false }],
    };

    const html = renderTabbar();

    expect(html).toContain('aria-haspopup="dialog"');
    expect(html).not.toContain('href="/chat"');
  });

  it("does not render for lead cabinet users", () => {
    mockAuth.user = {
      id: "lead-1",
      role: "patient",
      portal_mode: "lead",
      patients: [],
    };

    expect(renderTabbar()).toBe("");
  });

  it("does not render for staff users or when explicitly hidden", () => {
    mockAuth.user = {
      id: "staff-1",
      role: "ceo",
    };
    expect(renderTabbar()).toBe("");

    mockAuth.user = {
      id: "user-1",
      role: "patient",
      portal_mode: "patient",
      patients: [{ id: "patient-1", name: "Anna", has_active_subscription: true }],
    };
    expect(renderTabbar({ hidden: true })).toBe("");
  });
});
