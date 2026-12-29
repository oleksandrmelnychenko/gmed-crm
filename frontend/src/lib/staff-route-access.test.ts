import { describe, expect, it } from "vitest";

import appSource from "../App.tsx?raw";

import {
  ALL_STAFF_ROLES,
  canAccessLeadPortalRoute,
  canAccessPatientPortalRoute,
  canAccessStaffRoute,
  isLeadPortalUser,
  listLeadPortalNavItems,
  listPatientPortalNavItems,
  portalNavItemAlsoActive,
  listStaffNavItems,
  staffHrefIfAllowed,
} from "./staff-route-access";

const nav = (role: string, capabilities?: readonly string[] | null) =>
  listStaffNavItems(role, capabilities).map((item) => item.to);

describe("staff route access by capability", () => {
  it("opens the dashboard to every staff role", () => {
    for (const role of ALL_STAFF_ROLES) {
      expect(canAccessStaffRoute(role, "/")).toBe(true);
    }
    expect(canAccessStaffRoute("patient", "/")).toBe(false);
    expect(canAccessStaffRoute("unknown", "/")).toBe(false);
  });

  it("gives CEO every mounted staff workspace", () => {
    const paths = [
      "/chat",
      "/feedback",
      "/reports",
      "/leads",
      "/patients/patient-1",
      "/providers/provider-1",
      "/orders/order-1",
      "/contracts",
      "/invoices",
      "/company-finance",
      "/finance-catalog",
      "/documents/document-1",
      "/files",
      "/specializations",
      "/concierge",
      "/task-manager",
      "/services",
      "/appointments",
      "/employees",
      "/interpreters",
      "/sops",
      "/admin/users",
      "/admin/access",
      "/admin/settings",
      "/admin/signatures",
      "/admin/api-connections",
      "/admin/datev",
      "/personnel",
      "/personnel/employee-1",
      "/my-personnel-file",
    ];
    for (const path of paths) {
      expect(canAccessStaffRoute("ceo", path), path).toBe(true);
    }
  });

  it("keeps Concierge in the operational workspace only", () => {
    for (const path of [
      "/",
      "/hotels",
      "/reports/hotels",
      "/chat",
      "/leads",
      "/providers/provider-1",
      "/projects",
      "/files",
      "/concierge",
      "/task-manager",
      "/services",
      "/appointments",
      "/employees",
      "/patients",
      "/patients/patient-1",
      "/documents",
      "/documents/document-1",
      "/sops",
      "/feedback",
      // Read-only service part of an order (server projection).
      "/orders",
    ]) {
      expect(canAccessStaffRoute("concierge", path), path).toBe(true);
    }
    for (const path of [
      "/reports",
      "/contracts",
      "/invoices",
      "/company-finance",
      "/finance-catalog",
      "/specializations",
      "/interpreters",
      "/admin/users",
    ]) {
      expect(canAccessStaffRoute("concierge", path), path).toBe(false);
    }
  });

  it("opens invoices to every role the API lets read them", () => {
    for (const role of ["ceo", "ceo_assistant", "patient_manager", "billing"] as const) {
      expect(canAccessStaffRoute(role, "/invoices"), role).toBe(true);
    }
    expect(canAccessStaffRoute("patient_manager", "/company-finance")).toBe(false);
    expect(canAccessStaffRoute("interpreter", "/invoices")).toBe(false);
    expect(canAccessStaffRoute("sales", "/invoices")).toBe(false);
  });

  it("keeps Billing in finance workspaces and out of operations/admin", () => {
    for (const path of [
      "/",
      "/chat",
      "/reports",
      "/sops",
      "/patients/patient-1",
      "/providers/provider-1",
      "/orders/order-1",
      "/contracts",
      "/invoices",
      "/company-finance",
      "/finance-catalog",
      "/documents",
      "/files",
      "/services",
      "/admin/datev",
    ]) {
      expect(canAccessStaffRoute("billing", path), path).toBe(true);
    }
    for (const path of [
      "/leads",
      "/appointments",
      "/employees",
      "/feedback",
      "/specializations",
      "/admin/users",
      "/admin/settings",
    ]) {
      expect(canAccessStaffRoute("billing", path), path).toBe(false);
    }
  });

  it("gives Sales the leads, providers, reports and chat cabinet", () => {
    for (const path of [
      "/",
      "/leads",
      "/providers",
      "/providers/provider-1",
      "/reports",
      "/chat",
      "/task-manager",
      "/projects",
      "/files",
      "/sops",
      "/notes",
    ]) {
      expect(canAccessStaffRoute("sales", path), path).toBe(true);
    }
    for (const path of [
      "/patients",
      "/patients/patient-1",
      "/orders",
      "/invoices",
      "/company-finance",
      "/documents",
      "/appointments",
      "/hotels",
      "/services",
      "/admin/users",
      "/admin/settings",
    ]) {
      expect(canAccessStaffRoute("sales", path), path).toBe(false);
    }
    const sales = nav("sales");
    expect(sales).toContain("/leads");
    expect(sales).toContain("/providers");
    expect(sales).toContain("/reports");
    expect(sales).toContain("/chat");
    expect(sales).not.toContain("/patients");
  });

  it("gives the CEO assistant the read-only business cabinet", () => {
    for (const path of [
      "/patients",
      "/patients/patient-1",
      "/orders",
      "/contracts",
      "/invoices",
      "/company-finance",
      "/finance-catalog",
      "/documents",
      "/reports",
      "/leads",
      "/appointments",
      "/providers",
      "/services",
      "/hotels",
      "/chat",
      "/task-manager",
      "/sops",
      // The DSGVO register, read-only (QA 2026-10-12 B3-11).
      "/admin/compliance",
    ]) {
      expect(canAccessStaffRoute("ceo_assistant", path), path).toBe(true);
    }
    for (const path of ["/admin/users", "/admin/settings", "/admin/access"]) {
      expect(canAccessStaffRoute("ceo_assistant", path), path).toBe(false);
    }
    const assistant = nav("ceo_assistant");
    // The staff directory is read-only for the assistant (QA 2026-11-10, E-F-2).
    expect(canAccessStaffRoute("ceo_assistant", "/employees")).toBe(true);
    expect(assistant).toContain("/employees");
    for (const path of ["/patients", "/orders", "/contracts", "/invoices", "/documents", "/reports"]) {
      expect(assistant, path).toContain(path);
    }
  });

  it("gives the IT admin the technical cabinet and nothing clinical", () => {
    const technical = [
      "/admin/users",
      "/admin/access",
      "/admin/security",
      "/admin/settings",
      "/admin/activity",
      "/admin/health",
      "/admin/api-connections",
      "/admin/announcements",
      "/admin/custom-fields",
      "/admin/datev",
      "/admin/compliance",
      "/incidents",
      "/account",
      "/security/two-factor",
      "/sops",
      "/notes",
      "/",
    ];
    for (const path of technical) {
      expect(canAccessStaffRoute("it_admin", path), path).toBe(true);
    }
    for (const path of [
      "/patients",
      "/patients/patient-1",
      "/appointments",
      "/documents",
      "/leads",
      "/orders",
      "/invoices",
      "/task-manager",
      "/projects",
      "/files",
      "/reports",
      "/providers",
    ]) {
      expect(canAccessStaffRoute("it_admin", path), path).toBe(false);
    }
    // Notification channels are hidden for everyone (owner decision 2026-11-12).
    for (const role of ["ceo", "it_admin"]) {
      expect(canAccessStaffRoute(role, "/admin/notifications"), role).toBe(false);
      expect(canAccessStaffRoute(role, "/admin/notifications/channel-1"), role).toBe(false);
      expect(nav(role), role).not.toContain("/admin/notifications");
    }
    const itAdmin = nav("it_admin");
    for (const path of technical) {
      // `/security/two-factor` is a nav-less alias of the /account page.
      if (path === "/security/two-factor") {
        continue;
      }
      expect(itAdmin, path).toContain(path);
    }
    expect(itAdmin).not.toContain("/patients");
    // Chat with PM, Billing and the CEO (RBAC matrix «Комунікація», QA E-03).
    expect(canAccessStaffRoute("it_admin", "/chat")).toBe(true);
    expect(itAdmin).toContain("/chat");
    expect(itAdmin).not.toContain("/appointments");
    expect(staffHrefIfAllowed("it_admin", "/patients")).toBe("/");
    expect(staffHrefIfAllowed("it_admin", "/admin/users")).toBe("/admin/users");
  });

  it("keeps interpreters on assignments, documents and the calendar", () => {
    for (const role of ["interpreter", "teamlead_interpreter"] as const) {
      for (const path of ["/patients/patient-1", "/appointments", "/documents", "/providers", "/chat", "/task-manager", "/sops"]) {
        expect(canAccessStaffRoute(role, path), `${role} -> ${path}`).toBe(true);
      }
      for (const path of ["/leads", "/invoices", "/admin/users", "/reports"]) {
        expect(canAccessStaffRoute(role, path), `${role} -> ${path}`).toBe(false);
      }
    }
    // The team lead reads the interpreter part of an order; the interpreter
    // has no order access.
    expect(canAccessStaffRoute("teamlead_interpreter", "/orders")).toBe(true);
    expect(canAccessStaffRoute("interpreter", "/orders")).toBe(false);
  });

  it("gives the interpreter team lead no patient list and no «Пациенты» menu item", () => {
    // Owner 2026-11-11: the list is always empty for the role. A patient record
    // opened from an appointment stays reachable; the server decides per patient.
    expect(canAccessStaffRoute("teamlead_interpreter", "/patients")).toBe(false);
    expect(canAccessStaffRoute("teamlead_interpreter", "/patients", ["patients.view"])).toBe(false);
    expect(staffHrefIfAllowed("teamlead_interpreter", "/patients?patient=patient-1")).toBe("/");
    expect(canAccessStaffRoute("teamlead_interpreter", "/patients/patient-1")).toBe(true);
    expect(nav("teamlead_interpreter")).not.toContain("/patients");
    // The interpreter keeps both.
    expect(canAccessStaffRoute("interpreter", "/patients")).toBe(true);
    expect(nav("interpreter")).toContain("/patients");
  });

  it("locks the P0 operations workspaces to their capability contracts", () => {
    const matrix = {
      "/notes": [...ALL_STAFF_ROLES],
      "/task-manager": [
        "ceo",
        "ceo_assistant",
        "patient_manager",
        "sales",
        "concierge",
        "billing",
        "teamlead_interpreter",
        "interpreter",
      ],
      "/imaging-studies": ["ceo"],
      "/files": [
        "ceo",
        "ceo_assistant",
        "patient_manager",
        "sales",
        "concierge",
        "billing",
        "teamlead_interpreter",
        "interpreter",
      ],
      "/concierge": [
        "ceo",
        "ceo_assistant",
        "patient_manager",
        "sales",
        "concierge",
        "billing",
        "teamlead_interpreter",
        "interpreter",
      ],
      "/company-finance": ["ceo", "ceo_assistant", "billing"],
      "/admin/api-connections": ["ceo", "it_admin"],
      "/admin/users": ["ceo", "it_admin"],
      "/leads": ["ceo", "ceo_assistant", "patient_manager", "concierge", "sales"],
      // feedback.view; capture stays behind feedback.capture on the page.
      "/feedback": ["ceo", "ceo_assistant", "patient_manager", "teamlead_interpreter", "concierge"],
    } as const;

    for (const [path, allowedRoles] of Object.entries(matrix)) {
      for (const role of ALL_STAFF_ROLES) {
        expect(canAccessStaffRoute(role, path), `${role} -> ${path}`).toBe(
          (allowedRoles as readonly string[]).includes(role),
        );
        const hiddenFromCombinedNavigation = path === "/concierge";
        expect(nav(role).includes(path), `${role} nav -> ${path}`).toBe(
          (allowedRoles as readonly string[]).includes(role) && !hiddenFromCombinedNavigation,
        );
      }
    }
  });

  it("derives navigation from the same rules", () => {
    const ceo = nav("ceo");
    expect(ceo.indexOf("/imaging-studies")).toBe(ceo.indexOf("/documents") + 1);
    expect(ceo.indexOf("/files")).toBe(ceo.indexOf("/imaging-studies") + 1);

    const concierge = nav("concierge");
    expect(concierge).toContain("/leads");
    expect(concierge).toContain("/appointments");
    expect(concierge).toContain("/employees");
    expect(concierge).not.toContain("/concierge");
    expect(concierge).toContain("/task-manager");
    expect(concierge).toContain("/projects");
    expect(concierge).toContain("/files");
    expect(concierge).toContain("/documents");
    expect(concierge).toContain("/patients");
    expect(concierge).toContain("/feedback");
    expect(concierge).not.toContain("/reports");

    const billing = nav("billing");
    expect(billing).toContain("/invoices");
    expect(billing).toContain("/company-finance");
    expect(billing).toContain("/finance-catalog");
    expect(billing).not.toContain("/concierge");
    expect(billing).toContain("/task-manager");
    expect(billing).not.toContain("/appointments");

    expect(ceo).not.toContain("/concierge");
    expect(ceo).toContain("/task-manager");
    expect(ceo).toContain("/projects");
  });

  it("leads each cabinet's navigation with its primary modules", () => {
    const leading = (role: string, count: number) =>
      listStaffNavItems(role)
        .map((item) => item.id)
        .slice(0, count);
    expect(leading("billing", 4)).toEqual(["invoices", "orders", "company-finance", "contracts"]);
    expect(leading("concierge", 4)).toEqual(["services", "hotels", "appointments", "leads"]);
    expect(leading("patient_manager", 4)).toEqual(["patients", "leads", "orders", "contracts"]);
    expect(leading("sales", 4)).toEqual(["leads", "providers", "reports", "chat"]);
    expect(leading("ceo_assistant", 4)).toEqual([
      "task-manager",
      "appointments",
      "patients",
      "reports",
    ]);
    // The teamlead's team list is a menu entry (QA E-34); `/appointments?focus=reports`
    // has none, so the interpreter cabinet leads with the rest of its list.
    expect(leading("teamlead_interpreter", 4)).toEqual([
      "appointments",
      "interpreters",
      "documents",
      "task-manager",
    ]);
    expect(leading("interpreter", 3)).toEqual(["appointments", "documents", "task-manager"]);
    expect(leading("it_admin", 8)).toEqual([
      "admin/users",
      "admin/security",
      "admin/settings",
      "admin/activity",
      "admin/health",
      "admin/api-connections",
      "admin/datev",
      "incidents",
    ]);
    // The CEO keeps the rule order of the full navigation.
    expect(listStaffNavItems("ceo")[0]?.id).toBe("task-manager");
    // Every role keeps /account and the dashboard.
    for (const role of ALL_STAFF_ROLES) {
      expect(nav(role), role).toContain("/account");
      expect(nav(role), role).toContain("/");
    }
  });

  it("keeps one menu item for the external services: API connections", () => {
    for (const role of ["ceo", "it_admin"]) {
      expect(nav(role), role).toContain("/admin/api-connections");
      // The former signature page has no item of its own; its address forwards.
      expect(nav(role), role).not.toContain("/admin/signatures");
      expect(canAccessStaffRoute(role, "/admin/signatures"), role).toBe(true);
    }
    expect(nav("ceo_assistant")).not.toContain("/admin/api-connections");
    expect(canAccessStaffRoute("billing", "/admin/api-connections")).toBe(false);
  });

  it("leaves whole sections empty for roles outside them", () => {
    const sections = (role: string) => new Set(listStaffNavItems(role).map((item) => item.section));
    expect(sections("it_admin").has("crm")).toBe(false);
    expect(sections("it_admin").has("medicine")).toBe(false);
    expect(sections("sales").has("accounting")).toBe(false);
    expect(sections("sales").has("admin")).toBe(false);
    expect(sections("interpreter").has("accounting")).toBe(false);
    expect(sections("interpreter").has("admin")).toBe(false);
  });

  it("opens the interpreters registry to the roles that hold interpreters.view", () => {
    expect(canAccessStaffRoute("teamlead_interpreter", "/interpreters")).toBe(true);
    expect(canAccessStaffRoute("patient_manager", "/interpreters/staff-1")).toBe(true);
    expect(canAccessStaffRoute("interpreter", "/interpreters")).toBe(false);
    expect(canAccessStaffRoute("concierge", "/interpreters")).toBe(false);
    // The team list is a menu entry for the teamlead; the CEO keeps one entry
    // ("employees") for the same people (QA E-34).
    expect(nav("teamlead_interpreter")).toContain("/interpreters");
    expect(nav("ceo")).not.toContain("/interpreters");
    expect(nav("ceo")).toContain("/employees");
    expect(nav("interpreter")).not.toContain("/interpreters");
  });

  it("prefers the capabilities reported by /me over the role mirror", () => {
    expect(canAccessStaffRoute("it_admin", "/patients", ["patients.view"])).toBe(true);
    expect(canAccessStaffRoute("ceo", "/patients", [])).toBe(false);
    expect(canAccessStaffRoute("ceo", "/patients", null)).toBe(true);
    expect(staffHrefIfAllowed("sales", "/invoices", ["invoices.view"])).toBe("/invoices");

    const chatOnly = nav("sales", ["chat.use"]);
    expect(chatOnly).toContain("/chat");
    expect(chatOnly).not.toContain("/leads");
    // Rules without a capability still fall back to their role list.
    expect(chatOnly).toContain("/notes");
    expect(chatOnly).toContain("/");
  });

  it("opens personnel files to personnel.view only (CEO)", () => {
    for (const role of ALL_STAFF_ROLES) {
      const allowed = role === "ceo";
      expect(canAccessStaffRoute(role, "/personnel"), role).toBe(allowed);
      expect(canAccessStaffRoute(role, "/personnel/employee-1"), role).toBe(allowed);
      expect(nav(role).includes("/personnel"), role).toBe(allowed);
    }
    expect(canAccessStaffRoute("it_admin", "/personnel", ["personnel.view"])).toBe(true);
    const ceo = nav("ceo");
    expect(ceo.indexOf("/personnel")).toBe(ceo.indexOf("/admin/datev") + 1);
  });

  it("shows the own personnel file entry only with a linked file", () => {
    for (const role of ALL_STAFF_ROLES) {
      // The page itself answers "no file" (the server checks ownership).
      expect(canAccessStaffRoute(role, "/my-personnel-file"), role).toBe(true);
      expect(nav(role), role).not.toContain("/my-personnel-file");
      const withFile = listStaffNavItems(role, null, { hasPersonnelFile: true }).map((item) => item.to);
      expect(withFile, role).toContain("/my-personnel-file");
      expect(withFile.indexOf("/my-personnel-file"), role).toBe(withFile.indexOf("/account") + 1);
    }
    expect(canAccessStaffRoute("patient", "/my-personnel-file")).toBe(false);
  });

  it("keeps the new-order route available to patient managers", () => {
    const href = "/orders?create=1&patient=patient-1";

    expect(canAccessStaffRoute("patient_manager", href)).toBe(true);
    expect(staffHrefIfAllowed("patient_manager", href)).toBe(href);
    expect(nav("patient_manager")).toContain("/orders");
  });
});

describe("video calls page", () => {
  const CHAT_ROLES = [
    "ceo",
    "ceo_assistant",
    "patient_manager",
    "teamlead_interpreter",
    "interpreter",
    "concierge",
    "billing",
    "it_admin",
    "sales",
  ] as const;

  it("the_video_calls_route_follows_video_calls_use", () => {
    for (const role of CHAT_ROLES) {
      expect(canAccessStaffRoute(role, "/video-calls"), role).toBe(true);
      expect(canAccessStaffRoute(role, "/video-calls", ["chat.use"]), role).toBe(false);
      expect(canAccessStaffRoute(role, "/video-calls", ["video_calls.use"]), role).toBe(true);
    }
    expect(canAccessStaffRoute("patient", "/video-calls")).toBe(false);
    expect(canAccessStaffRoute("patient", "/video-calls", ["video_calls.use"])).toBe(false);
  });

  it("the_video_calls_menu_item_needs_video_calls_enabled", () => {
    for (const role of CHAT_ROLES) {
      expect(nav(role), role).not.toContain("/video-calls");
      const withVideo = listStaffNavItems(role, null, { videoCallsEnabled: true }).map((item) => item.to);
      expect(withVideo, role).toContain("/video-calls");
      // Sales lead with their own four entries (chat among them); the rest follow the rule order.
      if (role === "sales") expect(withVideo.indexOf("/video-calls"), role).toBeGreaterThan(withVideo.indexOf("/chat"));
      else expect(withVideo.indexOf("/video-calls"), role).toBe(withVideo.indexOf("/chat") + 1);
      expect(withVideo.indexOf("/notes"), role).toBe(withVideo.indexOf("/video-calls") + 1);
    }
    const withoutCapability = listStaffNavItems("sales", ["chat.use"], { videoCallsEnabled: true }).map((item) => item.to);
    expect(withoutCapability).not.toContain("/video-calls");
  });
});

describe("video call link", () => {
  it("opens /call/:id to every signed-in role", () => {
    for (const role of ALL_STAFF_ROLES) {
      expect(canAccessStaffRoute(role, "/call/call-1")).toBe(true);
    }
    expect(canAccessPatientPortalRoute("/call/call-1")).toBe(true);
    expect(canAccessLeadPortalRoute("/call/call-1")).toBe(true);
    expect(canAccessPatientPortalRoute("/call")).toBe(false);
    expect(canAccessPatientPortalRoute("/call/call-1/extra")).toBe(false);
    expect(nav("ceo")).not.toContain("/call");
  });
});

describe("patient portal routes", () => {
  it("keeps the existing patient portal whitelist", () => {
    expect(canAccessPatientPortalRoute("/")).toBe(true);
    expect(canAccessPatientPortalRoute("/chat")).toBe(true);
    expect(canAccessPatientPortalRoute("/documents?tab=portal")).toBe(true);
    expect(canAccessPatientPortalRoute("/subscriptions")).toBe(true);
    expect(canAccessPatientPortalRoute("/notifications")).toBe(true);
    expect(canAccessPatientPortalRoute("/reports")).toBe(false);
    expect(canAccessPatientPortalRoute("/patients")).toBe(false);
  });

  it("keeps the canonical portal navigation order", () => {
    expect(listPatientPortalNavItems().map((item) => item.to)).toEqual([
      "/",
      "/documents",
      "/account",
      "/medical-record",
      "/lab-results",
      "/imaging",
      "/appointments",
      "/services",
      "/chat",
      "/feedback",
      "/invoices",
    ]);
    // Pages without a menu entry stay pages of the portal.
    for (const path of ["/privacy", "/subscriptions", "/notifications", "/legal"]) {
      expect(canAccessPatientPortalRoute(path)).toBe(true);
    }
    // Recommendations stand on the overview: no menu entry, the page stays.
    expect(canAccessPatientPortalRoute("/recommendations")).toBe(true);
    // The groups of the staff patient card; the legal notice stands below them.
    expect(listPatientPortalNavItems().map((item) => item.group ?? null)).toEqual([
      "patient", "patient", "patient",
      "medicine", "medicine", "medicine", "medicine",
      "coordination", "coordination", "coordination",
      "finance",
    ]);
  });

  it("highlights the entry a page without its own entry is reached from (QA 2026-12-08, T6-18)", () => {
    const entryFor = (pathname: string) =>
      listPatientPortalNavItems().filter((item) => portalNavItemAlsoActive(item, pathname)).map((item) => item.id);
    expect(entryFor("/privacy")).toEqual(["account"]);
    expect(entryFor("/legal")).toEqual(["account"]);
    expect(entryFor("/subscriptions")).toEqual(["services"]);
    expect(entryFor("/subscriptions/")).toEqual(["services"]);
    expect(entryFor("/recommendations")).toEqual(["dashboard"]);
    expect(entryFor("/notifications")).toEqual(["dashboard"]);
    // Pages with their own entry: only that entry (NavLink) is highlighted.
    expect(entryFor("/account")).toEqual([]);
    expect(entryFor("/services")).toEqual([]);
    expect(entryFor("/")).toEqual([]);
    expect(entryFor("/privacy-policy")).toEqual([]);
  });
});

describe("lead cabinet routes (owner decision 2026-10-03)", () => {
  it("is decided by the server flag, not guessed", () => {
    expect(isLeadPortalUser({ role: "patient", portal_mode: "lead" })).toBe(true);
    expect(isLeadPortalUser({ role: "patient", portal_mode: "patient" })).toBe(false);
    expect(isLeadPortalUser({ role: "patient" })).toBe(false);
    expect(isLeadPortalUser({ role: "ceo", portal_mode: "lead" })).toBe(false);
    expect(isLeadPortalUser(null)).toBe(false);
  });

  it("keeps disclosure inside the request and accepts its old bookmark", () => {
    expect(listLeadPortalNavItems().map((item) => item.to)).toEqual(["/", "/account", "/legal"]);
    expect(listLeadPortalNavItems().map((item) => item.labelKey)).not.toContain("nav_trusted_persons");
    expect(canAccessLeadPortalRoute("/")).toBe(true);
    expect(canAccessLeadPortalRoute("/trusted-persons")).toBe(true);
    expect(canAccessLeadPortalRoute("/account")).toBe(true);
    for (const path of ["/notifications", "/chat", "/appointments", "/documents", "/invoices", "/privacy"]) {
      expect(canAccessLeadPortalRoute(path)).toBe(false);
    }
  });

  it("adds the request page to the portal of a patient who also fills in a request", () => {
    expect(listPatientPortalNavItems({ leadRequests: true }).map((item) => item.to).slice(0, 2)).toEqual([
      "/",
      "/request",
    ]);
    expect(listPatientPortalNavItems().map((item) => item.to)).not.toContain("/request");
    expect(listPatientPortalNavItems().map((item) => item.to)).not.toContain("/trusted-persons");
    expect(canAccessPatientPortalRoute("/request")).toBe(true);
    expect(canAccessPatientPortalRoute("/trusted-persons")).toBe(true);
  });
});

describe("translation glossary route access", () => {
  it("opens /admin/translation-glossary to authorized staff roles only", () => {
    for (const role of [
      "ceo",
      "ceo_assistant",
      "patient_manager",
      "teamlead_interpreter",
      "interpreter",
      "it_admin",
    ] as const) {
      expect(canAccessStaffRoute(role, "/admin/translation-glossary"), role).toBe(true);
      expect(nav(role), role).toContain("/admin/translation-glossary");
    }

    for (const role of ["billing", "sales", "concierge", "patient"] as const) {
      expect(canAccessStaffRoute(role, "/admin/translation-glossary"), role).toBe(false);
    }
  });
});

describe("route addresses", () => {
  it("gives every address to one page only", () => {
    const paths = [...appSource.matchAll(/<Route\s+path="([^"]+)"/g)].map((match) => match[1]);
    expect(paths.length).toBeGreaterThan(50);
    expect(paths.filter((path, index) => paths.indexOf(path) !== index)).toEqual([]);
  });
});
