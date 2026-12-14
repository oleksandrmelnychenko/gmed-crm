import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { LeadDetail, LeadListItem } from "@/lib/api/types";
import { t as getTranslations } from "@/lib/i18n";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { LeadPortalIntake, LeadRepresentative } from "./data/lead-portal-intake-api";
import { runWithErrorHandling, runWithFinally, throwError } from "./model/async-runner";
import {
  EMPTY_REPRESENTATIVE_DETAILS,
  pendingRepresentativeDetailsReady,
} from "./model/lead-representative-details";
import { DEFAULT_FILTERS, leadErrorMessage, leadPermissions } from "./model/leads-model";
import { LeadClientFormPage } from "./lead-client-form-page";
import { LeadsPage } from "./page";
import { LeadConfirmDialog } from "./ui/lead-confirm-dialog";
import { LeadIdentityDocumentsBlock } from "./ui/lead-identity-documents-block";
import { PortalConsentChoiceView } from "./ui/lead-portal-consent-choices";
import { LeadQuestionnaireFacts } from "./ui/lead-questionnaire-facts";
import { LeadWizard } from "./ui/lead-wizard";
import { ClientVisibleNote } from "./ui/lead-wizard-visibility";
import { LeadPayerSignatureFlow } from "./ui/payer-section/lead-payer-signature-flow";
import { LeadAttachmentsList } from "./ui/sections/lead-detail-primitives";
import { LeadProcessTabSection } from "./ui/sections/lead-process-tab-section";
import { LeadQualificationTabSection } from "./ui/sections/lead-qualification-tab-section";
import { LeadsTableSection } from "./ui/sections/leads-table-section";
import {
  LeadWizardHeader,
  LeadWizardNextActionBar,
  LeadWizardStepNav,
} from "./ui/wizard/lead-wizard-shell";
import { documentPackRowExpansion } from "./ui/wizard/wizard-documents-table";
import { WizardFooter } from "./ui/wizard/wizard-footer";

const mocks = vi.hoisted(() => ({
  userRole: "patient_manager" as string,
  createSheetRender: vi.fn(),
  detailSheetRender: vi.fn(),
  convertDialogRender: vi.fn(),
  leadRequestPageRender: vi.fn(),
  fetchLeads: vi.fn(),
  fetchLeadDetail: vi.fn(),
}));

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({
    user: { id: "synthetic-staff-1", role: mocks.userRole },
  }),
  useOptionalAuthUser: () => ({
    id: "synthetic-staff-1",
    role: mocks.userRole,
  }),
}));

vi.mock("@/lib/realtime", () => ({
  useRealtimeSubscription: vi.fn(),
  useDebouncedRealtimeSubscription: vi.fn(),
}));

vi.mock("@/lib/secure-persist", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/secure-persist")>();
  return {
    ...actual,
    useSecurePersistedState: <T,>(_key: string, initialValue: T) => [
      initialValue,
      vi.fn(),
    ],
  };
});

vi.mock("@/lib/use-staff-navigate", () => ({
  useStaffNavigate: () => ({
    staffGo: vi.fn(),
    staffTo: (to: string) => to,
    canStaffPath: () => true,
  }),
}));

vi.mock("@/pages/sanctions/components", () => ({
  useLeadSanctionsFlags: () => new Map(),
  LeadSanctionsBadge: ({ flag }: { flag?: { status?: string } }) =>
    flag ? <span data-testid="mock-sanctions-badge">{flag.status ?? "flagged"}</span> : null,
  SanctionsLeadBanner: () => null,
}));

vi.mock("./data/leads-api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./data/leads-api")>();
  return {
    ...actual,
    fetchLeads: mocks.fetchLeads,
    fetchLeadDetail: mocks.fetchLeadDetail,
  };
});

vi.mock("./ui/sheets/create-lead-sheet", () => ({
  CreateLeadSheet: (props: Record<string, unknown>) => {
    mocks.createSheetRender(props);
    return <div data-testid="spy-create-lead-sheet" />;
  },
}));

vi.mock("./ui/sheets/lead-detail-sheet", () => ({
  LeadDetailSheet: (props: Record<string, unknown>) => {
    mocks.detailSheetRender(props);
    return <div data-testid="spy-lead-detail-sheet">{String(props.leadId ?? "")}</div>;
  },
}));

vi.mock("./ui/sheets/convert-lead-dialog", () => ({
  ConvertLeadDialog: (props: Record<string, unknown>) => {
    mocks.convertDialogRender(props);
    return <div data-testid="spy-convert-lead-dialog" />;
  },
}));

vi.mock("@/pages/patient-lead/lead-request-page", () => ({
  LeadRequestPage: () => {
    mocks.leadRequestPageRender();
    return <div data-testid="spy-lead-request-page" />;
  },
}));

const tx = (ru: string) => ru;
const txDe = (_ru: string, de: string) => de;

function syntheticLead(overrides: Partial<LeadListItem> = {}): LeadListItem {
  return {
    id: "lead-synthetic-1",
    first_name: "Synthetic",
    last_name: "Person",
    email: "synthetic@example.invalid",
    phone: "+4900000000",
    source: "web",
    status: "new",
    created_at: "2026-10-01T10:00:00Z",
    updated_at: "2026-10-01T10:00:00Z",
    ...overrides,
  } as LeadListItem;
}

function syntheticRepresentative(
  id: string,
  overrides: Partial<LeadRepresentative> = {},
): LeadRepresentative {
  return {
    id,
    slot: 1,
    relation: "mother",
    first_name: "Synthetic",
    last_name: "Representative",
    full_name: "Synthetic Representative",
    birth_date: "1985-05-05",
    birth_place: "Berlin",
    birth_country: "DE",
    citizenships: ["DE"],
    address_supplement: "",
    street: "Teststr. 1",
    zip: "10115",
    city: "Berlin",
    country: "DE",
    email: "rep@example.invalid",
    phone: "+4900000001",
    has_login: false,
    has_data: true,
    contact_origin: "staff",
    id_document_type: null,
    id_document_number: null,
    id_document_country: null,
    id_document_valid_until: null,
    id_document_unreadable: false,
    ...overrides,
  } as LeadRepresentative;
}

function syntheticDoc(overrides: Partial<DocumentItem> = {}): DocumentItem {
  return {
    id: "doc-1",
    created_at: "2026-10-01T10:00:00Z",
    version_number: 1,
    is_latest_version: true,
    ...overrides,
  } as DocumentItem;
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.userRole = "patient_manager";
  mocks.fetchLeads.mockResolvedValue([]);
  mocks.fetchLeadDetail.mockResolvedValue(null);
});

describe("leads React & rendering optimizations", () => {
  it("runs cleanup on both resolve and reject in runWithFinally and preserves errors via throwError", async () => {
    let cleaned = 0;
    const value = await runWithFinally(
      async () => "ok",
      () => {
        cleaned += 1;
      },
    );
    expect(value).toBe("ok");
    expect(cleaned).toBe(1);

    await expect(
      runWithFinally(
        async () => {
          throwError(new Error("synthetic-boom"));
        },
        () => {
          cleaned += 1;
        },
      ),
    ).rejects.toThrow("synthetic-boom");
    expect(cleaned).toBe(2);

    const recovered = await runWithErrorHandling(
      async () => throwError("synthetic-recoverable"),
      (cause) => (cause instanceof Error ? cause.message : "unknown"),
      () => {
        cleaned += 1;
      },
    );
    expect(recovered).toBe("synthetic-recoverable");
    expect(cleaned).toBe(3);
  });

  it("wraps hot table, qualification, detail, and wizard shell subtrees in React.memo", () => {
    const memoSymbol = Symbol.for("react.memo");
    for (const component of [
      LeadsTableSection,
      LeadQualificationTabSection,
      LeadProcessTabSection,
      LeadAttachmentsList,
      LeadQuestionnaireFacts,
      LeadWizardHeader,
      LeadWizardNextActionBar,
      LeadWizardStepNav,
      WizardFooter,
    ]) {
      expect((component as { $$typeof?: symbol }).$$typeof).toBe(memoSymbol);
    }
  });

  it("lazy-mounts LeadWizard and renders nothing without fetching when open is false", () => {
    const html = renderToStaticMarkup(
      <LeadWizard
        entryPoint="lead"
        leadId="lead-synthetic-1"
        open={false}
        onOpenChange={() => undefined}
      />,
    );
    expect(html).toBe("");
    expect(mocks.fetchLeadDetail).not.toHaveBeenCalled();
  });

  it("does not mount closed sheets or dialogs on LeadsPage and mounts only the active detail sheet from URL", async () => {
    renderToStaticMarkup(
      <MemoryRouter initialEntries={["/leads"]}>
        <LeadsPage />
      </MemoryRouter>,
    );
    expect(mocks.createSheetRender).not.toHaveBeenCalled();
    expect(mocks.detailSheetRender).not.toHaveBeenCalled();
    expect(mocks.convertDialogRender).not.toHaveBeenCalled();

    // First render triggers React.lazy chunk load for LeadDetailSheet only when ?lead= is present.
    renderToStaticMarkup(
      <MemoryRouter initialEntries={["/leads?lead=lead-synthetic-42"]}>
        <LeadsPage />
      </MemoryRouter>,
    );
    await new Promise((resolve) => setTimeout(resolve, 0));
    const detailHtml = renderToStaticMarkup(
      <MemoryRouter initialEntries={["/leads?lead=lead-synthetic-42"]}>
        <LeadsPage />
      </MemoryRouter>,
    );
    expect(mocks.detailSheetRender).toHaveBeenCalledTimes(1);
    expect(detailHtml).toContain("lead-synthetic-42");
    expect(mocks.createSheetRender).not.toHaveBeenCalled();
    expect(mocks.convertDialogRender).not.toHaveBeenCalled();

    vi.clearAllMocks();
    renderToStaticMarkup(
      <MemoryRouter initialEntries={["/leads?lead=lead-synthetic-42&view=wizard"]}>
        <LeadsPage />
      </MemoryRouter>,
    );
    expect(mocks.detailSheetRender).not.toHaveBeenCalled();
    expect(mocks.createSheetRender).not.toHaveBeenCalled();
    expect(mocks.convertDialogRender).not.toHaveBeenCalled();
  });

  it("does not load LeadRequestPage when LeadClientFormPage refuses access", () => {
    mocks.userRole = "viewer";
    const html = renderToStaticMarkup(
      <MemoryRouter initialEntries={["/leads/lead-synthetic-1/client-form"]}>
        <Routes>
          <Route path="/leads/:leadId/client-form" element={<LeadClientFormPage />} />
        </Routes>
      </MemoryRouter>,
    );
    expect(mocks.leadRequestPageRender).not.toHaveBeenCalled();
    expect(html).not.toContain("spy-lead-request-page");
    expect(html).toContain('data-testid="lead-client-form-refused"');
    expect(html).toContain('data-reason="forbidden"');
  });

  it("renders expanded row details and sanctions badges via LeadsTableRowContext", () => {
    const leads = [
      syntheticLead({ id: "lead-1", first_name: "Anna", last_name: "Alpha", email: "alpha@example.invalid" }),
      syntheticLead({ id: "lead-2", first_name: "Boris", last_name: "Beta", email: "beta@example.invalid" }),
    ];
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <LeadsTableSection
          leads={leads}
          loading={false}
          filters={DEFAULT_FILTERS}
          listPeriod={null}
          openRequestsOnly={false}
          anyQuickFilterActive={false}
          paginationResetKey="default"
          permissions={leadPermissions("patient_manager")}
          canExpandLeadRows
          canIssuePortalPassword={false}
          expandedLeadIds={new Set(["lead-1"])}
          sanctionsFlags={
            new Map([
              [
                "lead-1",
                {
                  status: "potential_match",
                  match_count: 1,
                  last_screened_at: "2026-10-01T10:00:00Z",
                } as unknown as ReturnType<
                  ReturnType<typeof import("@/pages/sanctions/components").useLeadSanctionsFlags>["get"]
                > & object,
              ],
            ])
          }
          activeRowId={null}
          refreshVersion={1}
          userRole="patient_manager"
          lang="ru"
          locale="ru-RU"
          t={getTranslations("ru")}
          tx={tx}
          onSetFilters={() => undefined}
          onToggleLeadExpanded={() => undefined}
          onReload={() => undefined}
          onClearOpenRequestsFilter={() => undefined}
          onClearListPeriod={() => undefined}
        />
      </MemoryRouter>,
    );
    expect(html).toContain('data-testid="lead-expand-lead-1"');
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain("Скрыть доступ пациента");
    expect(html).toContain('data-testid="lead-expand-lead-2"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain("Показать доступ пациента");
    expect(html).toContain("Alpha Anna");
    expect(html).toContain("Beta Boris");
    expect(html).toContain('data-testid="mock-sanctions-badge">potential_match<');
  });

  it("indexes representatives with Map in pendingRepresentativeDetailsReady across large inputs", () => {
    const representatives = Array.from({ length: 250 }, (_, index) =>
      syntheticRepresentative(`rep-${index}`, {
        city: `City-${index}`,
      }),
    );
    const pending = new Map([
      ["rep-0", { ...EMPTY_REPRESENTATIVE_DETAILS, birth_place: "Berlin", birth_country: "DE", citizenships: ["DE"], street: "Teststr. 1", zip: "10115", city: "City-0", country: "DE" }],
      ["rep-125", { ...EMPTY_REPRESENTATIVE_DETAILS, birth_place: "Berlin", birth_country: "DE", citizenships: ["DE"], street: "New Str. 9", zip: "10115", city: "Munich", country: "DE" }],
      ["rep-missing", { ...EMPTY_REPRESENTATIVE_DETAILS, city: "Nowhere" }],
    ]);

    const ready = pendingRepresentativeDetailsReady(pending, representatives);
    expect(ready).toHaveLength(1);
    expect(ready[0]?.id).toBe("rep-125");
    expect(ready[0]?.base.city).toBe("City-125");
    expect(ready[0]?.values.city).toBe("Munich");
  });

  it("resolves documentPackRowExpansion in a single pass and preserves identity when latestId is unchanged", () => {
    const olderActive = syntheticDoc({ id: "doc-old", created_at: "2026-10-01T10:00:00Z", version_number: 1 });
    const newerArchived = syntheticDoc({
      id: "doc-arch",
      created_at: "2026-10-03T10:00:00Z",
      version_number: 2,
      is_latest_version: false,
      superseded_at: "2026-10-04T10:00:00Z",
    });
    const newestActive = syntheticDoc({ id: "doc-new", created_at: "2026-10-05T10:00:00Z", version_number: 3 });

    const first = documentPackRowExpansion(null, {
      state: "ready",
      documents: [olderActive, newerArchived, newestActive],
    });
    expect(first).toEqual({ expanded: true, latestId: "doc-new" });

    const unchanged = documentPackRowExpansion(
      first,
      { state: "ready", documents: [olderActive, newerArchived, newestActive] },
      "doc-new",
    );
    expect(unchanged).toBe(first);

    const archivedOnly = documentPackRowExpansion(null, {
      state: "ready",
      documents: [newerArchived],
    });
    expect(archivedOnly).toEqual({ expanded: true, latestId: "doc-arch" });
  });

  it("translates field validation errors cleanly using hoisted FIELD_VALIDATION_RULES", () => {
    expect(leadErrorMessage(new Error("Service name is required"), tx)).toBe(
      "Название услуги: заполните обязательное поле",
    );
    expect(leadErrorMessage(new Error("Prepayment amount must be a valid non-negative decimal"), txDe)).toBe(
      "Erforderlicher Vorauszahlungsbetrag: eine Zahl größer oder gleich null eingeben",
    );
  });

  it("renders duplicate fact labels and duplicate consent recipients without React duplicate-key errors", () => {
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => undefined);
    try {
      const factsHtml = renderToStaticMarkup(
        <LeadQuestionnaireFacts
          items={[
            { label: "Телефон", value: "+490001" },
            { label: "Телефон", value: "+490002" },
            { label: <span>Комментарий</span>, value: "A", wide: true },
            { label: <span>Комментарий</span>, value: "B", wide: true },
          ]}
        />,
      );
      expect(factsHtml).toContain("+490001");
      expect(factsHtml).toContain("+490002");

      const intake = {
        lead_id: "lead-1",
        identification_hidden: false,
        trusted_persons: [],
        consent_form: {
          choices: {
            agency_processing: true,
            doctors_to_agency: true,
            data_system: true,
            named_recipients: true,
            channel_email: true,
            channel_whatsapp: false,
            channel_telegram: false,
          },
          recipients: [
            { name: "Max Muster", relation: "relative", phone: "+490001", scope_codes: ["medical"] },
            { name: "Max Muster", relation: "relative", phone: "+490001", scope_codes: ["billing"] },
          ],
        },
        disclosure: null,
      } as unknown as LeadPortalIntake;

      const consentsHtml = renderToStaticMarkup(
        <PortalConsentChoiceView intake={intake} tx={tx} />,
      );
      expect(consentsHtml).toContain("Max Muster");
      expect(errorSpy).not.toHaveBeenCalled();
    } finally {
      errorSpy.mockRestore();
    }
  });

  it("does not mount closed LeadConfirmDialog or identity document preview modal", () => {
    const closedConfirm = renderToStaticMarkup(
      <LeadConfirmDialog
        open={false}
        testId="synthetic-confirm-dialog"
        title="Confirm"
        confirmLabel="OK"
        cancelLabel="Cancel"
        onConfirm={() => undefined}
        onCancel={() => undefined}
      />,
    );
    expect(closedConfirm).toBe("");

    const blockHtml = renderToStaticMarkup(
      <LeadIdentityDocumentsBlock
        leadId="lead-synthetic-1"
        showDataForm={false}
        tx={tx}
        lang="ru"
        title={(count) => <h3>{count}</h3>}
      />,
    );
    expect(blockHtml).toContain('data-testid="lead-identity-documents"');
    expect(blockHtml).not.toContain('data-testid="lead-identity-preview"');
  });

  it("renders accessible button trigger in ClientVisibleNote and semantic list in LeadPayerSignatureFlow", () => {
    const noteHtml = renderToStaticMarkup(<ClientVisibleNote tx={tx} />);
    expect(noteHtml).toContain('data-testid="client-visible-note"');
    expect(noteHtml).toContain("<button");
    expect(noteHtml).not.toContain("<span role=\"img\" tabIndex=\"0\"");

    const flowHtml = renderToStaticMarkup(
      <LeadPayerSignatureFlow
        leadId="lead-synthetic-1"
        status={{
          third_party: true,
          payer_type: "person",
          cost_assumption: { required: true, signed: false },
          client_signed_order: false,
          agency_signed_order: false,
          agency_may_sign: false,
          agency_blocking: ["client_order_signature_missing", "cost_assumption_unsigned"],
        } as unknown as Parameters<typeof LeadPayerSignatureFlow>[0]["status"]}
        documents={[]}
        disabled={false}
        canGenerate={false}
        tx={tx}
        renderDocuments={() => null}
        onChanged={() => undefined}
        errorText={() => "error"}
      />,
    );
    expect(flowHtml).toContain("GMED сможет подписать, когда:");
    expect(flowHtml).toContain("<ul");
    expect(flowHtml).toContain("<li");
    expect(flowHtml).not.toContain('role="list"');
    expect(flowHtml).not.toContain('role="listitem"');
  });

  it("applies content-visibility:auto on long attachment, readiness check, and lifecycle history lists", () => {
    const attachmentsHtml = renderToStaticMarkup(
      <LeadAttachmentsList
        attachments={[
          {
            id: "att-1",
            file_name: "synthetic-report.pdf",
            content_type: "application/pdf",
            size_bytes: 2048,
            created_at: "2026-10-01T10:00:00Z",
          },
        ]}
        lang="ru"
        t={getTranslations("ru")}
        tx={tx}
        onDownloadAttachment={() => undefined}
      />,
    );
    expect(attachmentsHtml).toContain("[content-visibility:auto]");

    const processHtml = renderToStaticMarkup(
      <LeadProcessTabSection
        detail={{
          id: "lead-synthetic-1",
          qualification_status: "in_progress",
          failed_outcome: { status: "none", reason: null, note: null, resolved_at: null },
          readiness: {
            qualification_ready: false,
            conversion_ready: false,
            checks: [
              { key: "contact_complete", passed: true, blocking_for: null },
            ],
            blocking_reasons: [],
          },
          lifecycle: {
            current_stage: "in_progress",
            stage_entered_at: "2026-10-01T10:00:00Z",
            history: [
              {
                created_at: "2026-10-01T10:00:00Z",
                from_stage: "new",
                to_stage: "in_progress",
                transition_kind: "status_change",
                note: null,
              },
            ],
          },
        } as unknown as LeadDetail}
        leadWorkflow={null}
        detailIsConverted={false}
        permissions={leadPermissions("patient_manager")}
        actionBusy={null}
        locale="ru-RU"
        t={getTranslations("ru")}
        tx={tx}
        onSetPaneTab={() => undefined}
        onUpdateStatus={() => undefined}
        onRequestConvert={() => undefined}
      />,
    );
    expect(processHtml).toContain("[content-visibility:auto]");
    expect(processHtml).toContain("[contain-intrinsic-size:auto_48px]");
    expect(processHtml).toContain("[contain-intrinsic-size:auto_76px]");
  });
});
