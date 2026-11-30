import { describe, expect, it } from "vitest";

import { t as translateCatalog } from "@/lib/i18n";

import {
  buildPatientTimelineSummary,
  canManagePatientProfile,
  canOpenPatientDocumentsWorkspace,
  canViewPatientAppointmentsSurface,
  canViewPatientCareHistorySurface,
  canViewPatientContractsSurface,
  canViewPatientClinicalProfile,
  canViewPatientDocumentsSurface,
  canViewPatientInvoicesSurface,
  canViewPatientOperationalSurface,
  normalizePatientDetailTab,
  filterPatientTimelineItems,
  formatRelatedPatientName,
  formatRelatedPatientOption,
  resolvePatientTimelineRoute,
} from "./patient-detail.helpers";
import {
  canLoadPatientAssignableStaff,
  canPrintPatientLabel,
  mergePatientAssignStaffFallback,
  PATIENT_LABEL_FORMAT_OPTIONS,
  patientAssignStaffFallbackPaths,
  patientLabelPdfPath,
  canViewPatientAssignmentsSurface,
  isPatientDetailTabReadOnly,
} from "../model/detail-model";
import { patientPermissions } from "../model/list-model";

describe("canManagePatientProfile", () => {
  it.each([
    ["ceo", true],
    ["patient_manager", true],
    ["it_admin", false],
    ["billing", false],
    [undefined, false],
  ])("matches the backend patient update and compliance policy for %s", (role, expected) => {
    expect(canManagePatientProfile(role)).toBe(expected);
  });
});

describe("filterPatientTimelineItems", () => {
  const items = [
    {
      entity_type: "appointment",
      entity_id: "apt-1",
      title: "Follow-up visit",
      category: "medical",
      status: "planned",
      happened_at: "2026-04-02T10:00:00Z",
      source_label: "Klinik Mitte",
    },
    {
      entity_type: "invoice",
      entity_id: "inv-1",
      title: "Invoice sent",
      category: "billing",
      status: "paid",
      happened_at: "2026-03-01T12:00:00Z",
      source_label: "Billing",
    },
  ];

  it("filters by entity type, category, source, range and free-text search", () => {
    expect(
      filterPatientTimelineItems(items, {
        entityFilter: "appointment",
        categoryFilter: "all",
        sourceFilter: "",
        search: "",
        rangeFilter: "all",
      })
    ).toHaveLength(1);
    expect(
      filterPatientTimelineItems(items, {
        entityFilter: "all",
        categoryFilter: "billing",
        sourceFilter: "",
        search: "",
        rangeFilter: "all",
      })
    ).toHaveLength(1);
    expect(
      filterPatientTimelineItems(items, {
        entityFilter: "all",
        categoryFilter: "all",
        sourceFilter: "Klinik Mitte",
        search: "",
        rangeFilter: "all",
      })
    ).toHaveLength(1);
    expect(
      filterPatientTimelineItems(items, {
        entityFilter: "all",
        categoryFilter: "all",
        sourceFilter: "",
        search: "billing",
        rangeFilter: "all",
      })
    ).toHaveLength(1);
    expect(
      filterPatientTimelineItems(items, {
        entityFilter: "all",
        categoryFilter: "all",
        sourceFilter: "",
        search: "",
        rangeFilter: "30d",
        now: new Date("2026-04-10T00:00:00Z"),
      })
    ).toHaveLength(1);
    expect(
      filterPatientTimelineItems(items, {
        entityFilter: "invoice",
        categoryFilter: "all",
        sourceFilter: "",
        search: "follow-up",
        rangeFilter: "all",
      })
    ).toHaveLength(0);
  });

  it("filters new clinical timeline entities for interpreter and drug verification", () => {
    const clinicalItems = [
      {
        entity_type: "interpreter_preference",
        entity_id: "int-1",
        title: "Interpreter preference: Iryna -> preferred",
        category: "interpreter_preference",
        status: "preferred",
        happened_at: "2026-04-05T10:00:00Z",
        source_label: "Patient manager",
      },
      {
        entity_type: "drug_verification",
        entity_id: "match-1",
        title: "Drug match verified: Sortis",
        category: "drug_verification",
        status: "verified",
        happened_at: "2026-04-06T10:00:00Z",
        source_label: "Sortis",
      },
    ];

    expect(
      filterPatientTimelineItems(clinicalItems, {
        entityFilter: "drug_verification",
        categoryFilter: "all",
        sourceFilter: "",
        search: "",
        rangeFilter: "all",
      }),
    ).toHaveLength(1);
    expect(
      filterPatientTimelineItems(clinicalItems, {
        entityFilter: "all",
        categoryFilter: "interpreter_preference",
        sourceFilter: "",
        search: "preferred",
        rangeFilter: "all",
      }),
    ).toHaveLength(1);
  });
});

describe("buildPatientTimelineSummary", () => {
  it("counts total, open, recent and entity distribution", () => {
    const summary = buildPatientTimelineSummary(
      [
        {
          entity_type: "appointment",
          entity_id: "apt-1",
          title: "Follow-up visit",
          category: "medical",
          status: "planned",
          happened_at: "2026-04-02T10:00:00Z",
          source_label: null,
        },
        {
          entity_type: "appointment",
          entity_id: "apt-2",
          title: "Completed visit",
          category: "medical",
          status: "completed",
          happened_at: "2026-02-01T10:00:00Z",
          source_label: null,
        },
        {
          entity_type: "invoice",
          entity_id: "inv-1",
          title: "Invoice sent",
          category: "billing",
          status: "overdue",
          happened_at: "2026-03-20T10:00:00Z",
          source_label: null,
        },
      ],
      new Date("2026-04-10T00:00:00Z")
    );

    expect(summary.total).toBe(3);
    expect(summary.open).toBe(2);
    expect(summary.recent).toBe(2);
    expect(summary.entityCounts).toEqual([
      { entityType: "appointment", count: 2 },
      { entityType: "invoice", count: 1 },
    ]);
  });

  it("does not treat historical facts or future appointments as open recent work", () => {
    const summary = buildPatientTimelineSummary(
      [
        {
          entity_type: "document",
          entity_id: "doc-1",
          title: "Signed consent",
          category: "consent",
          status: "active",
          happened_at: "2026-04-05T10:00:00Z",
          source_label: null,
        },
        {
          entity_type: "risk_score",
          entity_id: "risk-1",
          title: "NEWS2 1",
          category: "NEWS2",
          status: "recorded",
          happened_at: "2026-04-06T10:00:00Z",
          source_label: null,
        },
        {
          entity_type: "appointment",
          entity_id: "apt-future",
          title: "Future consultation",
          category: "medical",
          status: "planned",
          happened_at: "2026-05-01T10:00:00Z",
          source_label: null,
        },
      ],
      new Date("2026-04-10T00:00:00Z"),
    );

    expect(summary.open).toBe(1);
    expect(summary.recent).toBe(2);
  });
});

describe("formatRelatedPatientOption", () => {
  it("builds a stable linked-patient label", () => {
    expect(
      formatRelatedPatientOption({
        patient_id: "P-20260410-0001",
        title: "Dr.",
        first_name: "Anna",
        last_name: "Schmidt",
      })
    ).toBe("P-20260410-0001 · Dr. Anna Schmidt");
  });
});

describe("formatRelatedPatientName", () => {
  it("returns a patient-facing name without duplicating the PID", () => {
    expect(
      formatRelatedPatientName({
        patient_id: "P-20260410-0001",
        first_name: "Anna",
        last_name: "Schmidt",
      })
    ).toBe("Anna Schmidt");
  });
});


describe("patient surface access helpers", () => {
  it("gives Concierge the service-side patient card without clinical or financial surfaces", () => {
    expect(canViewPatientOperationalSurface("concierge")).toBe(true);
    expect(canViewPatientAssignmentsSurface("concierge")).toBe(true);
    // The server serves /patients/{id}/appointments to the concierge but
    // refuses /orders and /timeline, so only the appointments tab shows.
    expect(canViewPatientAppointmentsSurface("concierge")).toBe(true);
    expect(canViewPatientCareHistorySurface("concierge")).toBe(false);
    expect(canViewPatientDocumentsSurface("concierge")).toBe(true);
    expect(canOpenPatientDocumentsWorkspace("concierge")).toBe(true);
    expect(canViewPatientClinicalProfile("concierge")).toBe(false);
    expect(canViewPatientContractsSurface("concierge")).toBe(false);
    expect(canViewPatientInvoicesSurface("concierge")).toBe(false);
  });

  it("shows the ceo assistant every tab of the card, read-only (owner decision 2026-10-11, QA B2-06)", () => {
    // The server serves every read to the role: relations, workflow,
    // curators, orders, appointments and the timeline included.
    expect(canViewPatientOperationalSurface("ceo_assistant")).toBe(true);
    expect(canViewPatientAssignmentsSurface("ceo_assistant")).toBe(true);
    expect(canViewPatientCareHistorySurface("ceo_assistant")).toBe(true);
    expect(canViewPatientAppointmentsSurface("ceo_assistant")).toBe(true);
    // No staff picker: the assistant assigns nobody.
    expect(canLoadPatientAssignableStaff("ceo_assistant")).toBe(false);
    expect(canViewPatientDocumentsSurface("ceo_assistant")).toBe(true);
    expect(canOpenPatientDocumentsWorkspace("ceo_assistant")).toBe(true);
    expect(canViewPatientClinicalProfile("ceo_assistant")).toBe(true);
    expect(canViewPatientContractsSurface("ceo_assistant")).toBe(true);
    expect(canViewPatientInvoicesSurface("ceo_assistant")).toBe(true);
    expect(canManagePatientProfile("ceo_assistant")).toBe(false);
    // The label prints the card read-only (fixb2 follow-up 2026-10-12).
    expect(canPrintPatientLabel("ceo_assistant")).toBe(true);
    expect(canPrintPatientLabel("ceo")).toBe(true);
    expect(canPrintPatientLabel("patient_manager")).toBe(true);
    expect(canPrintPatientLabel("interpreter")).toBe(false);
    expect(canPrintPatientLabel("billing")).toBe(false);
    const access = {
      canViewOperationalSurface: canViewPatientOperationalSurface("ceo_assistant"),
      canViewCareHistory: canViewPatientCareHistorySurface("ceo_assistant"),
      canViewAppointments: canViewPatientAppointmentsSurface("ceo_assistant"),
      canViewAssignments: canViewPatientAssignmentsSurface("ceo_assistant"),
      canViewDocuments: canViewPatientDocumentsSurface("ceo_assistant"),
      canViewContracts: true,
      canViewInvoices: true,
      canViewClinical: true,
    };
    for (const tab of [
      "relations",
      "appointments",
      "orders",
      "timeline",
      "curators",
      "workflow",
      "documents",
      "contracts",
      "clinical",
    ]) {
      expect(normalizePatientDetailTab(tab, access)).toBe(tab);
    }
    // Every tab is read-only for the role.
    for (const tab of ["relations", "appointments", "orders", "workflow", "curators", "clinical", "documents"]) {
      expect(isPatientDetailTabReadOnly("ceo_assistant", tab)).toBe(true);
    }
  });

  it("keeps the curators tab writable for teamlead_interpreter while keeping profile read-only", () => {
    expect(isPatientDetailTabReadOnly("teamlead_interpreter", "curators")).toBe(false);
    expect(isPatientDetailTabReadOnly("teamlead_interpreter", "profile")).toBe(true);
    expect(isPatientDetailTabReadOnly("teamlead_interpreter", "appointments")).toBe(false);
  });

  it("hides the curators tab from Billing (no access to patient assignments)", () => {
    expect(canViewPatientAssignmentsSurface("billing")).toBe(false);
    expect(
      normalizePatientDetailTab("curators", {
        canViewOperationalSurface: true,
        canViewAssignments: false,
        canViewDocuments: true,
        canViewContracts: true,
        canViewInvoices: true,
      }),
    ).toBe("profile");
    expect(
      normalizePatientDetailTab("relations", {
        canViewOperationalSurface: true,
        canViewAssignments: false,
        canViewDocuments: true,
        canViewContracts: true,
        canViewInvoices: true,
      }),
    ).toBe("relations");
  });

  it("keeps the clinical record and the medical PDFs from the interpreter, whatever its assignment", () => {
    expect(canViewPatientClinicalProfile("interpreter")).toBe(false);
    expect(canViewPatientClinicalProfile("teamlead_interpreter")).toBe(false);
    expect(canViewPatientClinicalProfile("patient_manager")).toBe(true);
    expect(
      normalizePatientDetailTab("clinical", {
        canViewOperationalSurface: true,
        canViewDocuments: true,
        canViewContracts: false,
        canViewInvoices: false,
        canViewClinical: canViewPatientClinicalProfile("interpreter"),
      }),
    ).toBe("profile");
  });

  it("keeps IT admin out of every patient surface", () => {
    expect(canViewPatientOperationalSurface("it_admin")).toBe(false);
    expect(canViewPatientDocumentsSurface("it_admin")).toBe(false);
    expect(canOpenPatientDocumentsWorkspace("it_admin")).toBe(false);
    expect(canViewPatientClinicalProfile("it_admin")).toBe(false);
    expect(canViewPatientContractsSurface("it_admin")).toBe(false);
    expect(canViewPatientInvoicesSurface("it_admin")).toBe(false);
  });

  it("gives Billing the financial surfaces without the clinical profile", () => {
    expect(canViewPatientOperationalSurface("billing")).toBe(true);
    expect(canViewPatientClinicalProfile("billing")).toBe(false);
    expect(canViewPatientContractsSurface("billing")).toBe(true);
    expect(canViewPatientInvoicesSurface("billing")).toBe(true);
    expect(canManagePatientProfile("billing")).toBe(false);
  });

  it("hides the appointments tab from Billing (no appointments.view) but keeps orders and the timeline", () => {
    expect(canViewPatientAppointmentsSurface("billing")).toBe(false);
    expect(canViewPatientCareHistorySurface("billing")).toBe(true);
    const access = {
      canViewOperationalSurface: true,
      canViewCareHistory: true,
      canViewAppointments: false,
      canViewAssignments: false,
      canViewDocuments: true,
      canViewContracts: true,
      canViewInvoices: true,
    };
    expect(normalizePatientDetailTab("appointments", access)).toBe("profile");
    expect(normalizePatientDetailTab("timeline", access)).toBe("timeline");
    expect(normalizePatientDetailTab("orders", access)).toBe("orders");
  });

  it("keeps sales outside patient-bound commercial and document surfaces", () => {
    expect(canViewPatientOperationalSurface("sales")).toBe(false);
    expect(canViewPatientDocumentsSurface("sales")).toBe(false);
    expect(canOpenPatientDocumentsWorkspace("sales")).toBe(false);
    expect(canViewPatientContractsSurface("sales")).toBe(false);
    expect(canViewPatientInvoicesSurface("sales")).toBe(false);
  });
});

describe("resolvePatientTimelineRoute", () => {
  it("blocks finance and document links when the viewer lacks those surfaces", () => {
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "document", entity_id: "doc-1" },
        {
          canOpenDocumentsWorkspace: false,
          canViewContracts: false,
          canViewInvoices: false,
          canOpenComplianceWorkspace: false,
        }
      )
    ).toBeNull();
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "contract", entity_id: "ctr-1" },
        {
          canOpenDocumentsWorkspace: true,
          canViewContracts: false,
          canViewInvoices: false,
          canOpenComplianceWorkspace: false,
        }
      )
    ).toBeNull();
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "invoice", entity_id: "inv-1" },
        {
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: false,
          canOpenComplianceWorkspace: false,
        }
      )
    ).toBeNull();
  });

  it("returns the matching route when the viewer has the required scope", () => {
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "document", entity_id: "doc-1" },
        {
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: true,
          canOpenComplianceWorkspace: true,
        }
      )
    ).toBe("/documents?document=doc-1");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "compliance", entity_id: "cmp-1" },
        {
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: true,
          canOpenComplianceWorkspace: true,
        }
      )
    ).toBe("/admin/compliance");
  });

  it("routes legacy case timeline entries into the patient clinical profile", () => {
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "case", entity_id: "case-1" },
        {
          patientId: "patient-1",
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: true,
          canOpenComplianceWorkspace: true,
        }
      )
    ).toBe("/patients/patient-1?tab=clinical");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "order", entity_id: "order-1" },
        {
          patientId: "patient-1",
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: true,
          canOpenComplianceWorkspace: true,
        }
      )
    ).toBe("/orders/order-1?patient=patient-1");
  });

  it("routes new patient-bound timeline entities back to the patient workspace", () => {
    const access = {
      patientId: "patient-1",
      canOpenDocumentsWorkspace: true,
      canViewContracts: true,
      canViewInvoices: true,
      canOpenComplianceWorkspace: true,
    };

    expect(
      resolvePatientTimelineRoute(
        { entity_type: "service_package", entity_id: "package-1" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=invoices");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "service_package_change", entity_id: "package-1" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=invoices");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "invoice_visibility", entity_id: "invoice-1" },
        access,
      ),
    ).toBe("/invoices?invoice=invoice-1");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "interpreter_preference", entity_id: "interpreter-1" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=appointments");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "drug_verification", entity_id: "match-1" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=timeline&entity_type=drug_verification");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "translation_request", entity_id: "request-1" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=documents");
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "recommendation", entity_id: "recommendation-1" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=timeline&entity_type=recommendation");
  });

  it("opens a process task where it is worked off: the patient's list or the order", () => {
    const access = {
      patientId: "patient-1",
      canOpenDocumentsWorkspace: true,
      canViewContracts: true,
      canViewInvoices: true,
      canOpenComplianceWorkspace: true,
    };

    expect(
      resolvePatientTimelineRoute(
        { entity_type: "workflow_task", entity_id: "item-1", category: "patient_custom" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=workflow");
    // Order checklist points are not in the patient's own list.
    expect(
      resolvePatientTimelineRoute(
        { entity_type: "workflow_task", entity_id: "item-2", category: "order_intake" },
        access,
      ),
    ).toBe("/patients/patient-1?tab=orders");
    expect(
      resolvePatientTimelineRoute({ entity_type: "workflow_task", entity_id: "item-3" }, access),
    ).toBe("/patients/patient-1?tab=workflow");
  });
});

describe("normalizePatientDetailTab", () => {
  it("maps the retired cases tab to the clinical profile", () => {
    expect(
      normalizePatientDetailTab("cases", {
        canViewOperationalSurface: true,
        canViewClinical: true,
        canUseMedicationAi: true,
        canViewDocuments: true,
        canViewContracts: true,
        canViewInvoices: true,
      }),
    ).toBe("clinical");
  });

  it("keeps the medication AI screen CEO-gated", () => {
    const access = {
      canViewOperationalSurface: true,
      canViewClinical: true,
      canViewDocuments: true,
      canViewContracts: true,
      canViewInvoices: true,
    };

    expect(normalizePatientDetailTab("medication-ai", {
      ...access,
      canUseMedicationAi: true,
    })).toBe("medication-ai");
    expect(normalizePatientDetailTab("medication-ai", {
      ...access,
      canUseMedicationAi: false,
    })).toBe("profile");
  });

  it("redirects forbidden patient-detail tabs back to profile", () => {
    expect(
      normalizePatientDetailTab("documents", {
        canViewOperationalSurface: false,
        canViewDocuments: false,
        canViewContracts: true,
        canViewInvoices: true,
      })
    ).toBe("profile");
    expect(
      normalizePatientDetailTab("timeline", {
        canViewOperationalSurface: false,
        canViewDocuments: false,
        canViewContracts: true,
        canViewInvoices: true,
      })
    ).toBe("profile");
  });

  it("opens the appointments tab to Concierge but keeps orders and the timeline closed", () => {
    const conciergeAccess = {
      canViewOperationalSurface: canViewPatientOperationalSurface("concierge"),
      canViewCareHistory: canViewPatientCareHistorySurface("concierge"),
      canViewAppointments: canViewPatientAppointmentsSurface("concierge"),
      canViewDocuments: true,
      canViewContracts: false,
      canViewInvoices: false,
    };

    expect(normalizePatientDetailTab("relations", conciergeAccess)).toBe("relations");
    expect(normalizePatientDetailTab("documents", conciergeAccess)).toBe("documents");
    expect(normalizePatientDetailTab("appointments", conciergeAccess)).toBe("appointments");
    expect(normalizePatientDetailTab("orders", conciergeAccess)).toBe("profile");
    expect(normalizePatientDetailTab("timeline", conciergeAccess)).toBe("profile");
  });

  it("closes the appointments tab without appointment access", () => {
    const access = {
      canViewOperationalSurface: true,
      canViewCareHistory: true,
      canViewAppointments: false,
      canViewDocuments: true,
      canViewContracts: true,
      canViewInvoices: true,
    };

    expect(normalizePatientDetailTab("appointments", access)).toBe("profile");
    expect(normalizePatientDetailTab("orders", access)).toBe("orders");
    expect(normalizePatientDetailTab("timeline", access)).toBe("timeline");
  });

  it("keeps allowed commercial tabs intact for read-only executives", () => {
    expect(
      normalizePatientDetailTab("contracts", {
        canViewOperationalSurface: false,
        canViewDocuments: false,
        canViewContracts: true,
        canViewInvoices: true,
      })
    ).toBe("contracts");
    expect(
      normalizePatientDetailTab("invoices", {
        canViewOperationalSurface: false,
        canViewDocuments: false,
        canViewContracts: true,
        canViewInvoices: true,
      })
    ).toBe("invoices");
  });
});

describe("patient label menu", () => {
  it("offers the three label formats in the owner's wording", () => {
    const label = (lang: "ru" | "de", key: string) => translateCatalog(lang).uiText[key];
    expect(PATIENT_LABEL_FORMAT_OPTIONS.map((option) => option.id)).toEqual([
      "compact-90x48",
      "standard-105x74",
      "sheet-70x37",
    ]);
    expect(PATIENT_LABEL_FORMAT_OPTIONS.map((option) => label("ru", option.labelKey))).toEqual([
      "Компактная 90 x 48 mm",
      "Стандартная 105 x 74 mm",
      "Лист 70 x 36 mm",
    ]);
    expect(PATIENT_LABEL_FORMAT_OPTIONS.map((option) => label("de", option.labelKey))).toEqual([
      "Kompakt 90 x 48 mm",
      "Standard 105 x 74 mm",
      "Bogen 70 x 36 mm",
    ]);
    expect(label("ru", "patients_print_label")).toBe("Печать наклейки");
    expect(label("de", "patients_print_label")).toBe("Etikett drucken");
  });

  it("asks the server for the PDF of the chosen format", () => {
    expect(patientLabelPdfPath("4f1c-uuid", "sheet-70x37")).toBe(
      "/patients/4f1c-uuid/label.pdf?format=sheet-70x37",
    );
    expect(patientLabelPdfPath("a/b", "compact-90x48")).toBe(
      "/patients/a%2Fb/label.pdf?format=compact-90x48",
    );
  });
});

describe("Curators picker source without users.view (QA V2 2026-11-30)", () => {
  const pathsFor = (role: string) =>
    patientAssignStaffFallbackPaths(role, patientPermissions(role).canManageAssignments);

  it("gives the patient manager the staff lookups it may call instead of /users", () => {
    expect(canLoadPatientAssignableStaff("patient_manager")).toBe(false);
    expect(patientPermissions("patient_manager").canManageAssignments).toBe(true);
    expect(pathsFor("patient_manager")).toEqual([
      "/appointments/meta/staff",
      "/appointments/meta/interpreters",
    ]);
  });

  it("keeps the team lead on the interpreter list and the CEO on /users", () => {
    expect(pathsFor("teamlead_interpreter")).toEqual(["/appointments/meta/interpreters"]);
    expect(pathsFor("ceo")).toEqual([]);
    expect(pathsFor("ceo_assistant")).toEqual([]);
    expect(pathsFor("concierge")).toEqual([]);
  });

  it("takes interpreters only from the eligibility list and drops refused ones", () => {
    const merged = mergePatientAssignStaffFallback(
      [
        { id: "c1", name: "Concierge", role: "concierge" },
        { id: "i1", name: "Blocked interpreter", role: "interpreter" },
        { id: "b1", name: "Billing", role: "billing" },
      ],
      [
        { id: "i1", name: "Blocked interpreter", role: "interpreter", assignable: false },
        { id: "i2", name: "Interpreter", role: "interpreter", assignable: true },
        { id: "t1", name: "Team lead", role: "teamlead_interpreter" },
      ],
    );
    expect(merged.map((row) => row.id).sort()).toEqual(["b1", "c1", "i2", "t1"]);
    expect(merged.find((row) => row.id === "i2")).toEqual({
      id: "i2",
      name: "Interpreter",
      role: "interpreter",
    });
  });
});
