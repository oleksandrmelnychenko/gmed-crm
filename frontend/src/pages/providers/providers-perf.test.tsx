import fs from "node:fs";
import path from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { runWithErrorHandling, runWithFinally } from "./model/async-helpers";
import {
  formatWeeklyAvailabilityDisplayItems,
  formatWeeklyAvailabilityValue,
  parseWeeklyAvailability,
} from "./model/list-model/weekly-availability";
import { buildProviderTaxonomyTreeOptions } from "./model/provider-taxonomy-cascade";
import type { ProvidersPageState } from "./model/providers-page-helpers";
import type { ProviderPeopleRow } from "./model/people-types";
import type { ProviderDetail, ProviderTaxonomyNode } from "./model/types";
import { MobilePeopleCards } from "./ui/people-catalog/mobile-people-cards";
import {
  PeopleExpandedDoctorsContext,
  buildPeopleColumns,
} from "./ui/people-catalog/people-columns";
import { catalogRowIdentity } from "./ui/people-catalog/people-helpers";
import { ProviderDocumentsSection } from "./ui/provider-documents-section";
import { ProviderHierarchyTimeline } from "./ui/provider-hierarchy-timeline";
import {
  ProviderPeopleCatalog,
  groupProviderPeopleRows,
} from "./ui/provider-people-catalog";
import { ProvidersListToolbar } from "./ui/sections/providers-list-toolbar";
import { ProvidersPageOverlays } from "./ui/sheets/providers-page-overlays";

vi.mock("@/lib/auth", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/auth")>()),
  useAuth: () => ({ user: null }),
}));

function walkNonTestSourceFiles(rootDir: string): string[] {
  const results: string[] = [];
  for (const entry of fs.readdirSync(rootDir, { withFileTypes: true })) {
    const full = path.join(rootDir, entry.name);
    if (entry.isDirectory()) {
      results.push(...walkNonTestSourceFiles(full));
    } else if (
      (entry.name.endsWith(".ts") || entry.name.endsWith(".tsx")) &&
      !entry.name.includes(".test.") &&
      !entry.name.endsWith(".d.ts")
    ) {
      results.push(full);
    }
  }
  return results;
}

function taxonomyNode(overrides: Partial<ProviderTaxonomyNode> = {}): ProviderTaxonomyNode {
  return {
    id: "tax-1",
    parent_id: null,
    level: "category",
    code: "medical",
    name_de: "Medizinisch",
    name_en: "Medical",
    name_ru: "Медицинские",
    provider_kind: "medical",
    is_active: true,
    sort_order: 1,
    allowed_attributes: [],
    ...overrides,
  };
}

function doctorRow(overrides: Partial<ProviderPeopleRow> = {}): ProviderPeopleRow {
  return {
    contacts: [],
    counts: { appointment_count: 2, patient_count: 1 },
    department: null,
    display_name: "Dr. Synthetic One",
    email: "doctor@example.test",
    fachbereich: "cardiology",
    first_name: "Synthetic",
    gender: "female",
    insurance_providers: [],
    languages: [],
    last_interaction_at: null,
    last_name: "One",
    linked_patients: [],
    license_number: null,
    licensing_country: null,
    licensing_valid_until: null,
    name: "Synthetic One",
    notes: null,
    opening_hours: null,
    person_id: "doc-1",
    person_type: "doctor",
    phone: "+49 30 0000",
    provider_id: "prov-1",
    provider_name: "Synthetic Clinic A",
    provider_type: "medical",
    shared_identity_id: "identity-shared-1",
    role_code: null,
    role_label: null,
    specializations: [],
    status: "active",
    subrole: null,
    title: "Dr.",
    ...overrides,
  };
}

describe("providers Wave 3 React & rendering optimizations", () => {
  it("runs async finally and error handlers deterministically", async () => {
    let finallyCalls = 0;
    const value = await runWithFinally(
      async () => "ok",
      () => {
        finallyCalls += 1;
      },
    );
    expect(value).toBe("ok");
    expect(finallyCalls).toBe(1);

    await expect(
      runWithFinally(
        async () => {
          throw new Error("boom");
        },
        () => {
          finallyCalls += 1;
        },
      ),
    ).rejects.toThrow("boom");
    expect(finallyCalls).toBe(2);

    const captured: unknown[] = [];
    const recovered = await runWithErrorHandling(
      async () => {
        throw new Error("handled");
      },
      (error) => {
        captured.push(error);
      },
      () => {
        finallyCalls += 1;
      },
    );
    expect(recovered).toBeUndefined();
    expect(captured).toHaveLength(1);
    expect(finallyCalls).toBe(3);

    await expect(
      runWithErrorHandling(
        async () => {
          throw new Error("rethrown");
        },
        (error) => {
          captured.push(error);
        },
        () => {
          finallyCalls += 1;
        },
        true,
      ),
    ).rejects.toThrow("rethrown");
    expect(captured).toHaveLength(2);
    expect(finallyCalls).toBe(4);
  });

  it("wraps primary list, timeline, toolbar, and mobile cards in React.memo", () => {
    const memoSymbol = Symbol.for("react.memo");
    for (const component of [
      ProvidersListToolbar,
      ProviderHierarchyTimeline,
      ProviderPeopleCatalog,
      MobilePeopleCards,
    ]) {
      expect((component as { $$typeof?: symbol }).$$typeof).toBe(memoSymbol);
    }
  });

  it("keeps people catalog columns independent of expandedDoctors via context", () => {
    const groupedRows = groupProviderPeopleRows([
      doctorRow({ person_id: "doc-1", provider_id: "prov-1", provider_name: "Clinic Alpha" }),
      doctorRow({ person_id: "doc-2", provider_id: "prov-2", provider_name: "Clinic Beta" }),
    ]);
    expect(groupedRows).toHaveLength(1);
    const multiProviderDoctor = groupedRows[0]!;

    const columns = buildPeopleColumns(
      { common_not_set: "-", providers_title: "Provider" },
      {},
      "de",
      false,
      vi.fn(),
      undefined,
      vi.fn(),
    );
    const providerColumn = columns.find((col) => col.id === "provider");
    expect(providerColumn?.render).toBeDefined();

    const collapsedHtml = renderToStaticMarkup(
      <PeopleExpandedDoctorsContext.Provider value={new Set()}>
        {providerColumn!.render!(multiProviderDoctor)}
      </PeopleExpandedDoctorsContext.Provider>,
    );
    const expandedHtml = renderToStaticMarkup(
      <PeopleExpandedDoctorsContext.Provider value={new Set([catalogRowIdentity(multiProviderDoctor)])}>
        {providerColumn!.render!(multiProviderDoctor)}
      </PeopleExpandedDoctorsContext.Provider>,
    );

    expect(collapsedHtml).toContain('aria-expanded="false"');
    expect(expandedHtml).toContain('aria-expanded="true"');
  });

  it("builds O(N) taxonomy tree options with scope filtering and cycle protection", () => {
    const nodes: ProviderTaxonomyNode[] = [
      taxonomyNode({ id: "root-med", parent_id: null, level: "category", code: "med", name_de: "Medizin", name_ru: "Медицина", provider_kind: "medical", sort_order: 1 }),
      taxonomyNode({ id: "grp-hosp", parent_id: "root-med", level: "group", code: "hosp", name_de: "Kliniken", name_ru: "Клиники", provider_kind: "medical", sort_order: 1 }),
      taxonomyNode({ id: "type-cardio", parent_id: "grp-hosp", level: "type", code: "cardio", name_de: "Kardiologie", name_ru: "Кардиология", provider_kind: "medical", sort_order: 2 }),
      taxonomyNode({ id: "type-onco", parent_id: "grp-hosp", level: "type", code: "onco", name_de: "Onkologie", name_ru: "Онкология", provider_kind: "medical", sort_order: 1 }),
      taxonomyNode({ id: "root-nonmed", parent_id: null, level: "category", code: "nonmed", name_de: "Service", name_ru: "Сервис", provider_kind: "non_medical", sort_order: 2 }),
      taxonomyNode({ id: "grp-hotel", parent_id: "root-nonmed", level: "group", code: "hotel", name_de: "Hotels", name_ru: "Отели", provider_kind: "non_medical", sort_order: 1 }),
      taxonomyNode({ id: "cycle-a", parent_id: "cycle-b", level: "group", code: "ca", name_de: "Cycle A", provider_kind: "medical", sort_order: 3 }),
      taxonomyNode({ id: "cycle-b", parent_id: "cycle-a", level: "group", code: "cb", name_de: "Cycle B", provider_kind: "medical", sort_order: 4 }),
    ];

    const deOptions = buildProviderTaxonomyTreeOptions(nodes, "medical", "de");
    expect(deOptions.map((item) => [item.node.id, item.depth])).toEqual([
      ["grp-hosp", 0],
      ["type-onco", 1],
      ["type-cardio", 1],
    ]);
    expect(deOptions[2]?.searchText).toBe("cardio Kliniken Kardiologie");

    const ruOptions = buildProviderTaxonomyTreeOptions(nodes, "medical", "ru");
    expect(ruOptions[2]?.searchText).toBe("cardio Клиники Кардиология");
  });

  it("parses and formats weekly availability in canonical weekday order", () => {
    const parsed = parseWeeklyAvailability("Fr 10:00-14:00; Mo 13:00-17:00, 08:00-12:00");
    expect(parsed).not.toBeNull();
    expect(parsed!.map((row) => row.day)).toEqual([
      "mon",
      "tue",
      "wed",
      "thu",
      "fri",
      "sat",
      "sun",
    ]);
    const formatted = formatWeeklyAvailabilityValue(parsed!);
    expect(formatted).toBe("Mon 13:00-17:00, 08:00-12:00; Fri 10:00-14:00");

    const displayItems = formatWeeklyAvailabilityDisplayItems(formatted, "de");
    expect(displayItems.map((item) => item.day)).toEqual([
      "mon",
      "tue",
      "wed",
      "thu",
      "fri",
      "sat",
      "sun",
    ]);
    expect(displayItems[0]?.closed).toBe(false);
    expect(displayItems[1]?.closed).toBe(true);
  });

  it("does not mount closed overlays or closed document upload dialogs", () => {
    const closedState = {
      taxonomyNodes: [],
      specializations: [],
      insuranceProviders: [],
      specializationDialogOpen: false,
      specializationBusy: false,
      specializationError: "",
      staffRoles: [],
      parentProviderOptions: [],
      createOpen: false,
      createBusy: false,
      createError: "",
      detailOpen: false,
      detail: null,
      providerBusy: false,
      providerError: "",
      doctorDialogOpen: false,
      doctorBusy: false,
      doctorError: "",
      relationshipDialogOpen: false,
      relationshipBusy: false,
      relationshipError: "",
      relationshipTargetDoctors: [],
      relationshipTargetDoctorsBusy: false,
      serviceDialogOpen: false,
      serviceBusy: false,
      serviceError: "",
      staffDialogOpen: false,
      staffRoleDialogOpen: false,
      staffRoleBusy: false,
      staffRoleError: "",
      staffBusy: false,
      staffError: "",
    } as unknown as ProvidersPageState;
    const closedOverlaysHtml = renderToStaticMarkup(
      <ProvidersPageOverlays
        detailPageMode={false}
        pageState={closedState}
        dispatchPageState={vi.fn()}
        permissions={{
          canViewPage: true,
          canCreateProvider: true,
          canManageRegistry: true,
          canEditProvider: true,
          canDeleteProvider: true,
          canEditNonMedicalOnly: false,
          forceNonMedical: false,
        }}
        createTitle="New"
        createDescription="Create"
        sharedDetailSectionProps={{} as Parameters<typeof ProvidersPageOverlays>[0]["sharedDetailSectionProps"]}
        providerEditOpen={false}
        catalogPersonContext={null}
        doctorDetailView={null}
        staffDetailView={null}
        relationshipDeleteTarget={null}
        relationshipProviderOptions={[]}
        existingDoctorOptions={[]}
        existingDoctorOptionsBusy={false}
        existingDoctorOptionsError=""
        onCreateProvider={vi.fn()}
        onUpdateProvider={vi.fn()}
        onDetailSheetOpenChange={vi.fn()}
        onProviderEditOpenChange={vi.fn()}
        onCloseDoctorDetailView={vi.fn()}
        onEditDoctorFromDetailView={vi.fn()}
        onNewRelationshipFromDoctorDetail={vi.fn()}
        onDeleteDoctorRelationship={vi.fn()}
        onCloseStaffDetailView={vi.fn()}
        onEditStaffFromDetailView={vi.fn()}
        onDoctorDialogOpenChange={vi.fn()}
        onDoctorSubmit={vi.fn()}
        onSelectExistingDoctor={vi.fn()}
        onRelationshipDialogOpenChange={vi.fn()}
        onDoctorRelationshipSubmit={vi.fn()}
        onRelationshipTargetProviderChange={vi.fn(async () => undefined)}
        onServiceDialogOpenChange={vi.fn()}
        onServiceSubmit={vi.fn()}
        onStaffDialogOpenChange={vi.fn()}
        onStaffSubmit={vi.fn()}
        onOpenSpecializationManager={vi.fn()}
        onCreateSpecialization={vi.fn(async () => undefined)}
        onUpdateSpecialization={vi.fn(async () => undefined)}
        onToggleSpecialization={vi.fn(async () => undefined)}
        onDeleteSpecialization={vi.fn(async () => undefined)}
        onCreateStaffRole={vi.fn(async () => undefined)}
        onUpdateStaffRole={vi.fn(async () => undefined)}
        onToggleStaffRole={vi.fn(async () => undefined)}
        onCancelDeleteRelationship={vi.fn()}
        onConfirmDeleteRelationship={vi.fn()}
      />,
    );
    expect(closedOverlaysHtml).toBe("");

    const docsHtml = renderToStaticMarkup(
      <ProviderDocumentsSection
        detail={{ id: "prov-1", linked_patients: [] } as unknown as ProviderDetail}
        canManage
      />,
    );
    expect(docsHtml).not.toContain('id="provider-document-title"');
    expect(docsHtml).not.toContain('id="provider-document-patient"');
  });

  it("preserves barrel hygiene, lazy-only overlay sheets, and deferredSearch integrity", () => {
    const barrelSource = fs.readFileSync(path.resolve(__dirname, "index.ts"), "utf8");
    expect(barrelSource).toContain("ProvidersPage");
    expect(barrelSource).not.toMatch(/ProviderCreateSheet|ProviderDetailSheet|ProviderPeopleCatalog/);

    const filtersSource = fs.readFileSync(
      path.resolve(__dirname, "model/use-providers-page-filters.ts"),
      "utf8",
    );
    expect(filtersSource).not.toContain("deferredSearch || filters.search");

    const lazyOnlySheets = [
      "provider-create-sheet",
      "provider-detail-sheet",
      "provider-edit-form-sheet",
      "provider-doctor-detail-sheet",
      "provider-staff-detail-sheet",
      "provider-doctor-form-sheet",
      "provider-doctor-relationship-form-sheet",
      "provider-service-form-sheet",
      "provider-staff-form-sheet",
      "specialization-manager-sheet",
      "staff-role-manager-sheet",
    ];
    const sourceFiles = walkNonTestSourceFiles(__dirname);
    for (const filePath of sourceFiles) {
      const content = fs.readFileSync(filePath, "utf8");
      for (const sheet of lazyOnlySheets) {
        const staticValueImport = new RegExp(
          `^import\\s+(?!type\\b)[^\\n]*["'][^"']*${sheet}["']`,
          "m",
        );
        expect(
          staticValueImport.test(content),
          `Unexpected static value import of lazy sheet ${sheet} in ${path.relative(__dirname, filePath)}`,
        ).toBe(false);
      }
    }
  });
});
